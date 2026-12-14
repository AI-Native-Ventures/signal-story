//! `GET /api/ss/agents/problems` and `POST /api/ss/agents/problems/{id}/snooze`.
//!
//! * GET: anyone who may see Home (`SeeHomePipelineNeeds`). The open problems that are not snoozed,
//!   oldest first. Under 20 rows, one indexed read.
//! * POST `{ "minutes": 60 }`: the same permission (hiding a notice changes nothing about the agent).
//!   Hides the notice for 1 to 1,440 minutes; the agent stays stopped. 404 for a problem that is not
//!   open. The change and its `agent.problem_snoozed` line commit together.
//!
//! "Now" is the relay clock (`SharedClock`), never `Utc::now()` or SQL `now()`.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use buzz_core::ss::roles::Permission;
use buzz_db::ss_p6::problems::{self as store, ProblemRow};

use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::p6::SharedClock;
use crate::ss::permission::{require, ApiError, CurrentAdmin};

/// The largest body these routes read.
pub const MAX_BODY_BYTES: usize = 1024;
/// The longest a notice may be hidden: one day.
pub const MAX_SNOOZE_MINUTES: i64 = 1440;

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

fn problem_json(p: &ProblemRow) -> Value {
    json!({
        "id": p.id,
        "agent": p.agent_slug,
        "reason": p.reason,
        "source": p.source,
        "since": rfc3339(p.since),
        "snoozedUntil": p.snoozed_until.map(rfc3339),
        "waitingCount": p.waiting_count,
    })
}

/// `GET /api/ss/agents/problems`.
pub async fn get_problems(
    State(pool): State<PgPool>,
    Extension(clock): Extension<SharedClock>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let mut conn = pool.acquire().await?;
    let rows = store::list_visible(&mut conn, clock.now()).await?;
    Ok(Json(
        json!({"problems": rows.iter().map(problem_json).collect::<Vec<_>>()}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SnoozeBody {
    minutes: i64,
}

/// `POST /api/ss/agents/problems/{id}/snooze`.
pub async fn post_snooze(
    State(pool): State<PgPool>,
    Extension(clock): Extension<SharedClock>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let body: SnoozeBody = serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("bad_body", "Send {\"minutes\": 60}."))?;
    if !(1..=MAX_SNOOZE_MINUTES).contains(&body.minutes) {
        return Err(ApiError {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: "bad_minutes",
            message: "Hide it for 1 to 1,440 minutes.",
        });
    }
    let until = clock.now() + Duration::minutes(body.minutes);
    let mut tx = pool.begin().await?;
    let row = store::snooze(&mut tx, id, until)
        .await?
        .ok_or_else(ApiError::not_found)?;
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(me.id),
            action: "agent.problem_snoozed",
            target: Target::new("agent", &row.agent_slug),
            details: json!({
                "problemId": row.id,
                "reason": row.reason,
                "source": row.source,
                "minutes": body.minutes,
            }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Json(problem_json(&row)))
}
