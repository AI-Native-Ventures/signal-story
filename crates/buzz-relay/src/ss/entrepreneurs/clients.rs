//! My clients, the care list and notes (the portal side).
//!
//! Routes, all under `/api/ss/team` and all for the signed-in entrepreneur (the id always comes from
//! the session, never from the request):
//!
//! * `GET /clients?limit=&cursor=`: both tabs with their counts. "I earn from" (clients where they
//!   hold a step or are the supporter) with this month's amount from the engine, paged by a keyset
//!   cursor; "I look after" (their support clients and the clients they cover).
//! * `GET /clients/{businessId}`: one client: steps with evidence, plan, last payment, website,
//!   who looks after it. A client that is not theirs is a 404, never a 403.
//! * `GET /care`: the care list: rows with the question waiting, `room` for more clients,
//!   `answerWithinHours`, and the clients they cover with `perDayCents`.
//! * `POST /clients/{businessId}/notes`: a private note.
//! * `GET /clients/{businessId}/offer-more`: the add-ons they can offer a client they look after,
//!   with what it earns them and the first payment and period from the part month port.
//! * `POST /clients/{businessId}/dial`: the one place the owner's number is returned (and logged).
//!
//! ## Scope
//!
//! A person may read a client when they hold a live step credit on it or have an open assignment
//! (primary or cover) on it. Anything else is a 404. Looking after (primary or cover) is what opens
//! offering more and dialing, and is a 403 for a person who only earns from the client.
//!
//! ## Cost shapes
//!
//! Every list is a fixed number of grouped statements whatever the number of clients (see
//! `buzz_db::ss_entrepreneurs::clients`): the person's clients are found through
//! `ss_step_credits_person_idx` and `ss_support_assignments_person_idx`; the money comes from one
//! `billing_for` call over all their client ids and the pure engine in memory. One person has
//! at most a few hundred clients (50 expected, 500 at 10x), so the page is a slice of an in-memory
//! sort by (amount, id).

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use buzz_core::ss::settings as registry;
use buzz_core::ss_entrepreneurs::cents::pct_bps;
use buzz_core::ss_entrepreneurs::commission::BillingItem;
use buzz_core::ss_entrepreneurs::cover::{self, CoveredBy};
use buzz_core::ss_entrepreneurs::lifecycle::Status;
use buzz_db::ss_entrepreneurs::clients as store;
use chrono::{Datelike, NaiveDate};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use super::auth::CurrentEntrepreneur;
use super::earnings::{
    absence_ends, businesses_of_person, compute_full, johannesburg_day, load_for_businesses,
    month_of, Cfg, Computed, EarningsError, Inputs, LineKind,
};
use super::jobs::Job;
use super::ports::{BusinessBilling, PartMonthPort};
use super::EntrepreneurState;
use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::session::error_response;

/// The activity actions this module and `support` write, chained into the activity log.
pub const ACTIONS: [&str; 2] = ["number.revealed", "support.assigned"];

/// Who may use the clients routes: anyone past joining. A person on a break or paused still sees
/// their clients.
pub(crate) const OPEN_TO: [Status; 4] = [
    Status::Trial,
    Status::Active,
    Status::OnBreak,
    Status::Paused,
];

/// The most notes one read returns.
const NOTES_SHOWN: i64 = 5;
/// The longest note.
const NOTE_MAX_CHARS: usize = 4000;
/// Default and largest page of the earn-from tab.
const DEFAULT_PAGE: usize = 50;
const MAX_PAGE: usize = 100;
/// How much of a waiting question the care list shows.
const QUESTION_SHOWN_CHARS: usize = 160;

/// The HTTP routes of this module.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new()
        .route("/api/ss/team/clients", get(list_clients))
        .route("/api/ss/team/clients/{business_id}", get(read_client))
        .route("/api/ss/team/clients/{business_id}/notes", post(add_note))
        .route(
            "/api/ss/team/clients/{business_id}/offer-more",
            get(offer_more),
        )
        .route("/api/ss/team/clients/{business_id}/dial", post(dial))
        .route("/api/ss/team/care", get(care_list))
}

/// The scheduled jobs of this module (none).
pub fn jobs() -> Vec<Job> {
    Vec::new()
}

// ---- small answers --------------------------------------------------------------------------

fn not_found() -> Response {
    error_response(StatusCode::NOT_FOUND, "not_found", "No such client.")
}

fn unavailable() -> Response {
    error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        "unavailable",
        "Try again in a moment.",
    )
}

fn failed(error: &dyn std::fmt::Display, what: &str) -> Response {
    tracing::error!(error = %error, "{what}");
    unavailable()
}

// ---- numbers in free text -------------------------------------------------------------------

