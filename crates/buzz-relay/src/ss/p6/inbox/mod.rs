//! Phase 6 inbox (the needs-a-person read model and its approval port).
//!
//! Phase 2 owns threads and messages and Phases 3 to 5 add asks, so Phase 6 keeps a table of its
//! own (`ss_inbox_threads`, migration 1501) and feeds it through one trait. The three places that
//! show a waiting thread (Channels, Needs a person, Browser approvals) read the same row.
//!
//! * [`model`]: the events a source gives ([`SourceEvent`]) and the checks on them.
//! * [`source`]: the [`InboxSource`] trait. The adapter that maps the Phase 2 to 5 tables to events
//!   is Task 34's; until then the tests use a fake source.
//! * [`projector`]: [`run_batch`] applies a batch (and keeps every open ask of every thread) and
//!   moves the checkpoint in one transaction, under one projector lock for the whole inbox.
//!
//! The endpoints on top of this (waiting, following, done, counts, approve) are Task 20's and
//! are added in this directory.

use axum::Router;
use sqlx::PgPool;

/// The events a source gives and the checks on them.
pub mod model;
/// Applies a batch of source events to the inbox table.
pub mod projector;
/// The trait a source of thread events implements.
pub mod source;

pub use model::{preview, SourceEvent, ThreadMeta, With};
pub use projector::{run_batch, BatchOutcome, ProjectorError};
pub use source::{InboxSource, SourceError};

/// The admin routes of this area. Empty until Task 20 lands.
pub fn routes(_pool: PgPool) -> Router {
    Router::new()
}
