//! Signal Story Phase 5: the entrepreneur tables (migrations 1400 to 1406).
//!
//! This module declares one file per later task so each task fills only its own file: the shared
//! row shapes are in [`rows`], and [`cover_evidence`] is the one writer of `ss_cover_days` that
//! other tasks call. Every function takes a connection so the caller owns the transaction.
//!
//! Business ids in these tables are plain uuids with no foreign key until migration 1407.

/// Absence and break queries (Task 34).
pub mod absence;
/// Admin read models for people, one person, trials, commission and support (Task 38).
pub mod admin_views;
/// Applications, invites, approval and the waiting list (Task 28).
pub mod applications;
/// The call list, attempts and call-backs (Task 30).
pub mod calls;
/// A person's clients, the care list and support assignments (Task 33).
pub mod clients;
/// Cover day evidence: the one writer of `ss_cover_days` (used by Tasks 30 and 32).
pub mod cover_evidence;
/// Step credits and commission queries (Task 31).
pub mod credits;
/// Payout runs and lines (Task 37).
pub mod payouts;
/// The row shapes of the Phase 5 tables that more than one task reads.
pub mod rows;
/// Training progress, quiz tries and practice calls (Task 29).
pub mod training;
