//! Phase 5 queries for the call list (Task 30): the calls, their attempts, who may take one, the
//! tabs of a person's list and the owner's one tap.
//!
//! Every function takes a connection so the caller owns the transaction. Cost shapes (rows x work
//! per row), all on indexes of migration 1402 and the primary keys of the tables read:
//!
//! * [`open_call`]: one insert, one probe of the one-open-call-per-business index;
//! * [`waiting_unassigned`]: the oldest `limit` rows of `ss_calls_waiting_idx`;
//! * [`candidates`]: the people who may take calls (active and on trial, at most a few hundred)
//!   x one range of `ss_calls_person_idx` each for their open calls, and for a person on trial one
//!   more for their trial calls;
//! * [`page`]: one keyset page of `ss_calls_person_idx` (person, state, newest first), `limit`
//!   rows x two primary key or unique probes (the business name and the last result);
//! * [`tab_counts`]: one range of `ss_calls_person_idx` for the person, index only;
//! * [`due_call_backs`]: the due prefix of `ss_calls_call_back_idx`;
//! * everything else is one primary key, unique key or person index probe.

use std::collections::HashMap;

use chrono::{DateTime, TimeZone, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use super::rows::{CallAttemptRow, CallRow, CALL_ATTEMPT_COLUMNS, CALL_COLUMNS};

/// The states of a call somebody still has to act on.
pub const OPEN_STATES: [&str; 3] = ["waiting_unassigned", "to_call", "call_back"];

/// Open a call for a business, unless it already has an open one. `None` when one is open.
pub async fn open_call(
    conn: &mut PgConnection,
    business_id: Uuid,
    reason: &str,
    now: DateTime<Utc>,
) -> Result<Option<CallRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO ss_calls (business_id, reason, created_at) VALUES ($1, $2, $3) \
         ON CONFLICT (business_id) WHERE state IN ('waiting_unassigned', 'to_call', 'call_back') \
         DO NOTHING RETURNING {CALL_COLUMNS}"
    )))
    .bind(business_id)
    .bind(reason)
    .bind(now)
    .fetch_optional(conn)
    .await
}

/// The business's open call, if it has one.
pub async fn open_call_of(
    conn: &mut PgConnection,
    business_id: Uuid,
) -> Result<Option<CallRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CALL_COLUMNS} FROM ss_calls WHERE business_id = $1 \
         AND state IN ('waiting_unassigned', 'to_call', 'call_back')"
    )))
    .bind(business_id)
    .fetch_optional(conn)
    .await
}

/// The statement behind [`waiting_unassigned`] (the plan tests read it). `$1` is the most rows.
pub fn waiting_sql() -> String {
    format!(
        "SELECT {CALL_COLUMNS} FROM ss_calls WHERE state = 'waiting_unassigned' \
         ORDER BY created_at, id LIMIT $1"
    )
}

/// Calls nobody has taken, oldest first.
pub async fn waiting_unassigned(
    conn: &mut PgConnection,
    limit: i64,
) -> Result<Vec<CallRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(waiting_sql()))
        .bind(limit)
        .fetch_all(conn)
        .await
}

/// Give a waiting call to a person. `None` when the call is no longer waiting (somebody else got
/// there first).
pub async fn assign(
    conn: &mut PgConnection,
    call_id: Uuid,
    person: Uuid,
    trial_no: Option<i32>,
    now: DateTime<Utc>,
) -> Result<Option<CallRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE ss_calls SET entrepreneur_id = $2, state = 'to_call', assigned_at = $3, \
                is_trial = $4, trial_no = $5 \
         WHERE id = $1 AND state = 'waiting_unassigned' RETURNING {CALL_COLUMNS}"
    )))
    .bind(call_id)
    .bind(person)
    .bind(now)
    .bind(trial_no.is_some())
    .bind(trial_no)
    .fetch_optional(conn)
    .await
}

/// Bring call backs that have come due back to the person's "To call" tab. The tries used and
/// the time asked for stay as they were.
pub async fn due_call_backs(
    conn: &mut PgConnection,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query(
        "UPDATE ss_calls SET state = 'to_call' WHERE state = 'call_back' AND call_back_at <= $1",
    )
    .bind(now)
    .execute(conn)
    .await?
    .rows_affected())
}

