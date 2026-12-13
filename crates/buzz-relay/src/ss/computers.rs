//! Computers: link this device, heartbeats, the list, rename, and the offline alert.
//!
//! A computer is a signed-in admin device: the device key that signed the request. Linking one
//! never takes a key or an id from the body, so nobody can link or heartbeat on behalf of a
//! device they do not hold.
//!
//! * `POST /api/ss/computers` `{ name, platform, appVersion }` returns `{ id }`: link this device.
//!   Linking a device that is already linked returns the same id and refreshes the platform and
//!   version; the name changes only through `PATCH`.
//! * `POST /api/ss/computers/{id}/heartbeat` `{ appVersion, buildsFolder, buildsFolderBytes,
//!   ai? }`: the computer says it is alive (every `computers.heartbeat_seconds`). A device can only
//!   heartbeat its own computer (any other id is a 404, so the route tells nobody which ids
//!   exist). A signed-out device never gets here: the sign-in layer answers `401
//!   device_signed_out` first.
//! * `GET /api/ss/computers`: the computers (at most [`LIST_LIMIT`], oldest first, always including
//!   this device's own) with `online`, their agents and their role (`home` or `standing_by`),
//!   from one statement. `agentsHaveHome` and each `thisComputer` do not depend on the cut, and
//!   `truncated` is true when more computers exist than the list shows.
//! * `PATCH /api/ss/computers/{id}` `{ name }`: rename.
//!
//! Linking, renaming and (in `agents.rs`) setting the home need `ChangeAgentInstructions` (the
//! Roles board puts "what the computers do" there; the settings route uses the same permission
//! for the `computers.*` settings). Reading needs `SeeHomePipelineNeeds`. A heartbeat needs no
//! permission beyond the device being the computer's own.
//!
//! Online: `last_heartbeat_at > now() - 3 x computers.heartbeat_seconds`, computed by the
//! database clock inside the list statement, never stored.
//!
//! The offline alert ([`run_offline_check`]): a computer that is some agent's home and has not
//! sent a heartbeat for `computers.offline_alert_minutes` raises ONE `computer_offline` alert
//! (the partial unique index on `ss_alerts` makes a second raise a no-op), and a heartbeat clears
//! it. The check holds a transaction-scoped advisory lock, so when two relay machines tick at the
//! same moment only one does the work. The WhatsApp message to the admins arrives with notices in
//! a later phase.
//!
//! Cost shapes (computers: tens of rows at most; agents: 7 rows; measured at 2,000 computers and
//! 20,000 alerts in `explain_postgres_tests`):
//! * list: ONE statement. At most 200 computers by age plus this device's own (primary key
//!   probes), a probe of `ss_computer_ai_status`, one grouped pass over 7 agent rows, one count of
//!   the computers (for `truncated`) and one `ss_settings` primary key probe for the cadence.
//! * heartbeat: one index UPDATE on `ss_computers`, one primary key upsert (only when `ai` is
//!   sent), one `ss_alerts_one_open` UPDATE, one primary key probe on `ss_settings`.
//! * link and rename: one probe or upsert, the same alert clear on a relink, and the activity line.
//! * offline check: one pass over `ss_computers` with a probe of the 7 agent rows, one insert
//!   guarded by the partial unique index, one update that reads only the OPEN alerts through
//!   `ss_alerts_one_open` and finds each computer by primary key.

use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use buzz_core::ss::roles::Permission;
use buzz_core::ss::settings as registry;

use super::activity::{self, Actor, Entry, Target};
use super::permission::{require, ApiError, CurrentAdmin};

/// The largest request body a computer route reads.
const MAX_BODY_BYTES: usize = 16 * 1024;

/// Most computers one list returns (R123: a Signal Story install has a handful, so this is a
/// bound with a `truncated` flag, not a page).
const LIST_LIMIT: i64 = 200;

/// The agents in the order the Computer board lists them. The desktop sorts by the same order
/// (`desktop/src/ss/computer/computerVm.ts`); both are pinned to `ui-refs/fixtures/admin/Computer.json`
/// by a test each. Lists and views sort by this, never alphabetically.
pub(super) const AGENT_ORDER: [&str; 7] = [
    "scout",
    "designer",
    "publisher",
    "messenger",
    "support",
    "success",
    "bookkeeper",
];