/// Every spelling of one number the hiding must catch: spaces, commas, slashes, dots, dashes,
/// tabs and other whitespace, and a plus prefix. Shared by the unit test below and the detector
/// test (`phone_only_in_dial`), so both proofs run exactly the same cases (ruling R206).
#[cfg(test)]
pub(crate) const NUMBER_SPELLINGS: [&str; 10] = [
    "082 555 0171",
    "0825550171",
    "082-555-0171",
    "082.555.0171",
    "082,555,0171",
    "082/555/0171",
    "+27 82 555 0171",
    "+27,82,555,0171",
    "082\t555\t0171",
    "082\u{a0}555\u{a0}0171",
];

/// Replace every run of seven or more digits (with the spaces, dashes, dots, brackets and plus
/// signs a phone number is written with) by `[number hidden]`. Conservative on purpose: a client's
/// question text never carries a number out of the server. Task 32 owns the full number filter for
/// chat; this one only guards the question line of the care list.
///
/// The digit and separator sets mirror Task 32's `strip_numbers` (every kind of whitespace,
/// slashes, dots, brackets and every dash a keyboard makes, plus the fullwidth and Arabic digit
/// sets), with two deliberate differences for this question line: a comma also counts as a
/// separator (ruling R206: `082,555,0171` is one number as written), and seven digits already
/// hide, not nine.
pub(crate) fn hide_numbers(text: &str) -> String {
    let is_digit = |c: char| {
        c.is_ascii_digit()
            || ('\u{ff10}'..='\u{ff19}').contains(&c)
            || ('\u{0660}'..='\u{0669}').contains(&c)
            || ('\u{06f0}'..='\u{06f9}').contains(&c)
    };
    let is_sep = |c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '-' | '/' | '.' | ',' | '(' | ')' | '\u{2010}'
                    ..='\u{2015}' | '\u{2212}' | '\u{ff0d}'
            )
    };
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        // A run starts at a digit, or at a `+` or `(` right before one.
        let starts = is_digit(c)
            || ((c == '+' || c == '(') && chars.get(i + 1).is_some_and(|n| is_digit(*n)));
        if !starts {
            out.push(c);
            i += 1;
            continue;
        }
        // Extend over digits and separators, remembering where the last digit was.
        let mut end = i;
        let mut digits = 0;
        let mut j = i;
        while j < chars.len() {
            let d = chars[j];
            if is_digit(d) {
                digits += 1;
                end = j;
            } else if !(is_sep(d) || (j == i && (d == '+' || d == '('))) {
                break;
            }
            j += 1;
        }
        if digits >= 7 {
            out.push_str("[number hidden]");
        } else {
            // Not a number: keep the run as written, up to its last digit.
            out.extend(&chars[i..=end]);
        }
        i = end + 1;
    }
    out
}

/// A question as the care list shows it: numbers hidden, shortened.
fn shown_question(text: &str) -> String {
    let hidden = hide_numbers(text.trim());
    if hidden.chars().count() <= QUESTION_SHOWN_CHARS {
        hidden
    } else {
        let cut: String = hidden.chars().take(QUESTION_SHOWN_CHARS).collect();
        format!("{}...", cut.trim_end())
    }
}

// ---- what a person holds --------------------------------------------------------------------

fn step_bps(cfg: &Cfg, step: &str) -> u32 {
    match step {
        "brought_in" => cfg.rules.step_bps[0],
        "got_yes" => cfg.rules.step_bps[1],
        "got_payment" => cfg.rules.step_bps[2],
        _ => 0,
    }
}

/// The steps `person` holds on `business` in step order, and their basis points together.
fn my_steps(inputs: &Inputs, business: Uuid, person: Uuid) -> (Vec<&'static str>, u32) {
    let mut steps = Vec::new();
    let mut bps = 0;
    for step in ["brought_in", "got_yes", "got_payment"] {
        if inputs
            .credits
            .iter()
            .any(|c| c.business_id == business && c.entrepreneur_id == person && c.step == step)
        {
            steps.push(step);
            bps += step_bps(&inputs.cfg, step);
        }
    }
    (steps, bps)
}

fn billing_of(inputs: &Inputs, business: Uuid) -> Option<&BusinessBilling> {
    inputs.billing.iter().find(|b| b.business_id == business)
}

/// What `person` earns on `business` this month, before and after absence, split by kind. The
/// full month figure is worked out with a payment assumed today when the client has not paid yet,
/// so a client shows what it will be worth.
struct MyMoney {
    /// This month's amount after absence (commission and support, not cover).
    this_month_cents: i64,
    /// The full monthly amount (commission and support) before absence.
    monthly_cents: i64,
}

/// This month's amount for one business from the already computed lines (commission and
/// support, not cover). The list path uses this alone: working out the full monthly figure
/// for every row would recompute the whole engine once per unpaid client.
fn this_month_cents(computed: &Computed, business: Uuid, person: Uuid) -> i64 {
    computed
        .lines
        .get(&person)
        .map(|lines| {
            lines
                .iter()
                .filter(|l| l.business_id == business && l.kind != LineKind::Cover)
                .map(|l| l.cents)
                .sum()
        })
        .unwrap_or(0)
}

