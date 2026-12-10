//! Threads and the Messages API: one conversation per business, who may see it, and the four tabs.
//!
//! * `GET /api/ss/threads?tab=needs_you|agents|entrepreneurs|quiet&campaign=&cursor=&limit=`: one
//!   page of one tab and the four tab counts.
//! * `GET /api/ss/threads/{id}?before=&limit=`: one thread, its newest messages (older ones with
//!   `before`).
//! * `GET /api/ss/threads/{id}/info`: the facts card of a thread.
//!
//! All three need `SeeHomePipelineNeeds`, and an admin who holds it reads every thread without a
//! participant row. Everyone else reaches a thread only through [`view_thread`] with a [`Viewer`]:
//! an entrepreneur needs an active participant row (or the answer is "nothing there", the same as
//! a business with no thread, so a stranger learns nothing), never receives the owner's number,
//! and sees every message body through the number filter. Phase 5 and Phase 3 call
//! [`view_thread`], [`add_participant`] and [`remove_participant`]; the sender and the inbound
//! adapter call `messages_index::index_in_tx`.
//!
//! The tabs partition every thread, first match wins: Needs you, With entrepreneurs, Quiet (no
//! word from the owner for `outreach.ignored_hours`, 72, read against the Clock), Agents answering
//! (everything else). See migration 1140.
//!
//! Cost shape (300,000 threads, 3,000,000 messages): a tab page is a keyset range of
//! `(last_message_at DESC, id DESC)` over the partial index of its tab that stops at the page
//! size, with one business probe and one last-message probe per row of the page; the four counts
//! are one grouped query; a thread page is a keyset range of `(thread_id, created_at DESC, id DESC)`
//! that stops at the page size, whatever the table holds.

use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{FromRow, PgConnection, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use buzz_core::ss::clock::Clock;
use buzz_core::ss::number_filter::strip_numbers;
use buzz_core::ss::roles::Permission;

use super::permission::{require, ApiError, CurrentAdmin};
use super::settings::{self, SettingError};

/// Threads in a page when the caller does not say.
pub const DEFAULT_LIST_LIMIT: i64 = 50;
/// Messages in a page when the caller does not say.
pub const DEFAULT_MESSAGE_LIMIT: i64 = 30;
/// The most rows any page holds.
pub const MAX_LIMIT: i64 = 100;
/// Hours without a word from the owner before a thread is Quiet, when the setting is not stored.
pub const DEFAULT_QUIET_HOURS: i64 = 72;
/// The setting that holds those hours.
pub const QUIET_HOURS_KEY: &str = "outreach.ignored_hours";
/// Characters of the last message shown in the list.
const PREVIEW_CHARS: usize = 140;

// ---- vocabulary ----------------------------------------------------------------------------

/// The four lists of the Messages screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// A person must act.
    NeedsYou,
    /// An agent is handling the conversation.
    Agents,
    /// An entrepreneur is a participant.
    Entrepreneurs,
    /// The owner has not written for a long time.
    Quiet,
}

impl Tab {
    /// Every tab, in screen order.
    pub const ALL: [Tab; 4] = [Tab::NeedsYou, Tab::Agents, Tab::Entrepreneurs, Tab::Quiet];

    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Tab::NeedsYou => "needs_you",
            Tab::Agents => "agents",
            Tab::Entrepreneurs => "entrepreneurs",
            Tab::Quiet => "quiet",
        }
    }
}

impl FromStr for Tab {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        Tab::ALL.into_iter().find(|t| t.as_str() == text).ok_or(())
    }
}

/// Who a participant is, besides the admins who read every thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParticipantKind {
    /// One of the seven agents (by slug).
    Agent,
    /// An entrepreneur (by id).
    Entrepreneur,
    /// The business owner themselves (Phase 3).
    ClientOwner,
}

impl ParticipantKind {
    /// The stored text.
    pub fn as_str(self) -> &'static str {
        match self {
            ParticipantKind::Agent => "agent",
            ParticipantKind::Entrepreneur => "entrepreneur",
            ParticipantKind::ClientOwner => "client_owner",
        }
    }
}

/// Who is looking at a thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Viewer {
    /// An admin who holds `SeeHomePipelineNeeds`.
    Admin,
    /// An entrepreneur, by id. Needs an active participant row.
    Entrepreneur(Uuid),
    /// The owner of this business, in the owner portal.
    Client(Uuid),
}

