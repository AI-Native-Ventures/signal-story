//! Signal Story's Mac job queue: the `ss_agent_jobs` and `ss_job_steps` tables.
//!
//! Every function takes a connection so the caller owns the transaction: a claim, its alert and
//! its activity line commit or roll back together. The rules (who may claim, the retry count, the
//! daily cap) live in `buzz_relay::ss::jobs`; this module is only statements.
//!
//! Cost shapes (launch is 100,000 jobs; checked at 10 times that, 1,000,000):
//! * [`insert`]: one probe of the unique `dedupe_key` index and one insert (a second statement
//!   reads the winner on a duplicate).
//! * [`candidates`]: one index probe per agent (7) of `ss_agent_jobs_queued_idx`, which holds only
//!   queued jobs, first row by `run_after`. Reads a handful of index entries however many jobs are
//!   done.
//! * [`count_started_since`]: a bounded range of `ss_agent_jobs_history_idx` (agent, newest
//!   first) that stops after `limit` hits.
//! * [`expired_leases`]: a range scan of `ss_agent_jobs_lease_idx`, which holds only claimed and
//!   running jobs.
//! * [`list_page`]: one keyset probe of `ss_agent_jobs_history_idx` per agent (7), each stopping
//!   at `limit + 1`, then a sort of at most `7 x (limit + 1)` rows.
//! * [`waiting_by_agent`]: a scan of the queued partial index only.
//! * Everything else is a primary key lookup or update.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

/// The columns every job read returns (the result is read on its own).
macro_rules! job_columns {
    () => {
        "id, agent_slug, job_type, inputs, status, attempts, run_after, \
         claimed_by_computer_id, claim_token_hash, claim_generation, lease_expires_at, \
         started_at, finished_at, error_code, business_id, campaign_id, created_at"
    };
}

/// One job as stored.
#[derive(Debug, Clone, FromRow)]
pub struct JobRow {
    /// The job's id.
    pub id: Uuid,
    /// The agent that runs it.
    pub agent_slug: String,
    /// The job type (`scout_find_prospects`, ...).
    pub job_type: String,
    /// The typed ids it works on.
    pub inputs: Value,
    /// `queued`, `claimed`, `running`, `done`, `failed` or `cancelled`.
    pub status: String,
    /// Runs that already failed.
    pub attempts: i32,
    /// The job may be claimed from this moment.
    pub run_after: DateTime<Utc>,
    /// The computer that holds it.
    pub claimed_by_computer_id: Option<Uuid>,
    /// The sha256 of the claim token's secret. Never sent anywhere.
    pub claim_token_hash: Option<Vec<u8>>,
    /// How many times it was claimed. The fence a stale token is refused by.
    pub claim_generation: i64,
    /// When the lease ends.
    pub lease_expires_at: Option<DateTime<Utc>>,
    /// When the current run was claimed.
    pub started_at: Option<DateTime<Utc>>,
    /// When it finished or failed for good.
    pub finished_at: Option<DateTime<Utc>>,
    /// Why the last run failed.
    pub error_code: Option<String>,
    /// The business it is about, when it is about one.
    pub business_id: Option<Uuid>,
    /// The campaign it belongs to, when it does.
    pub campaign_id: Option<Uuid>,
    /// When it was queued.
    pub created_at: DateTime<Utc>,
}

/// A job to queue.
#[derive(Debug, Clone)]
pub struct NewJob<'a> {
    /// The agent that will run it.
    pub agent_slug: &'a str,
    /// The job type.
    pub job_type: &'a str,
    /// The typed ids it works on (already validated).
    pub inputs: &'a Value,
    /// `rule` or `admin_approval`.
    pub origin_kind: &'a str,
    /// Which rule, or which admin and approval.
    pub origin_ref: &'a str,
    /// Queues the same work once.
    pub dedupe_key: &'a str,
    /// It may be claimed from this moment.
    pub run_after: DateTime<Utc>,
    /// The business it is about.
    pub business_id: Option<Uuid>,
    /// The campaign it belongs to.
    pub campaign_id: Option<Uuid>,
}

