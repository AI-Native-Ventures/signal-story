//! The Pipeline board: its data, and every move of a card.
//!
//! * `GET /api/ss/pipeline?period=30d&campaign=&entrepreneur=`: seven columns (count, move-on
//!   percent, stuck count and the five newest cards), where they stop, what is stuck and the
//!   By campaign figures. Needs `SeeHomePipelineNeeds`. See [`board`].
//! * `GET /api/ss/pipeline/columns/{stage}?cursor=&limit=`: one column, newest entry first, a page
//!   at a time. Needs `SeeHomePipelineNeeds`.
//! * `POST /api/ss/pipeline/move { businessId, to, expectedFrom }`: move a card by hand. Needs
//!   `ApproveDailyList`. See [`hand`].
//! * `POST /api/ss/leads/{id}/lost { reason }`: mark a lead lost. Needs `ApproveDailyList`.
//!
//! In Rust: [`moves::move_in_tx`] is the one place a card changes stage, and
//! [`moves::on_enter`] registers what runs in the same transaction when a card enters a stage.
//! The jobs are in four files: `moves` (the move core and hooks), `board` (the board read),
//! `by_campaign` (the By campaign table) and `hand` (the two hand routes).

mod board;
mod by_campaign;
mod hand;
pub mod moves;

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::routing::{get, post};
use axum::Router;
use sqlx::PgPool;

use buzz_core::ss::clock::Clock;

pub use board::percent;
pub use moves::{
    global_hooks, move_in_tx, move_with, on_enter, Evidence, EvidenceKind, Hook, HookError, Hooks,
    Move, MoveActor, MoveError, MoveOptions, StageEvent,
};

/// What the pipeline routes hold.
#[derive(Clone)]
pub struct PipelineState {
    /// The restricted `ss_app` pool.
    pub pool: PgPool,
    /// Where "now" comes from (the system clock, or the test clock on dev and canary).
    pub clock: Arc<dyn Clock>,
    /// The hooks a hand move runs.
    pub hooks: Hooks,
}

/// The largest request body a pipeline route reads.
const MAX_BODY_BYTES: usize = 8 * 1024;

/// The pipeline routes. Every one needs a [`CurrentAdmin`] from the sign-in layer. A hand move
/// runs the hooks registered with [`on_enter`].
pub fn routes(pool: PgPool, clock: Arc<dyn Clock>) -> Router {
    routes_with_hooks(pool, clock, global_hooks().clone())
}

/// [`routes`] with the hooks given (a test passes its own set).
pub fn routes_with_hooks(pool: PgPool, clock: Arc<dyn Clock>, hooks: Hooks) -> Router {
    Router::new()
        .route("/api/ss/pipeline", get(board::board))
        .route("/api/ss/pipeline/columns/{stage}", get(board::column))
        .route("/api/ss/pipeline/move", post(hand::move_card))
        .route("/api/ss/leads/{id}/lost", post(hand::mark_lost))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(PipelineState { pool, clock, hooks })
}
