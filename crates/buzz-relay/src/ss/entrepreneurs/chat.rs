//! Chat with owners: access, the number filter and quick actions (Task 32).
//!
//! Routes (portal, a signed-in person on trial or active):
//!
//! * `GET /api/ss/team/chats/{businessId}?before=`: the newest 30 messages of the business's
//!   thread, oldest first, and `hasMore`. `before` is the id of a message already on screen: the
//!   page is the 30 messages before it;
//! * `POST /api/ss/team/chats/{businessId}/messages { text }`: say something to the owner. 1,000
//!   characters at most (`422 too_long`), 30 a minute (`429 slow_down`);
//! * `POST /api/ss/team/chats/{businessId}/quick { kind, addon? }`: one tap actions. `send_link`
//!   sends the pay link, `ask_photos` asks for photos, `pass` hands the chat to the team (a
//!   Needs a person item), `offer_more` offers an add-on at the part month price. A second tap on
//!   the same action within five seconds does nothing.
//!
//! ## Who may chat
//!
//! [`may_chat`] is true when the business's open call is theirs, or their call ended `will_pay` or
//! `wants_change` within `calls.chat_days` (7, counting from the moment it was recorded) and the
//! business is not yet paying, or they hold a primary or cover assignment for the business. It is
//! checked on every request, so access ends on the request that follows the change, not at the
//! next sweep; job `chat_access_sweep` (every 15 minutes) then removes the participant rows of
//! everyone who no longer may chat, so the thread stops being theirs. Anything that is not
//! allowed is a `404`, never a `403`: a stranger learns nothing.
//!
//! ## Numbers
//!
//! [`buzz_core::ss_entrepreneurs::phone::strip`] turns any South African number into
//! `[number hidden]` in every message that reaches the person and in everything they send. The
//! thread itself is not changed: admins read the owner's words as they were.
//!
//! ## Cover evidence
//!
//! A cover person's message writes one `question` cover day for the business and day through
//! [`cover_evidence::note`]; a day counts once however many messages there are.
//!
//! ## Limits that live in this process
//!
//! The message rate and the five second tap gap are counted in memory, on the clock in the state,
//! for this relay machine. Two machines allow at most twice the numbers. The pay link and the
//! hand-over are protected by the ports as well (one open Needs item per kind and subject).
//!
//! ## Cost shapes
//!
//! * access: one statement with three index probes (the business's open call, the person's open
//!   assignments, the business's attempts since the cut off), about five index probes in all;
//! * a page: one access check, one thread read through the port;
//! * the sweep: the active entrepreneur participants (one range of
//!   `ss_thread_participants_active_idx`, at most a few thousand rows) x one probe each of the
//!   call, assignment and attempt indexes, as one anti join; one transaction per removal.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use buzz_core::ss_entrepreneurs::lifecycle::Status;
use buzz_core::ss_entrepreneurs::phone;
use buzz_db::ss_entrepreneurs::cover_evidence::{self, CoverKind};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use super::auth::CurrentEntrepreneur;
use super::calls::{jhb_day, CallError};
use super::jobs::{Job, JobError};
use super::ports::{PortError, ThreadMessage, ThreadView};
use super::EntrepreneurState;
use crate::ss::session::error_response;
use crate::ss::settings;

/// Messages in a page.
pub const PAGE: usize = 30;

/// The most characters in one message.
pub const MAX_MESSAGE_CHARS: usize = 1_000;

/// Messages a person may send in a minute.
pub const MESSAGES_PER_MINUTE: usize = 30;

/// Seconds in which a second tap on the same quick action does nothing.
pub const TAP_GAP_SECONDS: i64 = 5;

/// How often the access sweep runs.
const SWEEP_EVERY: Duration = Duration::from_secs(15 * 60);

/// People removed from threads in one sweep.
const SWEEP_BATCH: i64 = 2_000;

