//! The call list: sweep, brief, results, call backs and trial calls (Task 30).
//!
//! ## The sweep
//!
//! Job `calls_sweep` runs every five minutes on the clock in the state, under the scheduler's
//! advisory lock, and is safe to run twice at once (a second run finds the work done):
//!
//! 1. call backs that have come due return to "To call" (`state` back to `to_call`, the tries used
//!    and the time asked for unchanged);
//! 2. [`PipelineFacts::quiet`](super::ports::PipelineFacts::quiet) names the businesses that went
//!    quiet. Each is checked again here with [`call_rules::due`] on the clock's time and its own
//!    timeline, so a port that answers early changes nothing, and gets one `ss_calls` row. The
//!    unique open call per business and the rule "one sweep call per business and reason" (a
//!    business whose call is over is not called again for the same reason) make two sweeps, or two
//!    relay machines, leave one row. A new call also queues the Messenger's call brief;
//! 3. calls nobody holds are given out, oldest first, by [`call_rules::pick`]. People on trial
//!    come first (`entrepreneurs.trial_calls` trial calls each, two waiting at a time), then active
//!    people. A call nobody can take waits, unassigned, until the next sweep or an admin's
//!    share-out.
//!
//! ## The portal
//!
//! Every route needs a signed-in person on trial or active, and a call that is not theirs is a 404,
//! never a 403 (a stranger learns nothing):
//!
//! * `GET /api/ss/team/calls?state=&cursor=`: one tab (`to_call`, `call_back`, `done`) as a keyset
//!   page, with the count of every tab in the same answer;
//! * `GET /api/ss/team/calls/{id}`: the brief. It never holds the owner's number: no `cell`, no
//!   run of seven digits;
//! * `POST /api/ss/team/calls/{id}/dial`: the one place the number leaves the server, as a `tel:`
//!   link. Writes one `number.revealed` line per call and day, and the time the person started
//!   the call (kept in that line, once per try);
//! * `POST /api/ss/team/calls/{id}/result { result, note?, callBackAt? }`: the rules are
//!   [`call_rules::record`]; the effects go through the ports before the attempt row is written, in
//!   one transaction, so a port that fails leaves nothing behind and the same result can be sent
//!   again;
//! * `GET /api/ss/team/trial`: `{ done, of }`.
//!
//! Admin: `POST /api/ss/entrepreneurs/calls/share-out { entrepreneurId? }` (permission
//! `ApproveEntrepreneurs`) gives waiting calls out now, ignoring working hours but not breaks or
//! the cap. Public: `POST /api/ss/helpful/{token}` is the owner's one tap on "Was that call
//! helpful?" (404 for an unknown link, 410 for a link already used).
//!
//! Exposed to other tasks: [`request_person`] (also behind Phase 3's `CallbackPort`, see
//! [`CallListCallbacks`]), [`open_call`] and [`issue_helpful_token`].
//!
//! ## Cost shapes
//!
//! Sizes are the expected size times ten: 5,000 businesses, 200 people, 5,000 open calls.
//!
//! * the sweep creates at most the number of quiet businesses (one insert each, one probe of the
//!   one-open-call index); loading people is 200 rows x one range of `ss_calls_person_idx`; giving
//!   out is one update by primary key per call; the due call backs are the due prefix of
//!   `ss_calls_call_back_idx`;
//! * a list page is one keyset page of `ss_calls_person_idx` (a person's calls in a state, newest
//!   first) joined by primary key to the business and by the unique `(call, try)` key to the last
//!   attempt: 31 rows x two probes. The tab counts are one index only range of the same index;
//! * the brief, the dial and the result are a handful of primary key and unique key probes.

use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use buzz_core::ss::roles::Permission;
use buzz_core::ss_entrepreneurs::call_rules::{
    self, Business, Call, CallResult, CallState, Candidate, Effect, Hours, Reason, RecordError,
    Timers, WaitingCall,
};
use buzz_core::ss_entrepreneurs::commission::{BaseRule, PaidRule, Rules, UpgradeRule};
use buzz_core::ss_entrepreneurs::lifecycle::{self, Status};
use buzz_db::ss_entrepreneurs::calls as store;
use buzz_db::ss_entrepreneurs::cover_evidence::{self, CoverKind};
use buzz_db::ss_entrepreneurs::rows::CallRow;
use chrono::{DateTime, FixedOffset, NaiveDate, NaiveTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};
use uuid::Uuid;

use super::auth::{CurrentEntrepreneur, TeamError};
use super::jobs::{Job, JobError};
use super::ports::{JobRequest, PortError, Ports};
use super::EntrepreneurState;
use crate::ss::activity::{self, ActivityError, Actor, Entry, Target};
use crate::ss::permission::{require, CurrentAdmin};
use crate::ss::session::error_response;
use crate::ss::settings::{self, SettingError};

/// The activity actions this module writes. Chained into the activity log's list.
pub const ACTIONS: [&str; 3] = ["call.recorded", "number.revealed", "calls.shared_out"];

/// What the admin route needs.
pub const SHARE_OUT_PERMISSION: Permission = Permission::ApproveEntrepreneurs;

/// How often the sweep runs.
const SWEEP_EVERY: Duration = Duration::from_secs(300);

/// Calls given out in one run, and the first page of quiet businesses asked for.
const SWEEP_BATCH: i64 = 500;

/// How far the quiet businesses are asked for when every one of a page already has a call.
const QUIET_PAGES: [i64; 3] = [500, 2_000, 8_000];

/// Rows in a page of the list.
const PAGE: i64 = 30;

/// The longest note on a result.
const NOTE_MAX_CHARS: usize = 1_000;

/// The largest body any route here reads.
const MAX_BODY_BYTES: usize = 16 * 1024;

/// Johannesburg is UTC+2 all year (no daylight saving).
const JHB_SECONDS: i32 = 2 * 3600;

