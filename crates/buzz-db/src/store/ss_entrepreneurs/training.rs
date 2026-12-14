//! Phase 5 queries for the agreement, training progress, quiz tries, practice calls and the guide
//! (Task 29).
//!
//! Every function takes a connection, so the caller owns the transaction.
//!
//! Cost shapes (200 people, ten times the 20 expected; steps 5 rows, guide a few dozen rows):
//!
//! * the seed probe: three tiny reads (5 steps, a handful of guide topics, one `max(version)` on
//!   the agreement primary key) and nothing else; a sync is one upsert statement per table;
//! * the newest agreement and a person's signature: a backward primary key probe each;
//! * a person's progress: the primary key prefix `(entrepreneur_id, slug)`, at most 5 rows;
//! * a quiz try: one insert; a person's tries newest first: `ss_quiz_attempts_person_idx`;
//! * a practice call: read and write by primary key (one row, a transcript of at most a few dozen
//!   turns in jsonb); a person's newest live call: `ss_practice_calls_person_idx`;
//! * the admin overview: one grouped pass over `ss_training_progress` (at most 1,000 rows), one
//!   pass over `ss_quiz_attempts` and one over `ss_practice_calls`, each grouped, no query per
//!   person; the agreement counts are one pass over the people who are asked to sign and one over
//!   their signatures of the newest version.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

// ---- seeds ---------------------------------------------------------------------------------

/// A training step as the seed file gives it.
#[derive(Debug, Clone)]
pub struct StepSeed<'a> {
    /// `sell`, `earn`, `call`, `quiz` or `practice`.
    pub slug: &'a str,
    /// Where it stands in the portal's order, from 1.
    pub pos: i32,
    /// `lesson`, `quiz` or `practice`.
    pub kind: &'a str,
    /// Minutes a lesson takes.
    pub minutes: Option<i32>,
    /// The content.
    pub body: &'a Value,
    /// The seed version; a higher one replaces the stored text.
    pub version: i32,
}

/// Whether the five steps are stored at `version` or later: the probe before a sync.
pub async fn steps_current(conn: &mut PgConnection, version: i32) -> Result<bool, sqlx::Error> {
    let (count, lowest): (i64, Option<i32>) =
        sqlx::query_as("SELECT count(*), min(version) FROM ss_training_steps")
            .fetch_one(conn)
            .await?;
    Ok(count == 5 && lowest.is_some_and(|v| v >= version))
}

