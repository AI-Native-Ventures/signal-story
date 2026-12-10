//! Rules and timers: read and save many settings in one step.
//!
//! Phase 1 saves one setting per request and the Rules and timers screen has one Save for many
//! rows. This area adds:
//!
//! * `GET /api/ss/rules/settings`: every setting the screen may change that is registered, with
//!   its value, version, kind and range.
//! * `POST /api/ss/rules/settings/batch` `{ changes: [{ key, value, expectedVersion }] }`: all or
//!   nothing in one transaction, one `setting.changed` line per key (through the Phase 1
//!   `settings::set_checked`), 422 with one error for each bad key, 409 with the key whose version
//!   moved.
//!
//! Which keys may be touched is a registry ([`RulesRegistry`]); this area registers no setting.
//! The batch needs `ChangeAgentInstructions` and, for each key, the permission that key's owner
//! asks for.
//!
//! Cost shape: at most 40 keys a call. A read is one statement per key shown (a primary key probe
//! of `ss_settings`, which holds a few hundred rows). A save is, for each key, an advisory lock,
//! one read, one or two inserts and one activity insert, in one transaction. Nothing scans a table.

use std::sync::Arc;

use axum::Router;
use sqlx::PgPool;

/// The routes.
pub mod api;
/// Which keys a batch may touch.
pub mod registry;

pub use registry::RulesRegistry;

/// The most changes one request may carry.
pub const MAX_CHANGES: usize = 40;

/// What the routes share.
#[derive(Clone)]
pub struct RulesState {
    /// The restricted `ss_app` pool.
    pub pool: PgPool,
    /// The keys a batch may touch.
    pub registry: Arc<RulesRegistry>,
    /// What a batch needs before any key is looked at. Production uses [`api::PERMISSION`]; a test
    /// lowers it to reach the per-key check.
    pub batch_permission: buzz_core::ss::roles::Permission,
    /// What one key asks for. Production uses `ss::settings::batch_permission_for`, the one
    /// registry's answer; a test swaps it to prove that a key with no answer is closed to
    /// everyone.
    pub key_permission:
        fn(&buzz_core::ss::settings::SettingDef) -> Option<buzz_core::ss::roles::Permission>,
}

impl RulesState {
    /// The state production uses: the standard registry, the batch permission of [`api::PERMISSION`]
    /// and the one registry's per-key answer (`ss::settings::batch_permission_for`). `routes` builds
    /// its state only here, and the production-router tests check what this holds.
    pub fn production(pool: PgPool) -> Self {
        Self {
            pool,
            registry: Arc::new(RulesRegistry::standard()),
            batch_permission: api::PERMISSION,
            key_permission: crate::ss::settings::batch_permission_for,
        }
    }
}

/// The routes of this area.
pub fn routes(pool: PgPool) -> Router {
    api::router(RulesState::production(pool))
}