/// Queue a job. A second job with the same `dedupe_key` queues nothing and returns the first
/// one's id (`false` in the second field).
pub async fn insert(
    conn: &mut PgConnection,
    job: &NewJob<'_>,
) -> Result<(Uuid, bool), sqlx::Error> {
    let created: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO ss_agent_jobs \
             (agent_slug, job_type, inputs, origin_kind, origin_ref, dedupe_key, run_after, \
              business_id, campaign_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) \
         ON CONFLICT (dedupe_key) DO NOTHING \
         RETURNING id",
    )
    .bind(job.agent_slug)
    .bind(job.job_type)
    .bind(job.inputs)
    .bind(job.origin_kind)
    .bind(job.origin_ref)
    .bind(job.dedupe_key)
    .bind(job.run_after)
    .bind(job.business_id)
    .bind(job.campaign_id)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(id) = created {
        return Ok((id, true));
    }
    // A second statement has a fresh snapshot, so it sees the winner even when that commit landed
    // while the insert waited on the unique index.
    let existing: Uuid = sqlx::query_scalar("SELECT id FROM ss_agent_jobs WHERE dedupe_key = $1")
        .bind(job.dedupe_key)
        .fetch_one(&mut *conn)
        .await?;
    Ok((existing, false))
}

/// One agent as the queue sees it.
#[derive(Debug, Clone, FromRow)]
pub struct AgentRow {
    /// The slug.
    pub slug: String,
    /// The admin who owns the agent (the actor of its activity lines).
    pub owner_admin_id: uuid::Uuid,
    /// The computer that runs it.
    pub home_computer_id: Option<Uuid>,
    /// Jobs it may start in one Johannesburg day.
    pub daily_job_cap: i32,
}

/// The agents (at most seven rows).
pub async fn agents(conn: &mut PgConnection) -> Result<Vec<AgentRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT slug, owner_admin_id, home_computer_id, daily_job_cap FROM ss_agents ORDER BY slug",
    )
    .fetch_all(&mut *conn)
    .await
}

/// The device key a computer belongs to, or `None` when there is no such computer.
pub async fn computer_device(
    conn: &mut PgConnection,
    computer_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT device_pubkey FROM ss_computers WHERE id = $1")
        .bind(computer_id)
        .fetch_optional(&mut *conn)
        .await
}

/// Serialize the claims of one computer until the transaction ends. Two claims from one computer
/// (a double poll) run one after the other, so the daily cap is counted exactly.
pub async fn lock_claims(conn: &mut PgConnection, computer_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('ss_job_claim:' || $1::text, 0))")
        .bind(computer_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// The claim statement: for each agent in `$1`, its oldest queued job that may run at `$2`,
/// locked (`FOR UPDATE SKIP LOCKED`, so a job another transaction holds is skipped), oldest first
/// across agents.
pub const CANDIDATES_SQL: &str = concat!(
    "SELECT j.* FROM unnest($1::text[]) AS a(slug) \
     CROSS JOIN LATERAL ( \
         SELECT ",
    job_columns!(),
    " FROM ss_agent_jobs \
         WHERE agent_slug = a.slug AND status = 'queued' AND run_after <= $2 \
         ORDER BY run_after LIMIT 1 FOR UPDATE SKIP LOCKED \
     ) j ORDER BY j.run_after, j.id"
);

/// For each agent in `agents`, its oldest queued job that may run at `now`, locked (`FOR UPDATE
/// SKIP LOCKED`, so a job another transaction holds is skipped). Oldest first across agents.
pub async fn candidates(
    conn: &mut PgConnection,
    agents: &[String],
    now: DateTime<Utc>,
) -> Result<Vec<JobRow>, sqlx::Error> {
    sqlx::query_as(CANDIDATES_SQL)
        .bind(agents)
        .bind(now)
        .fetch_all(&mut *conn)
        .await
}

/// The daily cap count: `$1` agent, `$2` start of the day, `$3` start of the next day, `$4` the most
/// to count. Counts the jobs started inside the day whenever they were made (a range of
/// `ss_agent_jobs_started_idx`, newest start first, stopped at `$4`).
pub const COUNT_STARTED_SQL: &str = "SELECT count(*) FROM ( \
         SELECT 1 FROM ss_agent_jobs \
         WHERE agent_slug = $1 AND started_at >= $2 AND started_at < $3 \
         ORDER BY started_at DESC \
         LIMIT $4 \
     ) t";

/// How many jobs of `agent` were started in `[day_start, day_end)`, counting at most `limit`.
pub async fn count_started_between(
    conn: &mut PgConnection,
    agent: &str,
    day_start: DateTime<Utc>,
    day_end: DateTime<Utc>,
    limit: i64,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(COUNT_STARTED_SQL)
        .bind(agent)
        .bind(day_start)
        .bind(day_end)
        .bind(limit)
        .fetch_one(&mut *conn)
        .await
}

/// Claim a queued job: hand it to `computer_id` with a new token hash and the next generation.
/// Returns the new generation, or `None` when the job is no longer queued.
pub async fn mark_claimed(
    conn: &mut PgConnection,
    job_id: Uuid,
    computer_id: Uuid,
    token_hash: &[u8],
    lease_expires_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE ss_agent_jobs \
         SET status = 'claimed', claimed_by_computer_id = $2, claim_token_hash = $3, \
             claim_generation = claim_generation + 1, lease_expires_at = $4, started_at = $5, \
             finished_at = NULL, error_code = NULL \
         WHERE id = $1 AND status = 'queued' \
         RETURNING claim_generation",
    )
    .bind(job_id)
    .bind(computer_id)
    .bind(token_hash)
    .bind(lease_expires_at)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await
}

