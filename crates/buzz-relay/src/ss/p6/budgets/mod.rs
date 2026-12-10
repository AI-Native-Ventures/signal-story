//! Phase 6 budgets (daily job caps per agent and per client, and admit).
//!
//! Scaffold only: the routes are empty until the task that owns this directory fills them.
//! Nothing outside this directory needs to change when it does.

use axum::Router;
use sqlx::PgPool;

/// The admin routes of this area. Empty until its task lands.
pub fn routes(_pool: PgPool) -> Router {
    Router::new()
}