/// Store the steps: new ones inserted, older versions replaced, newer ones left alone.
pub async fn sync_steps(
    conn: &mut PgConnection,
    steps: &[StepSeed<'_>],
) -> Result<(), sqlx::Error> {
    for s in steps {
        sqlx::query(
            "INSERT INTO ss_training_steps (slug, pos, kind, minutes, body, version) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (slug) DO UPDATE \
             SET pos = EXCLUDED.pos, kind = EXCLUDED.kind, minutes = EXCLUDED.minutes, \
                 body = EXCLUDED.body, version = EXCLUDED.version \
             WHERE ss_training_steps.version < EXCLUDED.version",
        )
        .bind(s.slug)
        .bind(s.pos)
        .bind(s.kind)
        .bind(s.minutes)
        .bind(s.body)
        .bind(s.version)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// A guide topic as the seed file gives it. Its id is derived from `slug`, so a sync updates the
/// same row again.
#[derive(Debug, Clone)]
pub struct TopicSeed<'a> {
    /// The row id (a name-based uuid of the slug).
    pub id: Uuid,
    /// Where it stands in the guide, from 1.
    pub pos: i32,
    /// The title.
    pub title: &'a str,
    /// The screen it opens from.
    pub opens_from: Option<&'a str>,
    /// The content.
    pub body: &'a Value,
}

/// Whether the guide holds exactly the seed's topics unchanged: the probe before a sync.
pub async fn topics_current(
    conn: &mut PgConnection,
    topics: &[TopicSeed<'_>],
) -> Result<bool, sqlx::Error> {
    let ids: Vec<Uuid> = topics.iter().map(|t| t.id).collect();
    let bodies: Vec<Value> = topics.iter().map(|t| t.body.clone()).collect();
    let same: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ss_guide_topics g \
         JOIN unnest($1::uuid[], $2::jsonb[]) AS s(id, body) ON s.id = g.id AND s.body = g.body",
    )
    .bind(&ids)
    .bind(&bodies)
    .fetch_one(&mut *conn)
    .await?;
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_guide_topics")
        .fetch_one(conn)
        .await?;
    let n = i64::try_from(topics.len()).unwrap_or(i64::MAX);
    Ok(same == n && total == n)
}

/// Store the guide topics: one upsert per topic, rewriting a row only when its content differs.
pub async fn sync_topics(
    conn: &mut PgConnection,
    topics: &[TopicSeed<'_>],
) -> Result<(), sqlx::Error> {
    for t in topics {
        sqlx::query(
            "INSERT INTO ss_guide_topics (id, pos, title, opens_from, body) \
             VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (id) DO UPDATE \
             SET pos = EXCLUDED.pos, title = EXCLUDED.title, opens_from = EXCLUDED.opens_from, \
                 body = EXCLUDED.body \
             WHERE (ss_guide_topics.pos, ss_guide_topics.title, ss_guide_topics.opens_from, \
                    ss_guide_topics.body) \
                   IS DISTINCT FROM (EXCLUDED.pos, EXCLUDED.title, EXCLUDED.opens_from, \
                                     EXCLUDED.body)",
        )
        .bind(t.id)
        .bind(t.pos)
        .bind(t.title)
        .bind(t.opens_from)
        .bind(t.body)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

/// Store an agreement version unless it exists (what a person signed never changes).
pub async fn sync_agreement(
    conn: &mut PgConnection,
    version: i32,
    lines: &Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_agreement_versions (version, lines) VALUES ($1, $2) \
         ON CONFLICT (version) DO NOTHING",
    )
    .bind(version)
    .bind(lines)
    .execute(conn)
    .await
    .map(|_| ())
}

// ---- the agreement -------------------------------------------------------------------------

/// The newest agreement.
#[derive(Debug, Clone, FromRow)]
pub struct AgreementRow {
    /// The version number.
    pub version: i32,
    /// The lines, as a json array of `{ id, text }`.
    pub lines: Value,
    /// When this version was made.
    pub created_at: DateTime<Utc>,
}

/// The newest agreement version, if any.
pub async fn latest_agreement(
    conn: &mut PgConnection,
) -> Result<Option<AgreementRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT version, lines, created_at FROM ss_agreement_versions \
         ORDER BY version DESC LIMIT 1",
    )
    .fetch_optional(conn)
    .await
}

/// When a person signed `version`, if they did.
pub async fn signature_at(
    conn: &mut PgConnection,
    entrepreneur_id: Uuid,
    version: i32,
) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT signed_at FROM ss_agreement_signatures \
         WHERE entrepreneur_id = $1 AND version = $2",
    )
    .bind(entrepreneur_id)
    .bind(version)
    .fetch_optional(conn)
    .await
}

/// Keep a signature. `false` when the person had already signed that version (nothing changes).
pub async fn insert_signature(
    conn: &mut PgConnection,
    entrepreneur_id: Uuid,
    version: i32,
    evidence: &Value,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO ss_agreement_signatures (entrepreneur_id, version, signed_at, evidence, \
                                              created_at) \
         VALUES ($1, $2, $3, $4, $3) ON CONFLICT (entrepreneur_id, version) DO NOTHING",
    )
    .bind(entrepreneur_id)
    .bind(version)
    .bind(now)
    .bind(evidence)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

// ---- steps and progress --------------------------------------------------------------------

/// One training step.
#[derive(Debug, Clone, FromRow)]
pub struct StepRow {
    /// `sell`, `earn`, `call`, `quiz` or `practice`.
    pub slug: String,
    /// Portal order, from 1.
    pub pos: i32,
    /// `lesson`, `quiz` or `practice`.
    pub kind: String,
    /// Minutes a lesson takes.
    pub minutes: Option<i32>,
    /// The content.
    pub body: Value,
    /// The seed version.
    pub version: i32,
}

/// The five steps in portal order.
pub async fn steps(conn: &mut PgConnection) -> Result<Vec<StepRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT slug, pos, kind, minutes, body, version FROM ss_training_steps ORDER BY pos",
    )
    .fetch_all(conn)
    .await
}

