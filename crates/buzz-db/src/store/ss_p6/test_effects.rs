//! What test mode suppressed (P6-T28): the table `ss_test_effects` and the `test_mode_at_claim`
//! stamp on `ss_agent_jobs` (migration 1509).
//!
//! Cost shape: one insert per suppressed effect (a few hundred a day); the stamp is a primary key
//! read or update of one job row. Nothing here scans.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

/// Record one suppressed effect and return its id.
pub async fn insert(
    conn: &mut PgConnection,
    at: DateTime<Utc>,
    agent_slug: &str,
    job_id: Option<Uuid>,
    kind: &str,
    summary: &str,
    details: &Value,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_test_effects (at, agent_slug, job_id, kind, summary, details) \
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(at)
    .bind(agent_slug)
    .bind(job_id)
    .bind(kind)
    .bind(summary)
    .bind(details)
    .fetch_one(&mut *conn)
    .await
}

/// The production statement of [`job_stamp`] (binds: the job id). Exposed so a speed proof can
/// EXPLAIN this exact statement instead of a hand copied one.
pub const JOB_STAMP_SQL: &str =
    "SELECT agent_slug, test_mode_at_claim FROM ss_agent_jobs WHERE id = $1";

/// A job's agent and its test mode stamp. `None` when there is no such job.
pub async fn job_stamp(
    conn: &mut PgConnection,
    job_id: Uuid,
) -> Result<Option<(String, bool)>, sqlx::Error> {
    sqlx::query_as(JOB_STAMP_SQL)
        .bind(job_id)
        .fetch_optional(&mut *conn)
        .await
}

/// Stamp a job: it was claimed with test mode `on`. The stamp only ever turns on, never off, so a
/// second claim (a retry) in a live moment cannot take the stamp off a job that began in test mode.
/// `None` when there is no such job, so a missing job is never reported as an unstamped one.
pub async fn stamp_claim(
    conn: &mut PgConnection,
    job_id: Uuid,
    on: bool,
) -> Result<Option<bool>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE ss_agent_jobs SET test_mode_at_claim = test_mode_at_claim OR $2 \
         WHERE id = $1 RETURNING test_mode_at_claim",
    )
    .bind(job_id)
    .bind(on)
    .fetch_optional(&mut *conn)
    .await
}

/// The owner admin of an agent, if the agent has a row (an activity line names the owner).
pub async fn agent_owner(
    conn: &mut PgConnection,
    agent_slug: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT owner_admin_id FROM ss_agents WHERE slug = $1")
        .bind(agent_slug)
        .fetch_optional(&mut *conn)
        .await
}
