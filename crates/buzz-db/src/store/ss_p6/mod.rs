//! Signal Story Phase 6 (running lean) data access.
//!
//! Scaffold only: each later Phase 6 server task adds one file here (budgets, trust, inbox, ...)
//! and declares it below. Phase 6 adds no secret column anywhere; keys stay sealed on the server.

/// Agent instructions, levels and limits (versioned, append only).
pub mod agent_rules;
/// The English gloss of a message and the French template counts.
pub mod language;
/// Reading many settings at once, for the Rules and timers screen.
pub mod rules_settings;
