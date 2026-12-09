//! Signal Story records and rules that need the database or the relay.
//!
//! Pure rules live in `buzz_core::ss`. This module holds what touches Postgres: typed settings,
//! the activity log and (later tasks) admins, computers and connections.

/// The activity log: who did what to what. Append-only, on the audit hash chain, read in keyset pages.
pub mod activity;
/// Signed-in admin and permission shapes the settings routes need. Thin stub until Task 8 lands.
pub mod auth;
/// Typed, versioned settings: read, change (with an activity line) and the HTTP routes.
pub mod settings;

#[cfg(test)]
mod activity_postgres_tests;
#[cfg(test)]
mod p4_schema_postgres_tests;
#[cfg(test)]
mod settings_postgres_tests;
#[cfg(test)]
mod test_support;
