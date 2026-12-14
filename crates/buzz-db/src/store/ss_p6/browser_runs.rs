//! Browser runs and their steps (P6-T26): the tables `ss_browser_runs` and `ss_browser_steps`
//! (migration 1507).
//!
//! No column here holds a secret: a step's picture is a media id and its expiry, never the picture,
//! and a step that handed the tab over cannot carry either (a CHECK in the migration).
//!
//! Cost shapes, at ten times the expected size (90,000 runs, 900,000 steps):
//! * [`insert_run`] is one insert; a second open run on the site is refused by the partial unique
//!   index `ss_browser_runs_one_open_per_site` (`ON CONFLICT DO NOTHING`), whoever asks and however
//!   many at once.
//! * [`action_pace`] is two probes of the partial index `ss_browser_steps_action_idx`
//!   (site_id, at DESC): the newest action, and the actions of the last hour.
//! * [`next_seq`] is one probe of the steps primary key (the last entry of the run).
//! * [`list_day`] is a range of `ss_browser_runs_started_idx` over one Johannesburg day, keyset
//!   paged; [`steps_of_runs`] is a primary key range per run.
//! * [`expired_proofs`] reads the partial index `ss_browser_steps_proof_idx` in batches.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

/// The step kinds the pace rules govern: something is sent, posted, changed, removed or bought.
pub const ACTION_KINDS: [&str; 4] = ["post", "change", "delete", "buy"];

/// Every step kind the table accepts.
pub const STEP_KINDS: [&str; 8] = [
    "read",
    "fill",
    "post",
    "change",
    "delete",
    "buy",
    "hand_over",
    "other",
];

/// The part of a site the pace rules need.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct SitePace {
    /// The site's name on the board.
    pub label: String,
    /// The agents that use it.
    pub used_by: Vec<String>,
    /// Actions an hour; `None` is no limit.
    pub hourly_limit: Option<i32>,
}

/// One site, by id (no lock: the open-run index is what serialises runs).
pub async fn site_pace(
    conn: &mut PgConnection,
    site_id: &str,
) -> Result<Option<SitePace>, sqlx::Error> {
    sqlx::query_as("SELECT label, used_by, hourly_limit FROM ss_browser_sites WHERE id = $1")
        .bind(site_id)
        .fetch_optional(&mut *conn)
        .await
}

/// One run as stored.
#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct RunRow {
    /// The run's id.
    pub id: Uuid,
    /// The agent that works.
    pub agent_slug: String,
    /// The job it runs for.
    pub job_id: Option<Uuid>,
    /// The site.
    pub site_id: String,
    /// The client it is about.
    pub business_id: Option<Uuid>,
    /// What it is doing, in a sentence.
    pub summary: String,
    /// The typed plan.
    pub plan: Value,
    /// `preparing`, `awaiting_approval`, `committing`, `done`, `stopped`, `handed_over`, `suppressed`.
    pub state: String,
    /// How it ended, in a word or two.
    pub outcome: Option<String>,
    /// The approval, once there is one.
    pub approval_id: Option<Uuid>,
    /// The link to what was posted.
    pub result_url: Option<String>,
    /// When it started.
    pub started_at: DateTime<Utc>,
    /// When it ended; `None` while open.
    pub ended_at: Option<DateTime<Utc>>,
    /// Seconds from start to end.
    pub took_seconds: Option<i32>,
    /// Who approved it.
    pub approved_by: Option<Uuid>,
    /// When an admin paused it.
    pub paused_at: Option<DateTime<Utc>>,
    /// Who paused it.
    pub paused_by: Option<Uuid>,
    /// When an admin took the tab.
    pub taken_over_at: Option<DateTime<Utc>>,
    /// Who took it.
    pub taken_over_by: Option<Uuid>,
}

const RUN_COLUMNS: &str = "id, agent_slug, job_id, site_id, business_id, summary, plan, state, \
     outcome, approval_id, result_url, started_at, ended_at, took_seconds, approved_by, \
     paused_at, paused_by, taken_over_at, taken_over_by";

/// What a new run is made of.
#[derive(Debug, Clone)]
pub struct NewRun<'a> {
    /// The agent.
    pub agent_slug: &'a str,
    /// The job.
    pub job_id: Option<Uuid>,
    /// The site.
    pub site_id: &'a str,
    /// The client.
    pub business_id: Option<Uuid>,
    /// What it is doing.
    pub summary: &'a str,
    /// The typed plan (a JSON object).
    pub plan: &'a Value,
    /// The start time (the relay clock).
    pub started_at: DateTime<Utc>,
}

