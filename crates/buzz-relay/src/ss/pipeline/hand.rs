//! Moving a card by hand: `POST /api/ss/pipeline/move` and `POST /api/ss/leads/{id}/lost`.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use buzz_core::ss::roles::Permission;
use buzz_core::ss::stage::{self, Stage};
use buzz_db::ss_stage_events;

use crate::ss::leads::conflict;
use crate::ss::permission::{require, ApiError, CurrentAdmin};

use super::moves::{move_with, Evidence, Move, MoveActor, MoveError, MoveOptions, StageEvent};
use super::PipelineState;

/// The longest reason a lead can be lost for.
const MAX_REASON_CHARS: usize = 200;

// ---- moving by hand --------------------------------------------------------------------------

/// A move the board refuses, or fails, as the route answers it.
pub(super) enum MoveFailure {
    Api(ApiError),
    Stale(Stage),
    Rule(stage::MoveError),
}

impl From<ApiError> for MoveFailure {
    fn from(e: ApiError) -> Self {
        MoveFailure::Api(e)
    }
}

impl From<sqlx::Error> for MoveFailure {
    fn from(e: sqlx::Error) -> Self {
        MoveFailure::Api(e.into())
    }
}

impl From<MoveError> for MoveFailure {
    fn from(e: MoveError) -> Self {
        match e {
            MoveError::Rule(rule) => MoveFailure::Rule(rule),
            MoveError::Stale { current } => MoveFailure::Stale(current),
            MoveError::NotFound => MoveFailure::Api(ApiError::not_found()),
            other => {
                tracing::error!(error = %other, "signal story card move failed");
                MoveFailure::Api(ApiError::internal())
            }
        }
    }
}

impl IntoResponse for MoveFailure {
    fn into_response(self) -> Response {
        match self {
            MoveFailure::Api(e) => e.into_response(),
            MoveFailure::Stale(current) => conflict(
                "stage_changed",
                "Someone moved this card. Look at it again.",
                json!({ "currentStage": current }),
            ),
            MoveFailure::Rule(rule) => {
                let (code, message) = match rule {
                    stage::MoveError::PayingNeedsPayment => (
                        "paying_needs_payment",
                        "A card moves to Paying when the payment arrives.",
                    ),
                    stage::MoveError::PayingIsOwnedByBilling => (
                        "paying_is_owned_by_billing",
                        "A paying client leaves Paying through billing.",
                    ),
                    stage::MoveError::SameStage => ("same_stage", "The card is already there."),
                };
                conflict(code, message, json!({}))
            }
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct MoveBody {
    business_id: Uuid,
    to: Stage,
    expected_from: Stage,
}

pub(super) async fn move_card(
    State(state): State<PipelineState>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Json<Value>, MoveFailure> {
    require(&me, Permission::ApproveDailyList)?;
    let body: MoveBody = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request(
            "bad_body",
            "Send businessId, to and expectedFrom (stage names like offer_sent).",
        )
    })?;
    let mut tx = state.pool.begin().await?;
    let event = move_with(
        &mut tx,
        Move {
            business: body.business_id,
            to: body.to,
            expected_from: body.expected_from,
            actor: MoveActor::Admin(me.id),
            evidence: Evidence::manual(),
        },
        MoveOptions::default(),
        &state.hooks,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(event_view(&event)))
}

fn event_view(event: &StageEvent) -> Value {
    json!({
        "stage": event.to,
        "event": {
            "id": event.id,
            "businessId": event.business,
            "from": event.from,
            "to": event.to,
            "at": event.at,
        },
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LostBody {
    reason: String,
}

pub(super) async fn mark_lost(
    State(state): State<PipelineState>,
    me: CurrentAdmin,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, MoveFailure> {
    require(&me, Permission::ApproveDailyList)?;
    let id = Uuid::parse_str(&id).map_err(|_| ApiError::not_found())?;
    let body: LostBody = serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("bad_body", "Send {\"reason\": ...}."))?;
    let reason = body.reason.trim().to_owned();
    if reason.is_empty() || reason.chars().count() > MAX_REASON_CHARS {
        return Err(ApiError {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: "reason_required",
            message: "Say why the lead is lost.",
        }
        .into());
    }
    let mut tx = state.pool.begin().await?;
    // The lead is lost from wherever it is now: read the stage under the card's lock.
    let stored = ss_stage_events::lock_card(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let current = Stage::parse(&stored).ok_or_else(ApiError::internal)?;
    let event = move_with(
        &mut tx,
        Move {
            business: id,
            to: Stage::Lost,
            expected_from: current,
            actor: MoveActor::Admin(me.id),
            evidence: Evidence::manual(),
        },
        MoveOptions {
            lost_reason: Some(reason),
        },
        &state.hooks,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(event_view(&event)))
}
