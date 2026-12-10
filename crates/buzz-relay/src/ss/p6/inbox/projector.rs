//! The inbox projector: reads events from an [`InboxSource`] and keeps `ss_inbox_threads` in step.
//!
//! One batch is one transaction. It takes the one projector lock (the same lock for every source,
//! so two sources cannot fold the same thread at the same time), reads the checkpoint, asks the
//! source for the next events, works out the new rows and moves the checkpoint to the last event,
//! then commits. A failure anywhere (a bad event, the database, the source) rolls the whole batch
//! back, checkpoint included, so the next run reads from the old checkpoint and nothing is lost or
//! skipped. Replaying events that were already applied is harmless: every rule in [`fold`] is a
//! function of the event and the row it meets, never of the clock or of how often it runs.
//!
//! A thread can have several asks open at once. The projector keeps every open ask (a row in
//! `ss_inbox_open_asks`) and the thread row summarises them: the thread waits while any ask is
//! open, on the oldest one. Resolving one ask while another is open keeps the thread waiting.
//!
//! Cost shape: a batch is at most `limit` events (500 in production) and is a fixed number of
//! statements whatever its size: one read-and-lock of the rows the batch touches, one read of
//! their open asks, one upsert of the rows that changed, one delete and one insert of open asks,
//! one checkpoint upsert. The events are folded in memory, in sequence order, so a thread that
//! moves five times in a batch is written once.
//!
//! Failure shape: nothing here catches and carries on. A bad event stops the projector at that
//! event, every run, and the error ([`ProjectorError::BadEvent`]) names its sequence number, its
//! kind and its thread, so the stall is loud instead of an event silently missing from the inbox.
//! The runner that calls [`run_batch`] (Task 34) must not swallow that error: it has to leave a
//! durable record of the stall (what stopped, at which event, since when) and raise an alert,
//! because every event behind the bad one waits until the data or the code is fixed. Nothing in
//! this file does that, because nothing calls [`run_batch`] yet.

use std::collections::{HashMap, HashSet};

use std::collections::BTreeMap;

use buzz_db::ss_p6::inbox::{self as store, OpenAskRow, ThreadRow};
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
    /// An event is missing something the inbox needs. The batch is rolled back and every later run
    /// stops here again until the event or the code changes: the caller must record and alert.
    #[error("inbox event {seq} ({kind} in thread {thread_id}) is not usable: {reason}")]
    BadEvent {
        /// The event's sequence number.
        seq: i64,
        /// Which kind of event it is (`ask_opened`, `ask_resolved`, `message_posted`,
        /// `thread_moved`).
        kind: &'static str,
        /// The thread it is about.
        thread_id: Uuid,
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

/// What one [`run_batch`] call did. A loop that drains a source runs until [`BatchOutcome::CaughtUp`];
/// [`BatchOutcome::Busy`] is not the end: another projector holds the lock and is applying events,
/// so the loop should wait and try again (stopping there would leave events unread).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchOutcome {
    /// This many events (at least one) were applied and the checkpoint moved to the last of them.
    Applied(usize),
    /// The source has nothing after the checkpoint: the inbox is up to date with it.
    CaughtUp,
    /// Another projector holds the inbox lock. Nothing was read or written.
    Busy,
}

impl BatchOutcome {
    /// How many events this call applied (0 for [`BatchOutcome::CaughtUp`] and
    /// [`BatchOutcome::Busy`]).
    pub fn applied(self) -> usize {
        match self {
            BatchOutcome::Applied(n) => n,
            BatchOutcome::CaughtUp | BatchOutcome::Busy => 0,
        }
    }
}

/// Apply the next batch of up to `limit` events from `source`. See [`BatchOutcome`] for the three
/// things that can happen. Every error rolls the whole batch back; the one caller that keeps the
/// projector running (Task 34) must record a [`ProjectorError::BadEvent`] or
/// [`ProjectorError::BadSource`] durably and alert, not log and retry quietly.
pub async fn run_batch<S>(
    pool: &PgPool,
    source: &S,
    limit: usize,
) -> Result<BatchOutcome, ProjectorError>
where
    S: InboxSource + ?Sized,
{
    if limit == 0 {
        return Ok(BatchOutcome::CaughtUp);
    }
    let name = source.name();
    let mut tx = pool.begin().await?;
    if !store::try_lock_projector(&mut tx).await? {
        return Ok(BatchOutcome::Busy);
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
        return Ok(BatchOutcome::CaughtUp);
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
            .map_err(|reason| ProjectorError::BadEvent {
                seq,
                kind: event.kind(),
                thread_id: event.thread_id(),
                reason,
            })?;
    }

    let mut ids: Vec<Uuid> = events.iter().map(SourceEvent::thread_id).collect();
    ids.sort_unstable();
    ids.dedup();
    let existing = store::lock_threads(&mut tx, &ids).await?;
    let open = store::open_asks_of(&mut tx, &ids).await?;
    let folded = fold(existing, open, &events);
    store::upsert_threads(&mut tx, &folded.threads).await?;
    store::close_asks(&mut tx, &folded.closed).await?;
    store::open_asks(&mut tx, &folded.opened).await?;
    store::set_checkpoint(&mut tx, name, last).await?;
    tx.commit().await?;
    Ok(BatchOutcome::Applied(events.len()))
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

/// What a batch changes: the thread rows to write and the open asks to remove and to add.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Folded {
    /// The thread rows that changed, in thread order.
    pub threads: Vec<ThreadRow>,
    /// The (thread, ask) pairs that are no longer open.
    pub closed: Vec<(Uuid, Uuid)>,
    /// The asks that are open now and were not.
    pub opened: Vec<OpenAskRow>,
}

