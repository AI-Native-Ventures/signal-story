//! Signal Story Phase 3: websites, previews, preview links and the website outbox (migration 1200).
//!
//! Plain SQL over a connection, no rules: the state machine, the token format and the retry
//! schedule live in `buzz_relay::ss::p3`. Every function takes the caller's connection so a
//! change and the rows that go with it commit or roll back together. Times are passed in (`now`,
//! including the `created_at` of every insert) so the Phase 3 clock port, and with it the canary
//! test clock and each business's test offset, decides what "now" is: no statement here reads
//! the database's `now()`.
//!
//! COST SHAPE (checked at 10 times launch: 50,000 businesses and previews, 500,000 events,
//! 100,000 outbox rows). Every statement reads by primary key, by a unique index or by one index
//! range that stops at its LIMIT:
//!   website / preview / version / token / ask   primary key or unique index, one probe;
//!   the active preview of a business            `ss_previews_one_active_idx`, one probe;
//!   next version number                         one backwards probe of `(website_id, n)`;
//!   events and change asks of a preview         a range of their `(preview_id, ...)` index;
//!   revoke all links of a preview               a range of `ss_preview_tokens_preview_idx`;
//!   outbox claim                                a range of `ss_website_outbox_due_idx`, which holds
//!                                               only queued and running rows, LIMIT n;
//!   outbox enqueue                              one probe of the unique `(website_id, kind,
//!                                               version_id)` index.
//! Nothing here loops over rows in the database or calls a function on an indexed column.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

// ---- websites and versions ------------------------------------------------------------------

/// The columns of `ss_websites`, in the order [`WebsiteRow`] reads them.
const WEBSITE_COLUMNS: &str = "id, business_id, slug, state, repo_name, current_version_id, \
     domain_choice, domain_address, live_host, live_at, created_at, updated_at";

/// One website (`ss_websites`): one per business.
#[derive(Debug, Clone, FromRow)]
pub struct WebsiteRow {
    /// The id.
    pub id: Uuid,
    /// The business it belongs to.
    pub business_id: Uuid,
    /// The address name on the Signal Story domain, once one is chosen.
    pub slug: Option<String>,
    /// `draft`, `publishing`, `live` or `taken_down`.
    pub state: String,
    /// The code repository name, once one exists.
    pub repo_name: Option<String>,
    /// The version that is (or will be) published.
    pub current_version_id: Option<Uuid>,
    /// What the owner chose for their web address.
    pub domain_choice: Option<String>,
    /// The owner's own address, when they gave one.
    pub domain_address: Option<String>,
    /// The host the site is served on.
    pub live_host: Option<String>,
    /// When it went live.
    pub live_at: Option<DateTime<Utc>>,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
    /// When the row last changed.
    pub updated_at: DateTime<Utc>,
}

/// The website of a business, by its primary key.
pub async fn website(conn: &mut PgConnection, id: Uuid) -> Result<Option<WebsiteRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {WEBSITE_COLUMNS} FROM ss_websites WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// The website of a business, by the unique `business_id` index.
pub async fn website_for_business(
    conn: &mut PgConnection,
    business_id: Uuid,
) -> Result<Option<WebsiteRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {WEBSITE_COLUMNS} FROM ss_websites WHERE business_id = $1"
    )))
    .bind(business_id)
    .fetch_optional(&mut *conn)
    .await
}

/// The business a website belongs to, by the website's primary key.
pub async fn website_business(
    conn: &mut PgConnection,
    website_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT business_id FROM ss_websites WHERE id = $1")
        .bind(website_id)
        .fetch_optional(&mut *conn)
        .await
}

/// The website of a business, made on first use (stamped `now`, which the caller takes from the
/// clock port for that business). Two callers at once get the same row: the insert yields to the
/// unique index and the second statement reads the committed winner (each statement has its own
/// snapshot in READ COMMITTED).
pub async fn ensure_website(
    conn: &mut PgConnection,
    business_id: Uuid,
    now: DateTime<Utc>,
) -> Result<WebsiteRow, sqlx::Error> {
    if let Some(row) = website_for_business(conn, business_id).await? {
        return Ok(row);
    }
    let inserted: Option<WebsiteRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO ss_websites (business_id, created_at, updated_at) VALUES ($1, $2, $2) \
         ON CONFLICT (business_id) DO NOTHING RETURNING {WEBSITE_COLUMNS}"
    )))
    .bind(business_id)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await?;
    match inserted {
        Some(row) => Ok(row),
        None => website_for_business(conn, business_id)
            .await?
            .ok_or(sqlx::Error::RowNotFound),
    }
}