/// The alert kind a silent home computer raises.
pub const OFFLINE_ALERT: &str = "computer_offline";

/// The setting that sets how often a computer sends a heartbeat.
const HEARTBEAT_KEY: &str = "computers.heartbeat_seconds";

/// The setting that sets how long a home computer may be silent before the alert.
const OFFLINE_KEY: &str = "computers.offline_alert_minutes";

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn bad_field(message: &'static str) -> ApiError {
    ApiError::bad_request("invalid_field", message)
}

// ---- validation -----------------------------------------------------------------------------

/// A computer's name: trimmed, 1 to 100 characters, no control characters.
fn clean_name(raw: &str) -> Result<String, ApiError> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        return Err(bad_field("Use a name of 1 to 100 characters."));
    }
    Ok(name.to_owned())
}

fn clean_platform(raw: &str) -> Result<&'static str, ApiError> {
    match raw {
        "macos" => Ok("macos"),
        "windows" => Ok("windows"),
        _ => Err(bad_field("The platform is macos or windows.")),
    }
}

/// An app version such as `0.1.0` or `0.1.0-canary.5+abc123`: 1 to 64 characters from a small
/// safe set.
fn clean_version(raw: &str) -> Result<String, ApiError> {
    let version = raw.trim();
    let ok = !version.is_empty()
        && version.len() <= 64
        && version
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+' | b'_'));
    if ok {
        Ok(version.to_owned())
    } else {
        Err(bad_field("That is not an app version."))
    }
}

/// The builds folder as the app SHOWS it (`~/...` or `%USERPROFILE%\...`), not a resolved path.
/// Phase 2's job runner must resolve it on the computer itself and must not trust this string as
/// a real path. Empty means not chosen yet; otherwise at most 1024 characters with no
/// control characters (a NUL would be refused by the database as well). A path of at most 1024 characters with no
/// control characters (a NUL would be refused by the database as well).
fn clean_folder(raw: &str) -> Result<String, ApiError> {
    let folder = raw.trim();
    if folder.chars().count() > 1024 || folder.chars().any(char::is_control) {
        return Err(bad_field("That folder path is not valid."));
    }
    Ok(folder.to_owned())
}

// ---- link this device -----------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct LinkBody {
    name: String,
    platform: String,
    app_version: String,
}

async fn link_computer(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    let body: LinkBody = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request(
            "bad_body",
            "Send the computer's name, platform and appVersion.",
        )
    })?;
    let name = clean_name(&body.name)?;
    let platform = clean_platform(&body.platform)?;
    let version = clean_version(&body.app_version)?;

    let mut tx = pool.begin().await?;
    // One statement links or finds this device's computer. `xmax = 0` is true only for a row this
    // statement inserted, which is the one case that earns an activity line.
    let (id, inserted): (Uuid, bool) = sqlx::query_as(
        "INSERT INTO ss_computers (device_pubkey, name, platform, app_version, linked_by) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (device_pubkey) DO UPDATE \
            SET platform = EXCLUDED.platform, app_version = EXCLUDED.app_version, \
                last_heartbeat_at = now() \
         RETURNING id, (xmax = 0) AS inserted",
    )
    .bind(&me.device_pubkey)
    .bind(&name)
    .bind(platform)
    .bind(&version)
    .bind(me.id)
    .fetch_one(&mut *tx)
    .await?;
    if !inserted {
        // Relinking is a sign of life, like a heartbeat: an open offline alert is cleared here,
        // in the same transaction, not left for the next check.
        clear_offline_alert(&mut tx, id).await?;
    }
    if inserted {
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: "computer.linked",
                target: Target::new("computer", id),
                details: json!({"name": name, "platform": platform}),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(json!({ "id": id })))
}

// ---- heartbeat ------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AiBody {
    runner: String,
    signed_in: bool,
    test_ok: bool,
    checked_at: String,
    detail: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct HeartbeatBody {
    app_version: String,
    builds_folder: String,
    builds_folder_bytes: i64,
    ai: Option<AiBody>,
}

struct CleanAi {
    runner: &'static str,
    signed_in: bool,
    test_ok: bool,
    checked_at: DateTime<Utc>,
    detail: &'static str,
}

