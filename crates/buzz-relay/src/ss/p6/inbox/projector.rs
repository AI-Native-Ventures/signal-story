//! The inbox projector: reads events from an [`InboxSource`] and keeps `ss_inbox_threads` in step.
//!
//! One batch is one transaction. It takes the projector lock, reads the checkpoint, asks the
//! source for the next events, works out the new rows and moves the checkpoint to the last event,
//! then commits. A failure anywhere (a bad event, the database, the source) rolls the whole batch
//! back, checkpoint included, so the next run reads from the old checkpoint and nothing is lost or
//! skipped. Replaying events that were already applied is harmless: every rule in [`fold`] is a
//! function of the event and the row it meets, never of the clock or of how often it runs.
//!
//! Cost shape: a batch is at most `limit` events (500 in production) and is a fixed number of
//! statements whatever its size: one read-and-lock of the rows the batch touches, one upsert of the
//! rows that changed, one checkpoint upsert. The events are folded in memory, in sequence order,
//! so a thread that moves five times in a batch is written once.
//!
//! Failure shape: nothing here catches and carries on. A bad event stops the projector at that
//! event, every run, and the error names its sequence number, so the stall is loud (the caller
//! records it) instead of an event silently missing from the inbox.

use std::collections::{HashMap, HashSet};

use buzz_db::ss_p6::inbox::{self as store, ThreadRow};
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::model::{cut, preview, SourceEvent, ThreadMeta, LABEL_CHARS};
use super::source::{InboxSource, SourceError};

