//! Where the inbox projector reads from.
//!
//! The inbox is fed through one trait, [`InboxSource`]. The adapter that maps the Phase 2 to 5
//! tables to [`SourceEvent`] is written in Task 34 and is the only file that knows their names;
//! until then the tests use [`FakeSource`].

use async_trait::async_trait;

use super::model::SourceEvent;

/// Why a source could not give its events (its database was down, its tables are not there).
#[derive(Debug, thiserror::Error)]
#[error("inbox source failed: {0}")]
pub struct SourceError(pub String);

/// The checkpoint name the projector uses when a source does not name itself.
pub const DEFAULT_SOURCE_NAME: &str = "main";

/// A feed of thread events with sequence numbers that only go up.
///
/// # What a source must guarantee
///
/// The projector remembers one number per source, the last sequence number it applied, and asks
/// for "everything after it". That is only correct if a source **never makes an event with a
/// lower sequence number visible after one with a higher number has been served**. If event 41
/// becomes readable only after event 42 was already read, the checkpoint is past 41 and the
/// projector never sees it: the event is skipped for good and the inbox quietly disagrees with the
/// real threads and asks.
///
/// This rules out numbering events with a plain database sequence (a `bigserial`) taken inside
/// concurrent transactions: transaction A takes 41, transaction B takes 42 and commits first, the
/// projector reads 42 and moves on, and A commits 41 later. A source over such a table has to
/// number events in commit order (for example from one writer, or a counter taken under one lock
/// at commit time), or only serve events up to a point every earlier transaction has finished.
/// The adapter for Phases 2 to 5 (Task 34) must keep this rule and prove it with a test that
/// commits out of order.
///
/// Events for one thread must be given in the order they happened. Ask ids are unique per ask.
#[async_trait]
pub trait InboxSource: Send + Sync {
    /// The name this source's checkpoint is kept under. One name, one place in the feed: two
    /// sources that share a name would share a position. Sources with different names have their
    /// own checkpoints but run under the one projector lock, one batch at a time.
    fn name(&self) -> &str {
        DEFAULT_SOURCE_NAME
    }

    /// The events with a sequence number greater than `seq`, oldest first, at most `limit` of
    /// them. Every event carries its own sequence number, and they must be strictly increasing
    /// (see the guarantee above: a number that has been served is never followed by a lower one
    /// that appears later).
    async fn events_since(&self, seq: i64, limit: usize) -> Result<Vec<SourceEvent>, SourceError>;
}

#[cfg(test)]
pub(crate) use fake::{ask_id, thread_id, FakeSource};

#[cfg(test)]
mod fake {
    use chrono::{Duration, TimeZone, Utc};
    use uuid::Uuid;

    use super::*;
    use crate::ss::p6::inbox::model::{ThreadMeta, With};

    /// A scripted source: a fixed list of events, served in sequence order.
    #[derive(Debug, Clone)]
    pub(crate) struct FakeSource {
        events: Vec<SourceEvent>,
        name: Option<String>,
    }

    /// The id of the nth fake thread.
    pub(crate) fn thread_id(n: i64) -> Uuid {
        Uuid::from_u128(0x7000_0000_0000_0000_0000_0000_0000_0000 + n as u128)
    }

    /// The id of the nth fake ask.
    pub(crate) fn ask_id(n: i64) -> Uuid {
        Uuid::from_u128(0xa000_0000_0000_0000_0000_0000_0000_0000 + n as u128)
    }

    fn meta(n: i64) -> ThreadMeta {
        ThreadMeta {
            thread_id: thread_id(n),
            channel_slug: ["today", "outreach", "previews", "going-live"][(n % 4) as usize]
                .to_owned(),
            business_id: Some(Uuid::from_u128(
                0xb000_0000_0000_0000_0000_0000_0000_0000 + n as u128,
            )),
            title: format!("Thread {n}"),
            with: if n % 5 == 0 {
                Some(With::Entrepreneur(Uuid::from_u128(
                    0xe000_0000_0000_0000_0000_0000_0000_0000 + n as u128,
                )))
            } else {
                Some(With::SignalStory)
            },
        }
    }

    impl FakeSource {
        /// `n` events, seq 1 to `n`, each in a thread of its own: every third is an ask opening,
        /// the rest are messages.
        pub(crate) fn with(n: i64) -> Self {
            let base = Utc.with_ymd_and_hms(2026, 12, 1, 8, 0, 0).unwrap();
            let events = (1..=n)
                .map(|seq| {
                    let at = base + Duration::seconds(seq);
                    if seq % 3 == 0 {
                        SourceEvent::AskOpened {
                            seq,
                            thread: meta(seq),
                            ask_id: ask_id(seq),
                            ask_kind: "daily_list".to_owned(),
                            author: "agent:scout".to_owned(),
                            text: format!("Approve list {seq}"),
                            at,
                        }
                    } else {
                        SourceEvent::MessagePosted {
                            seq,
                            thread: meta(seq),
                            author: "agent:support".to_owned(),
                            text: format!("Message {seq}"),
                            at,
                        }
                    }
                })
                .collect();
            Self { events, name: None }
        }

        /// A source that serves exactly these events (their seq must already go up).
        pub(crate) fn from_events(events: Vec<SourceEvent>) -> Self {
            Self { events, name: None }
        }

        /// The same source under another checkpoint name.
        pub(crate) fn named(mut self, name: &str) -> Self {
            self.name = Some(name.to_owned());
            self
        }

        /// Make the event with this seq one the projector refuses (it names no channel, or no
        /// resolver), so a batch that contains it fails validation before anything is written.
        pub(crate) fn fail_at(mut self, seq: i64) -> Self {
            for event in &mut self.events {
                if event.seq() != seq {
                    continue;
                }
                match event {
                    SourceEvent::AskOpened { thread, .. }
                    | SourceEvent::MessagePosted { thread, .. } => thread.channel_slug.clear(),
                    SourceEvent::ThreadMoved { channel_slug, .. } => channel_slug.clear(),
                    SourceEvent::AskResolved { resolved_by, .. } => resolved_by.clear(),
                }
            }
            self
        }
    }

    #[async_trait]
    impl InboxSource for FakeSource {
        fn name(&self) -> &str {
            self.name.as_deref().unwrap_or(DEFAULT_SOURCE_NAME)
        }

        async fn events_since(
            &self,
            seq: i64,
            limit: usize,
        ) -> Result<Vec<SourceEvent>, SourceError> {
            Ok(self
                .events
                .iter()
                .filter(|e| e.seq() > seq)
                .take(limit)
                .cloned()
                .collect())
        }
    }
}