/// Why a call list operation failed.
#[derive(Debug, thiserror::Error)]
pub enum CallError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// A setting could not be read.
    #[error("setting error: {0}")]
    Setting(#[from] SettingError),
    /// Another phase (or its fake) refused or was down.
    #[error("port error: {0}")]
    Port(#[from] PortError),
    /// The activity line could not be written.
    #[error("activity error: {0}")]
    Activity(#[from] ActivityError),
    /// Something else, in words.
    #[error("{0}")]
    Other(String),
}

fn jhb_offset() -> FixedOffset {
    FixedOffset::east_opt(JHB_SECONDS).unwrap_or_else(|| FixedOffset::east_opt(0).expect("utc"))
}

/// The Johannesburg calendar day of an instant.
pub fn jhb_day(at: DateTime<Utc>) -> NaiveDate {
    at.with_timezone(&jhb_offset()).date_naive()
}

async fn int_setting(conn: &mut PgConnection, key: &str) -> Result<i64, CallError> {
    settings::get_conn(conn, key)
        .await?
        .as_i64()
        .ok_or_else(|| CallError::Other(format!("{key} is not a whole number")))
}

// ---- who may take a call --------------------------------------------------------------------

/// The windows a person takes calls in, from the days and parts of the day they gave. A part of
/// the day is `morning` (06:00 to 12:00), `afternoon` (12:00 to 17:00) or `evening` (17:00 to
/// 21:00), spelled in the singular or the plural; a person who named no part we know works 08:00
/// to 17:00. Nobody with no work days has any hours.
pub fn hours_for(work_days: &[i16], day_parts: &[String]) -> Vec<Hours> {
    let time = |h: u32| NaiveTime::from_hms_opt(h, 0, 0).unwrap_or(NaiveTime::MIN);
    let mut windows: Vec<(NaiveTime, NaiveTime)> = day_parts
        .iter()
        .filter_map(
            |part| match part.trim().to_ascii_lowercase().trim_end_matches('s') {
                "morning" => Some((time(6), time(12))),
                "afternoon" => Some((time(12), time(17))),
                "evening" => Some((time(17), time(21))),
                _ => None,
            },
        )
        .collect();
    if windows.is_empty() {
        windows.push((time(8), time(17)));
    }
    let mut hours = Vec::new();
    for day in work_days {
        let weekday = match day {
            1 => chrono::Weekday::Mon,
            2 => chrono::Weekday::Tue,
            3 => chrono::Weekday::Wed,
            4 => chrono::Weekday::Thu,
            5 => chrono::Weekday::Fri,
            6 => chrono::Weekday::Sat,
            7 => chrono::Weekday::Sun,
            _ => continue,
        };
        for (from, to) in &windows {
            hours.push(Hours {
                day: weekday,
                from: *from,
                to: *to,
            });
        }
    }
    hours
}

/// Every minute of every day: what an admin's share-out uses in place of a person's hours.
fn all_week() -> Vec<Hours> {
    let end = NaiveTime::from_hms_nano_opt(23, 59, 59, 999_999_999).unwrap_or(NaiveTime::MIN);
    (0..7)
        .map(|n| Hours {
            day: chrono::Weekday::try_from(n as u8).unwrap_or(chrono::Weekday::Mon),
            from: NaiveTime::MIN,
            to: end,
        })
        .collect()
}

/// One person who may take a call, as the giving out reads them.
#[derive(Debug, Clone)]
struct Person {
    candidate: Candidate,
    trial_given: i64,
}

fn people(rows: Vec<store::CandidateRow>, override_hours: bool) -> Vec<Person> {
    rows.into_iter()
        .filter_map(|row| {
            let status = Status::parse(&row.status)?;
            let hours = if override_hours {
                all_week()
            } else {
                hours_for(&row.work_days, &row.day_parts)
            };
            Some(Person {
                candidate: Candidate {
                    id: row.id,
                    status,
                    area: row.area.unwrap_or_default(),
                    hours,
                    waiting: u32::try_from(row.waiting).unwrap_or(u32::MAX),
                    waiting_trial: u32::try_from(row.waiting_trial).unwrap_or(u32::MAX),
                },
                trial_given: row.trial_given,
            })
        })
        .collect()
}

/// What giving out needs besides the calls.
struct GiveOut {
    max_waiting: u32,
    trial_calls: i64,
    people: Vec<Person>,
}

impl GiveOut {
    async fn load(
        conn: &mut PgConnection,
        only: Option<Uuid>,
        override_hours: bool,
    ) -> Result<Self, CallError> {
        let max_waiting = int_setting(conn, "calls.max_waiting").await?;
        let trial_calls = int_setting(conn, "entrepreneurs.trial_calls").await?;
        let rows = store::candidates(conn, only).await?;
        Ok(Self {
            max_waiting: u32::try_from(max_waiting).unwrap_or(1),
            trial_calls,
            people: people(rows, override_hours),
        })
    }

    /// Who takes this call: a person on trial with trial calls to spare first, then an active
    /// person. `(person, trial_no)`.
    fn pick(&self, now: DateTime<Utc>, area: &str) -> Option<(Uuid, Option<i32>)> {
        let trial: Vec<Candidate> = self
            .people
            .iter()
            .filter(|p| p.candidate.status == Status::Trial && p.trial_given < self.trial_calls)
            .map(|p| p.candidate.clone())
            .collect();
        let wanted = |is_trial| WaitingCall { area, is_trial };
        if let Some(id) = call_rules::pick(now, &wanted(true), &trial, self.max_waiting) {
            let given = self
                .people
                .iter()
                .find(|p| p.candidate.id == id)
                .map_or(0, |p| p.trial_given);
            return Some((id, Some(i32::try_from(given + 1).unwrap_or(i32::MAX))));
        }
        let all: Vec<Candidate> = self.people.iter().map(|p| p.candidate.clone()).collect();
        call_rules::pick(now, &wanted(false), &all, self.max_waiting).map(|id| (id, None))
    }

    /// Count a call given to `person`.
    fn took(&mut self, person: Uuid, trial: bool) {
        if let Some(p) = self.people.iter_mut().find(|p| p.candidate.id == person) {
            p.candidate.waiting += 1;
            if trial {
                p.candidate.waiting_trial += 1;
                p.trial_given += 1;
            }
        }
    }
}

/// Give each of `calls` to somebody, one transaction per call, and say how many were given.
/// A call nobody can take is left waiting.
async fn give_out(
    conn: &mut PgConnection,
    ports: &Ports,
    now: DateTime<Utc>,
    calls: &[CallRow],
    pool: &mut GiveOut,
) -> Result<u64, CallError> {
    if calls.is_empty() {
        return Ok(0);
    }
    let ids: Vec<Uuid> = calls.iter().map(|c| c.business_id).collect();
    let profiles = store::business_profiles(conn, &ids).await?;
    let mut given = 0;
    for call in calls {
        let area = profiles
            .get(&call.business_id)
            .and_then(|b| b.area.clone())
            .unwrap_or_default();
        let Some((person, trial_no)) = pool.pick(now, &area) else {
            continue;
        };
        let mut tx = conn.begin().await?;
        let taken = store::assign(&mut tx, call.id, person, trial_no, now).await?;
        if taken.is_none() {
            // Somebody else gave it out first.
            tx.rollback().await?;
            continue;
        }
        ports
            .threads
            .add_participant(&mut tx, call.business_id, person, None)
            .await?;
        tx.commit().await?;
        pool.took(person, trial_no.is_some());
        given += 1;
    }
    Ok(given)
}

// ---- opening a call -------------------------------------------------------------------------

/// What [`request_person`] and [`open_call`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    /// A new call is on the list (given to somebody when somebody was free).
    New(Uuid),
    /// The business already has an open call, left as it is.
    AlreadyOpen(Uuid),
}

/// Open a call for a business, in the caller's transaction, and queue the brief. When the
/// business already has an open call nothing changes. `reason` is one of the five the table
/// allows (`offer_ignored`, `preview_unopened`, `preview_unpaid`, `asked_for_person`,
/// `self_added`). The call is given out by the next sweep, or at once by [`request_person`].
pub async fn open_call(
    conn: &mut PgConnection,
    ports: &Ports,
    now: DateTime<Utc>,
    business_id: Uuid,
    reason: &str,
) -> Result<Opened, CallError> {
    let opened = store::open_call(conn, business_id, reason, now).await?;
    match opened {
        Some(call) => {
            ports
                .jobs
                .enqueue(conn, JobRequest::WriteCallBrief { call_id: call.id })
                .await?;
            Ok(Opened::New(call.id))
        }
        None => {
            let open = store::open_call_of(conn, business_id)
                .await?
                .ok_or_else(|| CallError::Other("an open call vanished".to_owned()))?;
            Ok(Opened::AlreadyOpen(open.id))
        }
    }
}

/// A owner asked for a person (Phase 3's "Talk to us" and "Call me instead"): put the business
/// on the call list at once, and give the call to somebody free now. In the caller's transaction.
pub async fn request_person(
    conn: &mut PgConnection,
    ports: &Ports,
    now: DateTime<Utc>,
    business_id: Uuid,
    reason: Reason,
) -> Result<Opened, CallError> {
    let opened = open_call(conn, ports, now, business_id, reason.as_str()).await?;
    // Whether the call is new or was already open and waiting (nobody was free for the first
    // ask), asking now is the moment to give it to somebody free now.
    let call_id = match opened {
        Opened::New(id) | Opened::AlreadyOpen(id) => id,
    };
    let waiting: Vec<CallRow> = store::open_call_of(conn, business_id)
        .await?
        .into_iter()
        .filter(|c| c.id == call_id && c.state == "waiting_unassigned")
        .collect();
    if !waiting.is_empty() {
        let mut pool = GiveOut::load(conn, None, false).await?;
        give_out(conn, ports, now, &waiting, &mut pool).await?;
    }
    Ok(opened)
}

/// Phase 3's `CallbackPort` over [`request_person`]: one transaction per request.
#[derive(Clone)]
pub struct CallListCallbacks {
    state: EntrepreneurState,
}

impl CallListCallbacks {
    /// The adapter over this phase's state.
    pub fn new(state: EntrepreneurState) -> Self {
        Self { state }
    }
}

impl std::fmt::Debug for CallListCallbacks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CallListCallbacks")
    }
}