/// Start a run. `None` when the site already has an open run (the unique index decides, so two
/// Macs asking at once get one run).
pub async fn insert_run(
    conn: &mut PgConnection,
    run: &NewRun<'_>,
) -> Result<Option<RunRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO ss_browser_runs (agent_slug, job_id, site_id, business_id, summary, plan, started_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (site_id) WHERE ended_at IS NULL DO NOTHING \
         RETURNING {RUN_COLUMNS}"
    )))
    .bind(run.agent_slug)
    .bind(run.job_id)
    .bind(run.site_id)
    .bind(run.business_id)
    .bind(run.summary)
    .bind(run.plan)
    .bind(run.started_at)
    .fetch_optional(&mut *conn)
    .await
}

/// One run, locked for this transaction (a step, a pause and a finish take turns).
pub async fn run_for_update(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<RunRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLUMNS} FROM ss_browser_runs WHERE id = $1 FOR UPDATE"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// One run, not locked.
pub async fn run_by_id(conn: &mut PgConnection, id: Uuid) -> Result<Option<RunRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLUMNS} FROM ss_browser_runs WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// End a run. The caller has locked the row and checked it is open.
pub async fn finish_run(
    conn: &mut PgConnection,
    id: Uuid,
    state: &str,
    outcome: Option<&str>,
    result_url: Option<&str>,
    now: DateTime<Utc>,
) -> Result<RunRow, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE ss_browser_runs SET state = $2, outcome = $3, result_url = $4, ended_at = $5, \
             took_seconds = GREATEST(0, EXTRACT(EPOCH FROM ($5 - started_at))::int) \
         WHERE id = $1 RETURNING {RUN_COLUMNS}"
    )))
    .bind(id)
    .bind(state)
    .bind(outcome)
    .bind(result_url)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
}

/// Pause or resume an open run.
pub async fn set_paused(
    conn: &mut PgConnection,
    id: Uuid,
    by: Option<Uuid>,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_browser_runs SET paused_at = CASE WHEN $2::uuid IS NULL THEN NULL ELSE $3 END, \
             paused_by = $2 WHERE id = $1",
    )
    .bind(id)
    .bind(by)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// A person takes the tab: the run is `handed_over` and stays open until the Mac finishes it.