fn clean_ai(ai: AiBody) -> Result<CleanAi, ApiError> {
    let runner = match ai.runner.as_str() {
        "claude_code" => "claude_code",
        "codex" => "codex",
        _ => return Err(bad_field("The runner is claude_code or codex.")),
    };
    let detail = [
        "ok",
        "not_installed",
        "not_signed_in",
        "test_failed",
        "timeout",
    ]
    .into_iter()
    .find(|d| *d == ai.detail)
    .ok_or_else(|| bad_field("That is not an AI check result."))?;
    let checked_at = DateTime::parse_from_rfc3339(&ai.checked_at)
        .map_err(|_| bad_field("checkedAt is a date and time."))?
        .with_timezone(&Utc);
    Ok(CleanAi {
        runner,
        signed_in: ai.signed_in,
        test_ok: ai.test_ok,
        checked_at,
        detail,
    })
}

/// The in-force integer value of one `computers.*` setting: the newest `ss_settings` row (one
/// primary key probe), or the registry default when the key has no row.
async fn int_setting(conn: &mut sqlx::PgConnection, key: &str) -> Result<i64, sqlx::Error> {
    let stored: Option<i64> = sqlx::query_scalar(
        "SELECT (value #>> '{}')::bigint FROM ss_settings \
         WHERE key = $1 ORDER BY version DESC LIMIT 1",
    )
    .bind(key)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(stored
        .or_else(|| registry::def(key).and_then(|d| d.default.as_i64()))
        .unwrap_or(0))
}

/// The heartbeat write: one primary key UPDATE, bound to the signing device.
pub(super) const HEARTBEAT_SQL: &str = "UPDATE ss_computers \
     SET app_version = $3, builds_folder = $4, builds_folder_bytes = $5, \
         last_heartbeat_at = now() \
     WHERE id = $1 AND device_pubkey = $2 \
     RETURNING id";

/// Clear this computer's open offline alert, if any: one probe of `ss_alerts_one_open`.
pub(super) const CLEAR_ONE_ALERT_SQL: &str = "UPDATE ss_alerts SET cleared_at = now() \
     WHERE kind = $1 AND target = $2 AND cleared_at IS NULL";

async fn clear_offline_alert(conn: &mut sqlx::PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(CLEAR_ONE_ALERT_SQL)
        .bind(OFFLINE_ALERT)
        .bind(id.to_string())
        .execute(&mut *conn)
        .await?;
    Ok(())
}

async fn heartbeat(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let id = Uuid::parse_str(&id).map_err(|_| ApiError::not_found())?;
    let body: HeartbeatBody = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request(
            "bad_body",
            "Send appVersion, buildsFolder and buildsFolderBytes.",
        )
    })?;
    let version = clean_version(&body.app_version)?;
    let folder = clean_folder(&body.builds_folder)?;
    if body.builds_folder_bytes < 0 {
        return Err(bad_field("The folder size cannot be negative."));
    }
    let ai = body.ai.map(clean_ai).transpose()?;

    let mut tx = pool.begin().await?;
    // Only the computer that belongs to the signing device: another device's id, an unknown id
    // and a device with no computer all answer the same 404.
    let found: Option<Uuid> = sqlx::query_scalar(HEARTBEAT_SQL)
        .bind(id)
        .bind(&me.device_pubkey)
        .bind(&version)
        .bind(&folder)
        .bind(body.builds_folder_bytes)
        .fetch_optional(&mut *tx)
        .await?;
    if found.is_none() {
        return Err(ApiError::not_found());
    }
    if let Some(ai) = ai {
        // The test time is the computer's own clock, stored as stated. Readers that must not
        // let a wrong clock extend freshness refuse a report dated beyond the tolerance
        // themselves: both the AI account judge (`clock_off`) and takeover placement refuse
        // a report dated more than `CLOCK_AHEAD_SECONDS` ahead (placement's candidate list
        // and its pure rules exclude it; within the tolerance placement clamps it with
        // `LEAST(checked_at, now)`). Storing the stated time is what lets the next correct
        // report replace a future-dated one (the WHERE below).
        sqlx::query(
            "INSERT INTO ss_computer_ai_status \
                 (computer_id, runner, signed_in, test_ok, checked_at, detail) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (computer_id) DO UPDATE \
                SET runner = EXCLUDED.runner, signed_in = EXCLUDED.signed_in, \
                    test_ok = EXCLUDED.test_ok, checked_at = EXCLUDED.checked_at, \
                    detail = EXCLUDED.detail \
                WHERE ss_computer_ai_status.checked_at < EXCLUDED.checked_at \
                   OR ss_computer_ai_status.checked_at > now() + make_interval(secs => $7)",
        )
        .bind(id)
        .bind(ai.runner)
        .bind(ai.signed_in)
        .bind(ai.test_ok)
        .bind(ai.checked_at)
        .bind(ai.detail)
        // A stored report dated further ahead than the judge tolerates (a Mac clock set ahead) is
        // replaced by whatever arrives next, so it cannot block the correct reports after it.
        .bind(super::connections::ai_account::CLOCK_AHEAD_SECONDS)
        .execute(&mut *tx)
        .await?;
        // Only a newer result replaces the stored one (the WHERE above), so a delayed or replayed
        // older heartbeat cannot put an old passing report over a newer failing one. The exception
        // is a stored result dated ahead of the clock beyond the tolerance, which anything replaces.
        // The first report from a home computer starts the AI account's checks.
        super::connections::ai_account::wake(&mut tx).await?;
    }
    // The computer is back: its offline alert (if one is open) is cleared.
    clear_offline_alert(&mut tx, id).await?;
    let seconds = int_setting(&mut tx, HEARTBEAT_KEY).await?;
    // Laptop takeover (P3-T32): note that this computer is online and hand it its own placements.
    let placements = super::p3::takeover::api::on_heartbeat(&mut tx, id, seconds).await?;
    tx.commit().await?;
    Ok(Json(
        json!({ "heartbeatSeconds": seconds, "placements": placements }),
    ))
}

