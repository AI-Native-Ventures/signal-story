//! Signal Story Phase 6 inbox read model: `ss_inbox_threads`, `ss_inbox_follows` and
//! `ss_inbox_checkpoint` (migration 1501).
//!
//! Every function takes a connection so the projector owns the transaction: a batch of rows and
//! the checkpoint that says how far it read commit or roll back together.
//!
//! The projector reads the rows a batch touches in one statement ([`lock_threads`], locked in id
//! order so two projectors never deadlock), works out the new rows in memory, and writes the ones
//! that changed in one statement ([`upsert_threads`]). A batch of 500 events is two statements
//! and a checkpoint upsert, not 500 round trips.
//!
//! Cost shape (the table holds about 100,000 rows at ten times the target and under 500 of them
//! are waiting):
//! * [`lock_threads`]: one `thread_id = ANY(...)` probe per id on the primary key, at most one
//!   batch of ids (500).
//! * [`upsert_threads`]: one `INSERT ... SELECT FROM unnest(...) ON CONFLICT` of at most one batch
//!   of rows, plus the maintenance of the three secondary indexes for the rows that changed.
//! * [`checkpoint`] and [`set_checkpoint`]: primary key on `ss_inbox_checkpoint.source`.
//! * [`try_lock_projector`]: one advisory lock call.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

/// The most characters a preview holds. The table checks the same number.
pub const PREVIEW_CHARS: usize = 160;

/// One inbox row as stored.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ThreadRow {
    /// The thread (primary key).
    pub thread_id: Uuid,
    /// The channel it is in, as the slug text Phase 2 keeps.
    pub channel_slug: String,
    /// The business it is about, when there is one.
    pub business_id: Option<Uuid>,
    /// Its title.
    pub title: String,
    /// `waiting` while an ask is open, else `quiet`.
    pub state: String,
    /// The ask the thread is waiting on, or the last one it had.
    pub ask_id: Option<Uuid>,
    /// What kind of ask that is.
    pub ask_kind: Option<String>,
    /// `signal_story` or `entrepreneur` when the thread is with someone, else none.
    pub with_kind: Option<String>,
    /// The entrepreneur, when `with_kind` is `entrepreneur`.
    pub with_entrepreneur_id: Option<Uuid>,
    /// When the open ask opened (set exactly while `state` is `waiting`).
    pub waiting_since: Option<DateTime<Utc>>,
    /// Who wrote the last message (a label as the source gives it).
    pub last_author: String,
    /// The first [`PREVIEW_CHARS`] characters of the last message.
    pub last_preview: String,
    /// When the last message was written.
    pub last_at: DateTime<Utc>,
    /// When the last ask was resolved (none while waiting).
    pub resolved_at: Option<DateTime<Utc>>,
    /// Who resolved it, as an actor reference.
    pub resolved_by: Option<String>,
}

/// Take the projector lock for `source` until the transaction ends. False when another projector
/// holds it: that one is applying the events, so this one has nothing to do.
pub async fn try_lock_projector(
    conn: &mut PgConnection,
    source: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("ss_inbox_projector:{source}"))
        .fetch_one(conn)
        .await
}

/// The last sequence number the projector applied for `source` (0 when it never ran).
pub async fn checkpoint(conn: &mut PgConnection, source: &str) -> Result<i64, sqlx::Error> {
    let seq: Option<i64> =
        sqlx::query_scalar("SELECT last_seq FROM ss_inbox_checkpoint WHERE source = $1")
            .bind(source)
            .fetch_optional(conn)
            .await?;
    Ok(seq.unwrap_or(0))
}

/// Record how far `source` has been applied.
pub async fn set_checkpoint(
    conn: &mut PgConnection,
    source: &str,
    seq: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_inbox_checkpoint (source, last_seq) VALUES ($1, $2) \
         ON CONFLICT (source) DO UPDATE SET last_seq = EXCLUDED.last_seq, updated_at = now()",
    )
    .bind(source)
    .bind(seq)
    .execute(conn)
    .await?;
    Ok(())
}

/// The rows of these threads (those that exist), locked until the transaction ends, in id order.
pub async fn lock_threads(
    conn: &mut PgConnection,
    ids: &[Uuid],
) -> Result<Vec<ThreadRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT thread_id, channel_slug, business_id, title, state, ask_id, ask_kind, with_kind, \
                with_entrepreneur_id, waiting_since, last_author, last_preview, last_at, \
                resolved_at, resolved_by \
         FROM ss_inbox_threads WHERE thread_id = ANY($1) ORDER BY thread_id FOR UPDATE",
    )
    .bind(ids)
    .fetch_all(conn)
    .await
}

/// Write these rows: new threads are inserted, known ones are replaced. One statement, whatever
/// the number of rows.
pub async fn upsert_threads(
    conn: &mut PgConnection,
    rows: &[ThreadRow],
) -> Result<(), sqlx::Error> {
    if rows.is_empty() {
        return Ok(());
    }
    macro_rules! column {
        ($field:ident) => {
            rows.iter().map(|r| r.$field.clone()).collect::<Vec<_>>()
        };
    }
    sqlx::query(
        "INSERT INTO ss_inbox_threads \
             (thread_id, channel_slug, business_id, title, state, ask_id, ask_kind, with_kind, \
              with_entrepreneur_id, waiting_since, last_author, last_preview, last_at, \
              resolved_at, resolved_by) \
         SELECT * FROM unnest($1::uuid[], $2::text[], $3::uuid[], $4::text[], $5::text[], \
                              $6::uuid[], $7::text[], $8::text[], $9::uuid[], $10::timestamptz[], \
                              $11::text[], $12::text[], $13::timestamptz[], $14::timestamptz[], \
                              $15::text[]) \
         ON CONFLICT (thread_id) DO UPDATE SET \
             channel_slug = EXCLUDED.channel_slug, business_id = EXCLUDED.business_id, \
             title = EXCLUDED.title, state = EXCLUDED.state, ask_id = EXCLUDED.ask_id, \
             ask_kind = EXCLUDED.ask_kind, with_kind = EXCLUDED.with_kind, \
             with_entrepreneur_id = EXCLUDED.with_entrepreneur_id, \
             waiting_since = EXCLUDED.waiting_since, last_author = EXCLUDED.last_author, \
             last_preview = EXCLUDED.last_preview, last_at = EXCLUDED.last_at, \
             resolved_at = EXCLUDED.resolved_at, resolved_by = EXCLUDED.resolved_by",
    )
    .bind(column!(thread_id))
    .bind(column!(channel_slug))
    .bind(column!(business_id))
    .bind(column!(title))
    .bind(column!(state))
    .bind(column!(ask_id))
    .bind(column!(ask_kind))
    .bind(column!(with_kind))
    .bind(column!(with_entrepreneur_id))
    .bind(column!(waiting_since))
    .bind(column!(last_author))
    .bind(column!(last_preview))
    .bind(column!(last_at))
    .bind(column!(resolved_at))
    .bind(column!(resolved_by))
    .execute(conn)
    .await?;
    Ok(())
}
