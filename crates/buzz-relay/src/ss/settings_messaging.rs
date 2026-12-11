//! The Sending numbers and Messages settings screens (P2-T30).
//!
//! * `GET /api/ss/sending` returns the sending numbers (Colony's WhatsApp connections), the send
//!   window, the gap between messages in minutes and whether each daily list needs approval.
//! * `PUT /api/ss/sending` changes the window, the gap, list approval and "slow down on quality
//!   drop" in one transaction: every key goes through [`settings::set_in_tx`], so each change is
//!   validated by the registry, versioned and logged as `setting.changed` with `from` and `to`.
//! * `PUT /api/ss/sending/numbers/{id}` changes one number's cap and on/off switch. A number that
//!   is switched off is held with Colony's own owner pause, which the sender already respects.
//! * `GET /api/ss/messages/settings` returns the templates Colony's Meta sync knows (name, kind,
//!   Meta status), the stop words, the notice limits and the template languages.
//! * `PUT /api/ss/messages/settings/stop-words` replaces the admin's stop words. They are added to
//!   Colony's reviewed opt-out rules and never replace or remove one of them (see
//!   [`current_rules`]).
//!
//! Every route needs `ChangeAgentInstructions` (Everything only). Rules the registry holds, such as
//! "the window may only narrow 08:00 to 18:00" and "a person approves each list", are enforced in
//! `buzz_core::ss::settings_p2::check` for every writer, not only here; this file only gives them
//! the friendly error codes the screens read.
//!
//! The numbers are Colony's, read and changed through Colony's own functions (ruling R161), so the
//! screen and the sender cannot disagree: the list is `whatsapp_list_connections`, "sent today" is
//! `whatsapp_count_new_chats_by_number_since` over `sast_day_start` (the very count the sender's
//! cap uses, failed attempts excluded), "blocked" is `WhatsappConnection::is_paused` without the
//! admin's own switch, the cap limit is `MAX_DAILY_NEW_CHAT_CAP`, and a change is
//! `whatsapp_set_number_daily_cap` or `whatsapp_set_number_owner_paused`. Colony's `status_view`
//! needs the whole relay state; this module needs only a pool, so it calls the functions
//! `status_view` is made of.
//!
//! Cost shape (a handful of numbers and templates, ten times launch: 20 numbers, 500 templates,
//! and 3,000,000 messages in `whatsapp_messages`): the numbers list is one read of
//! `whatsapp_connections` plus one grouped count of today's new chats (a range of the partial
//! index `whatsapp_messages_connection_new_chat_day` per number); templates are one read of a table
//! the Meta sync keeps under a few hundred rows; a save is a window lock, a few settings reads and
//! up to five appends in one transaction.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use buzz_core::ss::clock::Clock;
use buzz_core::ss::replies::{validate_stop_word, Rules};
use buzz_core::ss::roles::Permission;
use buzz_core::ss::settings as registry;
use buzz_core::ss::settings_p2::{format_hhmm, lines, parse_hhmm, MAX_STOP_WORDS};
use buzz_core::tenant::{CommunityId, SS_COMMUNITY_ID};
use buzz_db::whatsapp::{WhatsappConnection, MAX_DAILY_NEW_CHAT_CAP};
use buzz_db::{Db, DbError};

use super::activity::{self, Actor, Entry, Target};
use super::permission::{require, ApiError, CurrentAdmin};
use super::settings::{self, SettingError};
use crate::whatsapp::connect::normalize_quality;
use crate::whatsapp::policy::sast_day_start;

/// The settings the dedicated routes of this file write. The generic single-key route is closed
/// for exactly these keys (ruling R162: every key has one writer), and open, with its area's
/// permission, for every other Phase 2 key.
pub const SERVED_KEYS: [&str; 7] = [
    "outreach.send_start",
    "outreach.send_end",
    "outreach.gap_min_seconds",
    "outreach.gap_max_seconds",
    "outreach.require_list_approval",
    "outreach.slow_down_on_quality_drop",
    "messaging.stop_words",
];

