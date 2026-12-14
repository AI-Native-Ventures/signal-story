//! Every Phase 6 route in one router.

use axum::{Extension, Router};
use sqlx::PgPool;

use super::wiring::Wiring;
use super::{
    agent_rules, browser, budgets, channels, failures, inbox, lang, rules_settings, standin,
    testmode, trust,
};

/// All Phase 6 admin routes. The caller layers the admin sign-in over the result, so every
/// route a later task adds here is guarded the same way as the Phase 1 routes. The wiring's
/// clock is the relay clock the routes read for business time.
pub fn routes(pool: PgPool, wiring: &Wiring) -> Router {
    Router::new()
        .merge(channels::routes(pool.clone()))
        .merge(inbox::routes(pool.clone()))
        .merge(trust::routes(pool.clone(), wiring))
        .merge(budgets::routes(pool.clone()))
        .merge(failures::routes(pool.clone()))
        .merge(standin::routes(pool.clone(), wiring))
        .merge(browser::routes(pool.clone()))
        .merge(testmode::routes(pool.clone()))
        .merge(agent_rules::routes(pool.clone()))
        .merge(rules_settings::routes(pool.clone()))
        .merge(lang::routes(pool))
        // The one clock every area reads (handlers take it as an `Extension`).
        .layer(Extension(wiring.clock.clone()))
}
