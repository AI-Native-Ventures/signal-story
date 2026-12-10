//! The messages index: every WhatsApp or app message the sender sends and the inbound adapter
//! receives is written once to `ss_messages`, and its thread is kept in step.
//!
//! [`index_in_tx`] runs inside the caller's transaction (one line in the sender, one in the
//! inbound adapter). It makes the business's thread on first use, inserts the message, and keeps
//! `last_message_at`, `unanswered`, `needs_you` and `last_heard_at` of the thread:
//!
//! * a message from the owner (`in`) marks the thread unanswered and is the owner's latest word;
//! * a reply from an agent, an admin or an entrepreneur (`out`) answers it;
//! * a reply from an admin also takes the thread out of Needs you (a person has stepped in);
//! * a notice or a system message answers nothing.
//!
//! An agent that sends a message is recorded as a participant of the thread the first time it
//! works there (`ON CONFLICT DO NOTHING`, so a participant who was taken off stays off). An
//! entrepreneur is never added here: a participant row grants an entrepreneur access to the
//! thread, so only [`super::threads::add_participant`] (Phase 5's assignment) makes that row.
//!
//! A message that was indexed before (same WhatsApp message id or same Nostr event id) is not
//! indexed again and changes nothing: a retried send or a replayed webhook is safe.
//!
//! Cost shape: one probe of `ss_threads_business_unique` (plus one insert the first time), one
//! insert into `ss_messages` (two partial unique index probes), one update of the thread row and,
//! for an agent's message, one insert into `ss_thread_participants` (a primary key probe).

use sqlx::PgConnection;
use uuid::Uuid;

use super::threads::{ensure_thread, ThreadError};

/// The longest body that is indexed, in characters (WhatsApp's own limit is 4,096).
pub const MAX_BODY_CHARS: usize = 20_000;

/// The longest participant id the table takes (the same limit [`super::threads::add_participant`] keeps).
const MAX_PARTICIPANT_CHARS: usize = 100;

/// Which way a message went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// From the owner to us.
    In,
    /// From us to the owner.
    Out,
}

impl Direction {
    fn as_str(self) -> &'static str {
        match self {
            Direction::In => "in",
            Direction::Out => "out",
        }
    }
}

/// Where a message travelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    /// WhatsApp.
    Whatsapp,
    /// The owner portal.
    App,
    /// A WhatsApp notice (a template message that answers nothing).
    Notice,
}

impl Channel {
    fn as_str(self) -> &'static str {
        match self {
            Channel::Whatsapp => "whatsapp",
            Channel::App => "app",
            Channel::Notice => "notice",
        }
    }
}

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SenderKind {
    /// One of the agents.
    Agent,
    /// An admin.
    Admin,
    /// The business owner.
    Owner,
    /// An entrepreneur.
    Entrepreneur,
    /// The system (notices, receipts).
    System,
}

impl SenderKind {
    fn as_str(self) -> &'static str {
        match self {
            SenderKind::Agent => "agent",
            SenderKind::Admin => "admin",
            SenderKind::Owner => "owner",
            SenderKind::Entrepreneur => "entrepreneur",
            SenderKind::System => "system",
        }
    }
}

/// One message to index.
#[derive(Debug, Clone)]
pub struct IndexMsg {
    /// The business the conversation is with.
    pub business: Uuid,
    /// Which way it went.
    pub direction: Direction,
    /// Where it travelled.
    pub channel: Channel,
    /// Who wrote it.
    pub sender_kind: SenderKind,
    /// The admin id, agent slug or entrepreneur id, when the sender has one.
    pub sender_id: Option<String>,
    /// The words. Stored and shown as text, never run.
    pub body: String,
    /// Colony's `whatsapp_messages.id` for this message, when it travelled by WhatsApp.
    pub whatsapp_message_id: Option<Uuid>,
    /// The Nostr event of the same message, when there is one.
    pub nostr_event_id: Option<String>,
}

/// What indexing did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Indexed {
    /// The business's thread.
    pub thread_id: Uuid,
    /// The message row (the existing one when `created` is false).
    pub message_id: Uuid,
    /// False when this message was indexed before and nothing was changed.
    pub created: bool,
}

