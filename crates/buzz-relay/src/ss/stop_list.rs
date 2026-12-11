//! The stop list: the numbers we never message (ruling R8, one list).
//!
//! `ss_stop_list` is the record; a database trigger writes every change through to Colony's
//! suppression table (migration 1102), so the sender's final claim blocks a number whichever way it
//! got on the list: this API, a reply, a preview button, an entrepreneur, or plain SQL.
//!
//! Rust seams other tasks call:
//!
//! * [`add`]: put a number on the list. Idempotent, normalises the number, writes one
//!   `stop_list.added` activity line the first time and none after. Phase 3's "Not for me" tap
//!   and the inbound adapter call it.
//! * [`contains_any`]: which of these numbers are on the list right now.
//!
//! Routes (`SeeHomePipelineNeeds` reads; `ApproveDailyList` writes and exports):
//!
//! * `GET /api/ss/stop-list?cursor=&limit=`: `{ rows: [{ id, business, endingDigits, said, when,
//!   campaign }], counts: { onList, addedThisWeek, heldBack }, nextCursor, canExport }`. A row never
//!   holds a number: the query reads only the last four digits, and the owner's own words are
//!   passed through the number filter because people write their number in a reply.
//! * `POST /api/ss/stop-list { number, said? }`.
//! * `DELETE /api/ss/stop-list/{id} { reason }`: a reason is required; the entry is marked
//!   removed (nothing is queued or revived: removing a number never re-queues anything).
//! * `GET /api/ss/stop-list/export`: CSV with full numbers, the only place they appear.
//!
//! A number is one number whatever way it was written: [`canonical`] (see `stop_number.rs`) turns
//! "+27 82 555 0144", "0825550144", "0027 (0)82 555 0144" and "270825550144" into 27825550144, and
//! refuses anything that is not a full international number (ruling R160). The table's CHECK
//! (migration 1130) refuses every other spelling, so plain SQL cannot store one either.
//!
//! Cost shape (100,000 rows at ten times launch; measured numbers are in the scale test):
//! `contains_any` is one probe of the unique partial index on `wa_id` per distinct number; a page is
//! a keyset range of the active partial index on `(created_at DESC, id DESC)` with two primary key
//! probes per row of the page; the on-list and this-week counts are one pass over that same index
//! (index only once the table has been vacuumed, a few milliseconds to about twenty at this size);
//! the held-back count is one pass over the partial index `ss_daily_list_items_held_idx` (migration
//! 1132), which holds only the held items, so the count never reads the list items table; an add is
//! one business probe, one insert (one unique probe, plus the trigger's Colony probe and insert and
//! the thread flag trigger's two probes) and one activity line; the export is a keyset walk of the
//! active index in chunks of [`EXPORT_CHUNK_ROWS`], streamed to the caller, so the whole list is
//! never in memory.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get};
use axum::{Json, Router};
use chrono::{DateTime, Datelike, Duration, TimeZone, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{FromRow, PgConnection, PgPool, Postgres, QueryBuilder};
use uuid::Uuid;

use buzz_core::ss::clock::Clock;
use buzz_core::ss::number_filter::strip_numbers;
use buzz_core::ss::roles::Permission;

use super::activity::{self, Actor, Entry, Target};
use super::permission::{require, ApiError, CurrentAdmin};
use super::stop_number::canonical;
use super::threads::Cursor;

/// Rows in a page when the caller does not say.
pub const DEFAULT_LIMIT: i64 = 50;
/// The most rows a page holds.
pub const MAX_LIMIT: i64 = 200;
/// Rows in one chunk of the streamed export.
pub const EXPORT_CHUNK_ROWS: i64 = 5_000;
/// The longest said text the table keeps.
const MAX_SAID_CHARS: usize = 1000;
/// The longest removal reason the table keeps.
const MAX_REASON_CHARS: usize = 500;
/// The largest request body a stop list route reads.
const MAX_BODY_BYTES: usize = 8 * 1024;

// ---- vocabulary ----------------------------------------------------------------------------

/// Why a number is on the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReasonKind {
    /// The owner wrote a stop word.
    StopWord,
    /// The owner said no thanks.
    NoThanks,
    /// The owner tapped "Not for me" on a preview.
    NotForMePreview,
    /// The owner told an entrepreneur.
    ToldEntrepreneur,
    /// An admin added it by hand.
    Manual,
}