/// Why a thread write failed.
#[derive(Debug, thiserror::Error)]
pub enum ThreadError {
    /// No business has this id.
    #[error("no business with that id")]
    UnknownBusiness,
    /// The participant id is empty or too long.
    #[error("a participant needs an id of 1 to 100 characters")]
    BadParticipant,
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

pub(crate) fn is_foreign_key_violation(error: &sqlx::Error) -> bool {
    error
        .as_database_error()
        .and_then(|e| e.code())
        .is_some_and(|code| code == "23503")
}

// ---- records -------------------------------------------------------------------------------

/// One participant row.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct Participant {
    /// `agent`, `entrepreneur` or `client_owner`.
    pub participant_kind: String,
    /// The slug or id.
    pub participant_id: String,
    /// Who added them.
    pub added_by: Option<String>,
    /// When.
    pub added_at: DateTime<Utc>,
    /// Set once they were removed.
    pub removed_at: Option<DateTime<Utc>>,
}

/// A thread with its business and participants: everything the views are made from.
#[derive(Debug, Clone, FromRow)]
pub struct ThreadRecord {
    /// The thread id.
    pub id: Uuid,
    /// The business.
    pub business_id: Uuid,
    /// The business's name.
    pub business_name: String,
    /// The owner's name.
    pub contact_name: Option<String>,
    /// The owner's number (digits). Only an admin view carries it.
    pub wa_id: Option<String>,
    /// The pipeline stage.
    pub stage: String,
    /// The campaign that found the business.
    pub campaign_id: Option<Uuid>,
    /// Its name.
    pub campaign_name: Option<String>,
    /// The newest message.
    pub last_message_at: DateTime<Utc>,
    /// The owner's last word, or the thread's start.
    pub last_heard_at: DateTime<Utc>,
    /// When the thread began.
    pub created_at: DateTime<Utc>,
    /// The owner wrote and nobody has answered.
    pub unanswered: bool,
    /// A person must act.
    pub needs_you: bool,
    /// The business's number is on the stop list.
    pub flagged_by_stop: bool,
    /// An entrepreneur takes part.
    pub with_entrepreneur: bool,
    /// Who takes part (not read by the row query: filled by [`load_thread`]).
    #[sqlx(skip)]
    pub participants: Vec<Participant>,
}

/// One message of a thread.
#[derive(Debug, Clone, FromRow)]
pub struct MessageRecord {
    /// The message id.
    pub id: Uuid,
    /// `out` or `in`.
    pub direction: String,
    /// `whatsapp`, `app` or `notice`.
    pub channel: String,
    /// Who wrote it.
    pub sender_kind: String,
    /// The admin id, agent slug or entrepreneur id, when there is one.
    pub sender_id: Option<String>,
    /// The words. Stored and shown as text, never run.
    pub body: String,
    /// The WhatsApp template, for an offer.
    pub template_name: Option<String>,
    /// What an agent read it as.
    pub intent: Option<String>,
    /// An agent's one-line summary.
    pub summary: Option<String>,
    /// When.
    pub created_at: DateTime<Utc>,
}

// ---- cursors -------------------------------------------------------------------------------

/// Where the next page starts: the last row of the page before, as (time, id).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    /// The last row's time, to the microsecond.
    pub at: DateTime<Utc>,
    /// The last row's id (breaks ties between rows at one instant).
    pub id: Uuid,
}

impl fmt::Display for Cursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.at.timestamp_micros(), self.id)
    }
}

impl FromStr for Cursor {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let (micros, id) = text.split_once('.').ok_or(())?;
        let micros: i64 = micros.parse().map_err(|_| ())?;
        Ok(Cursor {
            at: DateTime::from_timestamp_micros(micros).ok_or(())?,
            id: Uuid::parse_str(id).map_err(|_| ())?,
        })
    }
}

// ---- the view of a thread for one viewer ---------------------------------------------------

/// Whether `viewer` may see `thread` at all. An admin always may (the route checks the
/// permission); an entrepreneur needs an active participant row; an owner sees their own business.
pub fn can_view(viewer: &Viewer, thread: &ThreadRecord) -> bool {
    match viewer {
        Viewer::Admin => true,
        Viewer::Client(business) => *business == thread.business_id,
        Viewer::Entrepreneur(id) => {
            let id = id.to_string();
            thread.participants.iter().any(|p| {
                p.participant_kind == ParticipantKind::Entrepreneur.as_str()
                    && p.participant_id == id
                    && p.removed_at.is_none()
            })
        }
    }
}

