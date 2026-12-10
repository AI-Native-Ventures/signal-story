//! What the rest of the relay uses from takeover: the heartbeat extension and the generation fence.
//!
//! * [`on_heartbeat`] is the hook the Phase 1 heartbeat route calls inside its transaction. It
//!   notes that the computer is online (for the give-back rule) and returns this computer's
//!   placements, `[{ agent, run, generation, leaseUntil }]`, for the reply. Another computer's
//!   placements are never in it. `leaseUntil` is now plus `computers.lease_beats` beats of
//!   `computers.heartbeat_seconds`.
//! * [`check_fence`] is the fence READ. A claim or a result names the computer and the generation
//!   it was given; the check is refused with `409 stale_generation` unless that computer is the
//!   agent's placed one AND the generation is the agent's current one. It is a plain read of the
//!   placement, nothing more: it holds no lock, so a move can commit right after it answers.
//!   The atomic check belongs WITH the claim, in P3-T34: the claim statement itself must test the
//!   placement (for example the claim `UPDATE` joins the agent's current placement row and
//!   requires the computer and generation to match), or take a lock that serialises it against the
//!   move. Calling this function and then running a separate claim statement leaves that gap. The
//!   authenticated device's computer, never a body field, is the computer to pass.
//!
//! Cost shape: the hook is one primary key upsert and one pass of seven placement probes. The
//! fence is [`placement::home_for`]: one statement.

use axum::http::StatusCode;
use serde_json::Value;
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

use crate::ss::permission::ApiError;

use super::placement;

/// The 409 a stale claim or result gets.
pub fn stale_generation() -> ApiError {
    ApiError {
        status: StatusCode::CONFLICT,
        code: "stale_generation",
        message: "This computer no longer runs this agent.",
    }
}

/// Why the fence refused.
#[derive(Debug)]
pub enum FenceError {
    /// The computer is not the placed one, or its generation is not the current one.
    Stale,
    /// The agent has no home, so nothing is placed.
    NotPlaced,
    /// The database failed.
    Database(sqlx::Error),
}

impl From<sqlx::Error> for FenceError {
    fn from(error: sqlx::Error) -> Self {
        FenceError::Database(error)
    }
}

impl From<FenceError> for ApiError {
    fn from(error: FenceError) -> Self {
        match error {
            FenceError::Stale => stale_generation(),
            FenceError::NotPlaced => ApiError {
                status: StatusCode::CONFLICT,
                code: "agent_not_placed",
                message: "The agents have no home computer yet.",
            },
            FenceError::Database(e) => ApiError::from(e),
        }
    }
}

/// Let `computer` through only when it is where `agent` is placed, at `generation`, as of this
/// read. It is not atomic with whatever the caller does next (see the module docs).
pub async fn check_fence<'e>(
    executor: impl PgExecutor<'e>,
    agent: &str,
    computer: Uuid,
    generation: i64,
) -> Result<(), FenceError> {
    match placement::home_for(executor, agent).await? {
        None => Err(FenceError::NotPlaced),
        Some((placed, current)) if placed == computer && current == generation => Ok(()),
        Some(_) => Err(FenceError::Stale),
    }
}

/// The heartbeat hook: note the computer is online and list its placements. Runs in the
/// heartbeat's transaction, after the heartbeat itself is written.
pub async fn on_heartbeat(
    conn: &mut PgConnection,
    computer: Uuid,
    heartbeat_seconds: i64,
) -> Result<Vec<Value>, sqlx::Error> {
    placement::note_presence(conn, computer, heartbeat_seconds).await?;
    placement::reply_for(conn, computer, heartbeat_seconds).await
}
