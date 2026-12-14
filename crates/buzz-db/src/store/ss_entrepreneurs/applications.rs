//! Phase 5 queries for applications, invites, approval and the waiting list (Task 28).
//!
//! Every function takes a connection, so the caller owns the transaction. Enums are the text the
//! tables check; `buzz_core::ss_entrepreneurs::lifecycle` parses them.
//!
//! Cost shapes (people: a few hundred real, 5,000 in the speed checks; applications one per person):
//!
//! * by cell: `ss_entrepreneurs_cell_key` (unique), one row, joined to its application by the
//!   unique `entrepreneur_id` index;
//! * counts for the four tabs and the tiles: ONE pass over `ss_entrepreneurs` joined to
//!   `ss_applications` (a hash join of two small tables), grouped with `FILTER`, never one query
//!   per tab;
//! * a page of a tab: `ss_entrepreneurs_status_idx` (status, created_at DESC, id DESC) with the
//!   keyset condition, `LIMIT page + 1`, each row joined to its application by unique index and to
//!   the person who brought it by primary key; no OFFSET, no count;
//! * progress of a page of joining people: five statements over the page's ids (`= ANY($1)`), each
//!   an index probe per id, not one per row of the page;
//! * the waiting position: one count over the `waiting` slice of the status index;
//! * room: one count over the `active` slice of the status index.

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

/// A person about to be put on file by an application or an invite.
#[derive(Debug, Clone)]
pub struct NewApplicant<'a> {
    /// Full name as given.
    pub name: &'a str,
    /// E.164 cell number.
    pub cell: &'a str,
    /// Where they live.
    pub area: Option<&'a str>,
    /// Languages they speak.
    pub speaks: &'a [String],
    /// `under_10`, `10_to_20` or `over_20`.
    pub hours_per_week: Option<&'a str>,
    /// `apply_page`, `invite` or `entrepreneur`.
    pub source: &'a str,
    /// The entrepreneur whose link brought them, when one did.
    pub source_entrepreneur_id: Option<Uuid>,
    /// The admin who invited them.
    pub invited_by: Option<Uuid>,
    /// An invite that skips the voice note.
    pub skip_voice: bool,
    /// An invite that skips the waiting list.
    pub skip_waiting: bool,
    /// The language their messages go in.
    pub language: &'a str,
}

/// The ids of a new person and their application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct NewIds {
    /// The entrepreneur.
    pub entrepreneur_id: Uuid,
    /// Their application.
    pub application_id: Uuid,
}

/// Put a person and their (empty) application on file. `None` when the cell is already on file
/// (nothing is written then).
pub async fn insert_applicant(
    conn: &mut PgConnection,
    a: &NewApplicant<'_>,
    now: DateTime<Utc>,
) -> Result<Option<NewIds>, sqlx::Error> {
    sqlx::query_as(
        "WITH p AS ( \
             INSERT INTO ss_entrepreneurs \
                 (name, cell, area, speaks, hours_per_week, source, source_entrepreneur_id, \
                  invited_by, skip_voice, skip_waiting, language, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
             ON CONFLICT (cell) DO NOTHING \
             RETURNING id) \
         INSERT INTO ss_applications (entrepreneur_id, created_at) \
         SELECT id, $12 FROM p \
         RETURNING entrepreneur_id, id AS application_id",
    )
    .bind(a.name)
    .bind(a.cell)
    .bind(a.area)
    .bind(a.speaks)
    .bind(a.hours_per_week)
    .bind(a.source)
    .bind(a.source_entrepreneur_id)
    .bind(a.invited_by)
    .bind(a.skip_voice)
    .bind(a.skip_waiting)
    .bind(a.language)
    .bind(now)
    .fetch_optional(conn)
    .await
}

/// What the apply route needs to know about a person already on file for a cell.
#[derive(Debug, Clone, FromRow)]
pub struct ApplicantHead {
    /// The entrepreneur.
    pub id: Uuid,
    /// Their application, when they have one.
    pub application_id: Option<Uuid>,
    /// Their status.
    pub status: String,
    /// When they confirmed the cell with a code.
    pub cell_confirmed_at: Option<DateTime<Utc>>,
    /// A declined person may apply again from this day.
    pub apply_again_from: Option<NaiveDate>,
    /// `apply_page`, `invite` or `entrepreneur`.
    pub source: String,
    /// An invite that skips the voice note.
    pub skip_voice: bool,
    /// An invite that skips the waiting list.
    pub skip_waiting: bool,
}

