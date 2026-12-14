//! The language routes.
//!
//! * `GET /api/ss/languages/summary`: `{"french": {"approved": 5, "total": 7}}`, the "5 of 7" the
//!   Messages settings screen shows. Needs `SeeHomePipelineNeeds`.
//! * `GET /api/ss/threads/{id}/gloss?messageIds=a,b,c`: the English reading of up to 50 messages
//!   of a thread, each with its original: `[{messageId, original, english, sameAsOriginal}]`.
//!   Needs `SeeHomePipelineNeeds`, like reading the thread.
//!
//! The switch `messages.read_english_with_original` is changed through the Phase 1 settings route,
//! `PUT /api/ss/settings/messages.read_english_with_original`. There is no other route here that
//! changes anything, and none that changes a person's language.

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use buzz_core::ss::roles::Permission;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::gloss::{self, GlossError, MAX_IDS};
use super::templates::{SyncedTemplates, TemplateRegistry};
use super::{LangState, LanguageError};
use crate::ss::permission::{require, ApiError, CurrentAdmin};

fn from_language(e: LanguageError) -> ApiError {
    tracing::error!(error = %e, "language read failed");
    ApiError::internal()
}

fn from_gloss(e: GlossError) -> ApiError {
    match e {
        GlossError::BadCount => ApiError {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: "bad_message_ids",
            message: "Ask for between 1 and 50 messages at a time.",
        },
        GlossError::BadText | GlossError::NoSuchMessage => ApiError::not_found(),
        GlossError::Language(e) => from_language(e),
        GlossError::Database(e) => {
            tracing::error!(error = %e, "gloss read failed");
            ApiError::internal()
        }
    }
}

async fn summary(
    State(state): State<LangState>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let counts = SyncedTemplates::new(state.pool.clone())
        .french_summary()
        .await
        .map_err(from_language)?;
    Ok(Json(json!({
        "french": {"approved": counts.approved, "total": counts.total}
    })))
}

#[derive(Debug, Deserialize)]
struct GlossQuery {
    #[serde(rename = "messageIds")]
    message_ids: Option<String>,
}

async fn thread_gloss(
    State(state): State<LangState>,
    me: CurrentAdmin,
    Path(thread_id): Path<Uuid>,
    Query(query): Query<GlossQuery>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let text = query.message_ids.unwrap_or_default();
    let mut ids = Vec::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        // Refuse a long list before parsing every part of it.
        if ids.len() > MAX_IDS {
            break;
        }
        ids.push(Uuid::parse_str(part).map_err(|_| {
            ApiError::bad_request("bad_message_ids", "messageIds must be message ids.")
        })?);
    }
    let items = gloss::read(&state.pool, state.source.as_ref(), thread_id, &ids)
        .await
        .map_err(from_gloss)?;
    let out: Vec<Value> = items
        .into_iter()
        .map(|item| {
            json!({
                "messageId": item.message_id,
                "original": item.original,
                "english": item.english,
                "sameAsOriginal": item.same_as_original,
            })
        })
        .collect();
    Ok(Json(Value::Array(out)))
}

/// The routes of this area. Every one needs a [`CurrentAdmin`] from the sign-in layer.
pub fn router(state: LangState) -> Router {
    Router::new()
        .route("/api/ss/languages/summary", get(summary))
        .route("/api/ss/threads/{id}/gloss", get(thread_gloss))
        .with_state(state)
}
