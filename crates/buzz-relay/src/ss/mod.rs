//! Signal Story records and rules that need the database or the relay.
//!
//! Pure rules live in `buzz_core::ss`. This module holds what touches Postgres: typed settings,
//! the activity log and (later tasks) admins, computers and connections.

/// Who did something, and the activity line it leaves. Thin stub until Task 7 lands.
pub mod activity;
/// Signed-in admin and permission shapes the settings routes need. Thin stub until Task 8 lands.
pub mod auth;
/// Typed, versioned settings: read, change (with an activity line) and the HTTP routes.
pub mod settings;

#[cfg(test)]
mod p4_schema_postgres_tests;
#[cfg(test)]
mod settings_postgres_tests;
#[cfg(test)]
mod test_support;
