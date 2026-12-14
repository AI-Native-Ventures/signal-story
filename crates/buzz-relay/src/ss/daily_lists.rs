//! The daily offer list: prepare it, review it, approve it (P2-T26).
//!
//! One list per sending number per send day. The day before, at `outreach.list_ready_time`
//! (16:00 Johannesburg) the scheduler step [`tick`] makes tomorrow's list for every sending number
//! that is not paused ([`prepare`]): the rules put the best candidates on it and a
//! `messenger_prepare_list` job (origin: the rule `list_ready`) asks the Messenger to clean the
//! names. The Messenger's tools are in [`super::list_candidates`]. When it submits, the list needs
//! an admin's ok. Nothing is ever sent without it: only [`approve`] queues messages, and a list
//! nobody approved by the end of its send window becomes `missed` (the same step does that).
//!
//! Candidates come from rules only: accepted leads in NotContacted with a WhatsApp number, not on
//! the stop list, not on another open list, fit at or above `outreach.min_fit_score` (0 is off),
//! best fit first, at most the number's `daily_new_chat_cap`. The agent can keep or drop a
//! candidate and clean its names; it can never add a business.
//!
//! Routes (all `ApproveDailyList`):
//! * `GET /api/ss/lists?date=` the day's lists (one per number; the day is today in Johannesburg
//!   when not given), each with its number, template and Meta status, count, cost, window and gap.
//! * `GET /api/ss/lists/{id}?sort=fit&cursor=&limit=` one list and a page of its offers, best fit
//!   first. An offer never carries a number.
//! * `POST /api/ss/lists/{id}/remove { businessId }` takes one offer off (while the list needs an
//!   ok or is on hold).
//! * `POST /api/ss/lists/{id}/hold` puts the list on hold.
//! * `POST /api/ss/lists/{id}/approve { expectedCount }`: [`approve`].
//!
//! [`approve`] runs in one transaction on the locked list: it re-checks every offer against the stop
//! list (an offer whose number was stopped after the list was drawn up becomes `held_by_stop` and
//! gets no message), needs the template Approved (`409 template_not_approved`), the number not
//! paused (`409 number_paused`) and `expectedCount` equal to the offers on the list now (`409
//! list_changed`, so a list that changed after the admin looked is never approved); it costs
//! offers x `outreach.offer_cost_cents`, plans the send times with the pacing rule, and queues one
//! Colony `whatsapp_messages` row per offer in state `queued`. Approving twice is a 200 that does
//! nothing the second time; two admins approving together queue each offer once.
//!
//! The send times are planned (first and last are returned and logged) but not stored per row:
//! Colony's sender paces every queued row itself against the window, the gap and the cap, and its
//! `send_after` column means "send now". See `buzz_db::ss_daily_lists` for the cost shapes.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, FixedOffset, NaiveDate, NaiveTime, Offset, TimeZone, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use buzz_core::ss::clock::Clock;
use buzz_core::ss::jobs::JobInputs;
use buzz_core::ss::number_filter::strip_numbers;
use buzz_core::ss::pacing::{plan, Window};
use buzz_core::ss::roles::Permission;
use buzz_core::ss::settings_p2::parse_hhmm;
use buzz_db::ss_daily_lists::{self as store, ListRow, NumberRow, OfferMessage};

use super::activity::{self, Actor, Entry, Target};
use super::jobs::{self, JobSpec, Origin};
use super::permission::{require, ApiError, CurrentAdmin};
use super::settings;
use super::stop_list;
use crate::whatsapp::policy::{render_template, template_slot_count};

/// The activity lines this module writes. The activity log refuses a name it does not know.
pub const ACTIONS: [&str; 6] = [
    "list.prepared",
    "list.ready",
    "list.item_removed",
    "list.held",
    "list.approved",
    "list.missed",
];

/// A list's id.
pub type ListId = Uuid;

/// The template every first offer uses, and its language.
pub const FIRST_OFFER_TEMPLATE: &str = "first_offer";
/// The language of the first offer template.
pub const FIRST_OFFER_LANGUAGE: &str = "en";

/// The most items one list holds (a number's cap is at most 1,000).
pub const MAX_ITEMS: i64 = 1_000;
/// Rows in a page of offers when the caller does not say.
pub const DEFAULT_LIMIT: i64 = 50;
/// The most rows one page may hold.
pub const MAX_LIMIT: i64 = 200;
/// The largest request body a list route reads.
const MAX_BODY_BYTES: usize = 16 * 1024;