fn my_money(
    inputs: &Inputs,
    computed: &Computed,
    business: Uuid,
    person: Uuid,
    today: NaiveDate,
) -> MyMoney {
    let this_month_cents = this_month_cents(computed, business, person);
    let paid = billing_of(inputs, business).is_some_and(|b| !b.payments_in_month.is_empty());
    let monthly_cents = if paid {
        computed
            .full_monthly
            .get(&(business, person))
            .copied()
            .unwrap_or(0)
    } else {
        // Not paid yet this month: work it out as if it pays today.
        let mut assumed = inputs.clone();
        for billing in &mut assumed.billing {
            if billing.business_id == business {
                billing.payments_in_month = vec![today];
            }
        }
        compute_full(&assumed, Some(person))
            .full_monthly
            .get(&(business, person))
            .copied()
            .unwrap_or(0)
    };
    MyMoney {
        this_month_cents,
        monthly_cents,
    }
}

// ---- the lists ------------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct ListQuery {
    limit: Option<usize>,
    cursor: Option<String>,
}

/// A cursor over rows sorted by (earns descending, id): `"<earns>:<id>"`.
pub(crate) fn parse_cursor(text: &str) -> Option<(i64, Uuid)> {
    let (earns, id) = text.split_once(':')?;
    Some((earns.parse().ok()?, Uuid::parse_str(id).ok()?))
}

async fn list_clients(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Query(query): Query<ListQuery>,
) -> Response {
    if let Err(refused) = me.require_status(&OPEN_TO) {
        return refused.into_response();
    }
    match build_list(&state, me.id, &query).await {
        Ok(body) => Json(body).into_response(),
        Err(response) => response,
    }
}

async fn build_list(
    state: &EntrepreneurState,
    me: Uuid,
    query: &ListQuery,
) -> Result<Value, Response> {
    let limit = query.limit.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE);
    let after = match query.cursor.as_deref() {
        None | Some("") => None,
        Some(text) => Some(parse_cursor(text).ok_or_else(|| {
            error_response(
                StatusCode::BAD_REQUEST,
                "bad_cursor",
                "That page is not valid.",
            )
        })?),
    };
    let mut conn = state
        .pool
        .acquire()
        .await
        .map_err(|e| failed(&e, "clients: no connection"))?;
    let now = state.clock.now();
    let month_start = month_of(now);
    let cfg = Cfg::load(&mut conn)
        .await
        .map_err(|e| failed(&e, "clients: settings"))?;
    let mut ids = businesses_of_person(&mut conn, me, month_start)
        .await
        .map_err(|e| failed(&e, "clients: find"))?;
    let open = store::open_assignments_of_person(&mut conn, me)
        .await
        .map_err(|e| failed(&e, "clients: assignments"))?;
    ids.extend(open.iter().map(|a| a.business_id));
    ids.sort();
    ids.dedup();
    let inputs = load_for_businesses(
        &mut conn,
        state.ports.facts.as_ref(),
        cfg,
        month_start,
        &ids,
    )
    .await
    .map_err(|e: EarningsError| failed(&e, "clients: billing"))?;
    let computed = compute_full(&inputs, Some(me));
    let cards = store::cards(&mut conn, &ids)
        .await
        .map_err(|e| failed(&e, "clients: cards"))?;

    let primary_open: Vec<uuid::Uuid> = open
        .iter()
        .filter(|a| a.kind == "primary")
        .map(|a| a.business_id)
        .collect();
    let held: std::collections::BTreeSet<Uuid> = inputs
        .credits
        .iter()
        .filter(|c| c.entrepreneur_id == me)
        .map(|c| c.business_id)
        .collect();
    // Earn from: a step held, or supporter this month (a supporter earns a support line).
    let supported_this_month: std::collections::BTreeSet<Uuid> = computed
        .lines
        .get(&me)
        .map(|lines| {
            lines
                .iter()
                .filter(|l| l.kind == LineKind::Support)
                .map(|l| l.business_id)
                .collect()
        })
        .unwrap_or_default();

    let mut earn_rows: Vec<(i64, Uuid, Value)> = Vec::new();
    for card in &cards {
        let earns_from = held.contains(&card.id)
            || primary_open.contains(&card.id)
            || supported_this_month.contains(&card.id);
        if !earns_from {
            continue;
        }
        let this_month = this_month_cents(&computed, card.id, me);
        let (steps, bps) = my_steps(&inputs, card.id, me);
        let paid = billing_of(&inputs, card.id).is_some_and(|b| !b.payments_in_month.is_empty());
        earn_rows.push((
            this_month,
            card.id,
            json!({
                "businessId": card.id,
                "name": card.name,
                "stage": card.stage,
                "paidThisMonth": paid,
                "steps": steps,
                "percentBps": bps,
                "looksAfter": primary_open.contains(&card.id),
                "earnsCents": this_month,
            }),
        ));
    }
    earn_rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let earn_count = earn_rows.len();
    let page: Vec<&(i64, Uuid, Value)> = earn_rows
        .iter()
        .filter(|(earns, id, _)| {
            after.is_none_or(|(a_earns, a_id)| {
                (std::cmp::Reverse(*earns), *id) > (std::cmp::Reverse(a_earns), a_id)
            })
        })
        .take(limit + 1)
        .collect();
    let has_more = page.len() > limit;
    let shown: Vec<&(i64, Uuid, Value)> = page.into_iter().take(limit).collect();
    let next_cursor = if has_more {
        shown.last().map(|(earns, id, _)| format!("{earns}:{id}"))
    } else {
        None
    };

    // Look after: open primary and open cover assignments.
    let cover_for: Vec<Uuid> = open.iter().filter_map(|a| a.covers_for).collect();
    let covered_names: std::collections::HashMap<Uuid, String> =
        store::names_of(&mut conn, &cover_for)
            .await
            .map_err(|e| failed(&e, "clients: names"))?
            .into_iter()
            .collect();
    let mut care_rows: Vec<Value> = Vec::new();
    for assignment in &open {
        let Some(card) = cards.iter().find(|c| c.id == assignment.business_id) else {
            continue;
        };
        care_rows.push(json!({
            "businessId": card.id,
            "name": card.name,
            "stage": card.stage,
            "role": assignment.kind,
            "coveringFor": assignment.covers_for.map(|id| json!({
                "id": id,
                "name": covered_names.get(&id),
            })),
        }));
    }
    care_rows.sort_by(|a, b| {
        (a["role"].as_str(), a["name"].as_str()).cmp(&(b["role"].as_str(), b["name"].as_str()))
    });

    Ok(json!({
        "month": month_start.format("%Y-%m").to_string(),
        "counts": { "earnFrom": earn_count, "lookAfter": care_rows.len() },
        "earnFrom": shown.iter().map(|(_, _, row)| row.clone()).collect::<Vec<_>>(),
        "nextCursor": next_cursor,
        "lookAfter": care_rows,
    }))
}