/// Whether a dedicated route of this file writes `key`.
pub fn serves(key: &str) -> bool {
    SERVED_KEYS.contains(&key)
}

/// The lock the sending window is saved under, so two saves cannot both pass the order check.
const WINDOW_LOCK: &str = "outreach.send_window";
/// The largest request body these routes read.
const MAX_BODY_BYTES: usize = 16 * 1024;

/// What the routes hold.
#[derive(Clone)]
pub struct MessagingState {
    /// The relay's database pool, running as `ss_app`.
    pub pool: PgPool,
    /// Where "today" comes from for "sent today" (never the system time directly).
    pub clock: Arc<dyn Clock>,
}

// ---- errors --------------------------------------------------------------------------------

fn unprocessable(code: &'static str, message: &'static str, extra: Value) -> Response {
    let mut body = json!({"error": code, "message": message});
    if let (Some(map), Value::Object(extra)) = (body.as_object_mut(), extra) {
        map.extend(extra);
    }
    (StatusCode::UNPROCESSABLE_ENTITY, Json(body)).into_response()
}

fn bad_body(message: &'static str) -> Response {
    ApiError::bad_request("bad_body", message).into_response()
}

/// A setting refusal as the screen reads it.
fn setting_refusal(e: SettingError) -> Response {
    match e {
        SettingError::OutOfRange { key, min, max } if key.starts_with("outreach.send_") => {
            unprocessable(
                "out_of_range",
                "Sending may only start and stop between 08:00 and 18:00.",
                json!({"key": key, "min": format_hhmm(min as u16), "max": format_hhmm(max as u16)}),
            )
        }
        SettingError::OutOfRange { key, min, max } => unprocessable(
            "out_of_range",
            "That number is outside the allowed range.",
            json!({"key": key, "min": min, "max": max}),
        ),
        SettingError::TypeMismatch { key, expected } if key == "outreach.require_list_approval" => {
            let _ = expected;
            (
                StatusCode::CONFLICT,
                Json(json!({
                    "error": "list_approval_required",
                    "message": "A person approves each day's list. This cannot be turned off yet.",
                })),
            )
                .into_response()
        }
        SettingError::TypeMismatch { key, expected } => unprocessable(
            "bad_value",
            "That value is not the kind this setting holds.",
            json!({"key": key, "expected": expected}),
        ),
        SettingError::UnknownKey(_) | SettingError::Rejected { .. } => {
            ApiError::internal().into_response()
        }
        SettingError::Stale { .. } => settings_changed(),
        SettingError::Database(e) => db_response(e),
        SettingError::Activity(activity::ActivityError::Database(e)) => db_response(e),
        SettingError::Activity(e) => ApiError::from(e).into_response(),
    }
}

/// Someone else saved at the same moment: the screen reloads and asks again.
fn settings_changed() -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "settings_changed",
            "message": "Someone else changed these settings at the same moment. Reload and try again.",
        })),
    )
        .into_response()
}

/// A database failure as a response. A serialization failure, a deadlock or a unique clash is two
/// saves meeting each other (409), never a fault of ours (500).
fn db_response(e: sqlx::Error) -> Response {
    let meeting = e
        .as_database_error()
        .and_then(|d| d.code())
        .is_some_and(|code| matches!(code.as_ref(), "40001" | "40P01" | "23505"));
    if meeting {
        settings_changed()
    } else {
        ApiError::from(e).into_response()
    }
}

// ---- reading --------------------------------------------------------------------------------

/// Meta's quality colours as the screen words them (Colony's reading of the rating, reworded).
fn quality(rating: &str) -> &'static str {
    match normalize_quality(Some(rating)) {
        Some("GREEN") => "high",
        Some("YELLOW") => "medium",
        Some("RED") => "low",
        _ => "unknown",
    }
}