/// The lock the scheduler step runs under, so one relay machine makes the lists.
const TICK_LOCK: &str = "ss.daily_lists.tick";
/// How often the relay runs [`tick`].
pub const TICK_EVERY: std::time::Duration = std::time::Duration::from_secs(60);

/// What the routes hold.
#[derive(Clone)]
pub struct DailyListsState {
    /// The relay's database pool, running as `ss_app`.
    pub pool: PgPool,
    /// Where "now" comes from (the relay's clock, the test clock on dev and canary).
    pub clock: Arc<dyn Clock>,
}

impl axum::extract::FromRef<DailyListsState> for PgPool {
    fn from_ref(state: &DailyListsState) -> PgPool {
        state.pool.clone()
    }
}

// ---- Johannesburg time ---------------------------------------------------------------------

/// South Africa is UTC+2 all year (no daylight saving), the same fixed day `jobs.rs` counts in.
fn johannesburg() -> FixedOffset {
    FixedOffset::east_opt(2 * 3600).unwrap_or_else(|| Utc.fix())
}

/// The Johannesburg date of an instant.
pub fn local_date(at: DateTime<Utc>) -> NaiveDate {
    at.with_timezone(&johannesburg()).date_naive()
}

fn local_time(at: DateTime<Utc>) -> NaiveTime {
    at.with_timezone(&johannesburg()).time()
}

/// The instant a Johannesburg wall-clock time on `date` is.
fn at_local(date: NaiveDate, time: NaiveTime) -> DateTime<Utc> {
    johannesburg()
        .from_local_datetime(&date.and_time(time))
        .earliest()
        .map(|t| t.with_timezone(&Utc))
        .unwrap_or_else(|| date.and_time(time).and_utc() - Duration::hours(2))
}

fn hhmm_time(text: &str, fallback: NaiveTime) -> NaiveTime {
    parse_hhmm(text)
        .and_then(|m| NaiveTime::from_hms_opt(u32::from(m / 60), u32::from(m % 60), 0))
        .unwrap_or(fallback)
}

// ---- errors --------------------------------------------------------------------------------

/// Why a list call was refused or failed.
#[derive(Debug)]
pub enum ListError {
    /// There is no such list.
    NoSuchList,
    /// There is no such sending number.
    NoSuchNumber,
    /// The sending number is paused.
    NumberPaused,
    /// The template is not Approved by Meta for this number's account.
    TemplateNotApproved,
    /// The template has a number of slots the offer cannot fill.
    TemplateNotSupported,
    /// The list is not in a state this call works on.
    NotReady(String),
    /// The list's send window is over.
    Missed,
    /// The list has nothing to send.
    Empty,
    /// The admin saw another count than the list holds now.
    Changed {
        /// How many offers are on the list now.
        current: i64,
    },
    /// The business is not on this list.
    NotOnList,
    /// The database failed.
    Database(sqlx::Error),
    /// The activity line could not be written.
    Activity(activity::ActivityError),
    /// A setting could not be read.
    Setting(String),
    /// The request was refused before the list was looked at (not allowed, not signed in).
    Api(ApiError),
}

impl From<ApiError> for ListError {
    fn from(e: ApiError) -> Self {
        ListError::Api(e)
    }
}

impl From<sqlx::Error> for ListError {
    fn from(e: sqlx::Error) -> Self {
        ListError::Database(e)
    }
}

impl From<activity::ActivityError> for ListError {
    fn from(e: activity::ActivityError) -> Self {
        ListError::Activity(e)
    }
}

impl From<settings::SettingError> for ListError {
    fn from(e: settings::SettingError) -> Self {
        match e {
            settings::SettingError::Database(e) => ListError::Database(e),
            other => ListError::Setting(other.to_string()),
        }
    }
}

fn conflict(code: &'static str, message: &'static str, extra: Value) -> Response {
    let mut body = json!({"error": code, "message": message});
    if let (Some(map), Value::Object(extra)) = (body.as_object_mut(), extra) {
        map.extend(extra);
    }
    (StatusCode::CONFLICT, Json(body)).into_response()
}