// ---- one client -----------------------------------------------------------------------------

/// The access of `me` to `business`, or the 404 that hides whether it exists.
async fn scoped(
    conn: &mut PgConnection,
    me: Uuid,
    business: Uuid,
) -> Result<store::Access, Response> {
    let access = store::access(conn, me, business)
        .await
        .map_err(|e| failed(&e, "clients: access"))?;
    if access.may_read() {
        Ok(access)
    } else {
        Err(not_found())
    }
}

fn evidence_kind(evidence: &Value) -> String {
    evidence
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("recorded")
        .to_owned()
}

fn active_on(item: &BillingItem, day: NaiveDate) -> bool {
    item.started_on <= day && item.ended_on.is_none_or(|end| end >= day)
}

async fn read_client(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(business): Path<Uuid>,
) -> Response {
    if let Err(refused) = me.require_status(&OPEN_TO) {
        return refused.into_response();
    }
    match build_client(&state, me.id, business).await {
        Ok(body) => Json(body).into_response(),
        Err(response) => response,
    }
}

async fn build_client(
    state: &EntrepreneurState,
    me: Uuid,
    business: Uuid,
) -> Result<Value, Response> {
    let mut conn = state
        .pool
        .acquire()
        .await
        .map_err(|e| failed(&e, "client: no connection"))?;
    let access = scoped(&mut conn, me, business).await?;
    let now = state.clock.now();
    let month_start = month_of(now);
    let today = johannesburg_day(now);
    let cfg = Cfg::load(&mut conn)
        .await
        .map_err(|e| failed(&e, "client: settings"))?;
    let inputs = load_for_businesses(
        &mut conn,
        state.ports.facts.as_ref(),
        cfg,
        month_start,
        &[business],
    )
    .await
    .map_err(|e: EarningsError| failed(&e, "client: billing"))?;
    let computed = compute_full(&inputs, Some(me));
    let money = my_money(&inputs, &computed, business, me, today);
    let (_, bps) = my_steps(&inputs, business, me);

    let card = store::cards(&mut conn, &[business])
        .await
        .map_err(|e| failed(&e, "client: card"))?
        .into_iter()
        .next()
        .ok_or_else(not_found)?;
    let steps = store::steps_of(&mut conn, business)
        .await
        .map_err(|e| failed(&e, "client: steps"))?;
    let step_rows: Vec<Value> = ["brought_in", "got_yes", "got_payment"]
        .into_iter()
        .map(|step| {
            let credit = steps.iter().find(|c| c.step == step);
            let holder = match credit {
                None => "nobody",
                Some(c) if c.entrepreneur_id == Some(me) => "you",
                Some(c) if c.entrepreneur_id.is_none() => "signal_story",
                Some(_) => "someone_else",
            };
            json!({
                "step": step,
                "holder": holder,
                "evidence": credit.map(|c| json!({
                    "kind": evidence_kind(&c.evidence),
                    "at": c.created_at,
                })),
            })
        })
        .collect();

    // Plan, what they pay now, and the last payment (this month or the one before).
    let billing = billing_of(&inputs, business);
    let plan_cents = billing.and_then(|b| {
        b.items
            .iter()
            .filter(|i| i.is_plan && !i.is_support && active_on(i, today))
            .max_by_key(|i| i.started_on)
            .map(|i| i.price_cents)
    });
    let they_pay_cents: i64 = billing.map_or(0, |b| {
        b.items
            .iter()
            .filter(|i| active_on(i, today))
            .map(|i| i.price_cents)
            .sum()
    });
    let mut last_payment = billing.and_then(|b| b.payments_in_month.iter().max().copied());
    if last_payment.is_none() {
        let previous =
            month_of(super::earnings::day_start(month_start) - chrono::Duration::days(1));
        let before = state
            .ports
            .facts
            .billing_for(previous, &[business])
            .await
            .map_err(|e| failed(&e, "client: last payment"))?;
        last_payment = before
            .iter()
            .flat_map(|b| b.payments_in_month.iter())
            .max()
            .copied();
    }
    let addons: Vec<Value> = store::active_addons_on(&mut conn, &[business])
        .await
        .map_err(|e| failed(&e, "client: add-ons"))?
        .into_iter()
        .map(|a| json!({ "kind": a.kind, "priceCents": a.price_cents, "startedOn": a.started_on }))
        .collect();
    let website = store::website_of(&mut conn, business)
        .await
        .map_err(|e| failed(&e, "client: website"))?
        .map(|w| json!({ "state": w.state, "host": w.live_host }));

    // Who looks after it.
    let open = store::open_assignments_on(&mut conn, &[business])
        .await
        .map_err(|e| failed(&e, "client: assignments"))?;
    let primary = open.iter().find(|a| a.kind == "primary");
    let looked_after_by = match primary {
        Some(a) if a.entrepreneur_id == Some(me) => json!({ "kind": "you" }),
        Some(a) => match a.entrepreneur_id {
            Some(person) => {
                let name = store::names_of(&mut conn, &[person])
                    .await
                    .map_err(|e| failed(&e, "client: supporter"))?
                    .into_iter()
                    .next()
                    .map(|(_, name)| name);
                json!({ "kind": "person", "name": name })
            }
            None => json!({ "kind": "signal_story" }),
        },
        None => json!({ "kind": "signal_story" }),
    };

    let notes = store::notes_of(&mut conn, business, me, NOTES_SHOWN)
        .await
        .map_err(|e| failed(&e, "client: notes"))?;
    let question = if access.looks_after() {
        question_of(&mut conn, business).await?
    } else {
        None
    };
    // The owner's first name only: the number leaves through the dial and nowhere else.
    let owner_first_name = card
        .contact_name
        .as_deref()
        .and_then(|n| n.split_whitespace().next())
        .map(str::to_owned);

    Ok(json!({
        "businessId": card.id,
        "name": card.name,
        "stage": card.stage,
        "location": card.location,
        "industry": card.industry_id,
        "ownerFirstName": owner_first_name,
        "clientSince": card.created_at,
        "looksAfter": access.looks_after(),
        "earn": {
            "percentBps": bps,
            "monthlyCents": money.monthly_cents,
            "thisMonthCents": money.this_month_cents,
        },
        "steps": step_rows,
        "plan": { "planCents": plan_cents, "theyPayCents": they_pay_cents, "addOns": addons },
        "lastPaymentOn": last_payment,
        "website": website,
        "lookedAfterBy": looked_after_by,
        "question": question,
        "lastNoteAt": notes.first().map(|n| n.created_at),
        "notes": notes.iter().map(|n| json!({ "id": n.id, "body": n.body, "at": n.created_at })).collect::<Vec<_>>(),
    }))
}