/// Whether anything but the admin's own switch holds this number: Colony's `is_paused` (quality,
/// Meta, the token, a payment or Meta account health stop) read with the switch off.
fn held_by_the_system(connection: &WhatsappConnection) -> bool {
    WhatsappConnection {
        owner_paused: false,
        ..connection.clone()
    }
    .is_paused()
}

/// One number as the screen shows it. `sent_today` is Colony's per-number count of new chats
/// since the Johannesburg midnight.
fn number_json(position: usize, connection: &WhatsappConnection, sent_today: i64) -> Value {
    json!({
        "id": connection.id,
        "name": format!("Number {}", position + 1),
        "brand": connection.verified_name,
        "quality": quality(&connection.quality_rating),
        "newChatsPerDay": connection.daily_new_chat_cap,
        "sentToday": sent_today,
        "on": !connection.owner_paused,
        "blocked": held_by_the_system(connection),
    })
}

fn colony_error(e: DbError) -> ApiError {
    tracing::error!(error = %e, "sending numbers: Colony's store failed");
    ApiError::internal()
}

fn community() -> CommunityId {
    CommunityId::from_uuid(SS_COMMUNITY_ID)
}

async fn numbers(state: &MessagingState) -> Result<Vec<Value>, ApiError> {
    let db = Db::from_pool(state.pool.clone());
    let connections = db
        .whatsapp_list_connections(community())
        .await
        .map_err(colony_error)?;
    // The same count, over the same day, that the sender's daily cap reads.
    let sent: HashMap<Uuid, i64> = db
        .whatsapp_count_new_chats_by_number_since(community(), sast_day_start(state.clock.now()))
        .await
        .map_err(colony_error)?;
    Ok(connections
        .iter()
        .enumerate()
        .map(|(i, c)| number_json(i, c, sent.get(&c.id).copied().unwrap_or(0)))
        .collect())
}

/// The value in force for `key`, read through a concrete connection (the generic `settings::get`
/// future is not `Send`, so handlers read through `ss_settings::latest` and the registry default).
async fn read_on(conn: &mut PgConnection, key: &str) -> Result<Value, sqlx::Error> {
    let stored = buzz_db::ss_settings::latest(conn, key).await?;
    Ok(match stored {
        Some((_, value)) => value,
        None => registry::def(key)
            .map(|d| d.default.clone())
            .unwrap_or(Value::Null),
    })
}

async fn setting(pool: &PgPool, key: &str) -> Result<Value, ApiError> {
    let mut conn = pool.acquire().await?;
    Ok(read_on(&mut conn, key).await?)
}

fn seconds_as_minutes(seconds: &Value) -> Value {
    let s = seconds.as_i64().unwrap_or(0);
    if s % 60 == 0 {
        json!(s / 60)
    } else {
        json!(s as f64 / 60.0)
    }
}

async fn sending_view(state: &MessagingState) -> Result<Value, ApiError> {
    let pool = &state.pool;
    Ok(json!({
        "numbers": numbers(state).await?,
        "windowStart": setting(pool, "outreach.send_start").await?,
        "windowEnd": setting(pool, "outreach.send_end").await?,
        "gapMinutes": {
            "min": seconds_as_minutes(&setting(pool, "outreach.gap_min_seconds").await?),
            "max": seconds_as_minutes(&setting(pool, "outreach.gap_max_seconds").await?),
        },
        "requireListApproval": setting(pool, "outreach.require_list_approval").await?,
        "slowDownOnQualityDrop": setting(pool, "outreach.slow_down_on_quality_drop").await?,
        "earliest": buzz_core::ss::settings_p2::WINDOW_EARLIEST,
        "latest": buzz_core::ss::settings_p2::WINDOW_LATEST,
    }))
}

async fn get_sending(
    State(state): State<MessagingState>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    Ok(Json(sending_view(&state).await?))
}

// ---- changing the sending settings ------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct SendingBody {
    window_start: Option<String>,
    window_end: Option<String>,
    gap_minutes: Option<GapBody>,
    require_list_approval: Option<bool>,
    slow_down_on_quality_drop: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GapBody {
    min: f64,
    max: f64,
}