/// The person on file for `cell`, if any.
pub async fn head_by_cell(
    conn: &mut PgConnection,
    cell: &str,
) -> Result<Option<ApplicantHead>, sqlx::Error> {
    sqlx::query_as(
        "SELECT e.id, a.id AS application_id, e.status, e.cell_confirmed_at, e.apply_again_from, \
                e.source, e.skip_voice, e.skip_waiting \
         FROM ss_entrepreneurs e \
         LEFT JOIN ss_applications a ON a.entrepreneur_id = e.id \
         WHERE e.cell = $1",
    )
    .bind(cell)
    .fetch_optional(conn)
    .await
}

/// The entrepreneur whose start link has `slug` and who may bring people in, if any.
pub async fn referrer_by_slug(
    conn: &mut PgConnection,
    slug: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM ss_entrepreneurs \
         WHERE link_slug = $1 AND status IN ('trial', 'active', 'on_break', 'paused')",
    )
    .bind(slug)
    .fetch_optional(conn)
    .await
}

/// Rewrite what an unconfirmed applicant gave. Only while nobody has confirmed the number with a
/// code, so a stranger cannot change the answers of a person who has. Returns whether it did.
pub async fn refresh_unconfirmed(
    conn: &mut PgConnection,
    id: Uuid,
    a: &NewApplicant<'_>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_entrepreneurs \
         SET name = $2, area = $3, speaks = $4, hours_per_week = $5, \
             source_entrepreneur_id = coalesce($6, source_entrepreneur_id) \
         WHERE id = $1 AND status = 'applied' AND cell_confirmed_at IS NULL",
    )
    .bind(id)
    .bind(a.name)
    .bind(a.area)
    .bind(a.speaks)
    .bind(a.hours_per_week)
    .bind(a.source_entrepreneur_id)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// A declined person applies again: back to `applied` with the new answers, the cell to be
/// confirmed again and the old decision and voice note cleared. Only when still declined.
pub async fn reapply_declined(
    conn: &mut PgConnection,
    id: Uuid,
    a: &NewApplicant<'_>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_entrepreneurs \
         SET status = 'applied', name = $2, area = $3, speaks = $4, hours_per_week = $5, \
             source_entrepreneur_id = coalesce($6, source_entrepreneur_id), \
             cell_confirmed_at = NULL, apply_again_from = NULL \
         WHERE id = $1 AND status = 'declined'",
    )
    .bind(id)
    .bind(a.name)
    .bind(a.area)
    .bind(a.speaks)
    .bind(a.hours_per_week)
    .bind(a.source_entrepreneur_id)
    .execute(&mut *conn)
    .await?;
    if done.rows_affected() != 1 {
        return Ok(false);
    }
    sqlx::query(
        "UPDATE ss_applications \
         SET decision = NULL, decided_by = NULL, decided_at = NULL, decline_reason = NULL, \
             voice_media_id = NULL, voice_seconds = NULL, peaks = NULL, transcript = NULL, \
             rating = NULL, checks = NULL \
         WHERE entrepreneur_id = $1",
    )
    .bind(id)
    .execute(conn)
    .await?;
    Ok(true)
}

/// A voice note to keep on an application.
#[derive(Debug, Clone)]
pub struct VoiceNote<'a> {
    /// Where the audio is kept.
    pub media_id: Uuid,
    /// Seconds it lasts.
    pub seconds: i32,
    /// The waveform bars, each 0 to 1.
    pub peaks: &'a Value,
    /// What the phone's speech recognition heard; `None` when it heard nothing.
    pub transcript: Option<&'a str>,
}

/// What [`save_voice`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VoiceSaved {
    /// The application the note belongs to.
    pub application_id: Uuid,
    /// Whether this is the first note (so the application is now complete).
    pub first: bool,
}

/// Keep a voice note on the person's application, replacing an earlier one and forgetting any
/// rating of it (the rating belongs to the words). Only while the application is undecided.
pub async fn save_voice(
    conn: &mut PgConnection,
    entrepreneur_id: Uuid,
    note: &VoiceNote<'_>,
) -> Result<Option<VoiceSaved>, sqlx::Error> {
    let row: Option<(Uuid, bool)> = sqlx::query_as(
        "WITH old AS ( \
             SELECT id, voice_media_id IS NULL AS first FROM ss_applications \
             WHERE entrepreneur_id = $1 AND decision IS NULL FOR UPDATE) \
         UPDATE ss_applications a \
         SET voice_media_id = $2, voice_seconds = $3, peaks = $4, transcript = $5, \
             rating = NULL, checks = NULL \
         FROM old WHERE a.id = old.id \
         RETURNING a.id, old.first",
    )
    .bind(entrepreneur_id)
    .bind(note.media_id)
    .bind(note.seconds)
    .bind(note.peaks)
    .bind(note.transcript)
    .fetch_optional(conn)
    .await?;
    Ok(row.map(|(application_id, first)| VoiceSaved {
        application_id,
        first,
    }))
}

