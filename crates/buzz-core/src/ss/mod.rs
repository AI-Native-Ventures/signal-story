//! Signal Story rules that are pure functions: no I/O, no clock reads, no database.

/// Fit score rules (port of Colony's outreachFitScore.ts).
pub mod fit;
pub mod pacing;
pub mod replies;
/// Pipeline stage machine: which stage moves are allowed, move-on percent and stuck cards.
pub mod stage;
