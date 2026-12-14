//! Laptop takeover (P3-T32, ruling R14): where the seven agents run, and the generation fence.
//!
//! * [`decide`]: the pure rules, `decide_takeover(state, now, rules) -> Option<Change>`.
//! * [`placement`]: the `ss_agent_placements` table, `home_for(agent) -> (computer, generation)`
//!   (re-exported as `placements`) and the statements.
//! * [`scheduler`]: the tick that runs every 60 seconds under an advisory lock.
//! * [`api`]: the heartbeat hook (a computer's own placements and its lease) and the 409 fence.
//!
//! The whole design is in `docs` form on each module; the short version: all seven agents move
//! together by placement plus generation, a stale claim or result gets 409, a takeover happens
//! after `computers.takeover_minutes` of silence, a give-back after `computers.giveback_minutes`
//! online (or 10 minutes), and never before a placement is `computers.min_dwell_minutes` old.

/// The heartbeat hook and the generation fence.
pub mod api;
/// The pure takeover and give-back rules.
pub mod decide;
/// The placement table and its statements.
pub mod placement;
/// The tick and the worker that runs it.
pub mod scheduler;

pub use placement as placements;

#[cfg(test)]
mod takeover_tests;
