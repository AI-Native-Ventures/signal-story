//! Signal Story Phase 6 rules, as pure functions.
//!
//! No database, no async runtime and no Phase 1 dependency: every rule here takes plain values and returns a
//! decision, so the relay, the Mac broker and the tests all read one answer. The four modules start empty
//! (P6-T01) and are filled one task each: `trust` (P6-T14), `budgets` (P6-T15), `standin` (P6-T16) and
//! `browser` (P6-T17).

pub mod browser;
pub mod budgets;
pub mod standin;
pub mod trust;