/// Point a website at the version that is current. The caller passes a version of this website.
pub async fn set_current_version(
    conn: &mut PgConnection,
    website_id: Uuid,
    version_id: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_websites SET current_version_id = $2, updated_at = $3 WHERE id = $1",
    )
    .bind(website_id)
    .bind(version_id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// The columns of `ss_website_versions`, in the order [`VersionRow`] reads them.
const VERSION_COLUMNS: &str =
    "id, website_id, n, zip_sha256, files_count, bytes, manifest, findings, tries, created_at";

/// One version of a website (`ss_website_versions`).
#[derive(Debug, Clone, FromRow)]
pub struct VersionRow {
    /// The id.
    pub id: Uuid,
    /// The website.
    pub website_id: Uuid,
    /// Its number within the website: 1, 2, 3, ...
    pub n: i32,
    /// The sha256 of the uploaded zip (32 bytes).
    pub zip_sha256: Vec<u8>,
    /// How many files the bundle holds.
    pub files_count: i32,
    /// How many bytes they hold unpacked.
    pub bytes: i64,
    /// The bundle's manifest.
    pub manifest: Value,
    /// What the site check found.
    pub findings: Value,
    /// The try this version came from.
    pub tries: i32,
    /// When it was uploaded.
    pub created_at: DateTime<Utc>,
}

/// One version of a website, by primary key.
pub async fn version(conn: &mut PgConnection, id: Uuid) -> Result<Option<VersionRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {VERSION_COLUMNS} FROM ss_website_versions WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// Add a version to a website (stamped `now`, from the clock port for the website's business), or
/// return the one that already holds the same zip. The website row is locked first, so two
/// uploads at once get consecutive numbers instead of a unique violation. The bool is true when
/// a new row was made.
#[allow(clippy::too_many_arguments)]
pub async fn insert_version(
    conn: &mut PgConnection,
    website_id: Uuid,
    zip_sha256: &[u8],
    files_count: i32,
    bytes: i64,
    manifest: &Value,
    findings: &Value,
    tries: i32,
    now: DateTime<Utc>,
) -> Result<(VersionRow, bool), sqlx::Error> {
    sqlx::query("SELECT 1 FROM ss_websites WHERE id = $1 FOR UPDATE")
        .bind(website_id)
        .fetch_one(&mut *conn)
        .await?;
    let existing: Option<VersionRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {VERSION_COLUMNS} FROM ss_website_versions \
         WHERE website_id = $1 AND zip_sha256 = $2"
    )))
    .bind(website_id)
    .bind(zip_sha256)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(row) = existing {
        return Ok((row, false));
    }
    let row: VersionRow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO ss_website_versions \
             (website_id, n, zip_sha256, files_count, bytes, manifest, findings, tries, created_at) \
         VALUES ($1, \
                 COALESCE(({NEXT_VERSION_N_SQL}), 0) + 1, \
                 $2, $3, $4, $5, $6, $7, $8) \
         RETURNING {VERSION_COLUMNS}"
    )))
    .bind(website_id)
    .bind(zip_sha256)
    .bind(files_count)
    .bind(bytes)
    .bind(manifest)
    .bind(findings)
    .bind(tries)
    .bind(now)
    .fetch_one(&mut *conn)
    .await?;
    Ok((row, true))
}

// ---- previews -------------------------------------------------------------------------------

/// The columns of `ss_previews`, in the order [`PreviewRow`] reads them. Public so the cost
/// test EXPLAINs the very statement the code runs, not a copy of it.
pub const PREVIEW_COLUMNS: &str =
    "id, business_id, website_id, state, held_reason, first_opened_at, \
     open_count, sent_at, work_event_id, tries, created_at, updated_at";

