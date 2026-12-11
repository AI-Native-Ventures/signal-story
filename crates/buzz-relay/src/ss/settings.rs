//! Typed, versioned settings: read, change (with an activity line) and the HTTP routes.
//!
//! The registry of keys, kinds, ranges and defaults is `buzz_core::ss::settings`; the table is
//! `ss_settings` (append-only, one row per version). A change validates the value, takes a
//! per-key lock, appends the next version and writes the `setting.changed` activity line, all in
//! one transaction.
//!
//! Cost shape (see `buzz_db::ss_settings`): a read is one primary key lookup returning one row.
//! A change is a lock, one lookup, one insert and one activity insert: four statements on a
//! table that only ever holds a few hundred rows.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get as get_route;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{Acquire, PgPool, Postgres};

use buzz_core::ss::settings::{self as registry, SettingDef, ValueError};

use super::activity::{self, ActivityError, Actor, Entry, Target};
use super::auth::{MaybeSession, Permission};
use super::permission::ApiError;

/// Why a setting could not be read or changed.
#[derive(Debug, thiserror::Error)]
pub enum SettingError {
    /// No setting has this key.
    #[error("no setting named {0}")]
    UnknownKey(String),
    /// The value is not the kind of thing this setting holds.
    #[error("{key} must be {expected}")]
    TypeMismatch {
        /// The setting's key.
        key: String,
        /// What it holds, in plain words.
        expected: &'static str,
    },
    /// The value is the right kind but outside the allowed range.
    #[error("{key} must be between {min} and {max}")]
    OutOfRange {
        /// The setting's key.
        key: String,
        /// Smallest allowed value.
        min: i64,
        /// Largest allowed value.
        max: i64,
    },
    /// The caller said which version it was changing, and the setting has moved on since.
    /// Nothing was stored.
    #[error("{key} is at version {current_version}, not the version you were changing")]
    Stale {
        /// The setting's key.
        key: String,
        /// The version now in force.
        current_version: i32,
        /// The value now in force.
        current_value: Value,
    },
    /// The value is the right kind and in range but a rule of its own refuses it (for example a
    /// stand-in who cannot approve). Nothing was stored.
    #[error("{code}: {message}")]
    Rejected {
        /// Short machine code, answered as the `error` of a 422.
        code: &'static str,
        /// Plain words for the person.
        message: &'static str,
    },
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// The activity line could not be recorded, so the change was not made.
    #[error("activity log error: {0}")]
    Activity(#[from] ActivityError),
}

fn find(key: &str) -> Result<&'static SettingDef, SettingError> {
    registry::def(key).ok_or_else(|| SettingError::UnknownKey(key.to_owned()))
}

fn check(def: &SettingDef, value: &Value) -> Result<(), SettingError> {
    def.validate(value).map_err(|e| match e {
        ValueError::TypeMismatch { expected } => SettingError::TypeMismatch {
            key: def.key.to_owned(),
            expected,
        },
        ValueError::OutOfRange { min, max } => SettingError::OutOfRange {
            key: def.key.to_owned(),
            min,
            max,
        },
    })
}

/// The value in force and its version, read on a connection the caller holds. A key with no stored
/// row reports its default as version 1. The one body of [`get_versioned`] and [`get_conn`].
async fn read_in_force(
    conn: &mut sqlx::PgConnection,
    key: &str,
) -> Result<(i32, Value), SettingError> {
    let def = find(key)?;
    Ok(buzz_db::ss_settings::latest(conn, key)
        .await?
        .unwrap_or_else(|| (1, def.default.clone())))
}

/// The value in force and its version. A key with no stored row reports its default as version 1.
pub async fn get_versioned<'c, A>(db: A, key: &str) -> Result<(i32, Value), SettingError>
where
    A: Acquire<'c, Database = Postgres>,
{
    let mut conn = db.acquire().await?;
    read_in_force(&mut conn, key).await
}