impl ReasonKind {
    /// The stored text.
    pub fn as_str(self) -> &'static str {
        match self {
            ReasonKind::StopWord => "stop_word",
            ReasonKind::NoThanks => "no_thanks",
            ReasonKind::NotForMePreview => "not_for_me_preview",
            ReasonKind::ToldEntrepreneur => "told_entrepreneur",
            ReasonKind::Manual => "manual",
        }
    }
}

/// Where the request came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// An inbound WhatsApp reply.
    Inbound,
    /// The owner, outside a reply (told us, an admin took it down).
    Owner,
    /// The button on a preview.
    PreviewButton,
    /// An entrepreneur.
    Entrepreneur,
}

impl Source {
    /// The stored text.
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Inbound => "inbound",
            Source::Owner => "owner",
            Source::PreviewButton => "preview_button",
            Source::Entrepreneur => "entrepreneur",
        }
    }
}

/// The id of one stop list entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StopId(pub Uuid);

/// One number to put on the list.
#[derive(Debug, Clone)]
pub struct AddStop {
    /// The number, in any way people write it ("082 555 0144", "+27825550144").
    pub wa_id: String,
    /// What the owner said, in their own words (cut at 1,000 characters).
    pub said: String,
    /// Why it is on the list.
    pub kind: ReasonKind,
    /// Where the request came from.
    pub source: Source,
    /// The business, when the caller knows it. Found by number when `None`.
    pub business_id: Option<Uuid>,
    /// The campaign, when the caller knows it. The business's own when `None`.
    pub campaign_id: Option<Uuid>,
    /// Who is recording it.
    pub actor: Actor,
}