#[async_trait::async_trait]
impl crate::ss::p3::ports::CallbackPort for CallListCallbacks {
    async fn request(
        &self,
        business: crate::ss::p3::ports::BusinessId,
        _why: crate::ss::p3::ports::CallbackReason,
    ) -> crate::ss::p3::ports::PortResult<()> {
        let fail = |what: &str, e: &dyn std::fmt::Display| {
            tracing::error!(error = %e, "call list callback: {what}");
            crate::ss::p3::ports::PortError::Failed("the call list could not take it".to_owned())
        };
        let mut tx = self
            .state
            .pool
            .begin()
            .await
            .map_err(|e| fail("begin", &e))?;
        request_person(
            &mut tx,
            &self.state.ports,
            self.state.clock.now(),
            business,
            Reason::AskedForPerson,
        )
        .await
        .map_err(|e| fail("request", &e))?;
        tx.commit().await.map_err(|e| fail("commit", &e))?;
        Ok(())
    }
}

// ---- the sweep ------------------------------------------------------------------------------

/// What one sweep did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SweepReport {
    /// Call backs that came due and returned to "To call".
    pub returned: u64,
    /// New calls opened.
    pub opened: u64,
    /// Calls given to somebody.
    pub given: u64,
}

/// Run the sweep once. See the module docs.
pub async fn sweep(state: &EntrepreneurState) -> Result<SweepReport, CallError> {
    let now = state.clock.now();
    let mut conn = state.pool.acquire().await?;
    let mut report = SweepReport {
        returned: store::due_call_backs(&mut conn, now).await?,
        ..SweepReport::default()
    };

    let ignored_hours = int_setting(&mut conn, "outreach.ignored_hours").await?;
    let timers = Timers {
        offer_hours: ignored_hours,
        preview_hours: ignored_hours,
    };
    let mut first_error: Option<CallError> = None;
    for limit in QUIET_PAGES {
        let quiet = state
            .ports
            .pipeline_facts
            .quiet(now, ignored_hours, limit)
            .await?;
        let asked = quiet.len();
        let mut skipped = 0;
        for business in &quiet {
            let Some(reason) = call_rules::due(now, &business.timeline, &timers) else {
                skipped += 1;
                continue;
            };
            match open_sweep_call(&mut conn, &state.ports, now, business.business_id, reason).await
            {
                Ok(true) => report.opened += 1,
                Ok(false) => skipped += 1,
                Err(e) => {
                    tracing::error!(error = %e, "calls sweep: could not open a call");
                    first_error.get_or_insert(e);
                }
            }
        }
        // Only a full page of businesses that all have a call already can hide newer ones.
        let page_full = i64::try_from(asked).is_ok_and(|n| n >= limit);
        if !(page_full && skipped == asked) {
            break;
        }
    }

    let waiting = store::waiting_unassigned(&mut conn, SWEEP_BATCH).await?;
    if !waiting.is_empty() {
        let mut pool = GiveOut::load(&mut conn, None, false).await?;
        report.given = give_out(&mut conn, &state.ports, now, &waiting, &mut pool).await?;
    }
    match first_error {
        Some(e) => Err(e),
        None => Ok(report),
    }
}