/// The value in force for `key`.
pub async fn get<'c, A>(db: A, key: &str) -> Result<Value, SettingError>
where
    A: Acquire<'c, Database = Postgres>,
{
    Ok(get_versioned(db, key).await?.1)
}

/// [`get`] on a connection or transaction the caller holds. A concrete signature: a route handler
/// that called the generic [`get`] with `&mut *tx` would not satisfy axum's `Handler` bound (its
/// future is not provably `Send` for every lifetime), and this one does.
pub async fn get_conn(conn: &mut sqlx::PgConnection, key: &str) -> Result<Value, SettingError> {
    Ok(read_in_force(conn, key).await?.1)
}

/// What a change did.
#[derive(Debug, Clone, PartialEq)]
pub struct Changed {
    /// The version now in force (the same one when nothing changed).
    pub version: i32,
    /// The value that was in force when the change took the key's lock: the real "from".
    pub from: Value,
    /// `false` when the key already held the new value and nothing was written.
    pub applied: bool,
}

/// Change a setting on a connection or transaction the caller holds (the change joins it and the
/// caller commits), writing nothing when the key already holds `value`. The value it replaced is
/// read after the key's lock is taken, so two callers at once cannot log a stale "from". Concrete
/// for the same reason as [`get_conn`].
pub async fn change_conn(
    conn: &mut sqlx::PgConnection,
    key: &str,
    value: Value,
    actor: Actor,
) -> Result<Changed, SettingError> {
    let mut tx = sqlx::Connection::begin(conn).await?;
    let changed = set_checked_tx(&mut tx, key, value, actor, None, true).await?;
    tx.commit().await?;
    Ok(changed)
}

/// Change a setting and log it. Returns the new version.
///
/// `db` may be a pool (a transaction is opened and committed here) or a transaction or
/// connection the caller already holds (the change joins it, and the caller commits). The
/// setting row and the `setting.changed` activity line always commit or roll back together.
pub async fn set_in_tx<'c, A>(
    db: A,
    key: &str,
    value: Value,
    actor: Actor,
) -> Result<i32, SettingError>
where
    A: Acquire<'c, Database = Postgres>,
{
    set_checked(db, key, value, actor, None).await
}

/// [`set_in_tx`] with an optional compare-and-set: when `expected_version` is given and is not the
/// version in force once this change holds the key's lock, nothing is stored and the result is
/// [`SettingError::Stale`] with the version and value now in force. Two admins who both loaded
/// version 3 therefore cannot both succeed: the second one is told, instead of silently
/// overwriting the first. A key with no stored row is at version 1 (its default).
pub async fn set_checked<'c, A>(
    db: A,
    key: &str,
    value: Value,
    actor: Actor,
    expected_version: Option<i32>,
) -> Result<i32, SettingError>
where
    A: Acquire<'c, Database = Postgres>,
{
    let mut tx = db.begin().await?;
    let changed = set_checked_tx(&mut tx, key, value, actor, expected_version, false).await?;
    tx.commit().await?;
    Ok(changed.version)
}

