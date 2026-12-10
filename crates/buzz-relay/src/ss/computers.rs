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
//! * `GET /api/ss/computers`: every computer with `online`, its agents and its role (`home` or
//!   `standing_by`), from one statement.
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
//! Cost shapes (computers: tens of rows at most; agents: 7 rows):
//! * list: ONE statement. Computers x primary key probe of `ss_computer_ai_status` x one grouped
//!   pass over 7 agent rows, plus one `ss_settings` primary key probe for the cadence.
//! * heartbeat: one primary key UPDATE, one primary key upsert (only when `ai` is sent), one
//!   partial-index UPDATE on `ss_alerts`, one primary key probe on `ss_settings`.
//! * link and rename: one probe or upsert plus the activity line.
//! * offline check: one pass over `ss_computers` with a probe of the 7 agent rows per computer
//!   (tens x 7), one insert guarded by the partial unique index, one update over the open alerts.

use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::routing::{patch, post};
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

/// Most computers one list returns. A bound, not a page: Signal Story has a few computers.
const LIST_LIMIT: i64 = 200;

/// The agents in board order. Lists and views sort by this, never alphabetically.
pub(super) const AGENT_ORDER: [&str; 7] = [
    "scout",
    "messenger",
    "designer",
    "support",
    "success",
    "publisher",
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

/// The builds folder: empty (not chosen yet) or a path of at most 1024 characters with no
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
    let found: Option<Uuid> = sqlx::query_scalar(
        "UPDATE ss_computers \
         SET app_version = $3, builds_folder = $4, builds_folder_bytes = $5, \
             last_heartbeat_at = now() \
         WHERE id = $1 AND device_pubkey = $2 \
         RETURNING id",
    )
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
        sqlx::query(
            "INSERT INTO ss_computer_ai_status \
                 (computer_id, runner, signed_in, test_ok, checked_at, detail) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             ON CONFLICT (computer_id) DO UPDATE \
                SET runner = EXCLUDED.runner, signed_in = EXCLUDED.signed_in, \
                    test_ok = EXCLUDED.test_ok, checked_at = EXCLUDED.checked_at, \
                    detail = EXCLUDED.detail",
        )
        .bind(id)
        .bind(ai.runner)
        .bind(ai.signed_in)
        .bind(ai.test_ok)
        .bind(ai.checked_at)
        .bind(ai.detail)
        .execute(&mut *tx)
        .await?;
    }
    // The computer is back: its offline alert (if one is open) is cleared.
    sqlx::query(
        "UPDATE ss_alerts SET cleared_at = now() \
         WHERE kind = $1 AND target = $2 AND cleared_at IS NULL",
    )
    .bind(OFFLINE_ALERT)
    .bind(id.to_string())
    .execute(&mut *tx)
    .await?;
    let seconds = int_setting(&mut tx, HEARTBEAT_KEY).await?;
    tx.commit().await?;
    Ok(Json(json!({ "heartbeatSeconds": seconds })))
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
}

/// Every computer with its online flag, AI status and home agents, in ONE statement.
async fn fetch_computers(pool: &PgPool) -> Result<Vec<ComputerRow>, sqlx::Error> {
    let default_seconds = registry::def(HEARTBEAT_KEY)
        .and_then(|d| d.default.as_i64())
        .unwrap_or(30);
    let order: Vec<String> = AGENT_ORDER.iter().map(|s| (*s).to_owned()).collect();
    sqlx::query_as(
        "WITH hb AS ( \
             SELECT COALESCE( \
                 (SELECT (value #>> '{}')::bigint FROM ss_settings \
                  WHERE key = 'computers.heartbeat_seconds' ORDER BY version DESC LIMIT 1), \
                 $1::bigint) AS seconds \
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
                s.checked_at AS ai_checked_at, s.detail AS ai_detail \
         FROM ss_computers c \
         CROSS JOIN hb \
         LEFT JOIN homes h ON h.computer_id = c.id \
         LEFT JOIN ss_computer_ai_status s ON s.computer_id = c.id \
         ORDER BY c.created_at, c.id \
         LIMIT $3",
    )
    .bind(default_seconds)
    .bind(order)
    .bind(LIST_LIMIT)
    .fetch_all(pool)
    .await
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
    let rows = fetch_computers(&pool).await?;
    let have_home = rows.iter().any(|r| !r.agents.is_empty());
    let computers: Vec<Value> = rows
        .iter()
        .map(|r| computer_view(r, &me.device_pubkey))
        .collect();
    Ok(Json(json!({
        "computers": computers,
        "agentsHaveHome": have_home,
    })))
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
        .route("/api/ss/computers/{id}", patch(rename_computer))
        .route("/api/ss/computers/{id}/heartbeat", post(heartbeat))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(pool)
}

/// The computers list as the route builds it, for tests that count statements.
#[cfg(test)]
pub(super) async fn fetch_for_test(pool: &PgPool) -> Result<usize, sqlx::Error> {
    Ok(fetch_computers(pool).await?.len())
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
    let raised = sqlx::query(
        "INSERT INTO ss_alerts (kind, target, detail) \
         SELECT $1, c.id::text, \
                jsonb_build_object('name', c.name, 'lastHeartbeatAt', c.last_heartbeat_at) \
         FROM ss_computers c \
         WHERE c.last_heartbeat_at < now() - $2 * interval '1 minute' \
           AND EXISTS (SELECT 1 FROM ss_agents a WHERE a.home_computer_id = c.id) \
         ON CONFLICT (kind, target) WHERE cleared_at IS NULL DO NOTHING",
    )
    .bind(OFFLINE_ALERT)
    .bind(minutes)
    .execute(&mut *tx)
    .await?
    .rows_affected();

    // Open alerts whose computer is no longer silent and home.
    let cleared = sqlx::query(
        "UPDATE ss_alerts al SET cleared_at = now() \
         WHERE al.kind = $1 AND al.cleared_at IS NULL \
           AND NOT EXISTS ( \
               SELECT 1 FROM ss_computers c \
               WHERE c.id::text = al.target \
                 AND c.last_heartbeat_at < now() - $2 * interval '1 minute' \
                 AND EXISTS (SELECT 1 FROM ss_agents a WHERE a.home_computer_id = c.id))",
    )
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
const OFFLINE_CHECK_EVERY: Duration = Duration::from_secs(60);

/// Run [`run_offline_check`] every minute for the life of the relay. Task 15's 15-minute checks
/// can call [`run_offline_check`] from their own loop instead; the advisory lock keeps the two
/// from doing the work twice.
pub async fn run_offline_loop(pool: PgPool) {
    let mut ticker = tokio::time::interval(OFFLINE_CHECK_EVERY);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticker.tick().await;
        match run_offline_check(&pool).await {
            Ok(OfflineCheck::Ran { raised, .. }) if raised > 0 => {
                tracing::warn!(raised, "a home computer went offline");
            }
            Ok(_) => {}
            Err(error) => {
                tracing::error!(error = %error, "the offline check failed; it runs again next minute");
            }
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

    #[test]
    fn the_agent_order_is_the_board_order() {
        assert_eq!(AGENT_ORDER.len(), 7);
        let seed: Vec<&str> = super::super::admins::AGENT_SEED
            .iter()
            .map(|(s, _)| *s)
            .collect();
        assert_eq!(seed, AGENT_ORDER);
    }
}