/// The largest body any route here reads.
const MAX_BODY_BYTES: usize = 16 * 1024;

// ---- who may chat ---------------------------------------------------------------------------

/// The statement behind [`may_chat`] (the plan tests read it): `$1` the business, `$2` the person,
/// `$3` the oldest a recorded call may be to still open the chat.
pub(crate) const ACCESS_SQL: &str = "\
SELECT \
    EXISTS (SELECT 1 FROM ss_calls c \
            WHERE c.business_id = $1 AND c.entrepreneur_id = $2 \
              AND c.state IN ('to_call', 'call_back')) \
 OR EXISTS (SELECT 1 FROM ss_support_assignments s \
            WHERE s.business_id = $1 AND s.entrepreneur_id = $2 AND s.to_at IS NULL) \
 OR (EXISTS (SELECT 1 FROM ss_call_attempts a \
             WHERE a.business_id = $1 AND a.entrepreneur_id = $2 \
               AND a.result IN ('will_pay', 'wants_change') AND a.recorded_at >= $3) \
     AND NOT EXISTS (SELECT 1 FROM ss_businesses b WHERE b.id = $1 AND b.stage = 'paying'))";

/// Whether `person` may chat with `business` at `now`. `chat_days` is the setting `calls.chat_days`.
pub async fn may_chat(
    conn: &mut PgConnection,
    person: Uuid,
    business: Uuid,
    now: DateTime<Utc>,
    chat_days: i64,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(ACCESS_SQL)
        .bind(business)
        .bind(person)
        .bind(now - chrono::Duration::days(chat_days))
        .fetch_one(conn)
        .await
}

/// Whether `person` holds a primary or cover assignment for `business`.
async fn is_supporter(
    conn: &mut PgConnection,
    person: Uuid,
    business: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ss_support_assignments \
                        WHERE business_id = $1 AND entrepreneur_id = $2 AND to_at IS NULL)",
    )
    .bind(business)
    .bind(person)
    .fetch_one(conn)
    .await
}

async fn allowed(
    state: &EntrepreneurState,
    person: Uuid,
    business: Uuid,
) -> Result<bool, CallError> {
    let mut conn = state.pool.acquire().await?;
    let days = settings::get_conn(&mut conn, "calls.chat_days")
        .await?
        .as_i64()
        .ok_or_else(|| CallError::Other("calls.chat_days is not a whole number".to_owned()))?;
    Ok(may_chat(&mut conn, person, business, state.clock.now(), days).await?)
}

// ---- limits held in this process ------------------------------------------------------------