/// Minutes as whole seconds, or `None` when the number is not a finite, whole number of seconds
/// within a day.
fn minutes_to_seconds(minutes: f64) -> Option<i64> {
    if !minutes.is_finite() || !(0.0..=1440.0).contains(&minutes) {
        return None;
    }
    let seconds = minutes * 60.0;
    let whole = seconds.round();
    ((seconds - whole).abs() < 1e-6).then_some(whole as i64)
}

async fn put_sending(
    State(state): State<MessagingState>,
    me: CurrentAdmin,
    body: Bytes,
) -> Response {
    if let Err(e) = require(&me, Permission::ChangeAgentInstructions) {
        return e.into_response();
    }
    let Ok(body) = serde_json::from_slice::<SendingBody>(&body) else {
        return bad_body("Send the window, the gap in minutes or the switches to change.");
    };
    match apply_sending(&state, &me, body).await {
        Ok(()) => match sending_view(&state).await {
            Ok(view) => Json(view).into_response(),
            Err(e) => e.into_response(),
        },
        Err(response) => response,
    }
}

async fn apply_sending(
    state: &MessagingState,
    me: &CurrentAdmin,
    body: SendingBody,
) -> Result<(), Response> {
    // The gap, in minutes on the screen and seconds in the setting (no database needed).
    let gap = match &body.gap_minutes {
        Some(gap) => {
            let (Some(min), Some(max)) = (minutes_to_seconds(gap.min), minutes_to_seconds(gap.max))
            else {
                return Err(unprocessable(
                    "bad_gap",
                    "Give the gap in minutes, in whole seconds.",
                    json!({}),
                ));
            };
            if min < 20 || max < 20 || min > 3600 || max > 3600 {
                return Err(unprocessable(
                    "out_of_range",
                    "The gap must be between 20 seconds and 60 minutes.",
                    json!({"key": "outreach.gap_min_seconds", "min": 20, "max": 3600}),
                ));
            }
            if min > max {
                return Err(unprocessable(
                    "gap_order",
                    "The shortest gap cannot be longer than the longest.",
                    json!({}),
                ));
            }
            Some((min, max))
        }
        None => None,
    };

    // One transaction: every key or none.
    let mut tx = state.pool.begin().await.map_err(db_response)?;

    // The window: the order is checked against the values saved at this moment, under a lock every
    // save of the window takes, so two saves (start 17:00 and end 09:00) cannot both pass.
    let window_changes = body.window_start.is_some() || body.window_end.is_some();
    let (mut start, mut end) = (String::new(), String::new());
    if window_changes {
        super::settings::lock_group(&mut tx, WINDOW_LOCK)
            .await
            .map_err(db_response)?;
        start = match &body.window_start {
            Some(s) => s.clone(),
            None => read_on(&mut tx, "outreach.send_start")
                .await
                .map_err(db_response)?
                .as_str()
                .unwrap_or("08:00")
                .to_owned(),
        };
        end = match &body.window_end {
            Some(s) => s.clone(),
            None => read_on(&mut tx, "outreach.send_end")
                .await
                .map_err(db_response)?
                .as_str()
                .unwrap_or("18:00")
                .to_owned(),
        };
        // Out-of-window times are the registry's refusal; the order is ours.
        if let (Some(a), Some(b)) = (parse_hhmm(&start), parse_hhmm(&end)) {
            let in_window = |m: u16| (480..=1080).contains(&m);
            if in_window(a) && in_window(b) && a >= b {
                return Err(unprocessable(
                    "window_order",
                    "Sending must start before it stops.",
                    json!({}),
                ));
            }
        }
    }

    let actor = Actor::admin(me.id);
    let mut changes: Vec<(&'static str, Value)> = Vec::new();
    if body.window_start.is_some() {
        changes.push(("outreach.send_start", json!(start)));
    }
    if body.window_end.is_some() {
        changes.push(("outreach.send_end", json!(end)));
    }
    if let Some((min, max)) = gap {
        changes.push(("outreach.gap_min_seconds", json!(min)));
        changes.push(("outreach.gap_max_seconds", json!(max)));
    }
    if let Some(on) = body.require_list_approval {
        changes.push(("outreach.require_list_approval", json!(on)));
    }
    if let Some(on) = body.slow_down_on_quality_drop {
        changes.push(("outreach.slow_down_on_quality_drop", json!(on)));
    }
    for (key, value) in changes {
        // A key already holding the value is not a change and writes no line.
        let current = read_on(&mut tx, key).await.map_err(db_response)?;
        if current == value {
            continue;
        }
        settings::set_in_tx(&mut *tx, key, value, actor.clone())
            .await
            .map_err(setting_refusal)?;
    }
    tx.commit().await.map_err(db_response)?;
    Ok(())
}

// ---- one number -----------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NumberBody {
    cap: Option<i64>,
    on: Option<bool>,
}

