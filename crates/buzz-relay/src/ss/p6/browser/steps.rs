//! `POST /api/ss/browser/runs/{id}/steps`: the Mac says what it is about to do, the server decides.
//!
//! The body is `{ "label", "kind"?, "at"?, "handedOver"?, "proofMediaId"? }`. The kind is one of
//! `read`, `fill`, `post`, `change`, `delete`, `buy`, `hand_over`, `other` (default `other`, or
//! `hand_over` for a step that handed over).
//!
//! * The four ACTION kinds (`post`, `change`, `delete`, `buy`) are paced by the server with the one
//!   rule `ss_p6_rules::browser::pace`: 403 `outside_hours` outside `browser.work_from_minute` to
//!   `browser.work_to_minute` (Johannesburg), 429 `hourly_limit` when the site's hourly limit is
//!   used up, 429 `pace_wait` with `retryAfterSeconds` before the gap since the last action is over.
//!   A handed-over flag only changes who acts, never the pace: an action kind that hands the tab
//!   over passes the same three checks (R209).
//!   The gap for a run is `gap_for(run id, browser.gap_min_minutes, browser.gap_max_minutes)`. The
//!   pace reads the SERVER's time, never the Mac's `at` (the Mac cannot move its own pace); `at` is
//!   kept as `reported_at`. A refused step writes nothing.
//! * A step that handed the tab over keeps no picture: a proof id on it is `422 no_proof_on_handover`
//!   (and the table refuses it too). A hand-over step moves the run to `handed_over`.
//! * A run that is over, paused or taken by an admin takes no step: 409 `run_finished`,
//!   `run_paused`, `run_taken_over`.
//!
//! Cost shape: the run row (locked), five setting probes, the site row, two probes of the action
//! index, one probe for the next number, one insert. Nothing scans.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use buzz_core::ss::roles::Permission;
use buzz_db::ss_p6::browser_runs::{self as store, ACTION_KINDS, STEP_KINDS};
use ss_p6_rules::browser::{gap_for, pace, Pace, Refusal, Window};

use super::proof::proof_expiry;
use super::runs::{parse_body, rfc3339, step_json, RunError};
use crate::ss::p6::SharedClock;
use crate::ss::permission::{require, ApiError, CurrentAdmin};
use crate::ss::settings;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct StepBody {
    label: String,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    at: Option<DateTime<Utc>>,
    #[serde(default)]
    handed_over: bool,
    #[serde(default)]
    proof_media_id: Option<Uuid>,
}

async fn int_setting(conn: &mut PgConnection, key: &str) -> Result<i64, RunError> {
    Ok(settings::get_conn(&mut *conn, key)
        .await?
        .as_i64()
        .unwrap_or(0))
}

async fn bool_setting(conn: &mut PgConnection, key: &str) -> Result<bool, RunError> {
    Ok(settings::get_conn(&mut *conn, key)
        .await?
        .as_bool()
        .unwrap_or(false))
}

fn minutes(value: i64) -> u32 {
    u32::try_from(value.clamp(0, 1440)).unwrap_or(0)
}