/// Why the list could not be changed.
#[derive(Debug, thiserror::Error)]
pub enum StopError {
    /// The text is not a phone number.
    #[error("that is not a phone number")]
    BadNumber,
    /// Removing needs a reason.
    #[error("a reason is required")]
    ReasonRequired,
    /// The reason is longer than the table keeps.
    #[error("the reason is longer than {MAX_REASON_CHARS} characters")]
    ReasonTooLong,
    /// No active entry has this id (it never existed or was removed already).
    #[error("there is no such entry on the list")]
    NotFound,
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// The activity line could not be recorded, so nothing was changed.
    #[error("activity log error: {0}")]
    Activity(#[from] activity::ActivityError),
}

impl From<StopError> for ApiError {
    fn from(e: StopError) -> Self {
        match e {
            StopError::BadNumber => ApiError {
                status: StatusCode::UNPROCESSABLE_ENTITY,
                code: "bad_number",
                message: "That is not a phone number.",
            },
            StopError::ReasonRequired => ApiError {
                status: StatusCode::UNPROCESSABLE_ENTITY,
                code: "reason_required",
                message: "Say why this number is coming off the list.",
            },
            StopError::ReasonTooLong => ApiError {
                status: StatusCode::UNPROCESSABLE_ENTITY,
                code: "reason_too_long",
                message: "That reason is too long.",
            },
            StopError::NotFound => ApiError::not_found(),
            StopError::Database(e) => e.into(),
            StopError::Activity(e) => e.into(),
        }
    }
}

// ---- the seams -----------------------------------------------------------------------------

/// How an actor is stored on the row: who added the number.
fn added_by(actor: &Actor, source: Source) -> (&'static str, Option<String>) {
    match actor {
        Actor::Person(id) => ("admin", Some(id.to_string())),
        Actor::Agent { slug, .. } => ("agent", Some(slug.clone())),
        Actor::Entrepreneur(id) => ("entrepreneur", Some(id.to_string())),
        // The system records what the owner did: a reply, the preview button, a word to us.
        Actor::System => match source {
            Source::Entrepreneur => ("entrepreneur", None),
            Source::Inbound | Source::Owner | Source::PreviewButton => ("owner", None),
        },
    }
}

/// The last four digits of a number: all an admin screen or the activity log ever shows.
fn ending_digits(wa_id: &str) -> &str {
    &wa_id[wa_id.len().saturating_sub(4)..]
}

/// Put a number on the stop list. Returns the id of the active entry and whether this call made
/// it. Adding a number that is already on the list returns the same id and writes nothing, so the
/// second of two racing adds (a reply and an admin) is a no-op.
///
/// Runs in the caller's transaction (`tx`), which also holds the `stop_list.added` activity line
/// and the thread flag: they commit or roll back together. The write-through to Colony's
/// suppression table is the trigger of migration 1102, in the same transaction.
pub async fn add_in_tx(tx: &mut PgConnection, add: AddStop) -> Result<(StopId, bool), StopError> {
    let wa_id = canonical(&add.wa_id).ok_or(StopError::BadNumber)?;
    let said: String = add.said.trim().chars().take(MAX_SAID_CHARS).collect();

    let (business_id, campaign_id) = match add.business_id {
        Some(business) => (Some(business), add.campaign_id),
        None => {
            let found: Option<(Uuid, Option<Uuid>)> =
                sqlx::query_as("SELECT id, campaign_id FROM ss_businesses WHERE wa_id = $1")
                    .bind(&wa_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            match found {
                Some((id, campaign)) => (Some(id), add.campaign_id.or(campaign)),
                None => (None, add.campaign_id),
            }
        }
    };
    let (by_kind, by_id) = added_by(&add.actor, add.source);

    // Two tries: the active entry could be removed between our failed insert and our read.
    for _ in 0..2 {
        let inserted: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO ss_stop_list \
                 (wa_id, business_id, said, reason_kind, source, campaign_id, added_by_kind, added_by_id) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (wa_id) WHERE removed_at IS NULL DO NOTHING \
             RETURNING id",
        )
        .bind(&wa_id)
        .bind(business_id)
        .bind(&said)
        .bind(add.kind.as_str())
        .bind(add.source.as_str())
        .bind(campaign_id)
        .bind(by_kind)
        .bind(by_id.as_deref())
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(id) = inserted {
            // ss_threads.flagged_by_stop is set by the trigger of migration 1131.
            activity::record(
                tx,
                Entry {
                    actor: add.actor.clone(),
                    action: "stop_list.added",
                    target: Target::new("stop_list", id),
                    details: json!({
                        "endingDigits": ending_digits(&wa_id),
                        "reason": add.kind.as_str(),
                        "source": add.source.as_str(),
                        "businessId": business_id,
                        "campaignId": campaign_id,
                    }),
                },
            )
            .await?;
            return Ok((StopId(id), true));
        }
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM ss_stop_list WHERE wa_id = $1 AND removed_at IS NULL",
        )
        .bind(&wa_id)
        .fetch_optional(&mut *tx)
        .await?;
        if let Some(id) = existing {
            return Ok((StopId(id), false));
        }
    }
    // Added and removed by others while we looked, twice: report it as a database fault.
    Err(StopError::Database(sqlx::Error::RowNotFound))
}

/// [`add_in_tx`] for callers that only want the id: `stop_list::add(tx, AddStop { .. })`.
pub async fn add(tx: &mut PgConnection, what: AddStop) -> Result<StopId, StopError> {
    Ok(add_in_tx(tx, what).await?.0)
}

