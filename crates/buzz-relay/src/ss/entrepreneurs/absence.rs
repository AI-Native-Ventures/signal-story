//! Breaks, automatic pause, leaving and cover hand-over.
//!
//! Portal routes (an entrepreneur session, all under `/api/ss/team`):
//!
//! * `GET /break/preview?days=14`: `{ days, lessCents, label, labelCents, monthlyCents }`, what a
//!   break of that many days costs against what the person earns in a month (the pure engine's
//!   `break_preview`; "About R470" for 14 days on R1,000).
//! * `POST /break { length: "1w" | "2w" | "1m" | "until_i_say" }`: a `break_start` event dated
//!   today (a Johannesburg date) with `until` that many days on (`null` for "until I say"), the
//!   person becomes `on_break`, their open calls go back to the pool and each of their clients gets
//!   a cover.
//! * `POST /back`: a `resume` event, the person is `active`, the covers close. `409 not_away` when
//!   the person is not on a break or paused; `409 paused_by_admin` when an admin paused them (only
//!   an admin lifts that).
//! * `GET /leave/preview` and `POST /leave { reason }`: what stops, then a `left` event, the
//!   clients move by `entrepreneurs.leave_clients_to`, the commission rule
//!   `entrepreneurs.leave_commission` is written into the event, and every session ends.
//!
//! Admin routes (`ApproveEntrepreneurs`): `POST /api/ss/entrepreneurs/{id}/pause` and `.../resume`.
//!
//! The job `absence_sweep` follows the Clock: from 00:10 Johannesburg it ends breaks whose "until"
//! day has come (a `resume` event) and pauses an active person with no recorded call and no chat
//! reply for `entrepreneurs.pause_after_days` Johannesburg days (a `pause_start` event, the
//! hand-over and an alert). It runs every ten minutes and is safe to run any number of times and
//! on two machines at once: every change is made under a row lock on the person after checking
//! their status again, so a second run finds nothing left to do.
//!
//! ## Hand-over
//!
//! * Open calls (`to_call`, `call_back`) go back to the pool (`waiting_unassigned`).
//! * Every client of the person (an open `ss_business_entrepreneur` row or an open primary support
//!   assignment) gets one open cover assignment (`ss_support_assignments`, kind `cover`,
//!   `covers_for` the person): the active person with the fewest open assignments who still has
//!   room under `support.max_clients`, or nobody (`entrepreneur_id` null, Success) when no one is
//!   free. A cover joins the client's thread through the threads port.
//! * Coming back (resume, end of break) closes every cover of that person.
//!
//! ## Events and rows, nothing edited
//!
//! `ss_absence_events` is the ledger the pay engine counts absent days from; this module only
//! appends to it. Covers are assignment rows with `to_at` set when they close. Every time stamp
//! comes from the Clock, never from the database.
//!
//! ## Cost shapes (200 people, 5,000 businesses at ten times the expected size)
//!
//! * Hand-over of one person: one update by `ss_calls_person_idx`; one union of two index reads
//!   for the person's clients (`ss_business_entrepreneur_person_idx`,
//!   `ss_support_assignments_person_idx`, at most a few dozen rows); one grouped read of the active
//!   people and their open assignments (200 people, `ss_support_assignments_person_idx`); one insert
//!   per client.
//! * Sweep, breaks: the people on a break (a handful) with one top-1 read each of their newest
//!   `break_start` (`ss_absence_events_person_idx`).
//! * Sweep, pause: the active people (at most `entrepreneurs.max_active`, a few dozen) with one
//!   top-1 probe of `ss_call_attempts_person_idx` and one of `ss_absence_events_person_idx` each,
//!   then, only for those who look idle, one read of their chat replies through
//!   `ss_threads_business_unique` and `ss_messages_thread_idx`, bounded by the idle window.
//! * Preview: the person's clients (a few dozen) read by index, and the billing facts port paged by
//!   business id until the person's last client has been passed.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use buzz_core::ss::roles::Permission;
use buzz_core::ss_entrepreneurs::absence as engine;
use buzz_core::ss_entrepreneurs::commission::{
    stream_lines, BaseRule, BusinessMonth, Credit, PaidRule, Rules, Step, StreamKind,
    SupportPeriod, UpgradeRule,
};
use buzz_core::ss_entrepreneurs::lifecycle::{self, Event as Life, Status};
use chrono::{DateTime, Datelike, Days, FixedOffset, Months, NaiveDate, NaiveTime, Offset, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use super::alerts::{self, copy, Raised};
use super::auth::CurrentEntrepreneur;
use super::jobs::{Job, JobError};
use super::ports::PortError;
use super::EntrepreneurState;
use crate::ss::activity::{self, ActivityError, Actor, Entry, Target};
use crate::ss::permission::{require, CurrentAdmin};
use crate::ss::session::error_response;
use crate::ss::settings::{self, SettingError};

/// The permission the admin pause and resume need.
pub const ADMIN_PERMISSION: Permission = Permission::ApproveEntrepreneurs;

/// The activity actions this module writes.
pub const ACTIONS: [&str; 5] = [
    "break.started",
    "paused.auto",
    "entrepreneur.paused",
    "entrepreneur.resumed",
    "entrepreneur.left",
];

/// How often the sweep job runs. The sweep itself does nothing before 00:10 Johannesburg and is
/// idempotent, so this only says how soon after 00:10 (or after a clock move) it acts.
const SWEEP_EVERY: Duration = Duration::from_secs(600);

/// The sweep's working day starts at 00:10 Johannesburg.
const SWEEP_FROM: (u32, u32) = (0, 10);

/// The longest break preview the route answers (days).
const MAX_PREVIEW_DAYS: u32 = 62;

/// The longest reason for leaving, in characters.
const MAX_REASON_CHARS: usize = 500;

/// Billing facts are read in pages of this many businesses.
const FACTS_PAGE: i64 = 500;

// ---- time -----------------------------------------------------------------------------------

/// Johannesburg is UTC+2 all year, with no daylight saving.
fn sast() -> FixedOffset {
    FixedOffset::east_opt(2 * 3600).unwrap_or_else(|| Utc.fix())
}

/// The Johannesburg calendar day of an instant.
fn jhb_date(at: DateTime<Utc>) -> NaiveDate {
    at.with_timezone(&sast()).date_naive()
}

/// The pay date of the month starting `month_start`: `payouts.day` 0 is its last day, 1 to 28 that day.
fn pay_date(month_start: NaiveDate, payouts_day: i64) -> NaiveDate {
    if payouts_day <= 0 {
        month_start
            .checked_add_months(Months::new(1))
            .and_then(|next| next.pred_opt())
            .unwrap_or(month_start)
    } else {
        u32::try_from(payouts_day)
            .ok()
            .and_then(|day| month_start.with_day(day))
            .unwrap_or(month_start)
    }
}

// ---- errors ---------------------------------------------------------------------------------

/// Why a request or a sweep step did not happen.
#[derive(Debug)]
pub enum Failure {
    /// A refusal the caller can read.
    Refused {
        /// The status code.
        status: StatusCode,
        /// The short machine code.
        code: &'static str,
        /// The plain words.
        message: &'static str,
    },
    /// Something broke: the database, a port or a setting.
    Internal(String),
}

fn refuse(status: StatusCode, code: &'static str, message: &'static str) -> Failure {
    Failure::Refused {
        status,
        code,
        message,
    }
}

impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        Failure::Internal(format!("database error: {e}"))
    }
}

impl From<ActivityError> for Failure {
    fn from(e: ActivityError) -> Self {
        Failure::Internal(format!("activity error: {e}"))
    }
}

impl From<PortError> for Failure {
    fn from(e: PortError) -> Self {
        Failure::Internal(format!("port error: {e}"))
    }
}

impl From<SettingError> for Failure {
    fn from(e: SettingError) -> Self {
        Failure::Internal(format!("setting error: {e}"))
    }
}