impl IntoResponse for ListError {
    fn into_response(self) -> Response {
        match self {
            ListError::NoSuchList | ListError::NoSuchNumber => {
                ApiError::not_found().into_response()
            }
            ListError::NotOnList => (
                StatusCode::NOT_FOUND,
                Json(json!({
                    "error": "not_on_list",
                    "message": "That business is not on this list.",
                })),
            )
                .into_response(),
            ListError::NumberPaused => {
                conflict("number_paused", "This sending number is paused.", json!({}))
            }
            ListError::TemplateNotApproved => conflict(
                "template_not_approved",
                "Meta has not approved the first offer template for this number.",
                json!({}),
            ),
            ListError::TemplateNotSupported => conflict(
                "template_not_supported",
                "The first offer template does not take the details this list has.",
                json!({}),
            ),
            ListError::NotReady(status) => conflict(
                "list_not_ready",
                "This list cannot do that in its current state.",
                json!({"status": status}),
            ),
            ListError::Missed => conflict(
                "list_missed",
                "The send window for this list is over.",
                json!({}),
            ),
            ListError::Empty => conflict(
                "list_empty",
                "There is nothing on this list to send.",
                json!({}),
            ),
            ListError::Changed { current } => conflict(
                "list_changed",
                "The list changed after you looked. Review it again.",
                json!({"currentCount": current}),
            ),
            ListError::Database(e) => ApiError::from(e).into_response(),
            ListError::Activity(e) => ApiError::from(e).into_response(),
            ListError::Api(e) => e.into_response(),
            ListError::Setting(e) => {
                tracing::error!(error = %e, "daily list setting could not be read");
                ApiError::internal().into_response()
            }
        }
    }
}

async fn setting(conn: &mut PgConnection, key: &str) -> Result<Value, ListError> {
    Ok(settings::get_conn(conn, key).await?)
}

async fn setting_i64(conn: &mut PgConnection, key: &str, fallback: i64) -> Result<i64, ListError> {
    Ok(setting(conn, key).await?.as_i64().unwrap_or(fallback))
}

async fn setting_time(
    conn: &mut PgConnection,
    key: &str,
    fallback: NaiveTime,
) -> Result<NaiveTime, ListError> {
    let value = setting(conn, key).await?;
    Ok(hhmm_time(value.as_str().unwrap_or_default(), fallback))
}

fn eight() -> NaiveTime {
    NaiveTime::from_hms_opt(8, 0, 0).unwrap_or(NaiveTime::MIN)
}

fn eighteen() -> NaiveTime {
    NaiveTime::from_hms_opt(18, 0, 0).unwrap_or(NaiveTime::MIN)
}

fn sixteen() -> NaiveTime {
    NaiveTime::from_hms_opt(16, 0, 0).unwrap_or(NaiveTime::MIN)
}

// ---- prepare -------------------------------------------------------------------------------

/// Make the list for `send_date` and one sending number, and ask the Messenger to review it.
///
/// The list for a day and number exists once: a second call finds the first and does nothing. The
/// rules put the best candidates on it (see the module text); with none, the list is made
/// `cancelled` and no job is queued. `now` is the clock's (calendar rules never read the system
/// time). Phase 6 hooks this function.
pub async fn prepare(
    tx: &mut PgConnection,
    sending_number: Uuid,
    send_date: NaiveDate,
    now: DateTime<Utc>,
) -> Result<ListId, ListError> {
    let number = store::number(tx, sending_number)
        .await?
        .ok_or(ListError::NoSuchNumber)?;
    // A paused number gets no list, whoever calls (the scheduler step skips it too).
    if number.paused {
        return Err(ListError::NumberPaused);
    }
    if let Some(existing) = store::find(tx, send_date, number.id).await? {
        return Ok(existing.id);
    }
    let Some(list_id) = store::insert(tx, send_date, number.id, FIRST_OFFER_TEMPLATE).await? else {
        // Another machine made it between our look and our insert.
        return store::find(tx, send_date, number.id)
            .await?
            .map(|l| l.id)
            .ok_or(ListError::NoSuchList);
    };
    let min_fit = i16::try_from(setting_i64(tx, "outreach.min_fit_score", 0).await?).unwrap_or(0);
    let cap = i64::from(number.daily_new_chat_cap).clamp(0, MAX_ITEMS);
    let candidates = if cap == 0 {
        0
    } else {
        store::prepare_items(tx, list_id, cap, min_fit).await?
    };
    if candidates == 0 {
        store::set_status(tx, list_id, "cancelled").await?;
    } else {
        jobs::enqueue(
            tx,
            JobSpec {
                inputs: JobInputs::MessengerPrepareList { list_id },
                dedupe_key: format!("list:{list_id}:prepare"),
                run_after: now,
                business_id: None,
                campaign_id: None,
            },
            Origin::Rule("list_ready"),
        )
        .await?;
    }
    activity::record(
        tx,
        Entry {
            actor: Actor::system(),
            action: "list.prepared",
            target: Target::new("list", list_id),
            details: json!({
                "sendDate": send_date.to_string(),
                "numberId": number.id,
                "candidates": candidates,
            }),
        },
    )
    .await?;
    Ok(list_id)
}

