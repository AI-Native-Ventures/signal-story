//! Connections: the 15 outside accounts, their sealed keys and how each one is doing.
//!
//! * `GET /api/ss/connections`: the 15 rows in board order, with the header counts.
//! * `POST /api/ss/connections/{kind}` `{ secret?, config? }`: save a key (trimmed, sealed, only the
//!   last four characters kept in the clear) and run the account's check now.
//! * `POST /api/ss/connections/{kind}/check`: run the check now, unless one ran in the last 60
//!   seconds.
//! * [`scheduler`]: every 60 seconds, on one relay machine at a time, checks the connections that
//!   have not been checked for `connections.check_interval_minutes`.
//!
//! Every route needs [`Permission::ConnectAccountsInviteAdmins`] (the Everything role).
//!
//! # Keys
//!
//! A key is trimmed, sealed with [`crate::whatsapp::secrets::seal`] (AES-256-GCM under
//! `SS_SECRETS_KEK`, bound to the community, the connection and the field through the AAD) and
//! stored as nonce followed by ciphertext. It is opened only to hand it to the account's
//! [`HealthCheck`]. No route returns it, no log line carries it (nothing here logs a request body,
//! a key or a serde error), and an activity line carries only the kind.
//!
//! # Status
//!
//! `not_connected` until a key is saved. Then `checking` until a check passes (`healthy`) or fails
//! `connections.failures_before_attention` times in a row (`needs_attention`: one open `ss_alerts`
//! row and one `connection.needs_attention` line). The first pass after that clears the alert and
//! writes `connection.healthy`.
//!
//! # Cost shape
//!
//! See migration `1007_ss_connections.sql`: the list is a scan of 15 rows plus one grouped count,
//! the due-scan reads the `ss_connections_check_due` partial index, an outcome is one row lock and
//! one update.

pub mod ai_account;
pub mod cloudflare;
pub mod email;
pub mod github;
pub mod kinds;
pub mod logo_dev;
pub mod outscraper;
pub mod payfast;
pub mod probe;
pub mod scheduler;
pub mod whatsapp;

#[cfg(test)]
mod ai_account_postgres_tests;
#[cfg(test)]
mod connect_postgres_tests;
#[cfg(test)]
mod connections_postgres_tests;
#[cfg(test)]
mod whatsapp_link_postgres_tests;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Row};
use uuid::Uuid;
use zeroize::Zeroizing;

use buzz_core::tenant::SS_COMMUNITY_ID;

use super::activity::{self, Actor, Entry, Target};
use super::auth::Permission;
use super::permission::{require, ApiError, CurrentAdmin};
use crate::whatsapp::secrets::{self, SecretField};

pub use kinds::{ConnectionKind, Mode};

/// The permission every connections route asks for.
pub const PERMISSION: Permission = Permission::ConnectAccountsInviteAdmins;

/// A check asked for by hand is skipped when the account was checked this recently.
pub const MANUAL_CHECK_GAP_SECONDS: f64 = 60.0;

/// How long one check may take before it counts as a failure with code `timeout`.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(20);

/// The longest key accepted, in characters.
const MAX_SECRET_CHARS: usize = 2048;
/// The longest config accepted, as JSON text.
const MAX_CONFIG_BYTES: usize = 4096;
/// The longest check detail kept, as JSON text.
const MAX_DETAIL_BYTES: usize = 4096;
/// Failures in a row before an account needs a person, when the setting cannot be read.
const DEFAULT_FAILURES_BEFORE_ATTENTION: i64 = 2;

/// What a check found.
#[derive(Debug, Clone, PartialEq)]
pub enum CheckResult {
    /// The account works. `detail` is shown to admins (for example a balance): never a secret.
    Ok {
        /// What the check learned.
        detail: Value,
    },
    /// The account does not work. `code` is a short machine word such as `token_inactive`
    /// (lower case letters, digits and underscores, at most 64; anything else is stored as
    /// `check_failed`).
    Failed {
        /// Why.
        code: String,
    },
}

/// A way to ask one account whether it still works. One implementation per kind; the adapters
/// (e-mail, PayFast, GitHub, Cloudflare, WhatsApp) register theirs in [`Checks`].
///
/// An implementation must not put the secret in its result, and must not log it.
#[async_trait]
pub trait HealthCheck: Send + Sync {
    /// The kind this checks.
    fn kind(&self) -> ConnectionKind;
    /// Check the account. `secret` is the opened key (`None` for an account with no key) and
    /// `config` the saved non-secret settings.
    async fn check(&self, secret: Option<&str>, config: &Value) -> CheckResult;
}

/// The checks that exist, by kind. A kind with no check is saved and shown but never checked, and
/// stays `checking`.
#[derive(Default)]
pub struct Checks {
    by_kind: HashMap<ConnectionKind, Arc<dyn HealthCheck>>,
}

impl Checks {
    /// No checks.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a check (replacing one already there for its kind).
    pub fn with(mut self, check: Arc<dyn HealthCheck>) -> Self {
        self.by_kind.insert(check.kind(), check);
        self
    }