/// Which of `wa_ids` are on the list right now. Every input is normalised the way [`add`]
/// normalises (so "+27825550144", "0825550144" and "27825550144" are one number) and the answer
/// holds the inputs exactly as the caller wrote them, so `set.contains(input)` works whatever the
/// spelling. An input that is not a full number is never reported (it cannot be on the list).
/// One probe of the unique partial index per distinct number, in one query.
pub async fn contains_any<S: AsRef<str>>(
    tx: &mut PgConnection,
    wa_ids: &[S],
) -> Result<HashSet<String>, sqlx::Error> {
    let mut by_number: HashMap<String, Vec<&str>> = HashMap::new();
    for written in wa_ids {
        if let Some(number) = canonical(written.as_ref()) {
            by_number.entry(number).or_default().push(written.as_ref());
        }
    }
    if by_number.is_empty() {
        return Ok(HashSet::new());
    }
    let wanted: Vec<&str> = by_number.keys().map(String::as_str).collect();
    let found: Vec<String> = sqlx::query_scalar(
        "SELECT wa_id FROM ss_stop_list WHERE wa_id = ANY($1::text[]) AND removed_at IS NULL",
    )
    .bind(&wanted)
    .fetch_all(&mut *tx)
    .await?;
    Ok(found
        .iter()
        .filter_map(|number| by_number.get(number))
        .flatten()
        .map(|written| (*written).to_owned())
        .collect())
}

/// Take an entry off the list, with a reason. Marks it removed (the trigger ends Colony's opt-out
/// the way Colony's own undo does); nothing is queued, revived or sent. A removed number can be
/// added again later as a new entry.
pub async fn remove_in_tx(
    tx: &mut PgConnection,
    id: Uuid,
    by: Uuid,
    reason: &str,
) -> Result<(), StopError> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(StopError::ReasonRequired);
    }
    if reason.chars().count() > MAX_REASON_CHARS {
        return Err(StopError::ReasonTooLong);
    }
    let removed: Option<(String, Option<Uuid>)> = sqlx::query_as(
        "UPDATE ss_stop_list SET removed_at = now(), removed_by = $2, remove_reason = $3 \
         WHERE id = $1 AND removed_at IS NULL RETURNING wa_id, business_id",
    )
    .bind(id)
    .bind(by)
    .bind(reason)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((wa_id, business_id)) = removed else {
        return Err(StopError::NotFound);
    };
    // ss_threads.flagged_by_stop follows by the trigger of migration 1131.
    activity::record(
        tx,
        Entry {
            actor: Actor::admin(by),
            action: "stop_list.removed",
            target: Target::new("stop_list", id),
            details: json!({
                "by": by,
                // The raw reason stays in the row; the log never holds a number someone typed.
                "reason": strip_numbers(reason),
                "endingDigits": ending_digits(&wa_id),
                "businessId": business_id,
            }),
        },
    )
    .await?;
    Ok(())
}

// ---- the week ------------------------------------------------------------------------------

/// Johannesburg is UTC+2 all year (South Africa has no daylight saving time).
const JOHANNESBURG_HOURS: i64 = 2;

/// When the Johannesburg week of `now` began: Monday 00:00 local time, as a UTC instant.
pub fn week_start(now: DateTime<Utc>) -> DateTime<Utc> {
    let offset = Duration::hours(JOHANNESBURG_HOURS);
    let local = now.naive_utc() + offset;
    let monday = local.date() - Duration::days(i64::from(local.weekday().num_days_from_monday()));
    let midnight = monday.and_hms_opt(0, 0, 0).unwrap_or(local);
    Utc.from_utc_datetime(&(midnight - offset))
}

// ---- routes --------------------------------------------------------------------------------

/// What the stop list routes hold.
#[derive(Clone)]
pub struct StopListState {
    /// The relay's database pool, running as `ss_app`.
    pub pool: PgPool,
    /// Where "now" comes from for "this week" (never the system time directly).
    pub clock: Arc<dyn Clock>,
}

#[derive(Debug, FromRow)]
struct PageRow {
    id: Uuid,
    ending: String,
    said: String,
    created_at: DateTime<Utc>,
    business: Option<String>,
    campaign: Option<String>,
}

/// The three figures above the list.
pub async fn counts(pool: &PgPool, now: DateTime<Utc>) -> Result<Value, sqlx::Error> {
    let (on_list, this_week): (i64, i64) = sqlx::query_as(
        "SELECT count(*), count(*) FILTER (WHERE created_at >= $1) \
         FROM ss_stop_list WHERE removed_at IS NULL",
    )
    .bind(week_start(now))
    .fetch_one(pool)
    .await?;
    let held_back: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_daily_list_items WHERE state = 'held_by_stop'")
            .fetch_one(pool)
            .await?;
    Ok(json!({
        "onList": on_list,
        "addedThisWeek": this_week,
        "heldBack": held_back,
    }))
}