// ---- list -----------------------------------------------------------------------------------

/// One row of the list statement.
#[derive(Debug, FromRow)]
struct ComputerRow {
    id: Uuid,
    device_pubkey: String,
    name: String,
    platform: String,
    app_version: String,
    builds_folder: String,
    builds_folder_bytes: i64,
    last_heartbeat_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
    online: bool,
    agents: Vec<String>,
    ai_runner: Option<String>,
    ai_signed_in: Option<bool>,
    ai_test_ok: Option<bool>,
    ai_checked_at: Option<DateTime<Utc>>,
    ai_detail: Option<String>,
    /// How many computers exist, whatever the cut (the same on every row).
    total: i64,
    /// Whether any agent has a home computer, whatever the cut (the same on every row).
    have_home: bool,
}

/// What the list statement returned.
struct Listing {
    rows: Vec<ComputerRow>,
    /// More computers exist than `rows` holds.
    truncated: bool,
    agents_have_home: bool,
}

/// The list statement: the first [`LIST_LIMIT`] computers by age, plus this device's own computer
/// when it is older than the cut, with the online flag, AI status and home agents, and the two
/// facts that must not depend on the cut (`total`, `have_home`). `$1` default heartbeat seconds,
/// `$2` agent order, `$3` limit, `$4` this device's key.
pub(super) const LIST_SQL: &str = "WITH hb AS ( \
         SELECT COALESCE( \
             (SELECT (value #>> '{}')::bigint FROM ss_settings \
              WHERE key = 'computers.heartbeat_seconds' ORDER BY version DESC LIMIT 1), \
             $1::bigint) AS seconds \
     ), page AS ( \
         SELECT id FROM ss_computers ORDER BY created_at, id LIMIT $3 \
     ), mine AS ( \
         SELECT id FROM ss_computers WHERE device_pubkey = $4 \
     ), meta AS ( \
         SELECT (SELECT count(*) FROM ss_computers) AS total, \
                EXISTS (SELECT 1 FROM ss_agents WHERE home_computer_id IS NOT NULL) AS have_home \
     ), homes AS ( \
         SELECT home_computer_id AS computer_id, \
                array_agg(slug ORDER BY array_position($2::text[], slug)) AS agents \
         FROM ss_agents WHERE home_computer_id IS NOT NULL GROUP BY home_computer_id \
     ) \
     SELECT c.id, c.device_pubkey, c.name, c.platform, c.app_version, c.builds_folder, \
            c.builds_folder_bytes, c.last_heartbeat_at, c.created_at, \
            (c.last_heartbeat_at > now() - (hb.seconds * 3) * interval '1 second') AS online, \
            COALESCE(h.agents, ARRAY[]::text[]) AS agents, \
            s.runner AS ai_runner, s.signed_in AS ai_signed_in, s.test_ok AS ai_test_ok, \
            s.checked_at AS ai_checked_at, s.detail AS ai_detail, \
            meta.total, meta.have_home \
     FROM ss_computers c \
     CROSS JOIN hb CROSS JOIN meta \
     LEFT JOIN homes h ON h.computer_id = c.id \
     LEFT JOIN ss_computer_ai_status s ON s.computer_id = c.id \
     WHERE c.id IN (SELECT id FROM page UNION SELECT id FROM mine) \
     ORDER BY c.created_at, c.id";