/// One step by slug.
pub async fn step(conn: &mut PgConnection, slug: &str) -> Result<Option<StepRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT slug, pos, kind, minutes, body, version FROM ss_training_steps WHERE slug = $1",
    )
    .bind(slug)
    .fetch_optional(conn)
    .await
}

/// The slugs a person has finished.
pub async fn done_slugs(
    conn: &mut PgConnection,
    entrepreneur_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT slug FROM ss_training_progress WHERE entrepreneur_id = $1")
        .bind(entrepreneur_id)
        .fetch_all(conn)
        .await
}

/// Mark a step finished. `true` the first time, `false` when it already was.
pub async fn mark_done(
    conn: &mut PgConnection,
    entrepreneur_id: Uuid,
    slug: &str,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO ss_training_progress (entrepreneur_id, slug, done_at, created_at) \
         VALUES ($1, $2, $3, $3) ON CONFLICT (entrepreneur_id, slug) DO NOTHING",
    )
    .bind(entrepreneur_id)
    .bind(slug)
    .bind(now)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Keep a quiz try.
pub async fn insert_quiz_attempt(
    conn: &mut PgConnection,
    entrepreneur_id: Uuid,
    score: i32,
    total: i32,
    answers: &Value,
    passed: bool,
    now: DateTime<Utc>,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_quiz_attempts (entrepreneur_id, score, total, answers, passed, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(entrepreneur_id)
    .bind(score)
    .bind(total)
    .bind(answers)
    .bind(passed)
    .bind(now)
    .fetch_one(conn)
    .await
}

// ---- practice calls ------------------------------------------------------------------------

/// One practice call.
#[derive(Debug, Clone, FromRow)]
pub struct PracticeRow {
    /// The call.
    pub id: Uuid,
    /// Who is practising.
    pub entrepreneur_id: Uuid,
    /// `live`, `done` or `abandoned`.
    pub state: String,
    /// The turns, oldest first.
    pub transcript: Value,
    /// The four checks.
    pub checks: Value,
    /// Whether enough checks were verified.
    pub passed: bool,
    /// When it started.
    pub started_at: DateTime<Utc>,
    /// When it ended.
    pub ended_at: Option<DateTime<Utc>>,
}

const PRACTICE_COLUMNS: &str =
    "id, entrepreneur_id, state, transcript, checks, passed, started_at, ended_at";

/// A person's live practice call, if they have one.
pub async fn live_practice(
    conn: &mut PgConnection,
    entrepreneur_id: Uuid,
) -> Result<Option<PracticeRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {PRACTICE_COLUMNS} FROM ss_practice_calls \
         WHERE entrepreneur_id = $1 AND state = 'live' \
         ORDER BY started_at DESC, id DESC LIMIT 1"
    )))
    .bind(entrepreneur_id)
    .fetch_optional(conn)
    .await
}

/// Start a practice call.
pub async fn insert_practice(
    conn: &mut PgConnection,
    entrepreneur_id: Uuid,
    now: DateTime<Utc>,
) -> Result<PracticeRow, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO ss_practice_calls (entrepreneur_id, started_at, created_at) \
         VALUES ($1, $2, $2) RETURNING {PRACTICE_COLUMNS}"
    )))
    .bind(entrepreneur_id)
    .bind(now)
    .fetch_one(conn)
    .await
}

/// One practice call by id, and only when it belongs to `entrepreneur_id`.
pub async fn practice_of(
    conn: &mut PgConnection,
    id: Uuid,
    entrepreneur_id: Uuid,
) -> Result<Option<PracticeRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {PRACTICE_COLUMNS} FROM ss_practice_calls \
         WHERE id = $1 AND entrepreneur_id = $2"
    )))
    .bind(id)
    .bind(entrepreneur_id)
    .fetch_optional(conn)
    .await
}

/// One practice call by id, locked until the transaction ends (a turn reads the transcript and
/// writes it back).
pub async fn practice_for_update(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<PracticeRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {PRACTICE_COLUMNS} FROM ss_practice_calls WHERE id = $1 FOR UPDATE"
    )))
    .bind(id)
    .fetch_optional(conn)
    .await
}