/// Why a batch did not apply. The batch is rolled back in every case.
#[derive(Debug, thiserror::Error)]
pub enum ProjectorError {
    /// The database failed.
    #[error("inbox database error: {0}")]
    Database(#[from] sqlx::Error),
    /// The source could not give its events.
    #[error(transparent)]
    Source(#[from] SourceError),
    /// An event is missing something the inbox needs.
    #[error("inbox event {seq} is not usable: {reason}")]
    BadEvent {
        /// The event's sequence number.
        seq: i64,
        /// What is wrong with it.
        reason: String,
    },
    /// The source broke its own contract (too many events, or sequence numbers that do not go up).
    #[error("inbox source broke its contract at event {seq}: {reason}")]
    BadSource {
        /// The sequence number where it went wrong.
        seq: i64,
        /// What is wrong.
        reason: String,
    },
}

/// Apply the next batch of up to `limit` events from `source`. Returns how many events were
/// applied: 0 when there was nothing new, or when another projector holds the lock (it is applying
/// those events, so each event is applied once).
pub async fn run_batch<S>(pool: &PgPool, source: &S, limit: usize) -> Result<usize, ProjectorError>
where
    S: InboxSource + ?Sized,
{
    if limit == 0 {
        return Ok(0);
    }
    let name = source.name();
    let mut tx = pool.begin().await?;
    if !store::try_lock_projector(&mut tx, name).await? {
        return Ok(0);
    }
    // Read the checkpoint only after the lock is held: whoever held it before has committed.
    let from = store::checkpoint(&mut tx, name).await?;
    let events: Vec<SourceEvent> = source
        .events_since(from, limit)
        .await?
        .into_iter()
        .map(SourceEvent::without_nul)
        .collect();
    let Some(last) = events.last().map(SourceEvent::seq) else {
        return Ok(0);
    };
    if events.len() > limit {
        return Err(ProjectorError::BadSource {
            seq: last,
            reason: format!("asked for at most {limit} events, got {}", events.len()),
        });
    }
    let mut previous = from;
    for event in &events {
        let seq = event.seq();
        if seq <= previous {
            return Err(ProjectorError::BadSource {
                seq,
                reason: format!("sequence number does not go up (after {previous})"),
            });
        }
        previous = seq;
        event
            .validate()
            .map_err(|reason| ProjectorError::BadEvent { seq, reason })?;
    }

    let mut ids: Vec<Uuid> = events.iter().map(thread_of).collect();
    ids.sort_unstable();
    ids.dedup();
    let existing = store::lock_threads(&mut tx, &ids).await?;
    let changed = fold(existing, &events);
    store::upsert_threads(&mut tx, &changed).await?;
    store::set_checkpoint(&mut tx, name, last).await?;
    tx.commit().await?;
    Ok(events.len())
}

fn thread_of(event: &SourceEvent) -> Uuid {
    match event {
        SourceEvent::AskOpened { thread, .. } | SourceEvent::MessagePosted { thread, .. } => {
            thread.thread_id
        }
        SourceEvent::AskResolved { thread_id, .. } | SourceEvent::ThreadMoved { thread_id, .. } => {
            *thread_id
        }
    }
}

/// A quiet row for a thread seen for the first time, with the message that revealed it.
fn new_row(thread: &ThreadMeta, author: &str, preview: String, at: DateTime<Utc>) -> ThreadRow {
    ThreadRow {
        thread_id: thread.thread_id,
        channel_slug: thread.channel_slug.trim().to_owned(),
        business_id: thread.business_id,
        title: cut(thread.title.trim(), LABEL_CHARS).to_owned(),
        state: "quiet".to_owned(),
        ask_id: None,
        ask_kind: None,
        with_kind: thread.with.map(|w| w.kind().to_owned()),
        with_entrepreneur_id: thread.with.and_then(|w| w.entrepreneur_id()),
        waiting_since: None,
        last_author: cut(author.trim(), LABEL_CHARS).to_owned(),
        last_preview: preview,
        last_at: at,
        resolved_at: None,
        resolved_by: None,
    }
}

/// A message arrived: fill what the row did not know yet and move the `last_*` columns forward in
/// time. An older message never overwrites a newer one.
fn touch(
    row: &mut ThreadRow,
    thread: &ThreadMeta,
    author: &str,
    preview: String,
    at: DateTime<Utc>,
) {
    if row.business_id.is_none() {
        row.business_id = thread.business_id;
    }
    if row.with_kind.is_none() {
        row.with_kind = thread.with.map(|w| w.kind().to_owned());
        row.with_entrepreneur_id = thread.with.and_then(|w| w.entrepreneur_id());
    }
    if row.last_at <= at {
        row.last_author = cut(author.trim(), LABEL_CHARS).to_owned();
        row.last_preview = preview;
        row.last_at = at;
    }
}

/// Apply `events` (already in sequence order and validated) to the rows `existing` and return the
/// rows that changed, in thread order.
///
/// * A message makes the thread (quiet) when it is new, and otherwise only moves `last_*` forward.
/// * An ask opening makes the thread wait from that moment, on that ask.
/// * An ask resolving applies only to the ask the thread is waiting on right now: the first
///   resolution wins, and a late or repeated one changes nothing.
/// * A move changes the channel of a thread the inbox knows; for an unknown thread there is
///   nothing to move (its first message names its channel).
pub(super) fn fold(existing: Vec<ThreadRow>, events: &[SourceEvent]) -> Vec<ThreadRow> {
    let before: HashMap<Uuid, ThreadRow> = existing
        .into_iter()
        .map(|row| (row.thread_id, row))
        .collect();
    let mut rows = before.clone();
    let mut seen: HashSet<Uuid> = HashSet::new();
    for event in events {
        seen.insert(thread_of(event));
        match event {
            SourceEvent::MessagePosted {
                thread,
                author,
                text,
                at,
                ..
            } => {
                let preview = preview(text);
                match rows.get_mut(&thread.thread_id) {
                    Some(row) => touch(row, thread, author, preview, *at),
                    None => {
                        rows.insert(thread.thread_id, new_row(thread, author, preview, *at));
                    }
                }
            }
            SourceEvent::AskOpened {
                thread,
                ask_id,
                ask_kind,
                author,
                text,
                at,
                ..
            } => {
                let preview = preview(text);
                let row = match rows.entry(thread.thread_id) {
                    std::collections::hash_map::Entry::Occupied(entry) => {
                        let row = entry.into_mut();
                        touch(row, thread, author, preview, *at);
                        row
                    }
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(new_row(thread, author, preview, *at))
                    }
                };
                row.state = "waiting".to_owned();
                row.ask_id = Some(*ask_id);
                row.ask_kind = Some(ask_kind.trim().to_owned());
                row.waiting_since = Some(*at);
                row.resolved_at = None;
                row.resolved_by = None;
            }
            SourceEvent::AskResolved {
                thread_id,
                ask_id,
                resolved_by,
                at,
                ..
            } => {
                if let Some(row) = rows.get_mut(thread_id) {
                    if row.state == "waiting" && row.ask_id == Some(*ask_id) {
                        row.state = "quiet".to_owned();
                        row.waiting_since = None;
                        row.resolved_at = Some(*at);
                        row.resolved_by = Some(cut(resolved_by.trim(), LABEL_CHARS).to_owned());
                    }
                }
            }
            SourceEvent::ThreadMoved {
                thread_id,
                channel_slug,
                ..
            } => {
                if let Some(row) = rows.get_mut(thread_id) {
                    row.channel_slug = channel_slug.trim().to_owned();
                }
            }
        }
    }
    let mut changed: Vec<ThreadRow> = rows
        .into_iter()
        .filter(|(id, row)| seen.contains(id) && before.get(id) != Some(row))
        .map(|(_, row)| row)
        .collect();
    changed.sort_unstable_by_key(|row| row.thread_id);
    changed
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::*;
    use crate::ss::p6::inbox::model::With;

    fn at(minutes: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 1, 8, 0, 0).unwrap() + chrono::Duration::minutes(minutes)
    }

