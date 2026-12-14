//! The events the inbox projector reads, and the checks it makes on each before it writes.
//!
//! An event says what happened in a thread. It never says what the inbox row should look like:
//! the projector works that out, so two sources that describe the same history give the same rows.

use chrono::{DateTime, Utc};
use uuid::Uuid;

pub use buzz_db::ss_p6::inbox::PREVIEW_CHARS;

/// The longest channel address a row holds.
const MAX_SLUG_CHARS: usize = 64;
/// The longest ask kind a row holds.
const MAX_KIND_CHARS: usize = 64;
/// The longest title, author label or resolver reference a row holds.
pub const LABEL_CHARS: usize = 200;

/// Who a thread is with, when it is with someone outside the admins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum With {
    /// A client or lead, talking to Signal Story.
    SignalStory,
    /// An entrepreneur.
    Entrepreneur(Uuid),
}

impl With {
    /// The stored `with_kind` text.
    pub fn kind(self) -> &'static str {
        match self {
            With::SignalStory => "signal_story",
            With::Entrepreneur(_) => "entrepreneur",
        }
    }

    /// The entrepreneur, for `Entrepreneur`.
    pub fn entrepreneur_id(self) -> Option<Uuid> {
        match self {
            With::SignalStory => None,
            With::Entrepreneur(id) => Some(id),
        }
    }
}

/// What the projector needs to know about a thread the first time it sees one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadMeta {
    /// The thread.
    pub thread_id: Uuid,
    /// The channel it is in, as the slug text Phase 2 keeps.
    pub channel_slug: String,
    /// The business it is about, when there is one.
    pub business_id: Option<Uuid>,
    /// Its title.
    pub title: String,
    /// Who it is with, when it is with someone.
    pub with: Option<With>,
}

/// One thing that happened, with the sequence number the source gave it. Sequence numbers only
/// go up: the projector reads "everything after seq N".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceEvent {
    /// An ask opened in a thread. The thread now waits for a person.
    AskOpened {
        /// Position in the source.
        seq: i64,
        /// The thread.
        thread: ThreadMeta,
        /// The ask.
        ask_id: Uuid,
        /// What kind of ask, for example `daily_list`.
        ask_kind: String,
        /// Who raised it (an author label).
        author: String,
        /// What it says. The preview is cut from this.
        text: String,
        /// When it opened.
        at: DateTime<Utc>,
    },
    /// An ask was resolved (approved, rejected, or handled by a stand-in or a rule).
    AskResolved {
        /// Position in the source.
        seq: i64,
        /// The thread.
        thread_id: Uuid,
        /// The ask.
        ask_id: Uuid,
        /// Who resolved it: `person:<uuid>`, `agent:<slug>` or `system`.
        resolved_by: String,
        /// When.
        at: DateTime<Utc>,
    },
    /// A message was posted in a thread.
    MessagePosted {
        /// Position in the source.
        seq: i64,
        /// The thread.
        thread: ThreadMeta,
        /// Who wrote it (an author label).
        author: String,
        /// What it says. The preview is cut from this.
        text: String,
        /// When.
        at: DateTime<Utc>,
    },
    /// A thread moved to another channel.
    ThreadMoved {
        /// Position in the source.
        seq: i64,
        /// The thread.
        thread_id: Uuid,
        /// The channel it is in now.
        channel_slug: String,
    },
}

impl SourceEvent {
    /// The event's position in its source.
    pub fn seq(&self) -> i64 {
        match self {
            SourceEvent::AskOpened { seq, .. }
            | SourceEvent::AskResolved { seq, .. }
            | SourceEvent::MessagePosted { seq, .. }
            | SourceEvent::ThreadMoved { seq, .. } => *seq,
        }
    }

    /// The thread the event is about.
    pub fn thread_id(&self) -> Uuid {
        match self {
            SourceEvent::AskOpened { thread, .. } | SourceEvent::MessagePosted { thread, .. } => {
                thread.thread_id
            }
            SourceEvent::AskResolved { thread_id, .. }
            | SourceEvent::ThreadMoved { thread_id, .. } => *thread_id,
        }
    }