// ---- approve -------------------------------------------------------------------------------

/// What an approval did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    /// The list.
    pub list_id: ListId,
    /// Messages queued.
    pub queued: i64,
    /// Offers held back because their number is on the stop list now.
    pub held_by_stop: i64,
    /// Offers left out because their business is no longer a candidate (it moved on, or lost its
    /// number).
    pub blocked: i64,
    /// What the queued offers cost, in cents.
    pub cost_cents: i64,
    /// When the first queued offer is planned to go.
    pub first_send_at: Option<DateTime<Utc>>,
    /// When the last queued offer is planned to go.
    pub last_send_at: Option<DateTime<Utc>>,
    /// The list was already approved: nothing was done this time.
    pub already_approved: bool,
}

impl Approval {
    fn json(&self) -> Value {
        json!({
            "listId": self.list_id,
            "status": "approved",
            "queued": self.queued,
            "heldByStop": self.held_by_stop,
            "blocked": self.blocked,
            "costCents": self.cost_cents,
            "firstSendAt": self.first_send_at.map(rfc3339),
            "lastSendAt": self.last_send_at.map(rfc3339),
            "alreadyApproved": self.already_approved,
        })
    }
}

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// A seed for the send plan that is the same for the same list.
fn plan_seed(list_id: Uuid) -> u64 {
    let (hi, lo) = list_id.as_u64_pair();
    hi ^ lo
}

