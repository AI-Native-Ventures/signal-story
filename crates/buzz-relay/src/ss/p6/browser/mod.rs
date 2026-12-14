//! Phase 6 browser (the agent browser: approvals, hand-over, history and sites).
//!
//! This task (P6-T25) fills two parts of it:
//!
//! * [`sites`]: the Sites and sign-ins board (`/api/ss/browser/sites`, a site's health report from
//!   the Mac, and the trust scope).
//! * [`rules_api`]: the Rules board (`/api/ss/browser/rules`: the pace, proof and address settings,
//!   and the eight golden rows, read only).
//!
//! No table or column of the browser holds a secret. The Mac keeps every sign-in, locked, on its
//! own computer; the server learns only who it is signed in as and one health word.
//!
//! Every admin write needs `ChangeAgentInstructions` and writes an activity line in the same
//! transaction as the change.

use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde_json::{json, Value};
use sqlx::PgPool;

use crate::ss::activity::ActivityError;
use crate::ss::permission::ApiError;
use crate::ss::settings::SettingError;

/// What the browser is doing now (P6-T26).
pub mod now;
/// How long a step's picture is kept.
pub mod proof;
/// The purge of expired pictures.
pub mod purge;
/// Browser rules endpoints (pace, proof, address) and the golden table.
pub mod rules_api;
/// Runs: start, finish, history, take over, pause.
pub mod runs;
/// Sites, per-site trust and the Mac's health report.
pub mod sites;
/// Steps and the pace the server enforces on them.
pub mod steps;

/// The activity actions this area writes (settings changes write `setting.changed`).
pub const ACTIONS: [&str; 4] = [
    "browser.site_added",
    "browser.site_changed",
    "browser.site_health_changed",
    "browser.trust_scope_changed",
];

/// The activity actions the run routes write (P6-T26).
pub const RUN_ACTIONS: [&str; 3] = [
    "browser.run_paused",
    "browser.run_resumed",
    "browser.run_taken_over",
];

/// The largest body a browser route reads.
const MAX_BODY_BYTES: usize = 4 * 1024;

/// What a browser route answers when it refuses.
#[derive(Debug)]
pub enum BrowserError {
    /// A refusal the Phase 1 routes share (401, 403, 404, 400, 500).
    Api(ApiError),
    /// 422: the request was understood and is not allowed, with a code the screen can read.
    Unprocessable {
        /// Short machine code, for example `gap_order`.
        code: &'static str,
        /// Plain words.
        message: &'static str,
        /// More fields for the body (for example the range).
        extra: Value,
    },
    /// 409: the thing already exists.
    Conflict {
        /// Short machine code.
        code: &'static str,
        /// Plain words.
        message: &'static str,
    },
}

impl BrowserError {
    /// A 422 with no extra fields.
    pub fn unprocessable(code: &'static str, message: &'static str) -> Self {
        Self::Unprocessable {
            code,
            message,
            extra: json!({}),
        }
    }
}

impl From<ApiError> for BrowserError {
    fn from(e: ApiError) -> Self {
        Self::Api(e)
    }
}

impl From<sqlx::Error> for BrowserError {
    fn from(e: sqlx::Error) -> Self {
        Self::Api(e.into())
    }
}

impl From<ActivityError> for BrowserError {
    fn from(e: ActivityError) -> Self {
        Self::Api(e.into())
    }
}

impl From<SettingError> for BrowserError {
    fn from(e: SettingError) -> Self {
        match e {
            SettingError::OutOfRange { min, max, .. } => Self::Unprocessable {
                code: "out_of_range",
                message: "That number is outside the allowed range.",
                extra: json!({"min": min, "max": max}),
            },
            SettingError::TypeMismatch { .. } => {
                Self::unprocessable("wrong_type", "That is not the kind of value this holds.")
            }
            SettingError::Stale { .. }
            | SettingError::UnknownKey(_)
            | SettingError::Rejected { .. } => {
                tracing::error!(error = %e, "browser rules setting error");
                Self::Api(ApiError::internal())
            }
            SettingError::Database(e) => Self::Api(e.into()),
            SettingError::Activity(e) => Self::Api(e.into()),
        }
    }
}

impl IntoResponse for BrowserError {
    fn into_response(self) -> Response {
        match self {
            Self::Api(e) => e.into_response(),
            Self::Unprocessable {
                code,
                message,
                extra,
            } => {
                let mut body = json!({"error": code, "message": message});
                if let (Some(map), Some(more)) = (body.as_object_mut(), extra.as_object()) {
                    map.extend(more.clone());
                }
                (StatusCode::UNPROCESSABLE_ENTITY, Json(body)).into_response()
            }
            Self::Conflict { code, message } => (
                StatusCode::CONFLICT,
                Json(json!({"error": code, "message": message})),
            )
                .into_response(),
        }
    }
}

/// The admin routes of this area.
pub fn routes(pool: PgPool) -> Router {
    Router::new()
        .route(
            "/api/ss/browser/sites",
            get(sites::get_sites).post(sites::post_site),
        )
        .route("/api/ss/browser/sites/{id}", put(sites::put_site))
        .route(
            "/api/ss/browser/sites/{id}/health",
            post(sites::post_health),
        )
        .route("/api/ss/browser/trust-scope", put(sites::put_trust_scope))
        .route(
            "/api/ss/browser/rules",
            get(rules_api::get_rules).put(rules_api::put_rules),
        )
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(pool.clone())
        .merge(run_routes(pool))
}

/// The run routes (P6-T26): the Mac's start, steps and finish, and the admin's reads, take-over and
/// pause. Their own body limit: a start carries a typed plan.
fn run_routes(pool: PgPool) -> Router {
    Router::new()
        .route("/api/ss/browser/now", get(now::get_now))
        .route(
            "/api/ss/browser/runs",
            get(runs::get_runs).post(runs::post_run),
        )
        .route("/api/ss/browser/runs/{id}", get(runs::get_run))
        .route("/api/ss/browser/runs/{id}/steps", post(steps::post_step))
        .route("/api/ss/browser/runs/{id}/finish", post(runs::post_finish))
        .route(
            "/api/ss/browser/runs/{id}/take-over",
            post(runs::post_take_over),
        )
        .route("/api/ss/browser/runs/{id}/pause", post(runs::post_pause))
        .layer(DefaultBodyLimit::max(runs::MAX_BODY_BYTES))
        .with_state(pool)
}