/// One job by id, no lock.
pub async fn get(conn: &mut PgConnection, job_id: Uuid) -> Result<Option<JobRow>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT ",
        job_columns!(),
        " FROM ss_agent_jobs WHERE id = $1"
    ))
    .bind(job_id)
    .fetch_optional(&mut *conn)
    .await
}

/// One job by id, locked until the transaction ends (waits for a holder).
pub async fn get_for_update(
    conn: &mut PgConnection,
    job_id: Uuid,
) -> Result<Option<JobRow>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT ",
        job_columns!(),
        " FROM ss_agent_jobs WHERE id = $1 FOR UPDATE"
    ))
    .bind(job_id)
    .fetch_optional(&mut *conn)
    .await
}

/// A heartbeat: the lease moves to `lease_expires_at`, and a claimed job is now running.
pub async fn renew(
    conn: &mut PgConnection,
    job_id: Uuid,
    lease_expires_at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_agent_jobs \
         SET lease_expires_at = $2, status = CASE WHEN status = 'claimed' THEN 'running' ELSE status END \
         WHERE id = $1 AND status IN ('claimed', 'running')",
    )
    .bind(job_id)
    .bind(lease_expires_at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Append one step to a job's trail and return its sequence number. The caller holds the job's
/// row lock, so two steps never take the same number.
pub async fn insert_step(
    conn: &mut PgConnection,
    job_id: Uuid,
    label: &str,
    detail: Option<&str>,
    cost_cents: i64,
    started_at: DateTime<Utc>,
    ended_at: Option<DateTime<Utc>>,
) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_job_steps (job_id, seq, label, detail, cost_cents, started_at, ended_at) \
         SELECT $1, coalesce(max(seq), 0) + 1, $2, $3, $4, $5, $6 \
         FROM ss_job_steps WHERE job_id = $1 \
         RETURNING seq",
    )
    .bind(job_id)
    .bind(label)
    .bind(detail)
    .bind(cost_cents)
    .bind(started_at)
    .bind(ended_at)
    .fetch_one(&mut *conn)
    .await
}

/// How many steps a job has (a primary key range).
pub async fn step_count(conn: &mut PgConnection, job_id: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM ss_job_steps WHERE job_id = $1")
        .bind(job_id)
        .fetch_one(&mut *conn)
        .await
}

/// The job is done: store the result.
pub async fn mark_done(
    conn: &mut PgConnection,
    job_id: Uuid,
    result: &Value,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_agent_jobs \
         SET status = 'done', result = $2, finished_at = $3, lease_expires_at = NULL, error_code = NULL \
         WHERE id = $1",
    )
    .bind(job_id)
    .bind(result)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// A run failed and the job gets another: back to queued, to run again from `run_after`.
