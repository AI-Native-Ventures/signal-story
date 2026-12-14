//! The purge: pictures of browser steps are removed when they expire, the steps and the links stay.
//!
//! [`run`] is what the scheduler calls (Task 34 registers it; one run is safe on every relay machine
//! at once, a second one finds the advisory lock taken and does nothing). It works in batches of 500
//! steps whose `proof_expires_at` has passed, oldest first, by the partial index
//! `ss_browser_steps_proof_idx`:
//!
//! 1. lock the batch (`FOR UPDATE SKIP LOCKED`),
//! 2. delete each picture through [`ProofMedia`],
//! 3. set `proof_media_id` to NULL only for the pictures that really were deleted,
//! 4. commit.
//!
//! A picture that could not be deleted keeps its id and is tried again at the next run (rule 1: the
//! record the retry depends on is never dropped before the retry has succeeded); the run then
//! reports an error after it has finished everything else. A crash after the pictures are deleted
//! and before the commit only means the next run deletes them again, which is why
//! [`ProofMedia::delete`] must treat "already gone" as success.
//!
//! Cost shape: a batch is one index range of 500 entries, 500 deletes through the media store and one
//! update by (run, seq) keys. Measured in `browser_runs_postgres_tests`.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use buzz_db::ss_p6::browser_runs as store;

/// Steps handled in one batch.
pub const BATCH: i64 = 500;
/// Batches one run does at most (a backlog of more waits for the next tick).
pub const MAX_BATCHES: u32 = 20;

/// The advisory lock that keeps two machines from purging at once.
const LOCK_KEY: &str = "ss_browser_proof_purge";

/// Where the pictures live. Task 34 binds the media store; the tests bind a fake.
#[async_trait]
pub trait ProofMedia: Send + Sync {
    /// Delete one picture. A picture that is already gone is success.
    async fn delete(&self, media_id: Uuid) -> anyhow::Result<()>;
}

/// What a purge did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PurgeReport {
    /// Pictures deleted and forgotten.
    pub purged: u64,
    /// The advisory lock was held by another run: nothing was done.
    pub skipped: bool,
}

/// Why a purge did not finish everything.
#[derive(Debug, thiserror::Error)]
pub enum PurgeError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// Some pictures could not be deleted. They keep their ids and are tried again.
    #[error("{failed} pictures could not be deleted ({purged} were)")]
    Media {
        /// Pictures that stay for the next run.
        failed: u64,
        /// Pictures deleted by this run.
        purged: u64,
        /// The first failure.
        first: String,
    },
}

/// Remove the pictures that expired at or before `now`.
pub async fn run(
    pool: &PgPool,
    now: DateTime<Utc>,
    media: &dyn ProofMedia,
) -> Result<PurgeReport, PurgeError> {
    let mut report = PurgeReport::default();
    let mut failed = 0_u64;
    let mut first_error: Option<String> = None;
    let mut after = None;
    for _ in 0..MAX_BATCHES {
        let mut tx = pool.begin().await?;
        let locked: bool =
            sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(LOCK_KEY)
                .fetch_one(&mut *tx)
                .await?;
        if !locked {
            report.skipped = report.purged == 0 && failed == 0;
            break;
        }
        let batch = store::expired_proofs(&mut tx, now, after, BATCH).await?;
        if batch.is_empty() {
            break;
        }
        let mut done_runs = Vec::with_capacity(batch.len());
        let mut done_seqs = Vec::with_capacity(batch.len());
        for step in &batch {
            match media.delete(step.proof_media_id).await {
                Ok(()) => {
                    done_runs.push(step.run_id);
                    done_seqs.push(step.seq);
                }
                Err(e) => {
                    failed += 1;
                    first_error.get_or_insert_with(|| e.to_string());
                }
            }
        }
        if let Some(last) = batch.last() {
            after = Some((last.proof_expires_at, last.run_id, last.seq));
        }
        let cleared = store::clear_proofs(&mut tx, &done_runs, &done_seqs).await?;
        tx.commit().await?;
        report.purged += cleared;
        if i64::try_from(batch.len()).unwrap_or(i64::MAX) < BATCH {
            break;
        }
    }
    match first_error {
        Some(first) => Err(PurgeError::Media {
            failed,
            purged: report.purged,
            first,
        }),
        None => Ok(report),
    }
}