fn message_json(viewer: &Viewer, m: &MessageRecord) -> Value {
    match viewer {
        Viewer::Admin => json!({
            "id": m.id,
            "direction": m.direction,
            "channel": m.channel,
            "senderKind": m.sender_kind,
            "senderId": m.sender_id,
            "body": m.body,
            "templateName": m.template_name,
            "intent": m.intent,
            "summary": m.summary,
            "at": m.created_at,
        }),
        // An entrepreneur sees every body through the number filter and nothing an agent or an
        // admin wrote about the message (intent, summary).
        Viewer::Entrepreneur(me) => json!({
            "id": m.id,
            "direction": m.direction,
            "channel": m.channel,
            "senderKind": m.sender_kind,
            "mine": m.sender_kind == "entrepreneur"
                && m.sender_id.as_deref() == Some(me.to_string().as_str()),
            "body": strip_numbers(&m.body),
            "at": m.created_at,
        }),
        Viewer::Client(_) => json!({
            "id": m.id,
            "direction": m.direction,
            "channel": m.channel,
            "fromYou": m.direction == "in",
            "body": m.body,
            "at": m.created_at,
        }),
    }
}

/// The thread as `viewer` sees it, or `None` when they may not see it (the route answers 404).
///
/// `messages` is one page as the store returns it, newest first; the view lists them oldest first.
/// An admin gets the owner's number (`waId`); an entrepreneur never does, nor any other field that
/// could hold one, and every body goes through [`strip_numbers`].
pub fn thread_view(
    viewer: &Viewer,
    thread: &ThreadRecord,
    messages: &[MessageRecord],
) -> Option<Value> {
    if !can_view(viewer, thread) {
        return None;
    }
    let list: Vec<Value> = messages
        .iter()
        .rev()
        .map(|m| message_json(viewer, m))
        .collect();
    let mut view = match viewer {
        Viewer::Admin => json!({
            "id": thread.id,
            "businessId": thread.business_id,
            "business": thread.business_name,
            "ownerName": thread.contact_name,
            "waId": thread.wa_id,
            "stage": thread.stage,
            "campaign": thread.campaign_id.map(|id| json!({"id": id, "name": thread.campaign_name})),
            "lastMessageAt": thread.last_message_at,
            "unanswered": thread.unanswered,
            "needsYou": thread.needs_you,
            "flaggedByStop": thread.flagged_by_stop,
            "withEntrepreneur": thread.with_entrepreneur,
        }),
        Viewer::Entrepreneur(_) => json!({
            "id": thread.id,
            "businessId": thread.business_id,
            "business": strip_numbers(&thread.business_name),
            "stage": thread.stage,
        }),
        Viewer::Client(_) => json!({
            "id": thread.id,
            "business": thread.business_name,
        }),
    };
    view["messages"] = Value::Array(list);
    Some(view)
}

// ---- reads ---------------------------------------------------------------------------------

const THREAD_SELECT: &str = "SELECT t.id, t.business_id, b.name AS business_name, b.contact_name, \
        b.wa_id, b.stage, b.campaign_id, c.name AS campaign_name, t.last_message_at, \
        t.last_heard_at, t.created_at, t.unanswered, t.needs_you, t.flagged_by_stop, \
        t.with_entrepreneur \
     FROM ss_threads t \
     JOIN ss_businesses b ON b.id = t.business_id \
     LEFT JOIN ss_campaigns c ON c.id = b.campaign_id";

/// How to find a thread.
#[derive(Debug, Clone, Copy)]
pub enum ThreadKey {
    /// By thread id.
    Id(Uuid),
    /// By business id (one thread per business).
    Business(Uuid),
}

/// A thread and its participants. Two primary key reads.
pub async fn load_thread(
    conn: &mut PgConnection,
    key: ThreadKey,
) -> Result<Option<ThreadRecord>, sqlx::Error> {
    let (sql, id) = match key {
        ThreadKey::Id(id) => (format!("{THREAD_SELECT} WHERE t.id = $1"), id),
        ThreadKey::Business(id) => (format!("{THREAD_SELECT} WHERE t.business_id = $1"), id),
    };
    let Some(mut thread) = sqlx::query_as::<_, ThreadRecord>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
    else {
        return Ok(None);
    };
    thread.participants = sqlx::query_as(
        "SELECT participant_kind, participant_id, added_by, added_at, removed_at \
         FROM ss_thread_participants WHERE thread_id = $1 ORDER BY added_at, participant_id",
    )
    .bind(thread.id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Some(thread))
}