    /// The check for `kind`, if one is registered.
    pub fn get(&self, kind: ConnectionKind) -> Option<Arc<dyn HealthCheck>> {
        self.by_kind.get(&kind).cloned()
    }

    /// The registered kinds, as stored text.
    pub fn kind_names(&self) -> Vec<String> {
        self.by_kind.keys().map(|k| k.as_str().to_owned()).collect()
    }
}

/// Everything the connections routes and the scheduler share.
pub struct ConnectionsState {
    /// The restricted `ss_app` pool.
    pub pool: PgPool,
    /// `SS_SECRETS_KEK`. `None` means keys cannot be saved or opened (fail closed).
    pub kek: Option<Arc<Zeroizing<[u8; 32]>>>,
    /// The checks that exist.
    pub checks: Arc<Checks>,
    /// How long one check may run.
    pub check_timeout: Duration,
}

impl ConnectionsState {
    /// State with the standard check timeout.
    pub fn new(
        pool: PgPool,
        kek: Option<Arc<Zeroizing<[u8; 32]>>>,
        checks: Arc<Checks>,
    ) -> Arc<Self> {
        Arc::new(Self {
            pool,
            kek,
            checks,
            check_timeout: CHECK_TIMEOUT,
        })
    }
}

impl ConnectionsState {
    /// The deployed wiring: the relay's `ss_app` pool, `SS_SECRETS_KEK` and the production checks.
    /// The routes and the scheduler each call this, so both see the same checks.
    pub fn from_app_state(state: &crate::state::AppState) -> Arc<Self> {
        Self::new(
            state.db.ss_writer_pool().clone(),
            state.config.ss.secrets_kek.clone(),
            Arc::new(production_checks(state)),
        )
    }

    /// A state with only the checks that read nothing but the database (the AI account reads what
    /// the Mac reported), for tests that have a pool but no `AppState`.
    #[cfg(test)]
    pub fn with_database_checks(pool: PgPool, kek: Option<Arc<Zeroizing<[u8; 32]>>>) -> Arc<Self> {
        let checks = database_checks(&pool);
        Self::new(pool, kek, Arc::new(checks))
    }
}

/// The checks that read nothing but the database: the AI account reads what the Mac reported.
fn database_checks(pool: &PgPool) -> Checks {
    Checks::new().with(Arc::new(ai_account::AiAccountCheck::new(pool.clone())))
}

/// The checks the deployed relay runs: one for each account that has an adapter (the AI account,
/// Cloudflare, e-mail, GitHub, Logo.dev, Outscraper, PayFast, WhatsApp). An account with no check
/// here is saved but never checked (the framework reports `no_check_yet` for it).
pub fn production_checks(state: &crate::state::AppState) -> Checks {
    let pool = state.db.ss_writer_pool().clone();
    database_checks(&pool)
        .with(cloudflare::CloudflareCheck::from_env())
        .with(email::EmailSendingCheck::from_pool(
            pool.clone(),
            state.config.ss.mail_from.clone(),
        ))
        .with(github::GithubCheck::from_pool(pool))
        .with(logo_dev::LogoDevCheck::from_env())
        .with(outscraper::OutscraperCheck::from_env())
        .with(payfast::PayfastCheck::from_state(state))
        .with(whatsapp::WhatsappCheck::from_state(state))
}

// ---- keys -------------------------------------------------------------------------------------

/// The id a connection's sealed key is bound to (part of the AAD): the first 16 bytes of
/// SHA-256 of a fixed label and the kind, so it is the same on every machine and every restore.
fn connection_uuid(kind: ConnectionKind) -> Uuid {
    let digest = Sha256::digest(format!("signalstory-connection:{}", kind.as_str()));
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    Uuid::from_bytes(bytes)
}

/// Why a key could not be sealed or opened. Never carries key material.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KeyError {
    /// `SS_SECRETS_KEK` is not set.
    #[error("the secrets key is not set")]
    NoKek,
    /// Sealing or opening failed (wrong key, tampered bytes, another row).
    #[error("the sealed key could not be used")]
    Unusable,
}

/// Seal `plaintext` for `kind`: nonce then ciphertext, and the id of the key that sealed it.
pub fn seal_secret(
    kek: &[u8; 32],
    kind: ConnectionKind,
    plaintext: &str,
) -> Result<(Vec<u8>, String), KeyError> {
    let sealed = secrets::seal(
        kek,
        SS_COMMUNITY_ID,
        connection_uuid(kind),
        SecretField::AccessToken,
        plaintext,
    )
    .map_err(|_| KeyError::Unusable)?;
    let mut stored = Vec::with_capacity(sealed.nonce.len() + sealed.ciphertext.len());
    stored.extend_from_slice(&sealed.nonce);
    stored.extend_from_slice(&sealed.ciphertext);
    Ok((stored, secrets::kek_id(kek)))
}