impl From<Failure> for JobError {
    fn from(f: Failure) -> Self {
        match f {
            Failure::Refused { code, .. } => JobError::Other(code.to_owned()),
            Failure::Internal(text) => JobError::Other(text),
        }
    }
}

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        match self {
            Failure::Refused {
                status,
                code,
                message,
            } => error_response(status, code, message),
            Failure::Internal(text) => {
                tracing::error!(error = %text, "absence request failed");
                error_response(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "unavailable",
                    "Try again in a moment.",
                )
            }
        }
    }
}

// ---- settings -------------------------------------------------------------------------------

async fn setting_i64(conn: &mut PgConnection, key: &str) -> Result<i64, Failure> {
    settings::get_conn(conn, key)
        .await?
        .as_i64()
        .ok_or_else(|| Failure::Internal(format!("setting {key} is not a number")))
}

async fn setting_text(conn: &mut PgConnection, key: &str) -> Result<String, Failure> {
    settings::get_conn(conn, key)
        .await?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| Failure::Internal(format!("setting {key} is not text")))
}

async fn setting_u32(conn: &mut PgConnection, key: &str) -> Result<u32, Failure> {
    u32::try_from(setting_i64(conn, key).await?)
        .map_err(|_| Failure::Internal(format!("setting {key} is out of range")))
}

/// The commission engine's rules from the settings.
async fn commission_rules(conn: &mut PgConnection) -> Result<Rules, Failure> {
    Ok(Rules {
        step_bps: [
            setting_u32(conn, "commission.step_bps.brought_in").await?,
            setting_u32(conn, "commission.step_bps.got_yes").await?,
            setting_u32(conn, "commission.step_bps.got_payment").await?,
        ],
        support_cents: setting_i64(conn, "support.pay_cents").await?,
        month_days: setting_u32(conn, "billing.month_days").await?,
        upgrades: match setting_text(conn, "commission.upgrades").await?.as_str() {
            "never" => UpgradeRule::Never,
            _ => UpgradeRule::WithSupport,
        },
        paid: match setting_text(conn, "commission.paid").await?.as_str() {
            "first_month_only" => PaidRule::FirstMonthOnly,
            _ => PaidRule::EveryMonth,
        },
        base: match setting_text(conn, "commission.base").await?.as_str() {
            "plan_only" => BaseRule::PlanOnly,
            _ => BaseRule::Joined,
        },
    })
}

// ---- the person -----------------------------------------------------------------------------

struct Person {
    name: String,
    status: Status,
}