pub async fn mark_requeued(
    conn: &mut PgConnection,
    job_id: Uuid,
    attempts: i32,
    run_after: DateTime<Utc>,
    error_code: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_agent_jobs \
         SET status = 'queued', attempts = $2, run_after = $3, lease_expires_at = NULL, \
             error_code = $4 \
         WHERE id = $1",
    )
    .bind(job_id)
    .bind(attempts)
    .bind(run_after)
    .bind(error_code)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The third run failed: the job is failed for good.
pub async fn mark_failed(
    conn: &mut PgConnection,
    job_id: Uuid,
    attempts: i32,
    error_code: &str,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_agent_jobs \
         SET status = 'failed', attempts = $2, error_code = $3, finished_at = $4, \
             lease_expires_at = NULL \
         WHERE id = $1",
    )
    .bind(job_id)
    .bind(attempts)
    .bind(error_code)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The lease sweep: `$1` now, `$2` the most to take.
pub const EXPIRED_LEASES_SQL: &str = concat!(
    "SELECT ",
    job_columns!(),
    " FROM ss_agent_jobs \
     WHERE status IN ('claimed', 'running') AND lease_expires_at < $1 \
     ORDER BY lease_expires_at LIMIT $2 FOR UPDATE SKIP LOCKED"
);

/// Claimed and running jobs whose lease ended before `now`, oldest lease first, locked (`SKIP
/// LOCKED`: another relay machine's sweep never waits for this one).
pub async fn expired_leases(
    conn: &mut PgConnection,
    now: DateTime<Utc>,
    limit: i64,
) -> Result<Vec<JobRow>, sqlx::Error> {
    sqlx::query_as(EXPIRED_LEASES_SQL)
        .bind(now)
        .bind(limit)
        .fetch_all(&mut *conn)
        .await
}

/// The first page of the list: `$1` agents, `$2` status or null, `$3` the most to read per agent
/// (and in all).
pub const LIST_FIRST_SQL: &str = concat!(
    "SELECT j.* FROM unnest($1::text[]) AS a(slug) \
     CROSS JOIN LATERAL ( \
         SELECT ",
    job_columns!(),
    " FROM ss_agent_jobs \
         WHERE agent_slug = a.slug AND ($2::text IS NULL OR status = $2) \
         ORDER BY created_at DESC, id DESC LIMIT $3 \
     ) j ORDER BY j.created_at DESC, j.id DESC LIMIT $3"
);

/// A later page: as [`LIST_FIRST_SQL`], after the keyset cursor `($4, $5)`. The row comparison is
/// an index condition, so a deep page costs what the first does.
pub const LIST_AFTER_SQL: &str = concat!(
    "SELECT j.* FROM unnest($1::text[]) AS a(slug) \
     CROSS JOIN LATERAL ( \
         SELECT ",
    job_columns!(),
    " FROM ss_agent_jobs \
         WHERE agent_slug = a.slug AND ($2::text IS NULL OR status = $2) \
           AND (created_at, id) < ($4, $5) \
         ORDER BY created_at DESC, id DESC LIMIT $3 \
     ) j ORDER BY j.created_at DESC, j.id DESC LIMIT $3"
);

/// The first page of the list for a status other than `done` (`$2`, never null): as
/// [`LIST_FIRST_SQL`], with `status <> 'done'` named so the planner reads `ss_agent_jobs_open_idx`,
/// which holds only the jobs that are not done. A rare status is then a bounded range, not a walk
/// through the agent's whole history.
pub const LIST_OPEN_FIRST_SQL: &str = concat!(
    "SELECT j.* FROM unnest($1::text[]) AS a(slug) \
     CROSS JOIN LATERAL ( \
         SELECT ",
    job_columns!(),
    " FROM ss_agent_jobs \
         WHERE agent_slug = a.slug AND status <> 'done' AND status = $2 \
         ORDER BY created_at DESC, id DESC LIMIT $3 \
     ) j ORDER BY j.created_at DESC, j.id DESC LIMIT $3"
);