/// The waiting question of a client's thread, as the care list shows it.
async fn question_of(conn: &mut PgConnection, business: Uuid) -> Result<Option<Value>, Response> {
    let rows = store::questions_on(conn, &[business])
        .await
        .map_err(|e| failed(&e, "client: thread"))?;
    Ok(rows.into_iter().next().filter(|q| q.unanswered).map(|q| {
        json!({
            "waitingSince": q.last_heard_at,
            "text": q.last_question.as_deref().map(shown_question),
        })
    }))
}

// ---- notes ----------------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct NoteBody {
    body: String,
}

async fn add_note(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(business): Path<Uuid>,
    Json(note): Json<NoteBody>,
) -> Response {
    if let Err(refused) = me.require_status(&OPEN_TO) {
        return refused.into_response();
    }
    let body = note.body.trim();
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(e) => return failed(&e, "note: no connection"),
    };
    if let Err(response) = scoped(&mut conn, me.id, business).await {
        return response;
    }
    if body.is_empty() || body.chars().count() > NOTE_MAX_CHARS {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_note",
            "A note is between 1 and 4000 characters.",
        );
    }
    match store::insert_note(&mut conn, business, me.id, body).await {
        Ok(row) => (
            StatusCode::CREATED,
            Json(json!({ "id": row.id, "body": row.body, "at": row.created_at })),
        )
            .into_response(),
        Err(e) => failed(&e, "note: insert"),
    }
}

