//! The seven agents: list them and give them their home computer.
//!
//! * `GET /api/ss/agents`: the seven agents in board order (Everything, Run the day: anyone who
//!   may see Home).
//! * `POST /api/ss/agents/home` `{ computerId }`: set `home_computer_id` on all seven agents,
//!   but only while none of them has a home. When one already has, the answer is
//!   `409 agents_have_a_home` and nothing changes: the computer stands by. Needs
//!   `ChangeAgentInstructions` (what the computers do).
//!
//! The seven rows are locked (`SELECT ... FOR UPDATE`) before they are read, so two computers
//! that both ask to be home run one after the other and the second one sees the first one's
//! result and gets the 409. The change and its `agents.home_set` activity line commit together.
//!
//! Nothing about an agent is hardcoded here: the runner (`claude_code` or `codex`), the model,
//! where it runs (`mac` or `cloud`) and the daily cap are columns, shown as stored.
//!
//! Cost shape (7 rows): the list is one statement joining the 7 agents to their home computer and
//! owner by primary key; setting the home is one lock read of 7 rows, one primary key probe, one
//! update of 7 rows and one activity insert.

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{FromRow, PgPool};
use uuid::Uuid;

use buzz_core::ss::roles::Permission;

use super::activity::{self, Actor, Entry, Target};
use super::computers::AGENT_ORDER;
use super::permission::{require, ApiError, CurrentAdmin};

/// The largest request body an agent route reads.
const MAX_BODY_BYTES: usize = 4 * 1024;

/// The agents already have a home computer.
fn agents_have_a_home() -> ApiError {
    ApiError {
        status: StatusCode::CONFLICT,
        code: "agents_have_a_home",
        message: "The agents already have a home computer. This one stands by.",
    }
}

/// There are no agent rows to home: the first admin was never set up.
fn agents_not_set_up() -> ApiError {
    ApiError {
        status: StatusCode::CONFLICT,
        code: "agents_not_set_up",
        message: "The agents are not set up yet, so there is nothing to give a home.",
    }
}

#[derive(Debug, FromRow)]
struct AgentRow {
    slug: String,
    owner_admin_id: Uuid,
    owner_name: Option<String>,
    runs_on: String,
    home_computer_id: Option<Uuid>,
    home_computer_name: Option<String>,
    runner: String,
    model: Option<String>,
    daily_job_cap: i32,
    status: String,
}

async fn list_agents(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let order: Vec<String> = AGENT_ORDER.iter().map(|s| (*s).to_owned()).collect();
    let rows: Vec<AgentRow> = sqlx::query_as(
        "SELECT a.slug, a.owner_admin_id, o.name AS owner_name, a.runs_on, a.home_computer_id, \
                c.name AS home_computer_name, a.runner, a.model, a.daily_job_cap, a.status \
         FROM ss_agents a \
         LEFT JOIN ss_computers c ON c.id = a.home_computer_id \
         LEFT JOIN ss_admins o ON o.id = a.owner_admin_id \
         ORDER BY array_position($1::text[], a.slug)",
    )
    .bind(order)
    .fetch_all(&pool)
    .await?;
    let agents: Vec<Value> = rows
        .iter()
        .map(|a| {
            json!({
                "slug": a.slug,
                "ownerAdminId": a.owner_admin_id,
                "ownerName": a.owner_name,
                "runsOn": a.runs_on,
                "homeComputerId": a.home_computer_id,
                "homeComputerName": a.home_computer_name,
                "runner": a.runner,
                "model": a.model,
                "dailyJobCap": a.daily_job_cap,
                "status": a.status,
            })
        })
        .collect();
    Ok(Json(json!({ "agents": agents })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct HomeBody {
    computer_id: Uuid,
}

async fn set_home(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    let body: HomeBody = serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("bad_body", "Send {\"computerId\": ...}."))?;

    let mut tx = pool.begin().await?;
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM ss_computers WHERE id = $1")
        .bind(body.computer_id)
        .fetch_optional(&mut *tx)
        .await?;
    let name = name.ok_or_else(ApiError::not_found)?;

    // Lock all seven rows, then read them: a second caller waits here and then sees the result.
    let homes: Vec<Option<Uuid>> =
        sqlx::query_scalar("SELECT home_computer_id FROM ss_agents ORDER BY slug FOR UPDATE")
            .fetch_all(&mut *tx)
            .await?;
    if homes.is_empty() {
        // No agents exist yet (the first admin was never set up): there is nothing to home.
        return Err(agents_not_set_up());
    }
    if homes.iter().any(Option::is_some) {
        return Err(agents_have_a_home());
    }
    let moved = sqlx::query("UPDATE ss_agents SET home_computer_id = $1")
        .bind(body.computer_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(me.id),
            action: "agents.home_set",
            target: Target::new("computer", body.computer_id),
            details: json!({"computerName": name, "agents": moved}),
        },
    )
    .await?;
    // A home that already has an AI report starts the AI account's checks.
    super::connections::ai_account::wake(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(json!({
        "homeComputerId": body.computer_id,
        "agents": moved,
    })))
}

/// The agent routes. Every one needs a [`CurrentAdmin`] from the sign-in layer.
pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/api/ss/agents", get(list_agents))
        .route("/api/ss/agents/home", post(set_home))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(pool)
}