/// Why a message was not indexed.
#[derive(Debug, thiserror::Error)]
pub enum IndexError {
    /// No business has this id.
    #[error("no business with that id")]
    UnknownBusiness,
    /// The direction, channel and sender do not fit together.
    #[error("{0}")]
    Incoherent(&'static str),
    /// The body is longer than [`MAX_BODY_CHARS`].
    #[error("the message body is longer than {MAX_BODY_CHARS} characters")]
    BodyTooLong,
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

impl From<ThreadError> for IndexError {
    fn from(e: ThreadError) -> Self {
        match e {
            ThreadError::UnknownBusiness => IndexError::UnknownBusiness,
            ThreadError::BadParticipant => IndexError::Incoherent("bad participant"),
            ThreadError::Database(e) => IndexError::Database(e),
        }
    }
}

/// Whether the pieces of a message fit together: only the owner writes `in`, and a notice is a
/// message from us that nobody answers.
fn check(msg: &IndexMsg) -> Result<(), IndexError> {
    match (msg.direction, msg.sender_kind) {
        (Direction::In, SenderKind::Owner) => {}
        (Direction::In, _) => {
            return Err(IndexError::Incoherent(
                "a message that came in was written by the owner",
            ))
        }
        (Direction::Out, SenderKind::Owner) => {
            return Err(IndexError::Incoherent(
                "a message that went out was not written by the owner",
            ))
        }
        (Direction::Out, _) => {}
    }
    if msg.channel == Channel::Notice && msg.direction == Direction::In {
        return Err(IndexError::Incoherent("a notice goes out"));
    }
    if msg.body.chars().count() > MAX_BODY_CHARS {
        return Err(IndexError::BodyTooLong);
    }
    Ok(())
}

/// Index one message and keep its thread in step. See the module docs.
pub async fn index_in_tx(tx: &mut PgConnection, msg: IndexMsg) -> Result<Indexed, IndexError> {
    check(&msg)?;
    let thread_id = ensure_thread(tx, msg.business).await?;

    // The time comes from the clock of the statement, not the transaction, so two messages
    // indexed in one transaction keep their order.
    let inserted: Option<(Uuid, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        "INSERT INTO ss_messages \
             (thread_id, business_id, direction, channel, sender_kind, sender_id, body, \
              whatsapp_message_id, nostr_event_id, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, clock_timestamp()) \
         ON CONFLICT DO NOTHING \
         RETURNING id, created_at",
    )
    .bind(thread_id)
    .bind(msg.business)
    .bind(msg.direction.as_str())
    .bind(msg.channel.as_str())
    .bind(msg.sender_kind.as_str())
    .bind(msg.sender_id.as_deref())
    .bind(&msg.body)
    .bind(msg.whatsapp_message_id)
    .bind(msg.nostr_event_id.as_deref())
    .fetch_optional(&mut *tx)
    .await?;

    let Some((message_id, at)) = inserted else {
        // Indexed before: find that row and change nothing.
        let existing: Uuid = sqlx::query_scalar(
            "SELECT id FROM ss_messages \
             WHERE (whatsapp_message_id IS NOT NULL AND whatsapp_message_id = $1) \
                OR (nostr_event_id IS NOT NULL AND nostr_event_id = $2) \
             ORDER BY created_at LIMIT 1",
        )
        .bind(msg.whatsapp_message_id)
        .bind(msg.nostr_event_id.as_deref())
        .fetch_one(&mut *tx)
        .await?;
        return Ok(Indexed {
            thread_id,
            message_id: existing,
            created: false,
        });
    };

    let from_owner = msg.direction == Direction::In;
    let answers = msg.direction == Direction::Out
        && msg.channel != Channel::Notice
        && matches!(
            msg.sender_kind,
            SenderKind::Agent | SenderKind::Admin | SenderKind::Entrepreneur
        );
    let admin_steps_in = answers && msg.sender_kind == SenderKind::Admin;
    sqlx::query(
        "UPDATE ss_threads SET \
             last_message_at = greatest(last_message_at, $2), \
             unanswered = CASE WHEN $3 THEN true WHEN $4 THEN false ELSE unanswered END, \
             needs_you = CASE WHEN $5 THEN false ELSE needs_you END, \
             last_heard_at = CASE WHEN $3 THEN greatest(last_heard_at, $2) ELSE last_heard_at END \
         WHERE id = $1",
    )
    .bind(thread_id)
    .bind(at)
    .bind(from_owner)
    .bind(answers)
    .bind(admin_steps_in)
    .execute(&mut *tx)
    .await?;
    // Agents get a participant row on first work. Never an entrepreneur: that row grants access.
    if msg.sender_kind == SenderKind::Agent {
        if let Some(slug) = msg
            .sender_id
            .as_deref()
            .filter(|s| !s.is_empty() && s.chars().count() <= MAX_PARTICIPANT_CHARS)
        {
            sqlx::query(
                "INSERT INTO ss_thread_participants \
                     (thread_id, participant_kind, participant_id, added_by) \
                 VALUES ($1, 'agent', $2, 'system') \
                 ON CONFLICT (thread_id, participant_kind, participant_id) DO NOTHING",
            )
            .bind(thread_id)
            .bind(slug)
            .execute(&mut *tx)
            .await?;
        }
    }
    Ok(Indexed {
        thread_id,
        message_id,
        created: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(direction: Direction, channel: Channel, sender_kind: SenderKind) -> IndexMsg {
        IndexMsg {
            business: Uuid::nil(),
            direction,
            channel,
            sender_kind,
            sender_id: None,
            body: "hello".into(),
            whatsapp_message_id: None,
            nostr_event_id: None,
        }
    }

    #[test]
    fn only_the_owner_writes_what_comes_in() {
        use Direction::*;
        use SenderKind::*;
        assert!(check(&msg(In, Channel::Whatsapp, Owner)).is_ok());
        assert!(check(&msg(In, Channel::App, Owner)).is_ok());
        for other in [Agent, Admin, Entrepreneur, System] {
            assert!(check(&msg(In, Channel::Whatsapp, other)).is_err());
        }
        assert!(check(&msg(Out, Channel::Whatsapp, Owner)).is_err());
        for other in [Agent, Admin, Entrepreneur, System] {
            assert!(check(&msg(Out, Channel::Whatsapp, other)).is_ok());
        }
    }

    #[test]
    fn a_notice_goes_out_and_a_long_body_is_refused() {
        assert!(check(&msg(Direction::Out, Channel::Notice, SenderKind::System)).is_ok());
        assert!(check(&msg(Direction::In, Channel::Notice, SenderKind::Owner)).is_err());
        let mut long = msg(Direction::Out, Channel::Whatsapp, SenderKind::Agent);
        long.body = "x".repeat(MAX_BODY_CHARS + 1);
        assert!(matches!(check(&long), Err(IndexError::BodyTooLong)));
        long.body = "x".repeat(MAX_BODY_CHARS);
        assert!(check(&long).is_ok());
    }
}