// ---- offer more -----------------------------------------------------------------------------

/// The add-ons a person may offer, in the order the board shows them.
const OFFERABLE: [&str; 5] = [
    "posting",
    "google_care",
    "whatsapp_assistant",
    "menu_orders",
    "ads",
];

/// The day the next charge falls on: the billing cycle day of this month, or of the next when it
/// has passed (a part month runs from today to that day).
pub(crate) fn next_cycle_day(today: NaiveDate, cycle_day: u32) -> NaiveDate {
    let this_month = today.with_day(cycle_day.clamp(1, 28)).unwrap_or(today);
    if today.day() <= cycle_day {
        this_month
    } else {
        super::earnings::next_month(today.with_day(1).unwrap_or(today))
            .with_day(cycle_day.clamp(1, 28))
            .unwrap_or(this_month)
    }
}

/// One offer line: what the add-on costs, what it earns this person, and what the owner pays first
/// (the part month, from the part month port: this module never divides by the month length) and
/// then.
pub(crate) fn offer_line(
    kind: &str,
    price_cents: i64,
    share_bps: u32,
    today: NaiveDate,
    part_month: &dyn PartMonthPort,
) -> Value {
    json!({
        "kind": kind,
        "priceCents": price_cents,
        "earnMoreCents": pct_bps(price_cents, share_bps),
        "firstPaymentCents": part_month.part_month_cents(price_cents, today),
        "thenCents": price_cents,
    })
}

async fn offer_more(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(business): Path<Uuid>,
) -> Response {
    if let Err(refused) = me.require_status(&OPEN_TO) {
        return refused.into_response();
    }
    match build_offer(&state, me.id, business).await {
        Ok(body) => Json(body).into_response(),
        Err(response) => response,
    }
}

async fn build_offer(
    state: &EntrepreneurState,
    me: Uuid,
    business: Uuid,
) -> Result<Value, Response> {
    let mut conn = state
        .pool
        .acquire()
        .await
        .map_err(|e| failed(&e, "offer: no connection"))?;
    let access = scoped(&mut conn, me, business).await?;
    if !access.looks_after() {
        return Err(error_response(
            StatusCode::FORBIDDEN,
            "not_looked_after",
            "You can offer more to the clients you look after.",
        ));
    }
    let now = state.clock.now();
    let today = johannesburg_day(now);
    let month_start = month_of(now);
    let cfg = Cfg::load(&mut conn)
        .await
        .map_err(|e| failed(&e, "offer: settings"))?;
    let credits = store::live_credits_on(&mut conn, &[business])
        .await
        .map_err(|e| failed(&e, "offer: credits"))?;
    let share_bps: u32 = credits
        .iter()
        .filter(|c| c.entrepreneur_id == me)
        .map(|c| step_bps(&cfg, &c.step))
        .sum();
    let billing = state
        .ports
        .facts
        .billing_for(month_start, &[business])
        .await
        .map_err(|e| failed(&e, "offer: billing"))?;
    let pays_now_cents: i64 = billing
        .iter()
        .flat_map(|b| b.items.iter())
        .filter(|i| active_on(i, today))
        .map(|i| i.price_cents)
        .sum();
    let bought: Vec<String> = store::active_addons_on(&mut conn, &[business])
        .await
        .map_err(|e| failed(&e, "offer: add-ons"))?
        .into_iter()
        .map(|a| a.kind)
        .collect();

    // The catalogue: the add-on prices are settings (`addons.<kind>.price_cents`), and an add-on
    // with no price setting yet is not offered.
    let price_keys: Vec<String> = OFFERABLE
        .iter()
        .map(|kind| format!("addons.{kind}.price_cents"))
        .filter(|key| registry::def(key).is_some())
        .collect();
    let stored: std::collections::HashMap<String, Value> =
        buzz_db::ss_p6::rules_settings::latest_many(&mut conn, &price_keys)
            .await
            .map_err(|e| failed(&e, "offer: prices"))?
            .into_iter()
            .map(|(key, _, value)| (key, value))
            .collect();
    let mut offers: Vec<Value> = Vec::new();
    for kind in OFFERABLE {
        let key = format!("addons.{kind}.price_cents");
        let Some(def) = registry::def(&key) else {
            continue;
        };
        if bought.iter().any(|b| b == kind) {
            continue;
        }
        let price = stored
            .get(&key)
            .unwrap_or(&def.default)
            .as_i64()
            .unwrap_or(0);
        if price <= 0 {
            continue;
        }
        offers.push(offer_line(
            kind,
            price,
            share_bps,
            today,
            state.ports.part_month.as_ref(),
        ));
    }
    let then_from = next_cycle_day(today, cfg.cycle_day);
    Ok(json!({
        "businessId": business,
        "paysNowCents": pays_now_cents,
        "shareBps": share_bps,
        "period": { "from": today, "to": then_from },
        "thenFrom": then_from,
        "addOns": offers,
    }))
}