/// Open the call of one quiet business, once per business and reason, with the brief queued, in
/// one transaction. `false` when there is nothing new to do.
async fn open_sweep_call(
    conn: &mut PgConnection,
    ports: &Ports,
    now: DateTime<Utc>,
    business_id: Uuid,
    reason: Reason,
) -> Result<bool, CallError> {
    let mut tx = conn.begin().await?;
    let before: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ss_calls WHERE business_id = $1 AND reason = $2)",
    )
    .bind(business_id)
    .bind(reason.as_str())
    .fetch_one(&mut *tx)
    .await?;
    if before {
        tx.rollback().await?;
        return Ok(false);
    }
    let opened = open_call(&mut tx, ports, now, business_id, reason.as_str()).await?;
    tx.commit().await?;
    Ok(matches!(opened, Opened::New(_)))
}

/// The scheduled jobs of this module: the sweep.
pub fn jobs() -> Vec<Job> {
    vec![Job::new("calls_sweep", SWEEP_EVERY, |state| async move {
        sweep(&state)
            .await
            .map(|_| ())
            .map_err(|e| JobError::Other(e.to_string()))
    })]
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

fn already_closed(result: Option<&str>) -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "already_closed",
            "message": "This call is already done.",
            "result": result,
        })),
    )
        .into_response()
}

fn failed(e: &CallError) -> Response {
    tracing::error!(error = %e, "call list request failed");
    try_again()
}

#[allow(clippy::result_large_err)] // Response is the natural error type for axum handlers
fn open_to(me: &CurrentEntrepreneur) -> Result<(), Response> {
    me.require_status(&[Status::Trial, Status::Active])
        .map_err(|e: TeamError| e.into_response())
}

fn reason_of(text: &str) -> Option<Reason> {
    Some(match text {
        "offer_ignored" => Reason::OfferIgnored,
        "preview_unopened" => Reason::PreviewUnopened,
        "preview_unpaid" => Reason::PreviewUnpaid,
        // A business the person added themselves is already in conversation.
        "asked_for_person" | "self_added" => Reason::AskedForPerson,
        _ => return None,
    })
}

fn tag_of(reason: &str) -> &'static str {
    match reason {
        "offer_ignored" => "Offer ignored",
        "preview_unopened" => "Preview not opened",
        "preview_unpaid" => "Preview not paid",
        "asked_for_person" => "Asked for a person",
        _ => "Added by you",
    }
}

fn state_of(text: &str) -> Option<CallState> {
    Some(match text {
        "waiting_unassigned" => CallState::WaitingUnassigned,
        "to_call" => CallState::ToCall,
        "call_back" => CallState::CallBack,
        "done" => CallState::Done,
        "left_list" => CallState::LeftList,
        _ => return None,
    })
}

/// The settings the earn label reads.
struct EarnInputs {
    rules: Rules,
    plan_cents: i64,
}

impl EarnInputs {
    async fn load(conn: &mut PgConnection) -> Result<Self, CallError> {
        let brought = int_setting(conn, "commission.step_bps.brought_in").await?;
        let yes = int_setting(conn, "commission.step_bps.got_yes").await?;
        let payment = int_setting(conn, "commission.step_bps.got_payment").await?;
        let plan_cents = int_setting(conn, "plans.plan1.price_cents").await?;
        // The month divisor is the setting (`billing.month_days`), never a literal here: the
        // earn label ignores the field today, but the rules carry it for the absence and cover
        // math that reads it, and a hard-coded 30 would silently disagree with an admin's 28.
        let month_days = int_setting(conn, "billing.month_days").await?;
        let bps = |n: i64| u32::try_from(n).unwrap_or(0);
        Ok(Self {
            rules: Rules {
                step_bps: [bps(brought), bps(yes), bps(payment)],
                support_cents: 0,
                month_days: u32::try_from(month_days).unwrap_or(30),
                upgrades: UpgradeRule::WithSupport,
                paid: PaidRule::EveryMonth,
                base: BaseRule::Joined,
            },
            plan_cents,
        })
    }

    fn label(&self, reason: &str) -> Value {
        let reason = reason_of(reason).unwrap_or(Reason::AskedForPerson);
        match call_rules::earn_label(reason, &self.rules, self.plan_cents) {
            call_rules::EarnLabel::UpTo(cents) => json!({"kind": "up_to", "cents": cents}),
            call_rules::EarnLabel::IfPay(cents) => json!({"kind": "if_pay", "cents": cents}),
        }
    }
}

fn hours_since(from: DateTime<Utc>, now: DateTime<Utc>) -> i64 {
    (now - from).num_hours().max(0)
}

fn cursor_text(row: &store::ListRow) -> String {
    format!(
        "{}-{}",
        row.created_at.timestamp_micros(),
        row.id.as_simple()
    )
}

fn parse_cursor(text: &str) -> Option<store::Cursor> {
    let (micros, id) = text.split_once('-')?;
    let at = DateTime::<Utc>::from_timestamp_micros(micros.parse().ok()?)?;
    Some((at, Uuid::parse_str(id).ok()?))
}

// ---- GET /api/ss/team/calls -----------------------------------------------------------------

#[derive(Deserialize)]
struct ListQuery {
    state: Option<String>,
    cursor: Option<String>,
}

async fn list_calls(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Query(query): Query<ListQuery>,
) -> Response {
    if let Err(refused) = open_to(&me) {
        return refused;
    }
    // An absent or empty `state=` is the default tab, just as an absent or empty `cursor=`
    // below is the first page.
    let wanted = match query.state.as_deref() {
        None | Some("") => "to_call",
        Some(state) => state,
    };
    let states: &[&str] = match wanted {
        "to_call" => &["to_call"],
        "call_back" => &["call_back"],
        "done" => &["done", "left_list"],
        _ => {
            return error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "bad_state",
                "Use to_call, call_back or done.",
            )
        }
    };
    let after = match query.cursor.as_deref() {
        None | Some("") => None,
        Some(text) => match parse_cursor(text) {
            Some(cursor) => Some(cursor),
            None => {
                return error_response(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "bad_cursor",
                    "That page does not exist.",
                )
            }
        },
    };
    match list_page(&state, me.id, states, after).await {
        Ok(body) => Json(body).into_response(),
        Err(e) => failed(&e),
    }
}

