//! Browser runs: start one, finish one, and what an admin does with one (P6-T26).
//!
//! The Mac calls `POST /api/ss/browser/runs` and `POST /api/ss/browser/runs/{id}/finish` (and the
//! steps, see [`super::steps`]); they are signed with the Mac's device key like every other admin
//! request, so the agent itself never reaches them. An admin reads `GET /api/ss/browser/now`,
//! `GET /api/ss/browser/runs?day=&cursor=` and `GET /api/ss/browser/runs/{id}`, and takes the tab or
//! pauses a run.
//!
//! * One open run for each site: a second `POST /runs` for a site that has one is `409 site_busy`.
//!   The partial unique index decides, so two Macs asking at once get one run.
//! * An agent runs only on a site it uses (`used_by` of the site): another is `422 agent_not_for_site`.
//! * A run ends once. Finishing again with the same answer is `200` (a retry after a lost reply);
//!   with another answer, `409 already_finished`.
//! * `take-over` and `pause` (Everything only) write an activity line with the change. A paused or
//!   taken-over run refuses every step.
//!
//! Cost shape: see `buzz_db::ss_p6::browser_runs`. A call is a handful of keyed statements; the day
//! list is one range of the started-at index, 50 rows a page.

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use chrono::{DateTime, Duration, NaiveDate, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use buzz_core::ss::p2_runtime::johannesburg_day_start;
use buzz_core::ss::roles::Permission;
use buzz_db::ss_p6::browser_runs::{self as store, RunListRow, RunRow, StepRow};

use crate::ss::activity::{self, ActivityError, Actor, Entry, Target};
use crate::ss::p6::SharedClock;
use crate::ss::permission::{require, ApiError, CurrentAdmin};
use crate::ss::settings::SettingError;

/// The largest body a start or a finish reads (the typed plan is the big part).
pub const MAX_BODY_BYTES: usize = 32 * 1024;
/// The largest plan a run carries.
const MAX_PLAN_BYTES: usize = 16 * 1024;
/// A page of the day list.
const DEFAULT_PAGE: i64 = 50;
const MAX_PAGE: i64 = 100;
/// The steps `GET /runs/{id}` returns at most.
pub const MAX_STEPS_SHOWN: i64 = 500;

/// What a run route answers when it refuses.
#[derive(Debug)]
pub enum RunError {
    /// A refusal the Phase 1 routes share.
    Api(ApiError),
    /// Any other status with its own JSON body.
    Body(StatusCode, Value),
}

impl RunError {
    /// A refusal with a code and plain words.
    pub fn with(status: StatusCode, code: &str, message: &str) -> Self {
        RunError::Body(status, json!({"error": code, "message": message}))
    }

    /// 409.
    pub fn conflict(code: &str, message: &str) -> Self {
        Self::with(StatusCode::CONFLICT, code, message)
    }

    /// 422.
    pub fn unprocessable(code: &str, message: &str) -> Self {
        Self::with(StatusCode::UNPROCESSABLE_ENTITY, code, message)
    }
}

impl From<ApiError> for RunError {
    fn from(e: ApiError) -> Self {
        RunError::Api(e)
    }
}

impl From<sqlx::Error> for RunError {
    fn from(e: sqlx::Error) -> Self {
        RunError::Api(e.into())
    }
}

impl From<ActivityError> for RunError {
    fn from(e: ActivityError) -> Self {
        RunError::Api(e.into())
    }
}

impl From<SettingError> for RunError {
    fn from(e: SettingError) -> Self {
        match e {
            SettingError::Database(e) => RunError::Api(e.into()),
            SettingError::Activity(e) => RunError::Api(e.into()),
            other => {
                tracing::error!(error = %other, "browser run setting error");
                RunError::Api(ApiError::internal())
            }
        }
    }
}

impl IntoResponse for RunError {
    fn into_response(self) -> Response {
        match self {
            RunError::Api(e) => e.into_response(),
            RunError::Body(status, body) => (status, Json(body)).into_response(),
        }
    }
}

pub(super) fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

pub(super) fn parse_body<T: serde::de::DeserializeOwned>(
    body: &Bytes,
    hint: &'static str,
) -> Result<T, RunError> {
    serde_json::from_slice(body).map_err(|_| RunError::Api(ApiError::bad_request("bad_body", hint)))
}

/// A run as the screens read it.
pub(super) fn run_json(run: &RunRow, site_label: Option<&str>) -> Value {
    json!({
        "id": run.id,
        "agent": run.agent_slug,
        "site": {"id": run.site_id, "label": site_label},
        "jobId": run.job_id,
        "businessId": run.business_id,
        "summary": run.summary,
        "state": run.state,
        "outcome": run.outcome,
        "resultUrl": run.result_url,
        "startedAt": rfc3339(run.started_at),
        "endedAt": run.ended_at.map(rfc3339),
        "tookSeconds": run.took_seconds,
        "paused": run.paused_at.is_some(),
        "takenOver": run.taken_over_at.is_some(),
    })
}

/// A step as the screens read it. Whether a picture is still kept is a fact, not the media id.
pub(super) fn step_json(step: &StepRow) -> Value {
    json!({
        "seq": step.seq,
        "at": rfc3339(step.at),
        "label": step.label,
        "kind": step.kind,
        "handedOver": step.handed_over,
        "proofKept": step.proof_media_id.is_some(),
        "proofExpiresAt": step.proof_expires_at.map(rfc3339),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct StartBody {
    agent: String,
    site_id: String,
    summary: String,
    #[serde(default)]
    job_id: Option<Uuid>,
    #[serde(default)]
    business_id: Option<Uuid>,
    #[serde(default)]
    plan: Option<Value>,
}

/// `POST /api/ss/browser/runs`: the Mac starts a run.
pub async fn post_run(
    State(pool): State<PgPool>,
    Extension(clock): Extension<SharedClock>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>), RunError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let body: StartBody = parse_body(
        &body,
        "Send {\"agent\": ..., \"siteId\": ..., \"summary\": ...}.",
    )?;
    let summary = body.summary.trim();
    if summary.is_empty() || summary.chars().count() > 200 {
        return Err(RunError::unprocessable(
            "bad_summary",
            "Say what it is doing in 1 to 200 characters.",
        ));
    }
    let plan = body.plan.unwrap_or_else(|| json!({}));
    if !plan.is_object() || plan.to_string().len() > MAX_PLAN_BYTES {
        return Err(RunError::unprocessable(
            "bad_plan",
            "The plan is a small object.",
        ));
    }
    let mut tx = pool.begin().await?;
    let site = store::site_pace(&mut tx, &body.site_id)
        .await?
        .ok_or_else(|| RunError::unprocessable("unknown_site", "There is no such site."))?;
    if !site.used_by.iter().any(|a| a == &body.agent) {
        return Err(RunError::unprocessable(
            "agent_not_for_site",
            "That agent does not use this site.",
        ));
    }
    let run = store::insert_run(
        &mut tx,
        &store::NewRun {
            agent_slug: &body.agent,
            job_id: body.job_id,
            site_id: &body.site_id,
            business_id: body.business_id,
            summary,
            plan: &plan,
            started_at: clock.now(),
        },
    )
    .await?
    .ok_or_else(|| {
        RunError::conflict(
            "site_busy",
            "Another job is working on this site. Wait until it finishes.",
        )
    })?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(run_json(&run, Some(&site.label)))))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct FinishBody {
    state: String,
    #[serde(default)]
    result_url: Option<String>,
    #[serde(default)]
    outcome: Option<String>,
}

/// The states a run can end in.
const END_STATES: [&str; 4] = ["done", "stopped", "handed_over", "suppressed"];

/// `POST /api/ss/browser/runs/{id}/finish`: the Mac ends the run.
pub async fn post_finish(
    State(pool): State<PgPool>,
    Extension(clock): Extension<SharedClock>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Json<Value>, RunError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let body: FinishBody = parse_body(
        &body,
        "Send {\"state\": \"done\"} and, when there is one, \"resultUrl\".",
    )?;
    if !END_STATES.contains(&body.state.as_str()) {
        return Err(RunError::unprocessable(
            "bad_state",
            "A run ends as done, stopped, handed_over or suppressed.",
        ));
    }
    let result_url = body.result_url.as_deref().map(str::trim);
    if let Some(url) = result_url {
        if url.len() > 2000 || !url.starts_with("https://") || url.contains(char::is_whitespace) {
            return Err(RunError::unprocessable(
                "bad_result_url",
                "The link is a web address that starts with https://.",
            ));
        }
    }
    let outcome = body
        .outcome
        .as_deref()
        .map(str::trim)
        .filter(|o| !o.is_empty());
    if outcome.is_some_and(|o| o.chars().count() > 100) {
        return Err(RunError::unprocessable(
            "bad_outcome",
            "How it ended is 100 characters at most.",
        ));
    }

    let mut tx = pool.begin().await?;
    let run = store::run_for_update(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if run.ended_at.is_some() {
        // A retry of a finish whose reply was lost: same answer, same result.
        if run.state == body.state
            && run.result_url.as_deref() == result_url
            && run.outcome.as_deref() == outcome
        {
            return Ok(Json(run_json(&run, None)));
        }
        return Err(RunError::conflict(
            "already_finished",
            "This run is already over.",
        ));
    }
    let run = store::finish_run(&mut tx, id, &body.state, outcome, result_url, clock.now()).await?;
    tx.commit().await?;
    Ok(Json(run_json(&run, None)))
}

/// The query of the day list.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListQuery {
    day: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}

fn parse_cursor(text: &str) -> Option<(DateTime<Utc>, Uuid)> {
    let (micros, id) = text.split_once('.')?;
    let at = DateTime::from_timestamp_micros(micros.parse().ok()?)?;
    Some((at, Uuid::parse_str(id).ok()?))
}

fn cursor_of(row: &RunRow) -> String {
    format!("{}.{}", row.started_at.timestamp_micros(), row.id)
}

/// `GET /api/ss/browser/runs?day=YYYY-MM-DD&cursor=&limit=`: the runs that started on one
/// Johannesburg day (today when none is given), newest first, keyset paged.
pub async fn get_runs(
    State(pool): State<PgPool>,
    Extension(clock): Extension<SharedClock>,
    me: CurrentAdmin,
    Query(query): Query<ListQuery>,
) -> Result<Json<Value>, RunError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let from = match &query.day {
        None => johannesburg_day_start(clock.now()),
        Some(text) => {
            let date = NaiveDate::parse_from_str(text, "%Y-%m-%d").map_err(|_| {
                RunError::Api(ApiError::bad_request("bad_day", "The day is YYYY-MM-DD."))
            })?;
            // Midnight in Johannesburg is 22:00 UTC the evening before (UTC+2, no daylight saving).
            date.and_hms_opt(0, 0, 0)
                .map(|midnight| midnight.and_utc() - Duration::hours(2))
                .ok_or_else(|| {
                    RunError::Api(ApiError::bad_request("bad_day", "The day is YYYY-MM-DD."))
                })?
        }
    };
    let to = from + Duration::days(1);
    let after = match &query.cursor {
        None => None,
        Some(text) => Some(parse_cursor(text).ok_or_else(|| {
            RunError::Api(ApiError::bad_request(
                "bad_cursor",
                "That page marker is not valid.",
            ))
        })?),
    };
    let limit = query.limit.unwrap_or(DEFAULT_PAGE).clamp(1, MAX_PAGE);
    let mut conn = pool.acquire().await?;
    let mut rows = store::list_day(&mut conn, from, to, after, limit).await?;
    let next = if i64::try_from(rows.len()).unwrap_or(i64::MAX) > limit {
        rows.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
        rows.last().map(|r| cursor_of(&r.run))
    } else {
        None
    };
    Ok(Json(json!({
        "dayStart": rfc3339(from),
        "runs": rows.iter().map(row_json).collect::<Vec<_>>(),
        "nextCursor": next,
    })))
}

fn row_json(row: &RunListRow) -> Value {
    run_json(&row.run, Some(&row.site_label))
}

/// `GET /api/ss/browser/runs/{id}`: one run with its steps.
pub async fn get_run(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, RunError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let mut conn = pool.acquire().await?;
    let run = store::run_by_id(&mut conn, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let site = store::site_pace(&mut conn, &run.site_id).await?;
    let steps = store::steps_of_runs(&mut conn, &[id], MAX_STEPS_SHOWN).await?;
    let mut out = run_json(&run, site.as_ref().map(|s| s.label.as_str()));
    out["steps"] = json!(steps.iter().map(step_json).collect::<Vec<_>>());
    Ok(Json(out))
}

/// `POST /api/ss/browser/runs/{id}/take-over`: an admin takes the tab. The run is `handed_over`
/// and takes no more steps from the agent.
pub async fn post_take_over(
    State(pool): State<PgPool>,
    Extension(clock): Extension<SharedClock>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, RunError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    let mut tx = pool.begin().await?;
    let run = store::run_for_update(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if run.ended_at.is_some() {
        return Err(RunError::conflict(
            "already_finished",
            "This run is already over.",
        ));
    }
    if run.taken_over_at.is_some() {
        return Err(RunError::conflict(
            "already_taken_over",
            "Someone already has this tab.",
        ));
    }
    store::set_taken_over(&mut tx, id, me.id, clock.now()).await?;
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(me.id),
            action: "browser.run_taken_over",
            target: Target::new("browser_run", id),
            details: json!({"agent": run.agent_slug, "site": run.site_id}),
        },
    )
    .await?;
    let run = store::run_for_update(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    tx.commit().await?;
    Ok(Json(run_json(&run, None)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PauseBody {
    #[serde(default = "yes")]
    paused: bool,
}

fn yes() -> bool {
    true
}

/// `POST /api/ss/browser/runs/{id}/pause` `{ "paused": true }` (the default) or `{ "paused": false }`
/// to let it go on. A paused run refuses every step and keeps its site.
pub async fn post_pause(
    State(pool): State<PgPool>,
    Extension(clock): Extension<SharedClock>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Json<Value>, RunError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    let body: PauseBody = if body.is_empty() {
        PauseBody { paused: true }
    } else {
        parse_body(&body, "Send {\"paused\": true} or {\"paused\": false}.")?
    };
    let mut tx = pool.begin().await?;
    let run = store::run_for_update(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if run.ended_at.is_some() {
        return Err(RunError::conflict(
            "already_finished",
            "This run is already over.",
        ));
    }
    if run.paused_at.is_some() != body.paused {
        store::set_paused(&mut tx, id, body.paused.then_some(me.id), clock.now()).await?;
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: if body.paused {
                    "browser.run_paused"
                } else {
                    "browser.run_resumed"
                },
                target: Target::new("browser_run", id),
                details: json!({"agent": run.agent_slug, "site": run.site_id}),
            },
        )
        .await?;
    }
    let run = store::run_for_update(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    tx.commit().await?;
    Ok(Json(run_json(&run, None)))
}
