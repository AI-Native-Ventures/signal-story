//! `GET /api/ss/rules/settings` and `POST /api/ss/rules/settings/batch`.
//!
//! Order of refusal on a save: not signed in (401), role without `ChangeAgentInstructions` (403),
//! body not understood (400), no changes or too many (422), a key whose owner asks for a permission
//! the role lacks (403 with the key), then every value (one 422 error for each bad key), then the
//! versions (409 with the key that moved). A refusal changes nothing and logs nothing.

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use buzz_core::ss::roles::Permission;
use buzz_core::ss::settings::{self as settings_registry, SettingDef, SettingKind, ValueError};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgConnection;

use super::registry::{minutes_of, permission_of, Rule};
use super::{RulesState, MAX_CHANGES};
use crate::ss::activity::Actor;
use crate::ss::permission::{require, ApiError, CurrentAdmin};
use crate::ss::settings::{set_checked, SettingError};

/// The largest body the route reads. 40 changes of short values are far smaller.
const MAX_BODY_BYTES: usize = 16 * 1024;

/// What a batch needs before it looks at any key.
pub const PERMISSION: Permission = Permission::ChangeAgentInstructions;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    changes: Vec<Change>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Change {
    key: String,
    value: Value,
    expected_version: i32,
}

fn refuse(status: StatusCode, code: &str, message: &str, extra: Value) -> Response {
    let mut body = json!({"error": code, "message": message});
    if let (Some(map), Value::Object(extra)) = (body.as_object_mut(), extra) {
        map.extend(extra);
    }
    (status, Json(body)).into_response()
}

fn one_error(key: &str, code: &str, message: &str, extra: Value) -> Value {
    let mut error = json!({"key": key, "code": code, "message": message});
    if let (Some(map), Value::Object(extra)) = (error.as_object_mut(), extra) {
        map.extend(extra);
    }
    error
}

fn internal() -> Response {
    ApiError::internal().into_response()
}

fn kind_json(def: &SettingDef) -> Value {
    match def.kind {
        SettingKind::Int { min, max } => json!({"kind": "int", "min": min, "max": max}),
        SettingKind::Bool => json!({"kind": "bool"}),
        SettingKind::Text { max_len } => json!({"kind": "text", "maxLen": max_len}),
        SettingKind::Cents => json!({"kind": "cents", "min": 0}),
        SettingKind::Choice { allowed, .. } => json!({"kind": "choice", "allowed": allowed}),
    }
}

/// The value in force and its version, read through a concrete connection. A key with no stored
/// row is at version 1 with its default.
async fn current(conn: &mut PgConnection, def: &SettingDef) -> Result<(i32, Value), sqlx::Error> {
    Ok(buzz_db::ss_settings::latest(conn, def.key)
        .await?
        .unwrap_or_else(|| (1, def.default.clone())))
}

async fn list(State(state): State<RulesState>, _me: CurrentAdmin) -> Response {
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(e) => {
            tracing::error!(error = %e, "rules settings could not connect");
            return internal();
        }
    };
    // Every allowed key that is registered, read in one statement.
    let defs: Vec<&SettingDef> = settings_registry::defs()
        .iter()
        .filter(|def| state.registry.rule_for(def.key).is_some())
        .collect();
    let keys: Vec<String> = defs.iter().map(|def| def.key.to_owned()).collect();
    let stored = match buzz_db::ss_p6::rules_settings::latest_many(&mut conn, &keys).await {
        Ok(rows) => rows,
        Err(e) => {
            tracing::error!(error = %e, "rules settings read failed");
            return internal();
        }
    };
    let mut settings = Vec::new();
    for def in defs {
        // A key with no stored row is at version 1 with its default.
        let (version, value) = stored
            .iter()
            .find(|(key, _, _)| key == def.key)
            .map(|(_, version, value)| (*version, value.clone()))
            .unwrap_or_else(|| (1, def.default.clone()));
        let mut row = json!({
            "key": def.key,
            "value": value,
            "version": version,
            "default": def.default,
        });
        if let (Some(map), Value::Object(kind)) = (row.as_object_mut(), kind_json(def)) {
            map.extend(kind);
        }
        settings.push(row);
    }
    Json(json!({ "settings": settings })).into_response()
}