/// Open what [`seal_secret`] stored.
pub fn open_sealed(
    kek: &[u8; 32],
    kind: ConnectionKind,
    kek_id: &str,
    stored: &[u8],
) -> Result<Zeroizing<String>, KeyError> {
    if stored.len() < 12 {
        return Err(KeyError::Unusable);
    }
    let (nonce, ciphertext) = stored.split_at(12);
    secrets::open(
        kek,
        kek_id,
        SS_COMMUNITY_ID,
        connection_uuid(kind),
        SecretField::AccessToken,
        ciphertext,
        nonce,
    )
    .map_err(|_| KeyError::Unusable)
}

/// The last four characters of a key, or `None` for a key under eight characters (showing four of
/// a short key would show most of it).
fn last4(secret: &str) -> Option<String> {
    let chars: Vec<char> = secret.chars().collect();
    (chars.len() >= 8).then(|| chars[chars.len() - 4..].iter().collect())
}

// ---- saving -----------------------------------------------------------------------------------

/// Why a save was refused.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// The key could not be sealed.
    #[error(transparent)]
    Key(#[from] KeyError),
    /// An account that is reached with a key was saved for the first time without one.
    #[error("this account needs a key")]
    KeyRequired,
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// The activity line could not be recorded.
    #[error("activity log error: {0}")]
    Activity(#[from] activity::ActivityError),
}

/// Save a key and/or config for `kind` and log `connection.connected`, in one transaction, and
/// claim the check that follows it.
///
/// * `secret` must already be trimmed and non-empty. `None` keeps the key already saved, and for
///   an account reached with a key and not yet keyed it is refused ([`SaveError::KeyRequired`]).
/// * `config` `None` keeps the config already saved.
/// * A new key (or the first save of an account that has no key to give) starts the account over:
///   status `checking`, failure count 0, and an open "needs attention" alert is cleared. A save of
///   config only on an account that already has its key leaves status, failures and alert alone.
/// * Every save bumps `settings_version`, so a check that started before it cannot count against
///   what was saved.
/// * The save sets `last_checked_at = now()` in the same update, which makes it the claim: the
///   scheduler (not due for its whole interval) and a manual check (skipped inside
///   [`MANUAL_CHECK_GAP_SECONDS`]) cannot run the check a second time. The caller runs the
///   returned [`Claimed`] with [`run_claimed`].
pub async fn save(
    state: &ConnectionsState,
    admin: Uuid,
    kind: ConnectionKind,
    secret: Option<&str>,
    config: Option<&Value>,
) -> Result<Claimed, SaveError> {
    let sealed = match secret {
        Some(secret) => {
            let kek = state.kek.as_deref().ok_or(KeyError::NoKek)?;
            let (bytes, kek_id) = seal_secret(kek, kind, secret)?;
            Some((bytes, kek_id, last4(secret)))
        }
        None => None,
    };
    let mut tx = state.pool.begin().await?;
    let current = sqlx::query(
        "SELECT status, sealed_secret IS NOT NULL AS has_key FROM ss_connections \
         WHERE kind = $1 FOR UPDATE",
    )
    .bind(kind.as_str())
    .fetch_one(&mut *tx)
    .await?;
    let status: String = current.try_get("status")?;
    let has_key: bool = current.try_get("has_key")?;
    if secret.is_none() && !has_key && kind.mode() == Mode::Key {
        return Err(SaveError::KeyRequired);
    }
    let restart = secret.is_some() || status == "not_connected";
    let (bytes, kek_id, tail) = match sealed {
        Some((b, k, t)) => (Some(b), Some(k), t),
        None => (None, None, None),
    };
    let row = sqlx::query(
        "UPDATE ss_connections SET \
             sealed_secret = COALESCE($2, sealed_secret), \
             kek_id = COALESCE($3, kek_id), \
             secret_last4 = CASE WHEN $2 IS NOT NULL THEN $4 ELSE secret_last4 END, \
             config = COALESCE($5, config), \
             status = CASE WHEN $7 THEN 'checking' ELSE status END, \
             consecutive_failures = CASE WHEN $7 THEN 0 ELSE consecutive_failures END, \
             last_error_code = CASE WHEN $7 THEN NULL ELSE last_error_code END, \
             detail = CASE WHEN $7 THEN NULL ELSE detail END, \
             connected_by = CASE WHEN $7 THEN $6 ELSE connected_by END, \
             last_checked_at = now(), \
             settings_version = settings_version + 1 \
         WHERE kind = $1 \
         RETURNING sealed_secret, kek_id, config, settings_version",
    )
    .bind(kind.as_str())
    .bind(bytes)
    .bind(kek_id)
    .bind(tail)
    .bind(config)
    .bind(admin)
    .bind(restart)
    .fetch_one(&mut *tx)
    .await?;
    if secret.is_some() {
        // A new key is a new start: the alert about the old one is over.
        sqlx::query(
            "UPDATE ss_alerts SET cleared_at = now() \
             WHERE kind = 'connection_needs_attention' AND target = $1 AND cleared_at IS NULL",
        )
        .bind(kind.as_str())
        .execute(&mut *tx)
        .await?;
    }
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(admin),
            action: "connection.connected",
            target: Target::new("connection", kind.as_str()),
            details: json!({"kind": kind.as_str(), "keyChanged": secret.is_some()}),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Claimed {
        kind,
        sealed: row.try_get("sealed_secret")?,
        kek_id: row.try_get("kek_id")?,
        config: row.try_get("config")?,
        version: row.try_get("settings_version")?,
    })
}

