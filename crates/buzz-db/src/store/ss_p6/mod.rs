//! Signal Story Phase 6 (running lean) data access.
//!
//! Scaffold only: each later Phase 6 server task adds one file here (budgets, trust, inbox, ...)
//! and declares it below. Phase 6 adds no secret column anywhere; keys stay sealed on the server.

/// Browser sites, per-site trust and the Mac's sign-in health reports (P6-T25).
pub mod browser_sites;
/// Daily job caps, schedule windows and the atomic admit counters (P6-T22).
pub mod budgets;