#[derive(Debug, Deserialize)]
struct ListParams {
    cursor: Option<String>,
    limit: Option<i64>,
}

async fn list(
    State(state): State<StopListState>,
    me: CurrentAdmin,
    Query(params): Query<ListParams>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let after = params
        .cursor
        .as_deref()
        .map(|c| {
            c.parse::<Cursor>().map_err(|()| {
                ApiError::bad_request("bad_cursor", "That page marker is not one we gave you.")
            })
        })
        .transpose()?;
    let limit = params.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

    // The number is never selected: only its last four digits leave the database.
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT s.id, right(s.wa_id, 4) AS ending, s.said, s.created_at, \
                b.name AS business, c.name AS campaign \
         FROM ss_stop_list s \
         LEFT JOIN ss_businesses b ON b.id = s.business_id \
         LEFT JOIN ss_campaigns c ON c.id = s.campaign_id \
         WHERE s.removed_at IS NULL",
    );
    if let Some(after) = after {
        query
            .push(" AND (s.created_at, s.id) < (")
            .push_bind(after.at)
            .push(", ")
            .push_bind(after.id)
            .push(")");
    }
    query
        .push(" ORDER BY s.created_at DESC, s.id DESC LIMIT ")
        .push_bind(limit + 1);
    let mut rows: Vec<PageRow> = query.build_query_as().fetch_all(&state.pool).await?;
    let next = if rows.len() as i64 > limit {
        rows.truncate(limit as usize);
        rows.last().map(|r| Cursor {
            at: r.created_at,
            id: r.id,
        })
    } else {
        None
    };
    let rows: Vec<Value> = rows
        .into_iter()
        .map(|r| {
            // Owners write their number in a reply and a business name can hold digits: whatever
            // free text a row carries goes through the number filter.
            json!({
                "id": r.id,
                "business": r.business.as_deref().map(strip_numbers),
                "endingDigits": r.ending,
                "said": strip_numbers(&r.said),
                "when": r.created_at,
                "campaign": r.campaign.as_deref().map(strip_numbers),
            })
        })
        .collect();
    Ok(Json(json!({
        "rows": rows,
        "counts": counts(&state.pool, state.clock.now()).await?,
        "nextCursor": next.map(|c| c.to_string()),
        "canExport": me.role.allows(Permission::ApproveDailyList),
    })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AddBody {
    number: String,
    #[serde(default)]
    said: String,
}

async fn add_route(
    State(state): State<StopListState>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    require(&me, Permission::ApproveDailyList)?;
    let body: AddBody = serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("bad_body", "Send {\"number\": ..., \"said\": ...}."))?;
    let mut tx = state.pool.begin().await?;
    let (id, created) = add_in_tx(
        &mut tx,
        AddStop {
            wa_id: body.number,
            said: body.said,
            kind: ReasonKind::Manual,
            source: Source::Owner,
            business_id: None,
            campaign_id: None,
            actor: Actor::admin(me.id),
        },
    )
    .await?;
    let ending: String =
        sqlx::query_scalar("SELECT right(wa_id, 4) FROM ss_stop_list WHERE id = $1")
            .bind(id.0)
            .fetch_one(&mut *tx)
            .await?;
    tx.commit().await?;
    Ok((
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        Json(json!({"id": id.0, "endingDigits": ending, "added": created})),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RemoveBody {
    reason: String,
}

async fn remove_route(
    State(state): State<StopListState>,
    me: CurrentAdmin,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ApproveDailyList)?;
    let id = Uuid::parse_str(&id).map_err(|_| ApiError::not_found())?;
    // A missing or unreadable body is a missing reason: 422, the same as an empty one.
    let reason = serde_json::from_slice::<RemoveBody>(&body)
        .map(|b| b.reason)
        .unwrap_or_default();
    let mut tx = state.pool.begin().await?;
    remove_in_tx(&mut tx, id, me.id, &reason).await?;
    tx.commit().await?;
    Ok(Json(json!({"id": id, "removed": true})))
}

/// One CSV field: always quoted, quotes doubled, and a field a spreadsheet would run as a formula
/// gets a leading apostrophe.
fn csv_field(text: &str) -> String {
    let guarded = match text.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{text}"),
        _ => text.to_owned(),
    };
    format!("\"{}\"", guarded.replace('"', "\"\""))
}

#[derive(Debug, FromRow)]
struct ExportRow {
    id: Uuid,
    wa_id: String,
    created_at: DateTime<Utc>,
    reason_kind: String,
    source: String,
    said: String,
    business: Option<String>,
    campaign: Option<String>,
}

/// The CSV header line.
const EXPORT_HEADER: &str = "number,added,reason,source,business,campaign,said\r\n";

/// One page of the export: the active entries older than `after`, newest first.
async fn export_chunk(
    pool: &PgPool,
    after: Option<(DateTime<Utc>, Uuid)>,
) -> Result<Vec<ExportRow>, sqlx::Error> {
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT s.id, s.wa_id, s.created_at, s.reason_kind, s.source, s.said, \
                b.name AS business, c.name AS campaign \
         FROM ss_stop_list s \
         LEFT JOIN ss_businesses b ON b.id = s.business_id \
         LEFT JOIN ss_campaigns c ON c.id = s.campaign_id \
         WHERE s.removed_at IS NULL",
    );
    if let Some((at, id)) = after {
        query
            .push(" AND (s.created_at, s.id) < (")
            .push_bind(at)
            .push(", ")
            .push_bind(id)
            .push(")");
    }
    query
        .push(" ORDER BY s.created_at DESC, s.id DESC LIMIT ")
        .push_bind(EXPORT_CHUNK_ROWS);
    query.build_query_as().fetch_all(pool).await
}

/// The CSV lines of one chunk.
fn export_lines(rows: &[ExportRow]) -> Bytes {
    let mut csv = String::with_capacity(rows.len() * 96);
    for r in rows {
        let fields = [
            csv_field(&r.wa_id),
            csv_field(&r.created_at.to_rfc3339()),
            csv_field(&r.reason_kind),
            csv_field(&r.source),
            csv_field(r.business.as_deref().unwrap_or("")),
            csv_field(r.campaign.as_deref().unwrap_or("")),
            csv_field(&r.said),
        ];
        csv.push_str(&fields.join(","));
        csv.push_str("\r\n");
    }
    Bytes::from(csv)
}

/// Where the export stream is.
struct ExportState {
    pool: PgPool,
    after: Option<(DateTime<Utc>, Uuid)>,
    header_sent: bool,
    done: bool,
}

/// The whole list as CSV, one keyset chunk of [`EXPORT_CHUNK_ROWS`] rows at a time: memory never
/// holds more than one chunk, however long the list is. A failed chunk ends the stream with an
/// error, so the client sees a broken download and never a file that looks complete.
pub(crate) fn export_stream(
    pool: PgPool,
) -> impl futures_util::Stream<Item = Result<Bytes, sqlx::Error>> {
    futures_util::stream::unfold(
        ExportState {
            pool,
            after: None,
            header_sent: false,
            done: false,
        },
        |mut state| async move {
            if state.done {
                return None;
            }
            if !state.header_sent {
                state.header_sent = true;
                return Some((Ok(Bytes::from_static(EXPORT_HEADER.as_bytes())), state));
            }
            match export_chunk(&state.pool, state.after).await {
                Ok(rows) => {
                    let last = rows.last()?;
                    state.after = Some((last.created_at, last.id));
                    // A short chunk is the last one: no extra empty query.
                    state.done = (rows.len() as i64) < EXPORT_CHUNK_ROWS;
                    let lines = export_lines(&rows);
                    Some((Ok(lines), state))
                }
                Err(e) => {
                    state.done = true;
                    Some((Err(e), state))
                }
            }
        },
    )
}

async fn export_route(
    State(state): State<StopListState>,
    me: CurrentAdmin,
) -> Result<Response, ApiError> {
    require(&me, Permission::ApproveDailyList)?;
    let mut tx = state.pool.begin().await?;
    // The count is the active partial index only; the rows follow in chunks.
    let count: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_stop_list WHERE removed_at IS NULL")
            .fetch_one(&mut *tx)
            .await?;
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(me.id),
            action: "stop_list.exported",
            target: Target::new("stop_list", "export"),
            details: json!({"count": count}),
        },
    )
    .await?;
    tx.commit().await?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"stop-list.csv\"",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        Body::from_stream(export_stream(state.pool)),
    )
        .into_response())
}

