//! `GET /api/ss/budgets` and `PUT /api/ss/budgets/{agent}`.
//!
//! * GET: anyone who may see Home (`SeeHomePipelineNeeds`). The seven agents with their window
//!   text, On switch, daily cap and jobs today and this month, plus the totals. One grouped read.
//! * PUT `{ "dailyJobCap": 90, "on": true }`: `ChangeAgentInstructions` (an agent's budget stays
//!   with an admin, like its instructions). The agent row is locked, the cap and switch change,
//!   and the `agent.budget_changed` line commits with them. A change that changes nothing writes
//!   nothing. Raising the cap clears the agent's open near-cap and capped alerts: the stop is over.
//!
//! The page's "today", the month and every time a change stamps come from the relay clock in the
//! router (`SharedClock`), never `Utc::now()` or SQL `now()`; `admit` takes `now` from its caller.

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::Extension;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;

use buzz_core::ss::roles::Permission;
use buzz_db::ss_p6::budgets as store;

use super::usage::{self, BOARD_ORDER};
use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::p6::SharedClock;
use crate::ss::permission::{require, ApiError, CurrentAdmin};

/// The most jobs a day an admin may allow one agent.
pub const MAX_DAILY_CAP: i32 = 10_000;
/// The largest body a budget route reads.
pub const MAX_BODY_BYTES: usize = 1024;

fn cap_out_of_range() -> ApiError {
    ApiError {
        status: StatusCode::UNPROCESSABLE_ENTITY,
        code: "cap_out_of_range",
        message: "A daily cap is a whole number from 0 to 10,000.",
    }
}

/// `GET /api/ss/budgets`.
pub async fn get_budgets(
    State(pool): State<PgPool>,
    Extension(clock): Extension<SharedClock>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let mut conn = pool.acquire().await?;
    let page = usage::page(&mut conn, clock.now()).await.map_err(|e| {
        tracing::error!(error = %e, "budgets page setting error");
        ApiError::internal()
    })?;
    Ok(Json(page))
}

/// The body of `PUT /api/ss/budgets/{agent}`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PutBudget {
    /// Jobs a day the agent may run.
    daily_job_cap: i64,
    /// The On switch.
    on: bool,
}

/// `PUT /api/ss/budgets/{agent}`.
pub async fn put_budget(
    State(pool): State<PgPool>,
    Extension(clock): Extension<SharedClock>,
    me: CurrentAdmin,
    Path(agent): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    if !BOARD_ORDER.contains(&agent.as_str()) {
        return Err(ApiError::not_found());
    }
    if body.len() > MAX_BODY_BYTES {
        return Err(ApiError::bad_request("bad_body", "That body is too large."));
    }
    let body: PutBudget = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request("bad_body", "Send {\"dailyJobCap\": 90, \"on\": true}.")
    })?;
    let cap = i32::try_from(body.daily_job_cap)
        .ok()
        .filter(|c| (0..=MAX_DAILY_CAP).contains(c))
        .ok_or_else(cap_out_of_range)?;

    let mut tx = pool.begin().await?;
    let before = store::change_budget(&mut tx, &agent, cap, body.on)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let changed = before.daily_job_cap != cap || before.is_on != body.on;
    if changed {
        if cap > before.daily_job_cap {
            store::clear_agent_alerts(&mut tx, &agent, clock.now()).await?;
        }
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: "agent.budget_changed",
                target: Target::new("agent", &agent),
                details: json!({
                    "from": {"dailyJobCap": before.daily_job_cap, "on": before.is_on},
                    "to": {"dailyJobCap": cap, "on": body.on},
                }),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(
        json!({"agent": agent, "dailyJobCap": cap, "on": body.on}),
    ))
}

/// The body limit every route of this area shares.
pub fn body_limit() -> DefaultBodyLimit {
    DefaultBodyLimit::max(MAX_BODY_BYTES)
}