/// The person, locked for the rest of the transaction. `None` when there is no such person.
async fn lock_person(conn: &mut PgConnection, id: Uuid) -> Result<Option<Person>, Failure> {
    let row: Option<(Uuid, String, String)> =
        sqlx::query_as("SELECT id, name, status FROM ss_entrepreneurs WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?;
    row.map(|(_, name, status)| {
        Status::parse(&status)
            .map(|status| Person { name, status })
            .ok_or_else(|| Failure::Internal(format!("unknown status {status}")))
    })
    .transpose()
}

fn illegal() -> Failure {
    refuse(
        StatusCode::CONFLICT,
        "illegal_move",
        "That is not possible right now.",
    )
}

async fn set_status(conn: &mut PgConnection, id: Uuid, status: Status) -> Result<(), Failure> {
    sqlx::query("UPDATE ss_entrepreneurs SET status = $2 WHERE id = $1")
        .bind(id)
        .bind(status.as_str())
        .execute(&mut *conn)
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn add_event(
    conn: &mut PgConnection,
    who: Uuid,
    kind: &str,
    day: NaiveDate,
    until: Option<NaiveDate>,
    evidence: Value,
    created_by: Option<Uuid>,
    now: DateTime<Utc>,
) -> Result<(), Failure> {
    sqlx::query(
        "INSERT INTO ss_absence_events \
             (entrepreneur_id, kind, at, until, evidence, created_by, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(who)
    .bind(kind)
    .bind(day)
    .bind(until)
    .bind(evidence)
    .bind(created_by)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

// ---- hand-over ------------------------------------------------------------------------------

/// One client and who covers it now (`None` is Success).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Covered {
    /// The client.
    pub business_id: Uuid,
    /// The person who covers, or `None` for Success.
    pub cover: Option<Uuid>,
}

/// What a hand-over did.
#[derive(Debug, Default)]
pub struct HandOver {
    /// Open calls that went back to the pool.
    pub calls_returned: u64,
    /// The covers that were opened.
    pub covered: Vec<Covered>,
    /// Clients someone already covers for another absent person, so no new cover was opened
    /// (and no place in the pool was taken): the client keeps its existing cover.
    pub already_covered: Vec<Uuid>,
}

/// The clients of a person ($1): commission clients and primary support clients, open rows only.
pub(crate) const CLIENTS_OF_SQL: &str = "SELECT business_id FROM ss_business_entrepreneur \
          WHERE entrepreneur_id = $1 AND to_at IS NULL \
         UNION \
         SELECT business_id FROM ss_support_assignments \
          WHERE entrepreneur_id = $1 AND kind = 'primary' AND to_at IS NULL \
         ORDER BY 1";

/// The clients of a person: those they earn commission from and those they look after.
async fn clients_of(conn: &mut PgConnection, who: Uuid) -> Result<Vec<Uuid>, Failure> {
    let rows: Vec<(Uuid,)> = sqlx::query_as(CLIENTS_OF_SQL)
        .bind(who)
        .fetch_all(&mut *conn)
        .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// Active people other than $1 with their open assignment count, fewest first.
pub(crate) const FREE_PEOPLE_SQL: &str = "SELECT e.id, count(a.id) \
           FROM ss_entrepreneurs e \
           LEFT JOIN ss_support_assignments a ON a.entrepreneur_id = e.id AND a.to_at IS NULL \
          WHERE e.status = 'active' AND e.id <> $1 \
          GROUP BY e.id \
          ORDER BY 2, 1";

/// The active people other than `except`, each with how many assignments (primary or cover) they
/// hold open, fewest first.
async fn free_people(conn: &mut PgConnection, except: Uuid) -> Result<Vec<(Uuid, i64)>, Failure> {
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(FREE_PEOPLE_SQL)
        .bind(except)
        .fetch_all(&mut *conn)
        .await?;
    Ok(rows)
}

/// Serialize cover picking across transactions (one advisory lock per hand-over transaction),
/// so the free-people snapshot one hand-over reads cannot be spent twice by another. Callers
/// take it first thing in their transaction, before locking or updating the person row:
/// taken later, the holder's cover insert would wait (foreign key) on a transaction that has
/// updated its person and is itself waiting for this lock, and Postgres would deadlock them.
async fn lock_cover_pool(conn: &mut PgConnection) -> Result<(), Failure> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('ss_cover_pool'))")
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// The person with the fewest open assignments who still has room, and a place taken from them.
fn pick_free(pool: &mut [(Uuid, i64)], max_clients: i64) -> Option<Uuid> {
    let best = pool
        .iter_mut()
        .filter(|(_, load)| *load < max_clients)
        .min_by_key(|(id, load)| (*load, *id))?;
    best.1 += 1;
    Some(best.0)
}

/// Is `person` still tied to `business` (their client, or the one who looks after it)?
async fn still_theirs(
    conn: &mut PgConnection,
    business_id: Uuid,
    person: Uuid,
) -> Result<bool, Failure> {
    let held: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ss_business_entrepreneur \
                         WHERE business_id = $1 AND entrepreneur_id = $2 AND to_at IS NULL) \
             OR EXISTS (SELECT 1 FROM ss_support_assignments \
                         WHERE business_id = $1 AND entrepreneur_id = $2 AND to_at IS NULL)",
    )
    .bind(business_id)
    .bind(person)
    .fetch_one(&mut *conn)
    .await?;
    Ok(held)
}

/// Hand a person's work over: calls back to the pool, each client to a cover. Runs in the
/// caller's transaction, with the person already locked.
pub async fn hand_over(
    conn: &mut PgConnection,
    state: &EntrepreneurState,
    who: Uuid,
    now: DateTime<Utc>,
    reason: &str,
    created_by: Option<Uuid>,
) -> Result<HandOver, Failure> {
    let calls_returned = sqlx::query(
        "UPDATE ss_calls \
            SET state = 'waiting_unassigned', entrepreneur_id = NULL, assigned_at = NULL \
          WHERE entrepreneur_id = $1 AND state IN ('to_call', 'call_back')",
    )
    .bind(who)
    .execute(&mut *conn)
    .await?
    .rows_affected();

    let clients = clients_of(conn, who).await?;
    let max_clients = setting_i64(conn, "support.max_clients").await?;
    // The pool is read once, under a lock every hand-over and leave takes, so two hand-overs
    // running at once cannot both read the same free places and overfill `support.max_clients`.
    lock_cover_pool(conn).await?;
    let mut pool = free_people(conn, who).await?;
    let mut covered = Vec::new();
    let mut already_covered = Vec::new();
    for business_id in clients {
        let cover = pick_free(&mut pool, max_clients);
        let opened = sqlx::query(
            "INSERT INTO ss_support_assignments \
                 (business_id, entrepreneur_id, kind, covers_for, from_at, reason, created_by, created_at) \
             VALUES ($1, $2, 'cover', $3, $4, $5, $6, $4) \
             ON CONFLICT (business_id) WHERE to_at IS NULL AND kind = 'cover' DO NOTHING",
        )
        .bind(business_id)
        .bind(cover)
        .bind(who)
        .bind(now)
        .bind(reason)
        .bind(created_by)
        .execute(&mut *conn)
        .await?
        .rows_affected();
        if opened == 0 {
            // Someone already covers this client for another absent person: one cover at a
            // time. The client keeps that cover; say so in the result instead of dropping it.
            if let Some(person) = cover {
                give_back_place(&mut pool, person);
            }
            tracing::warn!(business = %business_id, for_person = %who, "client already covered for someone else, no new cover opened");
            already_covered.push(business_id);
            continue;
        }
        if let Some(person) = cover {
            state
                .ports
                .threads
                .add_participant(conn, business_id, person, created_by)
                .await?;
        }
        covered.push(Covered { business_id, cover });
    }
    Ok(HandOver {
        calls_returned,
        covered,
        already_covered,
    })
}

fn give_back_place(pool: &mut [(Uuid, i64)], person: Uuid) {
    if let Some(entry) = pool.iter_mut().find(|(id, _)| *id == person) {
        entry.1 -= 1;
    }
}

/// Close every cover of a person who is back (or gone). Returns the covers that were closed.
pub async fn close_covers(
    conn: &mut PgConnection,
    state: &EntrepreneurState,
    who: Uuid,
    now: DateTime<Utc>,
) -> Result<Vec<Covered>, Failure> {
    let rows: Vec<(Uuid, Option<Uuid>)> = sqlx::query_as(
        "UPDATE ss_support_assignments \
            SET to_at = GREATEST($2, from_at) \
          WHERE covers_for = $1 AND kind = 'cover' AND to_at IS NULL \
      RETURNING business_id, entrepreneur_id",
    )
    .bind(who)
    .bind(now)
    .fetch_all(&mut *conn)
    .await?;
    let mut closed = Vec::with_capacity(rows.len());
    for (business_id, cover) in rows {
        if let Some(person) = cover {
            if !still_theirs(conn, business_id, person).await? {
                state
                    .ports
                    .threads
                    .remove_participant(conn, business_id, person)
                    .await?;
            }
        }
        closed.push(Covered { business_id, cover });
    }
    Ok(closed)
}

/// One alert per person who now covers for `name`, for the caller to send after the commit.
async fn covering_alerts(
    conn: &mut PgConnection,
    now: DateTime<Utc>,
    name: &str,
    until: Option<NaiveDate>,
    covered: &[Covered],
) -> Result<Vec<Raised>, Failure> {
    let people: HashSet<Uuid> = covered.iter().filter_map(|c| c.cover).collect();
    let mut ordered: Vec<Uuid> = people.into_iter().collect();
    ordered.sort_unstable();
    let mut raised = Vec::with_capacity(ordered.len());
    for person in ordered {
        let words = copy::covering(name, until);
        raised.push(
            alerts::raise_at(
                conn,
                person,
                words.kind,
                &words.title,
                words.detail,
                None,
                now,
            )
            .await?,
        );
    }
    Ok(raised)
}

/// Send the notices of alerts that have been committed. The change behind them has already
/// committed, so a failed send is never returned as the change failing: each send is retried,
/// and a send that still fails is recorded in the log with its alert id. The alert rows are the
/// durable record, so a notice that failed is still on the person's screen.
async fn send_notices(state: &EntrepreneurState, raised: &[Raised]) {
    const ATTEMPTS: u32 = 3;
    for alert in raised {
        for attempt in 1..=ATTEMPTS {
            match alerts::notify(state, alert).await {
                Ok(()) => break,
                Err(e) if attempt == ATTEMPTS => {
                    tracing::error!(
                        error = %e,
                        alert = %alert.id,
                        person = %alert.entrepreneur_id,
                        kind = %alert.kind,
                        "could not send an alert notice after retries; the alert row stands"
                    );
                }
                Err(e) => {
                    tracing::warn!(
                        error = %e,
                        alert = %alert.id,
                        attempt,
                        "alert notice send failed, retrying"
                    );
                    tokio::time::sleep(Duration::from_millis(u64::from(attempt) * 50)).await;
                }
            }
        }
    }
}

// ---- break ----------------------------------------------------------------------------------

/// How long a break is.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
pub enum Length {
    /// One week.
    #[serde(rename = "1w")]
    OneWeek,
    /// Two weeks.
    #[serde(rename = "2w")]
    TwoWeeks,
    /// One month.
    #[serde(rename = "1m")]
    OneMonth,
    /// Until the person says they are back.
    #[serde(rename = "until_i_say")]
    UntilISay,
}

impl Length {
    fn as_str(self) -> &'static str {
        match self {
            Length::OneWeek => "1w",
            Length::TwoWeeks => "2w",
            Length::OneMonth => "1m",
            Length::UntilISay => "until_i_say",
        }
    }

    /// The first day back, when the break has an end.
    fn until(self, today: NaiveDate) -> Option<NaiveDate> {
        match self {
            Length::OneWeek => today.checked_add_days(Days::new(7)),
            Length::TwoWeeks => today.checked_add_days(Days::new(14)),
            Length::OneMonth => today.checked_add_months(Months::new(1)),
            Length::UntilISay => None,
        }
    }
}

#[derive(Deserialize)]
struct BreakBody {
    length: Length,
}

/// The routes read only the person's own data: every one of them takes the id from the session.
#[derive(Deserialize)]
struct PreviewQuery {
    days: Option<u32>,
}

async fn break_preview_route(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Query(query): Query<PreviewQuery>,
) -> Result<Json<Value>, Response> {
    me.require_status(&[Status::Active])
        .map_err(IntoResponse::into_response)?;
    let days = query.days.unwrap_or(14);
    if days == 0 || days > MAX_PREVIEW_DAYS {
        return Err(refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bad_days",
            "Pick a number of days from 1 to 62.",
        )
        .into_response());
    }
    let today = jhb_date(state.clock.now());
    let monthly = monthly_pay(&state, me.id, today)
        .await
        .map_err(IntoResponse::into_response)?;
    let mut conn = state
        .pool
        .acquire()
        .await
        .map_err(|e| Failure::from(e).into_response())?;
    let month_days = setting_u32(&mut conn, "billing.month_days")
        .await
        .map_err(IntoResponse::into_response)?;
    let preview = engine::break_preview(monthly.total(), days, month_days);
    Ok(Json(json!({
        "days": days,
        "lessCents": preview.less_cents,
        "labelCents": preview.label_cents,
        "label": preview.label,
        "monthlyCents": monthly.total(),
    })))
}

async fn start_break(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Json(body): Json<BreakBody>,
) -> Result<Json<Value>, Response> {
    me.require_status(&[Status::Active])
        .map_err(IntoResponse::into_response)?;
    let out = take_break(&state, me.id, body.length)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(Json(out))
}