async fn list_page(
    state: &EntrepreneurState,
    person: Uuid,
    states: &[&str],
    after: Option<store::Cursor>,
) -> Result<Value, CallError> {
    let mut conn = state.pool.acquire().await?;
    let now = state.clock.now();
    let counts = store::tab_counts(&mut conn, person).await?;
    let mut rows = store::page(&mut conn, person, states, after, PAGE + 1).await?;
    let more = i64::try_from(rows.len()).is_ok_and(|n| n > PAGE);
    rows.truncate(usize::try_from(PAGE).unwrap_or(30));
    let max_tries = int_setting(&mut conn, "calls.max_tries").await?;
    let earn = EarnInputs::load(&mut conn).await?;
    let next = if more {
        rows.last().map(cursor_text)
    } else {
        None
    };
    let calls: Vec<Value> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.id,
                "businessName": row.business_name,
                "reason": row.reason,
                "tag": tag_of(&row.reason),
                "state": row.state,
                "triesUsed": row.tries_used,
                "triesOf": max_tries,
                "callBackAt": row.call_back_at,
                "isTrial": row.is_trial,
                "createdAt": row.created_at,
                "waitingHours": hours_since(row.created_at, now),
                "earn": earn.label(&row.reason),
                "result": row.last_result,
            })
        })
        .collect();
    Ok(json!({
        "counts": {"toCall": counts.to_call, "callBacks": counts.call_back, "done": counts.done},
        "calls": calls,
        "nextCursor": next,
    }))
}

// ---- GET /api/ss/team/calls/{id} ------------------------------------------------------------

/// The first word of an owner's name.
fn first_name(contact: Option<&str>) -> Option<String> {
    contact
        .and_then(|name| name.split_whitespace().next())
        .map(str::to_owned)
}

fn timeline_events(times: &Business) -> Vec<Value> {
    let mut events: Vec<(DateTime<Utc>, &'static str)> = [
        (times.offer_sent_at, "offer_sent"),
        (times.offer_replied_at, "offer_replied"),
        (times.preview_sent_at, "preview_sent"),
        (times.preview_opened_at, "preview_opened"),
        (times.asked_for_person_at, "asked_for_person"),
        (times.paid_at, "paid"),
    ]
    .into_iter()
    .filter_map(|(at, kind)| at.map(|at| (at, kind)))
    .collect();
    events.sort();
    events
        .into_iter()
        .map(|(at, kind)| json!({"kind": kind, "at": at}))
        .collect()
}

/// When the business went quiet: the time the reason counts from.
fn quiet_since(reason: &str, times: &Business, created_at: DateTime<Utc>) -> DateTime<Utc> {
    match reason {
        "offer_ignored" => times.offer_sent_at,
        "preview_unopened" | "preview_unpaid" => times.preview_sent_at,
        "asked_for_person" => times.asked_for_person_at,
        _ => None,
    }
    .unwrap_or(created_at)
}

async fn get_call(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(refused) = open_to(&me) {
        return refused;
    }
    match brief(&state, me.id, id).await {
        Ok(Some(body)) => Json(body).into_response(),
        Ok(None) => not_found(),
        Err(e) => failed(&e),
    }
}

async fn brief(
    state: &EntrepreneurState,
    person: Uuid,
    call_id: Uuid,
) -> Result<Option<Value>, CallError> {
    let mut conn = state.pool.acquire().await?;
    let Some(call) = store::get_own(&mut conn, call_id, person).await? else {
        return Ok(None);
    };
    let now = state.clock.now();
    let profiles = store::business_profiles(&mut conn, &[call.business_id]).await?;
    let profile = profiles.get(&call.business_id);
    let times = state
        .ports
        .pipeline_facts
        .timeline(call.business_id)
        .await?
        .unwrap_or_default();
    let max_tries = int_setting(&mut conn, "calls.max_tries").await?;
    let earn = EarnInputs::load(&mut conn).await?;
    Ok(Some(json!({
        "id": call.id,
        "state": call.state,
        "reason": call.reason,
        "tag": tag_of(&call.reason),
        "isTrial": call.is_trial,
        "trialNo": call.trial_no,
        "triesUsed": call.tries_used,
        "triesOf": max_tries,
        "callBackAt": call.call_back_at,
        "business": {
            "id": call.business_id,
            "name": profile.map(|b| b.name.clone()),
            "area": profile.and_then(|b| b.area.clone()),
        },
        "owner": {"firstName": first_name(profile.and_then(|b| b.contact_name.as_deref()))},
        "language": profile.map(|b| b.language.clone()),
        "waitingHours": hours_since(quiet_since(&call.reason, &times, call.created_at), now),
        "timeline": timeline_events(&times),
        // The Messenger's call brief fills this in (Task 42). Until it does the screen shows the
        // standard three points of the guide.
        "say": [],
        "earn": earn.label(&call.reason),
    })))
}

// ---- POST /api/ss/team/calls/{id}/dial ------------------------------------------------------

fn started_at_of(line: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(line.get("startedAt")?.as_str()?)
        .ok()
        .map(|at| at.with_timezone(&Utc))
}

/// When this try was started, from the newest `number.revealed` line, when the line belongs to
/// this try (it was made after the last attempt was recorded).
fn started_this_try(
    line: Option<&Value>,
    last_recorded: Option<DateTime<Utc>>,
) -> Option<DateTime<Utc>> {
    let started = started_at_of(line?)?;
    match last_recorded {
        Some(recorded) if started <= recorded => None,
        _ => Some(started),
    }
}

async fn dial(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(id): Path<Uuid>,
) -> Response {
    if let Err(refused) = open_to(&me) {
        return refused;
    }
    match reveal(&state, me.id, id).await {
        Ok(Reveal::Number { tel, started_at }) => {
            Json(json!({"tel": tel, "startedAt": started_at})).into_response()
        }
        Ok(Reveal::NotFound) => not_found(),
        Ok(Reveal::Closed) => already_closed(None),
        Ok(Reveal::NoNumber) => error_response(
            StatusCode::CONFLICT,
            "no_number",
            "We do not have a number for this business.",
        ),
        Err(e) => failed(&e),
    }
}

