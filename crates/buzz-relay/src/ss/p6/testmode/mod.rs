//! Phase 6 test mode: the full controls, the one guard for the 12 kinds of effect, and what a
//! suppression leaves behind (P6-T28).
//!
//! Phase 2 (`crate::ss::testmode`) owns the two switches and the minimal routes. This area adds:
//!
//! * [`effects`]: [`EffectKind`], the 12 kinds, each mapped to one of Phase 2's four `Effect`s.
//! * [`guard`]: [`guard::guard`] and [`guard::guard_for_job`], answering [`Guard::Proceed`] or
//!   [`Guard::Suppressed`]; a suppression writes one `ss_test_effects` row and one `test.suppressed`
//!   activity line in the caller's transaction. A job is stamped with test mode when it is claimed
//!   ([`guard::stamp_claim`], which Task 34 calls from `jobs::claim`), and the stamp outlives the
//!   switch.
//! * [`api`]: `GET|PUT /api/ss/test-mode`, global and per agent, Everything only, logged.
//!
//! Test mode stops agent work, not access: sign-in links, sign-in codes, invite emails and health
//! checks never call the guard ([`effects::Access`], and a source scan pins it).
//!
//! No screen draws the suppressed effects: they show in the activity log filter (`test.suppressed`).

use axum::extract::DefaultBodyLimit;
use axum::routing::get;
use axum::Router;
use sqlx::PgPool;

/// The routes.
pub mod api;
/// The twelve kinds of effect.
pub mod effects;
/// The guard.
pub mod guard;

pub use effects::{Access, EffectKind};
pub use guard::{guard, guard_for_job, stamp_claim, EffectCtx, Guard, GuardError};

/// The activity actions this area writes.
pub const ACTIONS: [&str; 2] = ["test.suppressed", "test_mode.changed"];

/// The admin routes of this area.
pub fn routes(pool: PgPool) -> Router {
    Router::new()
        .route(
            "/api/ss/test-mode",
            get(api::get_test_mode).put(api::put_test_mode),
        )
        .layer(DefaultBodyLimit::max(api::MAX_BODY_BYTES))
        .with_state(pool)
}