/// Every computer the list shows, in ONE statement.
async fn fetch_computers(pool: &PgPool, this_device: &str) -> Result<Listing, sqlx::Error> {
    let default_seconds = registry::def(HEARTBEAT_KEY)
        .and_then(|d| d.default.as_i64())
        .unwrap_or(30);
    let order: Vec<String> = AGENT_ORDER.iter().map(|s| (*s).to_owned()).collect();
    let rows: Vec<ComputerRow> = sqlx::query_as(LIST_SQL)
        .bind(default_seconds)
        .bind(order)
        .bind(LIST_LIMIT)
        .bind(this_device)
        .fetch_all(pool)
        .await?;
    let total = rows.first().map_or(0, |r| r.total);
    let agents_have_home = rows.first().is_some_and(|r| r.have_home);
    let shown = i64::try_from(rows.len()).unwrap_or(i64::MAX);
    Ok(Listing {
        truncated: total > shown,
        agents_have_home,
        rows,
    })
}

fn computer_view(row: &ComputerRow, this_device: &str) -> Value {
    let ai = match (
        &row.ai_runner,
        row.ai_signed_in,
        row.ai_test_ok,
        row.ai_checked_at,
    ) {
        (Some(runner), Some(signed_in), Some(test_ok), Some(checked_at)) => json!({
            "runner": runner,
            "signedIn": signed_in,
            "testOk": test_ok,
            "checkedAt": rfc3339(checked_at),
            "detail": row.ai_detail,
        }),
        _ => Value::Null,
    };
    json!({
        "id": row.id,
        "name": row.name,
        "platform": row.platform,
        "appVersion": row.app_version,
        "buildsFolder": row.builds_folder,
        "buildsFolderBytes": row.builds_folder_bytes,
        "lastHeartbeatAt": rfc3339(row.last_heartbeat_at),
        "linkedAt": rfc3339(row.created_at),
        "online": row.online,
        "role": if row.agents.is_empty() { "standing_by" } else { "home" },
        "agents": row.agents,
        "ai": ai,
        "thisComputer": row.device_pubkey == this_device,
        // No job queue exists until Phase 2, so nothing is ever waiting.
        "jobsWaiting": 0,
    })
}

async fn list_computers(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let listing = fetch_computers(&pool, &me.device_pubkey).await?;
    let computers: Vec<Value> = listing
        .rows
        .iter()
        .map(|r| computer_view(r, &me.device_pubkey))
        .collect();
    Ok(Json(json!({
        "computers": computers,
        "agentsHaveHome": listing.agents_have_home,
        "truncated": listing.truncated,
    })))
}

/// The caller's own computer: the row linked to the device that signed this request, in the shape
/// the list gives that computer. `404 not_found` when the device has no row yet (the first-run case
/// the desktop gate keys on). No permission beyond being signed in: it is the caller's own device,
/// and the sign-in layer has already refused an unknown, revoked or removed-admin device. Cost: the
/// list statement, which is bounded by [`LIST_LIMIT`] and always includes this device's computer.
async fn this_computer(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    let listing = fetch_computers(&pool, &me.device_pubkey).await?;
    let row = listing
        .rows
        .iter()
        .find(|r| r.device_pubkey == me.device_pubkey)
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(computer_view(row, &me.device_pubkey)))
}

// ---- rename ---------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameBody {
    name: String,
}

async fn rename_computer(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    let id = Uuid::parse_str(&id).map_err(|_| ApiError::not_found())?;
    let body: RenameBody = serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("bad_body", "Send {\"name\": ...}."))?;
    let name = clean_name(&body.name)?;

    let mut tx = pool.begin().await?;
    let before: Option<String> =
        sqlx::query_scalar("SELECT name FROM ss_computers WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let before = before.ok_or_else(ApiError::not_found)?;
    if before != name {
        sqlx::query("UPDATE ss_computers SET name = $2 WHERE id = $1")
            .bind(id)
            .bind(&name)
            .execute(&mut *tx)
            .await?;
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: "computer.renamed",
                target: Target::new("computer", id),
                details: json!({"from": before, "to": name}),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(json!({ "id": id, "name": name })))
}