/// Approve a list: one transaction, the list locked. See the module text for every check.
/// `expected_count` is what the admin saw; `now` is the clock's. Phase 6 hooks this function.
pub async fn approve(
    tx: &mut PgConnection,
    list_id: ListId,
    actor: Actor,
    expected_count: i64,
    now: DateTime<Utc>,
) -> Result<Approval, ListError> {
    let list = store::get_for_update(tx, list_id)
        .await?
        .ok_or(ListError::NoSuchList)?;
    if matches!(list.status.as_str(), "approved" | "sending" | "done") {
        let counts = store::counts(tx, list_id).await?;
        return Ok(Approval {
            list_id,
            queued: counts.queued,
            held_by_stop: counts.held_by_stop,
            blocked: counts.blocked,
            cost_cents: list.cost_cents,
            first_send_at: None,
            last_send_at: None,
            already_approved: true,
        });
    }
    // A held list may still be approved by an admin (the hold freezes the agent's edits, not
    // the admin's; the expected-count check still guards it). Pinned by
    // `money_role_and_signed_out_are_refused`.
    if !matches!(list.status.as_str(), "needs_ok" | "held") {
        return Err(ListError::NotReady(list.status));
    }
    let send_start = setting_time(tx, "outreach.send_start", eight()).await?;
    let send_end = setting_time(tx, "outreach.send_end", eighteen()).await?;
    if now >= at_local(list.send_date, send_end) {
        return Err(ListError::Missed);
    }
    let number = store::number(tx, list.whatsapp_connection_id)
        .await?
        .ok_or(ListError::NoSuchNumber)?;
    if number.paused {
        return Err(ListError::NumberPaused);
    }
    let template = store::template(
        tx,
        &number.waba_id,
        &list.template_name,
        FIRST_OFFER_LANGUAGE,
    )
    .await?
    .filter(|t| t.status.eq_ignore_ascii_case("APPROVED"))
    .ok_or(ListError::TemplateNotApproved)?;
    let slots = template_slot_count(&template.body);
    if slots > 2 {
        return Err(ListError::TemplateNotSupported);
    }

    let kept = store::kept_items(tx, list_id).await?;
    let current = kept.len() as i64;
    if current != expected_count {
        return Err(ListError::Changed { current });
    }
    if kept.is_empty() {
        return Err(ListError::Empty);
    }

    // The stop list, checked now: a number stopped after the list was drawn up gets no message.
    let numbers: Vec<&str> = kept.iter().filter_map(|k| k.wa_id.as_deref()).collect();
    let stopped_numbers = stop_list::contains_any(tx, &numbers).await?;
    let ids: Vec<Uuid> = kept.iter().map(|k| k.business_id).collect();
    let stopped_businesses = store::stopped_by_business(tx, &ids).await?;
    let mut held: Vec<Uuid> = Vec::new();
    let mut blocked: Vec<Uuid> = Vec::new();
    let mut offers: Vec<OfferMessage> = Vec::new();
    for item in &kept {
        let (Some(wa_id), Some(owner)) = (item.wa_id.as_deref(), item.owner_first_name.as_deref())
        else {
            blocked.push(item.business_id);
            continue;
        };
        if !item.still_a_candidate {
            blocked.push(item.business_id);
            continue;
        }
        if stopped_numbers.contains(wa_id) || stopped_businesses.contains(&item.business_id) {
            held.push(item.business_id);
            continue;
        }
        let params: Vec<String> = match slots {
            0 => Vec::new(),
            1 => vec![owner.to_owned()],
            _ => vec![owner.to_owned(), item.display_name.clone()],
        };
        let Ok(body) = render_template(&template.body, &params) else {
            blocked.push(item.business_id);
            continue;
        };
        offers.push(OfferMessage {
            id: Uuid::new_v4(),
            business_id: item.business_id,
            wa_id: wa_id.to_owned(),
            display_name: item.display_name.clone(),
            body,
            params,
            idempotency_key: format!("list:{list_id}:{}", item.business_id),
        });
    }

    let queued_pairs = store::insert_offer_messages(
        tx,
        number.id,
        &list.template_name,
        FIRST_OFFER_LANGUAGE,
        &offers,
        now,
    )
    .await?;
    let (business_ids, message_ids): (Vec<Uuid>, Vec<Uuid>) = queued_pairs.into_iter().unzip();
    store::mark_queued(tx, list_id, &business_ids, &message_ids).await?;
    store::set_item_state(tx, list_id, &held, "held_by_stop").await?;
    store::set_item_state(tx, list_id, &blocked, "blocked").await?;

    let queued = business_ids.len() as i64;
    let offer_cost = setting_i64(tx, "outreach.offer_cost_cents", 150).await?;
    let cost_cents = queued.saturating_mul(offer_cost);
    let by = match &actor {
        Actor::Person(id) => *id,
        other => other.admin_id().unwrap_or(Uuid::nil()),
    };
    store::set_approved(
        tx,
        list_id,
        by,
        now,
        i32::try_from(queued).unwrap_or(i32::MAX),
        cost_cents,
    )
    .await?;

    // When the offers are planned to go: the pacing rule over the window and the gap.
    let gap_min = setting_i64(tx, "outreach.gap_min_seconds", 180).await?;
    let gap_max = setting_i64(tx, "outreach.gap_max_seconds", 360).await?;
    let times = plan(
        now,
        Window {
            start: send_start,
            end: send_end,
        },
        (gap_min, gap_max),
        0,
        u32::try_from(number.daily_new_chat_cap).unwrap_or(0),
        usize::try_from(queued).unwrap_or(0),
        plan_seed(list_id),
    );
    let (first_send_at, last_send_at) = (times.first().copied(), times.last().copied());

    activity::record(
        tx,
        Entry {
            actor,
            action: "list.approved",
            target: Target::new("list", list_id),
            details: json!({
                "queued": queued,
                "heldByStop": held.len(),
                "blocked": blocked.len(),
                "costCents": cost_cents,
                "expectedCount": expected_count,
                "firstSendAt": first_send_at.map(rfc3339),
                "lastSendAt": last_send_at.map(rfc3339),
            }),
        },
    )
    .await?;
    Ok(Approval {
        list_id,
        queued,
        held_by_stop: held.len() as i64,
        blocked: blocked.len() as i64,
        cost_cents,
        first_send_at,
        last_send_at,
        already_approved: false,
    })
}

// ---- the scheduler step --------------------------------------------------------------------

/// What one tick did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TickReport {
    /// Lists made for tomorrow.
    pub prepared: u32,
    /// Lists that became missed.
    pub missed: u32,
}