/// A call of this person, read and locked for the change that follows.
pub async fn lock_own(
    conn: &mut PgConnection,
    call_id: Uuid,
    person: Uuid,
) -> Result<Option<CallRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CALL_COLUMNS} FROM ss_calls WHERE id = $1 AND entrepreneur_id = $2 FOR UPDATE"
    )))
    .bind(call_id)
    .bind(person)
    .fetch_optional(conn)
    .await
}

/// A call of this person.
pub async fn get_own(
    conn: &mut PgConnection,
    call_id: Uuid,
    person: Uuid,
) -> Result<Option<CallRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {CALL_COLUMNS} FROM ss_calls WHERE id = $1 AND entrepreneur_id = $2"
    )))
    .bind(call_id)
    .bind(person)
    .fetch_optional(conn)
    .await
}

/// What a result did to the call.
#[derive(Debug, Clone)]
pub struct CallChange {
    /// The new state.
    pub state: String,
    /// Tries used after the result.
    pub tries_used: i32,
    /// When to call back (a call back result), else `None`.
    pub call_back_at: Option<DateTime<Utc>>,
    /// When it closed (state `done` or `left_list`), else `None`.
    pub closed_at: Option<DateTime<Utc>>,
    /// Why it closed.
    pub close_reason: Option<String>,
}

/// Apply a result to a call.
pub async fn apply_change(
    conn: &mut PgConnection,
    call_id: Uuid,
    change: &CallChange,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_calls SET state = $2, tries_used = $3, call_back_at = $4, closed_at = $5, \
                close_reason = $6 WHERE id = $1",
    )
    .bind(call_id)
    .bind(&change.state)
    .bind(change.tries_used)
    .bind(change.call_back_at)
    .bind(change.closed_at)
    .bind(&change.close_reason)
    .execute(conn)
    .await?;
    Ok(())
}

/// The number the next attempt of a call gets, and when the last one was recorded.
pub async fn next_try(
    conn: &mut PgConnection,
    call_id: Uuid,
) -> Result<(i32, Option<DateTime<Utc>>), sqlx::Error> {
    let last: Option<(i32, DateTime<Utc>)> = sqlx::query_as(
        "SELECT try_no, recorded_at FROM ss_call_attempts WHERE call_id = $1 \
         ORDER BY try_no DESC LIMIT 1",
    )
    .bind(call_id)
    .fetch_optional(conn)
    .await?;
    Ok(match last {
        Some((try_no, at)) => (try_no + 1, Some(at)),
        None => (1, None),
    })
}

/// An attempt to record.
#[derive(Debug, Clone)]
pub struct NewAttempt {
    /// The call.
    pub call_id: Uuid,
    /// The business called.
    pub business_id: Uuid,
    /// Who called.
    pub entrepreneur_id: Uuid,
    /// Which try of the call it is.
    pub try_no: i32,
    /// The result, as the table stores it.
    pub result: String,
    /// Their note.
    pub note: Option<String>,
    /// When they pressed dial.
    pub call_started_at: Option<DateTime<Utc>>,
    /// When the result was recorded.
    pub recorded_at: DateTime<Utc>,
    /// When to call back.
    pub call_back_at: Option<DateTime<Utc>>,
    /// When the pay link was sent.
    pub link_sent_at: Option<DateTime<Utc>>,
}

/// Record an attempt (the table is append-only).
pub async fn insert_attempt(
    conn: &mut PgConnection,
    attempt: &NewAttempt,
) -> Result<CallAttemptRow, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO ss_call_attempts (call_id, business_id, entrepreneur_id, try_no, result, \
                note, call_started_at, recorded_at, call_back_at, link_sent_at, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $8) RETURNING {CALL_ATTEMPT_COLUMNS}"
    )))
    .bind(attempt.call_id)
    .bind(attempt.business_id)
    .bind(attempt.entrepreneur_id)
    .bind(attempt.try_no)
    .bind(&attempt.result)
    .bind(&attempt.note)
    .bind(attempt.call_started_at)
    .bind(attempt.recorded_at)
    .bind(attempt.call_back_at)
    .bind(attempt.link_sent_at)
    .fetch_one(conn)
    .await
}