// ---- checking ---------------------------------------------------------------------------------

/// A connection whose check this machine has claimed. Holds the sealed key, so `Debug` is written
/// by hand and leaves it out.
pub struct Claimed {
    /// Which connection.
    pub kind: ConnectionKind,
    sealed: Option<Vec<u8>>,
    kek_id: Option<String>,
    config: Value,
    version: i64,
}

impl std::fmt::Debug for Claimed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Claimed")
            .field("kind", &self.kind)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

fn claimed_from(row: &sqlx::postgres::PgRow) -> Result<Option<Claimed>, sqlx::Error> {
    let kind: String = row.try_get("kind")?;
    let Some(kind) = ConnectionKind::parse(&kind) else {
        return Ok(None);
    };
    Ok(Some(Claimed {
        kind,
        sealed: row.try_get("sealed_secret")?,
        kek_id: row.try_get("kek_id")?,
        config: row.try_get("config")?,
        version: row.try_get("settings_version")?,
    }))
}

/// Claim one connection's check: set its last check time to now when it is connected and was last
/// checked at least `min_age_seconds` ago (or never). `None` when it was not claimed. The claim is
/// one statement, so two callers never both get the same check.
pub async fn claim(
    pool: &PgPool,
    kind: ConnectionKind,
    min_age_seconds: f64,
) -> Result<Option<Claimed>, sqlx::Error> {
    let row = sqlx::query(
        "UPDATE ss_connections SET last_checked_at = now() \
         WHERE kind = $1 AND status <> 'not_connected' \
           AND (last_checked_at IS NULL \
                OR last_checked_at <= now() - make_interval(secs => $2)) \
         RETURNING kind, sealed_secret, kek_id, config, settings_version",
    )
    .bind(kind.as_str())
    .bind(min_age_seconds)
    .fetch_optional(pool)
    .await?;
    row.as_ref()
        .map(claimed_from)
        .transpose()
        .map(Option::flatten)
}

/// Claim up to `limit` connections of `kinds` that were last checked more than `interval_minutes`
/// ago (never-checked first). One statement: the due-scan reads the `ss_connections_check_due`
/// index and the claim updates only what it returns.
pub async fn claim_due(
    pool: &PgPool,
    kinds: &[String],
    interval_minutes: i32,
    limit: i64,
) -> Result<Vec<Claimed>, sqlx::Error> {
    let rows = sqlx::query(
        "UPDATE ss_connections c SET last_checked_at = now() \
         FROM (SELECT kind FROM ss_connections \
               WHERE status <> 'not_connected' AND kind = ANY($1) \
                 AND (last_checked_at IS NULL \
                      OR last_checked_at <= now() - make_interval(mins => $2)) \
               ORDER BY last_checked_at NULLS FIRST \
               LIMIT $3 \
               FOR UPDATE SKIP LOCKED) due \
         WHERE c.kind = due.kind \
         RETURNING c.kind, c.sealed_secret, c.kek_id, c.config, c.settings_version",
    )
    .bind(kinds)
    .bind(interval_minutes)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        if let Some(claimed) = claimed_from(row)? {
            out.push(claimed);
        }
    }
    Ok(out)
}

/// A failure code safe to store and show: lower case letters, digits and underscores, 1 to 64.
fn clean_code(code: &str) -> String {
    let ok = !code.is_empty()
        && code.len() <= 64
        && code
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    if ok {
        code.to_owned()
    } else {
        "check_failed".to_owned()
    }
}

fn failed(code: &str) -> CheckResult {
    CheckResult::Failed {
        code: code.to_owned(),
    }
}

/// Run the check for a claimed connection: open the key, call the account's check in its own task
/// (so a panic or a hang is a failure, not a crash) and clean the result. A connection with no
/// registered check is not run: `None`.
async fn execute(state: &ConnectionsState, claimed: &Claimed) -> Option<CheckResult> {
    let checker = state.checks.get(claimed.kind)?;
    let secret = match (&claimed.sealed, &claimed.kek_id) {
        (Some(stored), Some(kek_id)) => match state.kek.as_deref() {
            None => return Some(failed("secrets_key_missing")),
            Some(kek) => match open_sealed(kek, claimed.kind, kek_id, stored) {
                Ok(secret) => Some(secret),
                Err(_) => return Some(failed("secret_unreadable")),
            },
        },
        _ => None,
    };
    let config = claimed.config.clone();
    // The check runs under the claim's `settings_version`: a connect proof it starts or settles is
    // fenced by it (see `probe::CLAIMED_VERSION`).
    let version = claimed.version;
    let mut task = tokio::spawn(probe::CLAIMED_VERSION.scope(version, async move {
        checker
            .check(secret.as_ref().map(|s| s.as_str()), &config)
            .await
    }));
    let result = match tokio::time::timeout(state.check_timeout, &mut task).await {
        Ok(Ok(result)) => result,
        Ok(Err(_)) => failed("check_crashed"),
        Err(_) => {
            task.abort();
            failed("timeout")
        }
    };
    Some(match result {
        CheckResult::Failed { code } => CheckResult::Failed {
            code: clean_code(&code),
        },
        CheckResult::Ok { detail } if detail.to_string().len() > MAX_DETAIL_BYTES => {
            CheckResult::Ok { detail: json!({}) }
        }
        ok => ok,
    })
}