/// The first reason `change` cannot be accepted, as one error entry.
fn check_one(rule: &Rule, def: Option<&SettingDef>, change: &Change) -> Option<Value> {
    let Some(def) = def else {
        return Some(one_error(
            &change.key,
            "unknown_setting",
            "There is no setting with that name.",
            json!({}),
        ));
    };
    if let Err(e) = def.validate(&change.value) {
        return Some(match e {
            ValueError::TypeMismatch { expected } => one_error(
                &change.key,
                "wrong_type",
                &format!("This setting must be {expected}."),
                json!({"expected": expected}),
            ),
            ValueError::OutOfRange { min, max } => one_error(
                &change.key,
                "out_of_range",
                &format!("Use a value between {min} and {max}."),
                json!({"min": min, "max": max}),
            ),
        });
    }
    if let Some(Err(refusal)) = rule.check.map(|check| check(&change.value)) {
        return Some(one_error(
            &change.key,
            refusal.code,
            refusal.message,
            json!({}),
        ));
    }
    None
}

async fn post_batch(State(state): State<RulesState>, me: CurrentAdmin, body: Bytes) -> Response {
    // Who you are, then what you may touch, only then what you sent.
    if let Err(e) = require(&me, state.batch_permission) {
        return e.into_response();
    }
    let Ok(body) = serde_json::from_slice::<Body>(&body) else {
        return ApiError::bad_request(
            "bad_body",
            "Send {\"changes\": [{\"key\": ..., \"value\": ..., \"expectedVersion\": ...}]}.",
        )
        .into_response();
    };
    if body.changes.is_empty() {
        return refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "empty_batch",
            "Send at least one change.",
            json!({}),
        );
    }
    if body.changes.len() > MAX_CHANGES {
        return refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "too_many_changes",
            &format!("Send at most {MAX_CHANGES} changes at a time."),
            json!({}),
        );
    }

    // What this role may touch: a key whose owner asks for more than the role holds refuses the
    // whole batch before any value is looked at.
    // What a key asks for is the one answer of `permission_of` (`ss::settings::permission_for`);
    // a registered key nobody may change (no permission) is refused the same way.
    for change in &body.changes {
        if state.registry.rule_for(&change.key).is_none() {
            continue;
        }
        let Some(def) = settings_registry::def(&change.key) else {
            continue;
        };
        if !permission_of(def).is_some_and(|p| me.role.allows(p)) {
            return refuse(
                StatusCode::FORBIDDEN,
                "not_allowed",
                "Your role does not allow this.",
                json!({"key": change.key}),
            );
        }
    }

    // Every value, so the screen can mark every bad row at once.
    let mut errors = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for change in &body.changes {
        let Some(rule) = state.registry.rule_for(&change.key) else {
            errors.push(one_error(
                &change.key,
                "key_not_allowed",
                "That setting cannot be changed here.",
                json!({}),
            ));
            continue;
        };
        if !seen.insert(change.key.as_str()) {
            errors.push(one_error(
                &change.key,
                "duplicate_key",
                "Each setting may appear once.",
                json!({}),
            ));
            continue;
        }
        if let Some(error) = check_one(rule, settings_registry::def(&change.key), change) {
            errors.push(error);
        }
    }
    if !errors.is_empty() {
        return refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid",
            "Some settings cannot be saved. Fix them and try again.",
            json!({"errors": errors}),
        );
    }

    // Keys in order, so two overlapping batches take their locks in the same order.
    let mut order: Vec<usize> = (0..body.changes.len()).collect();
    order.sort_by(|a, b| body.changes[*a].key.cmp(&body.changes[*b].key));

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            tracing::error!(error = %e, "rules settings batch could not begin");
            return internal();
        }
    };
    // The two ends of a window are one rule: before either end is read, take the lock of both,
    // in sorted key order, every time (also when this batch saves only one end). Two batches that
    // each save one end then run one after the other, and the second reads the first's value. The
    // locks last until the transaction ends; `set_checked` takes the same lock again for its key,
    // which is free for the session that holds it.
    let mut window_keys: Vec<&str> = Vec::new();
    for change in &body.changes {
        if let Some(window) = state.registry.window_of(&change.key) {
            window_keys.push(window.start);
            window_keys.push(window.end);
        }
    }
    window_keys.sort_unstable();
    window_keys.dedup();
    for key in window_keys {
        if let Err(e) = buzz_db::ss_settings::lock_key(&mut tx, key).await {
            tracing::error!(error = %e, key, "rules settings window lock failed");
            return internal();
        }
    }
    // The two ends of a window must be in order, against the other end's value now if it is not
    // part of this batch.
    for change in &body.changes {
        let Some(window) = state.registry.window_of(&change.key) else {
            continue;
        };
        if change.key != window.start {
            continue;
        }
        let end = match body.changes.iter().find(|c| c.key == window.end) {
            Some(c) => c.value.clone(),
            None => match settings_registry::def(window.end) {
                Some(def) => match current(&mut tx, def).await {
                    Ok((_, value)) => value,
                    Err(e) => {
                        tracing::error!(error = %e, "rules settings window read failed");
                        return internal();
                    }
                },
                None => continue,
            },
        };
        if let (Some(start), Some(end)) = (
            change.value.as_str().and_then(minutes_of),
            end.as_str().and_then(minutes_of),
        ) {
            if start >= end {
                return refuse(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "invalid",
                    "Some settings cannot be saved. Fix them and try again.",
                    json!({"errors": [one_error(
                        &change.key,
                        "window_order",
                        "Sending must start before it ends.",
                        json!({}),
                    )]}),
                );
            }
        }
    }
    // The other way round: only the end is in the batch.
    for change in &body.changes {
        let Some(window) = state.registry.window_of(&change.key) else {
            continue;
        };
        if change.key != window.end || body.changes.iter().any(|c| c.key == window.start) {
            continue;
        }
        let Some(def) = settings_registry::def(window.start) else {
            continue;
        };
        let start = match current(&mut tx, def).await {
            Ok((_, value)) => value,
            Err(e) => {
                tracing::error!(error = %e, "rules settings window read failed");
                return internal();
            }
        };
        if let (Some(start), Some(end)) = (
            start.as_str().and_then(minutes_of),
            change.value.as_str().and_then(minutes_of),
        ) {
            if start >= end {
                return refuse(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "invalid",
                    "Some settings cannot be saved. Fix them and try again.",
                    json!({"errors": [one_error(
                        &change.key,
                        "window_order",
                        "Sending must end after it starts.",
                        json!({}),
                    )]}),
                );
            }
        }
    }

    let actor = Actor::Person(me.id);
    let mut versions = vec![0_i32; body.changes.len()];
    for index in order {
        let change = &body.changes[index];
        match set_checked(
            &mut *tx,
            &change.key,
            change.value.clone(),
            actor.clone(),
            Some(change.expected_version),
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
                return refuse(
                    StatusCode::CONFLICT,
                    "stale_version",
                    "Someone else changed this setting. Review the new value and try again.",
                    json!({
                        "key": change.key,
                        "version": current_version,
                        "value": current_value,
                    }),
                );
            }
            Err(e @ (SettingError::TypeMismatch { .. } | SettingError::OutOfRange { .. })) => {
                // Checked above, so this is a mismatch between the two checks: say so loudly.
                tracing::error!(error = %e, key = %change.key, "rules settings value refused late");
                return refuse(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "invalid",
                    "Some settings cannot be saved. Fix them and try again.",
                    json!({"errors": [one_error(
                        &change.key,
                        "out_of_range",
                        "That value is not allowed.",
                        json!({}),
                    )]}),
                );
            }
            Err(e) => {
                tracing::error!(error = %e, key = %change.key, "rules settings batch failed");
                return internal();
            }
        }
    }
    if let Err(e) = tx.commit().await {
        tracing::error!(error = %e, "rules settings batch could not commit");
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
    Json(json!({ "changes": changes })).into_response()
}

/// The routes of this module. Every one needs a [`CurrentAdmin`] from the sign-in layer.
pub fn router(state: RulesState) -> Router {
    Router::new()
        .route("/api/ss/rules/settings", get(list))
        .route(
            "/api/ss/rules/settings/batch",
            post(post_batch).layer(DefaultBodyLimit::max(MAX_BODY_BYTES)),
        )
        .with_state(state)
}
