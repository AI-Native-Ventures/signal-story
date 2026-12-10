//! The scheduled jobs of this phase: one list, one registration.
//!
//! Every module's `jobs()` is composed here by [`all`]. Phase 1's scheduler registers the lot with
//! one call, [`register`], and runs each job on its interval under an advisory lock
//! ([`run_locked`]), so two relay machines never run the same job at the same time and a job that
//! is slow on one machine is skipped, not doubled, on the other.
//!
//! A job reads time from the [`Clock`](buzz_core::ss::clock::Clock) held in the state, never from
//! the system, so the canary test clock moves it. A job must be safe to run twice in a row: it
//! finds its own work in the database (a unique open call per business, a unique run per month) and
//! does nothing when there is none.
//!
//! Cost shape of the lock: one `pg_try_advisory_lock` and one `pg_advisory_unlock` on one pooled
//! connection per run; nothing is scanned.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use super::EntrepreneurState;

/// Why a job run failed.
#[derive(Debug, thiserror::Error)]
pub enum JobError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// A port or another rule failed; the text says what.
    #[error("{0}")]
    Other(String),
}

/// The future a job run returns.
pub type JobFuture = Pin<Box<dyn Future<Output = Result<(), JobError>> + Send>>;

type JobFn = Arc<dyn Fn(EntrepreneurState) -> JobFuture + Send + Sync>;

/// One scheduled job.
#[derive(Clone)]
pub struct Job {
    /// A short stable name, for example `calls_sweep`. It names the advisory lock, so two jobs
    /// must never share one.
    pub name: &'static str,
    /// How often the scheduler runs it.
    pub every: Duration,
    run: JobFn,
}

impl Job {
    /// A job that runs `f` every `every`.
    pub fn new<F, Fut>(name: &'static str, every: Duration, f: F) -> Self
    where
        F: Fn(EntrepreneurState) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<(), JobError>> + Send + 'static,
    {
        Self {
            name,
            every,
            run: Arc::new(move |state| Box::pin(f(state))),
        }
    }

    /// Run the job once, with no lock (tests, and the scheduler through [`run_locked`]).
    pub async fn run(&self, state: &EntrepreneurState) -> Result<(), JobError> {
        (self.run)(state.clone()).await
    }
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job")
            .field("name", &self.name)
            .field("every", &self.every)
            .finish()
    }
}

/// Every job of this phase, composed from the modules.
pub fn all() -> Vec<Job> {
    let mut jobs = Vec::new();
    jobs.extend(super::auth::jobs());
    jobs.extend(super::apply::jobs());
    jobs.extend(super::invites::jobs());
    jobs.extend(super::joining::jobs());
    jobs.extend(super::content::jobs());
    jobs.extend(super::calls::jobs());
    jobs.extend(super::credits::jobs());
    jobs.extend(super::attribution::jobs());
    jobs.extend(super::chat::jobs());
    jobs.extend(super::clients::jobs());
    jobs.extend(super::support::jobs());
    jobs.extend(super::absence::jobs());
    jobs.extend(super::earnings::jobs());
    jobs.extend(super::facts_pg::jobs());
    jobs.extend(super::payouts::jobs());
    jobs.extend(super::bank::jobs());
    jobs.extend(super::admin_people::jobs());
    jobs.extend(super::admin_commission::jobs());
    jobs.extend(super::admin_support::jobs());
    jobs.extend(super::alerts::jobs());
    jobs.extend(super::agent_jobs::jobs());
    jobs
}

/// What the scheduler does with a job. Phase 1's scheduler implements this (or an adapter does).
pub trait Scheduler {
    /// Run `job` every `job.every`, through [`run_locked`].
    fn add(&mut self, job: Job);
}

/// The one registration: hand every job of this phase to the scheduler.
pub fn register(scheduler: &mut dyn Scheduler) {
    for job in all() {
        scheduler.add(job);
    }
}

/// What [`run_locked`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunOutcome {
    /// This machine held the lock and ran the job.
    Ran,
    /// Another machine (or another run) held the lock, so the job was skipped.
    SkippedLocked,
}

/// Run a job under its advisory lock. The lock is a session lock on one connection kept for the
/// run; it is released afterwards, and if it cannot be released that connection is closed, which
/// frees it.
pub async fn run_locked(state: &EntrepreneurState, job: &Job) -> Result<RunOutcome, JobError> {
    let mut conn = state.pool.acquire().await?;
    let key = format!("ss_job:{}", job.name);
    let got: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtextextended($1, 0))")
        .bind(&key)
        .fetch_one(&mut *conn)
        .await?;
    if !got {
        return Ok(RunOutcome::SkippedLocked);
    }
    // Run it on its own task so a panic in the job still reaches the unlock below.
    let outcome = match tokio::spawn((job.run)(state.clone())).await {
        Ok(result) => result,
        Err(e) => Err(JobError::Other(format!("job {} stopped: {e}", job.name))),
    };
    let released: Result<bool, sqlx::Error> =
        sqlx::query_scalar("SELECT pg_advisory_unlock(hashtextextended($1, 0))")
            .bind(&key)
            .fetch_one(&mut *conn)
            .await;
    if !matches!(released, Ok(true)) {
        // Do not hand a connection that may still hold the lock back to the pool.
        let raw = conn.detach();
        let _ = sqlx::Connection::close(raw).await;
    }
    outcome.map(|()| RunOutcome::Ran)
}