/// The failure threshold in force.
async fn failure_threshold(pool: &PgPool) -> i64 {
    match super::settings::get(pool, "connections.failures_before_attention").await {
        Ok(value) => value
            .as_i64()
            .unwrap_or(DEFAULT_FAILURES_BEFORE_ATTENTION)
            .clamp(1, 10),
        Err(e) => {
            tracing::warn!(error = %e, "could not read connections.failures_before_attention");
            DEFAULT_FAILURES_BEFORE_ATTENTION
        }
    }
}

/// What recording an outcome did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    /// The key or config was saved again while the check ran, so the outcome is for an old key and
    /// was thrown away.
    Discarded,
    /// The outcome was stored.
    Applied {
        /// The status after it.
        status: String,
        /// The connection just went from not healthy to `needs_attention`.
        raised_alert: bool,
        /// The connection just recovered: its alert was cleared.
        recovered: bool,
    },
}

/// Store one check's outcome: the failure count, the status, and on a change of state the alert
/// and the activity line, in one transaction under the row's lock.
pub async fn record_outcome(
    state: &ConnectionsState,
    claimed: &Claimed,
    result: &CheckResult,
) -> Result<Recorded, SaveError> {
    let threshold = failure_threshold(&state.pool).await;
    let kind = claimed.kind.as_str();
    let mut tx = state.pool.begin().await?;
    let row = sqlx::query(
        "SELECT status, consecutive_failures, settings_version FROM ss_connections \
         WHERE kind = $1 FOR UPDATE",
    )
    .bind(kind)
    .fetch_one(&mut *tx)
    .await?;
    let status: String = row.try_get("status")?;
    let failures: i32 = row.try_get("consecutive_failures")?;
    let version: i64 = row.try_get("settings_version")?;
    if version != claimed.version || status == "not_connected" {
        return Ok(Recorded::Discarded);
    }
    let recorded = match result {
        CheckResult::Ok { detail } => {
            sqlx::query(
                "UPDATE ss_connections SET status = 'healthy', consecutive_failures = 0, \
                     last_error_code = NULL, detail = $2, last_checked_at = now(), \
                     last_ok_at = now() WHERE kind = $1",
            )
            .bind(kind)
            .bind(detail)
            .execute(&mut *tx)
            .await?;
            let cleared = sqlx::query(
                "UPDATE ss_alerts SET cleared_at = now() \
                 WHERE kind = 'connection_needs_attention' AND target = $1 AND cleared_at IS NULL",
            )
            .bind(kind)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            let recovered = cleared > 0 || status == "needs_attention";
            if recovered {
                activity::record(
                    &mut tx,
                    Entry {
                        actor: Actor::system(),
                        action: "connection.healthy",
                        target: Target::new("connection", kind),
                        details: json!({"kind": kind}),
                    },
                )
                .await?;
            }
            Recorded::Applied {
                status: "healthy".to_owned(),
                raised_alert: false,
                recovered,
            }
        }
        CheckResult::Failed { code } => {
            let failures = i64::from(failures).saturating_add(1).min(1_000_000);
            let needs = failures >= threshold;
            let new_status = if needs { "needs_attention" } else { "checking" };
            sqlx::query(
                "UPDATE ss_connections SET status = $2, consecutive_failures = $3, \
                     last_error_code = $4, last_checked_at = now() WHERE kind = $1",
            )
            .bind(kind)
            .bind(new_status)
            .bind(failures as i32)
            .bind(code)
            .execute(&mut *tx)
            .await?;
            let mut raised = false;
            if needs && status != "needs_attention" {
                let inserted = sqlx::query(
                    "INSERT INTO ss_alerts (kind, target, detail) \
                     VALUES ('connection_needs_attention', $1, $2) ON CONFLICT DO NOTHING",
                )
                .bind(kind)
                .bind(json!({"code": code, "failures": failures}))
                .execute(&mut *tx)
                .await?
                .rows_affected();
                raised = inserted > 0;
                activity::record(
                    &mut tx,
                    Entry {
                        actor: Actor::system(),
                        action: "connection.needs_attention",
                        target: Target::new("connection", kind),
                        details: json!({"kind": kind, "code": code, "failures": failures}),
                    },
                )
                .await?;
            }
            Recorded::Applied {
                status: new_status.to_owned(),
                raised_alert: raised,
                recovered: false,
            }
        }
    };
    tx.commit().await?;
    Ok(recorded)
}

