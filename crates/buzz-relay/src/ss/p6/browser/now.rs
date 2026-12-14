//! `GET /api/ss/browser/now`: what the agents' browser is doing right now.
//!
//! The runs that are open, newest first (at most one for each site), each with its last ten steps.
//! Anyone who may see Home reads it. Cost shape: one read of the open-run index joined to the sites,
//! and one windowed read of the steps of those runs (a primary key range for each, at most ten rows
//! kept for each).

use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use sqlx::PgPool;

use buzz_core::ss::roles::Permission;
use buzz_db::ss_p6::browser_runs as store;

use super::runs::{run_json, step_json, RunError};
use crate::ss::permission::{require, CurrentAdmin};

/// The steps shown for each open run.
const STEPS_SHOWN: i64 = 10;

/// `GET /api/ss/browser/now`.
pub async fn get_now(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
) -> Result<Json<Value>, RunError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let mut conn = pool.acquire().await?;
    let runs = store::list_open(&mut conn).await?;
    let ids: Vec<_> = runs.iter().map(|r| r.run.id).collect();
    let steps = store::steps_of_runs(&mut conn, &ids, STEPS_SHOWN).await?;
    let out: Vec<Value> = runs
        .iter()
        .map(|r| {
            let mut one = run_json(&r.run, Some(&r.site_label));
            one["steps"] = json!(steps
                .iter()
                .filter(|s| s.run_id == r.run.id)
                .map(step_json)
                .collect::<Vec<_>>());
            one
        })
        .collect();
    Ok(Json(json!({"runs": out})))
}