/// A person's calls in each tab.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TabCounts {
    /// Calls to make now.
    pub to_call: i64,
    /// Calls the owner asked to be made later.
    pub call_back: i64,
    /// Calls that are over (done, or off the list).
    pub done: i64,
}

/// The statement behind [`tab_counts`] (the plan tests read it).
pub const TAB_COUNTS_SQL: &str =
    "SELECT state, count(*) FROM ss_calls WHERE entrepreneur_id = $1 GROUP BY state";

/// The tab counts of one person, from one index range.
pub async fn tab_counts(conn: &mut PgConnection, person: Uuid) -> Result<TabCounts, sqlx::Error> {
    let rows: Vec<(String, i64)> = sqlx::query_as(TAB_COUNTS_SQL)
        .bind(person)
        .fetch_all(conn)
        .await?;
    let mut counts = TabCounts::default();
    for (state, n) in rows {
        match state.as_str() {
            "to_call" => counts.to_call += n,
            "call_back" => counts.call_back += n,
            "done" | "left_list" => counts.done += n,
            _ => {}
        }
    }
    Ok(counts)
}

/// One row of a person's list.
#[derive(Debug, Clone, FromRow)]
pub struct ListRow {
    /// The call.
    pub id: Uuid,
    /// The business.
    pub business_id: Uuid,
    /// Why it is on the list.
    pub reason: String,
    /// `to_call`, `call_back`, `done` or `left_list`.
    pub state: String,
    /// Tries used.
    pub tries_used: i32,
    /// When to call back.
    pub call_back_at: Option<DateTime<Utc>>,
    /// Whether it is a trial call.
    pub is_trial: bool,
    /// When the call came on the list.
    pub created_at: DateTime<Utc>,
    /// When it closed.
    pub closed_at: Option<DateTime<Utc>>,
    /// The business's name, when the business is known.
    pub business_name: Option<String>,
    /// The result of the last attempt, when there was one.
    pub last_result: Option<String>,
}

/// The position after a page: the `(created_at, id)` of its last row.
pub type Cursor = (DateTime<Utc>, Uuid);

/// The statement behind [`page`] (the plan tests read it). `$1` the person, `$2` and `$3` the
/// states (the second matches nothing when there is one), `$4` and `$5` the position after which
/// the page starts, `$6` the number of rows.
pub const PAGE_SQL: &str = "\
SELECT c.id, c.business_id, c.reason, c.state, c.tries_used, c.call_back_at, c.is_trial, \
       c.created_at, c.closed_at, b.name AS business_name, lr.result AS last_result \
FROM ( \
    (SELECT * FROM ss_calls WHERE entrepreneur_id = $1 AND state = $2 \
        AND (created_at, id) < ($4, $5) ORDER BY created_at DESC, id DESC LIMIT $6) \
    UNION ALL \
    (SELECT * FROM ss_calls WHERE entrepreneur_id = $1 AND state = $3 \
        AND (created_at, id) < ($4, $5) ORDER BY created_at DESC, id DESC LIMIT $6) \
) c \
LEFT JOIN ss_businesses b ON b.id = c.business_id \
LEFT JOIN LATERAL ( \
    SELECT a.result FROM ss_call_attempts a WHERE a.call_id = c.id \
    ORDER BY a.try_no DESC LIMIT 1) lr ON true \
ORDER BY c.created_at DESC, c.id DESC LIMIT $6";

/// One keyset page of a person's calls in `states` (one or two), newest first, after `after`.
/// Asks for `limit` rows; the caller passes one more than it shows to know whether there is more.
pub async fn page(
    conn: &mut PgConnection,
    person: Uuid,
    states: &[&str],
    after: Option<Cursor>,
    limit: i64,
) -> Result<Vec<ListRow>, sqlx::Error> {
    let first = states.first().copied().unwrap_or("");
    // A second state that matches nothing keeps one statement for one and for two states.
    let second = states.get(1).copied().unwrap_or("");
    let (after_at, after_id) = after.unwrap_or_else(|| {
        (
            Utc.with_ymd_and_hms(9999, 12, 31, 0, 0, 0)
                .single()
                .unwrap_or(DateTime::<Utc>::MAX_UTC),
            Uuid::max(),
        )
    });
    sqlx::query_as(PAGE_SQL)
        .bind(person)
        .bind(first)
        .bind(second)
        .bind(after_at)
        .bind(after_id)
        .bind(limit)
        .fetch_all(conn)
        .await
}