/// One page of a thread's messages, newest first, and the cursor of the next (older) page.
pub async fn load_messages(
    conn: &mut PgConnection,
    thread_id: Uuid,
    before: Option<Cursor>,
    limit: i64,
) -> Result<(Vec<MessageRecord>, Option<Cursor>), sqlx::Error> {
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT id, direction, channel, sender_kind, sender_id, body, template_name, intent, \
                summary, created_at \
         FROM ss_messages WHERE thread_id = ",
    );
    query.push_bind(thread_id);
    if let Some(before) = before {
        query
            .push(" AND (created_at, id) < (")
            .push_bind(before.at)
            .push(", ")
            .push_bind(before.id)
            .push(")");
    }
    query
        .push(" ORDER BY created_at DESC, id DESC LIMIT ")
        .push_bind(limit + 1);
    let mut rows: Vec<MessageRecord> = query.build_query_as().fetch_all(&mut *conn).await?;
    let next = if rows.len() as i64 > limit {
        rows.truncate(limit as usize);
        rows.last().map(|m| Cursor {
            at: m.created_at,
            id: m.id,
        })
    } else {
        None
    };
    Ok((rows, next))
}

/// The thread as `viewer` sees it with its newest page of messages (older ones: `before`), or
/// `None` when there is no such thread or the viewer may not see it. The two cases are the same
/// answer on purpose.
///
/// This is the one door for every viewer who is not reading through the admin routes: Phase 5's
/// chat calls it with [`Viewer::Entrepreneur`], Phase 3's portal with [`Viewer::Client`].
pub async fn view_thread(
    pool: &PgPool,
    viewer: &Viewer,
    key: ThreadKey,
    before: Option<Cursor>,
    limit: Option<i64>,
) -> Result<Option<Value>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    let Some(thread) = load_thread(&mut conn, key).await? else {
        return Ok(None);
    };
    if !can_view(viewer, &thread) {
        return Ok(None);
    }
    let limit = limit.unwrap_or(DEFAULT_MESSAGE_LIMIT).clamp(1, MAX_LIMIT);
    let (messages, next) = load_messages(&mut conn, thread.id, before, limit).await?;
    let Some(mut view) = thread_view(viewer, &thread, &messages) else {
        return Ok(None);
    };
    view["nextBefore"] = json!(next.map(|c| c.to_string()));
    Ok(Some(view))
}

/// Hours without a word from the owner before a thread is Quiet.
pub async fn quiet_after_hours(pool: &PgPool) -> Result<i64, SettingError> {
    match settings::get(pool, QUIET_HOURS_KEY).await {
        Ok(value) => Ok(value
            .as_i64()
            .filter(|hours| (1..=720).contains(hours))
            .unwrap_or(DEFAULT_QUIET_HOURS)),
        Err(SettingError::UnknownKey(_)) => Ok(DEFAULT_QUIET_HOURS),
        Err(other) => Err(other),
    }
}

/// How many threads each tab holds right now. One grouped query over the table (and the businesses
/// when a campaign is asked for).
pub async fn tab_counts(
    pool: &PgPool,
    cutoff: DateTime<Utc>,
    campaign: Option<Uuid>,
) -> Result<[i64; 4], sqlx::Error> {
    let mut query = QueryBuilder::<Postgres>::new("SELECT ");
    for (i, tab) in Tab::ALL.into_iter().enumerate() {
        if i > 0 {
            query.push(", ");
        }
        query.push("count(*) FILTER (WHERE ");
        match tab {
            Tab::NeedsYou => query.push("t.needs_you"),
            Tab::Entrepreneurs => query.push("NOT t.needs_you AND t.with_entrepreneur"),
            Tab::Quiet => {
                query.push("NOT t.needs_you AND NOT t.with_entrepreneur AND t.last_heard_at <= ");
                query.push_bind(cutoff)
            }
            Tab::Agents => {
                query.push("NOT t.needs_you AND NOT t.with_entrepreneur AND t.last_heard_at > ");
                query.push_bind(cutoff)
            }
        };
        query.push(")");
    }
    query.push(" FROM ss_threads t");
    if let Some(campaign) = campaign {
        query
            .push(" JOIN ss_businesses b ON b.id = t.business_id WHERE b.campaign_id = ")
            .push_bind(campaign);
    }
    let counts: (i64, i64, i64, i64) = query.build_query_as().fetch_one(pool).await?;
    Ok([counts.0, counts.1, counts.2, counts.3])
}

#[derive(Debug, FromRow)]
struct ListRow {
    id: Uuid,
    business_id: Uuid,
    business_name: String,
    contact_name: Option<String>,
    stage: String,
    last_message_at: DateTime<Utc>,
    unanswered: bool,
    needs_you: bool,
    flagged_by_stop: bool,
    with_entrepreneur: bool,
    preview: Option<String>,
}

