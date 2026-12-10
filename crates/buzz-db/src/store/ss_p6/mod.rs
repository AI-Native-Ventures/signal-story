//! Signal Story Phase 6 (running lean) data access.
//!
//! Scaffold only: each later Phase 6 server task adds one file here (budgets, trust, inbox, ...)
//! and declares it below. Phase 6 adds no secret column anywhere; keys stay sealed on the server.

/// Channels: the registry, the agents in each, post rules and notify choices (Task 18).
pub mod channels;
/// The inbox read model: threads, follows and the projector checkpoint (Task 19).
pub mod inbox;