/// The waiting trial calls of one person (at most a handful), oldest first.
pub async fn waiting_trial_calls(
    conn: &mut PgConnection,
    person: Uuid,
) -> Result<Vec<ListRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT c.id, c.business_id, c.reason, c.state, c.tries_used, c.call_back_at, c.is_trial, \
                c.created_at, c.closed_at, b.name AS business_name, NULL::text AS last_result \
         FROM ss_calls c LEFT JOIN ss_businesses b ON b.id = c.business_id \
         WHERE c.entrepreneur_id = $1 AND c.state IN ('to_call', 'call_back') AND c.is_trial \
         ORDER BY c.created_at, c.id LIMIT 20",
    )
    .bind(person)
    .fetch_all(conn)
    .await
}

/// How many different trial calls this person has recorded an attempt on.
pub async fn trial_calls_recorded(
    conn: &mut PgConnection,
    person: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(DISTINCT a.call_id) FROM ss_call_attempts a \
         JOIN ss_calls c ON c.id = a.call_id \
         WHERE a.entrepreneur_id = $1 AND c.is_trial",
    )
    .bind(person)
    .fetch_one(conn)
    .await
}

/// A person who may take a call, as the sweep reads them.
#[derive(Debug, Clone, FromRow)]
pub struct CandidateRow {
    /// Their id.
    pub id: Uuid,
    /// `active` or `trial`.
    pub status: String,
    /// Where they work.
    pub area: Option<String>,
    /// Days they work, 1 (Monday) to 7 (Sunday).
    pub work_days: Vec<i16>,
    /// Parts of the day they work.
    pub day_parts: Vec<String>,
    /// Calls waiting on them now.
    pub waiting: i64,
    /// Trial calls waiting on them now.
    pub waiting_trial: i64,
    /// Trial calls they were ever given.
    pub trial_given: i64,
}

/// The statement behind [`candidates`] (the plan tests read it). `$1` is one person, or null.
pub const CANDIDATES_SQL: &str = "\
SELECT e.id, e.status, e.area, e.work_days, e.day_parts, \
       w.waiting, w.waiting_trial, coalesce(t.given, 0) AS trial_given \
FROM ss_entrepreneurs e \
CROSS JOIN LATERAL ( \
    SELECT count(*) AS waiting, count(*) FILTER (WHERE c.is_trial) AS waiting_trial \
    FROM ss_calls c WHERE c.entrepreneur_id = e.id AND c.state IN ('to_call', 'call_back') \
) w \
LEFT JOIN LATERAL ( \
    SELECT count(*) AS given FROM ss_calls c \
    WHERE e.status = 'trial' AND c.entrepreneur_id = e.id AND c.is_trial \
) t ON true \
WHERE e.status IN ('active', 'trial') AND ($1::uuid IS NULL OR e.id = $1) \
ORDER BY e.id";

/// The people on trial or active (or just `only`), with how many calls wait on each.
pub async fn candidates(
    conn: &mut PgConnection,
    only: Option<Uuid>,
) -> Result<Vec<CandidateRow>, sqlx::Error> {
    sqlx::query_as(CANDIDATES_SQL)
        .bind(only)
        .fetch_all(conn)
        .await
}

/// What the call list needs to know of a business. The owner's number is not among it; see
/// [`business_cell`].
#[derive(Debug, Clone, FromRow)]
pub struct BusinessProfile {
    /// The business.
    pub id: Uuid,
    /// Its name.
    pub name: String,
    /// The owner's name, when known.
    pub contact_name: Option<String>,
    /// The language the owner speaks with us.
    pub language: String,
    /// Where the business is.
    pub area: Option<String>,
    /// Where it is in the pipeline.
    pub stage: String,
}

