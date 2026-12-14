//! `GET /api/ss/test-mode` and `PUT /api/ss/test-mode`: the full controls, global and per agent.
//!
//! * GET: anyone who may see Home. `{ "global": false, "agents": { "scout": false, ... } }`.
//! * PUT `{ "global": true, "agents": { "publisher": true } }` (both parts optional, at least one
//!   needed): `ChangeAgentInstructions`, which only the Everything role holds. Every switch that
//!   really changes is written in ONE transaction with its `test_mode.changed` activity line
//!   (`{ scope: "global", from, to }` or `{ scope: "agent", agent, from, to }`), so a save is all
//!   or nothing. A switch already holding the value writes nothing.
//!
//! The switches are the Phase 2 settings (`testmode.global`, `testmode.agent.<slug>`), so the minimal
//! Phase 2 routes and these read and write the same values. The guard reads them for every effect
//! (no cache), so a change takes hold at once on every relay machine.

use std::collections::{BTreeMap, HashMap};

use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};

use buzz_core::ss::jobs::AgentSlug;
use buzz_core::ss::p2_runtime::{testmode_agent_key, ALL_AGENTS, TESTMODE_GLOBAL_KEY};
use buzz_core::ss::roles::Permission;

use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::permission::{require, ApiError, CurrentAdmin};
use crate::ss::settings::{self, SettingError};

/// The largest body this route reads.
pub const MAX_BODY_BYTES: usize = 2 * 1024;

fn setting_error(e: SettingError) -> ApiError {
    match e {
        SettingError::Database(e) => e.into(),
        SettingError::Activity(e) => e.into(),
        other => {
            tracing::error!(error = %other, "test mode setting failed");
            ApiError::internal()
        }
    }
}

/// Every switch, in one grouped read: (global, agents in board order). One statement with a
/// primary key probe per key (the same probe `settings::get_conn` makes), not one query per
/// agent. A key with no stored row reads its default, `false`.
async fn read_all(conn: &mut PgConnection) -> Result<(bool, Vec<(AgentSlug, bool)>), ApiError> {
    let mut keys: Vec<String> = Vec::with_capacity(ALL_AGENTS.len() + 1);
    keys.push(TESTMODE_GLOBAL_KEY.to_owned());
    for agent in ALL_AGENTS {
        keys.push(testmode_agent_key(agent).to_owned());
    }
    let rows = buzz_db::ss_p6::rules_settings::latest_many(&mut *conn, &keys)
        .await
        .map_err(ApiError::from)?;
    let by_key: HashMap<&str, bool> = rows
        .iter()
        .map(|(key, _, value)| (key.as_str(), value.as_bool().unwrap_or(false)))
        .collect();
    let on = |key: &str| by_key.get(key).copied().unwrap_or(false);
    let agents = ALL_AGENTS
        .iter()
        .map(|agent| (*agent, on(testmode_agent_key(*agent))))
        .collect();
    Ok((on(TESTMODE_GLOBAL_KEY), agents))
}

fn view(global: bool, agents: &[(AgentSlug, bool)]) -> Value {
    let by_agent: serde_json::Map<String, Value> = agents
        .iter()
        .map(|(agent, on)| (agent.as_str().to_owned(), json!(on)))
        .collect();
    json!({"global": global, "agents": by_agent})
}

/// `GET /api/ss/test-mode`.
pub async fn get_test_mode(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let mut conn = pool.acquire().await?;
    let (global, agents) = read_all(&mut conn).await?;
    Ok(Json(view(global, &agents)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PutBody {
    global: Option<bool>,
    agents: Option<BTreeMap<String, bool>>,
}

/// `PUT /api/ss/test-mode`.
pub async fn put_test_mode(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    let body: PutBody = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request(
            "bad_body",
            "Send {\"global\": true} or {\"agents\": {\"publisher\": true}}.",
        )
    })?;
    if body.global.is_none() && body.agents.as_ref().is_none_or(BTreeMap::is_empty) {
        return Err(ApiError::bad_request(
            "bad_body",
            "Send {\"global\": true} or {\"agents\": {\"publisher\": true}}.",
        ));
    }
    let mut agent_changes = Vec::new();
    for (slug, on) in body.agents.iter().flatten() {
        let agent = AgentSlug::parse(slug).ok_or(ApiError {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: "unknown_agent",
            message: "That is not one of the seven agents.",
        })?;
        agent_changes.push((agent, *on));
    }

    let mut tx = pool.begin().await?;
    if let Some(to) = body.global {
        change(
            &mut tx,
            &me,
            TESTMODE_GLOBAL_KEY,
            json!({"scope": "global"}),
            to,
        )
        .await?;
    }
    for (agent, to) in agent_changes {
        change(
            &mut tx,
            &me,
            testmode_agent_key(agent),
            json!({"scope": "agent", "agent": agent.as_str()}),
            to,
        )
        .await?;
    }
    let (global, agents) = read_all(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(view(global, &agents)))
}

/// Change one switch (a no-op when it already holds `to`) and log `test_mode.changed`.
async fn change(
    tx: &mut PgConnection,
    me: &CurrentAdmin,
    key: &'static str,
    scope: Value,
    to: bool,
) -> Result<(), ApiError> {
    // The value replaced is read under the key's lock, so two changes at once log a true "from".
    let changed = settings::change_conn(&mut *tx, key, json!(to), Actor::admin(me.id))
        .await
        .map_err(setting_error)?;
    if !changed.applied {
        return Ok(());
    }
    let mut details = scope;
    if let Some(map) = details.as_object_mut() {
        map.insert(
            "from".to_owned(),
            json!(changed.from.as_bool().unwrap_or(false)),
        );
        map.insert("to".to_owned(), json!(to));
    }
    let target_id = details["agent"].as_str().unwrap_or("global").to_owned();
    activity::record(
        &mut *tx,
        Entry {
            actor: Actor::admin(me.id),
            action: "test_mode.changed",
            target: Target::new("test_mode", target_id),
            details,
        },
    )
    .await?;
    Ok(())
}