/// The 32 bytes Colony's pause columns hold for "who": a digest of the admin's id.
fn pause_marker(admin: Uuid) -> Vec<u8> {
    Sha256::digest(format!("ss_admin:{admin}").as_bytes()).to_vec()
}

async fn put_number(
    State(state): State<MessagingState>,
    me: CurrentAdmin,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    if let Err(e) = require(&me, Permission::ChangeAgentInstructions) {
        return e.into_response();
    }
    let Ok(id) = Uuid::parse_str(&id) else {
        return ApiError::not_found().into_response();
    };
    let Ok(body) = serde_json::from_slice::<NumberBody>(&body) else {
        return bad_body("Send {\"cap\": ..., \"on\": ...}.");
    };
    if body.cap.is_none() && body.on.is_none() {
        return bad_body("Send {\"cap\": ..., \"on\": ...}.");
    }
    if let Some(cap) = body.cap {
        if !(0..=i64::from(MAX_DAILY_NEW_CHAT_CAP)).contains(&cap) {
            return unprocessable(
                "out_of_range",
                "New chats per day must be between 0 and 1000.",
                json!({"min": 0, "max": MAX_DAILY_NEW_CHAT_CAP}),
            );
        }
    }
    match change_number(&state, &me, id, body).await {
        Ok(true) => match numbers(&state).await {
            Ok(all) => {
                let one = all.into_iter().find(|n| n["id"] == json!(id));
                Json(one.unwrap_or(Value::Null)).into_response()
            }
            Err(e) => e.into_response(),
        },
        Ok(false) => ApiError::not_found().into_response(),
        Err(e) => e.into_response(),
    }
}