/// The asks open in one thread, by ask id.
type Open = BTreeMap<Uuid, OpenAskRow>;

/// Make the thread row say what its open asks say: waiting on the oldest of them (ties go to the
/// smaller ask id), with no resolution on it. Does nothing when no ask is open.
fn summarise(row: &mut ThreadRow, open: &Open) {
    let Some(oldest) = open.values().min_by_key(|a| (a.opened_at, a.ask_id)) else {
        return;
    };
    row.state = "waiting".to_owned();
    row.ask_id = Some(oldest.ask_id);
    row.ask_kind = Some(oldest.ask_kind.clone());
    row.waiting_since = Some(oldest.opened_at);
    row.resolved_at = None;
    row.resolved_by = None;
}

/// Apply `events` (already in sequence order and validated) to the rows `existing` and the asks
/// `open` and return what changed.
///
/// * A message makes the thread (quiet) when it is new, and otherwise only moves `last_*` forward.
/// * An ask opening adds it to the thread's open asks. The thread waits while it has any, on the
///   oldest, since that one opened. An ask that is already open is left as it is.
/// * An ask resolving applies only to an ask that is open: the first resolution wins, and a late
///   or repeated one changes nothing. When other asks are still open the thread keeps waiting on
///   the oldest of them; when it was the last one the thread goes quiet, keeping that ask and who
///   resolved it.
/// * A move changes the channel of a thread the inbox knows; for an unknown thread there is
///   nothing to move (its first message names its channel).
pub(super) fn fold(
    existing: Vec<ThreadRow>,
    open: Vec<OpenAskRow>,
    events: &[SourceEvent],
) -> Folded {
    let before: HashMap<Uuid, ThreadRow> = existing
        .into_iter()
        .map(|row| (row.thread_id, row))
        .collect();
    let mut asks_before: HashMap<Uuid, Open> = HashMap::new();
    for ask in open {
        asks_before
            .entry(ask.thread_id)
            .or_default()
            .insert(ask.ask_id, ask);
    }
    let mut rows = before.clone();
    let mut asks = asks_before.clone();
    let mut seen: HashSet<Uuid> = HashSet::new();
    for event in events {
        seen.insert(event.thread_id());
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
                let open = asks.entry(thread.thread_id).or_default();
                open.entry(*ask_id).or_insert_with(|| OpenAskRow {
                    thread_id: thread.thread_id,
                    ask_id: *ask_id,
                    ask_kind: ask_kind.trim().to_owned(),
                    opened_at: *at,
                });
                summarise(row, open);
            }
            SourceEvent::AskResolved {
                thread_id,
                ask_id,
                resolved_by,
                at,
                ..
            } => {
                let Some(row) = rows.get_mut(thread_id) else {
                    continue;
                };
                let open = asks.entry(*thread_id).or_default();
                let Some(closed) = open.remove(ask_id) else {
                    continue;
                };
                if open.is_empty() {
                    row.state = "quiet".to_owned();
                    row.ask_id = Some(closed.ask_id);
                    row.ask_kind = Some(closed.ask_kind);
                    row.waiting_since = None;
                    row.resolved_at = Some(*at);
                    row.resolved_by = Some(cut(resolved_by.trim(), LABEL_CHARS).to_owned());
                } else {
                    summarise(row, open);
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
    let mut folded = Folded::default();
    let mut seen: Vec<Uuid> = seen.into_iter().collect();
    seen.sort_unstable();
    let none = Open::new();
    for id in seen {
        if let Some(row) = rows.get(&id) {
            if before.get(&id) != Some(row) {
                folded.threads.push(row.clone());
            }
        }
        let was = asks_before.get(&id).unwrap_or(&none);
        let now = asks.get(&id).unwrap_or(&none);
        folded.closed.extend(
            was.keys()
                .filter(|ask| !now.contains_key(ask))
                .map(|ask| (id, *ask)),
        );
        folded.opened.extend(
            now.iter()
                .filter(|(ask, _)| !was.contains_key(ask))
                .map(|(_, row)| row.clone()),
        );
    }
    folded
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

    /// Fold `events` onto what is stored and apply the result the way the store does, so the next
    /// fold starts from what this one wrote.
    fn apply(
        threads: &mut Vec<ThreadRow>,
        asks: &mut Vec<OpenAskRow>,
        events: &[SourceEvent],
    ) -> Folded {
        let folded = fold(threads.clone(), asks.clone(), events);
        for row in &folded.threads {
            threads.retain(|t| t.thread_id != row.thread_id);
            threads.push(row.clone());
        }
        asks.retain(|a| !folded.closed.contains(&(a.thread_id, a.ask_id)));
        asks.extend(folded.opened.clone());
        folded
    }

    #[test]
    fn a_history_folds_to_the_same_row_in_one_batch_or_two() {
        let events = vec![
            opened(1, 7, 0),
            resolved(2, 7, 5),
            opened(3, 8, 9),
            resolved(4, 7, 10),
        ];
        let whole = fold(Vec::new(), Vec::new(), &events);
        assert_eq!(whole.threads.len(), 1);
        let (mut threads, mut asks) = (Vec::new(), Vec::new());
        apply(&mut threads, &mut asks, &events[..2]);
        let second = apply(&mut threads, &mut asks, &events[2..]);
        // The second batch reports the row it changed, and it is the same final row.
        assert_eq!(second.threads, whole.threads);
        assert_eq!(whole.threads[0].state, "waiting");
        assert_eq!(whole.threads[0].ask_id, Some(Uuid::from_u128(8)));
        assert_eq!(whole.threads[0].resolved_at, None);
        assert_eq!(whole.opened.len(), 1);
    }

    #[test]
    fn replaying_what_is_already_there_writes_nothing() {
        let events = vec![opened(1, 7, 0), resolved(2, 7, 5)];
        let (mut threads, mut asks) = (Vec::new(), Vec::new());
        apply(&mut threads, &mut asks, &events);
        assert_eq!(threads[0].state, "quiet");
        assert!(asks.is_empty());
        assert_eq!(
            apply(&mut threads, &mut asks, &events),
            Folded::default(),
            "a replay changes no row and no open ask"
        );
    }

    #[test]
    fn two_open_asks_resolve_the_newer_and_the_thread_still_waits_on_the_older() {
        let events = vec![opened(1, 7, 0), opened(2, 8, 5), resolved(3, 8, 9)];
        let folded = fold(Vec::new(), Vec::new(), &events);
        let row = &folded.threads[0];
        assert_eq!(
            (row.state.as_str(), row.ask_id, row.waiting_since),
            ("waiting", Some(Uuid::from_u128(7)), Some(at(0)))
        );
        assert_eq!((row.resolved_at, row.resolved_by.as_deref()), (None, None));
        // Only the older ask stays open.
        assert_eq!(folded.opened.len(), 1);
        assert_eq!(folded.opened[0].ask_id, Uuid::from_u128(7));
        assert!(
            folded.closed.is_empty(),
            "B opened and closed inside the batch"
        );
    }

    #[test]
    fn the_thread_shows_the_oldest_open_ask_and_goes_quiet_when_the_last_resolves() {
        // B opens at an earlier time than A (a source can give them in any order).
        let events = vec![opened(1, 7, 10), opened(2, 8, 5)];
        let (mut threads, mut asks) = (Vec::new(), Vec::new());
        apply(&mut threads, &mut asks, &events);
        assert_eq!(threads[0].ask_id, Some(Uuid::from_u128(8)));
        assert_eq!(threads[0].waiting_since, Some(at(5)));
        // Resolving the oldest moves the thread onto the other one, still waiting.
        let folded = apply(&mut threads, &mut asks, &[resolved(3, 8, 20)]);
        assert_eq!(
            folded.closed,
            vec![(Uuid::from_u128(1), Uuid::from_u128(8))]
        );
        assert_eq!(threads[0].state, "waiting");
        assert_eq!(threads[0].ask_id, Some(Uuid::from_u128(7)));
        assert_eq!(threads[0].waiting_since, Some(at(10)));
        // Resolving the last one makes it quiet, with that ask and its resolution.
        apply(&mut threads, &mut asks, &[resolved(4, 7, 30)]);
        assert_eq!(threads[0].state, "quiet");
        assert_eq!(threads[0].ask_id, Some(Uuid::from_u128(7)));
        assert_eq!(threads[0].resolved_at, Some(at(30)));
        assert!(asks.is_empty());
    }

    #[test]
    fn a_resolution_of_an_ask_that_is_not_open_changes_nothing() {
        let events = vec![opened(1, 7, 0), resolved(2, 99, 5)];
        let folded = fold(Vec::new(), Vec::new(), &events);
        assert_eq!(folded.threads[0].state, "waiting");
        assert_eq!(folded.threads[0].ask_id, Some(Uuid::from_u128(7)));
        assert_eq!(folded.opened.len(), 1);
    }
}