/// Write back what a turn or the end of a call changed.
pub async fn save_practice(
    conn: &mut PgConnection,
    id: Uuid,
    transcript: &Value,
    checks: &Value,
    passed: bool,
    state: &str,
    ended_at: Option<DateTime<Utc>>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_practice_calls \
         SET transcript = $2, checks = $3, passed = $4, state = $5, ended_at = $6 WHERE id = $1",
    )
    .bind(id)
    .bind(transcript)
    .bind(checks)
    .bind(passed)
    .bind(state)
    .bind(ended_at)
    .execute(conn)
    .await
    .map(|_| ())
}

/// Move a person from `approved` to `trial` after their practice call passed. `false` when they
/// were not `approved` (a person already on trial who practises again changes nothing).
pub async fn start_trial(
    conn: &mut PgConnection,
    entrepreneur_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_entrepreneurs SET status = 'trial' WHERE id = $1 AND status = 'approved'",
    )
    .bind(entrepreneur_id)
    .execute(conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

// ---- the guide -----------------------------------------------------------------------------

/// One guide topic.
#[derive(Debug, Clone, FromRow)]
pub struct TopicRow {
    /// The topic.
    pub id: Uuid,
    /// Order in the guide, from 1.
    pub pos: i32,
    /// The title.
    pub title: String,
    /// The screen it opens from.
    pub opens_from: Option<String>,
    /// The content.
    pub body: Value,
}

/// The guide topics in order.
pub async fn topics(conn: &mut PgConnection) -> Result<Vec<TopicRow>, sqlx::Error> {
    sqlx::query_as("SELECT id, pos, title, opens_from, body FROM ss_guide_topics ORDER BY pos, id")
        .fetch_all(conn)
        .await
}

/// One guide topic.
pub async fn topic(conn: &mut PgConnection, id: Uuid) -> Result<Option<TopicRow>, sqlx::Error> {
    sqlx::query_as("SELECT id, pos, title, opens_from, body FROM ss_guide_topics WHERE id = $1")
        .bind(id)
        .fetch_optional(conn)
        .await
}

// ---- the admin overview --------------------------------------------------------------------

/// How many people finished each step.
pub async fn done_counts(conn: &mut PgConnection) -> Result<Vec<(String, i64)>, sqlx::Error> {
    sqlx::query_as("SELECT slug, count(*) FROM ss_training_progress GROUP BY slug")
        .fetch_all(conn)
        .await
}

/// Quiz tries: `(tries, people who tried, people who passed)`, from one pass.
pub async fn quiz_totals(conn: &mut PgConnection) -> Result<(i64, i64, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT count(*), count(DISTINCT entrepreneur_id), \
                count(DISTINCT entrepreneur_id) FILTER (WHERE passed) \
         FROM ss_quiz_attempts",
    )
    .fetch_one(conn)
    .await
}

/// Practice calls: `(calls, people who practised, people who passed)`, from one pass.
pub async fn practice_totals(conn: &mut PgConnection) -> Result<(i64, i64, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT count(*), count(DISTINCT entrepreneur_id), \
                count(DISTINCT entrepreneur_id) FILTER (WHERE passed) \
         FROM ss_practice_calls",
    )
    .fetch_one(conn)
    .await
}

/// The people the agreement asks for a signature: approved, on trial, active, on a break or paused.
/// Of them, how many signed the newest version: `(asked, signed)`.
pub async fn agreement_counts(
    conn: &mut PgConnection,
    version: i32,
) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query_as(
        "SELECT count(*), count(s.entrepreneur_id) \
         FROM ss_entrepreneurs e \
         LEFT JOIN ss_agreement_signatures s \
                ON s.entrepreneur_id = e.id AND s.version = $1 \
         WHERE e.status IN ('approved', 'trial', 'active', 'on_break', 'paused')",
    )
    .bind(version)
    .fetch_one(conn)
    .await
}

/// Every agreement version, newest first, with how many people signed it.
pub async fn agreement_versions(
    conn: &mut PgConnection,
) -> Result<Vec<(i32, DateTime<Utc>, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT v.version, v.created_at, count(s.entrepreneur_id) \
         FROM ss_agreement_versions v \
         LEFT JOIN ss_agreement_signatures s ON s.version = v.version \
         GROUP BY v.version, v.created_at ORDER BY v.version DESC",
    )
    .fetch_all(conn)
    .await
}