/// Change one number through Colony's own setters; `false` when there is no such number.
///
/// Colony's setters commit on their own connection, so the change cannot share a transaction with
/// the activity line. The order is: take a lock for this number (so two admins changing it take
/// turns and the log's from and to are exact), change it, write the line and commit. If the line
/// cannot be written the change is put back, so a number is never changed without a record.
async fn change_number(
    state: &MessagingState,
    me: &CurrentAdmin,
    id: Uuid,
    body: NumberBody,
) -> Result<bool, ApiError> {
    let db = Db::from_pool(state.pool.clone());
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('ss_sending_number:' || $1::text, 0))",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let Some(before) = db
        .whatsapp_get_connection_by_id(community(), id)
        .await
        .map_err(colony_error)?
    else {
        return Ok(false);
    };
    let (cap_now, paused_now) = (before.daily_new_chat_cap, before.owner_paused);
    let at = state.clock.now();
    let mut diff = Map::new();
    if let Some(cap) = body.cap.filter(|c| *c != i64::from(cap_now)) {
        db.whatsapp_set_number_daily_cap(community(), id, cap as i32)
            .await
            .map_err(colony_error)?;
        diff.insert("cap".into(), json!({"from": cap_now, "to": cap}));
    }
    // `on` means not paused: a change is when it differs from what is stored.
    if let Some(on) = body.on.filter(|on| *on == paused_now) {
        if let Err(e) = db
            .whatsapp_set_number_owner_paused(community(), id, !on, &pause_marker(me.id), at)
            .await
        {
            restore_number(&db, id, &before, &diff).await;
            return Err(colony_error(e));
        }
        diff.insert("on".into(), json!({"from": !paused_now, "to": on}));
    }
    if diff.is_empty() {
        return Ok(true);
    }
    let (key, from, to) = if diff.len() == 1 {
        let (k, v) = diff
            .iter()
            .next()
            .map(|(k, v)| (k.clone(), v.clone()))
            .unwrap_or_default();
        (
            format!("sending_number.{id}.{k}"),
            v["from"].clone(),
            v["to"].clone(),
        )
    } else {
        (
            format!("sending_number.{id}"),
            json!({"cap": cap_now, "on": !paused_now}),
            json!({
                "cap": body.cap.unwrap_or(i64::from(cap_now)),
                "on": body.on.unwrap_or(!paused_now),
            }),
        )
    };
    let logged = async {
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: "setting.changed",
                target: Target::new("sending_number", id),
                details: json!({"key": key, "from": from, "to": to}),
            },
        )
        .await
        .map_err(ApiError::from)?;
        Ok::<(), ApiError>(())
    }
    .await;
    if let Err(e) = logged {
        restore_number(&db, id, &before, &diff).await;
        return Err(e);
    }
    if let Err(e) = tx.commit().await {
        restore_number(&db, id, &before, &diff).await;
        return Err(e.into());
    }
    Ok(true)
}

/// Put back what [`change_number`] changed (best effort: it runs only when the record of the
/// change could not be written).
async fn restore_number(
    db: &Db,
    id: Uuid,
    before: &WhatsappConnection,
    changed: &Map<String, Value>,
) {
    if changed.contains_key("cap") {
        let _ = db
            .whatsapp_set_number_daily_cap(community(), id, before.daily_new_chat_cap)
            .await;
    }
    if changed.contains_key("on") {
        let marker = before
            .owner_paused_by
            .clone()
            .filter(|m| m.len() == 32)
            .unwrap_or_else(|| pause_marker(Uuid::nil()));
        let at = before.owner_paused_at.unwrap_or_else(chrono::Utc::now);
        let _ = db
            .whatsapp_set_number_owner_paused(community(), id, before.owner_paused, &marker, at)
            .await;
    }
}

// ---- messages settings -----------------------------------------------------------------------

/// A template's category as the screen words it.
fn template_kind(category: &str) -> &'static str {
    match category.to_ascii_uppercase().as_str() {
        "MARKETING" => "marketing",
        "UTILITY" => "utility",
        "AUTHENTICATION" => "signInCode",
        _ => "other",
    }
}

/// Meta's template status as the screen words it.
fn template_status(status: &str) -> String {
    match status.to_ascii_uppercase().as_str() {
        "APPROVED" => "approved".to_owned(),
        "PENDING" | "IN_APPEAL" => "inReview".to_owned(),
        "REJECTED" => "rejected".to_owned(),
        "PAUSED" => "paused".to_owned(),
        "DISABLED" => "disabled".to_owned(),
        "" => "unknown".to_owned(),
        other => other.to_ascii_lowercase(),
    }
}

