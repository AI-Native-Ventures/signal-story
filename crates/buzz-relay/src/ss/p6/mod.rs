//! Phase 6 (running lean): the server side of agent budgets, trust, failures, the inbox, the
//! agent browser, stand-in rules, test mode and French.
//!
//! This is the empty module tree every later Phase 6 server task fills. Each area is one
//! directory with its own `routes(pool)`; [`routes`] merges them all and is mounted once, in
//! `ss::session::routes`, behind the admin sign-in layer. A later task adds files inside its own
//! directory and never edits this file or the router.
//!
//! The typed settings of this phase (budgets, failures, trust, browser, stand-in and the chat
//! language switch) are registered in `buzz_core::ss::p6::settings` and change through the
//! Phase 1 settings routes, so they are versioned and logged like every other setting.

/// Agent instructions, may-do levels and limits.
pub mod agent_rules;
/// The agent browser: approvals, hand-over, history, sites.
pub mod browser;
/// Daily job caps and admission.
pub mod budgets;
/// Channel connections and their health.
pub mod channels;
/// Failure handling: retries, the problem list, the alert.
pub mod failures;
/// The needs-a-person read model.
pub mod inbox;
/// Language: French templates, message gloss, the language summary.
pub mod lang;
/// Every Phase 6 route, merged.
mod routes;
/// Rules and timers: read and save many settings in one step.
pub mod rules_settings;
/// Stand-in rules for an absent admin.
pub mod standin;
/// Test mode: one guard for every effect kind.
pub mod testmode;
/// Earned trust and its withdrawal.
pub mod trust;

/// What the routes read from outside their own tables.
mod wiring;

pub use routes::routes;
pub use wiring::Wiring;

/// The relay clock every Phase 6 route reads for the Johannesburg day, the month and the times
/// it stamps (never `Utc::now()` or SQL `now()` on these paths). Production hands in the system
/// clock; tests hand in a clock they can move.
pub type SharedClock = std::sync::Arc<dyn buzz_core::ss::clock::Clock>;

#[cfg(test)]
mod agent_rules_postgres_tests;
#[cfg(test)]
mod browser_runs_postgres_tests;
#[cfg(test)]
mod browser_sites_postgres_tests;
#[cfg(test)]
mod budgets_postgres_tests;
#[cfg(test)]
mod failures_postgres_tests;
#[cfg(test)]
mod lang_postgres_tests;
#[cfg(test)]
mod perf_postgres_tests;
#[cfg(test)]
mod rules_settings_postgres_tests;
#[cfg(test)]
mod scaffold_tests;
#[cfg(test)]
mod settings_postgres_tests;
#[cfg(test)]
mod standin_postgres_tests;
#[cfg(test)]
mod testmode_postgres_tests;
#[cfg(test)]
mod trust_hourly_postgres_tests;
#[cfg(test)]
mod trust_postgres_tests;