/// The next-version-number probe (`$1` the website): one backwards step of the
/// `(website_id, n)` unique index. Shared with the cost test for the same reason as
/// [`PREVIEW_COLUMNS`].
pub const NEXT_VERSION_N_SQL: &str =
    "SELECT n FROM ss_website_versions WHERE website_id = $1 ORDER BY n DESC LIMIT 1";

/// One preview (`ss_previews`).
#[derive(Debug, Clone, FromRow)]
pub struct PreviewRow {
    /// The id.
    pub id: Uuid,
    /// The business it is for.
    pub business_id: Uuid,
    /// The website it shows.
    pub website_id: Uuid,
    /// `building`, `held_back`, `ready`, `ready_test`, `sent`, `opened`, `changes_asked`, `paid`
    /// or `closed`.
    pub state: String,
    /// Why it is held back (`lint_failed`, `self_check` or `spot_check`); `None` in every other state.
    pub held_reason: Option<String>,
    /// When the owner first opened it.
    pub first_opened_at: Option<DateTime<Utc>>,
    /// How many times the owner opened it.
    pub open_count: i32,
    /// When it was last sent to the owner.
    pub sent_at: Option<DateTime<Utc>>,
    /// The work event that carries this preview's job and notes.
    pub work_event_id: Option<String>,
    /// How many times the Designer has tried.
    pub tries: i32,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
    /// When the row last changed.
    pub updated_at: DateTime<Utc>,
}

/// A preview, by primary key.
pub async fn preview(conn: &mut PgConnection, id: Uuid) -> Result<Option<PreviewRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {PREVIEW_COLUMNS} FROM ss_previews WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// A preview locked for the rest of the transaction, so a state change reads and writes the same
/// state.
pub async fn preview_for_update(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<PreviewRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {PREVIEW_COLUMNS} FROM ss_previews WHERE id = $1 FOR UPDATE"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// The SQL of [`active_preview_for_business`] (`$1` the business), shared with the cost test.
pub fn active_preview_sql() -> String {
    format!(
        "SELECT {PREVIEW_COLUMNS} FROM ss_previews WHERE business_id = $1 AND state <> 'closed'"
    )
}

/// The one active (not closed) preview of a business.
pub async fn active_preview_for_business(
    conn: &mut PgConnection,
    business_id: Uuid,
) -> Result<Option<PreviewRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(active_preview_sql()))
        .bind(business_id)
        .fetch_optional(&mut *conn)
        .await
}

/// Make a building preview, stamped `now` (from the clock port for that business). `None` when
/// the business already has an active one (the partial unique index decides, so two callers at
/// once make one).
pub async fn insert_preview(
    conn: &mut PgConnection,
    business_id: Uuid,
    website_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<PreviewRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO ss_previews (business_id, website_id, created_at, updated_at) \
         VALUES ($1, $2, $3, $3) \
         ON CONFLICT (business_id) WHERE state <> 'closed' DO NOTHING \
         RETURNING {PREVIEW_COLUMNS}"
    )))
    .bind(business_id)
    .bind(website_id)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await
}

/// Move a preview from `from` to `to`, only if it is still in `from` (the caller has checked the
/// move with the state machine). `held_reason` is stored for `held_back` and must be `None`
/// otherwise (the table checks it). Moving to `sent` stamps `sent_at`. `None` when the preview is
/// not in `from` any more.
pub async fn move_state(
    conn: &mut PgConnection,
    id: Uuid,
    from: &str,
    to: &str,
    held_reason: Option<&str>,
    now: DateTime<Utc>,
) -> Result<Option<PreviewRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE ss_previews SET state = $3, held_reason = $4, updated_at = $5, \
                sent_at = CASE WHEN $3 = 'sent' THEN $5 ELSE sent_at END \
         WHERE id = $1 AND state = $2 RETURNING {PREVIEW_COLUMNS}"
    )))
    .bind(id)
    .bind(from)
    .bind(to)
    .bind(held_reason)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await
}

