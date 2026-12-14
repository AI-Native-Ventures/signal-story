//! Phase 6 failures: what a failed job leads to, and the problems of an agent that has stopped
//! (P6-T23).
//!
//! * [`policy`]: [`on_job_failed`]. Retry twice (after 60 seconds, then 300), then, per the
//!   `failures.*` settings, raise a "Needs a person" item (ask kind `job_failed`) or skip, and write
//!   one `ss_alerts` row carrying the WhatsApp flag (`failures.alert_whatsapp`; delivery is the
//!   notices task of Phase 3's, in the app until then). Task 34 calls it from `jobs::fail`.
//! * [`problems`]: [`problems::sync`] turns a connection that needs attention, or a signed-out browser
//!   site, into a problem for each agent that uses it, and clears it when the cause is gone. Task 34
//!   registers it in the scheduler.
//! * [`api`]: `GET /api/ss/agents/problems` and `POST /api/ss/agents/problems/{id}/snooze`.
//!
//! The ask goes through [`AskPort`], which Task 34 binds to the thread and inbox of Phase 2; this
//! task owns no thread code. The tests bind a recording fake.

use async_trait::async_trait;
use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use axum::Router;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use buzz_db::ss_p6::test_effects as owners;

use crate::ss::activity::{self, Actor};
use crate::ss::settings::SettingError;

/// The routes.
pub mod api;
/// The retry rule and what the last failure does.
pub mod policy;
/// The problem list.
pub mod problems;

pub use policy::{decide, on_job_failed, retry_delay, FailedJob, Failure, JOB_FAILED_ALERT};

/// The activity actions this area writes.
pub const ACTIONS: [&str; 4] = [
    "agent.problem_cleared",
    "agent.problem_raised",
    "agent.problem_snoozed",
    "job.skipped",
];

/// The ask of kind `job_failed`: a job failed for good and a person should look at it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobFailedAsk {
    /// The job.
    pub job_id: Uuid,
    /// The agent that ran it.
    pub agent_slug: String,
    /// The job type.
    pub job_type: String,
    /// The business it is about.
    pub business_id: Option<Uuid>,
    /// Why it failed (a short code).
    pub code: String,
}

/// Where the "Needs a person" item of a failed job goes. Task 34 binds it to the thread port and
/// the inbox. The call runs in the failing transaction, so a failure here rolls the failure back and
/// it happens again: the item is never lost. An implementation must make one item for one job id.
#[async_trait]
pub trait AskPort: Send + Sync {
    /// Raise the ask for `ask.job_id`.
    async fn raise_job_failed(
        &self,
        conn: &mut PgConnection,
        ask: &JobFailedAsk,
    ) -> anyhow::Result<()>;
}

/// The port used until Task 34 binds the real one. It refuses, so a job that fails for good before
/// the binding exists fails loudly and is retried, never silently dropped.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoAsks;

#[async_trait]
impl AskPort for NoAsks {
    async fn raise_job_failed(
        &self,
        _conn: &mut PgConnection,
        _ask: &JobFailedAsk,
    ) -> anyhow::Result<()> {
        anyhow::bail!("no ask port is bound for failed jobs")
    }
}

/// Why a failure could not be applied.
#[derive(Debug, thiserror::Error)]
pub enum FailureError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// A setting could not be read.
    #[error("setting error: {0}")]
    Setting(#[from] SettingError),
    /// An activity line could not be written.
    #[error("activity error: {0}")]
    Activity(#[from] activity::ActivityError),
    /// The ask could not be raised.
    #[error("ask error: {0}")]
    Ask(anyhow::Error),
}

/// The actor of a line an agent's work wrote: the agent and its owner, or the system when the agent
/// has no row (a line must never be lost for that).
pub(crate) async fn agent_actor(conn: &mut PgConnection, slug: &str) -> Result<Actor, sqlx::Error> {
    Ok(match owners::agent_owner(&mut *conn, slug).await? {
        Some(owner) => Actor::agent(slug, owner),
        None => Actor::system(),
    })
}

/// The admin routes of this area.
pub fn routes(pool: PgPool) -> Router {
    Router::new()
        .route("/api/ss/agents/problems", get(api::get_problems))
        .route(
            "/api/ss/agents/problems/{id}/snooze",
            post(api::post_snooze),
        )
        .layer(DefaultBodyLimit::max(api::MAX_BODY_BYTES))
        .with_state(pool)
}