#[derive(Default)]
struct Limits {
    sent: HashMap<Uuid, VecDeque<DateTime<Utc>>>,
    taps: HashMap<(Uuid, Uuid, &'static str), DateTime<Utc>>,
}

static LIMITS: LazyLock<Mutex<Limits>> = LazyLock::new(|| Mutex::new(Limits::default()));

/// Count one message of `person`. `Err` holds the seconds until the next one is allowed.
fn count_message(limits: &mut Limits, person: Uuid, now: DateTime<Utc>) -> Result<(), i64> {
    let window = chrono::Duration::seconds(60);
    let sent = limits.sent.entry(person).or_default();
    while sent.front().is_some_and(|at| now - *at >= window) {
        sent.pop_front();
    }
    if sent.len() >= MESSAGES_PER_MINUTE {
        let oldest = sent.front().copied().unwrap_or(now);
        return Err((window - (now - oldest)).num_seconds().max(1));
    }
    sent.push_back(now);
    // Keep the map from growing with every person ever seen.
    if limits.sent.len() > 10_000 {
        limits
            .sent
            .retain(|_, times| times.back().is_some_and(|at| now - *at < window));
    }
    Ok(())
}

/// Whether this tap is the first of its kind in the gap, reserving the gap for it. A repeat
/// does nothing. The reservation stands only once the action has succeeded: [`release_tap`]
/// frees it when the action failed, so a retry inside the gap can still go out (ruling R205).
fn first_tap(
    limits: &mut Limits,
    person: Uuid,
    business: Uuid,
    kind: &'static str,
    now: DateTime<Utc>,
) -> bool {
    let gap = chrono::Duration::seconds(TAP_GAP_SECONDS);
    if limits
        .taps
        .get(&(person, business, kind))
        .is_some_and(|at| now - *at < gap)
    {
        return false;
    }
    limits.taps.insert((person, business, kind), now);
    if limits.taps.len() > 10_000 {
        limits.taps.retain(|_, at| now - *at < gap);
    }
    true
}

/// Free the reservation of the tap made at `at`, so the same action can be tried again inside
/// the gap. Only the reservation that tap made is freed: a newer tap's reservation stands.
fn release_tap(
    limits: &mut Limits,
    person: Uuid,
    business: Uuid,
    kind: &'static str,
    at: DateTime<Utc>,
) {
    let key = (person, business, kind);
    if limits.taps.get(&key) == Some(&at) {
        limits.taps.remove(&key);
    }
}

fn limits() -> std::sync::MutexGuard<'static, Limits> {
    LIMITS.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---- answers --------------------------------------------------------------------------------

fn not_found() -> Response {
    error_response(StatusCode::NOT_FOUND, "not_found", "Nothing here.")
}

fn try_again() -> Response {
    error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        "try_again",
        "Try again in a moment.",
    )
}

fn failed(e: &dyn std::fmt::Display) -> Response {
    tracing::error!(error = %e, "chat request failed");
    try_again()
}

#[allow(clippy::result_large_err)] // Response is the natural error type for axum handlers
fn open_to(me: &CurrentEntrepreneur) -> Result<(), Response> {
    me.require_status(&[Status::Trial, Status::Active])
        .map_err(IntoResponse::into_response)
}

fn message_json(message: &ThreadMessage) -> Value {
    json!({
        "id": message.id,
        "fromOwner": message.from_owner,
        "text": phone::strip(&message.text),
        "at": message.at,
    })
}

/// The thread as this person may see it: when the rule lets them chat but they are not a
/// participant yet (a new supporter), they are made one first.
async fn thread_of(
    state: &EntrepreneurState,
    person: Uuid,
    business: Uuid,
) -> Result<Option<ThreadView>, PortError> {
    if let Some(view) = state.ports.threads.view(business, person).await? {
        return Ok(Some(view));
    }
    let mut tx = state.pool.begin().await?;
    state
        .ports
        .threads
        .add_participant(&mut tx, business, person, None)
        .await?;
    tx.commit().await?;
    state.ports.threads.view(business, person).await
}

// ---- GET /api/ss/team/chats/{businessId} ----------------------------------------------------

#[derive(Deserialize)]
struct PageQuery {
    before: Option<Uuid>,
}

/// The page of `messages` (oldest first) that ends before `before`: the newest [`PAGE`] when
/// `before` is `None`. `None` when `before` is not among the messages. Also whether older
/// messages remain.
fn page_of(messages: &[ThreadMessage], before: Option<Uuid>) -> Option<(&[ThreadMessage], bool)> {
    let end = match before {
        Some(id) => messages.iter().position(|m| m.id == id)?,
        None => messages.len(),
    };
    let start = end.saturating_sub(PAGE);
    Some((&messages[start..end], start > 0))
}

async fn get_chat(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(business): Path<Uuid>,
    Query(query): Query<PageQuery>,
) -> Response {
    if let Err(refused) = open_to(&me) {
        return refused;
    }
    match allowed(&state, me.id, business).await {
        Ok(true) => {}
        Ok(false) => return not_found(),
        Err(e) => return failed(&e),
    }
    let view = match thread_of(&state, me.id, business).await {
        Ok(Some(view)) => view,
        Ok(None) => return not_found(),
        Err(e) => return failed(&e),
    };
    let Some((page, more)) = page_of(&view.messages, query.before) else {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bad_cursor",
            "That message is not in this chat.",
        );
    };
    Json(json!({
        "businessId": business,
        "mayChat": true,
        "messages": page.iter().map(message_json).collect::<Vec<_>>(),
        "hasMore": more,
    }))
    .into_response()
}