enum Reveal {
    Number {
        tel: String,
        started_at: DateTime<Utc>,
    },
    NotFound,
    Closed,
    NoNumber,
}

async fn reveal(
    state: &EntrepreneurState,
    person: Uuid,
    call_id: Uuid,
) -> Result<Reveal, CallError> {
    let mut tx = state.pool.begin().await?;
    // The lock serves two taps at the same moment one after the other.
    let Some(call) = store::lock_own(&mut tx, call_id, person).await? else {
        return Ok(Reveal::NotFound);
    };
    if !matches!(call.state.as_str(), "to_call" | "call_back") {
        return Ok(Reveal::Closed);
    }
    let Some(cell) = store::business_cell(&mut tx, call.business_id).await? else {
        return Ok(Reveal::NoNumber);
    };
    let now = state.clock.now();
    let today = jhb_day(now);
    let (_, last_recorded) = store::next_try(&mut tx, call_id).await?;
    let latest = store::latest_reveal(&mut tx, person, call_id).await?;
    let started = started_this_try(latest.as_ref(), last_recorded);
    let started_at = started.unwrap_or(now);
    let line_is_today = latest
        .as_ref()
        .and_then(|line| line.get("day")?.as_str().map(str::to_owned))
        .is_some_and(|day| day == today.to_string());
    // One line per call and day, and the first of every try.
    if started.is_none() || !line_is_today {
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::Entrepreneur(person),
                action: "number.revealed",
                target: Target::new("call", call_id),
                details: json!({
                    "day": today.to_string(),
                    "businessId": call.business_id,
                    "startedAt": started_at,
                }),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Reveal::Number {
        tel: format!("tel:+{cell}"),
        started_at,
    })
}

// ---- POST /api/ss/team/calls/{id}/result ----------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ResultBody {
    result: String,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    call_back_at: Option<DateTime<Utc>>,
}

enum Recorded {
    Done(Value),
    NotFound,
    Closed(Option<String>),
    Refused(Response),
}

fn refusal(status: StatusCode, code: &'static str, message: &'static str) -> Recorded {
    Recorded::Refused(error_response(status, code, message))
}

async fn post_result(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Response {
    if let Err(refused) = open_to(&me) {
        return refused;
    }
    let Ok(body) = serde_json::from_slice::<ResultBody>(&body) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "bad_body",
            "Send a result, and when needed a note or a time.",
        );
    };
    match record_result(&state, &me, id, body).await {
        Ok(Recorded::Done(answer)) => Json(answer).into_response(),
        Ok(Recorded::NotFound) => not_found(),
        Ok(Recorded::Closed(result)) => already_closed(result.as_deref()),
        Ok(Recorded::Refused(response)) => response,
        Err(e) => failed(&e),
    }
}

async fn record_result(
    state: &EntrepreneurState,
    me: &CurrentEntrepreneur,
    call_id: Uuid,
    body: ResultBody,
) -> Result<Recorded, CallError> {
    let note = body
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned);
    if note
        .as_deref()
        .is_some_and(|n| n.chars().count() > NOTE_MAX_CHARS)
    {
        return Ok(refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "note_too_long",
            "Keep the note to 1,000 characters.",
        ));
    }
    let result = match body.result.as_str() {
        "will_pay" => CallResult::WillPay,
        "wants_change" => CallResult::WantsChange { note: note.clone() },
        "no_answer" => CallResult::NoAnswer,
        "not_interested" => CallResult::NotInterested,
        "call_back" => match body.call_back_at {
            Some(at) => CallResult::CallBack { at },
            None => {
                return Ok(refusal(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "call_back_time_needed",
                    "Pick the time to call back.",
                ))
            }
        },
        _ => {
            return Ok(refusal(
                StatusCode::UNPROCESSABLE_ENTITY,
                "bad_result",
                "That is not a result we know.",
            ))
        }
    };

    let now = state.clock.now();
    let ports = &state.ports;
    let mut tx = state.pool.begin().await?;
    let Some(call) = store::lock_own(&mut tx, call_id, me.id).await? else {
        return Ok(Recorded::NotFound);
    };
    let Some(call_state) = state_of(&call.state) else {
        return Err(CallError::Other(format!(
            "unknown call state {}",
            call.state
        )));
    };
    let max_tries = int_setting(&mut tx, "calls.max_tries").await?;
    let transition = match call_rules::record(
        &Call {
            state: call_state,
            tries_used: u32::try_from(call.tries_used).unwrap_or(0),
        },
        &result,
        now,
        u32::try_from(max_tries).unwrap_or(3),
    ) {
        Ok(transition) => transition,
        Err(RecordError::AlreadyClosed) => {
            let last: Option<String> = sqlx::query_scalar(
                "SELECT result FROM ss_call_attempts WHERE call_id = $1 \
                 ORDER BY try_no DESC LIMIT 1",
            )
            .bind(call_id)
            .fetch_optional(&mut *tx)
            .await?;
            return Ok(Recorded::Closed(last));
        }
        Err(RecordError::WantsChangeNeedsNote) => {
            return Ok(refusal(
                StatusCode::UNPROCESSABLE_ENTITY,
                "note_needed",
                "Say what they want changed.",
            ))
        }
        Err(RecordError::CallBackNotInFuture) => {
            return Ok(refusal(
                StatusCode::UNPROCESSABLE_ENTITY,
                "call_back_in_the_past",
                "Pick a time that has not passed.",
            ))
        }
        Err(RecordError::NotAssigned) => return Ok(Recorded::NotFound),
    };

    // The effects first, through the ports, in this transaction: a port that fails rolls the
    // whole result back, so nothing is half done and the same result can be sent again.
    let mut link_sent_at = None;
    let mut call_back_at = None;
    for effect in &transition.effects {
        match effect {
            Effect::SendLink => {
                link_sent_at = Some(
                    ports
                        .pay_link
                        .send(&mut tx, call.business_id, me.id)
                        .await?
                        .sent_at,
                );
            }
            Effect::ChangeRequest => {
                ports
                    .change_requests
                    .request(
                        &mut tx,
                        call.business_id,
                        note.as_deref().unwrap_or_default(),
                        Some(me.id),
                    )
                    .await?;
            }
            Effect::StopList => {
                if let Some(cell) = store::business_cell(&mut tx, call.business_id).await? {
                    ports
                        .stop_list
                        .add(&mut tx, &cell, "not interested on a call")
                        .await?;
                }
            }
            Effect::MarkLost => {
                let why = if body.result == "no_answer" {
                    "no answer after every try"
                } else {
                    "not interested on a call"
                };
                ports
                    .pipeline
                    .mark_lost(&mut tx, call.business_id, why)
                    .await?;
            }
            Effect::ScheduleCallBack(at) => call_back_at = Some(*at),
        }
    }

    let (try_no, last_recorded) = store::next_try(&mut tx, call_id).await?;
    let latest = store::latest_reveal(&mut tx, me.id, call_id).await?;
    let call_started_at = started_this_try(latest.as_ref(), last_recorded);
    let attempt = store::insert_attempt(
        &mut tx,
        &store::NewAttempt {
            call_id,
            business_id: call.business_id,
            entrepreneur_id: me.id,
            try_no,
            result: body.result.clone(),
            note: note.clone(),
            call_started_at,
            recorded_at: now,
            call_back_at,
            link_sent_at,
        },
    )
    .await?;

    let closed = matches!(transition.state, CallState::Done | CallState::LeftList);
    store::apply_change(
        &mut tx,
        call_id,
        &store::CallChange {
            state: transition.state.as_str().to_owned(),
            tries_used: i32::try_from(transition.tries_used).unwrap_or(i32::MAX),
            call_back_at,
            closed_at: closed.then_some(now),
            close_reason: closed.then(|| body.result.clone()),
        },
    )
    .await?;

    // A person covering for someone earns the day.
    cover_evidence::note(
        &mut tx,
        jhb_day(now),
        call.business_id,
        me.id,
        CoverKind::Call,
        attempt.id,
    )
    .await?;

    let mut trial_done = false;
    if call.is_trial && me.status == Status::Trial {
        let recorded = store::trial_calls_recorded(&mut tx, me.id).await?;
        let needed = int_setting(&mut tx, "entrepreneurs.trial_calls").await?;
        trial_done = lifecycle::trial_done(
            u32::try_from(recorded).unwrap_or(u32::MAX),
            u32::try_from(needed).unwrap_or(u32::MAX),
        );
        if trial_done {
            ports
                .needs
                .raise(
                    &mut tx,
                    "entrepreneur_trial_done",
                    me.id,
                    "A person on trial has made their trial calls. Review them.",
                )
                .await?;
        }
    }

    activity::record(
        &mut tx,
        Entry {
            actor: Actor::Entrepreneur(me.id),
            action: "call.recorded",
            target: Target::new("call", call_id),
            details: json!({
                "result": body.result,
                "try": try_no,
                "businessId": call.business_id,
                "isTrial": call.is_trial,
            }),
        },
    )
    .await?;
    tx.commit().await?;

    Ok(Recorded::Done(json!({
        "call": {
            "id": call_id,
            "state": transition.state.as_str(),
            "triesUsed": transition.tries_used,
            "callBackAt": call_back_at,
        },
        "attempt": {
            "id": attempt.id,
            "tryNo": attempt.try_no,
            "recordedAt": attempt.recorded_at,
            "linkSentAt": attempt.link_sent_at,
        },
        "trialDone": trial_done,
    })))
}

