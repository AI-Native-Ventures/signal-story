//! Previews in the database, with the rules: reading one, moving it through its life, counting an
//! open. The SQL is `buzz_db::ss_previews`; this file adds the state machine, the typed row and
//! the history line every change leaves in `ss_preview_events`.
//!
//! Every function takes the caller's connection, so a change commits or rolls back with whatever
//! else the caller did in the same transaction. Every time comes from the clock port,
//! `now_for` the preview's business.
//!
//! Cost shape: each function is one to four statements, each by primary key, the unique active
//! index or one event insert. Nothing reads more than one preview.

use buzz_db::ss_previews::{self as db, PreviewRow};
use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use super::state::{self, HeldReason, PreviewState};
use super::token::{self, RevokeReason};
use super::PreviewError;
use crate::ss::p3::ports::ClockPort;

/// One preview, with its enums parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    /// The id.
    pub id: Uuid,
    /// The business it is for.
    pub business_id: Uuid,
    /// The website it shows.
    pub website_id: Uuid,
    /// Where it is in its life.
    pub state: PreviewState,
    /// Why it is held back (only when it is).
    pub held_reason: Option<HeldReason>,
    /// When the owner first opened it.
    pub first_opened_at: Option<DateTime<Utc>>,
    /// How many times the owner opened it.
    pub open_count: i32,
    /// When it was last sent.
    pub sent_at: Option<DateTime<Utc>>,
    /// The work event that carries its job and notes.
    pub work_event_id: Option<String>,
    /// How many times the Designer tried.
    pub tries: i32,
    /// When it was made.
    pub created_at: DateTime<Utc>,
    /// When it last changed.
    pub updated_at: DateTime<Utc>,
}

impl TryFrom<PreviewRow> for Preview {
    type Error = PreviewError;

    fn try_from(row: PreviewRow) -> Result<Self, PreviewError> {
        let state = PreviewState::parse(&row.state).ok_or_else(|| {
            PreviewError::BadRow(format!("preview {} has state {:?}", row.id, row.state))
        })?;
        let held_reason = match row.held_reason.as_deref() {
            None => None,
            Some(text) => Some(HeldReason::parse(text).ok_or_else(|| {
                PreviewError::BadRow(format!("preview {} has held_reason {text:?}", row.id))
            })?),
        };
        Ok(Preview {
            id: row.id,
            business_id: row.business_id,
            website_id: row.website_id,
            state,
            held_reason,
            first_opened_at: row.first_opened_at,
            open_count: row.open_count,
            sent_at: row.sent_at,
            work_event_id: row.work_event_id,
            tries: row.tries,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

/// A preview by id.
pub async fn get(conn: &mut PgConnection, id: Uuid) -> Result<Option<Preview>, PreviewError> {
    db::preview(conn, id)
        .await?
        .map(Preview::try_from)
        .transpose()
}

/// The one active (not closed) preview of a business.
pub async fn active_for_business(
    conn: &mut PgConnection,
    business_id: Uuid,
) -> Result<Option<Preview>, PreviewError> {
    db::active_preview_for_business(conn, business_id)
        .await?
        .map(Preview::try_from)
        .transpose()
}

/// Move a preview to `to`.
///
/// The preview is locked, the move is checked against the state machine
/// ([`state::check`], so a paid preview cannot build again and a closed one cannot be sent), a
/// held back preview must say why and every other state must not, and the move leaves one line in
/// the preview's history. Closing a preview also revokes its links. Moving to `sent` stamps
/// `sent_at`.
pub async fn transition(
    conn: &mut PgConnection,
    clock: &dyn ClockPort,
    id: Uuid,
    to: PreviewState,
    held_reason: Option<HeldReason>,
) -> Result<Preview, PreviewError> {
    let row = db::preview_for_update(conn, id)
        .await?
        .ok_or(PreviewError::NotFound)?;
    let current = Preview::try_from(row)?;
    let now = clock.now_for(current.business_id);
    state::check(current.state, to)?;
    if (to == PreviewState::HeldBack) != held_reason.is_some() {
        return Err(PreviewError::HeldReason { to });
    }
    let moved = db::move_state(
        conn,
        id,
        current.state.as_str(),
        to.as_str(),
        held_reason.map(HeldReason::as_str),
        now,
    )
    .await?
    // The row is locked and was just read in `current.state`, so this cannot happen unless the
    // lock failed to hold: stop rather than report a move that did not happen.
    .ok_or(PreviewError::NotFound)?;
    db::insert_event(conn, id, to.as_str(), now).await?;
    if to == PreviewState::Closed {
        token::revoke_at(conn, id, RevokeReason::Closed, now).await?;
    }
    Preview::try_from(moved)
}

/// What counting an open found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    /// The preview after the open.
    pub preview: Preview,
    /// True when this was the owner's first open ever (the moment the pipeline moves).
    pub first_open: bool,
    /// The state the preview was in before the open (`sent` becomes `opened`).
    pub was: PreviewState,
}

/// Count one open of a preview by its owner: `open_count` +1, `first_opened_at` set once and never
/// changed, a `sent` preview becomes `opened`, and the open leaves one `opened` line in the
/// history. A preview the owner could not have been sent (building, held back, ready, closed ...)
/// cannot be opened.
pub async fn record_open(
    conn: &mut PgConnection,
    clock: &dyn ClockPort,
    id: Uuid,
) -> Result<Opened, PreviewError> {
    let before = db::preview_for_update(conn, id)
        .await?
        .ok_or(PreviewError::NotFound)?;
    let before = Preview::try_from(before)?;
    let was = before.state;
    let now = clock.now_for(before.business_id);
    let row = db::count_open(conn, id, now)
        .await?
        .ok_or(PreviewError::NotOpenable { state: was })?;
    db::insert_event(conn, id, "opened", now).await?;
    let preview = Preview::try_from(row)?;
    Ok(Opened {
        first_open: preview.open_count == 1,
        preview,
        was,
    })
}

/// Count one Designer try and return the new total.
pub async fn add_try(
    conn: &mut PgConnection,
    clock: &dyn ClockPort,
    id: Uuid,
) -> Result<i32, PreviewError> {
    let preview = get(conn, id).await?.ok_or(PreviewError::NotFound)?;
    let now = clock.now_for(preview.business_id);
    db::add_try(conn, id, now)
        .await?
        .ok_or(PreviewError::NotFound)
}