/// A later page of [`LIST_OPEN_FIRST_SQL`], after the keyset cursor `($4, $5)`.
pub const LIST_OPEN_AFTER_SQL: &str = concat!(
    "SELECT j.* FROM unnest($1::text[]) AS a(slug) \
     CROSS JOIN LATERAL ( \
         SELECT ",
    job_columns!(),
    " FROM ss_agent_jobs \
         WHERE agent_slug = a.slug AND status <> 'done' AND status = $2 \
           AND (created_at, id) < ($4, $5) \
         ORDER BY created_at DESC, id DESC LIMIT $3 \
     ) j ORDER BY j.created_at DESC, j.id DESC LIMIT $3"
);

/// One page of jobs, newest first, for the given agents and an optional status, after an
/// optional cursor. Returns at most `limit` rows (ask for one more than a page to know whether
/// there is a next one). Any status but `done` goes through the not-done index.
pub async fn list_page(
    conn: &mut PgConnection,
    agents: &[String],
    status: Option<&str>,
    after: Option<(DateTime<Utc>, Uuid)>,
    limit: i64,
) -> Result<Vec<JobRow>, sqlx::Error> {
    let open = status.is_some_and(|s| s != "done");
    match (after, open) {
        (None, false) => {
            sqlx::query_as(LIST_FIRST_SQL)
                .bind(agents)
                .bind(status)
                .bind(limit)
                .fetch_all(&mut *conn)
                .await
        }
        (None, true) => {
            sqlx::query_as(LIST_OPEN_FIRST_SQL)
                .bind(agents)
                .bind(status)
                .bind(limit)
                .fetch_all(&mut *conn)
                .await
        }
        (Some((at, id)), false) => {
            sqlx::query_as(LIST_AFTER_SQL)
                .bind(agents)
                .bind(status)
                .bind(limit)
                .bind(at)
                .bind(id)
                .fetch_all(&mut *conn)
                .await
        }
        (Some((at, id)), true) => {
            sqlx::query_as(LIST_OPEN_AFTER_SQL)
                .bind(agents)
                .bind(status)
                .bind(limit)
                .bind(at)
                .bind(id)
                .fetch_all(&mut *conn)
                .await
        }
    }
}

/// The count of waiting jobs: `$1` agents.
pub const WAITING_SQL: &str = "SELECT agent_slug, count(*) FROM ss_agent_jobs \
     WHERE status = 'queued' AND agent_slug = ANY($1) \
     GROUP BY agent_slug ORDER BY agent_slug";

/// How many jobs wait in the queue for each of `agents` (queued, due or not).
pub async fn waiting_by_agent(
    conn: &mut PgConnection,
    agents: &[String],
) -> Result<Vec<(String, i64)>, sqlx::Error> {
    sqlx::query_as(WAITING_SQL)
        .bind(agents)
        .fetch_all(&mut *conn)
        .await
}

/// Raise an alert unless one with the same kind and target is already open. `true` when this call
/// raised it (the partial unique index `ss_alerts_one_open` decides, so two machines raise one).
pub async fn raise_alert_once(
    conn: &mut PgConnection,
    kind: &str,
    target: &str,
    detail: &Value,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let raised: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO ss_alerts (kind, target, detail, created_at) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (kind, target) WHERE cleared_at IS NULL DO NOTHING \
         RETURNING id",
    )
    .bind(kind)
    .bind(target)
    .bind(detail)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(raised.is_some())
}

/// Clear the open alert of this kind and target, if any (one probe of `ss_alerts_one_open`).
pub async fn clear_alert(
    conn: &mut PgConnection,
    kind: &str,
    target: &str,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_alerts SET cleared_at = $3 \
         WHERE kind = $1 AND target = $2 AND cleared_at IS NULL",
    )
    .bind(kind)
    .bind(target)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Clear every open alert of `kind` raised before `before` (a pause from an earlier day). Reads the
/// open alerts only, through `ss_alerts_one_open`.
pub async fn clear_alerts_before(
    conn: &mut PgConnection,
    kind: &str,
    before: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_alerts SET cleared_at = $3 \
         WHERE kind = $1 AND cleared_at IS NULL AND created_at < $2",
    )
    .bind(kind)
    .bind(before)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected())
}