/// One application with its person, as the detail and the decision read it.
#[derive(Debug, Clone, FromRow)]
pub struct ApplicationDetail {
    /// The application.
    pub application_id: Uuid,
    /// The person.
    pub entrepreneur_id: Uuid,
    /// Their name.
    pub name: String,
    /// Their cell (E.164). Only for admins; never sent to another entrepreneur.
    pub cell: String,
    /// Whether they confirmed the cell with a code.
    pub cell_confirmed_at: Option<DateTime<Utc>>,
    /// Where they live.
    pub area: Option<String>,
    /// Languages they speak.
    pub speaks: Vec<String>,
    /// `under_10`, `10_to_20` or `over_20`.
    pub hours_per_week: Option<String>,
    /// Their status.
    pub status: String,
    /// `apply_page`, `invite` or `entrepreneur`.
    pub source: String,
    /// The entrepreneur who brought them in.
    pub source_entrepreneur_id: Option<Uuid>,
    /// That entrepreneur's name.
    pub source_name: Option<String>,
    /// An invite that skips the voice note.
    pub skip_voice: bool,
    /// An invite that skips the waiting list.
    pub skip_waiting: bool,
    /// A declined person may apply again from this day.
    pub apply_again_from: Option<NaiveDate>,
    /// When the person applied.
    pub created_at: DateTime<Utc>,
    /// Where the voice note is kept.
    pub voice_media_id: Option<Uuid>,
    /// Seconds the voice note lasts.
    pub voice_seconds: Option<i32>,
    /// The waveform bars.
    pub peaks: Option<Value>,
    /// What the phone heard.
    pub transcript: Option<String>,
    /// `strong`, `fair` or `weak`; `None` until scored.
    pub rating: Option<String>,
    /// The checks behind the rating.
    pub checks: Option<Value>,
    /// `approve`, `waiting_list` or `decline`.
    pub decision: Option<String>,
    /// When the decision was made.
    pub decided_at: Option<DateTime<Utc>>,
    /// Why a decline was made.
    pub decline_reason: Option<String>,
}

const DETAIL_SELECT: &str = "SELECT a.id AS application_id, e.id AS entrepreneur_id, e.name, \
        e.cell, e.cell_confirmed_at, e.area, e.speaks, e.hours_per_week, e.status, e.source, \
        e.source_entrepreneur_id, s.name AS source_name, e.skip_voice, e.skip_waiting, \
        e.apply_again_from, e.created_at, a.voice_media_id, a.voice_seconds, a.peaks, \
        a.transcript, a.rating, a.checks, a.decision, a.decided_at, a.decline_reason \
     FROM ss_applications a \
     JOIN ss_entrepreneurs e ON e.id = a.entrepreneur_id \
     LEFT JOIN ss_entrepreneurs s ON s.id = e.source_entrepreneur_id";

/// One application by its id.
pub async fn detail(
    conn: &mut PgConnection,
    application_id: Uuid,
) -> Result<Option<ApplicationDetail>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{DETAIL_SELECT} WHERE a.id = $1"
    )))
    .bind(application_id)
    .fetch_optional(conn)
    .await
}

/// One application by its id, with the person's row locked until the transaction ends (a decision
/// reads the status and writes it in one step).
pub async fn detail_for_update(
    conn: &mut PgConnection,
    application_id: Uuid,
) -> Result<Option<ApplicationDetail>, sqlx::Error> {
    // Lock the person first (the lock names only that table), then read the joined row.
    let locked: Option<Uuid> = sqlx::query_scalar(
        "SELECT e.id FROM ss_applications a JOIN ss_entrepreneurs e ON e.id = a.entrepreneur_id \
         WHERE a.id = $1 FOR UPDATE OF e, a",
    )
    .bind(application_id)
    .fetch_optional(&mut *conn)
    .await?;
    if locked.is_none() {
        return Ok(None);
    }
    detail(conn, application_id).await
}

