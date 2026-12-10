//! Phase 6 stand-in (rules that act for an absent admin).
//!
//! Scaffold only: the routes are empty until the task that owns this directory fills them.
//! Nothing outside this directory needs to change when it does.

use axum::Router;
use sqlx::PgPool;

/// The admin routes of this area. Empty until its task lands.
pub fn routes(_pool: PgPool) -> Router {
    Router::new()
}