/// The body of [`set_checked`], on a transaction the caller commits. `skip_same` makes a change to
/// the value already in force a no-op (nothing is written, `applied` is false).
async fn set_checked_tx(
    tx: &mut sqlx::PgConnection,
    key: &str,
    value: Value,
    actor: Actor,
    expected_version: Option<i32>,
    skip_same: bool,
) -> Result<Changed, SettingError> {
    let def = find(key)?;
    check(def, &value)?;

    // A key whose value points at something else (a named stand-in) is checked against that
    // something, inside this transaction, before anything is stored.
    if let Some(refusal) = super::p6::standin::validate::refuse_setting(tx, key, &value).await? {
        return Err(SettingError::Rejected {
            code: refusal.code,
            message: refusal.message,
        });
    }
    buzz_db::ss_settings::lock_key(tx, key).await?;
    let stored = buzz_db::ss_settings::latest(tx, key).await?;
    if let Some(expected) = expected_version {
        let (current_version, current_value) =
            stored.clone().unwrap_or_else(|| (1, def.default.clone()));
        if expected != current_version {
            // The transaction is dropped here, which rolls it back: nothing was written.
            return Err(SettingError::Stale {
                key: key.to_owned(),
                current_version,
                current_value,
            });
        }
    }
    if skip_same {
        let (version, current) = stored.clone().unwrap_or_else(|| (1, def.default.clone()));
        if current == value {
            return Ok(Changed {
                version,
                from: current,
                applied: false,
            });
        }
    }
    let (from_version, from) = match stored {
        Some(current) => current,
        None => {
            // A key added in code after the seeding migration: store its default as version 1
            // so history is complete and the activity line has a real "from".
            buzz_db::ss_settings::append(tx, key, 1, &def.default, None).await?;
            (1, def.default.clone())
        }
    };
    let version = from_version + 1;
    buzz_db::ss_settings::append(tx, key, version, &value, actor.admin_id()).await?;
    activity::record(
        tx,
        Entry {
            actor,
            action: "setting.changed",
            target: Target::new("setting", key),
            details: json!({"key": key, "from": from, "to": value}),
        },
    )
    .await?;
    Ok(Changed {
        version,
        from,
        applied: true,
    })
}

// ---- HTTP ---------------------------------------------------------------------------------

/// The permission a key asks for. A key with no permission is closed to everyone.
///
/// By area: prices, the billing cycle, add-ons, refunds and the invoice details are
/// `ChangePricesCommission`; the agents' rules, what the computers do (every `computers.*` key,
/// Phase 1's and Phase 3's alike: one Computer board never needs two permissions), notices,
/// owner sign-in and previews are `ChangeAgentInstructions`; accounts the relay connects to
/// (PayFast, website hosting, connections) are `ConnectAccountsInviteAdmins`.
///
/// A Phase 5 key has no single-key permission, even where it shares an area with another phase
/// (`support.answer_within_hours` is Phase 3's, `support.pay_cents` is Phase 5's): it is saved only
/// through the batch route, which asks for `ChangePricesCommission`.
pub(crate) fn permission_for(def: &SettingDef) -> Option<Permission> {
    if super::entrepreneurs::settings::def(def.key).is_some() {
        return None;
    }
    match def.area() {
        "plans" | "billing" | "addons" | "refunds" | "business" => {
            Some(Permission::ChangePricesCommission)
        }
        "designer" | "support" | "computers" | "notices" | "portal" | "preview" | "jobs" => {
            Some(Permission::ChangeAgentInstructions)
        }
        // Test mode and the test clock have their own routes (`testmode`), where the permission is
        // asked for by the route and the clock is Everything only: this route is closed to them.
        "testmode" | "test" => None,
        "payfast" | "websites" | "connections" => Some(Permission::ConnectAccountsInviteAdmins),
        // Phase 6 keys: their own areas and permissions (budgets, failures, trust, browser, stand-in).
        _ => buzz_core::ss::p6::settings::p6_permission(def.key),
    }
}

fn error(status: StatusCode, code: &str, message: &str, extra: Value) -> Response {
    let mut body = json!({"error": message, "code": code});
    if let (Some(map), Value::Object(extra)) = (body.as_object_mut(), extra) {
        map.extend(extra);
    }
    (status, Json(body)).into_response()
}

fn not_signed_in() -> Response {
    error(
        StatusCode::UNAUTHORIZED,
        "not_signed_in",
        "Sign in to continue.",
        json!({}),
    )
}