// ---- POST /api/ss/team/chats/{businessId}/messages ------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SayBody {
    text: String,
}

fn too_many_messages(retry_after: i64) -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        Json(json!({
            "error": "slow_down",
            "message": "You are sending too fast. Wait a moment.",
            "retryAfterSeconds": retry_after,
        })),
    )
        .into_response()
}

/// Post `text` as the person, numbers stripped, and note cover evidence when a cover person said it.
/// The person is made a participant of the thread first ([`thread_of`]), so no caller can ask the
/// thread port to post for somebody who is not on the thread yet (a supporter who gained access by
/// assignment, saying their first quick action).
async fn say(
    state: &EntrepreneurState,
    person: Uuid,
    business: Uuid,
    text: &str,
    cover_evidence_too: bool,
) -> Result<ThreadMessage, CallError> {
    let clean = phone::strip(text);
    match thread_of(state, person, business).await? {
        Some(_) => {}
        None => return Err(CallError::Other("the chat thread is not there".to_owned())),
    }
    let message = state.ports.threads.post(business, person, &clean).await?;
    if cover_evidence_too {
        let mut conn = state.pool.acquire().await?;
        cover_evidence::note(
            &mut conn,
            jhb_day(state.clock.now()),
            business,
            person,
            CoverKind::Question,
            message.id,
        )
        .await?;
    }
    Ok(message)
}

async fn post_message(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(business): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(refused) = open_to(&me) {
        return refused;
    }
    match allowed(&state, me.id, business).await {
        Ok(true) => {}
        Ok(false) => return not_found(),
        Err(e) => return failed(&e),
    }
    let Ok(body) = serde_json::from_slice::<SayBody>(&body) else {
        return error_response(StatusCode::BAD_REQUEST, "bad_body", "Send the text to say.");
    };
    let text = body.text.trim();
    if text.is_empty() {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "empty",
            "Write something first.",
        );
    }
    if text.chars().count() > MAX_MESSAGE_CHARS {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "too_long",
            "Keep it to 1,000 characters.",
        );
    }
    if let Err(retry_after) = count_message(&mut limits(), me.id, state.clock.now()) {
        return too_many_messages(retry_after);
    }
    match thread_of(&state, me.id, business).await {
        Ok(Some(_)) => {}
        Ok(None) => return not_found(),
        Err(e) => return failed(&e),
    }
    match say(&state, me.id, business, text, true).await {
        Ok(message) => (StatusCode::CREATED, Json(message_json(&message))).into_response(),
        Err(e) => failed(&e),
    }
}

// ---- POST /api/ss/team/chats/{businessId}/quick ---------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct QuickBody {
    kind: String,
    #[serde(default)]
    addon: Option<String>,
}