/// Run a claimed connection's check and store the outcome. `None` when the kind has no check
/// registered (nothing ran and nothing was stored).
pub async fn run_claimed(
    state: &ConnectionsState,
    claimed: &Claimed,
) -> Result<Option<(CheckResult, Recorded)>, SaveError> {
    let Some(result) = execute(state, claimed).await else {
        return Ok(None);
    };
    let recorded = record_outcome(state, claimed, &result).await?;
    match &result {
        CheckResult::Ok { .. } => {
            tracing::info!(kind = claimed.kind.as_str(), ok = true, "connection check");
        }
        CheckResult::Failed { code } => {
            tracing::warn!(
                kind = claimed.kind.as_str(),
                ok = false,
                code = code.as_str(),
                "connection check"
            );
        }
    }
    Ok(Some((result, recorded)))
}

// ---- reading ----------------------------------------------------------------------------------

fn rfc3339(at: chrono::DateTime<chrono::Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn row_json(row: &sqlx::postgres::PgRow, kind: ConnectionKind) -> Result<Value, sqlx::Error> {
    let status: String = row.try_get("status")?;
    let last4: Option<String> = row.try_get("secret_last4")?;
    let detail: Option<Value> = row.try_get("detail")?;
    let checked: Option<chrono::DateTime<chrono::Utc>> = row.try_get("last_checked_at")?;
    let ok: Option<chrono::DateTime<chrono::Utc>> = row.try_get("last_ok_at")?;
    let error: Option<String> = row.try_get("last_error_code")?;
    Ok(json!({
        "kind": kind.as_str(),
        "group": kind.group(),
        "mode": kind.mode().as_str(),
        "status": status,
        "secretLast4": last4,
        "lastCheckedAt": checked.map(rfc3339),
        "lastOkAt": ok.map(rfc3339),
        "lastErrorCode": error,
        "detail": detail,
    }))
}

/// The list the screen shows: 15 rows in board order and the header counts, read in one
/// read-only snapshot so the counts always agree with the rows.
pub async fn list(pool: &PgPool) -> Result<Value, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    let rows = sqlx::query(
        "SELECT kind, status, secret_last4, detail, last_checked_at, last_ok_at, last_error_code \
         FROM ss_connections",
    )
    .fetch_all(&mut *tx)
    .await?;
    let counts = sqlx::query("SELECT status, count(*) AS n FROM ss_connections GROUP BY status")
        .fetch_all(&mut *tx)
        .await?;
    tx.commit().await?;

    let mut items = Vec::with_capacity(rows.len());
    for row in &rows {
        let kind: String = row.try_get("kind")?;
        if let Some(kind) = ConnectionKind::parse(&kind) {
            items.push((kind, row_json(row, kind)?));
        }
    }
    items.sort_by_key(|(kind, _)| kind.position());
    let mut connected = 0_i64;
    let mut need_you = 0_i64;
    for row in &counts {
        let status: String = row.try_get("status")?;
        let n: i64 = row.try_get("n")?;
        match status.as_str() {
            "healthy" | "checking" => connected += n,
            "needs_attention" => need_you += n,
            _ => {}
        }
    }
    Ok(json!({
        "connected": connected,
        "needYou": need_you,
        "total": ConnectionKind::ALL.len(),
        "rows": items.into_iter().map(|(_, v)| v).collect::<Vec<_>>(),
    }))
}

async fn one(pool: &PgPool, kind: ConnectionKind) -> Result<Value, sqlx::Error> {
    let row = sqlx::query(
        "SELECT kind, status, secret_last4, detail, last_checked_at, last_ok_at, last_error_code \
         FROM ss_connections WHERE kind = $1",
    )
    .bind(kind.as_str())
    .fetch_one(pool)
    .await?;
    row_json(&row, kind)
}

// ---- HTTP -------------------------------------------------------------------------------------

fn unknown_kind() -> ApiError {
    ApiError {
        status: StatusCode::NOT_FOUND,
        code: "unknown_connection",
        message: "There is no connection with that name.",
    }
}

fn parse_kind(text: &str) -> Result<ConnectionKind, ApiError> {
    ConnectionKind::parse(text).ok_or_else(unknown_kind)
}

fn db_error(e: impl std::fmt::Display) -> ApiError {
    tracing::error!(error = %e, "signal story connections error");
    ApiError::internal()
}

/// The AI account is measured on the Mac (see [`ai_account`]): there is nothing to paste.
fn ai_account_has_no_key() -> ApiError {
    ApiError {
        status: StatusCode::CONFLICT,
        code: "checked_on_the_mac",
        message: "The AI account is checked on the Mac. Sign in to Claude Code or Codex there.",
    }
}

fn save_error(e: SaveError) -> ApiError {
    match e {
        SaveError::Key(KeyError::NoKek) => ApiError {
            status: StatusCode::SERVICE_UNAVAILABLE,
            code: "secrets_key_missing",
            message: "Keys cannot be saved until the server has its secrets key.",
        },
        SaveError::KeyRequired => ApiError {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: "key_required",
            message: "This account needs its key. Paste the key to connect it.",
        },
        other => db_error(other),
    }
}