/// The voice note's media id of an application, for the admin who plays it.
pub async fn voice_media(
    conn: &mut PgConnection,
    application_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    let found: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT voice_media_id FROM ss_applications WHERE id = $1")
            .bind(application_id)
            .fetch_optional(conn)
            .await?;
    Ok(found.flatten())
}

/// How many people hold a place (status `active`): the count against `entrepreneurs.max_active`.
/// Joining, on-break and paused people do not use a place.
pub async fn count_active(conn: &mut PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM ss_entrepreneurs WHERE status = 'active'")
        .fetch_one(conn)
        .await
}

/// Take the lock that makes "check the room, then approve" one step across relay machines.
pub async fn lock_room(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('ss:entrepreneurs:room', 0))")
        .execute(conn)
        .await
        .map(|_| ())
}

/// What a decision changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Approved to join.
    Approve,
    /// Put on the waiting list.
    WaitingList,
    /// Turned down.
    Decline,
}

impl Decision {
    /// The text stored in `ss_applications.decision`.
    pub fn as_str(self) -> &'static str {
        match self {
            Decision::Approve => "approve",
            Decision::WaitingList => "waiting_list",
            Decision::Decline => "decline",
        }
    }
}

/// Write a decision: the application's decision columns and the person's new status.
/// `apply_again_from` is set for a decline only.
#[allow(clippy::too_many_arguments)]
pub async fn record_decision(
    conn: &mut PgConnection,
    application_id: Uuid,
    entrepreneur_id: Uuid,
    decision: Decision,
    new_status: &str,
    admin_id: Uuid,
    reason: Option<&str>,
    apply_again_from: Option<NaiveDate>,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_applications \
         SET decision = $2, decided_by = $3, decided_at = $4, decline_reason = $5 \
         WHERE id = $1",
    )
    .bind(application_id)
    .bind(decision.as_str())
    .bind(admin_id)
    .bind(now)
    .bind(if decision == Decision::Decline {
        reason
    } else {
        None
    })
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE ss_entrepreneurs \
         SET status = $2, \
             approved_by = CASE WHEN $2 = 'approved' THEN $3 ELSE approved_by END, \
             approved_at = CASE WHEN $2 = 'approved' THEN $4 ELSE approved_at END, \
             apply_again_from = $5 \
         WHERE id = $1",
    )
    .bind(entrepreneur_id)
    .bind(new_status)
    .bind(admin_id)
    .bind(now)
    .bind(apply_again_from)
    .execute(conn)
    .await?;
    Ok(())
}

/// Approve a person who was invited with the voice note skipped: no application decision to wait
/// for, the invite is the decision. Writes the decision columns too, so the record reads the same.
pub async fn approve_invited(
    conn: &mut PgConnection,
    application_id: Uuid,
    entrepreneur_id: Uuid,
    admin_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    record_decision(
        conn,
        application_id,
        entrepreneur_id,
        Decision::Approve,
        "approved",
        admin_id,
        None,
        None,
        now,
    )
    .await
}

/// Where a waiting person stands: 1 for the person who has waited longest (by when they applied).
pub async fn waiting_position(
    conn: &mut PgConnection,
    entrepreneur_id: Uuid,
) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM ss_entrepreneurs w, \
             (SELECT created_at, id FROM ss_entrepreneurs WHERE id = $1 AND status = 'waiting') me \
         WHERE w.status = 'waiting' AND (w.created_at, w.id) <= (me.created_at, me.id) \
         HAVING count(*) > 0",
    )
    .bind(entrepreneur_id)
    .fetch_optional(conn)
    .await
}

/// Where each of `ids` stands on the waiting list (1 is first), for the people who are waiting.
/// One pass over the `waiting` slice of the status index.
pub async fn waiting_positions(
    conn: &mut PgConnection,
    ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, i64>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(std::collections::HashMap::new());
    }
    let rows: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT id, place FROM ( \
             SELECT id, row_number() OVER (ORDER BY created_at, id) AS place \
             FROM ss_entrepreneurs WHERE status = 'waiting') w \
         WHERE id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(conn)
    .await?;
    Ok(rows.into_iter().collect())
}

/// The four tab counts and the tiles of the Applications page, from one pass.
#[derive(Debug, Clone, Default, FromRow)]
pub struct Counts {
    /// Applications to decide (confirmed, with a voice note or an invite that skips it).
    pub new: i64,
    /// People joining: approved and on trial.
    pub joining: i64,
    /// Of those, on trial calls.
    pub on_trial: i64,
    /// People holding a place.
    pub active: i64,
    /// On the waiting list.
    pub waiting: i64,
    /// Turned down.
    pub declined: i64,
    /// When the oldest undecided application came in.
    pub oldest_new: Option<DateTime<Utc>>,
}