/// The computer routes. Every one needs a [`CurrentAdmin`] from the sign-in layer.
pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/api/ss/computers", post(link_computer).get(list_computers))
        // The static `this` segment wins over `{id}` (axum prefers it), so it is never read as an id.
        .route("/api/ss/computers/this", get(this_computer))
        .route("/api/ss/computers/{id}", patch(rename_computer))
        .route("/api/ss/computers/{id}/heartbeat", post(heartbeat))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(pool)
}

/// Every (method, path) the computers router serves. A test sends each through the real router and
/// another checks the desktop's calls against this list, so a route cannot be dropped, or called
/// from the desktop, without one of them failing.
#[cfg(test)]
pub(super) const SERVED: &[(&str, &str)] = &[
    ("POST", "/api/ss/computers"),
    ("GET", "/api/ss/computers"),
    ("GET", "/api/ss/computers/this"),
    ("PATCH", "/api/ss/computers/{id}"),
    ("POST", "/api/ss/computers/{id}/heartbeat"),
];

/// The computers list as the route builds it, for tests that count statements.
#[cfg(test)]
pub(super) async fn fetch_for_test(pool: &PgPool, this_device: &str) -> Result<usize, sqlx::Error> {
    Ok(fetch_computers(pool, this_device).await?.rows.len())
}

// ---- the offline check ----------------------------------------------------------------------

/// What one offline check did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OfflineCheck {
    /// Another relay machine held the lock; this one did nothing.
    Skipped,
    /// This machine ran the check.
    Ran {
        /// Alerts newly raised.
        raised: usize,
        /// Alerts cleared.
        cleared: usize,
    },
}

/// Raise an alert for every silent home computer. `$1` the alert kind, `$2` the minutes.
pub(super) const RAISE_SQL: &str = "INSERT INTO ss_alerts (kind, target, detail) \
     SELECT $1, c.id::text, \
            jsonb_build_object('name', c.name, 'lastHeartbeatAt', c.last_heartbeat_at) \
     FROM ss_computers c \
     WHERE c.last_heartbeat_at < now() - $2 * interval '1 minute' \
       AND EXISTS (SELECT 1 FROM ss_agents a WHERE a.home_computer_id = c.id) \
     ON CONFLICT (kind, target) WHERE cleared_at IS NULL DO NOTHING";

/// Clear the open alerts whose computer is no longer silent and home. The alerts come from the
/// open-alert index (`ss_alerts_one_open`, so cleared history is never read), and the computer is
/// found by primary key: the alert's target is turned into a uuid (a `CASE` that keeps anything
/// that is not shaped like one away from the cast), never the computer's id into text. `$1` the
/// alert kind, `$2` the minutes.
pub(super) const CLEAR_SQL: &str = "UPDATE ss_alerts al SET cleared_at = now() \
     WHERE al.kind = $1 AND al.cleared_at IS NULL \
       AND NOT EXISTS ( \
           SELECT 1 FROM ss_computers c \
           WHERE c.id = (CASE WHEN al.target ~ \
                   '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' \
                 THEN al.target::uuid END) \
             AND c.last_heartbeat_at < now() - $2 * interval '1 minute' \
             AND EXISTS (SELECT 1 FROM ss_agents a WHERE a.home_computer_id = c.id))";

/// Raise `computer_offline` for every home computer silent for `computers.offline_alert_minutes`
/// and clear the alerts whose computer is back (or is no longer a home). One transaction, under
/// a transaction-scoped advisory lock: when two relay machines tick together, one of them
/// returns [`OfflineCheck::Skipped`].
pub async fn run_offline_check(pool: &PgPool) -> Result<OfflineCheck, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let locked: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
            .bind("ss:computers:offline-check")
            .fetch_one(&mut *tx)
            .await?;
    if !locked {
        return Ok(OfflineCheck::Skipped);
    }
    let minutes = int_setting(&mut tx, OFFLINE_KEY).await?;

    // Silent home computers: one pass over the computers, each probing the 7 agent rows.
    let raised = sqlx::query(RAISE_SQL)
        .bind(OFFLINE_ALERT)
        .bind(minutes)
        .execute(&mut *tx)
        .await?
        .rows_affected();

    // Open alerts whose computer is no longer silent and home.
    let cleared = sqlx::query(CLEAR_SQL)
        .bind(OFFLINE_ALERT)
        .bind(minutes)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    tx.commit().await?;
    Ok(OfflineCheck::Ran {
        raised: usize::try_from(raised).unwrap_or(usize::MAX),
        cleared: usize::try_from(cleared).unwrap_or(usize::MAX),
    })
}