/// The SQL of [`count_open`] (`$1` the preview, `$2` now), shared with the cost test.
pub fn count_open_sql() -> String {
    format!(
        "UPDATE ss_previews SET open_count = open_count + 1, \
                first_opened_at = COALESCE(first_opened_at, $2), \
                state = CASE WHEN state = 'sent' THEN 'opened' ELSE state END, \
                updated_at = $2 \
         WHERE id = $1 AND state IN ('sent', 'opened', 'changes_asked', 'paid') \
         RETURNING {PREVIEW_COLUMNS}"
    )
}

/// Count one open of a preview: `open_count` goes up by one, `first_opened_at` is set once (it
/// never changes after the first open) and a `sent` preview becomes `opened`. Only a preview the
/// owner could have been sent (`sent`, `opened`, `changes_asked`, `paid`) counts; any other state
/// gives `None`. One statement, so two opens at once count two.
pub async fn count_open(
    conn: &mut PgConnection,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<PreviewRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(count_open_sql()))
        .bind(id)
        .bind(now)
        .fetch_optional(&mut *conn)
        .await
}

/// Count one Designer try; returns the new total, or `None` when there is no such preview.
pub async fn add_try(
    conn: &mut PgConnection,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<i32>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE ss_previews SET tries = tries + 1, updated_at = $2 WHERE id = $1 RETURNING tries",
    )
    .bind(id)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await
}

/// Remember the work event that carries this preview's job.
pub async fn set_work_event(
    conn: &mut PgConnection,
    id: Uuid,
    work_event_id: &str,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let done =
        sqlx::query("UPDATE ss_previews SET work_event_id = $2, updated_at = $3 WHERE id = $1")
            .bind(id)
            .bind(work_event_id)
            .bind(now)
            .execute(&mut *conn)
            .await?;
    Ok(done.rows_affected() == 1)
}

// ---- events ---------------------------------------------------------------------------------

/// One thing that happened to a preview (`ss_preview_events`, append-only).
#[derive(Debug, Clone, FromRow)]
pub struct EventRow {
    /// The event's number.
    pub id: i64,
    /// The preview.
    pub preview_id: Uuid,
    /// What happened, for example `opened` or `sent`.
    pub kind: String,
    /// When.
    pub at: DateTime<Utc>,
}