/// Start a break for `who` (the route's work, kept apart so tests and the sweep can reach it).
pub async fn take_break(
    state: &EntrepreneurState,
    who: Uuid,
    length: Length,
) -> Result<Value, Failure> {
    let now = state.clock.now();
    let today = jhb_date(now);
    let until = length.until(today);
    let mut tx = state.pool.begin().await?;
    lock_cover_pool(&mut tx).await?;
    let person = lock_person(&mut tx, who)
        .await?
        .ok_or_else(|| refuse(StatusCode::NOT_FOUND, "not_found", "No such person."))?;
    let next = lifecycle::transition(person.status, Life::TakeBreak).map_err(|_| illegal())?;
    add_event(
        &mut tx,
        who,
        "break_start",
        today,
        until,
        json!({ "length": length.as_str(), "by": "self" }),
        None,
        now,
    )
    .await?;
    set_status(&mut tx, who, next).await?;
    let handed = hand_over(&mut tx, state, who, now, "break", None).await?;
    let raised = covering_alerts(&mut tx, now, &person.name, until, &handed.covered).await?;
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::Entrepreneur(who),
            action: "break.started",
            target: Target::new("entrepreneur", who),
            details: json!({
                "length": length.as_str(),
                "until": until.map(|d| d.to_string()),
                "callsReturned": handed.calls_returned,
                "clientsCovered": handed.covered.len(),
                "alreadyCovered": handed.already_covered.len(),
            }),
        },
    )
    .await?;
    tx.commit().await?;
    send_notices(state, &raised).await;
    Ok(json!({
        "status": next.as_str(),
        "until": until.map(|d| d.to_string()),
        "callsReturned": handed.calls_returned,
        "clientsCovered": handed.covered.len(),
        "alreadyCovered": handed.already_covered.len(),
    }))
}

// ---- back, pause and resume -----------------------------------------------------------------

/// Who ended an absence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum By {
    /// The person, from their own screen.
    SelfService,
    /// An admin.
    Admin(Uuid),
    /// The sweep, because a break reached its day.
    Sweep,
}

impl By {
    fn label(self) -> &'static str {
        match self {
            By::SelfService => "self",
            By::Admin(_) => "admin",
            By::Sweep => "sweep",
        }
    }

    fn actor(self, who: Uuid) -> Actor {
        match self {
            By::SelfService => Actor::Entrepreneur(who),
            By::Admin(id) => Actor::admin(id),
            By::Sweep => Actor::system(),
        }
    }

    fn admin_id(self) -> Option<Uuid> {
        match self {
            By::Admin(id) => Some(id),
            _ => None,
        }
    }
}

/// Whether the newest pause of this person was made by an admin and not yet ended. Newest is by
/// `created_at`, as in [`ENDING_BREAKS_SQL`]: the day alone cannot order two events of one day.
async fn paused_by_admin(conn: &mut PgConnection, who: Uuid) -> Result<bool, Failure> {
    let row: Option<(String, Value)> = sqlx::query_as(
        "SELECT kind, evidence FROM ss_absence_events \
          WHERE entrepreneur_id = $1 AND kind IN ('pause_start', 'resume', 'left') \
          ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(who)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.is_some_and(|(kind, evidence)| {
        kind == "pause_start" && evidence.get("by").and_then(Value::as_str) == Some("admin")
    }))
}

/// End a break or a pause: a `resume` event, back to `active`, the covers closed.
async fn come_back(state: &EntrepreneurState, who: Uuid, by: By) -> Result<Option<Value>, Failure> {
    let now = state.clock.now();
    let today = jhb_date(now);
    let mut tx = state.pool.begin().await?;
    let person = lock_person(&mut tx, who)
        .await?
        .ok_or_else(|| refuse(StatusCode::NOT_FOUND, "not_found", "No such person."))?;
    if by == By::Sweep && person.status != Status::OnBreak {
        // Someone else ended it between the sweep's read and now.
        return Ok(None);
    }
    if !matches!(person.status, Status::OnBreak | Status::Paused) {
        return Err(match by {
            By::SelfService => refuse(
                StatusCode::CONFLICT,
                "not_away",
                "You are not on a break or paused.",
            ),
            _ => illegal(),
        });
    }
    if by == By::SelfService
        && person.status == Status::Paused
        && paused_by_admin(&mut tx, who).await?
    {
        return Err(refuse(
            StatusCode::CONFLICT,
            "paused_by_admin",
            "We paused your calls. Ask us to turn them back on.",
        ));
    }
    let next = lifecycle::transition(person.status, Life::Resume).map_err(|_| illegal())?;
    add_event(
        &mut tx,
        who,
        "resume",
        today,
        None,
        json!({ "by": by.label() }),
        by.admin_id(),
        now,
    )
    .await?;
    set_status(&mut tx, who, next).await?;
    let closed = close_covers(&mut tx, state, who, now).await?;
    let mut raised = Vec::new();
    let words = match by {
        By::Admin(_) => Some(copy::resumed_by_admin()),
        By::Sweep => Some(copy::break_over()),
        By::SelfService => None,
    };
    if let Some(words) = words {
        raised.push(
            alerts::raise_at(
                &mut tx,
                who,
                words.kind,
                &words.title,
                words.detail,
                None,
                now,
            )
            .await?,
        );
    }
    activity::record(
        &mut tx,
        Entry {
            actor: by.actor(who),
            action: "entrepreneur.resumed",
            target: Target::new("entrepreneur", who),
            details: json!({ "by": by.label(), "coversClosed": closed.len() }),
        },
    )
    .await?;
    tx.commit().await?;
    send_notices(state, &raised).await;
    Ok(Some(
        json!({ "status": next.as_str(), "coversClosed": closed.len() }),
    ))
}

async fn back_route(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
) -> Result<Json<Value>, Response> {
    let out = come_back(&state, me.id, By::SelfService)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(Json(out.unwrap_or_else(|| json!({ "status": "active" }))))
}

/// The last activity of one person: the later of when they became active, their newest resume
/// and their newest recorded call (the single-person form of [`ACTIVE_LAST_CALL_SQL`]).
async fn last_activity(conn: &mut PgConnection, who: Uuid) -> Result<DateTime<Utc>, Failure> {
    let last: DateTime<Utc> = sqlx::query_scalar(
        "SELECT GREATEST(coalesce(e.active_from, e.approved_at, e.created_at), \
                         (r.last_resume::timestamp AT TIME ZONE 'Africa/Johannesburg'), \
                         c.last_call) \
           FROM ss_entrepreneurs e \
           LEFT JOIN LATERAL (SELECT max(a.recorded_at) AS last_call \
                                FROM ss_call_attempts a WHERE a.entrepreneur_id = e.id) c ON true \
           LEFT JOIN LATERAL (SELECT max(v.at) AS last_resume \
                                FROM ss_absence_events v \
                               WHERE v.entrepreneur_id = e.id AND v.kind = 'resume') r ON true \
          WHERE e.id = $1",
    )
    .bind(who)
    .fetch_one(&mut *conn)
    .await?;
    Ok(last)
}