    /// Which kind of event this is, as a short name for errors and logs.
    pub fn kind(&self) -> &'static str {
        match self {
            SourceEvent::AskOpened { .. } => "ask_opened",
            SourceEvent::AskResolved { .. } => "ask_resolved",
            SourceEvent::MessagePosted { .. } => "message_posted",
            SourceEvent::ThreadMoved { .. } => "thread_moved",
        }
    }

    /// The event with every NUL character removed from its text. Postgres cannot store one, and a
    /// message that carries one must not stop the inbox for everyone behind it.
    pub fn without_nul(mut self) -> Self {
        fn strip(text: &mut String) {
            if text.contains('\0') {
                text.retain(|c| c != '\0');
            }
        }
        fn strip_thread(thread: &mut ThreadMeta) {
            strip(&mut thread.channel_slug);
            strip(&mut thread.title);
        }
        match &mut self {
            SourceEvent::AskOpened {
                thread,
                ask_kind,
                author,
                text,
                ..
            } => {
                strip_thread(thread);
                strip(ask_kind);
                strip(author);
                strip(text);
            }
            SourceEvent::MessagePosted {
                thread,
                author,
                text,
                ..
            } => {
                strip_thread(thread);
                strip(author);
                strip(text);
            }
            SourceEvent::AskResolved { resolved_by, .. } => strip(resolved_by),
            SourceEvent::ThreadMoved { channel_slug, .. } => strip(channel_slug),
        }
        self
    }

    /// Check the parts of the event the inbox table needs to be present. A bad event stops the
    /// batch (and rolls it back), because skipping it would drop what it carries without a trace.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            SourceEvent::AskOpened {
                thread,
                ask_kind,
                author,
                ..
            } => {
                check_thread(thread)?;
                check_text("ask kind", ask_kind, MAX_KIND_CHARS)?;
                check_present("author", author)
            }
            SourceEvent::MessagePosted { thread, author, .. } => {
                check_thread(thread)?;
                check_present("author", author)
            }
            SourceEvent::AskResolved { resolved_by, .. } => check_present("resolver", resolved_by),
            SourceEvent::ThreadMoved { channel_slug, .. } => {
                check_text("channel", channel_slug, MAX_SLUG_CHARS)
            }
        }
    }
}

fn check_thread(thread: &ThreadMeta) -> Result<(), String> {
    check_text("channel", &thread.channel_slug, MAX_SLUG_CHARS)?;
    check_present("title", &thread.title)
}

fn check_present(what: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        Err(format!("the {what} is empty"))
    } else {
        Ok(())
    }
}

fn check_text(what: &str, text: &str, max_chars: usize) -> Result<(), String> {
    check_present(what, text)?;
    if text.chars().count() > max_chars {
        return Err(format!("the {what} is longer than {max_chars} characters"));
    }
    Ok(())
}

/// The inbox preview of `text`: whitespace runs (including line breaks) become one space, the ends
/// are trimmed, and the result is cut at [`PREVIEW_CHARS`] characters. It is cut on a character
/// boundary (never in the middle of a UTF-8 sequence).
pub fn preview(text: &str) -> String {
    let mut out = String::new();
    let mut count = 0usize;
    'words: for word in text.split_whitespace() {
        if count > 0 {
            if count == PREVIEW_CHARS {
                break;
            }
            out.push(' ');
            count += 1;
        }
        for c in word.chars() {
            if count == PREVIEW_CHARS {
                break 'words;
            }
            out.push(c);
            count += 1;
        }
    }
    // A space added just before the cut would end the preview on a blank.
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

/// A title or label cut at `max` characters on a character boundary.
pub fn cut(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_cuts_on_a_character_boundary() {
        let text = "é".repeat(200);
        let cut = preview(&text);
        assert_eq!(cut.chars().count(), 160);
        assert_eq!(cut, "é".repeat(160));
    }

    #[test]
    fn preview_collapses_whitespace_and_trims() {
        assert_eq!(preview("  one\n\n two\t three  "), "one two three");
        assert_eq!(preview(""), "");
    }

    #[test]
    fn preview_never_ends_on_a_blank() {
        // 159 letters, a space, then more: the space is char 160 and must not be the last one kept.
        let text = format!("{} more", "a".repeat(159));
        let p = preview(&text);
        assert_eq!(p, "a".repeat(159));
        assert!(p.chars().count() <= PREVIEW_CHARS);
    }

    #[test]
    fn nul_characters_are_removed_before_anything_is_checked() {
        let event = SourceEvent::MessagePosted {
            seq: 1,
            thread: ThreadMeta {
                thread_id: Uuid::nil(),
                channel_slug: "pre\0views".to_owned(),
                business_id: None,
                title: "\0".to_owned(),
                with: None,
            },
            author: "a\0b".to_owned(),
            text: "x\0y".to_owned(),
            at: Utc::now(),
        };
        // A title that was only a NUL is empty once it is gone, and is refused.
        assert!(event.clone().without_nul().validate().is_err());
        let SourceEvent::MessagePosted {
            thread,
            author,
            text,
            ..
        } = event.without_nul()
        else {
            unreachable!()
        };
        assert_eq!(
            (thread.channel_slug.as_str(), author.as_str(), text.as_str()),
            ("previews", "ab", "xy")
        );
    }

    #[test]
    fn cut_keeps_whole_characters() {
        assert_eq!(cut("héllo", 2), "hé");
        assert_eq!(cut("abc", 10), "abc");
    }
}