/// `POST /api/ss/browser/runs/{id}/steps`.
pub async fn post_step(
    State(pool): State<PgPool>,
    Extension(clock): Extension<SharedClock>,
    me: CurrentAdmin,
    Path(run_id): Path<Uuid>,
    body: Bytes,
) -> Result<Json<Value>, RunError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let body: StepBody = parse_body(
        &body,
        "Send {\"label\": ..., \"kind\": ..., \"handedOver\": ...}.",
    )?;
    let label = body.label.trim();
    if label.is_empty() || label.chars().count() > 200 {
        return Err(RunError::unprocessable(
            "bad_label",
            "Say what the step is in 1 to 200 characters.",
        ));
    }
    let kind = match body.kind.as_deref() {
        Some(kind) if STEP_KINDS.contains(&kind) => kind,
        Some(_) => {
            return Err(RunError::unprocessable(
                "bad_kind",
                "That is not a kind of step.",
            ))
        }
        None if body.handed_over => "hand_over",
        None => "other",
    };
    // A hand-over step is a hand-over whichever way it says so.
    let handed_over = body.handed_over || kind == "hand_over";
    if handed_over && body.proof_media_id.is_some() {
        return Err(RunError::unprocessable(
            "no_proof_on_handover",
            "A step that hands the tab over keeps no picture.",
        ));
    }

    let now = clock.now();
    let mut tx = pool.begin().await?;
    let run = store::run_for_update(&mut tx, run_id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if run.ended_at.is_some() {
        return Err(RunError::conflict(
            "run_finished",
            "This run is already over.",
        ));
    }
    // A taken-over run may also still be marked paused; the take-over is why no step is allowed.
    if run.taken_over_at.is_some() {
        return Err(RunError::conflict(
            "run_taken_over",
            "Someone has taken this tab.",
        ));
    }
    if run.paused_at.is_some() {
        return Err(RunError::conflict("run_paused", "This run is paused."));
    }

    if ACTION_KINDS.contains(&kind) {
        let gap_min = minutes(int_setting(&mut tx, "browser.gap_min_minutes").await?);
        let gap_max = minutes(int_setting(&mut tx, "browser.gap_max_minutes").await?);
        let window = Window {
            start_minute: minutes(int_setting(&mut tx, "browser.work_from_minute").await?),
            end_minute: minutes(int_setting(&mut tx, "browser.work_to_minute").await?),
        };
        let site = store::site_pace(&mut tx, &run.site_id)
            .await?
            .ok_or_else(ApiError::not_found)?;
        let (last, count) = store::action_pace(&mut tx, &run.site_id, now).await?;
        let answer = pace(
            now,
            last,
            gap_for(run.id, gap_min, gap_max),
            window,
            u32::try_from(count).unwrap_or(u32::MAX),
            site.hourly_limit.and_then(|n| u32::try_from(n).ok()),
            false,
        );
        match answer {
            Pace::Allow => {}
            Pace::Wait { secs } => {
                return Err(RunError::Body(
                    StatusCode::TOO_MANY_REQUESTS,
                    json!({
                        "error": "pace_wait",
                        "message": "Wait before the next one.",
                        "retryAfterSeconds": secs,
                    }),
                ))
            }
            Pace::Refuse(Refusal::OutsideHours) => {
                return Err(RunError::with(
                    StatusCode::FORBIDDEN,
                    "outside_hours",
                    "The agents do not work in the browser at this hour.",
                ))
            }
            Pace::Refuse(Refusal::HourlyLimit) => {
                return Err(RunError::with(
                    StatusCode::TOO_MANY_REQUESTS,
                    "hourly_limit",
                    "This site has had as many actions this hour as it allows.",
                ))
            }
            Pace::Refuse(Refusal::SiteBusy) => {
                return Err(RunError::conflict(
                    "site_busy",
                    "Another job is working on this site.",
                ))
            }
        }
    }

    let proof_expires_at = match body.proof_media_id {
        Some(_) => {
            let keep = bool_setting(&mut tx, "browser.keep_proof").await?;
            let days = int_setting(&mut tx, "browser.proof_days").await?;
            Some(proof_expiry(keep, days, now))
        }
        None => None,
    };
    let seq = store::next_seq(&mut tx, run_id).await?;
    let step = store::insert_step(
        &mut tx,
        &store::NewStep {
            run_id,
            seq,
            site_id: &run.site_id,
            at: now,
            reported_at: body.at.unwrap_or(now),
            label,
            kind,
            handed_over,
            proof_media_id: body.proof_media_id,
            proof_expires_at,
        },
    )
    .await?;
    let mut state = run.state;
    if handed_over {
        store::set_handed_over(&mut tx, run_id).await?;
        state = "handed_over".to_owned();
    }
    tx.commit().await?;
    let mut out = step_json(&step);
    out["proofExpiresAt"] = json!(step.proof_expires_at.map(rfc3339));
    out["runState"] = json!(state);
    Ok(Json(out))
}