/// The stop list routes. Every one needs a `CurrentAdmin` from the sign-in layer.
pub fn router(pool: PgPool, clock: Arc<dyn Clock>) -> Router {
    Router::new()
        .route("/api/ss/stop-list", get(list).post(add_route))
        .route("/api/ss/stop-list/export", get(export_route))
        .route("/api/ss/stop-list/{id}", delete(remove_route))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(StopListState { pool, clock })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_week_starts_on_monday_in_johannesburg() {
        // Wednesday 9 Dec 2026 10:00 UTC is Wednesday 12:00 in Johannesburg: the week began
        // Monday 7 Dec 00:00 SAST, which is Sunday 6 Dec 22:00 UTC.
        let wed = Utc.with_ymd_and_hms(2026, 12, 9, 10, 0, 0).unwrap();
        assert_eq!(
            week_start(wed),
            Utc.with_ymd_and_hms(2026, 12, 6, 22, 0, 0).unwrap()
        );
        // Sunday 23:30 UTC is already Monday 01:30 in Johannesburg: a new week.
        let sunday_late = Utc.with_ymd_and_hms(2026, 12, 13, 23, 30, 0).unwrap();
        assert_eq!(
            week_start(sunday_late),
            Utc.with_ymd_and_hms(2026, 12, 13, 22, 0, 0).unwrap()
        );
        // Monday 00:00 SAST exactly is the start of its own week.
        let monday = Utc.with_ymd_and_hms(2026, 12, 6, 22, 0, 0).unwrap();
        assert_eq!(week_start(monday), monday);
        // One second before it still belongs to the week before.
        let before = monday - Duration::seconds(1);
        assert_eq!(week_start(before), monday - Duration::days(7));
    }

    #[test]
    fn csv_fields_are_quoted_and_formulas_are_defused() {
        assert_eq!(csv_field("plain"), "\"plain\"");
        assert_eq!(csv_field("say \"stop\", now"), "\"say \"\"stop\"\", now\"");
        assert_eq!(csv_field("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
        assert_eq!(csv_field("+27825550144"), "\"'+27825550144\"");
        assert_eq!(csv_field("@a"), "\"'@a\"");
        assert_eq!(csv_field(""), "\"\"");
        assert_eq!(csv_field("line\nbreak"), "\"line\nbreak\"");
    }

    #[test]
    fn only_the_last_four_digits_are_shown() {
        assert_eq!(ending_digits("27825550144"), "0144");
        assert_eq!(ending_digits("123"), "123");
        assert_eq!(ending_digits(""), "");
    }

    #[test]
    fn who_added_a_number_follows_the_actor_and_the_source() {
        let admin = Uuid::from_u128(1);
        assert_eq!(
            added_by(&Actor::admin(admin), Source::Owner),
            ("admin", Some(admin.to_string()))
        );
        assert_eq!(
            added_by(&Actor::agent("messenger", admin), Source::Inbound),
            ("agent", Some("messenger".to_owned()))
        );
        assert_eq!(added_by(&Actor::System, Source::Inbound), ("owner", None));
        assert_eq!(
            added_by(&Actor::System, Source::PreviewButton),
            ("owner", None)
        );
        assert_eq!(
            added_by(&Actor::Entrepreneur(admin), Source::Entrepreneur),
            ("entrepreneur", Some(admin.to_string()))
        );
    }
}