/// The profiles of some businesses, by primary key.
pub async fn business_profiles(
    conn: &mut PgConnection,
    ids: &[Uuid],
) -> Result<HashMap<Uuid, BusinessProfile>, sqlx::Error> {
    let rows: Vec<BusinessProfile> = sqlx::query_as(
        "SELECT id, name, contact_name, language, coalesce(area_key, location) AS area, stage \
         FROM ss_businesses WHERE id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(conn)
    .await?;
    Ok(rows.into_iter().map(|row| (row.id, row)).collect())
}

/// The owner's WhatsApp number as digits with the country code (`27825550171`), for the one place
/// that may use it: the call button's `tel:` link and the stop list. Never put it in a response
/// other than `/dial`, and never in a log.
pub async fn business_cell(
    conn: &mut PgConnection,
    business_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    let cell: Option<Option<String>> =
        sqlx::query_scalar("SELECT wa_id FROM ss_businesses WHERE id = $1")
            .bind(business_id)
            .fetch_optional(conn)
            .await?;
    Ok(cell.flatten())
}

/// The newest `number.revealed` line of one person about one call, read from the activity log by
/// its `(actor, action, time)` index, newest first. There is deliberately no time bound: a try
/// can span any number of days (a call back weeks later, a clock moved on canary), and the
/// first reveal of the try must still be found then. The bound this replaced compared
/// `created_at` (stamped by the database wall clock in the audit chain) with a window from
/// `now()`, so a try older than three days lost its first reveal: the start time moved and an
/// extra line was written. Bounding that column by the injected Clock would mix the same two
/// domains (the line's `startedAt` and `day` are clock times; `created_at` is not) and lose
/// the reveal again whenever the clock and the database disagree by more than the window, so
/// the only correct bound is none. Cost: the `(actor_id, action, created_at, id)` index hands
/// the person's reveal lines newest first and the scan stops at the first line for this call;
/// a call never dialled scans that one person's reveal lines, which is at most a handful per
/// call they have ever dialled.
pub async fn latest_reveal(
    conn: &mut PgConnection,
    person: Uuid,
    call_id: Uuid,
) -> Result<Option<Value>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT detail FROM audit_log \
         WHERE actor_id = $1 AND action = 'number.revealed' AND actor_kind IS NOT NULL \
           AND target_id = $2 \
         ORDER BY created_at DESC, id DESC LIMIT 1",
    )
    .bind(person.to_string())
    .bind(call_id.to_string())
    .fetch_optional(conn)
    .await
}

/// What happened to the owner's tap.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tap {
    /// The tap was recorded.
    Recorded,
    /// The link was tapped before: a link works once.
    AlreadyTapped,
    /// No such link.
    Unknown,
}

/// Keep the hash of a new one tap link for an attempt. `false` when the attempt has one already.
pub async fn insert_helpful(
    conn: &mut PgConnection,
    attempt_id: Uuid,
    token_hash: &[u8],
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query(
        "INSERT INTO ss_call_helpful (attempt_id, token_hash, created_at) VALUES ($1, $2, $3) \
         ON CONFLICT (attempt_id) DO NOTHING",
    )
    .bind(attempt_id)
    .bind(token_hash)
    .bind(now)
    .execute(conn)
    .await?
    .rows_affected()
        == 1)
}

/// Record the owner's tap, once. The update only matches a link not yet tapped, so two taps at
/// the same moment record one.
pub async fn tap_helpful(
    conn: &mut PgConnection,
    token_hash: &[u8],
    helpful: bool,
    now: DateTime<Utc>,
) -> Result<Tap, sqlx::Error> {
    let recorded = sqlx::query(
        "UPDATE ss_call_helpful SET helpful = $2, tapped_at = $3 \
         WHERE token_hash = $1 AND tapped_at IS NULL",
    )
    .bind(token_hash)
    .bind(helpful)
    .bind(now)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if recorded == 1 {
        return Ok(Tap::Recorded);
    }
    let known: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ss_call_helpful WHERE token_hash = $1)")
            .bind(token_hash)
            .fetch_one(conn)
            .await?;
    Ok(if known {
        Tap::AlreadyTapped
    } else {
        Tap::Unknown
    })
}