/// Whole rands with a thousands comma, and cents only when there are some: `R1,500`, `R26.67`.
pub fn rands(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    let (whole, part) = (cents / 100, cents % 100);
    let digits = whole.to_string();
    let mut grouped = String::new();
    for (n, c) in digits.chars().enumerate() {
        if n > 0 && (digits.len() - n) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    if part == 0 {
        format!("{sign}R{grouped}")
    } else {
        format!("{sign}R{grouped}.{part:02}")
    }
}

/// Every add-on that can be offered: each code on the board (`SettingsAddons.vm.ts`
/// `ADD_ON_IDS`, also the `ss_addons.kind` values), the setting that holds its price (the
/// board's `priceKey` mapping; `posting` is registered by Phase 3, the rest by
/// `p4_settings`) and the name the owner reads (the board's add-on names). Anything else is
/// not an add-on we sell, and the caller answers `422 unknown_addon` for it alone (ruling R205).
fn addon_info(addon: &str) -> Option<(&'static str, &'static str)> {
    match addon {
        "posting" => Some(("addons.posting.price_cents", "We post for you")),
        "google_care" => Some(("addons.google_care_cents", "Google care")),
        "whatsapp_assistant" => Some(("addons.whatsapp_assistant_cents", "WhatsApp assistant")),
        "menu_orders" => Some(("addons.menu_orders_cents", "Menu and WhatsApp orders")),
        "person_support" => Some(("addons.person_support_cents", "A person for support")),
        "ads" => Some(("addons.ads_cents", "Ads run for you")),
        _ => None,
    }
}

enum Quick {
    Done(Value),
    Refused(Response),
}

fn quick_refusal(status: StatusCode, code: &'static str, message: &'static str) -> Quick {
    Quick::Refused(error_response(status, code, message))
}

async fn post_quick(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(business): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(refused) = open_to(&me) {
        return refused;
    }
    match allowed(&state, me.id, business).await {
        Ok(true) => {}
        Ok(false) => return not_found(),
        Err(e) => return failed(&e),
    }
    let Ok(body) = serde_json::from_slice::<QuickBody>(&body) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "bad_body",
            "Send the kind of action.",
        );
    };
    match quick(&state, me.id, business, body).await {
        Ok(Quick::Done(answer)) => Json(answer).into_response(),
        Ok(Quick::Refused(response)) => response,
        Err(e) => failed(&e),
    }
}

async fn quick(
    state: &EntrepreneurState,
    person: Uuid,
    business: Uuid,
    body: QuickBody,
) -> Result<Quick, CallError> {
    let now = state.clock.now();
    let kind: &'static str = match body.kind.as_str() {
        "send_link" => "send_link",
        "ask_photos" => "ask_photos",
        "pass" => "pass",
        "offer_more" => "offer_more",
        _ => {
            return Ok(quick_refusal(
                StatusCode::UNPROCESSABLE_ENTITY,
                "bad_kind",
                "That is not an action we know.",
            ))
        }
    };

    // Check everything about the request before the tap is counted, so a refused request does
    // not use up the gap.
    let mut offer = None;
    if kind == "offer_more" {
        let Some((key, label)) = body.addon.as_deref().and_then(addon_info) else {
            return Ok(quick_refusal(
                StatusCode::UNPROCESSABLE_ENTITY,
                "unknown_addon",
                "Pick an add-on to offer.",
            ));
        };
        let mut conn = state.pool.acquire().await?;
        if !is_supporter(&mut conn, person, business).await? {
            return Ok(quick_refusal(
                StatusCode::FORBIDDEN,
                "not_your_client",
                "You can offer more only to clients you look after.",
            ));
        }
        let price = settings::get_conn(&mut conn, key)
            .await?
            .as_i64()
            .ok_or_else(|| CallError::Other(format!("{key} is not a whole number")))?;
        offer = Some((label, price));
    }

    if !first_tap(&mut limits(), person, business, kind, now) {
        return Ok(Quick::Done(json!({"kind": kind, "duplicate": true})));
    }

    // The tap is reserved above so a second tap while this one is in flight is a repeat. It
    // stands only if the action goes through: on any failure it is released, so the retry
    // inside the gap really retries instead of being told, falsely, that the tap already
    // worked (ruling R205). For `send_link` that means a failure after the pay link went out
    // (only the chat message failed) also releases the tap, and the retry asks the link port
    // again to finish the job.
    let outcome: Result<Value, CallError> = async {
        match kind {
            "send_link" => {
                let mut tx = state.pool.begin().await?;
                let sent = state.ports.pay_link.send(&mut tx, business, person).await?;
                tx.commit().await?;
                say(
                    state,
                    person,
                    business,
                    "I have sent you the link to start. Tap it when you are ready.",
                    false,
                )
                .await?;
                Ok(json!({"kind": kind, "sentAt": sent.sent_at}))
            }
            "ask_photos" => {
                say(
                    state,
                    person,
                    business,
                    "Could you send me a few photos of your business? They help me make your website better.",
                    false,
                )
                .await?;
                Ok(json!({"kind": kind}))
            }
            "pass" => {
                let mut tx = state.pool.begin().await?;
                state
                    .ports
                    .needs
                    .raise(
                        &mut tx,
                        "entrepreneur_pass",
                        business,
                        "An entrepreneur passed this chat to the team.",
                    )
                    .await?;
                tx.commit().await?;
                Ok(json!({"kind": kind}))
            }
            _ => match offer {
                None => Err(CallError::Other("offer without a price".to_owned())),
                Some((label, price)) => {
                    let first = state.ports.part_month.part_month_cents(price, jhb_day(now));
                    let text = if first == price {
                        format!(
                            "{label} is {} a month. Would you like me to add it?",
                            rands(price)
                        )
                    } else {
                        format!(
                            "{label} is {} for the rest of this month, then {} a month. Would you like me to add it?",
                            rands(first),
                            rands(price)
                        )
                    };
                    say(state, person, business, &text, false).await?;
                    Ok(json!({"kind": kind, "firstCents": first, "thenCents": price}))
                }
            },
        }
    }
    .await;
    match outcome {
        Ok(answer) => Ok(Quick::Done(answer)),
        Err(e) => {
            release_tap(&mut limits(), person, business, kind, now);
            Err(e)
        }
    }
}