fn check_json(result: &CheckResult) -> Value {
    match result {
        CheckResult::Ok { .. } => json!({"ok": true}),
        CheckResult::Failed { code } => json!({"ok": false, "code": code}),
    }
}

async fn list_route(
    State(state): State<Arc<ConnectionsState>>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    require(&me, PERMISSION)?;
    Ok(Json(list(&state.pool).await.map_err(db_error)?))
}

#[derive(Deserialize)]
struct SaveBody {
    #[serde(default)]
    secret: Option<String>,
    #[serde(default)]
    config: Option<Value>,
}

/// WhatsApp Business has no key here (Colony holds the tokens): it is connected by saving
/// `config.connection_id`, the id of one of Colony's WhatsApp connections in this company. Refuse a
/// key, a config without an id, and an id Colony does not know, so the row can never point at nothing.
async fn check_whatsapp_link(
    pool: &PgPool,
    has_secret: bool,
    config: Option<&Value>,
) -> Result<(), ApiError> {
    if has_secret {
        return Err(ApiError::bad_request(
            "secret_not_used",
            "This account has no key here. WhatsApp keeps its keys with Meta and Colony.",
        ));
    }
    let id = match config {
        Some(config) => config
            .get("connection_id")
            .and_then(Value::as_str)
            .map(str::to_owned),
        None => sqlx::query_scalar::<_, Option<String>>(
            "SELECT config ->> 'connection_id' FROM ss_connections WHERE kind = $1",
        )
        .bind(ConnectionKind::WhatsappBusiness.as_str())
        .fetch_one(pool)
        .await
        .map_err(db_error)?,
    };
    let Some(id) = id.and_then(|text| Uuid::parse_str(&text).ok()) else {
        return Err(ApiError::bad_request(
            "connection_required",
            "Pick one of the WhatsApp numbers to connect.",
        ));
    };
    let known: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM whatsapp_connections WHERE community_id = $1 AND id = $2)",
    )
    .bind(SS_COMMUNITY_ID)
    .bind(id)
    .fetch_one(pool)
    .await
    .map_err(db_error)?;
    if !known {
        return Err(ApiError {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: "connection_not_found",
            message: "That WhatsApp number is not connected yet.",
        });
    }
    Ok(())
}

async fn save_route(
    State(state): State<Arc<ConnectionsState>>,
    me: CurrentAdmin,
    Path(kind): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    // Who you are, then what you may touch, only then what you sent.
    require(&me, PERMISSION)?;
    let kind = parse_kind(&kind)?;
    if kind == ConnectionKind::AiAccount {
        return Err(ai_account_has_no_key());
    }
    // The parse error is not shown or logged: serde's messages can quote the value.
    let body: SaveBody = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request(
            "bad_body",
            "Send {\"secret\": \"...\", \"config\": {...}} as JSON.",
        )
    })?;
    let secret = match body.secret {
        None => None,
        Some(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Err(ApiError::bad_request(
                    "secret_empty",
                    "The key is empty. Paste it again.",
                ));
            }
            if trimmed.chars().count() > MAX_SECRET_CHARS {
                return Err(ApiError::bad_request(
                    "secret_too_long",
                    "That key is too long to be a key.",
                ));
            }
            if trimmed.chars().any(char::is_control) {
                return Err(ApiError::bad_request(
                    "secret_bad_characters",
                    "The key has a line break or a hidden character in it. Paste it again.",
                ));
            }
            Some(trimmed.to_owned())
        }
    };
    // No config in the body keeps the config already saved.
    let config = body.config;
    if let Some(config) = &config {
        if !config.is_object() || config.to_string().len() > MAX_CONFIG_BYTES {
            return Err(ApiError::bad_request(
                "bad_config",
                "The settings must be a small JSON object.",
            ));
        }
    }
    if kind == ConnectionKind::WhatsappBusiness {
        check_whatsapp_link(&state.pool, secret.is_some(), config.as_ref()).await?;
    }
    let secret = secret.map(Zeroizing::new);
    let claimed = save(
        &state,
        me.id,
        kind,
        secret.as_ref().map(|s| s.as_str()),
        config.as_ref(),
    )
    .await
    .map_err(save_error)?;
    drop(secret);

    // The save is the claim, so this is the only check of what was just saved. Run it straight
    // away: the person is looking at the screen. The key is stored by now, so a failure here is
    // told in the answer, not turned into an error; the account is checked again on its next turn.
    let check = match run_claimed(&state, &claimed).await {
        Ok(outcome) => outcome.map(|(result, _)| check_json(&result)),
        Err(e) => {
            tracing::error!(error = %e, kind = kind.as_str(), "the check after a save could not be recorded");
            Some(json!({"ok": false, "code": "check_not_recorded"}))
        }
    };
    let mut row = one(&state.pool, kind).await.map_err(db_error)?;
    if let (Some(map), Some(check)) = (row.as_object_mut(), check) {
        map.insert("check".to_owned(), check);
    }
    Ok(Json(row))
}