const NEW_PREDICATE: &str = "e.status = 'applied' AND e.cell_confirmed_at IS NOT NULL \
     AND (a.voice_media_id IS NOT NULL OR e.skip_voice)";

/// The text of the counts statement (tests explain exactly what runs).
pub fn counts_sql() -> String {
    format!(
        "SELECT count(*) FILTER (WHERE {NEW_PREDICATE}) AS new, \
                count(*) FILTER (WHERE e.status IN ('approved', 'trial')) AS joining, \
                count(*) FILTER (WHERE e.status = 'trial') AS on_trial, \
                count(*) FILTER (WHERE e.status = 'active') AS active, \
                count(*) FILTER (WHERE e.status = 'waiting') AS waiting, \
                count(*) FILTER (WHERE e.status = 'declined') AS declined, \
                min(e.created_at) FILTER (WHERE {NEW_PREDICATE}) AS oldest_new \
         FROM ss_entrepreneurs e \
         LEFT JOIN ss_applications a ON a.entrepreneur_id = e.id \
         WHERE e.status IN ('applied', 'approved', 'trial', 'active', 'waiting', 'declined')"
    )
}

/// All counts in ONE grouped query.
pub async fn counts(conn: &mut PgConnection) -> Result<Counts, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(counts_sql()))
        .fetch_one(conn)
        .await
}

/// The groups of the Applications page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// Applications to decide.
    New,
    /// People joining.
    Joining,
    /// The waiting list.
    Waiting,
    /// Turned down.
    Declined,
}

impl Tab {
    /// Read the `state` query text.
    pub fn parse(text: &str) -> Option<Tab> {
        Some(match text {
            "new" => Tab::New,
            "joining" => Tab::Joining,
            "waiting" => Tab::Waiting,
            "declined" => Tab::Declined,
            _ => return None,
        })
    }

    fn predicate(self) -> &'static str {
        match self {
            Tab::New => NEW_PREDICATE,
            Tab::Joining => "e.status IN ('approved', 'trial')",
            Tab::Waiting => "e.status = 'waiting'",
            Tab::Declined => "e.status = 'declined'",
        }
    }
}

/// A keyset position: the row after which a page starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct After {
    /// `created_at` of the last row of the page before.
    pub created_at: DateTime<Utc>,
    /// Its id.
    pub id: Uuid,
}

/// One row of a tab.
#[derive(Debug, Clone, FromRow)]
pub struct ListRow {
    /// The person.
    pub entrepreneur_id: Uuid,
    /// Their application.
    pub application_id: Uuid,
    /// Their name.
    pub name: String,
    /// Where they live.
    pub area: Option<String>,
    /// Languages they speak.
    pub speaks: Vec<String>,
    /// `under_10`, `10_to_20` or `over_20`.
    pub hours_per_week: Option<String>,
    /// Their status.
    pub status: String,
    /// `apply_page`, `invite` or `entrepreneur`.
    pub source: String,
    /// The entrepreneur who brought them in.
    pub source_name: Option<String>,
    /// `strong`, `fair` or `weak`; `None` until scored.
    pub rating: Option<String>,
    /// Seconds the voice note lasts.
    pub voice_seconds: Option<i32>,
    /// A declined person may apply again from this day.
    pub apply_again_from: Option<NaiveDate>,
    /// When the person applied; the keyset column.
    pub created_at: DateTime<Utc>,
    /// When the person was approved.
    pub approved_at: Option<DateTime<Utc>>,
}

/// The text of a page statement: `$1`/`$2` are the keyset position, `$3` the limit (tests explain
/// exactly what runs).
pub fn page_sql(tab: Tab) -> String {
    format!(
        "SELECT e.id AS entrepreneur_id, a.id AS application_id, e.name, e.area, e.speaks, \
                e.hours_per_week, e.status, e.source, s.name AS source_name, a.rating, \
                a.voice_seconds, e.apply_again_from, e.created_at, e.approved_at \
         FROM ss_entrepreneurs e \
         JOIN ss_applications a ON a.entrepreneur_id = e.id \
         LEFT JOIN ss_entrepreneurs s ON s.id = e.source_entrepreneur_id \
         WHERE {predicate} \
           AND ($1::timestamptz IS NULL OR (e.created_at, e.id) < ($1, $2)) \
         ORDER BY e.created_at DESC, e.id DESC \
         LIMIT $3",
        predicate = tab.predicate()
    )
}

