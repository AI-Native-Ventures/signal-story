//! Previews: the site an owner is shown before paying.
//!
//! A business gets one active preview ([`start`]). The Designer builds it (a `BuildPreview` job on
//! the Mac queue), a person or the Designer sends it, the owner opens it through a link
//! ([`token`]), may ask for changes, and pays or not. The life of a preview is the state machine
//! in [`state`]; [`store`] reads and moves it in the database.
//!
//! Later Phase 3 tasks add their own files here: the upload API and bundle checks (P3-T15), the
//! origin that serves the site (P3-T16), the admin API (P3-T18).

use buzz_db::ss_previews as db;
use sqlx::PgConnection;

use super::ports::{BusinessId, P3Job, PortError, Ports, PreviewId};
use crate::ss::activity::Actor;

pub mod bundle;
pub mod db_ports;
pub mod job_input;
pub mod origin;
pub mod state;
pub mod store;
pub mod token;
pub mod upload_api;
pub mod versions;

pub use state::{HeldReason, IllegalTransition, PreviewState};
pub use store::Preview;

/// Why a preview operation failed.
#[derive(Debug, thiserror::Error)]
pub enum PreviewError {
    /// The database failed.
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    /// A port (the job queue) failed.
    #[error("port error: {0}")]
    Port(#[from] PortError),
    /// The move is not allowed by the state machine.
    #[error(transparent)]
    Illegal(#[from] IllegalTransition),
    /// There is no such preview.
    #[error("preview not found")]
    NotFound,
    /// Only a held back preview takes a reason, and a held back one needs one.
    #[error("moving to {to} needs a held back reason exactly when it is held_back")]
    HeldReason {
        /// The state the caller asked for.
        to: PreviewState,
    },
    /// The owner cannot open a preview in this state.
    #[error("a preview in state {state} cannot be opened")]
    NotOpenable {
        /// Where it is.
        state: PreviewState,
    },
    /// A row holds a value the code does not know (the table checks these, so this is a bug).
    #[error("unexpected row: {0}")]
    BadRow(String),
    /// Two callers raced and neither left a preview to return. Try again.
    #[error("could not start a preview, try again")]
    Contended,
    /// A closed preview takes no new link.
    #[error("the preview is closed")]
    Closed,
}

/// Start the preview of a business: make it (and the business's website row) if the business has
/// no active preview, and make sure its `BuildPreview` job is queued. Idempotent: any number of
/// calls leave one active preview and one queued job (the queue's dedupe key turns the repeat into
/// the job that is already there). Runs in the caller's transaction, so the preview and its job
/// commit together.
///
/// Phase 2 does not call this; the adapters task adds a poller on the stage events (a business
/// that entered `said_build_it` and has no preview yet).
///
/// Cost shape: one website probe, one preview insert or probe, one event insert, one job insert.
pub async fn start(
    tx: &mut PgConnection,
    ports: &Ports,
    business_id: BusinessId,
    actor: &Actor,
) -> Result<PreviewId, PreviewError> {
    let now = ports.clock.now_for(business_id);
    let website = db::ensure_website(tx, business_id, now).await?;
    // Two tries: the second only matters when a concurrent caller's preview was closed between
    // our insert yielding to it and our read of it.
    let mut found = None;
    for _ in 0..2 {
        if let Some(row) = db::insert_preview(tx, business_id, website.id, now).await? {
            db::insert_event(tx, row.id, "created", now).await?;
            found = Some(row);
            break;
        }
        if let Some(row) = db::active_preview_for_business(tx, business_id).await? {
            found = Some(row);
            break;
        }
    }
    let preview = found.ok_or(PreviewError::Contended)?;
    if preview.state == PreviewState::Building.as_str() {
        ports
            .jobs
            .enqueue(
                tx,
                P3Job::BuildPreview {
                    preview_id: preview.id,
                },
                actor,
            )
            .await?;
    }
    Ok(preview.id)
}

#[cfg(test)]
mod origin_tests;
#[cfg(test)]
mod previews_postgres_tests;
#[cfg(test)]
mod upload_postgres_tests;