/// One page of one tab, newest message first, and the cursor of the next page.
pub async fn list_tab(
    pool: &PgPool,
    tab: Tab,
    cutoff: DateTime<Utc>,
    campaign: Option<Uuid>,
    after: Option<Cursor>,
    limit: i64,
) -> Result<(Vec<Value>, Option<Cursor>), sqlx::Error> {
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT t.id, t.business_id, b.name AS business_name, b.contact_name, b.stage, \
                t.last_message_at, t.unanswered, t.needs_you, t.flagged_by_stop, \
                t.with_entrepreneur, m.body AS preview \
         FROM ss_threads t \
         JOIN ss_businesses b ON b.id = t.business_id \
         LEFT JOIN LATERAL ( \
             SELECT body FROM ss_messages WHERE thread_id = t.id \
             ORDER BY created_at DESC, id DESC LIMIT 1) m ON true \
         WHERE ",
    );
    match tab {
        Tab::NeedsYou => query.push("t.needs_you"),
        Tab::Entrepreneurs => query.push("t.with_entrepreneur AND NOT t.needs_you"),
        Tab::Quiet => query
            .push("NOT t.needs_you AND NOT t.with_entrepreneur AND t.last_heard_at <= ")
            .push_bind(cutoff),
        Tab::Agents => query
            .push("NOT t.needs_you AND NOT t.with_entrepreneur AND t.last_heard_at > ")
            .push_bind(cutoff),
    };
    if let Some(campaign) = campaign {
        query.push(" AND b.campaign_id = ").push_bind(campaign);
    }
    if let Some(after) = after {
        query
            .push(" AND (t.last_message_at, t.id) < (")
            .push_bind(after.at)
            .push(", ")
            .push_bind(after.id)
            .push(")");
    }
    query
        .push(" ORDER BY t.last_message_at DESC, t.id DESC LIMIT ")
        .push_bind(limit + 1);
    let mut rows: Vec<ListRow> = query.build_query_as().fetch_all(pool).await?;
    let next = if rows.len() as i64 > limit {
        rows.truncate(limit as usize);
        rows.last().map(|r| Cursor {
            at: r.last_message_at,
            id: r.id,
        })
    } else {
        None
    };
    let rows = rows
        .into_iter()
        .map(|r| {
            json!({
                "id": r.id,
                "businessId": r.business_id,
                "business": r.business_name,
                "ownerName": r.contact_name,
                "stage": r.stage,
                "lastMessageAt": r.last_message_at,
                "preview": r.preview.as_deref().map(preview_of),
                "unanswered": r.unanswered,
                "needsYou": r.needs_you,
                "flaggedByStop": r.flagged_by_stop,
                "withEntrepreneur": r.with_entrepreneur,
            })
        })
        .collect();
    Ok((rows, next))
}

/// The last message on one line: spaces collapsed, cut at [`PREVIEW_CHARS`].
fn preview_of(body: &str) -> String {
    let one_line = body.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= PREVIEW_CHARS {
        return one_line;
    }
    let cut: String = one_line.chars().take(PREVIEW_CHARS - 1).collect();
    format!("{cut}\u{2026}")
}

// ---- writes --------------------------------------------------------------------------------

/// The business's thread, made on first use. Races are safe: the loser reads the winner's row.
pub async fn ensure_thread(
    conn: &mut PgConnection,
    business_id: Uuid,
) -> Result<Uuid, ThreadError> {
    let existing: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM ss_threads WHERE business_id = $1")
            .bind(business_id)
            .fetch_optional(&mut *conn)
            .await?;
    if let Some(id) = existing {
        return Ok(id);
    }
    let made: Result<Option<Uuid>, sqlx::Error> = sqlx::query_scalar(
        "INSERT INTO ss_threads (business_id) VALUES ($1) \
         ON CONFLICT (business_id) DO NOTHING RETURNING id",
    )
    .bind(business_id)
    .fetch_optional(&mut *conn)
    .await;
    match made {
        Ok(Some(id)) => Ok(id),
        // Another transaction made it between our read and our insert: read it now.
        Ok(None) => Ok(
            sqlx::query_scalar("SELECT id FROM ss_threads WHERE business_id = $1")
                .bind(business_id)
                .fetch_one(&mut *conn)
                .await?,
        ),
        Err(e) if is_foreign_key_violation(&e) => Err(ThreadError::UnknownBusiness),
        Err(e) => Err(e.into()),
    }
}

