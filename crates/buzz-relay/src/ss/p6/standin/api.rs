//! `GET /api/ss/standin`: what the People screen shows under "When nobody approves in time".
//!
//! Who the stand-in is (and whether they still qualify), the four rules as they are set, that money
//! always waits for the owner, how many approvals are handed over and the newest runs. Only an admin
//! who sees the People screen (Everything) reads it.
//!
//! Cost: a few setting reads by primary key, one admin read, one count of open hand-overs and the
//! newest ten runs: all keyed or tiny.

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use chrono::SecondsFormat;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use buzz_core::ss::roles::Permission;
use buzz_db::ss_p6::standin as store;

use super::validate::STAND_IN_KEY;
use crate::ss::permission::{require, ApiError, CurrentAdmin};

async fn setting(conn: &mut sqlx::PgConnection, key: &str) -> Result<Value, ApiError> {
    Ok(crate::ss::p6::trust::setting_value(conn, key).await?)
}

async fn get_standin(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ConnectAccountsInviteAdmins)?;
    let mut conn = pool.acquire().await?;
    let stored = setting(&mut conn, STAND_IN_KEY).await?;
    let named = stored.as_str().and_then(|t| Uuid::parse_str(t).ok());
    let stand_in = match named {
        Some(id) => store::admin(&mut conn, id).await?.map(|row| (id, row)),
        None => None,
    };
    // A stand-in who was demoted or removed after being named no longer acts: say so.
    let qualifies = match &stand_in {
        Some((_, row)) => {
            super::validate::named_stand_in(&mut conn).await?.is_some() && row.status == "active"
        }
        None => false,
    };
    let runs = store::recent_runs(&mut conn, 10).await?;
    let open = store::open_handoff_count(&mut conn).await?;
    let after = setting(&mut conn, "people.stand_in_after_minutes").await?;
    let list_deadline = setting(&mut conn, "stand_in.daily_list_deadline_minute").await?;
    let list_send = setting(&mut conn, "stand_in.daily_list_send").await?;
    let posts_day = setting(&mut conn, "stand_in.posts_deadline_day").await?;
    let posts_deadline = setting(&mut conn, "stand_in.posts_deadline_minute").await?;
    let posts_schedule = setting(&mut conn, "stand_in.posts_schedule").await?;
    Ok(Json(json!({
        "standIn": stand_in.as_ref().map(|(id, row)| json!({
            "id": id,
            "name": row.name,
            "role": row.role,
            "canApprove": qualifies,
        })),
        "afterMinutes": after,
        "dailyList": {"deadlineMinute": list_deadline, "send": list_send},
        "posts": {"deadlineDay": posts_day, "deadlineMinute": posts_deadline, "schedule": posts_schedule},
        "moneyWaits": true,
        "handedOver": {"open": open},
        "runs": runs.iter().map(|r| json!({
            "kind": r.kind,
            "dueOn": r.due_on.to_string(),
            "outcome": r.outcome,
            "at": r.at.to_rfc3339_opts(SecondsFormat::Secs, true),
        })).collect::<Vec<_>>(),
    })))
}

/// The stand-in routes.
pub(super) fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/api/ss/standin", get(get_standin))
        .with_state(pool)
}