/// Pause a person (an admin's pause, or the sweep's when `idle_days` is given).
async fn pause_person(
    state: &EntrepreneurState,
    who: Uuid,
    by: By,
    idle_days: Option<i64>,
) -> Result<Option<Value>, Failure> {
    let now = state.clock.now();
    let today = jhb_date(now);
    let mut tx = state.pool.begin().await?;
    lock_cover_pool(&mut tx).await?;
    let person = lock_person(&mut tx, who)
        .await?
        .ok_or_else(|| refuse(StatusCode::NOT_FOUND, "not_found", "No such person."))?;
    if by == By::Sweep && person.status != Status::Active {
        // Another machine paused them, or they left the active list, since the sweep looked.
        return Ok(None);
    }
    let idle_days = if by == By::Sweep {
        // (activity re-read below, under the lock taken at the transaction start)
        // The sweep decided from a read taken before this lock. Re-read the activity now, under
        // the lock: a call or chat reply recorded in between counts, and its idle days are the
        // ones the pause is reported with.
        let days = u32::try_from(setting_i64(&mut tx, "entrepreneurs.pause_after_days").await?)
            .unwrap_or(u32::MAX);
        let mut last = last_activity(&mut tx, who).await?;
        let chats = last_chat_replies(&mut tx, &[who], last).await?;
        if let Some(chat) = chats.get(&who) {
            last = last.max(*chat);
        }
        if !lifecycle::should_pause(Status::Active, last, today, days) {
            return Ok(None);
        }
        Some(lifecycle::idle_days(last, today))
    } else {
        idle_days
    };
    let next = lifecycle::transition(person.status, Life::Pause).map_err(|_| illegal())?;
    add_event(
        &mut tx,
        who,
        "pause_start",
        today,
        None,
        match idle_days {
            Some(days) => json!({ "by": by.label(), "idleDays": days }),
            None => json!({ "by": by.label() }),
        },
        by.admin_id(),
        now,
    )
    .await?;
    set_status(&mut tx, who, next).await?;
    let handed = hand_over(&mut tx, state, who, now, "pause", by.admin_id()).await?;
    let mut raised = covering_alerts(&mut tx, now, &person.name, None, &handed.covered).await?;
    let words = match idle_days {
        Some(days) if by == By::Sweep => copy::paused_for_no_activity(days),
        _ => copy::paused_by_admin(),
    };
    raised.push(
        alerts::raise_at(
            &mut tx,
            who,
            words.kind,
            &words.title,
            words.detail,
            None,
            now,
        )
        .await?,
    );
    activity::record(
        &mut tx,
        Entry {
            actor: by.actor(who),
            action: if by == By::Sweep {
                "paused.auto"
            } else {
                "entrepreneur.paused"
            },
            target: Target::new("entrepreneur", who),
            details: json!({
                "by": by.label(),
                "idleDays": idle_days,
                "callsReturned": handed.calls_returned,
                "clientsCovered": handed.covered.len(),
                "alreadyCovered": handed.already_covered.len(),
            }),
        },
    )
    .await?;
    tx.commit().await?;
    send_notices(state, &raised).await;
    Ok(Some(json!({
        "status": next.as_str(),
        "callsReturned": handed.calls_returned,
        "clientsCovered": handed.covered.len(),
        "alreadyCovered": handed.already_covered.len(),
    })))
}

async fn admin_pause(
    State(state): State<EntrepreneurState>,
    admin: CurrentAdmin,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, Response> {
    require(&admin, ADMIN_PERMISSION).map_err(IntoResponse::into_response)?;
    let out = pause_person(&state, id, By::Admin(admin.id), None)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(Json(out.unwrap_or_else(|| json!({ "status": "paused" }))))
}

async fn admin_resume(
    State(state): State<EntrepreneurState>,
    admin: CurrentAdmin,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, Response> {
    require(&admin, ADMIN_PERMISSION).map_err(IntoResponse::into_response)?;
    let out = come_back(&state, id, By::Admin(admin.id))
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(Json(out.unwrap_or_else(|| json!({ "status": "active" }))))
}

// ---- what a person earns in a month ---------------------------------------------------------

/// What a person earns from their clients in a month, before any absence.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Monthly {
    /// Commission across clients.
    pub commission_cents: i64,
    /// How many clients that commission comes from.
    pub commission_clients: usize,
    /// Support pay across the clients they look after.
    pub support_cents: i64,
    /// The clients they look after.
    pub support_clients: Vec<Uuid>,
}

impl Monthly {
    /// Commission and support together.
    pub fn total(&self) -> i64 {
        self.commission_cents.saturating_add(self.support_cents)
    }
}

/// The person's monthly amounts from the commission engine, for the month of `today`, or the month
/// before when this one has nothing yet (early in a month nobody has paid).
pub async fn monthly_pay(
    state: &EntrepreneurState,
    who: Uuid,
    today: NaiveDate,
) -> Result<Monthly, Failure> {
    let this_month = today.with_day(1).unwrap_or(today);
    let found = monthly_pay_for(state, who, this_month).await?;
    if found.total() > 0 {
        return Ok(found);
    }
    match this_month.checked_sub_months(Months::new(1)) {
        Some(before) => {
            let earlier = monthly_pay_for(state, who, before).await?;
            // Who they look after is always today's list.
            Ok(Monthly {
                support_clients: found.support_clients,
                ..earlier
            })
        }
        None => Ok(found),
    }
}

/// One `ss_support_assignments` row as `monthly_pay_for` reads it: business, from, to, supporter.
type SupportRow = (Uuid, DateTime<Utc>, Option<DateTime<Utc>>, Option<Uuid>);

/// The businesses a person looks after now ($1), by the primary assignment index.
pub(crate) const SUPPORTED_SQL: &str = "SELECT business_id FROM ss_support_assignments \
          WHERE entrepreneur_id = $1 AND kind = 'primary' AND to_at IS NULL ORDER BY 1";

/// The live step credits of the person's clients ($1 the client ids): one read by
/// `ss_step_credits_live_idx`, each row checked against the unique reverses index.
pub(crate) const CREDITS_SQL: &str = "SELECT c.business_id, c.step, c.entrepreneur_id \
          FROM ss_step_credits c \
          WHERE c.business_id = ANY($1) AND c.reverses_id IS NULL AND c.entrepreneur_id IS NOT NULL \
            AND NOT EXISTS (SELECT 1 FROM ss_step_credits r WHERE r.reverses_id = c.id)";

/// Every primary support period of the person's clients ($1 the client ids), by the business
/// history index.
pub(crate) const SUPPORT_ROWS_SQL: &str = "SELECT business_id, from_at, to_at, entrepreneur_id \
          FROM ss_support_assignments \
          WHERE business_id = ANY($1) AND kind = 'primary' AND entrepreneur_id IS NOT NULL";

async fn monthly_pay_for(
    state: &EntrepreneurState,
    who: Uuid,
    month_start: NaiveDate,
) -> Result<Monthly, Failure> {
    let mut conn = state.pool.acquire().await?;
    let rules = commission_rules(&mut conn).await?;
    let clients = clients_of(&mut conn, who).await?;
    let supported: Vec<(Uuid,)> = sqlx::query_as(SUPPORTED_SQL)
        .bind(who)
        .fetch_all(&mut *conn)
        .await?;
    let mut out = Monthly {
        support_clients: supported.into_iter().map(|(id,)| id).collect(),
        ..Monthly::default()
    };
    let Some(last) = clients.last().copied() else {
        return Ok(out);
    };

    let credit_rows: Vec<(Uuid, String, Uuid)> = sqlx::query_as(CREDITS_SQL)
        .bind(&clients)
        .fetch_all(&mut *conn)
        .await?;
    let mut credits: HashMap<Uuid, Vec<Credit>> = HashMap::new();
    for (business_id, step, entrepreneur_id) in credit_rows {
        let step = match step.as_str() {
            "brought_in" => Step::BroughtIn,
            "got_yes" => Step::GotYes,
            "got_payment" => Step::GotPayment,
            _ => continue,
        };
        credits.entry(business_id).or_default().push(Credit {
            entrepreneur_id,
            step,
        });
    }

    let support_rows: Vec<SupportRow> = sqlx::query_as(SUPPORT_ROWS_SQL)
        .bind(&clients)
        .fetch_all(&mut *conn)
        .await?;
    let mut periods: HashMap<Uuid, Vec<SupportPeriod>> = HashMap::new();
    let mut supporters: HashMap<Uuid, Uuid> = HashMap::new();
    for (business_id, from_at, to_at, supporter) in support_rows {
        periods.entry(business_id).or_default().push(SupportPeriod {
            started_on: jhb_date(from_at),
            ended_on: to_at.map(jhb_date),
        });
        if let (None, Some(supporter)) = (to_at, supporter) {
            supporters.insert(business_id, supporter);
        }
    }
    drop(conn);

    let wanted: HashSet<Uuid> = clients.iter().copied().collect();
    let mut after = None;
    loop {
        let page = state
            .ports
            .facts
            .month_billing(month_start, after, FACTS_PAGE)
            .await?;
        let Some(page_last) = page.last().map(|b| b.business_id) else {
            break;
        };
        for billing in &page {
            if !wanted.contains(&billing.business_id) {
                continue;
            }
            let month = BusinessMonth {
                business_id: billing.business_id,
                month_start,
                payments_in_month: billing.payments_in_month.clone(),
                items: billing.items.clone(),
                joined_on: billing.joined_on,
                support_periods: periods.remove(&billing.business_id).unwrap_or_default(),
                credits: credits.remove(&billing.business_id).unwrap_or_default(),
                supporter: supporters.get(&billing.business_id).copied(),
            };
            let mut commission_here = false;
            for stream in stream_lines(&rules, &month) {
                if stream.entrepreneur_id != who {
                    continue;
                }
                match stream.kind {
                    StreamKind::Commission => {
                        commission_here = true;
                        out.commission_cents =
                            out.commission_cents.saturating_add(stream.monthly_cents);
                    }
                    StreamKind::Support => {
                        out.support_cents = out.support_cents.saturating_add(stream.monthly_cents);
                    }
                }
            }
            if commission_here {
                out.commission_clients += 1;
            }
        }
        if usize::try_from(FACTS_PAGE).is_ok_and(|n| page.len() < n) || page_last >= last {
            break;
        }
        after = Some(page_last);
    }
    Ok(out)
}

// ---- leaving --------------------------------------------------------------------------------

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("{n} {one}")
    } else {
        format!("{n} {many}")
    }
}