/// Make someone a participant of a business's thread (the thread is made if there is none yet).
/// Adding an active participant again changes nothing. Returns whether the row is new or came
/// back after a removal.
///
/// Phase 5 calls this with [`ParticipantKind::Entrepreneur`] and the entrepreneur's id; Phase 3
/// with [`ParticipantKind::ClientOwner`]; an agent gets its row on first work.
pub async fn add_participant(
    tx: &mut PgConnection,
    business_id: Uuid,
    kind: ParticipantKind,
    participant_id: &str,
    added_by: Option<&str>,
) -> Result<bool, ThreadError> {
    if participant_id.is_empty() || participant_id.chars().count() > 100 {
        return Err(ThreadError::BadParticipant);
    }
    let thread_id = ensure_thread(tx, business_id).await?;
    let changed = sqlx::query(
        "INSERT INTO ss_thread_participants (thread_id, participant_kind, participant_id, added_by) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (thread_id, participant_kind, participant_id) \
         DO UPDATE SET removed_at = NULL, added_by = EXCLUDED.added_by, added_at = now() \
         WHERE ss_thread_participants.removed_at IS NOT NULL",
    )
    .bind(thread_id)
    .bind(kind.as_str())
    .bind(participant_id)
    .bind(added_by)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if kind == ParticipantKind::Entrepreneur && changed {
        sqlx::query("UPDATE ss_threads SET with_entrepreneur = true WHERE id = $1")
            .bind(thread_id)
            .execute(&mut *tx)
            .await?;
    }
    Ok(changed)
}

