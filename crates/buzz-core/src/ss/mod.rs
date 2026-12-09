//! Signal Story rules that are pure functions: no I/O, no clock reads, no database.

/// The Clock every calendar rule reads, with the test clock offset.
pub mod clock;
/// Fit score rules (port of Colony's outreachFitScore.ts).
pub mod fit;
/// Mac job queue types: job types, typed inputs, retry states and the daily cap.
pub mod jobs;
pub mod pacing;
pub mod replies;
/// Pipeline stage machine: which stage moves are allowed, move-on percent and stuck cards.
pub mod stage;
/// Test mode: whether an effect runs or is simulated.
pub mod testmode;
