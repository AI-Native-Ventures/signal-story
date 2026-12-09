//! Signal Story entrepreneur rules that are pure functions: no I/O, no clock reads, no
//! database, and no floating point anywhere money is computed.
//!
//! Money is whole cents in `i64`, rounded half up (away from zero) in [`cents`]. Callers pass
//! every date and time in; calendar rules use Africa/Johannesburg.

/// Absence days and absence-adjusted streams (Task 23 owns this file).
pub mod absence;
/// Call list rules: who is due a call, call results, who gets a call (Task 24).
pub mod call_rules;
/// Money helpers: half-up division and basis point shares.
pub mod cents;
/// The commission engine: what each entrepreneur earns from each client in one month.
pub mod commission;
/// Cover days: what a person earns for covering an absent colleague (Task 23 owns this file).
pub mod cover;
/// Entrepreneur lifecycle, quiz, practice, pause and trial rules (Task 25).
pub mod lifecycle;
/// Phone number stripping and reveal rules (Task 32 owns this file).
pub mod phone;
