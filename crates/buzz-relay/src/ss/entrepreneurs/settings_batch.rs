//! `POST /api/ss/entrepreneurs/settings/batch`: save many Phase 5 settings in one transaction.
//!
//! Phase 1's `PUT /api/ss/settings/{key}` changes one key per request, and the Settings screens of
//! this phase save a whole page at once. The batch applies every change or none: every value is
//! checked first, then every change is made inside one transaction (each through
//! `ss::settings::set_checked`, so each gets its version and its `setting.changed` line), and any
//! failure rolls the lot back.
//!
//! Order of refusal: not signed in (401), role without `ChangePricesCommission` (403
//! `not_allowed`), body not understood (400), then the changes (422, or 409 for a stale version).
//! Only keys of this phase under the prefixes in [`super::settings::BATCH_PREFIXES`] may be
//! changed; any other key, including Phase 2 and 3 keys this phase only reads and
//! `people.stand_in_after_minutes`, is `key_not_allowed`.
//!
//! Cost shape: at most [`MAX_CHANGES`] changes. Each is an advisory lock, one read, one insert (two
//! the first time a key is changed) and one activity insert: about five statements on tables of a
//! few hundred rows. Keys are applied in key order so two batches that overlap take their locks in
//! the same order and cannot deadlock.

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use buzz_core::ss::roles::Permission;
use buzz_core::ss::settings::{SettingDef, ValueError};
use serde::Deserialize;
use serde_json::{json, Value};

use super::settings::{check_choice, def};
use super::EntrepreneurState;
use crate::ss::permission::{require, CurrentAdmin};
use crate::ss::settings::{set_checked, SettingError};

/// The most changes one request may carry.
pub const MAX_CHANGES: usize = 50;

/// The largest body the route reads. 50 changes of short values are far smaller.
const MAX_BODY_BYTES: usize = 16 * 1024;

/// The permission the Settings screens of this phase need.
pub const PERMISSION: Permission = Permission::ChangePricesCommission;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    changes: Vec<Change>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    key: String,
    value: Value,
    /// The version the screen loaded. When given and out of date, the whole batch is refused (409).
    #[serde(default)]
    expected_version: Option<i32>,
}

/// An answer other than success: `{"error": "<code>", "message": "...", ...}`, the shape of
/// `ss::permission::ApiError` plus the key the refusal is about.
struct Refusal {
    status: StatusCode,
    code: &'static str,
    message: String,
    extra: Value,
}

impl Refusal {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            extra: json!({}),
        }
    }

    fn about(mut self, key: &str) -> Self {
        self.extra = json!({"key": key});
        self
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let mut body = json!({"error": self.code, "message": self.message});
        if let (Some(map), Value::Object(extra)) = (body.as_object_mut(), self.extra) {
            map.extend(extra);
        }
        (self.status, Json(body)).into_response()
    }
}

fn internal() -> Response {
    Refusal::new(
        StatusCode::INTERNAL_SERVER_ERROR,
        "internal",
        "Something went wrong. Try again.",
    )
    .into_response()
}

/// Check one change against its setting. `Ok` carries the definition.
fn check(change: &Change) -> Result<&'static SettingDef, Refusal> {
    let Some(def) = def(&change.key).filter(|_| super::settings::batch_may_change(&change.key))
    else {
        return Err(Refusal::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "key_not_allowed",
            "That setting cannot be changed here.",
        )
        .about(&change.key));
    };
    def.validate(&change.value).map_err(|e| match e {
        ValueError::TypeMismatch { expected } => Refusal::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "wrong_type",
            format!("This setting must be {expected}."),
        )
        .about(&change.key),
        ValueError::OutOfRange { min, max } => Refusal::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "out_of_range",
            format!("Use a value between {min} and {max}."),
        )
        .about(&change.key),
    })?;
    check_choice(def.key, &change.value).map_err(|expected| {
        Refusal::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "wrong_type",
            format!("This setting must be {expected}."),
        )
        .about(&change.key)
    })?;
    Ok(def)
}

/// Refuse the whole batch if any change is not acceptable. Nothing is written.
fn check_all(body: &Body) -> Result<(), Refusal> {
    if body.changes.is_empty() {
        return Err(Refusal::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "empty_batch",
            "Send at least one change.",
        ));
    }
    if body.changes.len() > MAX_CHANGES {
        return Err(Refusal::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "too_many_changes",
            format!("Send at most {MAX_CHANGES} changes at a time."),
        ));
    }
    let mut seen = std::collections::HashSet::new();
    for change in &body.changes {
        check(change)?;
        if !seen.insert(change.key.as_str()) {
            return Err(Refusal::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "duplicate_key",
                "Each setting may appear once.",
            )
            .about(&change.key));
        }
    }
    Ok(())
}

async fn post_batch(
    State(state): State<EntrepreneurState>,
    admin: CurrentAdmin,
    body: Bytes,
) -> Response {
    // Who you are, then what you may touch, only then what you sent.
    if let Err(e) = require(&admin, PERMISSION) {
        return e.into_response();
    }
    let Ok(body) = serde_json::from_slice::<Body>(&body) else {
        return Refusal::new(
            StatusCode::BAD_REQUEST,
            "bad_body",
            "Send {\"changes\": [{\"key\": ..., \"value\": ...}]}.",
        )
        .into_response();
    };
    if let Err(refusal) = check_all(&body) {
        return refusal.into_response();
    }

    // Keys in order, so two overlapping batches take their locks in the same order.
    let mut order: Vec<usize> = (0..body.changes.len()).collect();
    order.sort_by(|a, b| body.changes[*a].key.cmp(&body.changes[*b].key));

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "settings batch could not begin");
            return internal();
        }
    };
    let actor = crate::ss::activity::Actor::Person(admin.id);
    let mut versions = vec![0_i32; body.changes.len()];
    for index in order {
        let change = &body.changes[index];
        match set_checked(
            &mut *tx,
            &change.key,
            change.value.clone(),
            actor.clone(),
            change.expected_version,
        )
        .await
        {
            Ok(version) => versions[index] = version,
            // Dropping the transaction rolls every earlier change back.
            Err(SettingError::Stale {
                current_version,
                current_value,
                ..
            }) => {
                let mut refusal = Refusal::new(
                    StatusCode::CONFLICT,
                    "stale_version",
                    "Someone else changed this setting. Review the new value and try again.",
                )
                .about(&change.key);
                refusal.extra = json!({
                    "key": change.key,
                    "version": current_version,
                    "value": current_value,
                });
                return refusal.into_response();
            }
            Err(e @ (SettingError::TypeMismatch { .. } | SettingError::OutOfRange { .. })) => {
                // Checked above, so this is a mismatch between the two checks: say so loudly.
                tracing::error!(error = %e, key = %change.key, "settings batch value refused late");
                return Refusal::new(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "out_of_range",
                    "That value is not allowed.",
                )
                .about(&change.key)
                .into_response();
            }
            Err(e) => {
                tracing::error!(error = %e, key = %change.key, "settings batch failed");
                return internal();
            }
        }
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "settings batch could not commit");
        return internal();
    }

    let changes: Vec<Value> = body
        .changes
        .iter()
        .zip(&versions)
        .map(|(change, version)| {
            json!({"key": change.key, "value": change.value, "version": version})
        })
        .collect();
    Json(json!({"changes": changes})).into_response()
}

/// The route of this module.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new().route(
        "/api/ss/entrepreneurs/settings/batch",
        post(post_batch).layer(DefaultBodyLimit::max(MAX_BODY_BYTES)),
    )
}
