//! The connection check scheduler: every 60 seconds one relay machine checks the connections that
//! have not been checked for `connections.check_interval_minutes`.
//!
//! Every machine runs [`Scheduler::run`]. A tick starts by taking the session advisory lock
//! `pg_try_advisory_lock(hashtext('ss_connection_checks'))` on a connection of its own: the
//! machine that gets it does the work, any other machine's tick returns at once with
//! `ran: false`. Two machines therefore never both count one outage as two failures or raise two
//! alerts.
//!
//! The lock lives on a pooled connection, so it is released three ways: explicitly at the end of
//! the tick; by dropping the guard (the connection is detached and closed, which ends the
//! session and frees the lock) if the tick is cancelled or panics; and by Postgres itself when the
//! machine dies and its connections drop.
//!
//! Cost shape: one `pg_try_advisory_lock` per machine per minute; when the lock is held, one
//! statement that reads the `ss_connections_check_due` partial index and claims at most
//! [`MAX_PER_TICK`] rows, then at most [`PARALLEL`] checks at a time, each followed by one short
//! transaction. With 15 rows in the table that is a handful of microseconds of database work per
//! tick plus the accounts' own response times.

use std::sync::Arc;
use std::time::Duration;

use futures_util::stream::{self, StreamExt};
use sqlx::pool::PoolConnection;
use sqlx::{PgPool, Postgres};
use tokio_util::sync::CancellationToken;

use super::{claim_due, run_claimed, ConnectionsState};

/// How often a machine looks for work.
pub const TICK: Duration = Duration::from_secs(60);
/// The most connections claimed in one tick (there are only 15 kinds).
pub const MAX_PER_TICK: i64 = 50;
/// How many checks run at the same time within one tick.
pub const PARALLEL: usize = 4;
/// The interval when the setting cannot be read.
const DEFAULT_INTERVAL_MINUTES: i64 = 15;

/// What one tick did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickReport {
    /// This machine held the lock and did the work. `false`: another machine had it.
    pub ran: bool,
    /// How many checks ran.
    pub checked: usize,
}

/// The session advisory lock, held on one pooled connection.
struct LeaderLock {
    conn: Option<PoolConnection<Postgres>>,
}

impl LeaderLock {
    /// Take the lock, or `None` when another session holds it.
    async fn try_acquire(pool: &PgPool) -> Result<Option<Self>, sqlx::Error> {
        let mut conn = pool.acquire().await?;
        let got: Result<bool, sqlx::Error> =
            sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtext('ss_connection_checks'))")
                .fetch_one(&mut *conn)
                .await;
        match got {
            Ok(true) => Ok(Some(Self { conn: Some(conn) })),
            Ok(false) => Ok(None),
            Err(e) => {
                // Whether the lock was taken is unknown: close the session rather than pool it.
                drop(conn.detach());
                Err(e)
            }
        }
    }

    /// Release the lock and give the connection back.
    async fn release(mut self) {
        let Some(mut conn) = self.conn.take() else {
            return;
        };
        let unlocked: Result<bool, sqlx::Error> =
            sqlx::query_scalar("SELECT pg_advisory_unlock(hashtext('ss_connection_checks'))")
                .fetch_one(&mut *conn)
                .await;
        if !matches!(unlocked, Ok(true)) {
            // The lock may still be held: closing the session frees it.
            drop(conn.detach());
        }
    }
}

impl Drop for LeaderLock {
    fn drop(&mut self) {
        // Only reached when `release` did not run (the tick was cancelled or panicked).
        if let Some(conn) = self.conn.take() {
            drop(conn.detach());
        }
    }
}

/// One relay machine's scheduler.
pub struct Scheduler {
    state: Arc<ConnectionsState>,
}

impl Scheduler {
    /// A scheduler over the shared connections state.
    pub fn new(state: Arc<ConnectionsState>) -> Self {
        Self { state }
    }

    /// The interval in force, in minutes.
    async fn interval_minutes(&self) -> i32 {
        let minutes = match super::super::settings::get(
            &self.state.pool,
            "connections.check_interval_minutes",
        )
        .await
        {
            Ok(value) => value.as_i64().unwrap_or(DEFAULT_INTERVAL_MINUTES),
            Err(e) => {
                tracing::warn!(error = %e, "could not read connections.check_interval_minutes");
                DEFAULT_INTERVAL_MINUTES
            }
        };
        minutes.clamp(5, 60) as i32
    }

    /// One tick: take the lock, run the checks that are due, release the lock.
    pub async fn tick(&self) -> Result<TickReport, sqlx::Error> {
        let Some(lock) = LeaderLock::try_acquire(&self.state.pool).await? else {
            return Ok(TickReport {
                ran: false,
                checked: 0,
            });
        };
        let checked = self.run_due().await;
        lock.release().await;
        checked.map(|checked| TickReport { ran: true, checked })
    }

    async fn run_due(&self) -> Result<usize, sqlx::Error> {
        let kinds = self.state.checks.kind_names();
        if kinds.is_empty() {
            return Ok(0);
        }
        let interval = self.interval_minutes().await;
        let claimed = claim_due(&self.state.pool, &kinds, interval, MAX_PER_TICK).await?;
        let state = &self.state;
        let results: Vec<bool> = stream::iter(claimed)
            .map(|claimed| async move {
                match run_claimed(state, &claimed).await {
                    Ok(ran) => ran.is_some(),
                    Err(e) => {
                        tracing::error!(
                            kind = claimed.kind.as_str(),
                            error = %e,
                            "could not store a connection check outcome"
                        );
                        false
                    }
                }
            })
            .buffer_unordered(PARALLEL)
            .collect()
            .await;
        Ok(results.into_iter().filter(|ran| *ran).count())
    }

    /// Tick every [`TICK`] until `cancel` fires. A failed tick is logged and the next one tries again.
    pub async fn run(self, cancel: CancellationToken) {
        let mut interval = tokio::time::interval(TICK);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => break,
                _ = interval.tick() => {
                    match self.tick().await {
                        Ok(report) if report.checked > 0 => {
                            tracing::info!(checked = report.checked, "connection checks ran");
                        }
                        Ok(_) => {}
                        Err(e) => tracing::error!(error = %e, "connection check tick failed"),
                    }
                }
            }
        }
    }
}
