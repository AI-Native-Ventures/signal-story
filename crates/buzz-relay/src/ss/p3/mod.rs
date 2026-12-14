//! Phase 3, preview to payment: the one place its routes and background workers are registered.
//!
//! Every Phase 3 module (previews, portal, pay, websites, takeover, ...) lives under this folder.
//! This file is the registry and nothing else: a later task adds its module here and one line to
//! [`routes`] (when it has HTTP routes) or [`workers`] (when it has a background job). Keeping the
//! lists in one file means a reader can see everything Phase 3 starts, and two tasks never edit
//! the same line.
//!
//! The Phase 3 settings keys are not here: they are the typed registry in
//! `buzz_core::ss::p3_settings`, read and changed through [`super::settings`] like every other
//! setting. Phase 3 code reads time only through the Clock port, never `Utc::now()`, so the
//! canary test clock can prove the calendar gates (the 25th, 72 hours, 08:00) in hours.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use sqlx::PgPool;

use super::session::SsAuth;
use crate::state::AppState;

/// The previews and money work channels in Colony.
pub mod channels;
/// In-memory fakes of the ports, for tests and the canary harness.
#[cfg(any(test, feature = "test-fakes"))]
pub mod fakes;
/// The notices ledger, scheduler and open tracking.
pub mod notices;
/// The owner portal: its host, static app and live events.
pub mod portal;
/// The ports Phase 3 reaches the other phases through.
pub mod ports;
/// Previews: the states, the links, the store and `start`.
pub mod previews;
/// Laptop takeover: placements, the generation fence and the takeover tick.
pub mod takeover;
/// Test-only routes (`SS_TEST_ENDPOINTS=1`) and, in tests, seeders for the Phase 3 tables.
pub mod test_support;
/// Websites: the publishing outbox (later tasks add the slug, commit and publish workers).
pub mod websites;

/// Why a worker tick failed. Plain text: the scheduler logs it and tries again next tick.
pub type WorkerError = String;

/// One tick of a worker: what it does each time the scheduler wakes it.
pub type WorkerTick = Arc<
    dyn Fn(PgPool) -> Pin<Box<dyn Future<Output = Result<(), WorkerError>> + Send>> + Send + Sync,
>;

/// A Phase 3 background job: a name, how often it wakes and what one wake does.
///
/// The scheduler (Phase 1, under an advisory lock so two relay machines never run the same tick)
/// owns the loop. A worker only describes itself, so listing them here costs nothing and
/// starting them is one decision in one place.
#[derive(Clone)]
pub struct Worker {
    /// Short unique name, used in logs and the advisory lock key, for example `notices.scheduler`.
    pub name: &'static str,
    /// How long to wait between ticks.
    pub every: Duration,
    /// One tick. It gets the restricted `ss_app` pool.
    pub tick: WorkerTick,
}

impl std::fmt::Debug for Worker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Worker")
            .field("name", &self.name)
            .field("every", &self.every)
            .finish_non_exhaustive()
    }
}

/// Every Phase 3 HTTP route, merged.
///
/// Each task adds one `.merge(...)` line. A group that needs a signed-in admin wraps itself in
/// [`super::session::sign_in_layer`] (the state is `auth`); the owner portal groups use their own
/// session extractor. Nothing here is wrapped for the caller, so a route is never signed-in by
/// accident. `state` carries the configuration (hosts, Redis) and the shared pools.
pub fn routes(state: &Arc<AppState>, _auth: Arc<SsAuth>) -> Router {
    let mut routes = Router::new();
    // Owner portal live events, only when the portal host is on. The portal guard (router.rs)
    // answers `/api/ss/portal/*` on the portal host only: every other host gets a 404 and the
    // portal host adds its security headers. The identity source is the owner's session cookie or
    // a preview token; the sign-in routes (`/api/ss/portal/auth/*`) sit beside it, and the shared
    // portal state is added to every route below as an extension, which the `PortalSession` and
    // `PreviewAccess` extractors read.
    let portal = state
        .config
        .ss
        .portal_host
        .is_some()
        .then(|| portal::state_for(state));
    if let Some(portal) = &portal {
        routes = routes
            .merge(portal::sse::router(portal::sse::SseState::new(
                portal::identity(portal),
                Some(state.config.redis_url.clone()),
            )))
            .merge(portal::routes(Arc::clone(portal)));
    }
    // Notice links: the app page at /n/{token} and the open mark. Portal host only.
    if let Some(open) = notices::open_routes(&state.config.ss, state.db.ss_writer_pool().clone()) {
        routes = routes.merge(open);
    }
    // The Designer's tool endpoints (job input and bundle upload), authenticated by the job
    // claim token, over the production ports built from this state.
    routes = routes.merge(previews::upload_api::router(
        previews::upload_api::UploadState::from_state(state),
    ));
    // Test-only: make a business to preview and pay for. Only with `SS_TEST_ENDPOINTS=1`, which
    // the config allows only with `SS_ENV=dev`.
    if state.config.ss.test_endpoints {
        routes = routes.merge(test_support::router(state.db.ss_writer_pool().clone()));
    }
    // The WhatsApp sender: installs the sign-in code sender, and in the dev relay
    // (`SS_TEST_ENDPOINTS=1`) adds `GET /api/ss/test/last-whatsapp`.
    if let Some(test) = notices::whatsapp_sender::register(state) {
        routes = routes.merge(test);
    }
    match portal {
        Some(portal) => routes.layer(axum::Extension(portal)),
        None => routes,
    }
}

/// Every Phase 3 background job. Each task adds one line.
pub fn workers() -> Vec<Worker> {
    vec![notices::worker(), takeover::scheduler::worker()]
}

#[cfg(test)]
mod channels_tests;
#[cfg(test)]
mod settings_tests;