/// Take someone off a business's thread. The row stays (with `removed_at`), so adding them again
/// is an update of the same key. Returns whether anyone was removed.
pub async fn remove_participant(
    tx: &mut PgConnection,
    business_id: Uuid,
    kind: ParticipantKind,
    participant_id: &str,
) -> Result<bool, ThreadError> {
    let thread_id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM ss_threads WHERE business_id = $1")
            .bind(business_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(thread_id) = thread_id else {
        return Ok(false);
    };
    let removed = sqlx::query(
        "UPDATE ss_thread_participants SET removed_at = now() \
         WHERE thread_id = $1 AND participant_kind = $2 AND participant_id = $3 \
           AND removed_at IS NULL",
    )
    .bind(thread_id)
    .bind(kind.as_str())
    .bind(participant_id)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if kind == ParticipantKind::Entrepreneur && removed {
        // Another entrepreneur may still be on it: the flag follows the rows, not the removal.
        sqlx::query(
            "UPDATE ss_threads SET with_entrepreneur = EXISTS ( \
                 SELECT 1 FROM ss_thread_participants \
                 WHERE thread_id = $1 AND participant_kind = 'entrepreneur' AND removed_at IS NULL) \
             WHERE id = $1",
        )
        .bind(thread_id)
        .execute(&mut *tx)
        .await?;
    }
    Ok(removed)
}

/// Put a business's thread into or out of "Needs you" (Messenger's reply reading calls this when
/// a person must step in). An admin's reply takes it out by itself (see `messages_index`).
/// Returns whether a thread changed.
pub async fn set_needs_you(
    tx: &mut PgConnection,
    business_id: Uuid,
    needs_you: bool,
) -> Result<bool, sqlx::Error> {
    Ok(sqlx::query(
        "UPDATE ss_threads SET needs_you = $2 WHERE business_id = $1 AND needs_you <> $2",
    )
    .bind(business_id)
    .bind(needs_you)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1)
}

// ---- routes --------------------------------------------------------------------------------

/// What the thread routes hold.
#[derive(Clone)]
pub struct ThreadsState {
    /// The relay's database pool, running as `ss_app`.
    pub pool: PgPool,
    /// Where "now" comes from for the Quiet tab (never the system time directly).
    pub clock: Arc<dyn Clock>,
}

fn bad_request(code: &'static str, message: &'static str) -> ApiError {
    ApiError::bad_request(code, message)
}

fn page_limit(limit: Option<i64>, default: i64) -> i64 {
    limit.unwrap_or(default).clamp(1, MAX_LIMIT)
}

fn parse_cursor(text: Option<&str>) -> Result<Option<Cursor>, ApiError> {
    text.map(|t| {
        t.parse::<Cursor>()
            .map_err(|()| bad_request("bad_cursor", "That page marker is not one we gave you."))
    })
    .transpose()
}

#[derive(Debug, Deserialize)]
struct ListParams {
    tab: Option<String>,
    campaign: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}

async fn list_threads(
    State(state): State<ThreadsState>,
    me: CurrentAdmin,
    Query(params): Query<ListParams>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let tab = match params.tab.as_deref() {
        None => Tab::NeedsYou,
        Some(text) => text.parse::<Tab>().map_err(|()| {
            bad_request(
                "bad_tab",
                "The tab is needs_you, agents, entrepreneurs or quiet.",
            )
        })?,
    };
    let campaign = params
        .campaign
        .as_deref()
        .filter(|c| !c.is_empty())
        .map(|c| {
            Uuid::parse_str(c)
                .map_err(|_| bad_request("bad_campaign", "That campaign id is not valid."))
        })
        .transpose()?;
    let after = parse_cursor(params.cursor.as_deref())?;
    let limit = page_limit(params.limit, DEFAULT_LIST_LIMIT);

    let hours = quiet_after_hours(&state.pool).await.map_err(|e| {
        tracing::error!(error = %e, "could not read the quiet hours");
        ApiError::internal()
    })?;
    let cutoff = state.clock.now() - Duration::hours(hours);
    let counts = tab_counts(&state.pool, cutoff, campaign).await?;
    let (rows, next) = list_tab(&state.pool, tab, cutoff, campaign, after, limit).await?;
    Ok(Json(json!({
        "tab": tab.as_str(),
        "counts": {
            "needsYou": counts[0],
            "agents": counts[1],
            "entrepreneurs": counts[2],
            "quiet": counts[3],
        },
        "rows": rows,
        "nextCursor": next.map(|c| c.to_string()),
    })))
}

#[derive(Debug, Deserialize)]
struct PageParams {
    before: Option<String>,
    limit: Option<i64>,
}

fn thread_id(text: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(text).map_err(|_| ApiError::not_found())
}

async fn get_thread(
    State(state): State<ThreadsState>,
    me: CurrentAdmin,
    Path(id): Path<String>,
    Query(params): Query<PageParams>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let id = thread_id(&id)?;
    let before = parse_cursor(params.before.as_deref())?;
    let view = view_thread(
        &state.pool,
        &Viewer::Admin,
        ThreadKey::Id(id),
        before,
        params.limit,
    )
    .await?
    .ok_or_else(ApiError::not_found)?;
    Ok(Json(view))
}

async fn get_info(
    State(state): State<ThreadsState>,
    me: CurrentAdmin,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let id = thread_id(&id)?;
    let mut conn = state.pool.acquire().await?;
    let thread = load_thread(&mut conn, ThreadKey::Id(id))
        .await?
        .ok_or_else(ApiError::not_found)?;
    let participants: Vec<Value> = thread
        .participants
        .iter()
        .filter(|p| p.removed_at.is_none())
        .map(|p| {
            json!({
                "kind": p.participant_kind,
                "id": p.participant_id,
                "addedAt": p.added_at,
            })
        })
        .collect();
    Ok(Json(json!({
        "id": thread.id,
        "businessId": thread.business_id,
        "business": thread.business_name,
        "ownerName": thread.contact_name,
        "waId": thread.wa_id,
        "stage": thread.stage,
        "campaign": thread.campaign_id.map(|id| json!({"id": id, "name": thread.campaign_name})),
        "startedAt": thread.created_at,
        "lastMessageAt": thread.last_message_at,
        "lastHeardAt": thread.last_heard_at,
        "unanswered": thread.unanswered,
        "needsYou": thread.needs_you,
        "flaggedByStop": thread.flagged_by_stop,
        "withEntrepreneur": thread.with_entrepreneur,
        "participants": participants,
    })))
}

/// The admin routes of threads. Every one needs a `CurrentAdmin` from the sign-in layer.
pub fn router(pool: PgPool, clock: Arc<dyn Clock>) -> Router {
    Router::new()
        .route("/api/ss/threads", get(list_threads))
        .route("/api/ss/threads/{id}", get(get_thread))
        .route("/api/ss/threads/{id}/info", get(get_info))
        .with_state(ThreadsState { pool, clock })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(participants: Vec<Participant>) -> ThreadRecord {
        ThreadRecord {
            id: Uuid::from_u128(1),
            business_id: Uuid::from_u128(2),
            business_name: "Dlamini Upholstery".into(),
            contact_name: Some("Ma Dlamini".into()),
            wa_id: Some("27825550142".into()),
            stage: "offer_sent".into(),
            campaign_id: None,
            campaign_name: None,
            last_message_at: Utc::now(),
            last_heard_at: Utc::now(),
            created_at: Utc::now(),
            unanswered: true,
            needs_you: false,
            flagged_by_stop: false,
            with_entrepreneur: true,
            participants,
        }
    }

    fn participant(kind: &str, id: &str, removed: bool) -> Participant {
        Participant {
            participant_kind: kind.into(),
            participant_id: id.into(),
            added_by: None,
            added_at: Utc::now(),
            removed_at: removed.then(Utc::now),
        }
    }

    fn message(body: &str, kind: &str, sender_id: Option<&str>) -> MessageRecord {
        MessageRecord {
            id: Uuid::new_v4(),
            direction: if kind == "owner" { "in" } else { "out" }.into(),
            channel: "whatsapp".into(),
            sender_kind: kind.into(),
            sender_id: sender_id.map(str::to_owned),
            body: body.into(),
            template_name: None,
            intent: Some("wants_call 0825550142".into()),
            summary: Some("asked for 0825550142".into()),
            created_at: Utc::now(),
        }
    }

    #[test]
    fn an_entrepreneur_needs_an_active_participant_row_of_their_own() {
        let me = Uuid::from_u128(77);
        let other = Uuid::from_u128(78);
        let active = thread(vec![participant("entrepreneur", &me.to_string(), false)]);
        let removed = thread(vec![participant("entrepreneur", &me.to_string(), true)]);
        let someone_else = thread(vec![participant("entrepreneur", &other.to_string(), false)]);
        let an_agent = thread(vec![participant("agent", &me.to_string(), false)]);
        assert!(can_view(&Viewer::Entrepreneur(me), &active));
        assert!(!can_view(&Viewer::Entrepreneur(me), &removed));
        assert!(!can_view(&Viewer::Entrepreneur(me), &someone_else));
        assert!(!can_view(&Viewer::Entrepreneur(me), &an_agent));
        assert!(!can_view(&Viewer::Entrepreneur(me), &thread(vec![])));
        assert!(can_view(&Viewer::Admin, &thread(vec![])));
        assert!(thread_view(&Viewer::Entrepreneur(me), &removed, &[]).is_none());
    }

    #[test]
    fn a_client_sees_only_their_own_business() {
        let t = thread(vec![]);
        assert!(can_view(&Viewer::Client(t.business_id), &t));
        assert!(!can_view(&Viewer::Client(Uuid::from_u128(999)), &t));
    }

    #[test]
    fn the_entrepreneur_view_has_no_number_anywhere() {
        let me = Uuid::from_u128(77);
        let t = thread(vec![participant("entrepreneur", &me.to_string(), false)]);
        let messages = vec![
            message("Call me on 082 555 0142 or 0825550142", "owner", None),
            message(
                "Sure, speak soon",
                "entrepreneur",
                Some(me.to_string().as_str()),
            ),
        ];
        let view = thread_view(&Viewer::Entrepreneur(me), &t, &messages).expect("visible");
        let text = view.to_string();
        assert!(!text.contains("0825550142"), "{text}");
        assert!(!text.contains("27825550142"), "{text}");
        assert!(view["waId"].is_null());
        // Oldest first: the second message of the page (older) comes first.
        assert_eq!(
            view["messages"][1]["body"],
            "Call me on [number hidden] or [number hidden]"
        );
        assert_eq!(view["messages"][0]["mine"], true);
        assert_eq!(view["messages"][1]["mine"], false);
        assert!(view["messages"][1]["intent"].is_null());
        assert!(view["messages"][1]["summary"].is_null());
    }

    #[test]
    fn the_admin_view_carries_the_number_and_the_raw_words() {
        let t = thread(vec![]);
        let messages = vec![message("Call me on 0825550142", "owner", None)];
        let view = thread_view(&Viewer::Admin, &t, &messages).expect("visible");
        assert_eq!(view["waId"], "27825550142");
        assert_eq!(view["messages"][0]["body"], "Call me on 0825550142");
        assert_eq!(view["messages"][0]["intent"], "wants_call 0825550142");
    }

    #[test]
    fn a_cursor_round_trips_and_garbage_is_refused() {
        let c = Cursor {
            at: DateTime::from_timestamp_micros(1_765_000_000_123_456).unwrap(),
            id: Uuid::from_u128(5),
        };
        assert_eq!(c.to_string().parse::<Cursor>(), Ok(c));
        for bad in [
            "",
            "x",
            "1.2",
            "abc.00000000-0000-0000-0000-000000000005",
            "1.",
        ] {
            assert!(bad.parse::<Cursor>().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_preview_is_one_short_line() {
        assert_eq!(preview_of("a\n\n  b   c"), "a b c");
        let long = "x".repeat(500);
        assert_eq!(preview_of(&long).chars().count(), PREVIEW_CHARS);
    }

    #[test]
    fn tabs_parse_by_their_wire_names() {
        for tab in Tab::ALL {
            assert_eq!(tab.as_str().parse::<Tab>(), Ok(tab));
        }
        assert!("Needs".parse::<Tab>().is_err());
    }
}