/// Append one event.
pub async fn insert_event(
    conn: &mut PgConnection,
    preview_id: Uuid,
    kind: &str,
    at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO ss_preview_events (preview_id, kind, at) VALUES ($1, $2, $3)")
        .bind(preview_id)
        .bind(kind)
        .bind(at)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// The SQL of [`events`] (`$1` the preview, `$2` the limit), shared with the cost test.
pub const EVENTS_SQL: &str = "SELECT id, preview_id, kind, at FROM ss_preview_events \
     WHERE preview_id = $1 ORDER BY at DESC, id DESC LIMIT $2";

/// The newest events of a preview, newest first, at most `limit`.
pub async fn events(
    conn: &mut PgConnection,
    preview_id: Uuid,
    limit: i64,
) -> Result<Vec<EventRow>, sqlx::Error> {
    sqlx::query_as(EVENTS_SQL)
        .bind(preview_id)
        .bind(limit)
        .fetch_all(&mut *conn)
        .await
}

// ---- tokens ---------------------------------------------------------------------------------

/// What a token hash points at.
#[derive(Debug, Clone, FromRow)]
pub struct TokenLookup {
    /// The preview the link opens.
    pub preview_id: Uuid,
    /// The business of that preview.
    pub business_id: Uuid,
    /// The preview's state now.
    pub state: String,
    /// When the link was revoked; `None` while it works.
    pub revoked_at: Option<DateTime<Utc>>,
}

/// Store the hash of a new link for a preview. The token itself is never stored.
pub async fn insert_token(
    conn: &mut PgConnection,
    token_hash: &[u8],
    preview_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_preview_tokens (token_hash, preview_id, created_at) VALUES ($1, $2, $3)",
    )
    .bind(token_hash)
    .bind(preview_id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The SQL of [`lookup_token`] (`$1` the token hash), shared with the cost test.
pub const LOOKUP_TOKEN_SQL: &str = "SELECT t.preview_id, p.business_id, p.state, t.revoked_at \
     FROM ss_preview_tokens t JOIN ss_previews p ON p.id = t.preview_id \
     WHERE t.token_hash = $1";

/// Find a link by the hash of its token: the token row by primary key, then its preview by
/// primary key.
pub async fn lookup_token(
    conn: &mut PgConnection,
    token_hash: &[u8],
) -> Result<Option<TokenLookup>, sqlx::Error> {
    sqlx::query_as(LOOKUP_TOKEN_SQL)
        .bind(token_hash)
        .fetch_optional(&mut *conn)
        .await
}

/// The SQL of [`revoke_tokens`] (`$1` the preview, `$2` the reason, `$3` now), shared with the
/// cost test.
pub const REVOKE_TOKENS_SQL: &str = "UPDATE ss_preview_tokens SET revoked_at = $3, \
        revoked_reason = $2 WHERE preview_id = $1 AND revoked_at IS NULL";

/// Revoke every working link of a preview. Returns how many were revoked.
pub async fn revoke_tokens(
    conn: &mut PgConnection,
    preview_id: Uuid,
    reason: &str,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(REVOKE_TOKENS_SQL)
        .bind(preview_id)
        .bind(reason)
        .bind(now)
        .execute(&mut *conn)
        .await?;
    Ok(done.rows_affected())
}

// ---- change asks ----------------------------------------------------------------------------

/// The columns of `ss_preview_change_asks`, in the order [`AskRow`] reads them.
const ASK_COLUMNS: &str = "id, preview_id, what, text, photo_media_ids, state, created_at";

/// One change an owner asked for (`ss_preview_change_asks`). `text` is the owner's own words:
/// data, never an instruction.
#[derive(Debug, Clone, FromRow)]
pub struct AskRow {
    /// The id.
    pub id: Uuid,
    /// The preview.
    pub preview_id: Uuid,
    /// What kind of change (a short code from the portal).
    pub what: String,
    /// The owner's words.
    pub text: String,
    /// The photos they attached (media ids).
    pub photo_media_ids: Vec<String>,
    /// `asked`, `building`, `done` or `cancelled`.
    pub state: String,
    /// When they asked.
    pub created_at: DateTime<Utc>,
}

/// Record a change ask.
pub async fn insert_ask(
    conn: &mut PgConnection,
    preview_id: Uuid,
    what: &str,
    text: &str,
    photo_media_ids: &[String],
    now: DateTime<Utc>,
) -> Result<AskRow, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO ss_preview_change_asks (preview_id, what, text, photo_media_ids, created_at) \
         VALUES ($1, $2, $3, $4, $5) RETURNING {ASK_COLUMNS}"
    )))
    .bind(preview_id)
    .bind(what)
    .bind(text)
    .bind(photo_media_ids)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
}

/// A change ask, by primary key.
pub async fn ask(conn: &mut PgConnection, id: Uuid) -> Result<Option<AskRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ASK_COLUMNS} FROM ss_preview_change_asks WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// Set the state of a change ask.
pub async fn set_ask_state(
    conn: &mut PgConnection,
    id: Uuid,
    state: &str,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query("UPDATE ss_preview_change_asks SET state = $2 WHERE id = $1")
        .bind(id)
        .bind(state)
        .execute(&mut *conn)
        .await?;
    Ok(done.rows_affected() == 1)
}

// ---- counters -------------------------------------------------------------------------------

/// Add one to a named counter (made at 1 on first use) and return the new value. One statement,
/// so concurrent callers get distinct values.
pub async fn bump_counter(
    conn: &mut PgConnection,
    key: &str,
    now: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_counters (key, n, updated_at) VALUES ($1, 1, $2) \
         ON CONFLICT (key) DO UPDATE SET n = ss_counters.n + 1, updated_at = $2 RETURNING n",
    )
    .bind(key)
    .bind(now)
    .fetch_one(&mut *conn)
    .await
}

/// A named counter's value (0 when it was never bumped).
pub async fn counter(conn: &mut PgConnection, key: &str) -> Result<i64, sqlx::Error> {
    let n: Option<i64> = sqlx::query_scalar("SELECT n FROM ss_counters WHERE key = $1")
        .bind(key)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(n.unwrap_or(0))
}