/// The scheduler step: from `outreach.list_ready_time` (Johannesburg) make tomorrow's list for every
/// sending number that is not paused, and mark every unapproved list whose send window is over as
/// missed. Safe to run on every relay machine at once (one takes the advisory lock, the others do
/// nothing) and as often as you like (a number already has its list). Reads the clock, never the
/// system time.
pub async fn tick(pool: &PgPool, clock: &dyn Clock) -> Result<TickReport, ListError> {
    let now = clock.now();
    let mut tx = pool.begin().await?;
    let locked: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(TICK_LOCK)
            .fetch_one(&mut *tx)
            .await?;
    if !locked {
        return Ok(TickReport::default());
    }
    let mut report = TickReport::default();
    let today = local_date(now);

    let ready = setting_time(&mut tx, "outreach.list_ready_time", sixteen()).await?;
    if local_time(now) >= ready {
        let tomorrow = today.succ_opt().unwrap_or(today);
        for number in store::numbers(&mut tx).await? {
            if number.paused || number.daily_new_chat_cap <= 0 {
                continue;
            }
            if store::find(&mut tx, tomorrow, number.id).await?.is_some() {
                continue;
            }
            // A number paused between the snapshot above and prepare's re-read is skipped,
            // not a failed tick: the lists already prepared in this transaction stand, and
            // the next tick sees the pause in its snapshot.
            match prepare(&mut tx, number.id, tomorrow, now).await {
                Ok(_) => report.prepared += 1,
                Err(ListError::NumberPaused) => continue,
                Err(e) => return Err(e),
            }
        }
    }

    // A list nobody approved by the end of its send window is missed. Lists dated before
    // `over_before` are over: today's too once today's window has ended.
    let send_end = setting_time(&mut tx, "outreach.send_end", eighteen()).await?;
    let over_before = if now >= at_local(today, send_end) {
        today.succ_opt().unwrap_or(today)
    } else {
        today
    };
    for (list_id, send_date) in store::mark_missed(&mut tx, over_before).await? {
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::system(),
                action: "list.missed",
                target: Target::new("list", list_id),
                details: json!({"sendDate": send_date.to_string()}),
            },
        )
        .await?;
        report.missed += 1;
    }
    tx.commit().await?;
    Ok(report)
}

// ---- views ---------------------------------------------------------------------------------

/// Meta's template status in the words the board uses.
fn template_status_word(status: Option<&str>) -> &'static str {
    match status.map(str::to_ascii_uppercase).as_deref() {
        Some("APPROVED") => "Approved",
        Some("PENDING") | Some("IN_APPEAL") => "In review",
        Some("REJECTED") => "Rejected",
        Some("PAUSED") => "Paused",
        Some("DISABLED") => "Disabled",
        Some(_) | None => "Not found",
    }
}

fn minutes_text(seconds: i64) -> i64 {
    (seconds + 30) / 60
}

async fn header(conn: &mut PgConnection, list: &ListRow) -> Result<Value, ListError> {
    let number: Option<NumberRow> = store::number(conn, list.whatsapp_connection_id).await?;
    let template = match &number {
        Some(n) => {
            store::template(conn, &n.waba_id, &list.template_name, FIRST_OFFER_LANGUAGE).await?
        }
        None => None,
    };
    let counts = store::counts(conn, list.id).await?;
    let offer_cost = setting_i64(conn, "outreach.offer_cost_cents", 150).await?;
    let start = setting(conn, "outreach.send_start").await?;
    let end = setting(conn, "outreach.send_end").await?;
    let gap_min = setting_i64(conn, "outreach.gap_min_seconds", 180).await?;
    let gap_max = setting_i64(conn, "outreach.gap_max_seconds", 360).await?;
    // The count an admin approves: the kept offers while the list waits, the queued ones after.
    let count = i64::from(list.item_count);
    let cost = if matches!(list.status.as_str(), "approved" | "sending" | "done") {
        list.cost_cents
    } else {
        count.saturating_mul(offer_cost)
    };
    Ok(json!({
        "id": list.id,
        "date": list.send_date.to_string(),
        "status": list.status,
        "count": count,
        "costCents": cost,
        "heldBack": counts.held_by_stop,
        "queued": counts.queued,
        "number": number.as_ref().map(|n| json!({
            "id": n.id,
            "name": format!("Number {}", n.ordinal),
            "brand": n.verified_name,
            "paused": n.paused,
        })),
        "template": {
            "name": list.template_name,
            "language": FIRST_OFFER_LANGUAGE,
            "status": template_status_word(template.as_ref().map(|t| t.status.as_str())),
        },
        "startsAt": start,
        "endsAt": end,
        "gapMinMinutes": minutes_text(gap_min),
        "gapMaxMinutes": minutes_text(gap_max),
        "checkedAgainstStopList": true,
        "approvedAt": list.approved_at.map(rfc3339),
        "createdAt": rfc3339(list.created_at),
    }))
}

