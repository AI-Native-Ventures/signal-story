//! Phase 6 budgets (daily job caps per agent and per client, schedule windows, and admit) (P6-T22).
//!
//! * [`admit`]: the one gate every claimed job passes (`budgets::admit(conn, agent, business,
//!   triggered, now)`), built on atomic counters.
//! * [`api`]: `GET /api/ss/budgets` (the AgentsControl page) and `PUT /api/ss/budgets/{agent}`.
//! * [`usage`]: the read model behind the GET (seven agents, today and the month, the totals).
//!
//! The settings of this area (`budgets.jobs_per_client_per_day`, `budgets.warn_percent`,
//! `budgets.pause_at_cap`) are registered in `buzz_core::ss::p6::settings` and change through the
//! Phase 1 settings routes.

use axum::routing::{get, put};
use axum::Router;
use sqlx::PgPool;

/// The decision function and its counters.
pub mod admit;
/// The routes.
pub mod api;
/// The page's read model.
pub mod usage;

pub use admit::{admit, Admit, AdmitError, Denied};

/// The activity actions this area writes. `activity::record` accepts them in addition to the
/// Phase 1 list.
pub const ACTIONS: [&str; 4] = [
    "agent.budget_changed",
    "agent.near_cap",
    "agent.capped",
    "agent.over_cap",
];

/// The admin routes of this area.
pub fn routes(pool: PgPool) -> Router {
    Router::new()
        .route("/api/ss/budgets", get(api::get_budgets))
        .route("/api/ss/budgets/{agent}", put(api::put_budget))
        .layer(api::body_limit())
        .with_state(pool)
}