async fn messages_view(state: &MessagingState) -> Result<Value, ApiError> {
    // The templates Colony's Meta sync keeps for the connected accounts, through Colony's own read.
    let mut templates = Db::from_pool(state.pool.clone())
        .whatsapp_list_templates(community())
        .await
        .map_err(colony_error)?;
    templates.sort_by(|a, b| (&a.name, &a.language).cmp(&(&b.name, &b.language)));
    // Languages: each language the sync holds and how many of its templates Meta approved.
    let mut languages: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    for t in &templates {
        let entry = languages.entry(t.language.clone()).or_default();
        entry.1 += 1;
        if template_status(&t.status) == "approved" {
            entry.0 += 1;
        }
    }
    let pool = &state.pool;
    let words = setting(pool, "messaging.stop_words").await?;
    Ok(json!({
        "templates": templates.iter().map(|t| json!({
            "name": t.name,
            "language": t.language,
            "kind": template_kind(&t.category),
            "meta": template_status(&t.status),
        })).collect::<Vec<_>>(),
        "languages": languages.into_iter().map(|(code, (approved, total))| json!({
            "language": code, "approved": approved, "total": total,
        })).collect::<Vec<_>>(),
        "stopWords": lines(words.as_str().unwrap_or_default()),
        "maxNoticesPerDay": setting(pool, "notices.max_per_day").await?,
        "quietStart": setting(pool, "notices.quiet_from").await?,
        "quietEnd": setting(pool, "notices.quiet_to").await?,
        "yesPhrases": lines(setting(pool, "outreach.yes_phrases").await?.as_str().unwrap_or_default()),
    }))
}