    fn meta() -> ThreadMeta {
        ThreadMeta {
            thread_id: Uuid::from_u128(1),
            channel_slug: "previews".to_owned(),
            business_id: None,
            title: "Corner Bakery".to_owned(),
            with: Some(With::SignalStory),
        }
    }

    fn opened(seq: i64, ask: u128, minute: i64) -> SourceEvent {
        SourceEvent::AskOpened {
            seq,
            thread: meta(),
            ask_id: Uuid::from_u128(ask),
            ask_kind: "daily_list".to_owned(),
            author: "agent:scout".to_owned(),
            text: "Approve".to_owned(),
            at: at(minute),
        }
    }

    fn resolved(seq: i64, ask: u128, minute: i64) -> SourceEvent {
        SourceEvent::AskResolved {
            seq,
            thread_id: Uuid::from_u128(1),
            ask_id: Uuid::from_u128(ask),
            resolved_by: "person:ada".to_owned(),
            at: at(minute),
        }
    }

    #[test]
    fn a_history_folds_to_the_same_row_in_one_batch_or_two() {
        let events = vec![
            opened(1, 7, 0),
            resolved(2, 7, 5),
            opened(3, 8, 9),
            resolved(4, 7, 10),
        ];
        let whole = fold(Vec::new(), &events);
        let first = fold(Vec::new(), &events[..2]);
        let second = fold(first, &events[2..]);
        assert_eq!(whole.len(), 1);
        // The second batch reports the row it changed, and it is the same final row.
        assert_eq!(second, whole);
        assert_eq!(whole[0].state, "waiting");
        assert_eq!(whole[0].ask_id, Some(Uuid::from_u128(8)));
        assert_eq!(whole[0].resolved_at, None);
    }

    #[test]
    fn replaying_what_is_already_there_writes_nothing() {
        let events = vec![opened(1, 7, 0), resolved(2, 7, 5)];
        let done = fold(Vec::new(), &events);
        assert_eq!(done[0].state, "quiet");
        assert!(fold(done, &events).is_empty());
    }
}