// ---- outbox ---------------------------------------------------------------------------------

/// The columns of `ss_website_outbox`, in the order [`OutboxRow`] reads them.
const OUTBOX_COLUMNS: &str = "id, website_id, kind, version_id, state, attempts, next_at, \
     last_error_code, claim_id, created_at";

/// One piece of publishing work (`ss_website_outbox`).
#[derive(Debug, Clone, FromRow)]
pub struct OutboxRow {
    /// The id.
    pub id: Uuid,
    /// The website the work is for.
    pub website_id: Uuid,
    /// `commit_version`, `publish_live`, `live_check` or `payment_paid`.
    pub kind: String,
    /// The version it is about.
    pub version_id: Uuid,
    /// `queued`, `running` or `done`.
    pub state: String,
    /// How many runs failed (or timed out) so far.
    pub attempts: i32,
    /// When it may run next (while running: when its claim runs out).
    pub next_at: DateTime<Utc>,
    /// The code of the last failure.
    pub last_error_code: Option<String>,
    /// The claim the row is held under while it is `running` (set afresh by every claim); `None`
    /// in every other state. `complete_outbox` and `fail_outbox` must present it.
    pub claim_id: Option<Uuid>,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
}

/// Queue work once per `(website_id, kind, version_id)`. A second call returns the existing row
/// (whatever its state) and `false`.
pub async fn enqueue_outbox(
    conn: &mut PgConnection,
    website_id: Uuid,
    kind: &str,
    version_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(OutboxRow, bool), sqlx::Error> {
    let inserted: Option<OutboxRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO ss_website_outbox (website_id, kind, version_id, next_at, created_at, updated_at) \
         VALUES ($1, $2, $3, $4, $4, $4) \
         ON CONFLICT (website_id, kind, version_id) DO NOTHING RETURNING {OUTBOX_COLUMNS}"
    )))
    .bind(website_id)
    .bind(kind)
    .bind(version_id)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await?;
    if let Some(row) = inserted {
        return Ok((row, true));
    }
    let row: OutboxRow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {OUTBOX_COLUMNS} FROM ss_website_outbox \
         WHERE website_id = $1 AND kind = $2 AND version_id = $3"
    )))
    .bind(website_id)
    .bind(kind)
    .bind(version_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok((row, false))
}