pub async fn set_taken_over(
    conn: &mut PgConnection,
    id: Uuid,
    by: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_browser_runs SET state = 'handed_over', taken_over_by = $2, taken_over_at = $3 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(by)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The agent handed the tab over on a step: the run is `handed_over`.
pub async fn set_handed_over(conn: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_browser_runs SET state = 'handed_over' WHERE id = $1 AND ended_at IS NULL",
    )
    .bind(id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The action kinds as a literal SQL list, built from [`ACTION_KINDS`]. The pace queries use
/// this literal list, never a bound array: the partial index `ss_browser_steps_action_idx` is
/// predicated on exactly this list, and only a literal `kind IN (...)` in the statement lets the
/// planner prove the predicate and use the index. A bound `kind = ANY($n)` cannot, and would
/// scan a steps table that only ever grows.
fn action_kinds_literal() -> String {
    ACTION_KINDS
        .iter()
        .map(|k| format!("'{k}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The production statement of the first pace probe (binds: site, now). Exposed so the speed
/// proof can EXPLAIN this exact statement instead of a hand copied one.
pub fn action_pace_last_sql() -> String {
    format!(
        "SELECT at FROM ss_browser_steps \
         WHERE site_id = $1 AND kind IN ({}) AND at <= $2 ORDER BY at DESC LIMIT 1",
        action_kinds_literal()
    )
}

/// The production statement of the second pace probe (binds: site, now, hour ago). Exposed so
/// the speed proof can EXPLAIN this exact statement instead of a hand copied one.
pub fn action_pace_count_sql() -> String {
    format!(
        "SELECT count(*) FROM ss_browser_steps \
         WHERE site_id = $1 AND kind IN ({}) AND at > $3 AND at <= $2",
        action_kinds_literal()
    )
}

/// What the pace rules read about a site: the newest action at or before `now`, and how many
/// actions fell in the hour before `now`.
pub async fn action_pace(
    conn: &mut PgConnection,
    site_id: &str,
    now: DateTime<Utc>,
) -> Result<(Option<DateTime<Utc>>, i64), sqlx::Error> {
    let last: Option<DateTime<Utc>> =
        sqlx::query_scalar(sqlx::AssertSqlSafe(action_pace_last_sql()))
            .bind(site_id)
            .bind(now)
            .fetch_optional(&mut *conn)
            .await?;
    let hour_ago = now - chrono::Duration::hours(1);
    let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(action_pace_count_sql()))
        .bind(site_id)
        .bind(now)
        .bind(hour_ago)
        .fetch_one(&mut *conn)
        .await?;
    Ok((last, count))
}

/// The next step number of a run (call with the run row locked).
pub async fn next_seq(conn: &mut PgConnection, run_id: Uuid) -> Result<i32, sqlx::Error> {
    let last: Option<i32> = sqlx::query_scalar(
        "SELECT seq FROM ss_browser_steps WHERE run_id = $1 ORDER BY seq DESC LIMIT 1",
    )
    .bind(run_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(last.unwrap_or(0) + 1)
}

/// One step as stored.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct StepRow {
    /// The run it belongs to.
    pub run_id: Uuid,
    /// Its number inside the run, from 1.
    pub seq: i32,
    /// The site (copied from the run).
    pub site_id: String,
    /// When the server accepted it.
    pub at: DateTime<Utc>,
    /// What the Mac said the time was.
    pub reported_at: DateTime<Utc>,
    /// What it did, in a sentence.
    pub label: String,
    /// One of [`STEP_KINDS`].
    pub kind: String,
    /// It handed the tab over: no picture is kept.
    pub handed_over: bool,
    /// The picture, while it is kept.
    pub proof_media_id: Option<Uuid>,
    /// When the picture is removed.
    pub proof_expires_at: Option<DateTime<Utc>>,
}

const STEP_COLUMNS: &str = "run_id, seq, site_id, at, reported_at, label, kind, handed_over, \
     proof_media_id, proof_expires_at";

/// A step to write.
#[derive(Debug, Clone)]
pub struct NewStep<'a> {
    /// The run.
    pub run_id: Uuid,
    /// Its number.
    pub seq: i32,
    /// The site.
    pub site_id: &'a str,
    /// The server's time.
    pub at: DateTime<Utc>,
    /// The Mac's time.
    pub reported_at: DateTime<Utc>,
    /// What it did.
    pub label: &'a str,
    /// The kind.
    pub kind: &'a str,
    /// It handed the tab over.
    pub handed_over: bool,
    /// The picture's media id.
    pub proof_media_id: Option<Uuid>,
    /// When the picture expires.
    pub proof_expires_at: Option<DateTime<Utc>>,
}

/// Write a step.
pub async fn insert_step(
    conn: &mut PgConnection,
    step: &NewStep<'_>,
) -> Result<StepRow, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO ss_browser_steps (run_id, seq, site_id, at, reported_at, label, kind, \
             handed_over, proof_media_id, proof_expires_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING {STEP_COLUMNS}"
    )))
    .bind(step.run_id)
    .bind(step.seq)
    .bind(step.site_id)
    .bind(step.at)
    .bind(step.reported_at)
    .bind(step.label)
    .bind(step.kind)
    .bind(step.handed_over)
    .bind(step.proof_media_id)
    .bind(step.proof_expires_at)
    .fetch_one(&mut *conn)
    .await
}

/// The production statement of [`steps_of_runs`] (binds: the run ids, `per_run`). Exposed so the
/// speed proof can EXPLAIN this exact statement instead of a hand copied one.
pub fn steps_of_runs_sql() -> String {
    format!(
        "SELECT {STEP_COLUMNS} FROM ( \
             SELECT {STEP_COLUMNS}, row_number() OVER (PARTITION BY run_id ORDER BY seq DESC) AS rn \
               FROM ss_browser_steps WHERE run_id = ANY($1) \
         ) s WHERE rn <= $2 ORDER BY run_id, seq"
    )
}

/// The steps of the given runs, oldest first, at most `per_run` of the newest for each run. One
/// statement: a primary key range per run.
pub async fn steps_of_runs(
    conn: &mut PgConnection,
    run_ids: &[Uuid],
    per_run: i64,
) -> Result<Vec<StepRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(steps_of_runs_sql()))
        .bind(run_ids)
        .bind(per_run)
        .fetch_all(&mut *conn)
        .await
}

/// A run with the name of its site, for lists.
#[derive(Debug, Clone, PartialEq, FromRow)]
pub struct RunListRow {
    /// The run.
    #[sqlx(flatten)]
    pub run: RunRow,
    /// The site's name on the board.
    pub site_label: String,
}