// ---- dial -----------------------------------------------------------------------------------

async fn dial(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(business): Path<Uuid>,
) -> Response {
    if let Err(refused) = me.require_status(&OPEN_TO) {
        return refused.into_response();
    }
    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(e) => return failed(&e, "dial: no transaction"),
    };
    let access = match scoped(&mut tx, me.id, business).await {
        Ok(access) => access,
        Err(response) => return response,
    };
    if !access.looks_after() {
        return error_response(
            StatusCode::FORBIDDEN,
            "not_looked_after",
            "You can call the clients you look after.",
        );
    }
    let card = match store::cards(&mut tx, &[business]).await {
        Ok(cards) => cards.into_iter().next(),
        Err(e) => return failed(&e, "dial: card"),
    };
    let Some(wa_id) = card.and_then(|c| c.wa_id) else {
        return error_response(
            StatusCode::NOT_FOUND,
            "no_number",
            "We have no number for this client.",
        );
    };
    if let Err(e) = activity::record(
        &mut tx,
        Entry {
            actor: Actor::Entrepreneur(me.id),
            action: "number.revealed",
            target: Target::new("business", business),
            details: json!({ "via": "client" }),
        },
    )
    .await
    {
        return failed(&e, "dial: activity line");
    }
    if let Err(e) = tx.commit().await {
        return failed(&e, "dial: commit");
    }
    Json(json!({ "tel": format!("tel:+{wa_id}") })).into_response()
}

// ---- the care list --------------------------------------------------------------------------

async fn care_list(State(state): State<EntrepreneurState>, me: CurrentEntrepreneur) -> Response {
    if let Err(refused) = me.require_status(&OPEN_TO) {
        return refused.into_response();
    }
    match build_care(&state, me.id).await {
        Ok(body) => Json(body).into_response(),
        Err(response) => response,
    }
}