// ---- the sweep ------------------------------------------------------------------------------

/// The statement behind [`access_sweep`] (the plan tests read it): the people on a thread who may
/// no longer chat there. `$1` the oldest a recorded call may be to still open the chat, `$2` the
/// most rows.
pub(crate) const SWEEP_SQL: &str = "\
WITH raw AS ( \
    SELECT t.business_id, \
           CASE WHEN p.participant_id ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' \
                THEN p.participant_id::uuid END AS person \
    FROM ss_thread_participants p \
    JOIN ss_threads t ON t.id = p.thread_id \
    WHERE p.participant_kind = 'entrepreneur' AND p.removed_at IS NULL), \
part AS ( \
    SELECT raw.business_id, raw.person, e.status \
    FROM raw JOIN ss_entrepreneurs e ON e.id = raw.person), \
allowed AS ( \
    SELECT part.business_id, part.person FROM part \
    JOIN ss_calls c ON c.business_id = part.business_id AND c.entrepreneur_id = part.person \
                   AND c.state IN ('to_call', 'call_back') \
    UNION \
    SELECT part.business_id, part.person FROM part \
    JOIN ss_support_assignments s ON s.business_id = part.business_id \
                                 AND s.entrepreneur_id = part.person AND s.to_at IS NULL \
    UNION \
    SELECT part.business_id, part.person FROM part \
    JOIN ss_call_attempts a ON a.business_id = part.business_id \
                           AND a.entrepreneur_id = part.person \
                           AND a.result IN ('will_pay', 'wants_change') \
                           AND a.recorded_at >= $1 \
    WHERE NOT EXISTS (SELECT 1 FROM ss_businesses b \
                      WHERE b.id = part.business_id AND b.stage = 'paying')) \
SELECT part.business_id, part.person FROM part \
WHERE part.status NOT IN ('trial', 'active') \
   OR NOT EXISTS (SELECT 1 FROM allowed a \
                  WHERE a.business_id = part.business_id AND a.person = part.person) \
ORDER BY part.business_id, part.person LIMIT $2";