async fn check_route(
    State(state): State<Arc<ConnectionsState>>,
    me: CurrentAdmin,
    Path(kind): Path<String>,
) -> Result<Json<Value>, ApiError> {
    require(&me, PERMISSION)?;
    let kind = parse_kind(&kind)?;
    if state.checks.get(kind).is_none() {
        return Err(ApiError {
            status: StatusCode::CONFLICT,
            code: "no_check_yet",
            message: "This account has no check yet.",
        });
    }
    let Some(claimed) = claim(&state.pool, kind, MANUAL_CHECK_GAP_SECONDS)
        .await
        .map_err(db_error)?
    else {
        let row = one(&state.pool, kind).await.map_err(db_error)?;
        if row["status"] == "not_connected" {
            return Err(ApiError {
                status: StatusCode::CONFLICT,
                code: "not_connected",
                message: "Connect this account first.",
            });
        }
        let mut row = row;
        if let Some(map) = row.as_object_mut() {
            map.insert("skipped".to_owned(), json!(true));
            map.insert("reason".to_owned(), json!("checked_recently"));
        }
        return Ok(Json(row));
    };
    let outcome = run_claimed(&state, &claimed).await.map_err(save_error)?;
    let mut row = one(&state.pool, kind).await.map_err(db_error)?;
    if let Some(map) = row.as_object_mut() {
        map.insert("skipped".to_owned(), json!(false));
        if let Some((result, _)) = &outcome {
            map.insert("check".to_owned(), check_json(result));
        }
    }
    Ok(Json(row))
}

/// The connections routes. Put them behind the sign-in layer.
pub fn router(state: Arc<ConnectionsState>) -> Router {
    Router::new()
        .route("/api/ss/connections", get(list_route))
        .route("/api/ss/connections/{kind}", post(save_route))
        .route("/api/ss/connections/{kind}/check", post(check_route))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEK: [u8; 32] = [0x33; 32];

    #[test]
    fn a_sealed_key_opens_only_for_its_own_kind_and_key() {
        let (stored, kek_id) =
            seal_secret(&KEK, ConnectionKind::Cloudflare, "cf_secret_value").unwrap();
        assert!(!stored
            .windows(b"cf_secret_value".len())
            .any(|w| w == b"cf_secret_value"));
        let open = |kek: &[u8; 32], kind, id: &str| open_sealed(kek, kind, id, &stored);
        assert_eq!(
            open(&KEK, ConnectionKind::Cloudflare, &kek_id)
                .unwrap()
                .as_str(),
            "cf_secret_value"
        );
        assert!(open(&KEK, ConnectionKind::Github, &kek_id).is_err());
        assert!(open(&[0x44; 32], ConnectionKind::Cloudflare, &kek_id).is_err());
        assert!(open_sealed(&KEK, ConnectionKind::Cloudflare, &kek_id, &stored[..5]).is_err());
        let mut tampered = stored.clone();
        tampered[20] ^= 1;
        assert!(open_sealed(&KEK, ConnectionKind::Cloudflare, &kek_id, &tampered).is_err());
    }

    #[test]
    fn last_four_is_shown_only_for_keys_of_eight_or_more_characters() {
        assert_eq!(last4("cf_abcdefghijklmnop1234").as_deref(), Some("1234"));
        assert_eq!(last4("12345678").as_deref(), Some("5678"));
        assert_eq!(last4("1234567"), None);
        assert_eq!(last4(""), None);
        // Characters, not bytes.
        assert_eq!(last4("clef-secrète-éééé").as_deref(), Some("éééé"));
    }

    /// Guard: `Debug` for a claimed check leaves out the sealed key and the key id.
    #[test]
    fn a_claimed_check_never_prints_the_sealed_key() {
        let claimed = Claimed {
            kind: ConnectionKind::Github,
            sealed: Some(vec![0xAB; 40]),
            kek_id: Some("kek-id-0123456789".to_owned()),
            config: json!({"org": "example-org"}),
            version: 3,
        };
        let shown = format!("{claimed:?} {claimed:#?}");
        assert!(shown.contains("Github"), "{shown}");
        assert!(!shown.contains("171"), "{shown}");
        assert!(!shown.to_lowercase().contains("ab, ab"), "{shown}");
        assert!(!shown.contains("kek-id-0123456789"), "{shown}");
        assert!(!shown.contains("sealed"), "{shown}");
    }

    #[test]
    fn failure_codes_are_cleaned_before_they_are_stored() {
        assert_eq!(clean_code("token_inactive"), "token_inactive");
        assert_eq!(clean_code("Bearer abc123"), "check_failed");
        assert_eq!(clean_code(""), "check_failed");
        assert_eq!(clean_code(&"a".repeat(65)), "check_failed");
        assert_eq!(clean_code(&"a".repeat(64)), "a".repeat(64));
    }
}