// ---- GET /api/ss/team/trial -----------------------------------------------------------------

async fn get_trial(State(state): State<EntrepreneurState>, me: CurrentEntrepreneur) -> Response {
    if let Err(refused) = open_to(&me) {
        return refused;
    }
    match trial_view(&state, me.id).await {
        Ok(body) => Json(body).into_response(),
        Err(e) => failed(&e),
    }
}

async fn trial_view(state: &EntrepreneurState, person: Uuid) -> Result<Value, CallError> {
    let mut conn = state.pool.acquire().await?;
    let done = store::trial_calls_recorded(&mut conn, person).await?;
    let of = int_setting(&mut conn, "entrepreneurs.trial_calls").await?;
    // Exactly the brief's answer, `{ done, of }`: the waiting trial calls are on the call list
    // like every other call, so this route carries no second copy of them.
    Ok(json!({"done": done, "of": of}))
}

// ---- POST /api/ss/entrepreneurs/calls/share-out ---------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ShareOutBody {
    #[serde(default)]
    entrepreneur_id: Option<Uuid>,
}

async fn share_out(
    State(state): State<EntrepreneurState>,
    admin: CurrentAdmin,
    body: Bytes,
) -> Response {
    if let Err(e) = require(&admin, SHARE_OUT_PERMISSION) {
        return e.into_response();
    }
    let only = if body.iter().all(u8::is_ascii_whitespace) {
        None
    } else {
        match serde_json::from_slice::<ShareOutBody>(&body) {
            Ok(parsed) => parsed.entrepreneur_id,
            Err(_) => {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    "bad_body",
                    "Send nothing, or an entrepreneurId.",
                )
            }
        }
    };
    match share_out_now(&state, &admin, only).await {
        Ok(Some(given)) => Json(json!({"given": given})).into_response(),
        Ok(None) => error_response(
            StatusCode::CONFLICT,
            "not_available",
            "That person cannot take calls now.",
        ),
        Err(e) => failed(&e),
    }
}

/// Give out the waiting calls now. `None` when `only` is not somebody who can take calls.
async fn share_out_now(
    state: &EntrepreneurState,
    admin: &CurrentAdmin,
    only: Option<Uuid>,
) -> Result<Option<u64>, CallError> {
    let now = state.clock.now();
    let mut conn = state.pool.acquire().await?;
    let mut pool = GiveOut::load(&mut conn, only, true).await?;
    if only.is_some() && pool.people.is_empty() {
        return Ok(None);
    }
    let waiting = store::waiting_unassigned(&mut conn, SWEEP_BATCH).await?;
    let given = give_out(&mut conn, &state.ports, now, &waiting, &mut pool).await?;
    let mut tx = conn.begin().await?;
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(admin.id),
            action: "calls.shared_out",
            target: Target::new(
                "calls",
                only.map_or_else(|| "all".to_owned(), |id| id.to_string()),
            ),
            details: json!({"given": given, "entrepreneurId": only}),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Some(given))
}