/// An outbox row, by primary key.
pub async fn outbox_row(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<OutboxRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {OUTBOX_COLUMNS} FROM ss_website_outbox WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// The SQL of the outbox claim, shared by [`claim_outbox`] and the cost test (which explains it).
///
/// `$1` is now, `$2` the limit, `$3` the lease in seconds and `$4` the retry delays in seconds
/// (the failure schedule). With `for_website` the claim is limited to one website (`$5`).
///
/// A due `queued` row becomes `running` under a fresh `claim_id`. A due `running` row is one whose
/// lease ran out (its worker died or is too slow): it counts as one failed attempt, loses its
/// claim, and goes back to `queued` with the backoff for its new attempt count, so a row that
/// kills its worker is retried on the same 1m, 5m, 30m, 2h, 6h schedule as any failure and reaches
/// the alert. Reads only `ss_website_outbox_due_idx`.
pub fn claim_outbox_sql(for_website: bool) -> String {
    let columns = OUTBOX_COLUMNS
        .split(", ")
        .map(|c| format!("o.{c}"))
        .collect::<Vec<_>>()
        .join(", ");
    let scope = if for_website {
        " AND website_id = $5"
    } else {
        ""
    };
    format!(
        "UPDATE ss_website_outbox o SET \
                attempts = o.attempts + CASE WHEN o.state = 'running' THEN 1 ELSE 0 END, \
                state = CASE WHEN o.state = 'running' THEN 'queued' ELSE 'running' END, \
                claim_id = CASE WHEN o.state = 'running' THEN NULL ELSE gen_random_uuid() END, \
                last_error_code = CASE WHEN o.state = 'running' THEN 'lease_lost' \
                                       ELSE o.last_error_code END, \
                next_at = CASE WHEN o.state = 'running' \
                    THEN $1 + make_interval(secs => \
                        ($4::bigint[])[LEAST(o.attempts + 1, cardinality($4::bigint[]))]::float8) \
                    ELSE $1 + make_interval(secs => $3) END, \
                updated_at = $1 \
         WHERE o.id IN ( \
             SELECT id FROM ss_website_outbox \
             WHERE state IN ('queued', 'running') AND next_at <= $1{scope} \
             ORDER BY next_at LIMIT $2 FOR UPDATE SKIP LOCKED) \
         RETURNING {columns}"
    )
}

/// Claim up to `limit` rows that are due at `now`, oldest first, for `lease_secs` seconds; with
/// `website_id` only that website's rows.
///
/// `FOR UPDATE SKIP LOCKED` makes two workers claim different rows. The rows that come back in
/// state `running` are the ones this caller now holds, each under its own `claim_id`. Rows that
/// come back `queued` had lost their lease: they were counted as a failed attempt and put back
/// with backoff, and the caller must not run them (see [`claim_outbox_sql`]).
pub async fn claim_outbox(
    conn: &mut PgConnection,
    now: DateTime<Utc>,
    limit: i64,
    lease_secs: i64,
    delays_secs: &[i64],
    website_id: Option<Uuid>,
) -> Result<Vec<OutboxRow>, sqlx::Error> {
    let sql = claim_outbox_sql(website_id.is_some());
    let query = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(now)
        .bind(limit)
        .bind(lease_secs as f64)
        .bind(delays_secs);
    match website_id {
        Some(id) => query.bind(id).fetch_all(&mut *conn).await,
        None => query.fetch_all(&mut *conn).await,
    }
}

/// Mark a running row done, if it is still held under `claim_id`. `false` when the claim is not
/// the row's current one (the lease ran out and the row is queued, or held by another worker, or
/// already done): a stale worker changes nothing.
pub async fn complete_outbox(
    conn: &mut PgConnection,
    id: Uuid,
    claim_id: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_website_outbox SET state = 'done', claim_id = NULL, last_error_code = NULL, \
                updated_at = $3 \
         WHERE id = $1 AND state = 'running' AND claim_id = $2",
    )
    .bind(id)
    .bind(claim_id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// The SQL of [`fail_outbox`], shared with the cost test.
pub const FAIL_OUTBOX_SQL: &str = "UPDATE ss_website_outbox SET attempts = attempts + 1, \
        state = 'queued', claim_id = NULL, last_error_code = $3, updated_at = $5, \
        next_at = $5 + make_interval(secs => \
            ($4::bigint[])[LEAST(attempts + 1, cardinality($4::bigint[]))]::float8) \
     WHERE id = $1 AND state = 'running' AND claim_id = $2";

/// Record a failed run of a row held under `claim_id`: attempts go up by one and the row is queued
/// again after `delays_secs[attempts - 1]` seconds (the last delay repeats once the list runs
/// out). Returns the row after the change, or `None` when the claim is not the row's current one
/// (a stale worker changes nothing). `delays_secs` must not be empty.
pub async fn fail_outbox(
    conn: &mut PgConnection,
    id: Uuid,
    claim_id: Uuid,
    code: &str,
    delays_secs: &[i64],
    now: DateTime<Utc>,
) -> Result<Option<OutboxRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{FAIL_OUTBOX_SQL} RETURNING {OUTBOX_COLUMNS}"
    )))
    .bind(id)
    .bind(claim_id)
    .bind(code)
    .bind(delays_secs)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await
}

/// Put a finished or failing row back in the queue for its next turn, now. Used by an admin
/// "try again". Attempts reset to zero. A running row is left alone (`false`): a second run must
/// not start while a worker holds it.
pub async fn requeue_outbox(
    conn: &mut PgConnection,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_website_outbox SET state = 'queued', attempts = 0, next_at = $2, \
                last_error_code = NULL, claim_id = NULL, updated_at = $2 \
         WHERE id = $1 AND state <> 'running'",
    )
    .bind(id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() == 1)
}
