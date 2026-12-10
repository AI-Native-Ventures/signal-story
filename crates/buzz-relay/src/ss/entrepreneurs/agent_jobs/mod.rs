//! Mac agent jobs: practice call turn, score an application, trial note, call brief.
//!
//! STUB. Tasks 40 to 42 overwrites this file and no other task edits it. `routes()` and `jobs()` are called
//! by `super::routes` and `super::jobs::all`, so filling them is the whole registration.

use axum::Router;

use super::jobs::Job;
use super::EntrepreneurState;

/// The HTTP routes of this module (none yet).
pub fn routes() -> Router<EntrepreneurState> {
    Router::new()
}

/// The scheduled jobs of this module (none yet).
pub fn jobs() -> Vec<Job> {
    Vec::new()
}