impl IntoResponse for SettingError {
    fn into_response(self) -> Response {
        match self {
            SettingError::UnknownKey(_) => error(
                StatusCode::NOT_FOUND,
                "unknown_setting",
                "There is no setting with that name.",
                json!({}),
            ),
            SettingError::TypeMismatch { expected, .. } => error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "wrong_type",
                &format!("This setting must be {expected}."),
                json!({"expected": expected}),
            ),
            SettingError::OutOfRange { min, max, .. } => error(
                StatusCode::UNPROCESSABLE_ENTITY,
                "out_of_range",
                &format!("Use a value between {min} and {max}."),
                json!({"min": min, "max": max}),
            ),
            SettingError::Rejected { code, message } => error(
                StatusCode::UNPROCESSABLE_ENTITY,
                code,
                message,
                json!({"error": code, "message": message}),
            ),
            SettingError::Stale {
                current_version,
                current_value,
                ..
            } => error(
                StatusCode::CONFLICT,
                "stale_version",
                "Someone else changed this setting. Review the new value and try again.",
                json!({"version": current_version, "value": current_value}),
            ),
            SettingError::Database(_) | SettingError::Activity(_) => {
                tracing::error!(error = %self, "settings database error");
                error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal",
                    "Something went wrong. Try again.",
                    json!({}),
                )
            }
        }
    }
}

async fn get_setting(
    State(pool): State<PgPool>,
    MaybeSession(session): MaybeSession,
    Path(key): Path<String>,
) -> Response {
    if session.is_none() {
        return not_signed_in();
    }
    match get_versioned(&pool, &key).await {
        Ok((version, value)) => {
            Json(json!({"key": key, "value": value, "version": version})).into_response()
        }
        Err(e) => e.into_response(),
    }
}

/// The route a key must change through, when it is not the generic one. The `browser.*` pace and
/// hours keys depend on each other (shortest gap at most longest gap, start before end), so they
/// change only through the browser rules route.
fn dedicated_route(key: &str) -> Option<&'static str> {
    key.starts_with("browser.")
        .then_some("/api/ss/browser/rules")
}

#[derive(Deserialize)]
struct PutBody {
    value: Value,
    /// The version the caller loaded. When present and out of date the change is refused (409).
    #[serde(default)]
    expected_version: Option<i32>,
}

async fn put_setting(
    State(pool): State<PgPool>,
    MaybeSession(session): MaybeSession,
    Path(key): Path<String>,
    body: Bytes,
) -> Response {
    // Order matters: who you are, then what you may touch, only then what you sent.
    let Some(session) = session else {
        return not_signed_in();
    };
    let def = match find(&key) {
        Ok(def) => def,
        Err(e) => return e.into_response(),
    };
    if !permission_for(def).is_some_and(|p| session.allows(p)) {
        return ApiError::not_allowed().into_response();
    }
    // A key with a dedicated route changes only there, where the rules that span several keys are
    // checked under one lock (the generic route validates one key alone).
    if let Some(route) = dedicated_route(&key) {
        return error(
            StatusCode::CONFLICT,
            "use_dedicated_route",
            "This setting changes on its own page, where it is checked with the others.",
            json!({"route": route}),
        );
    }
    let Ok(PutBody {
        value,
        expected_version,
    }) = serde_json::from_slice(&body)
    else {
        return error(
            StatusCode::BAD_REQUEST,
            "bad_body",
            "Send the new value as {\"value\": ...}.",
            json!({}),
        );
    };
    match set_checked(
        &pool,
        &key,
        value.clone(),
        session.actor(),
        expected_version,
    )
    .await
    {
        Ok(version) => {
            Json(json!({"key": key, "value": value, "version": version})).into_response()
        }
        Err(e) => e.into_response(),
    }
}

