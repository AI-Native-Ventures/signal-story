//! Signal Story Phase 6 (running lean) data access.
//!
//! Scaffold only: each later Phase 6 server task adds one file here (budgets, trust, inbox, ...)
//! and declares it below. Phase 6 adds no secret column anywhere; keys stay sealed on the server.

/// Earned trust: approval types, modes and the append-only ledger (migration 1502).
pub mod trust;

/// The stand-in: hand-overs and the one-run-a-day record (migration 1505).
pub mod standin;