/// One page of a tab, newest first: `limit` rows after `after`. Ask for one more than you show to
/// know whether another page follows.
pub async fn page(
    conn: &mut PgConnection,
    tab: Tab,
    after: Option<After>,
    limit: i64,
) -> Result<Vec<ListRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(page_sql(tab)))
        .bind(after.map(|a| a.created_at))
        .bind(after.map(|a| a.id))
        .bind(limit)
        .fetch_all(conn)
        .await
}

/// What a page of joining people has done so far, one entry per person.
#[derive(Debug, Clone, Default)]
pub struct JoiningProgress {
    /// When they signed the newest agreement; `None` when they have not.
    pub signed_at: Option<DateTime<Utc>>,
    /// Lessons finished (`sell`, `earn`, `call`).
    pub lessons_done: i64,
    /// Whether the quiz is passed.
    pub quiz_passed: bool,
    /// Whether the practice call is passed.
    pub practice_passed: bool,
    /// Trial calls recorded.
    pub trial_calls: i64,
    /// Whether they gave payout details.
    pub bank_saved: bool,
}

/// The progress of `ids`, in five statements over the whole page.
pub async fn joining_progress(
    conn: &mut PgConnection,
    ids: &[Uuid],
) -> Result<std::collections::HashMap<Uuid, JoiningProgress>, sqlx::Error> {
    let mut out: std::collections::HashMap<Uuid, JoiningProgress> = ids
        .iter()
        .map(|id| (*id, JoiningProgress::default()))
        .collect();
    if ids.is_empty() {
        return Ok(out);
    }
    let signed: Vec<(Uuid, DateTime<Utc>)> = sqlx::query_as(
        "SELECT s.entrepreneur_id, s.signed_at FROM ss_agreement_signatures s \
         WHERE s.entrepreneur_id = ANY($1) \
           AND s.version = (SELECT max(version) FROM ss_agreement_versions)",
    )
    .bind(ids)
    .fetch_all(&mut *conn)
    .await?;
    for (id, at) in signed {
        if let Some(p) = out.get_mut(&id) {
            p.signed_at = Some(at);
        }
    }
    let steps: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT entrepreneur_id, slug FROM ss_training_progress WHERE entrepreneur_id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(&mut *conn)
    .await?;
    for (id, slug) in steps {
        if let Some(p) = out.get_mut(&id) {
            match slug.as_str() {
                "quiz" => p.quiz_passed = true,
                "practice" => p.practice_passed = true,
                _ => p.lessons_done += 1,
            }
        }
    }
    let trial: Vec<(Uuid, i64)> = sqlx::query_as(
        "SELECT ca.entrepreneur_id, count(*) FROM ss_call_attempts ca \
         JOIN ss_calls c ON c.id = ca.call_id \
         WHERE ca.entrepreneur_id = ANY($1) AND c.is_trial \
         GROUP BY ca.entrepreneur_id",
    )
    .bind(ids)
    .fetch_all(&mut *conn)
    .await?;
    for (id, n) in trial {
        if let Some(p) = out.get_mut(&id) {
            p.trial_calls = n;
        }
    }
    let bank: Vec<Uuid> = sqlx::query_scalar(
        "SELECT entrepreneur_id FROM ss_entrepreneur_bank WHERE entrepreneur_id = ANY($1)",
    )
    .bind(ids)
    .fetch_all(conn)
    .await?;
    for id in bank {
        if let Some(p) = out.get_mut(&id) {
            p.bank_saved = true;
        }
    }
    Ok(out)
}

/// A person's status and cell for a nudge or an invite answer.
#[derive(Debug, Clone, FromRow)]
pub struct PersonLine {
    /// The person.
    pub id: Uuid,
    /// Their status.
    pub status: String,
    /// Their language.
    pub language: String,
}

/// The person behind an application.
pub async fn person_of_application(
    conn: &mut PgConnection,
    application_id: Uuid,
) -> Result<Option<PersonLine>, sqlx::Error> {
    sqlx::query_as(
        "SELECT e.id, e.status, e.language FROM ss_applications a \
         JOIN ss_entrepreneurs e ON e.id = a.entrepreneur_id WHERE a.id = $1",
    )
    .bind(application_id)
    .fetch_optional(conn)
    .await
}