async fn client_names(conn: &mut PgConnection, ids: &[Uuid]) -> Result<Vec<String>, Failure> {
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT name FROM ss_businesses WHERE id = ANY($1) ORDER BY name, id")
            .bind(ids)
            .fetch_all(&mut *conn)
            .await?;
    Ok(rows.into_iter().map(|(name,)| name).collect())
}

async fn leave_preview_route(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
) -> Result<Json<Value>, Response> {
    leave_preview(&state, me.id)
        .await
        .map(Json)
        .map_err(IntoResponse::into_response)
}

/// What stops when a person leaves, in the words of the Leave board.
pub async fn leave_preview(state: &EntrepreneurState, who: Uuid) -> Result<Value, Failure> {
    let now = state.clock.now();
    let today = jhb_date(now);
    let monthly = monthly_pay(state, who, today).await?;
    let mut conn = state.pool.acquire().await?;
    let commission_rule = setting_text(&mut conn, "entrepreneurs.leave_commission").await?;
    let clients_to = setting_text(&mut conn, "entrepreneurs.leave_clients_to").await?;
    let payouts_day = setting_i64(&mut conn, "payouts.day").await?;
    let names = client_names(&mut conn, &monthly.support_clients).await?;
    let stops = commission_rule != "carries_on";
    let month_start = today.with_day(1).unwrap_or(today);
    let pays_on = pay_date(month_start, payouts_day);

    let commission_title = if stops {
        "Your commission stops"
    } else {
        "Your commission carries on"
    };
    let commission_detail = format!(
        "{} a month from {}",
        copy::rand(monthly.commission_cents),
        plural(monthly.commission_clients, "client", "clients")
    );
    let goes_to = if clients_to == "success" {
        "Signal Story"
    } else {
        "someone else"
    };
    let support_detail = match names.len() {
        0 => "You do not look after any clients right now".to_owned(),
        1 => format!("{} moves to {goes_to}", names[0]),
        _ => format!("{} move to {goes_to}", names.join(", ")),
    };
    let payout_detail = format!(
        "For {} so far, on {}",
        copy::month_name(month_start.month()),
        copy::day_month(pays_on)
    );
    Ok(json!({
        "commissionStops": stops,
        "commissionCents": monthly.commission_cents,
        "commissionClients": monthly.commission_clients,
        "supportCents": monthly.support_cents,
        "supportClients": names,
        "clientsGoTo": clients_to,
        "finalPayoutOn": pays_on.to_string(),
        "lines": [
            {"key": "commission", "title": commission_title, "detail": commission_detail},
            {"key": "support", "title": "Your support pay stops", "detail": support_detail},
            {"key": "final_payout", "title": "You get a final payout", "detail": payout_detail},
        ],
    }))
}

#[derive(Deserialize)]
struct LeaveBody {
    reason: String,
}

async fn leave_route(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Json(body): Json<LeaveBody>,
) -> Result<Json<Value>, Response> {
    leave(&state, me.id, &body.reason)
        .await
        .map(Json)
        .map_err(IntoResponse::into_response)
}

/// Leave Signal Story: the `left` event, clients moved, every session ended.
pub async fn leave(state: &EntrepreneurState, who: Uuid, reason: &str) -> Result<Value, Failure> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > MAX_REASON_CHARS {
        return Err(refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "reason_needed",
            "Tell us why you are leaving, in a few words.",
        ));
    }
    let now = state.clock.now();
    let today = jhb_date(now);
    let mut tx = state.pool.begin().await?;
    lock_cover_pool(&mut tx).await?;
    let person = lock_person(&mut tx, who)
        .await?
        .ok_or_else(|| refuse(StatusCode::NOT_FOUND, "not_found", "No such person."))?;
    let next = lifecycle::transition(person.status, Life::Leave).map_err(|_| illegal())?;
    let commission_rule = setting_text(&mut tx, "entrepreneurs.leave_commission").await?;
    let clients_to = setting_text(&mut tx, "entrepreneurs.leave_clients_to").await?;
    let max_clients = setting_i64(&mut tx, "support.max_clients").await?;

    add_event(
        &mut tx,
        who,
        "left",
        today,
        None,
        json!({ "reason": reason, "commission": commission_rule, "clientsTo": clients_to }),
        None,
        now,
    )
    .await?;
    sqlx::query(
        "UPDATE ss_entrepreneurs SET status = $2, left_at = $3, leave_reason = $4 WHERE id = $1",
    )
    .bind(who)
    .bind(next.as_str())
    .bind(now)
    .bind(reason)
    .execute(&mut *tx)
    .await?;

    // Calls back to the pool.
    let calls_returned = sqlx::query(
        "UPDATE ss_calls \
            SET state = 'waiting_unassigned', entrepreneur_id = NULL, assigned_at = NULL \
          WHERE entrepreneur_id = $1 AND state IN ('to_call', 'call_back')",
    )
    .bind(who)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    // Covers held for the clients of someone away: close them and find a new cover, because this
    // person is gone.
    let held: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "UPDATE ss_support_assignments SET to_at = GREATEST($2, from_at) \
          WHERE entrepreneur_id = $1 AND kind = 'cover' AND to_at IS NULL \
      RETURNING business_id, covers_for",
    )
    .bind(who)
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;
    // Covers for this person end: their clients are moving for good.
    let ended = close_covers(&mut tx, state, who, now).await?;

    // The clients they look after move on.
    let supported: Vec<(Uuid,)> = sqlx::query_as(
        "UPDATE ss_support_assignments SET to_at = GREATEST($2, from_at) \
          WHERE entrepreneur_id = $1 AND kind = 'primary' AND to_at IS NULL \
      RETURNING business_id",
    )
    .bind(who)
    .bind(now)
    .fetch_all(&mut *tx)
    .await?;
    // Cover picking is serialized as in `hand_over`, so this snapshot cannot be spent twice.
    lock_cover_pool(&mut tx).await?;
    let mut pool = if clients_to == "success" {
        Vec::new()
    } else {
        free_people(&mut tx, who).await?
    };
    let mut moved = Vec::with_capacity(supported.len());
    for (business_id,) in supported {
        let to = pick_free(&mut pool, max_clients);
        sqlx::query(
            "INSERT INTO ss_support_assignments \
                 (business_id, entrepreneur_id, kind, from_at, reason, created_at) \
             VALUES ($1, $2, 'primary', $3, 'left', $3)",
        )
        .bind(business_id)
        .bind(to)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        moved.push(Covered {
            business_id,
            cover: to,
        });
    }
    for covered in &moved {
        if let Some(person) = covered.cover {
            state
                .ports
                .threads
                .add_participant(&mut tx, covered.business_id, person, None)
                .await?;
        }
    }
    // A client someone else was covering for this person's cover needs a new cover. One pool
    // read for all of them: each pick takes a place from it, so the covers spread out.
    let held_businesses: Vec<Uuid> = held.iter().map(|(business_id, _)| *business_id).collect();
    let mut cover_pool = free_people(&mut tx, who).await?;
    for (business_id, away) in held {
        let to = pick_free(&mut cover_pool, max_clients);
        let opened = sqlx::query(
            "INSERT INTO ss_support_assignments \
                 (business_id, entrepreneur_id, kind, covers_for, from_at, reason, created_at) \
             VALUES ($1, $2, 'cover', $3, $4, 'cover_left', $4) \
             ON CONFLICT (business_id) WHERE to_at IS NULL AND kind = 'cover' DO NOTHING",
        )
        .bind(business_id)
        .bind(to)
        .bind(away)
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if opened == 1 {
            if let Some(person) = to {
                state
                    .ports
                    .threads
                    .add_participant(&mut tx, business_id, person, None)
                    .await?;
            }
        }
    }
    // The person leaves every thread they were on.
    let extra: Vec<Uuid> = moved
        .iter()
        .map(|c| c.business_id)
        .chain(ended.iter().map(|c| c.business_id))
        .chain(held_businesses)
        .collect();
    for business_id in leaving_threads(&mut tx, who, extra).await? {
        state
            .ports
            .threads
            .remove_participant(&mut tx, business_id, who)
            .await?;
    }
    let ended_sessions = sqlx::query(
        "UPDATE ss_team_sessions SET revoked_at = $2 WHERE entrepreneur_id = $1 AND revoked_at IS NULL",
    )
    .bind(who)
    .bind(now)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::Entrepreneur(who),
            action: "entrepreneur.left",
            target: Target::new("entrepreneur", who),
            details: json!({
                "reason": reason,
                "commission": commission_rule,
                "clientsTo": clients_to,
                "clientsMoved": moved.len(),
                "callsReturned": calls_returned,
                "coversClosed": ended.len(),
            }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(json!({
        "status": next.as_str(),
        "clientsMoved": moved.len(),
        "sessionsEnded": ended_sessions,
    }))
}

