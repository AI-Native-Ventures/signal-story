//! Signal Story Phase 6 (running lean) data access.
//!
//! Scaffold only: each later Phase 6 server task adds one file here (budgets, trust, inbox, ...)
//! and declares it below. Phase 6 adds no secret column anywhere; keys stay sealed on the server.

/// Agent instructions, levels and limits (versioned, append only).
pub mod agent_rules;
/// Browser runs and their steps (P6-T26, migration 1507).
pub mod browser_runs;
/// Browser sites, per-site trust and the Mac's sign-in health reports (P6-T25).
pub mod browser_sites;
/// Daily job caps, schedule windows and the atomic admit counters (P6-T22).
pub mod budgets;
/// The English gloss of a message and the French template counts.
pub mod language;
/// Agent problems: an agent stopped by a connection or a signed-out site (P6-T23, migration 1504).
pub mod problems;
/// Reading many settings at once, for the Rules and timers screen.
pub mod rules_settings;
/// The stand-in: hand-overs and the one-run-a-day record (migration 1505).
pub mod standin;
/// What test mode suppressed, and the job stamp (P6-T28, migration 1509).
pub mod test_effects;
/// Earned trust: approval types, modes and the append-only ledger (migration 1502).
pub mod trust;