fn qualified_run_columns() -> String {
    RUN_COLUMNS
        .split(", ")
        .map(|c| format!("r.{}", c.trim()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The production statement of [`list_open`]. Exposed so the speed proof can EXPLAIN this exact
/// statement instead of a hand copied one.
pub fn list_open_sql() -> String {
    format!(
        "SELECT {}, s.label AS site_label FROM ss_browser_runs r \
         JOIN ss_browser_sites s ON s.id = r.site_id \
         WHERE r.ended_at IS NULL ORDER BY r.started_at DESC, r.id DESC LIMIT 100",
        qualified_run_columns()
    )
}

/// The runs that are open, newest first (at most one per site: a handful).
pub async fn list_open(conn: &mut PgConnection) -> Result<Vec<RunListRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(list_open_sql()))
        .fetch_all(&mut *conn)
        .await
}

/// The production statement of [`list_day`] (binds: from, to, after at, after id, limit plus
/// one). Exposed so a speed proof can EXPLAIN this exact statement instead of a hand copied one.
pub fn list_day_sql() -> String {
    format!(
        "SELECT {}, s.label AS site_label FROM ss_browser_runs r \
         JOIN ss_browser_sites s ON s.id = r.site_id \
         WHERE r.started_at >= $1 AND r.started_at < $2 \
           AND ($3::timestamptz IS NULL OR (r.started_at, r.id) < ($3, $4)) \
         ORDER BY r.started_at DESC, r.id DESC LIMIT $5",
        qualified_run_columns()
    )
}

/// A page of the runs that started in `[from, to)`, newest first. `after` is the (started_at, id)
/// of the last row of the page before. Asks for one more than `limit` so the caller knows whether
/// there is a next page.
pub async fn list_day(
    conn: &mut PgConnection,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    after: Option<(DateTime<Utc>, Uuid)>,
    limit: i64,
) -> Result<Vec<RunListRow>, sqlx::Error> {
    let (after_at, after_id) = match after {
        Some((at, id)) => (Some(at), Some(id)),
        None => (None, None),
    };
    sqlx::query_as(sqlx::AssertSqlSafe(list_day_sql()))
        .bind(from)
        .bind(to)
        .bind(after_at)
        .bind(after_id)
        .bind(limit + 1)
        .fetch_all(&mut *conn)
        .await
}

/// A step whose picture has expired.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ExpiredProof {
    /// The run.
    pub run_id: Uuid,
    /// The step's number.
    pub seq: i32,
    /// The picture to remove.
    pub proof_media_id: Uuid,
    /// When it expired (the order of the purge).
    pub proof_expires_at: DateTime<Utc>,
}

/// The production statement of [`expired_proofs`] (binds: now, after at, after run, after seq,
/// limit). Exposed so a speed proof can EXPLAIN this exact statement instead of a hand copied
/// one.
pub const EXPIRED_PROOFS_SQL: &str =
    "SELECT run_id, seq, proof_media_id, proof_expires_at FROM ss_browser_steps \
     WHERE proof_media_id IS NOT NULL AND proof_expires_at <= $1 \
       AND ($2::timestamptz IS NULL OR (proof_expires_at, run_id, seq) > ($2, $3, $4)) \
     ORDER BY proof_expires_at, run_id, seq LIMIT $5 FOR UPDATE SKIP LOCKED";

/// Up to `limit` steps whose picture expired at or before `now`, oldest expiry first, after the
/// (expires_at, run, seq) key `after`. Locks them (skipping rows another purge holds) until the
/// caller's transaction ends.
pub async fn expired_proofs(
    conn: &mut PgConnection,
    now: DateTime<Utc>,
    after: Option<(DateTime<Utc>, Uuid, i32)>,
    limit: i64,
) -> Result<Vec<ExpiredProof>, sqlx::Error> {
    let (a_at, a_run, a_seq) = match after {
        Some((at, run, seq)) => (Some(at), Some(run), Some(seq)),
        None => (None, None, None),
    };
    sqlx::query_as(EXPIRED_PROOFS_SQL)
        .bind(now)
        .bind(a_at)
        .bind(a_run)
        .bind(a_seq)
        .bind(limit)
        .fetch_all(&mut *conn)
        .await
}

/// Forget the pictures of these steps (their media is already gone). The step rows stay.
pub async fn clear_proofs(
    conn: &mut PgConnection,
    run_ids: &[Uuid],
    seqs: &[i32],
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_browser_steps s SET proof_media_id = NULL \
         FROM unnest($1::uuid[], $2::int[]) AS k(run_id, seq) \
         WHERE s.run_id = k.run_id AND s.seq = k.seq AND s.proof_media_id IS NOT NULL",
    )
    .bind(run_ids)
    .bind(seqs)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected())
}
