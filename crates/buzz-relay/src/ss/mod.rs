//! Signal Story records and rules that need the database or the relay.
//!
//! Pure rules live in `buzz_core::ss`. This module holds what touches Postgres: typed settings,
//! the activity log and (later tasks) admins, computers and connections.

/// Who did something, and the activity line it leaves. Thin stub until Task 7 lands.
pub mod activity;
/// Admins, roles and profiles: the routes and the first-admin bootstrap.
pub mod admins;
/// The session shape the settings routes check, built from a `CurrentAdmin`.
pub mod auth;
/// The signed-in admin and the permission check every admin route runs.
pub mod permission;
/// Typed, versioned settings: read, change (with an activity line) and the HTTP routes.
pub mod settings;

#[cfg(test)]
mod admins_postgres_tests;
#[cfg(test)]
mod settings_postgres_tests;
#[cfg(test)]
mod test_support;
