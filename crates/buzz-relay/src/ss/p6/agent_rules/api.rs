//! `GET` and `PUT /api/ss/agents/{slug}/rules`.
//!
//! Order of refusal on a save: not signed in (401), role without `ChangeAgentInstructions` (403),
//! no such agent (404), body not understood (400), a bad value (422, with the key it is about),
//! then the version (409 `stale_version` with `currentVersion`). A refusal changes nothing and
//! logs nothing.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use buzz_core::ss::clock::Clock;
use buzz_core::ss::roles::{Permission, Role};
use buzz_core::ss::settings::SettingDef;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};

use super::registry::{self, Unit};
use super::{effective_levels, setting_value, spot_check_key, RulesError, Save};
use crate::ss::activity::Actor;
use crate::ss::permission::{require, ApiError, CurrentAdmin};

/// The largest body a save reads: 30 instructions of 500 characters, with room for the rest.
const MAX_BODY_BYTES: usize = 64 * 1024;

/// What the routes share.
#[derive(Clone)]
pub struct RulesState {
    /// The restricted `ss_app` pool.
    pub pool: PgPool,
    /// Where "now" comes from.
    pub clock: Arc<dyn Clock>,
    /// What a setting behind a limit asks for. Production uses `ss::settings::permission_for`, the
    /// one registry's answer; a test swaps it to prove the save asks it.
    pub setting_permission: fn(&SettingDef) -> Option<Permission>,
}

impl RulesState {
    /// The state production uses: the real clock (`clock`) and the one registry's answer for a
    /// setting behind a limit (`ss::settings::permission_for`). `routes` builds its state only
    /// here, and the production-router tests check what this holds.
    pub fn production(pool: PgPool, clock: Arc<dyn Clock>) -> Self {
        Self {
            pool,
            clock,
            setting_permission: crate::ss::settings::permission_for,
        }
    }
}

fn refuse(status: StatusCode, code: &str, message: &str, extra: Value) -> Response {
    let mut body = json!({"error": code, "message": message});
    if let (Some(map), Value::Object(extra)) = (body.as_object_mut(), extra) {
        map.extend(extra);
    }
    (status, Json(body)).into_response()
}

fn unprocessable(code: &str, message: &str, key: Option<&str>) -> Response {
    refuse(
        StatusCode::UNPROCESSABLE_ENTITY,
        code,
        message,
        key.map_or_else(|| json!({}), |k| json!({"key": k})),
    )
}

impl IntoResponse for RulesError {
    fn into_response(self) -> Response {
        match self {
            RulesError::UnknownAgent => ApiError::not_found().into_response(),
            RulesError::ItemEmpty => {
                unprocessable("item_empty", "An instruction cannot be empty.", None)
            }
            RulesError::ItemTooLong => unprocessable(
                "item_too_long",
                "An instruction can be 500 characters at most.",
                None,
            ),
            RulesError::TooManyItems => unprocessable(
                "too_many_items",
                "An agent can have 30 instructions at most.",
                None,
            ),
            RulesError::BadLevel(key) => unprocessable(
                "bad_level",
                "A level is Alone, Ask first or Never.",
                Some(&key),
            ),
            RulesError::UnknownAction(key) => unprocessable(
                "unknown_action",
                "This agent has nothing with that name to set.",
                Some(&key),
            ),
            RulesError::NeverAlone(key) => {
                unprocessable("never_alone", "This can never be set to Alone.", Some(&key))
            }
            RulesError::UnknownLimit(key) => unprocessable(
                "unknown_limit",
                "This agent has no limit with that name.",
                Some(&key),
            ),
            RulesError::BadLimitValue(key) => unprocessable(
                "bad_limit_value",
                "Use a whole number within the allowed range.",
                Some(&key),
            ),
            RulesError::NotAllowed(key) => refuse(
                StatusCode::FORBIDDEN,
                "not_allowed",
                "Your role does not allow this.",
                json!({"key": key}),
            ),
            RulesError::NoteTooLong => unprocessable(
                "note_too_long",
                "A note can be 200 characters at most.",
                None,
            ),
            RulesError::Stale { current } => refuse(
                StatusCode::CONFLICT,
                "stale_version",
                "Someone else saved these rules. Review the new version and try again.",
                json!({"currentVersion": current}),
            ),
            RulesError::Database(e) => {
                tracing::error!(error = %e, "agent rules database error");
                ApiError::internal().into_response()
            }
        }
    }
}

/// The spot check number of `slug`: its one setting ([`spot_check_key`]), read through the
/// settings table, or the setting's start value when nobody changed it.
async fn spot_check_every(conn: &mut PgConnection, slug: &str) -> Result<i64, RulesError> {
    let key = spot_check_key(slug);
    setting_value(conn, key)
        .await?
        .ok_or_else(|| RulesError::Database(format!("{key} has no value")))
}

