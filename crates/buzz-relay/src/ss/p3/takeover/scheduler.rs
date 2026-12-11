//! The takeover tick: every 60 seconds each relay machine runs [`tick`], and only the one that
//! gets the advisory lock does the work.
//!
//! One tick is, in order:
//!
//! 1. ONE statement that takes `pg_try_advisory_xact_lock(hashtext('ss_takeover'))` on its own
//!    ([`placement::LOCK_SQL`]). The transaction-scoped form is used, so a crashed machine cannot
//!    keep the lock: the commit or rollback releases it. Another holder: [`Outcome::Skipped`].
//! 2. ONE statement that reads the settings, the seven placements, the handful of computers that
//!    matter and the open `takeover_blocked` alert ([`placement::lock_and_read`]). It is a second
//!    statement on purpose: under READ COMMITTED its snapshot is taken after the lock was won, so
//!    it always sees every placement the previous holder committed.
//! 3. The pure [`decide_takeover`] on that snapshot and the clock's time.
//! 4. Only when something changed: ONE statement that writes the placements and clears the alert
//!    ([`placement::write_move`]) or raises it ([`placement::raise_blocked`]), then, for a move
//!    between computers, the activity line (`agents.took_over` or `agents.gave_back`), all in the
//!    same transaction. The activity writer is the shared Phase 1 one (three statements).
//!
//! Measured totals (logged statements, the commit included, the activity writer included): a quiet
//! tick is 3, a tick that moves is 7, a tick that raises the alert is 4 (see
//! `tick_statement_totals`). Two ticks make one change: a second machine that ticks while the
//! first is inside its transaction does not get the lock and returns [`Outcome::Skipped`]; one
//! that ticks after the commit reads the new placements and decides nothing. The primary key
//! `(agent, generation)` is the last line of defence and turns a lost race into [`TickError::Raced`]
//! with nothing written.
//!
//! Time comes from the [`Clock`] port, never `Utc::now()`.

use std::sync::Arc;
use std::time::Duration as StdDuration;

use serde_json::json;
use sqlx::PgPool;

use buzz_core::ss::clock::{Clock, SystemClock};

use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::p3::Worker;

use super::decide::{self, Change, Reason, Rules};
use super::placement;

/// How often each relay machine ticks.
pub const EVERY: StdDuration = StdDuration::from_secs(60);

/// What one tick did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Another relay machine held the lock: this one did nothing.
    Skipped,
    /// Nothing to change.
    Idle,
    /// The agents moved.
    Moved {
        /// Why.
        reason: Reason,
        /// How many agents moved.
        agents: usize,
    },
    /// A takeover is due and nobody is ready.
    Blocked {
        /// Whether this tick raised the alert (false: it was already open).
        raised: bool,
    },
}

/// Why a tick failed.
#[derive(Debug, thiserror::Error)]
pub enum TickError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// The activity line could not be written.
    #[error("activity error: {0}")]
    Activity(#[from] activity::ActivityError),
    /// Another machine wrote the same generation first; nothing was kept.
    #[error("the placements changed under this tick")]
    Raced,
}

/// Run one tick at the time `clock` says.
pub async fn tick(pool: &PgPool, clock: &dyn Clock) -> Result<Outcome, TickError> {
    let now = clock.now();
    let mut tx = pool.begin().await?;
    let ai_fresh = chrono::Duration::minutes(decide::AI_FRESH_MINUTES);
    let Some(snapshot) = placement::lock_and_read(&mut tx, now, ai_fresh).await? else {
        return Ok(Outcome::Skipped);
    };
    let s = snapshot.settings;
    let rules = Rules::from_settings(
        s.takeover_minutes,
        s.giveback_minutes,
        s.min_dwell_minutes,
        s.heartbeat_seconds,
    );
    let change = decide::decide_takeover(&snapshot.state, now, &rules);

    let outcome = match change {
        None => {
            if snapshot.blocked_open {
                // The cause went away (the silent computer is back, or nothing is placed): the
                // alert is cleared.
                placement::clear_blocked(&mut tx, now).await?;
            }
            Outcome::Idle
        }
        Some(Change::Blocked { placed }) => {
            let raised = !snapshot.blocked_open;
            if raised {
                placement::raise_blocked(
                    &mut tx,
                    placed,
                    json!({ "placed": placed, "reason": "no_ready_standby" }),
                )
                .await?;
            }
            Outcome::Blocked { raised }
        }
        Some(Change::Move(change)) => {
            let inserted = placement::write_move(&mut tx, &change, now, s.lease()).await?;
            if inserted != change.agents.len() {
                return Err(TickError::Raced);
            }
            let agents: Vec<&str> = change.agents.iter().map(|(a, _)| a.as_str()).collect();
            let generations: Vec<i64> = change.agents.iter().map(|(_, g)| *g).collect();
            // A catch-up (an agent switched back on joins the others, `from == to`) moved no
            // agent between computers, so it is not a takeover or a give-back and writes no
            // activity line.
            if change.from != change.to {
                activity::record(
                    &mut tx,
                    Entry {
                        actor: Actor::system(),
                        action: change.reason.action(),
                        target: Target::new("computer", change.to),
                        details: json!({
                            "from": change.from,
                            "to": change.to,
                            "reason": change.reason.as_str(),
                            "agents": agents,
                            "generations": generations,
                        }),
                    },
                )
                .await?;
            }
            Outcome::Moved {
                reason: change.reason,
                agents: change.agents.len(),
            }
        }
    };
    tx.commit().await?;
    Ok(outcome)
}

/// The Phase 3 worker: one tick every minute on the real clock. Registered in `p3::workers`.
pub fn worker() -> Worker {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock);
    Worker {
        name: "takeover.tick",
        every: EVERY,
        tick: Arc::new(move |pool| {
            let clock = Arc::clone(&clock);
            Box::pin(async move {
                match tick(&pool, clock.as_ref()).await {
                    Ok(Outcome::Moved { reason, agents }) => {
                        tracing::warn!(
                            reason = reason.as_str(),
                            agents,
                            "the agents moved to another computer"
                        );
                        Ok(())
                    }
                    Ok(Outcome::Blocked { raised: true }) => {
                        tracing::warn!("a takeover is due and no computer is ready");
                        Ok(())
                    }
                    Ok(_) => Ok(()),
                    Err(error) => Err(error.to_string()),
                }
            })
        }),
    }
}