/// How often each relay machine tries the offline check.
pub const OFFLINE_CHECK_EVERY: Duration = Duration::from_secs(60);

/// One tick of the offline loop: run [`run_offline_check`] and log what it did. `main.rs` runs
/// this under `run_periodic_until_cancelled` with the relay's shutdown token, so the loop stops
/// with the relay. A failed tick is logged and the next one runs a minute later. Task 15's
/// connection checks can call [`run_offline_check`] from their own scheduler; the advisory lock
/// keeps the two from doing the work twice.
pub async fn offline_tick(pool: &PgPool) {
    match run_offline_check(pool).await {
        Ok(OfflineCheck::Ran { raised, .. }) if raised > 0 => {
            tracing::warn!(raised, "a home computer went offline");
        }
        Ok(_) => {}
        Err(error) => {
            tracing::error!(error = %error, "the offline check failed; it runs again next minute");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_versions_and_folders_are_checked() {
        assert_eq!(
            clean_name("  Office Mac mini ").as_deref().ok(),
            Some("Office Mac mini")
        );
        assert!(clean_name("").is_err());
        assert!(clean_name("   ").is_err());
        assert!(clean_name(&"x".repeat(101)).is_err());
        assert!(clean_name("a\nb").is_err());
        assert!(clean_platform("macos").is_ok());
        assert!(clean_platform("windows").is_ok());
        assert!(clean_platform("linux").is_err());
        assert!(clean_version("0.1.0-canary.5+abc").is_ok());
        assert!(clean_version("").is_err());
        assert!(clean_version("1 2").is_err());
        assert!(clean_version(&"1".repeat(65)).is_err());
        assert_eq!(clean_folder("").as_deref().ok(), Some(""));
        assert!(clean_folder("/Users/x/SignalStory/builds").is_ok());
        assert!(clean_folder("a\u{0}b").is_err());
        assert!(clean_folder(&"x".repeat(1025)).is_err());
    }

    #[test]
    fn ai_status_values_are_checked() {
        let ok = |runner: &str, detail: &str, at: &str| {
            clean_ai(AiBody {
                runner: runner.to_owned(),
                signed_in: true,
                test_ok: true,
                checked_at: at.to_owned(),
                detail: detail.to_owned(),
            })
            .is_ok()
        };
        assert!(ok("claude_code", "ok", "2026-12-10T08:00:00Z"));
        assert!(ok("codex", "timeout", "2026-12-10T08:00:00+02:00"));
        assert!(!ok("gpt", "ok", "2026-12-10T08:00:00Z"));
        assert!(!ok("codex", "fine", "2026-12-10T08:00:00Z"));
        assert!(!ok("codex", "ok", "yesterday"));
    }

    /// The Computer board's agent order, read from the board's own fixture. The desktop pins its
    /// copy to the same file (`computer.test.mjs`), so the two cannot drift apart.
    #[test]
    fn the_agent_order_is_the_computer_boards_order() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../../ui-refs/fixtures/admin/Computer.json"
        ))
        .expect("the Computer board fixture is JSON");
        let board: Vec<&str> = fixture["agents"]
            .as_array()
            .expect("the board lists agents")
            .iter()
            .map(|a| a["agent"].as_str().expect("an agent slug"))
            .collect();
        assert_eq!(board, AGENT_ORDER);
        // Every agent the roster seeds is in the order, once.
        let mut seeded: Vec<&str> = super::super::admins::AGENT_SEED
            .iter()
            .map(|(slug, _)| *slug)
            .collect();
        seeded.sort_unstable();
        let mut ordered = AGENT_ORDER.to_vec();
        ordered.sort_unstable();
        assert_eq!(seeded, ordered);
    }
}