// ---- the owner's one tap --------------------------------------------------------------------

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// Make the one tap link of an attempt: a 128 bit random token, of which only the hash is kept.
/// Returns the token to put in the link, or `None` when the attempt has a link already. The card
/// in the owner's chat that carries it is a later task.
pub async fn issue_helpful_token(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<String>, sqlx::Error> {
    let token = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 16]>());
    let made = store::insert_helpful(conn, attempt_id, &token_hash(&token), now).await?;
    Ok(made.then_some(token))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TapBody {
    helpful: bool,
}

/// A token as [`issue_helpful_token`] makes it: 16 bytes, base64 without padding.
fn token_shape_ok(token: &str) -> bool {
    token.len() == 22
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

async fn tap_helpful(
    State(state): State<EntrepreneurState>,
    Path(token): Path<String>,
    body: Bytes,
) -> Response {
    if !token_shape_ok(&token) {
        return not_found();
    }
    let Ok(tap) = serde_json::from_slice::<TapBody>(&body) else {
        return error_response(
            StatusCode::BAD_REQUEST,
            "bad_body",
            "Send helpful as true or false.",
        );
    };
    let outcome = async {
        let mut conn = state.pool.acquire().await?;
        store::tap_helpful(
            &mut conn,
            &token_hash(&token),
            tap.helpful,
            state.clock.now(),
        )
        .await
    }
    .await;
    match outcome {
        Ok(store::Tap::Recorded) => Json(json!({"thanks": true})).into_response(),
        Ok(store::Tap::AlreadyTapped) => error_response(
            StatusCode::GONE,
            "already_tapped",
            "This link has been used.",
        ),
        Ok(store::Tap::Unknown) => not_found(),
        Err(e) => failed(&CallError::Database(e)),
    }
}

// ---- registration ---------------------------------------------------------------------------

/// The HTTP routes of this module.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new()
        .route("/api/ss/team/calls", get(list_calls))
        .route("/api/ss/team/calls/{id}", get(get_call))
        .route("/api/ss/team/calls/{id}/dial", post(dial))
        .route("/api/ss/team/calls/{id}/result", post(post_result))
        .route("/api/ss/team/trial", get(get_trial))
        .route("/api/ss/entrepreneurs/calls/share-out", post(share_out))
        // The owner's tap: anyone with the link, no sign-in, so a small body.
        .route("/api/ss/helpful/{token}", post(tap_helpful))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

#[cfg(test)]
mod tests {
    use chrono::Datelike;

    use super::*;

    fn s(text: &str) -> String {
        text.to_owned()
    }

    #[test]
    fn hours_follow_the_days_and_parts_of_the_day() {
        let hours = hours_for(&[1, 3], &[s("mornings"), s("evening")]);
        assert_eq!(hours.len(), 4);
        assert!(hours.iter().any(|h| h.day == chrono::Weekday::Mon
            && h.from == NaiveTime::from_hms_opt(6, 0, 0).unwrap()
            && h.to == NaiveTime::from_hms_opt(12, 0, 0).unwrap()));
        assert!(hours.iter().any(|h| h.day == chrono::Weekday::Wed
            && h.from == NaiveTime::from_hms_opt(17, 0, 0).unwrap()));
    }

    #[test]
    fn a_person_who_named_no_known_part_works_office_hours_and_nobody_works_no_days() {
        let hours = hours_for(&[5], &[s("whenever")]);
        assert_eq!(hours.len(), 1);
        assert_eq!(hours[0].from, NaiveTime::from_hms_opt(8, 0, 0).unwrap());
        assert!(hours_for(&[], &[s("morning")]).is_empty());
        assert!(hours_for(&[9, 0], &[]).is_empty());
    }

    #[test]
    fn share_out_hours_cover_every_day() {
        let hours = all_week();
        assert_eq!(hours.len(), 7);
        let days: std::collections::HashSet<_> =
            hours.iter().map(|h| h.day.num_days_from_monday()).collect();
        assert_eq!(days.len(), 7);
    }

    #[test]
    fn the_johannesburg_day_is_two_hours_ahead() {
        let late = DateTime::parse_from_rfc3339("2026-12-31T22:30:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(jhb_day(late).to_string(), "2027-01-01");
        let earlier = DateTime::parse_from_rfc3339("2026-12-31T21:59:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(jhb_day(earlier).to_string(), "2026-12-31");
        assert_eq!(late.date_naive().month(), 12);
    }

    #[test]
    fn a_cursor_round_trips() {
        let row = store::ListRow {
            id: Uuid::from_u128(7),
            business_id: Uuid::nil(),
            reason: s("offer_ignored"),
            state: s("to_call"),
            tries_used: 0,
            call_back_at: None,
            is_trial: false,
            created_at: DateTime::from_timestamp_micros(1_780_000_000_123_456).unwrap(),
            closed_at: None,
            business_name: None,
            last_result: None,
        };
        let text = cursor_text(&row);
        assert_eq!(parse_cursor(&text), Some((row.created_at, row.id)));
        assert_eq!(parse_cursor("nonsense"), None);
        assert_eq!(parse_cursor("12-not-a-uuid"), None);
    }

    #[test]
    fn only_a_reveal_made_after_the_last_attempt_belongs_to_this_try() {
        let t = |m: i64| DateTime::<Utc>::from_timestamp(1_780_000_000 + m * 60, 0).unwrap();
        let line = json!({"startedAt": t(10)});
        assert_eq!(started_this_try(Some(&line), None), Some(t(10)));
        assert_eq!(started_this_try(Some(&line), Some(t(5))), Some(t(10)));
        assert_eq!(started_this_try(Some(&line), Some(t(10))), None);
        assert_eq!(started_this_try(Some(&line), Some(t(20))), None);
        assert_eq!(started_this_try(None, None), None);
        assert_eq!(started_this_try(Some(&json!({})), None), None);
    }

    #[test]
    fn the_first_name_is_the_first_word() {
        assert_eq!(first_name(Some("Ma Dlamini")), Some(s("Ma")));
        assert_eq!(first_name(Some("  Lerato  K. ")), Some(s("Lerato")));
        assert_eq!(first_name(Some("")), None);
        assert_eq!(first_name(None), None);
    }

    #[test]
    fn a_token_has_the_shape_the_issuer_makes() {
        let token = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 16]>());
        assert!(token_shape_ok(&token));
        assert!(!token_shape_ok("short"));
        assert!(!token_shape_ok(&"a".repeat(23)));
        assert!(!token_shape_ok(&format!("{}!", "a".repeat(21))));
    }
}
