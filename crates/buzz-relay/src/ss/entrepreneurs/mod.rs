//! Signal Story Phase 5: entrepreneurs, who bring in and look after clients and are paid for it.
//!
//! This file declares every module of the phase and composes their routes. Each module is one
//! later task's file, created here as a stub with an empty `routes()` and `jobs()`; filling a
//! module is the whole registration, nothing here changes. The shared pieces are:
//!
//! * [`EntrepreneurState`], what every route and job holds: the pool, the [`ports::Ports`] to the
//!   other phases and the clock;
//! * [`ports`], the traits for everything other phases own, each with a recording fake;
//! * [`jobs`], the scheduled jobs of every module under one registration;
//! * [`settings`] and [`settings_batch`], every setting of the phase and the route that saves
//!   many of them atomically.
//!
//! Admin routes are under `/api/ss/entrepreneurs/*` and need a signed-in admin
//! ([`super::permission::CurrentAdmin`]); portal routes are under `/api/ss/team/*` and need an
//! entrepreneur session. Mount the whole phase with [`router`].

use std::sync::Arc;

use axum::Router;
use buzz_core::ss::clock::Clock;
use sqlx::PgPool;

/// Absence: breaks, automatic pause, leaving and cover hand-over (Task 34).
pub mod absence;
/// Admin read models for the commission table (Task 38).
pub mod admin_commission;
/// Admin read models for people, one person and trial reviews (Task 38).
pub mod admin_people;
/// Admin read models for support (Task 38).
pub mod admin_support;
/// Mac agent jobs: practice call turn, score an application, trial note, call brief (Tasks 40 to 42).
pub mod agent_jobs;
/// Alerts, notices and needs items (Task 39).
pub mod alerts;
/// Applications, the voice note and the waiting list (Task 28).
pub mod apply;
/// Who brought a business in: start links and add a business (Task 31).
pub mod attribution;
/// Entrepreneur sign-in by WhatsApp code and portal sessions (Task 27).
pub mod auth;
/// Bank details, sealed (Task 37).
pub mod bank;
/// The call list: sweep, brief, results, call backs and trial calls (Task 30).
pub mod calls;
/// Chat with owners: access, the number filter and quick actions (Task 32).
pub mod chat;
/// My clients, the care list and notes (Task 33).
pub mod clients;
/// Seed content: lessons, quiz questions, guide topics and the agreement text (Task 29).
pub mod content;
/// Step credits and commission queries (Task 31).
pub mod credits;
/// Earnings and statements over the facts port (Task 35).
pub mod earnings;
/// Billing facts read from the real tables (Task 36).
pub mod facts_pg;
/// Invites to apply (Task 28).
pub mod invites;
/// The scheduled jobs of every module, composed, with one registration.
pub mod jobs;
/// The agreement, training, quiz, practice call and guide (Task 29).
pub mod joining;
/// Payout runs and the export (Task 37).
pub mod payouts;
/// The ports to other phases, each with a recording fake.
pub mod ports;
/// Every setting of this phase.
pub mod settings;
/// `POST /api/ss/entrepreneurs/settings/batch`: save many settings in one transaction.
pub mod settings_batch;
/// Support assignments and offers of more support (Task 33).
pub mod support;

#[cfg(test)]
mod absence_postgres_tests;
#[cfg(test)]
mod admin_postgres_tests;
#[cfg(test)]
mod alerts_postgres_tests;
#[cfg(test)]
mod apply_postgres_tests;
#[cfg(test)]
mod auth_postgres_tests;
#[cfg(test)]
mod calls_postgres_tests;
#[cfg(test)]
mod chat_postgres_tests;
#[cfg(test)]
mod clients_postgres_tests;
#[cfg(test)]
mod credits_postgres_tests;
#[cfg(test)]
mod earnings_postgres_tests;
#[cfg(test)]
mod facts_pg_postgres_tests;
#[cfg(test)]
mod joining_postgres_tests;
#[cfg(test)]
mod payouts_postgres_tests;
#[cfg(test)]
mod schema_postgres_tests;

/// What every route and job of this phase holds. Cheap to clone.
#[derive(Clone)]
pub struct EntrepreneurState {
    /// The relay's database pool, running as the restricted `ss_app` role.
    pub pool: PgPool,
    /// The ports to the other phases (fakes in tests, adapters in the relay).
    pub ports: ports::Ports,
    /// The clock every rule of this phase reads, never the system time directly.
    pub clock: Arc<dyn Clock>,
}

impl EntrepreneurState {
    /// State over `pool`, `ports` and `clock`.
    pub fn new(pool: PgPool, ports: ports::Ports, clock: Arc<dyn Clock>) -> Self {
        Self { pool, ports, clock }
    }
}

/// Every route of this phase, composed from the modules, still waiting for its state.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new()
        .merge(auth::routes())
        .merge(apply::routes())
        .merge(invites::routes())
        .merge(joining::routes())
        .merge(content::routes())
        .merge(calls::routes())
        .merge(credits::routes())
        .merge(attribution::routes())
        .merge(chat::routes())
        .merge(clients::routes())
        .merge(support::routes())
        .merge(absence::routes())
        .merge(earnings::routes())
        .merge(facts_pg::routes())
        .merge(payouts::routes())
        .merge(bank::routes())
        .merge(admin_people::routes())
        .merge(admin_commission::routes())
        .merge(admin_support::routes())
        .merge(alerts::routes())
        .merge(agent_jobs::routes())
        .merge(settings_batch::routes())
}

/// The whole phase as a router to mount on the relay: `entrepreneurs::router(state)`.
pub fn router(state: EntrepreneurState) -> Router {
    routes().with_state(state)
}