/// `GET` and `PUT /api/ss/settings/{key}`. Every request needs an [`AdminSession`] in its
/// extensions (the Task 9 sign-in layer); until that exists every request is answered 401.
pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route(
            "/api/ss/settings/{key}",
            get_route(get_setting).put(put_setting),
        )
        .with_state(pool)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    /// The permission each settings area asks for is fixed here, since no role holds only one of
    /// the two (only Everything holds either), so the HTTP tests cannot tell them apart.
    #[test]
    fn each_area_asks_for_its_own_permission() {
        use super::{permission_for, Permission};
        use buzz_core::ss::settings as registry;
        let asks = |key: &str| permission_for(registry::def(key).expect("a known key"));
        assert_eq!(
            asks("computers.takeover_minutes"),
            Some(Permission::ChangeAgentInstructions)
        );
        assert_eq!(
            asks("computers.heartbeat_seconds"),
            Some(Permission::ChangeAgentInstructions)
        );
        assert_eq!(
            asks("connections.check_interval_minutes"),
            Some(Permission::ConnectAccountsInviteAdmins)
        );
        assert_eq!(
            asks("connections.failures_before_attention"),
            Some(Permission::ConnectAccountsInviteAdmins)
        );
        // Every key in the registry (Phase 1, 2, 3 and 6) has a permission, except the Phase 5
        // keys, which have none here on purpose: those keys are saved only through the batch
        // route (`entrepreneurs::settings_batch`), so this single-key route is closed to them, and
        // the test mode and test clock keys, saved only through `ss::testmode`'s routes.
        // The test goes by key, not area: `support` holds keys of both Phase 3 and Phase 5.
        // A Phase 6 key gets exactly the permission Phase 6 gives it, whatever area arm it could
        // also match: a future key in `support.` or `notices.` must not take Phase 3's arm.
        for def in buzz_core::ss::p6::settings::p6_defs() {
            assert_eq!(
                permission_for(&def),
                buzz_core::ss::p6::settings::p6_permission(def.key),
                "{}",
                def.key
            );
            assert!(permission_for(&def).is_some(), "{}", def.key);
        }
        assert!(asks("support.answer_within_hours").is_some());
        assert_eq!(asks("support.pay_cents"), None);
        assert_eq!(
            asks("jobs.lease_minutes"),
            Some(Permission::ChangeAgentInstructions)
        );
        assert_eq!(asks("testmode.global"), None);
        assert_eq!(asks("test.clock_offset_seconds"), None);
        for def in registry::defs() {
            if buzz_core::ss::settings_p5::defs()
                .iter()
                .any(|own| own.key == def.key)
                || matches!(def.area(), "testmode" | "test")
            {
                assert_eq!(permission_for(def), None, "{}", def.key);
            } else {
                assert!(permission_for(def).is_some(), "{}", def.key);
            }
        }
    }

    fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// Guard: `buzz_db::ss_settings::append` and `lock_key` trust their caller to have validated
    /// the value, so the only caller in the workspace is `set_checked` in this file. Another
    /// caller would skip `SettingDef` validation, the key lock and the activity line.
    #[test]
    fn only_set_checked_appends_to_ss_settings() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&crates)
            .expect("read crates dir")
            .flatten()
        {
            rust_files(&entry.path().join("src"), &mut files);
            rust_files(&entry.path().join("tests"), &mut files);
        }
        assert!(
            files.len() > 100,
            "the scan found too few files to mean anything"
        );

        // Built from pieces so this file does not match its own needles.
        let needles = [
            ["ss_settings", "::append("].concat(),
            ["ss_settings", "::lock_key("].concat(),
        ];
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let allowed = [
            manifest.join("src/ss/settings.rs"),
            manifest.join("../buzz-db/src/store/ss_settings.rs"),
        ]
        .map(|p| p.canonicalize().expect("allowed file exists"));
        let offenders: Vec<_> = files
            .iter()
            .filter(|path| {
                !path
                    .canonicalize()
                    .is_ok_and(|canonical| allowed.contains(&canonical))
            })
            .filter(|path| {
                let text = std::fs::read_to_string(path).unwrap_or_default();
                needles.iter().any(|needle| text.contains(needle.as_str()))
            })
            .collect();
        assert!(
            offenders.is_empty(),
            "only set_checked may append to ss_settings, found: {offenders:?}"
        );
    }
}