fn item_json(row: &store::ItemRow, strong: i64) -> Value {
    json!({
        "businessId": row.business_id,
        "position": row.position,
        "name": strip_numbers(&row.display_name),
        "ownerFirstName": row.owner_first_name,
        "fit": row.fit_at_prep,
        "fitLabel": match row.fit_at_prep {
            Some(score) if i64::from(score) >= strong => "strong",
            Some(_) => "possible",
            None => "unscored",
        },
        "why": strip_numbers(&row.why),
        "note": row.note.as_deref().map(strip_numbers),
        "state": row.state,
    })
}

fn encode_cursor(fit: Option<i16>, id: Uuid) -> String {
    format!("{}.{id}", fit.unwrap_or(-1))
}

fn decode_cursor(text: &str) -> Option<(i16, Uuid)> {
    let (fit, id) = text.split_once('.')?;
    let fit: i16 = fit.parse().ok()?;
    ((-1..=100).contains(&fit)).then_some(())?;
    Some((fit, Uuid::try_parse(id).ok()?))
}

// ---- routes --------------------------------------------------------------------------------

#[derive(Deserialize)]
struct DateQuery {
    date: Option<String>,
}

async fn lists_on_day(
    State(st): State<DailyListsState>,
    me: CurrentAdmin,
    Query(q): Query<DateQuery>,
) -> Result<Response, ListError> {
    require(&me, Permission::ApproveDailyList)?;
    let date = match q.date.as_deref() {
        None | Some("") => local_date(st.clock.now()),
        Some(text) => match NaiveDate::parse_from_str(text, "%Y-%m-%d") {
            Ok(date) => date,
            Err(_) => {
                return Ok(ApiError::bad_request(
                    "invalid_field",
                    "The date is written 2026-12-11.",
                )
                .into_response())
            }
        },
    };
    let mut conn = st.pool.acquire().await?;
    let mut views = Vec::new();
    for list in store::lists_on(&mut conn, date).await? {
        views.push(header(&mut conn, &list).await?);
    }
    Ok(Json(json!({"date": date.to_string(), "lists": views})).into_response())
}

#[derive(Deserialize)]
struct ItemsQuery {
    sort: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}