async fn build_care(state: &EntrepreneurState, me: Uuid) -> Result<Value, Response> {
    let mut conn = state
        .pool
        .acquire()
        .await
        .map_err(|e| failed(&e, "care: no connection"))?;
    let now = state.clock.now();
    let month_start = month_of(now);
    let today = johannesburg_day(now);
    let cfg = Cfg::load(&mut conn)
        .await
        .map_err(|e| failed(&e, "care: settings"))?;
    let open = store::open_assignments_of_person(&mut conn, me)
        .await
        .map_err(|e| failed(&e, "care: assignments"))?;
    let mut ids: Vec<Uuid> = open.iter().map(|a| a.business_id).collect();
    ids.sort();
    ids.dedup();
    let primary_count =
        i64::try_from(open.iter().filter(|a| a.kind == "primary").count()).unwrap_or(0);
    let max_clients = cfg.max_clients;
    let answer_hours = cfg.answer_hours;
    let support_cents = cfg.rules.support_cents;
    let inputs = load_for_businesses(
        &mut conn,
        state.ports.facts.as_ref(),
        cfg,
        month_start,
        &ids,
    )
    .await
    .map_err(|e: EarningsError| failed(&e, "care: billing"))?;
    let computed = compute_full(&inputs, Some(me));
    let cards = store::cards(&mut conn, &ids)
        .await
        .map_err(|e| failed(&e, "care: cards"))?;
    let questions = store::questions_on(&mut conn, &ids)
        .await
        .map_err(|e| failed(&e, "care: threads"))?;
    let covered: Vec<Uuid> = open.iter().filter_map(|a| a.covers_for).collect();
    let names: std::collections::HashMap<Uuid, String> = store::names_of(&mut conn, &covered)
        .await
        .map_err(|e| failed(&e, "care: names"))?
        .into_iter()
        .collect();

    let question_row = |business: Uuid| -> Value {
        let found = questions.iter().find(|q| q.business_id == business);
        let waiting = found.is_some_and(|q| q.unanswered);
        json!({
            "questionsWaiting": i64::from(waiting),
            "waitingSince": found.filter(|q| q.unanswered).map(|q| q.last_heard_at),
            "lastQuestion": found.filter(|q| q.unanswered).and_then(|q| q.last_question.as_deref()).map(shown_question),
        })
    };
    let name_of = |business: Uuid| -> Option<&str> {
        cards
            .iter()
            .find(|c| c.id == business)
            .map(|c| c.name.as_str())
    };

    let mut rows: Vec<Value> = Vec::new();
    let mut cover_rows: Vec<Value> = Vec::new();
    for assignment in &open {
        let business = assignment.business_id;
        let mut row = question_row(business);
        row["businessId"] = json!(business);
        row["name"] = json!(name_of(business));
        if assignment.kind == "primary" {
            row["youEarnCents"] = json!(support_cents);
            rows.push(row);
            continue;
        }
        let absent_person = assignment.covers_for;
        let absent_monthly = absent_person
            .and_then(|p| computed.full_monthly.get(&(business, p)).copied())
            .unwrap_or(0);
        let per_day = cover::pay(
            absent_monthly,
            CoveredBy::Another,
            inputs.cfg.rules.month_days,
        );
        let mine: Vec<&super::earnings::Line> = computed
            .lines
            .get(&me)
            .map(|lines| {
                lines
                    .iter()
                    .filter(|l| l.business_id == business && l.kind == LineKind::Cover)
                    .collect()
            })
            .unwrap_or_default();
        let days_so_far: usize = mine
            .iter()
            .map(|l| l.basis["days"].as_array().map_or(0, Vec::len))
            .sum();
        let so_far: i64 = mine.iter().map(|l| l.cents).sum();
        row["coveringFor"] =
            json!(absent_person.map(|id| json!({ "id": id, "name": names.get(&id) })));
        row["until"] = json!(absent_person.and_then(|p| absence_ends(&inputs, p, today)));
        row["perDayCents"] = json!(per_day);
        row["daysSoFar"] = json!(days_so_far);
        row["soFarCents"] = json!(so_far);
        cover_rows.push(row);
    }
    let by_name = |a: &Value, b: &Value| a["name"].as_str().cmp(&b["name"].as_str());
    rows.sort_by(by_name);
    cover_rows.sort_by(by_name);
    Ok(json!({
        "room": (max_clients - primary_count).max(0),
        "maxClients": max_clients,
        "answerWithinHours": answer_hours,
        "rows": rows,
        "cover": cover_rows,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_hidden_in_every_spelling_and_plain_text_is_left_alone() {
        // One case per spelling (ruling R206): the shared list the detector test also runs.
        for spelling in NUMBER_SPELLINGS {
            let text = format!("call {spelling} please");
            let hidden = hide_numbers(&text);
            assert_eq!(hidden, "call [number hidden] please", "{text}");
        }
        for text in [
            "call 0027825550171 please",
            "call (082) 555.0171 please",
            "call +27825550171 please",
        ] {
            let hidden = hide_numbers(text);
            assert_eq!(hidden, "call [number hidden] please", "{text}");
        }
        for text in [
            "R1,500 a month",
            "10 December, 2026",
            "Can I get a page for my second branch?",
        ] {
            assert_eq!(hide_numbers(text), text);
        }
    }

    /// A person with all three steps holds 30 percent: R500 earns R150, R300 earns R90, R500 earns
    /// R150, and a person with two steps (20 percent) earns R100, R60, R100.
    #[test]
    fn earn_more_numbers_for_thirty_percent() {
        let (_, fakes) = super::super::ports::Ports::fakes();
        let on = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let earned = |price: i64, bps: u32| {
            offer_line("posting", price, bps, on, &fakes.part_month)["earnMoreCents"]
                .as_i64()
                .unwrap()
        };
        assert_eq!(
            [
                earned(50_000, 3000),
                earned(30_000, 3000),
                earned(50_000, 3000)
            ],
            [15_000, 9_000, 15_000]
        );
        assert_eq!(
            [
                earned(50_000, 2000),
                earned(30_000, 2000),
                earned(50_000, 2000)
            ],
            [10_000, 6_000, 10_000]
        );
        // Half cents round up (ruling 1): 30 percent of R0.05 is 1.5c, so 2c.
        assert_eq!(earned(5, 3000), 2);
        assert_eq!(earned(50_000, 0), 0);
    }

    #[test]
    fn the_next_cycle_day_is_this_month_until_it_has_passed() {
        let day = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        assert_eq!(next_cycle_day(day(12, 8), 25), day(12, 25));
        assert_eq!(next_cycle_day(day(12, 25), 25), day(12, 25));
        assert_eq!(
            next_cycle_day(day(12, 26), 25),
            NaiveDate::from_ymd_opt(2027, 1, 25).unwrap()
        );
    }

    #[test]
    fn the_cursor_round_trips() {
        let id = Uuid::new_v4();
        assert_eq!(parse_cursor(&format!("800:{id}")), Some((800, id)));
        assert_eq!(parse_cursor("nope"), None);
    }
}