async fn get_messages(
    State(state): State<MessagingState>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    Ok(Json(messages_view(&state).await?))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct StopWordsBody {
    #[serde(alias = "words")]
    stop_words: Vec<String>,
}

async fn put_stop_words(
    State(state): State<MessagingState>,
    me: CurrentAdmin,
    body: Bytes,
) -> Response {
    if let Err(e) = require(&me, Permission::ChangeAgentInstructions) {
        return e.into_response();
    }
    let Ok(body) = serde_json::from_slice::<StopWordsBody>(&body) else {
        return bad_body("Send {\"stopWords\": [\"Stop\", ...]}.");
    };
    let mut kept: Vec<String> = Vec::new();
    for word in &body.stop_words {
        match validate_stop_word(word) {
            Ok(valid) => {
                if !kept.iter().any(|k| k.eq_ignore_ascii_case(&valid)) {
                    kept.push(valid);
                }
            }
            Err(_) => {
                return unprocessable(
                    "bad_stop_word",
                    "A stop word is 4 to 40 letters and spaces.",
                    json!({"word": word.chars().take(60).collect::<String>()}),
                )
            }
        }
    }
    if kept.len() > MAX_STOP_WORDS {
        return unprocessable(
            "too_many_stop_words",
            "There is room for 50 stop words.",
            json!({"max": MAX_STOP_WORDS}),
        );
    }
    let joined = kept.join("\n");
    let changed = async {
        let mut conn = state.pool.acquire().await?;
        let current = read_on(&mut conn, "messaging.stop_words").await?;
        drop(conn);
        if current.as_str() != Some(joined.as_str()) {
            settings::set_in_tx(
                &state.pool,
                "messaging.stop_words",
                json!(joined),
                Actor::admin(me.id),
            )
            .await?;
        }
        Ok::<(), SettingError>(())
    }
    .await;
    match changed {
        Ok(()) => match messages_view(&state).await {
            Ok(view) => Json(view).into_response(),
            Err(e) => e.into_response(),
        },
        Err(e) => setting_refusal(e),
    }
}

/// Colony's reviewed opt-out rules plus the admin's saved stop words and yes phrases: what the
/// reply classifier runs with. The saved words are added to Colony's rules and never replace
/// them, so removing "Stop" from the list leaves Colony's own "stop" rule active.
pub async fn current_rules(pool: &PgPool) -> Result<Rules, SettingError> {
    let mut conn = pool.acquire().await?;
    let words = read_on(&mut conn, "messaging.stop_words").await?;
    let yes = read_on(&mut conn, "outreach.yes_phrases").await?;
    Ok(Rules::from_settings(
        &lines(words.as_str().unwrap_or_default()),
        &lines(yes.as_str().unwrap_or_default()),
    ))
}

/// The sending numbers and messages settings routes. Every one needs a `CurrentAdmin` from the
/// sign-in layer.
pub fn router(pool: PgPool, clock: Arc<dyn Clock>) -> Router {
    Router::new()
        .route("/api/ss/sending", get(get_sending).put(put_sending))
        .route("/api/ss/sending/numbers/{id}", put(put_number))
        .route("/api/ss/messages/settings", get(get_messages))
        .route("/api/ss/messages/settings/stop-words", put(put_stop_words))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(MessagingState { pool, clock })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_become_whole_seconds() {
        assert_eq!(minutes_to_seconds(3.0), Some(180));
        assert_eq!(minutes_to_seconds(6.0), Some(360));
        assert_eq!(minutes_to_seconds(0.5), Some(30));
        assert_eq!(minutes_to_seconds(0.3333333), None);
        assert_eq!(minutes_to_seconds(f64::NAN), None);
        assert_eq!(minutes_to_seconds(-1.0), None);
        assert_eq!(minutes_to_seconds(2000.0), None);
    }

    #[test]
    fn meta_words_become_screen_words() {
        assert_eq!(quality("GREEN"), "high");
        assert_eq!(quality("YELLOW"), "medium");
        assert_eq!(quality("RED"), "low");
        assert_eq!(quality("UNKNOWN"), "unknown");
        assert_eq!(template_kind("MARKETING"), "marketing");
        assert_eq!(template_kind("AUTHENTICATION"), "signInCode");
        assert_eq!(template_status("PENDING"), "inReview");
        assert_eq!(template_status("APPROVED"), "approved");
        assert_eq!(template_status(""), "unknown");
    }

    /// A database error that carries a SQLSTATE, as Postgres reports two saves meeting.
    #[derive(Debug)]
    struct Meeting(&'static str);

    impl std::fmt::Display for Meeting {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "database error {}", self.0)
        }
    }

    impl std::error::Error for Meeting {}

    impl sqlx::error::DatabaseError for Meeting {
        fn message(&self) -> &str {
            "meeting"
        }
        fn code(&self) -> Option<std::borrow::Cow<'_, str>> {
            Some(std::borrow::Cow::Borrowed(self.0))
        }
        fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
            self
        }
        fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
            self
        }
        fn kind(&self) -> sqlx::error::ErrorKind {
            sqlx::error::ErrorKind::Other
        }
    }

    #[test]
    fn two_saves_meeting_are_a_409_and_a_real_fault_is_a_500() {
        // Serialization failure, deadlock and unique clash: the other save won, ask again.
        for code in ["40001", "40P01", "23505"] {
            let response = db_response(sqlx::Error::Database(Box::new(Meeting(code))));
            assert_eq!(response.status(), StatusCode::CONFLICT, "{code}");
        }
        // Anything else is ours.
        let response = db_response(sqlx::Error::Database(Box::new(Meeting("XX000"))));
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
        let response = db_response(sqlx::Error::RowNotFound);
        assert_ne!(response.status(), StatusCode::CONFLICT);
        // A compare-and-set that lost (SettingError::Stale) is a 409 too, never a 500.
        let stale = setting_refusal(SettingError::Stale {
            key: "outreach.send_start".to_owned(),
            current_version: 4,
            current_value: json!("09:00"),
        });
        assert_eq!(stale.status(), StatusCode::CONFLICT);
        let database = setting_refusal(SettingError::Database(sqlx::Error::Database(Box::new(
            Meeting("40001"),
        ))));
        assert_eq!(database.status(), StatusCode::CONFLICT);
    }

    #[test]
    fn the_cap_limit_is_colonys() {
        assert_eq!(MAX_DAILY_NEW_CHAT_CAP, 1000);
    }

    #[test]
    fn the_pause_marker_is_32_bytes_and_per_admin() {
        let a = pause_marker(Uuid::from_u128(1));
        assert_eq!(a.len(), 32);
        assert_ne!(a, pause_marker(Uuid::from_u128(2)));
    }
}