/// The threads a leaver leaves: the clients they earned from and every business they looked after
/// or covered (`extra`).
async fn leaving_threads(
    conn: &mut PgConnection,
    who: Uuid,
    extra: impl IntoIterator<Item = Uuid>,
) -> Result<Vec<Uuid>, Failure> {
    let mut all: std::collections::BTreeSet<Uuid> =
        clients_of(conn, who).await?.into_iter().collect();
    all.extend(extra);
    Ok(all.into_iter().collect())
}

// ---- the sweep ------------------------------------------------------------------------------

/// What one sweep did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SweepReport {
    /// True when it was before 00:10 Johannesburg and nothing was looked at.
    pub too_early: bool,
    /// People whose break ended.
    pub resumed: Vec<Uuid>,
    /// People who were paused.
    pub paused: Vec<Uuid>,
}

/// Active people with their last activity (start, newest resume, newest recorded call).
pub(crate) const ACTIVE_LAST_CALL_SQL: &str = "SELECT e.id, \
                GREATEST(coalesce(e.active_from, e.approved_at, e.created_at), \
                         (r.last_resume::timestamp AT TIME ZONE 'Africa/Johannesburg'), \
                         c.last_call) \
           FROM ss_entrepreneurs e \
           LEFT JOIN LATERAL (SELECT max(a.recorded_at) AS last_call \
                                FROM ss_call_attempts a WHERE a.entrepreneur_id = e.id) c ON true \
           LEFT JOIN LATERAL (SELECT max(v.at) AS last_resume \
                                FROM ss_absence_events v \
                               WHERE v.entrepreneur_id = e.id AND v.kind = 'resume') r ON true \
          WHERE e.status = 'active'";

/// The active people with their last activity so far: the later of when they became active, their
/// newest resume and their newest recorded call.
async fn active_with_last_call(
    conn: &mut PgConnection,
) -> Result<Vec<(Uuid, DateTime<Utc>)>, Failure> {
    let rows: Vec<(Uuid, DateTime<Utc>)> = sqlx::query_as(ACTIVE_LAST_CALL_SQL)
        .fetch_all(&mut *conn)
        .await?;
    Ok(rows)
}

/// Newest chat reply per person in $1 since $2, on the clients they hold or look after.
pub(crate) const LAST_CHAT_SQL: &str = "WITH mine AS ( \
             SELECT entrepreneur_id AS who, business_id FROM ss_business_entrepreneur \
              WHERE entrepreneur_id = ANY($1) AND to_at IS NULL \
             UNION \
             SELECT entrepreneur_id, business_id FROM ss_support_assignments \
              WHERE entrepreneur_id = ANY($1) AND to_at IS NULL) \
         SELECT mine.who, max(m.created_at) \
           FROM mine \
           JOIN ss_threads t ON t.business_id = mine.business_id \
           JOIN ss_messages m ON m.thread_id = t.id \
                             AND m.created_at >= $2 \
                             AND m.sender_kind = 'entrepreneur' \
                             AND m.sender_id = mine.who::text \
          GROUP BY mine.who";

/// The newest chat reply of each person in `people` after `since`, on the clients they hold or look
/// after.
async fn last_chat_replies(
    conn: &mut PgConnection,
    people: &[Uuid],
    since: DateTime<Utc>,
) -> Result<HashMap<Uuid, DateTime<Utc>>, Failure> {
    let rows: Vec<(Uuid, DateTime<Utc>)> = sqlx::query_as(LAST_CHAT_SQL)
        .bind(people)
        .bind(since)
        .fetch_all(&mut *conn)
        .await?;
    Ok(rows.into_iter().collect())
}

/// People on a break whose "until" day ($1, Johannesburg) has come. The newest break is the one
/// with the latest `created_at` stamp: two breaks can share a day, so the day (`at`) with a
/// random id tiebreak can pick an older break and end the newer one early. Parked limit: the
/// stamp is the caller's clock time, so if the clock moves backwards between two same-day
/// breaks the stamp order flips the same way the day order did; there is no insertion-sequence
/// column to order by instead. With a monotonic clock the stamp order is the taken order.
pub(crate) const ENDING_BREAKS_SQL: &str = "SELECT e.id FROM ss_entrepreneurs e \
               JOIN LATERAL (SELECT a.until FROM ss_absence_events a \
                              WHERE a.entrepreneur_id = e.id AND a.kind = 'break_start' \
                              ORDER BY a.created_at DESC, a.id DESC LIMIT 1) b ON true \
              WHERE e.status = 'on_break' AND b.until IS NOT NULL AND b.until <= $1 \
              ORDER BY e.id";

/// Run the daily absence sweep once (see the module docs). Reads the Clock in `state`.
pub async fn sweep(state: &EntrepreneurState) -> Result<SweepReport, Failure> {
    let now = state.clock.now();
    let local = now.with_timezone(&sast());
    let mut report = SweepReport::default();
    let start = NaiveTime::from_hms_opt(SWEEP_FROM.0, SWEEP_FROM.1, 0).unwrap_or(NaiveTime::MIN);
    if local.time() < start {
        report.too_early = true;
        return Ok(report);
    }
    let today = local.date_naive();
    let mut first_failure: Option<Failure> = None;

    // Breaks whose first day back has come.
    let ending: Vec<(Uuid,)> = {
        let mut conn = state.pool.acquire().await?;
        sqlx::query_as(ENDING_BREAKS_SQL)
            .bind(today)
            .fetch_all(&mut *conn)
            .await?
    };
    for (id,) in ending {
        match come_back(state, id, By::Sweep).await {
            Ok(Some(_)) => report.resumed.push(id),
            Ok(None) => {}
            Err(e) => {
                tracing::error!(person = %id, error = ?e, "absence sweep: could not end a break");
                first_failure.get_or_insert(e);
            }
        }
    }

    // People with no recorded call and no chat reply for too long.
    let days = {
        let mut conn = state.pool.acquire().await?;
        setting_i64(&mut conn, "entrepreneurs.pause_after_days").await?
    };
    let days = u32::try_from(days).unwrap_or(u32::MAX);
    let idle: Vec<(Uuid, DateTime<Utc>)> = {
        let mut conn = state.pool.acquire().await?;
        let active = active_with_last_call(&mut conn).await?;
        let looks_idle: Vec<(Uuid, DateTime<Utc>)> = active
            .into_iter()
            .filter(|(_, last)| lifecycle::should_pause(Status::Active, *last, today, days))
            .collect();
        if looks_idle.is_empty() {
            Vec::new()
        } else {
            let ids: Vec<Uuid> = looks_idle.iter().map(|(id, _)| *id).collect();
            let since = looks_idle
                .iter()
                .map(|(_, last)| *last)
                .min()
                .unwrap_or(now);
            let chats = last_chat_replies(&mut conn, &ids, since).await?;
            looks_idle
                .into_iter()
                .map(|(id, last)| (id, chats.get(&id).copied().map_or(last, |c| c.max(last))))
                .filter(|(_, last)| lifecycle::should_pause(Status::Active, *last, today, days))
                .collect()
        }
    };
    for (id, last) in idle {
        let idle_days = lifecycle::idle_days(last, today);
        match pause_person(state, id, By::Sweep, Some(idle_days)).await {
            Ok(Some(_)) => report.paused.push(id),
            Ok(None) => {}
            Err(e) => {
                tracing::error!(person = %id, error = ?e, "absence sweep: could not pause");
                first_failure.get_or_insert(e);
            }
        }
    }
    match first_failure {
        Some(e) => Err(e),
        None => Ok(report),
    }
}