async fn one_list(
    State(st): State<DailyListsState>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
    Query(q): Query<ItemsQuery>,
) -> Result<Response, ListError> {
    require(&me, Permission::ApproveDailyList)?;
    if !matches!(q.sort.as_deref(), None | Some("") | Some("fit")) {
        return Ok(
            ApiError::bad_request("invalid_field", "Offers are sorted by fit.").into_response(),
        );
    }
    let after = match q.cursor.as_deref() {
        None | Some("") => None,
        Some(c) => match decode_cursor(c) {
            Some(after) => Some(after),
            None => {
                return Ok(ApiError::bad_request(
                    "bad_cursor",
                    "That page marker is not one we gave you.",
                )
                .into_response())
            }
        },
    };
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let mut conn = st.pool.acquire().await?;
    let list = store::get(&mut conn, id)
        .await?
        .ok_or(ListError::NoSuchList)?;
    let strong = setting_i64(&mut conn, "discovery.strong_fit_min", 85).await?;
    let mut rows = store::items_page(&mut conn, id, after, limit + 1).await?;
    let next = if rows.len() as i64 > limit {
        rows.truncate(limit as usize);
        rows.last()
            .map(|r| encode_cursor(r.fit_at_prep, r.business_id))
    } else {
        None
    };
    let mut view = header(&mut conn, &list).await?;
    if let Some(map) = view.as_object_mut() {
        map.insert(
            "items".to_owned(),
            Value::Array(rows.iter().map(|r| item_json(r, strong)).collect()),
        );
        map.insert("nextCursor".to_owned(), json!(next));
    }
    Ok(Json(view).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RemoveBody {
    business_id: Uuid,
}

async fn remove(
    State(st): State<DailyListsState>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, ListError> {
    require(&me, Permission::ApproveDailyList)?;
    let Ok(body) = serde_json::from_slice::<RemoveBody>(&body) else {
        return Ok(ApiError::bad_request("bad_body", "Send { businessId }.").into_response());
    };
    let mut tx = st.pool.begin().await?;
    let list = store::get_for_update(&mut tx, id)
        .await?
        .ok_or(ListError::NoSuchList)?;
    if !matches!(list.status.as_str(), "needs_ok" | "held") {
        return Err(ListError::NotReady(list.status));
    }
    let changed = store::remove_item(&mut tx, id, body.business_id)
        .await?
        .ok_or(ListError::NotOnList)?;
    if changed {
        let kept = store::count_state(&mut tx, id, "kept").await?;
        store::set_count(&mut tx, id, i32::try_from(kept).unwrap_or(i32::MAX)).await?;
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: "list.item_removed",
                target: Target::new("list", id),
                details: json!({"businessId": body.business_id, "count": kept}),
            },
        )
        .await?;
    }
    let list = store::get(&mut tx, id)
        .await?
        .ok_or(ListError::NoSuchList)?;
    let view = header(&mut tx, &list).await?;
    tx.commit().await?;
    Ok(Json(view).into_response())
}

async fn hold(
    State(st): State<DailyListsState>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
) -> Result<Response, ListError> {
    require(&me, Permission::ApproveDailyList)?;
    let mut tx = st.pool.begin().await?;
    let list = store::get_for_update(&mut tx, id)
        .await?
        .ok_or(ListError::NoSuchList)?;
    match list.status.as_str() {
        "held" => {}
        "needs_ok" => {
            store::set_status(&mut tx, id, "held").await?;
            activity::record(
                &mut tx,
                Entry {
                    actor: Actor::admin(me.id),
                    action: "list.held",
                    target: Target::new("list", id),
                    details: json!({"count": list.item_count}),
                },
            )
            .await?;
        }
        _ => return Err(ListError::NotReady(list.status)),
    }
    let list = store::get(&mut tx, id)
        .await?
        .ok_or(ListError::NoSuchList)?;
    let view = header(&mut tx, &list).await?;
    tx.commit().await?;
    Ok(Json(view).into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ApproveBody {
    expected_count: i64,
}

async fn approve_route(
    State(st): State<DailyListsState>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, ListError> {
    require(&me, Permission::ApproveDailyList)?;
    let Ok(body) = serde_json::from_slice::<ApproveBody>(&body) else {
        return Ok(ApiError::bad_request("bad_body", "Send { expectedCount }.").into_response());
    };
    let mut tx = st.pool.begin().await?;
    let approval = approve(
        &mut tx,
        id,
        Actor::admin(me.id),
        body.expected_count,
        st.clock.now(),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(approval.json()).into_response())
}

/// The list routes: the admin's, and the Messenger's tools (see [`super::list_candidates`]). Every
/// admin route needs a `CurrentAdmin` from the sign-in layer; every tool needs a job token.
pub fn router(pool: PgPool, clock: Arc<dyn Clock>) -> Router {
    Router::new()
        .route("/api/ss/lists", get(lists_on_day))
        .route("/api/ss/lists/{id}", get(one_list))
        .route("/api/ss/lists/{id}/remove", post(remove))
        .route("/api/ss/lists/{id}/hold", post(hold))
        .route("/api/ss/lists/{id}/approve", post(approve_route))
        .merge(super::list_candidates::routes())
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(DailyListsState { pool, clock })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn johannesburg_is_two_hours_ahead_all_year() {
        let at = Utc.with_ymd_and_hms(2026, 12, 10, 14, 0, 0).unwrap();
        assert_eq!(local_time(at), NaiveTime::from_hms_opt(16, 0, 0).unwrap());
        assert_eq!(
            at_local(local_date(at), sixteen()),
            at,
            "16:00 local is 14:00Z"
        );
        let late = Utc.with_ymd_and_hms(2026, 12, 10, 22, 30, 0).unwrap();
        assert_eq!(
            local_date(late),
            NaiveDate::from_ymd_opt(2026, 12, 11).unwrap()
        );
    }

    #[test]
    fn the_cursor_round_trips() {
        let id = Uuid::new_v4();
        assert_eq!(decode_cursor(&encode_cursor(Some(88), id)), Some((88, id)));
        assert_eq!(decode_cursor(&encode_cursor(None, id)), Some((-1, id)));
        assert_eq!(decode_cursor("300.x"), None);
        assert_eq!(decode_cursor(&format!("101.{id}")), None);
    }

    #[test]
    fn meta_statuses_use_the_boards_words() {
        assert_eq!(template_status_word(Some("APPROVED")), "Approved");
        assert_eq!(template_status_word(Some("pending")), "In review");
        assert_eq!(template_status_word(Some("REJECTED")), "Rejected");
        assert_eq!(template_status_word(None), "Not found");
    }

    #[test]
    fn gaps_read_in_whole_minutes() {
        assert_eq!(minutes_text(180), 3);
        assert_eq!(minutes_text(360), 6);
        assert_eq!(minutes_text(20), 0);
    }
}
