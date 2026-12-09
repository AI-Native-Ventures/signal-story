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
use axum::extract::{FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get as get_route;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{Acquire, PgPool, Postgres};

use buzz_core::ss::settings::{self as registry, SettingDef, ValueError};

use super::activity::{self, Actor};
use super::auth::{AdminSession, Permission};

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
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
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

/// The value in force and its version. A key with no stored row reports its default as version 1.
pub async fn get_versioned<'c, A>(db: A, key: &str) -> Result<(i32, Value), SettingError>
where
    A: Acquire<'c, Database = Postgres>,
{
    let def = find(key)?;
    let mut conn = db.acquire().await?;
    Ok(buzz_db::ss_settings::latest(&mut conn, key)
        .await?
        .unwrap_or_else(|| (1, def.default.clone())))
}

/// The value in force for `key`.
pub async fn get<'c, A>(db: A, key: &str) -> Result<Value, SettingError>
where
    A: Acquire<'c, Database = Postgres>,
{
    Ok(get_versioned(db, key).await?.1)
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
    let def = find(key)?;
    check(def, &value)?;

    let mut tx = db.begin().await?;
    buzz_db::ss_settings::lock_key(&mut tx, key).await?;
    let (from_version, from) = match buzz_db::ss_settings::latest(&mut tx, key).await? {
        Some(current) => current,
        None => {
            // A key added in code after the seeding migration: store its default as version 1
            // so history is complete and the activity line has a real "from".
            buzz_db::ss_settings::append(&mut tx, key, 1, &def.default, None).await?;
            (1, def.default.clone())
        }
    };
    let version = from_version + 1;
    buzz_db::ss_settings::append(&mut tx, key, version, &value, actor.id).await?;
    activity::record(
        &mut tx,
        actor,
        "setting.changed",
        json!({"key": key, "from": from, "to": value}),
    )
    .await?;
    tx.commit().await?;
    Ok(version)
}

// ---- HTTP ---------------------------------------------------------------------------------

/// The permission a key's area asks for. An area with no permission yet is closed to everyone.
fn permission_for(def: &SettingDef) -> Option<Permission> {
    match def.area() {
        "computers" => Some(Permission::ChangeAgentInstructions),
        "connections" => Some(Permission::ConnectAccountsInviteAdmins),
        _ => None,
    }
}

/// The signed-in admin, if the sign-in middleware (Task 8) put one in the request.
struct MaybeSession(Option<AdminSession>);

impl<S: Send + Sync> FromRequestParts<S> for MaybeSession {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(parts.extensions.get::<AdminSession>().cloned()))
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
            SettingError::Database(e) => {
                tracing::error!(error = %e, "settings database error");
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

#[derive(Deserialize)]
struct PutBody {
    value: Value,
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
        return error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have permission to change this setting.",
            json!({}),
        );
    }
    let Ok(PutBody { value }) = serde_json::from_slice(&body) else {
        return error(
            StatusCode::BAD_REQUEST,
            "bad_body",
            "Send the new value as {\"value\": ...}.",
            json!({}),
        );
    };
    match set_in_tx(&pool, &key, value.clone(), session.actor()).await {
        Ok(version) => {
            Json(json!({"key": key, "value": value, "version": version})).into_response()
        }
        Err(e) => e.into_response(),
    }
}

/// `GET` and `PUT /api/ss/settings/{key}`. Every request needs an [`AdminSession`] in its
/// extensions (Task 8's middleware); until that exists every request is answered 401.
pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route(
            "/api/ss/settings/{key}",
            get_route(get_setting).put(put_setting),
        )
        .with_state(pool)
}