// ---- registration ---------------------------------------------------------------------------

/// The HTTP routes of this module.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new()
        .route("/api/ss/team/break/preview", get(break_preview_route))
        .route("/api/ss/team/break", post(start_break))
        .route("/api/ss/team/back", post(back_route))
        .route("/api/ss/team/leave/preview", get(leave_preview_route))
        .route("/api/ss/team/leave", post(leave_route))
        .route("/api/ss/entrepreneurs/{id}/pause", post(admin_pause))
        .route("/api/ss/entrepreneurs/{id}/resume", post(admin_resume))
}

/// The scheduled jobs of this module: the absence sweep.
pub fn jobs() -> Vec<Job> {
    vec![Job::new("absence_sweep", SWEEP_EVERY, |state| async move {
        sweep(&state).await.map(|_| ()).map_err(JobError::from)
    })]
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use buzz_core::ss::clock::{Clock, SystemClock};
    use serde_json::json;
    use uuid::Uuid;

    use super::send_notices;
    use crate::ss::entrepreneurs::alerts::Raised;
    use crate::ss::entrepreneurs::ports::Ports;
    use crate::ss::entrepreneurs::EntrepreneurState;

    /// Guard: notices are sent after the change has committed, so a send that keeps failing is
    /// retried and recorded, and the caller is answered as if the committed change succeeded.
    /// Without the retry and the swallowed failure this returns the send error to a caller whose
    /// break (or pause, or return) already stands.
    #[tokio::test]
    async fn a_failed_notice_send_is_retried_and_never_fails_the_committed_change() {
        let (ports, fakes) = Ports::fakes();
        fakes.notices.calls.fail_with("down");
        let pool = sqlx::PgPool::connect_lazy("postgres://postgres@127.0.0.1:1/postgres")
            .expect("a lazy pool");
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let state = EntrepreneurState::new(pool, ports, clock);
        let raised = Raised {
            id: Uuid::new_v4(),
            entrepreneur_id: Uuid::new_v4(),
            kind: "client_asked".to_owned(),
            title: "Nomsa Beauty asked a question".to_owned(),
            detail: json!({ "from": "Nomsa", "business": "Nomsa Beauty", "text": "Hi" }),
            link: None,
            notify_whatsapp: true,
        };
        // The change behind this alert has committed: answering at all is the point. A failure
        // returned here would tell the caller their committed break failed.
        send_notices(&state, &[raised]).await;
        assert!(
            fakes.notices.calls.len() >= 2,
            "the failed send was not retried: {} call(s)",
            fakes.notices.calls.len()
        );
    }

    #[cfg(test)]
    mod postgres_tests {
        use std::sync::Arc;

        use buzz_core::ss::clock::Clock;
        use chrono::{DateTime, Utc};
        use uuid::Uuid;

        use crate::ss::entrepreneurs::ports::Ports;
        use crate::ss::entrepreneurs::EntrepreneurState;

        /// A clock at one fixed instant, for the pause recheck test.
        struct FixedClock(DateTime<Utc>);

        impl Clock for FixedClock {
            fn now(&self) -> DateTime<Utc> {
                self.0
            }
        }

        fn at(text: &str) -> DateTime<Utc> {
            DateTime::parse_from_rfc3339(text)
                .expect("a time")
                .with_timezone(&Utc)
        }

        async fn recorded_call(
            db: &crate::ss::test_support::TestDb,
            person: Uuid,
            when: DateTime<Utc>,
        ) {
            let business: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_businesses (name, dedupe_key, source) VALUES ('Call', $1, 'manual') \
             RETURNING id",
        )
        .bind(format!("fixed-{}", Uuid::new_v4()))
        .fetch_one(&db.owner)
        .await
        .expect("business");
            let call: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_calls (business_id, reason, entrepreneur_id, state, closed_at, created_at) \
             VALUES ($1, 'offer_ignored', $2, 'done', $3, $3) RETURNING id",
        )
        .bind(business)
        .bind(person)
        .bind(when)
        .fetch_one(&db.owner)
        .await
        .expect("call");
            sqlx::query(
                "INSERT INTO ss_call_attempts \
                 (call_id, business_id, entrepreneur_id, try_no, result, recorded_at) \
             VALUES ($1, $2, $3, 1, 'no_answer', $4)",
            )
            .bind(call)
            .bind(business)
            .bind(person)
            .bind(when)
            .execute(&db.owner)
            .await
            .expect("attempt");
        }

        async fn person(db: &crate::ss::test_support::TestDb, cell: &str) -> Uuid {
            sqlx::query_scalar(
                "INSERT INTO ss_entrepreneurs (name, cell, status, active_from, approved_at) \
             VALUES ('Fixed Person', $1, 'active', '2026-01-01T00:00:00Z', \
                     '2026-01-01T00:00:00Z') RETURNING id",
            )
            .bind(cell)
            .fetch_one(&db.owner)
            .await
            .expect("person")
        }

        /// Guard: the sweep's pause re-reads activity under the lock. A person the sweep found idle
        /// 14 days ago who has since recorded a call yesterday is not paused; a person with no such
        /// call still is. Without the recheck the first pause goes through.
        #[tokio::test]
        #[ignore = "requires Postgres"]
        async fn the_sweep_pause_rechecks_activity_under_the_lock() {
            use super::super::{pause_person, By};
            let db = crate::ss::test_support::TestDb::new().await;
            let (ports, _fakes) = Ports::fakes();
            let clock: Arc<dyn Clock> = Arc::new(FixedClock(at("2026-12-15T00:10:00+02:00")));
            let state = EntrepreneurState::new(db.app.clone(), ports, clock);

            let recent = person(&db, "+27735550161").await;
            recorded_call(&db, recent, at("2026-12-01T00:10:00+02:00")).await;
            recorded_call(&db, recent, at("2026-12-14T09:00:00+02:00")).await;
            let outcome = pause_person(&state, recent, By::Sweep, Some(14))
                .await
                .expect("pause attempt");
            assert!(outcome.is_none(), "a call yesterday must stop the pause");
            let status: String =
                sqlx::query_scalar("SELECT status FROM ss_entrepreneurs WHERE id = $1")
                    .bind(recent)
                    .fetch_one(&db.owner)
                    .await
                    .unwrap();
            assert_eq!(status, "active");

            let idle = person(&db, "+27735550162").await;
            recorded_call(&db, idle, at("2026-12-01T00:10:00+02:00")).await;
            let outcome = pause_person(&state, idle, By::Sweep, Some(14))
                .await
                .expect("pause attempt");
            assert!(outcome.is_some(), "14 idle days must still pause");
            let status: String =
                sqlx::query_scalar("SELECT status FROM ss_entrepreneurs WHERE id = $1")
                    .bind(idle)
                    .fetch_one(&db.owner)
                    .await
                    .unwrap();
            assert_eq!(status, "paused");
        }
    }
}