/// The whole screen of one agent, read through `conn`.
pub(crate) async fn rules_json(conn: &mut PgConnection, slug: &str) -> Result<Value, RulesError> {
    let agent = registry::agent(slug).ok_or(RulesError::UnknownAgent)?;
    let stored = buzz_db::ss_p6::agent_rules::screen(conn, slug).await?;
    let spot = spot_check_every(conn, slug).await?;

    let stored_levels: Vec<(String, String)> = stored
        .levels
        .as_object()
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_owned())))
                .collect()
        })
        .unwrap_or_default();
    let levels: Vec<Value> = effective_levels(slug, &stored_levels)
        .into_iter()
        .map(|(action, level)| {
            json!({
                "key": action.key,
                "label": action.label,
                "level": level,
                "neverAlone": action.never_alone,
            })
        })
        .collect();
    let mut limits: Vec<Value> = Vec::new();
    for limit in agent.limits {
        // A limit behind a setting shows that setting's value now, never a copy of it.
        let value = match limit.setting {
            Some(setting) => setting_value(conn, setting).await?,
            None => stored.limits.get(limit.key).and_then(Value::as_i64),
        }
        .unwrap_or_else(|| limit.start_value());
        let (min, max) = limit.range();
        limits.push(json!({
            "key": limit.key,
            "label": limit.label,
            "value": value,
            "unit": match limit.unit { Unit::Count => "count", Unit::Cents => "cents" },
            "min": min,
            "max": max,
        }));
    }
    let checks: Vec<Value> = agent
        .checks
        .iter()
        .map(|c| json!({"key": c.key, "label": c.label, "on": true}))
        .collect();
    Ok(json!({
        "agent": slug,
        "version": stored.version,
        "items": stored.items,
        "levels": levels,
        "limits": limits,
        "checks": checks,
        "spotCheckEvery": spot,
        "changes": stored.changes,
    }))
}

async fn get_rules(
    State(state): State<RulesState>,
    me: CurrentAdmin,
    Path(slug): Path<String>,
) -> Result<Json<Value>, Response> {
    require(&me, Permission::SeeHomePipelineNeeds).map_err(IntoResponse::into_response)?;
    let mut conn = state
        .pool
        .acquire()
        .await
        .map_err(|e| RulesError::from(e).into_response())?;
    rules_json(&mut conn, &slug)
        .await
        .map(Json)
        .map_err(IntoResponse::into_response)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PutBody {
    base_version: i32,
    #[serde(default)]
    items: Option<Vec<String>>,
    #[serde(default)]
    levels: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    limits: std::collections::BTreeMap<String, Value>,
    #[serde(default)]
    note: String,
}

async fn put_rules(
    State(state): State<RulesState>,
    me: CurrentAdmin,
    Path(slug): Path<String>,
    body: Bytes,
) -> Response {
    // Who you are, then what you may touch, then what you sent.
    if let Err(e) = require(&me, Permission::ChangeAgentInstructions) {
        return e.into_response();
    }
    if registry::agent(&slug).is_none() {
        return ApiError::not_found().into_response();
    }
    let Ok(body) = serde_json::from_slice::<PutBody>(&body) else {
        return ApiError::bad_request(
            "bad_body",
            "Send {\"baseVersion\": ..., \"items\": [...], \"levels\": {...}, \"limits\": {...}}.",
        )
        .into_response();
    };
    let save = Save {
        base_version: body.base_version,
        items: body.items,
        levels: body.levels.into_iter().collect(),
        limits: body.limits.into_iter().collect(),
        note: body.note,
    };
    match save_and_read(&state, &slug, save, Actor::admin(me.id), me.role).await {
        Ok(json) => Json(json).into_response(),
        Err(e) => e.into_response(),
    }
}

/// One save and the screen as it stands after it, in one transaction.
async fn save_and_read(
    state: &RulesState,
    slug: &str,
    save: Save,
    actor: Actor,
    role: Role,
) -> Result<Value, RulesError> {
    let mut tx = state.pool.begin().await?;
    // A setting behind a limit is saved only by a role that holds what that setting asks for, the
    // one registry's answer, on top of the route's own permission.
    let may_change =
        |def: &SettingDef| (state.setting_permission)(def).is_some_and(|p| role.allows(p));
    super::save_in_tx(&mut tx, slug, save, actor, state.clock.now(), &may_change).await?;
    let out = rules_json(&mut tx, slug).await?;
    tx.commit().await?;
    Ok(out)
}

/// The routes of this module. Every one needs a [`CurrentAdmin`] from the sign-in layer.
pub fn router(state: RulesState) -> Router {
    Router::new()
        .route("/api/ss/agents/{slug}/rules", get(get_rules).put(put_rules))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(state)
}