/// Take people off the threads they may no longer chat in. Returns how many were removed.
pub async fn access_sweep(state: &EntrepreneurState) -> Result<u64, CallError> {
    let now = state.clock.now();
    let mut conn = state.pool.acquire().await?;
    let days = settings::get_conn(&mut conn, "calls.chat_days")
        .await?
        .as_i64()
        .ok_or_else(|| CallError::Other("calls.chat_days is not a whole number".to_owned()))?;
    let gone: Vec<(Uuid, Uuid)> = sqlx::query_as(SWEEP_SQL)
        .bind(now - chrono::Duration::days(days))
        .bind(SWEEP_BATCH)
        .fetch_all(&mut *conn)
        .await?;
    drop(conn);

    let mut removed = 0;
    let mut first_error: Option<CallError> = None;
    for (business, person) in gone {
        let result: Result<(), CallError> = async {
            let mut tx = state.pool.begin().await?;
            state
                .ports
                .threads
                .remove_participant(&mut tx, business, person)
                .await?;
            tx.commit().await?;
            Ok(())
        }
        .await;
        match result {
            Ok(()) => removed += 1,
            Err(e) => {
                tracing::error!(error = %e, "chat access sweep: could not remove a person");
                first_error.get_or_insert(e);
            }
        }
    }
    match first_error {
        Some(e) => Err(e),
        None => Ok(removed),
    }
}

/// The scheduled jobs of this module: the access sweep.
pub fn jobs() -> Vec<Job> {
    vec![Job::new(
        "chat_access_sweep",
        SWEEP_EVERY,
        |state| async move {
            access_sweep(&state)
                .await
                .map(|_| ())
                .map_err(|e| JobError::Other(e.to_string()))
        },
    )]
}

// ---- registration ---------------------------------------------------------------------------

/// The HTTP routes of this module.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new()
        .route("/api/ss/team/chats/{business_id}", get(get_chat))
        .route(
            "/api/ss/team/chats/{business_id}/messages",
            post(post_message),
        )
        .route("/api/ss/team/chats/{business_id}/quick", post(post_quick))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(1_780_000_000 + secs, 0).expect("a time")
    }

    fn message(n: u128) -> ThreadMessage {
        ThreadMessage {
            id: Uuid::from_u128(n),
            from_owner: n.is_multiple_of(2),
            text: format!("message {n}"),
            at: at(n as i64),
        }
    }

    #[test]
    fn rands_shows_whole_rands_with_commas_and_cents_only_when_there_are_some() {
        assert_eq!(rands(0), "R0");
        assert_eq!(rands(50_000), "R500");
        assert_eq!(rands(150_000), "R1,500");
        assert_eq!(rands(2_667), "R26.67");
        assert_eq!(rands(100_000_000), "R1,000,000");
        assert_eq!(rands(-5_000), "-R50");
        assert_eq!(rands(5), "R0.05");
    }

    #[test]
    fn the_thirty_first_message_in_a_minute_waits_and_the_minute_passing_lets_it_through() {
        let mut limits = Limits::default();
        let person = Uuid::from_u128(1);
        for n in 0..MESSAGES_PER_MINUTE {
            assert_eq!(
                count_message(&mut limits, person, at(n as i64 / 10)),
                Ok(())
            );
        }
        let wait = count_message(&mut limits, person, at(10)).unwrap_err();
        assert!((1..=60).contains(&wait), "{wait}");
        // Another person is not held up.
        assert_eq!(
            count_message(&mut limits, Uuid::from_u128(2), at(10)),
            Ok(())
        );
        // A minute after the first message there is room again.
        assert_eq!(count_message(&mut limits, person, at(60)), Ok(()));
    }

    #[test]
    fn a_second_tap_in_the_gap_is_a_repeat_and_a_later_one_is_not() {
        let mut limits = Limits::default();
        let (person, business) = (Uuid::from_u128(1), Uuid::from_u128(2));
        assert!(first_tap(&mut limits, person, business, "send_link", at(0)));
        assert!(!first_tap(
            &mut limits,
            person,
            business,
            "send_link",
            at(4)
        ));
        assert!(first_tap(
            &mut limits,
            person,
            business,
            "ask_photos",
            at(4)
        ));
        assert!(first_tap(
            &mut limits,
            person,
            Uuid::from_u128(3),
            "send_link",
            at(4)
        ));
        assert!(first_tap(&mut limits, person, business, "send_link", at(5)));
    }

    #[test]
    fn a_released_tap_can_be_taken_again_inside_the_gap() {
        let mut limits = Limits::default();
        let (person, business) = (Uuid::from_u128(1), Uuid::from_u128(2));
        assert!(first_tap(&mut limits, person, business, "send_link", at(0)));
        // Releasing with the wrong time frees nothing: somebody else's reservation stands.
        release_tap(&mut limits, person, business, "send_link", at(1));
        assert!(!first_tap(
            &mut limits,
            person,
            business,
            "send_link",
            at(2)
        ));
        // Releasing the tap that was made frees the gap: the retry inside it is a first tap,
        // and spending it again makes the next tap in the gap a repeat.
        release_tap(&mut limits, person, business, "send_link", at(0));
        assert!(first_tap(&mut limits, person, business, "send_link", at(2)));
        assert!(!first_tap(
            &mut limits,
            person,
            business,
            "send_link",
            at(3)
        ));
    }

    #[test]
    fn a_page_is_the_newest_thirty_and_before_moves_back() {
        let all: Vec<ThreadMessage> = (1..=70).map(message).collect();
        let (newest, more) = page_of(&all, None).expect("a page");
        assert_eq!(newest.len(), PAGE);
        assert_eq!(newest[0].id, Uuid::from_u128(41));
        assert_eq!(newest[PAGE - 1].id, Uuid::from_u128(70));
        assert!(more);
        let (older, more) = page_of(&all, Some(newest[0].id)).expect("a page");
        assert_eq!(older[0].id, Uuid::from_u128(11));
        assert_eq!(older[PAGE - 1].id, Uuid::from_u128(40));
        assert!(more);
        let (oldest, more) = page_of(&all, Some(older[0].id)).expect("a page");
        assert_eq!(oldest.len(), 10);
        assert_eq!(oldest[0].id, Uuid::from_u128(1));
        assert!(!more);
        assert!(page_of(&all, Some(Uuid::from_u128(999))).is_none());
        let (none, more) = page_of(&[], None).expect("a page");
        assert!(none.is_empty() && !more);
    }

    #[test]
    fn only_known_addons_can_be_offered() {
        // Every add-on code on the board (SettingsAddons.vm.ts ADD_ON_IDS), with the price
        // setting the board writes and the name the owner reads.
        for (code, key, label) in [
            ("posting", "addons.posting.price_cents", "We post for you"),
            ("google_care", "addons.google_care_cents", "Google care"),
            (
                "whatsapp_assistant",
                "addons.whatsapp_assistant_cents",
                "WhatsApp assistant",
            ),
            (
                "menu_orders",
                "addons.menu_orders_cents",
                "Menu and WhatsApp orders",
            ),
            (
                "person_support",
                "addons.person_support_cents",
                "A person for support",
            ),
            ("ads", "addons.ads_cents", "Ads run for you"),
        ] {
            assert_eq!(addon_info(code), Some((key, label)), "{code}");
        }
        assert_eq!(addon_info("anything"), None);
        assert_eq!(addon_info(""), None);
        assert_eq!(addon_info("Posting"), None);
    }

    #[test]
    fn a_message_is_shown_with_numbers_hidden() {
        let shown = message_json(&ThreadMessage {
            id: Uuid::nil(),
            from_owner: true,
            text: "Call me on 082 555 0171 about R1,500".to_owned(),
            at: at(0),
        });
        assert_eq!(shown["text"], "Call me on [number hidden] about R1,500");
        assert_eq!(shown["fromOwner"], true);
    }
}
