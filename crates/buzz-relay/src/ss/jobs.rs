//! The job queue for the Mac: queue a job, claim it, run it, finish it, and requeue it when its
//! lease runs out.
//!
//! ## Who may do what
//! * Only server code queues jobs: [`enqueue`] is `pub(crate)`, no HTTP route calls it, and a
//!   source scan (`jobs_allowlist.rs`) fails when a file outside its list calls it. A job token on
//!   `POST /api/ss/jobs` is answered 404.
//! * `POST /api/ss/jobs/claim { computerId }` is signed by the computer's own device key. It hands
//!   the oldest queued job of an agent homed on that computer (under the agent's daily cap) as
//!   `200 { job: { id, type, inputs, claimToken, leaseSeconds } }`, or `204`. A computer that is no
//!   agent's home gets `409 not_home`. [`claim_allowed`] is the one function that says whether a
//!   computer may take an agent's work; Phase 3 replaces it with its generation fence.
//! * The calls about one job (`heartbeat`, `steps`, `complete`, `fail`) carry the job's claim token
//!   (`Authorization: Bearer`), see [`super::job_token`]. A stale or guessed token gets `401
//!   invalid_job_token` (the secret is checked first, so it learns nothing); the last-issued token
//!   of a job that is queued again gets `409 job_reassigned`, and of a finished job `409
//!   job_finished`. None of them changes anything.
//! * `GET /api/ss/jobs` (keyset pages) and `GET /api/ss/jobs/waiting?computerId=` need
//!   `SeeHomePipelineNeeds`.
//!
//! ## Rules
//! A job gets three runs: a failed run (or a lease that ran out) queues it again twice, the third
//! failure sets it `failed`, raises the `job_failed` alert and writes `job.failed`
//! ([`buzz_core::ss::jobs::next_state`] is the one rule). Each agent has a daily job cap: the
//! count is jobs started since 00:00 Johannesburg; at the cap the agent pauses once (the
//! `agent_at_cap` alert and the `agent.paused_at_cap` line, once however often the Mac polls) and
//! the pause ends with the Johannesburg day. Every time rule reads the [`Clock`] passed in, never
//! `now()`, so the test clock moves it.
//!
//! ## Cost shapes (measured in `jobs_postgres_tests::job_queue_stays_fast_at_one_million_jobs`)
//! * claim: one advisory lock, one read of the 7 agents, one setting probe, then ONE statement
//!   that probes `ss_agent_jobs_queued_idx` once per home agent (7 probes, each a handful of index
//!   entries because the index holds queued jobs only), then per candidate (at most 7) one capped
//!   count of the agent's jobs started today (`ss_agent_jobs_started_idx`, stops at the cap), one
//!   update. Polling with nothing queued is the probe statement only.
//! * lease sweep: a range of `ss_agent_jobs_lease_idx` (claimed and running jobs only), at most
//!   [`SWEEP_BATCH`] rows a tick.
//! * list: one keyset probe of `ss_agent_jobs_history_idx` per agent.
//! * waiting: a scan of the queued partial index.
//! * everything about one job is a primary key lookup.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use buzz_core::ss::clock::Clock;
use buzz_core::ss::jobs::{
    cap_decision, next_state, AgentSlug, CapDecision, CapRule, Event, JobInputs, JobState, JobType,
};
use buzz_core::ss::p2_runtime::{johannesburg_day_start, JOB_LEASE_MINUTES_KEY};
use buzz_core::ss::roles::Permission;
use buzz_db::ss_agent_jobs::{self as store, AgentRow, JobRow, NewJob};
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::activity::{self, Actor, Entry, Target};
use super::job_token::{self, ClaimToken};
use super::permission::{require, ApiError, CurrentAdmin};
use super::settings;

/// The activity lines this module writes. The activity log refuses a name it does not know.
pub const ACTIONS: [&str; 2] = ["agent.paused_at_cap", "job.failed"];

/// The alert a job raises when its third run fails.
pub const JOB_FAILED_ALERT: &str = "job_failed";
/// The alert an agent raises when it reaches its daily cap.
pub const AT_CAP_ALERT: &str = "agent_at_cap";

/// The most steps one job may record.
pub const MAX_STEPS_PER_JOB: i64 = 500;

/// The most expired leases one sweep tick handles (a busy day leaves a handful).
pub const SWEEP_BATCH: i64 = 100;

/// How often the relay sweeps expired leases.
pub const SWEEP_EVERY: std::time::Duration = std::time::Duration::from_secs(30);

/// The largest body a job route reads (a result or a step).
const MAX_BODY_BYTES: usize = 256 * 1024;

/// The most a page of jobs may hold.
const MAX_PAGE: i64 = 100;

/// A job's id.
pub type JobId = Uuid;

/// Why a job was queued. Stored as `origin_kind` and `origin_ref`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Origin {
    /// A rule fired (its name, for example `campaign_page`).
    Rule(&'static str),
    /// An admin's approval started it.
    AdminApproval {
        /// The admin who approved.
        admin: Uuid,
        /// What they approved (a campaign, a list).
        approval: Uuid,
    },
}

impl Origin {
    fn parts(&self) -> (&'static str, String) {
        match self {
            Origin::Rule(name) => ("rule", (*name).to_owned()),
            Origin::AdminApproval { admin, approval } => {
                ("admin_approval", format!("{admin}:{approval}"))
            }
        }
    }
}

/// A job to queue: typed inputs (the job type and its agent follow from them), what makes it the
/// same work as another job, and when it may first run.
#[derive(Debug, Clone)]
pub struct JobSpec {
    /// The typed ids the job works on.
    pub inputs: JobInputs,
    /// Queues the same work once: a rule that fires twice leaves one job.
    pub dedupe_key: String,
    /// The job may be claimed from this moment (callers pass the clock's now).
    pub run_after: DateTime<Utc>,
    /// The business the job is about.
    pub business_id: Option<Uuid>,
    /// The campaign the job belongs to.
    pub campaign_id: Option<Uuid>,
}

/// Queue a job and return its id. A job with the same `dedupe_key` is not queued twice: the first
/// job's id comes back.
///
/// Only the files in `jobs_allowlist::ENQUEUE_ALLOWED` call this. It is not reachable from any
/// route.
// Called by the campaign, daily list and inbound tasks as they land; the tests call it now.
#[allow(dead_code)]
pub(crate) async fn enqueue(
    tx: &mut PgConnection,
    spec: JobSpec,
    origin: Origin,
) -> Result<JobId, sqlx::Error> {
    let job_type = spec.inputs.job_type();
    let (origin_kind, origin_ref) = origin.parts();
    let inputs = spec.inputs.to_json();
    let (id, _) = store::insert(
        tx,
        &NewJob {
            agent_slug: job_type.agent().as_str(),
            job_type: job_type.as_str(),
            inputs: &inputs,
            origin_kind,
            origin_ref: &origin_ref,
            dedupe_key: &spec.dedupe_key,
            run_after: spec.run_after,
            business_id: spec.business_id,
            campaign_id: spec.campaign_id,
        },
    )
    .await?;
    Ok(id)
}

/// A job handed to a Mac.
#[derive(Debug)]
pub struct ClaimedJob {
    /// The job's id.
    pub id: Uuid,
    /// What kind of job it is.
    pub job_type: JobType,
    /// The typed ids it works on.
    pub inputs: Value,
    /// The token for every later call about this job. Shown once, in the claim response.
    pub claim_token: ClaimToken,
    /// How long the lease lasts without a heartbeat.
    pub lease_seconds: i64,
}

/// Why a claim did not go through.
#[derive(Debug)]
pub enum ClaimError {
    /// No agent is homed on this computer.
    NotHome,
    /// The database failed.
    Database(sqlx::Error),
    /// The activity line could not be written.
    Activity(activity::ActivityError),
    /// A stored job is not a job this code knows.
    BadJob(Uuid),
}

impl From<sqlx::Error> for ClaimError {
    fn from(e: sqlx::Error) -> Self {
        ClaimError::Database(e)
    }
}

impl From<activity::ActivityError> for ClaimError {
    fn from(e: activity::ActivityError) -> Self {
        ClaimError::Activity(e)
    }
}

impl From<settings::SettingError> for ClaimError {
    fn from(e: settings::SettingError) -> Self {
        match e {
            settings::SettingError::Database(e) => ClaimError::Database(e),
            other => {
                tracing::error!(error = %other, "job lease setting could not be read");
                ClaimError::Database(sqlx::Error::Protocol("job lease setting".into()))
            }
        }
    }
}

impl From<ClaimError> for ApiError {
    fn from(e: ClaimError) -> Self {
        match e {
            ClaimError::NotHome => ApiError {
                status: StatusCode::CONFLICT,
                code: "not_home",
                message: "This computer is not home for any agent.",
            },
            ClaimError::Database(e) => e.into(),
            ClaimError::Activity(e) => e.into(),
            ClaimError::BadJob(id) => {
                tracing::error!(job_id = %id, "a queued job has an unknown type or invalid inputs");
                ApiError::internal()
            }
        }
    }
}

/// May `computer` take `agent`'s work? Phase 2: the computer is the agent's home. Phase 3
/// replaces this one function with its generation fence (a taken-over agent is claimed by the
/// computer holding the newest generation); nothing else in this file names the home.
pub fn claim_allowed(computer: Uuid, agent: &AgentRow) -> bool {
    agent.home_computer_id == Some(computer)
}

/// Claim the oldest queued job of an agent this computer may run, if the agent is under its
/// daily cap. `Ok(None)` is "nothing to do right now" (the route answers 204). The caller commits
/// in both cases: a pause at the cap writes its alert and activity line.
///
/// `now` comes from the relay's [`Clock`]; the lease, the run-after check and the Johannesburg day
/// all follow it.
pub async fn claim(
    tx: &mut PgConnection,
    computer_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<ClaimedJob>, ClaimError> {
    let agents = store::agents(tx).await?;
    let mine: Vec<&AgentRow> = agents
        .iter()
        .filter(|a| claim_allowed(computer_id, a))
        .collect();
    if mine.is_empty() {
        return Err(ClaimError::NotHome);
    }
    // One claim at a time per computer: the cap is counted exactly and a double poll cannot
    // take two jobs past it.
    store::lock_claims(tx, computer_id).await?;

    let slugs: Vec<String> = mine.iter().map(|a| a.slug.clone()).collect();
    let candidates = store::candidates(tx, &slugs, now).await?;
    if candidates.is_empty() {
        return Ok(None);
    }
    let lease_minutes = settings::get_conn(&mut *tx, JOB_LEASE_MINUTES_KEY)
        .await?
        .as_i64()
        .unwrap_or(10);
    let day_start = johannesburg_day_start(now);
    // The daily cap counts the jobs STARTED (claimed) inside this Johannesburg day, whenever they
    // were created: a backlog from a long outage, or a job scheduled days ahead, counts on the day
    // it runs. The day is a fixed 24 hours (South Africa has no daylight saving).
    let day_end = day_start + Duration::days(1);

    for job in candidates {
        let Some(agent) = mine.iter().find(|a| a.slug == job.agent_slug) else {
            continue;
        };
        let cap = u32::try_from(agent.daily_job_cap).unwrap_or(0);
        let started_today = if cap == 0 {
            0
        } else {
            store::count_started_between(tx, &agent.slug, day_start, day_end, i64::from(cap))
                .await?
        };
        let started_today = u32::try_from(started_today).unwrap_or(u32::MAX);
        if cap_decision(started_today, cap, CapRule::PauseAtCap) == CapDecision::Pause {
            pause_at_cap(tx, agent, cap, now).await?;
            continue;
        }

        let job_type = JobType::parse(&job.job_type).ok_or(ClaimError::BadJob(job.id))?;
        // Check the stored inputs are the typed ids this job type takes before they leave.
        JobInputs::parse(job_type, &job.inputs).map_err(|_| ClaimError::BadJob(job.id))?;
        let lease_seconds = lease_minutes.saturating_mul(60);
        let lease_expires_at = now + Duration::seconds(lease_seconds);
        let next_generation = job.claim_generation + 1;
        let (claim_token, hash) = job_token::issue(job.id, next_generation);
        let Some(generation) =
            store::mark_claimed(tx, job.id, computer_id, &hash, lease_expires_at, now).await?
        else {
            continue;
        };
        debug_assert_eq!(generation, next_generation);
        // The agent works again: a pause from an earlier day ends here.
        store::clear_alert(tx, AT_CAP_ALERT, &agent.slug, now).await?;
        return Ok(Some(ClaimedJob {
            id: job.id,
            job_type,
            inputs: job.inputs,
            claim_token,
            lease_seconds,
        }));
    }
    Ok(None)
}

/// The agent reached its cap: raise the alert and write the line, once however often it is asked.
async fn pause_at_cap(
    tx: &mut PgConnection,
    agent: &AgentRow,
    cap: u32,
    now: DateTime<Utc>,
) -> Result<(), ClaimError> {
    let raised = store::raise_alert_once(
        tx,
        AT_CAP_ALERT,
        &agent.slug,
        &json!({ "agent": agent.slug, "cap": cap }),
        now,
    )
    .await?;
    if raised {
        activity::record(
            tx,
            Entry {
                actor: Actor::agent(agent.slug.clone(), agent.owner_admin_id),
                action: "agent.paused_at_cap",
                target: Target::new("agent", &agent.slug),
                details: json!({ "cap": cap }),
            },
        )
        .await?;
    }
    Ok(())
}

/// What a failed run led to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailOutcome {
    /// The job is queued again; it has used this many runs.
    Requeued {
        /// Failed runs so far.
        attempts: u32,
    },
    /// The third run failed: the job is failed for good.
    Failed,
    /// The job was not running (finished, cancelled or already queued again): nothing changed.
    NotRunning,
}

/// Why a job call failed.
#[derive(Debug, thiserror::Error)]
pub enum JobError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// The activity line could not be written.
    #[error("activity error: {0}")]
    Activity(#[from] activity::ActivityError),
    /// There is no such job.
    #[error("no such job")]
    NoSuchJob,
}

impl From<JobError> for ApiError {
    fn from(e: JobError) -> Self {
        match e {
            JobError::Database(e) => e.into(),
            JobError::Activity(e) => e.into(),
            JobError::NoSuchJob => ApiError::not_found(),
        }
    }
}

fn state_of(job: &JobRow) -> Option<JobState> {
    let attempts = u32::try_from(job.attempts).unwrap_or(0);
    Some(match job.status.as_str() {
        "queued" => JobState::Queued { attempts },
        "claimed" => JobState::Claimed { attempts },
        "running" => JobState::Running { attempts },
        "done" => JobState::Done,
        "failed" => JobState::Failed,
        "cancelled" => JobState::Cancelled,
        _ => return None,
    })
}

/// A run of a locked job failed (the Mac said so, or its lease ran out). The job is requeued or,
/// after the third failed run, failed for good with its alert and activity line.
async fn apply_failure(
    tx: &mut PgConnection,
    job: &JobRow,
    event: Event,
    code: &str,
    now: DateTime<Utc>,
) -> Result<FailOutcome, JobError> {
    let Some(state) = state_of(job) else {
        return Ok(FailOutcome::NotRunning);
    };
    match (state, next_state(state, event)) {
        // The event did nothing: the job was not in a state that can fail.
        (before, after) if before == after => Ok(FailOutcome::NotRunning),
        (_, JobState::Queued { attempts }) => {
            store::mark_requeued(
                tx,
                job.id,
                i32::try_from(attempts).unwrap_or(i32::MAX),
                now,
                code,
            )
            .await?;
            Ok(FailOutcome::Requeued { attempts })
        }
        (_, JobState::Failed) => {
            let attempts = i32::try_from(buzz_core::ss::jobs::MAX_RUNS).unwrap_or(3);
            store::mark_failed(tx, job.id, attempts, code, now).await?;
            let owner: Uuid =
                sqlx::query_scalar("SELECT owner_admin_id FROM ss_agents WHERE slug = $1")
                    .bind(&job.agent_slug)
                    .fetch_one(&mut *tx)
                    .await?;
            store::raise_alert_once(
                tx,
                JOB_FAILED_ALERT,
                &job.id.to_string(),
                &json!({ "agent": job.agent_slug, "jobType": job.job_type, "code": code }),
                now,
            )
            .await?;
            activity::record(
                tx,
                Entry {
                    actor: Actor::agent(job.agent_slug.clone(), owner),
                    action: "job.failed",
                    target: Target::new("job", job.id),
                    details: json!({
                        "jobType": job.job_type,
                        "code": code,
                        "attempts": attempts,
                    }),
                },
            )
            .await?;
            Ok(FailOutcome::Failed)
        }
        // next_state only returns Queued or Failed for a failure event; anything else changes
        // nothing.
        _ => Ok(FailOutcome::NotRunning),
    }
}

/// A run failed. The job goes back to the queue, or fails for good on its third failed run
/// (`job_failed` alert, `job.failed` line). Phase 6 hooks this. A job that is not claimed or
/// running is left alone ([`FailOutcome::NotRunning`]).
pub async fn fail(
    tx: &mut PgConnection,
    job_id: JobId,
    code: &str,
    now: DateTime<Utc>,
) -> Result<FailOutcome, JobError> {
    let job = store::get_for_update(tx, job_id)
        .await?
        .ok_or(JobError::NoSuchJob)?;
    apply_failure(tx, &job, Event::Fail, code, now).await
}

/// What one sweep did.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SweepReport {
    /// Jobs queued again after their lease ran out.
    pub requeued: u32,
    /// Jobs whose third run ended with an expired lease.
    pub failed: u32,
    /// Pauses from an earlier day that ended.
    pub pauses_ended: u64,
}

/// Requeue (or fail, on the third run) every job whose lease ended before the clock's now, and end
/// the daily cap pauses of earlier days. Safe to run on every relay machine at once: a job another
/// sweep holds is skipped.
pub async fn sweep(pool: &PgPool, clock: &dyn Clock) -> Result<SweepReport, JobError> {
    let now = clock.now();
    let mut tx = pool.begin().await?;
    let expired = store::expired_leases(&mut tx, now, SWEEP_BATCH).await?;
    let mut report = SweepReport::default();
    for job in &expired {
        match apply_failure(&mut tx, job, Event::LeaseExpired, "lease_expired", now).await? {
            FailOutcome::Requeued { .. } => report.requeued += 1,
            FailOutcome::Failed => report.failed += 1,
            FailOutcome::NotRunning => {}
        }
    }
    report.pauses_ended =
        store::clear_alerts_before(&mut tx, AT_CAP_ALERT, johannesburg_day_start(now), now).await?;
    tx.commit().await?;
    Ok(report)
}

// ---- HTTP -------------------------------------------------------------------------------------

/// What the job routes share.
#[derive(Clone)]
pub struct JobsState {
    /// The restricted `ss_app` pool.
    pub pool: PgPool,
    /// Where "now" comes from (the relay's clock, the test clock on dev and canary).
    pub clock: Arc<dyn Clock>,
}

impl axum::extract::FromRef<JobsState> for PgPool {
    fn from_ref(state: &JobsState) -> PgPool {
        state.pool.clone()
    }
}

impl JobsState {
    /// The state the relay serves with.
    pub fn from_app_state(state: &crate::state::AppState) -> Self {
        Self {
            pool: state.db.ss_writer_pool().clone(),
            clock: Arc::clone(&state.clock),
        }
    }
}

/// Every job route, behind the sign-in layer. The claim and the two lists need a signed-in
/// admin device; the calls about one job carry a claim token, which the layer lets through
/// untouched (it only reads `Nostr` authorization).
pub fn routes(state: &Arc<crate::state::AppState>, auth: Arc<super::session::SsAuth>) -> Router {
    router(JobsState::from_app_state(state)).layer(axum::middleware::from_fn_with_state(
        auth,
        super::session::sign_in_layer,
    ))
}

/// The job routes without a sign-in layer (the tests put their own in front).
pub fn router(state: JobsState) -> Router {
    Router::new()
        // `POST /api/ss/jobs` does not exist: nothing enqueues over HTTP. Every method but GET
        // on this path is a plain 404, whoever asks and whatever they hold.
        .route("/api/ss/jobs", get(list_jobs).fallback(no_such_route))
        .route("/api/ss/jobs/claim", post(claim_route))
        .route("/api/ss/jobs/waiting", get(waiting_route))
        .route("/api/ss/jobs/{id}/heartbeat", post(heartbeat_route))
        .route("/api/ss/jobs/{id}/steps", post(steps_route))
        .route("/api/ss/jobs/{id}/complete", post(complete_route))
        .route("/api/ss/jobs/{id}/fail", post(fail_route))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(state)
}

async fn no_such_route() -> ApiError {
    ApiError::not_found()
}

fn bad_field(message: &'static str) -> ApiError {
    ApiError::bad_request("invalid_field", message)
}

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

// -- claim

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ClaimBody {
    computer_id: Uuid,
}

async fn claim_route(
    State(st): State<JobsState>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Response, ApiError> {
    let body: ClaimBody = serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("bad_body", "Send { computerId }."))?;
    let mut tx = st.pool.begin().await?;
    // Only a computer this device owns: another device's computer and an unknown id answer the
    // same 404 (as the heartbeat does).
    match store::computer_device(&mut tx, body.computer_id).await? {
        Some(device) if device == me.device_pubkey => {}
        _ => return Err(ApiError::not_found()),
    }
    let claimed = claim(&mut tx, body.computer_id, st.clock.now()).await?;
    tx.commit().await?;
    Ok(match claimed {
        None => StatusCode::NO_CONTENT.into_response(),
        Some(job) => Json(json!({
            "job": {
                "id": job.id,
                "type": job.job_type.as_str(),
                "inputs": job.inputs,
                "claimToken": job.claim_token.expose(),
                "leaseSeconds": job.lease_seconds,
            }
        }))
        .into_response(),
    })
}

// -- the calls about one job

/// Verify the token under the job's row lock and check it is for the job in the path.
async fn locked_job(
    tx: &mut PgConnection,
    headers: &HeaderMap,
    path_id: &str,
) -> Result<JobRow, ApiError> {
    let job = job_token::verify(tx, job_token::bearer(headers), true).await?;
    // A token for another job than the path names is as good as a wrong token.
    if Uuid::try_parse(path_id).ok() != Some(job.id) {
        return Err(job_token::TokenError::Invalid.into());
    }
    Ok(job)
}

async fn lease_seconds(tx: &mut PgConnection) -> Result<i64, ApiError> {
    let minutes = settings::get_conn(&mut *tx, JOB_LEASE_MINUTES_KEY)
        .await
        .map_err(|e| match e {
            settings::SettingError::Database(e) => ApiError::from(e),
            _ => ApiError::internal(),
        })?
        .as_i64()
        .unwrap_or(10);
    Ok(minutes.saturating_mul(60))
}

async fn heartbeat_route(
    State(st): State<JobsState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    let mut tx = st.pool.begin().await?;
    let job = locked_job(&mut tx, &headers, &id).await?;
    let seconds = lease_seconds(&mut tx).await?;
    store::renew(&mut tx, job.id, st.clock.now() + Duration::seconds(seconds)).await?;
    tx.commit().await?;
    Ok(Json(json!({ "leaseSeconds": seconds })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct StepBody {
    label: String,
    #[serde(default)]
    detail: Option<String>,
    cost_cents: i64,
    started_at: String,
    #[serde(default)]
    ended_at: Option<String>,
}

fn parse_time(text: &str) -> Result<DateTime<Utc>, ApiError> {
    DateTime::parse_from_rfc3339(text)
        .map(|t| t.with_timezone(&Utc))
        .map_err(|_| bad_field("Times are dates and times such as 2026-12-10T08:00:00Z."))
}

async fn steps_route(
    State(st): State<JobsState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body: StepBody = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request(
            "bad_body",
            "Send label, detail, costCents, startedAt and endedAt.",
        )
    })?;
    let label = body.label.trim();
    if label.is_empty() || label.chars().count() > 200 || label.chars().any(char::is_control) {
        return Err(bad_field("The label is 1 to 200 characters."));
    }
    let detail = body
        .detail
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty());
    if detail.is_some_and(|d| d.chars().count() > 2000) {
        return Err(bad_field("The detail is at most 2000 characters."));
    }
    if !(0..=10_000_000).contains(&body.cost_cents) {
        return Err(bad_field(
            "The cost is a whole number of cents, zero or more.",
        ));
    }
    let started_at = parse_time(&body.started_at)?;
    let ended_at = body.ended_at.as_deref().map(parse_time).transpose()?;
    if ended_at.is_some_and(|e| e < started_at) {
        return Err(bad_field("A step cannot end before it starts."));
    }

    let mut tx = st.pool.begin().await?;
    let job = locked_job(&mut tx, &headers, &id).await?;
    if store::step_count(&mut tx, job.id).await? >= MAX_STEPS_PER_JOB {
        return Err(ApiError::bad_request(
            "too_many_steps",
            "This job has recorded too many steps.",
        ));
    }
    let seq = store::insert_step(
        &mut tx,
        job.id,
        label,
        detail,
        body.cost_cents,
        started_at,
        ended_at,
    )
    .await?;
    // The Mac is at work: the first step also moves a claimed job to running.
    let seconds = lease_seconds(&mut tx).await?;
    store::renew(&mut tx, job.id, st.clock.now() + Duration::seconds(seconds)).await?;
    tx.commit().await?;
    Ok(Json(json!({ "seq": seq })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CompleteBody {
    result: Value,
}

async fn complete_route(
    State(st): State<JobsState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body: CompleteBody = serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("bad_body", "Send { result }."))?;
    if !body.result.is_object() {
        return Err(bad_field("The result is an object."));
    }
    let mut tx = st.pool.begin().await?;
    let job = locked_job(&mut tx, &headers, &id).await?;
    let state = state_of(&job).ok_or_else(ApiError::internal)?;
    if next_state(state, Event::Complete) != JobState::Done {
        return Err(job_token::TokenError::Finished.into());
    }
    store::mark_done(&mut tx, job.id, &body.result, st.clock.now()).await?;
    // A finished find job hands over to the campaign rule: queue the next page while the
    // campaign is finding, or complete it at its target or budget (P2-T22 wiring).
    if matches!(
        job.job_type.as_str(),
        "scout_find_prospects" | "scout_read_pages"
    ) {
        if let Some(campaign_id) = job.campaign_id {
            super::campaigns::continue_finding(&mut tx, campaign_id, st.clock.now()).await?;
        }
    }
    tx.commit().await?;
    Ok(Json(json!({ "status": "done" })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FailBody {
    code: String,
}

/// A failure code: a short snake case word such as `timeout` or `bad_output`.
fn clean_code(raw: &str) -> Result<&str, ApiError> {
    let ok = !raw.is_empty()
        && raw.len() <= 64
        && raw.starts_with(|c: char| c.is_ascii_lowercase())
        && raw
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if ok {
        Ok(raw)
    } else {
        Err(bad_field(
            "The code is a short word such as timeout or bad_output.",
        ))
    }
}

async fn fail_route(
    State(st): State<JobsState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body: FailBody = serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("bad_body", "Send { code }."))?;
    let code = clean_code(&body.code)?;
    let mut tx = st.pool.begin().await?;
    let job = locked_job(&mut tx, &headers, &id).await?;
    let outcome = fail(&mut tx, job.id, code, st.clock.now()).await?;
    tx.commit().await?;
    Ok(Json(match outcome {
        FailOutcome::Requeued { attempts } => json!({ "status": "queued", "attempts": attempts }),
        FailOutcome::Failed => json!({ "status": "failed" }),
        FailOutcome::NotRunning => json!({ "status": "unchanged" }),
    }))
}

// -- the lists

fn job_json(job: &JobRow) -> Value {
    json!({
        "id": job.id,
        "agent": job.agent_slug,
        "type": job.job_type,
        "inputs": job.inputs,
        "status": job.status,
        "attempts": job.attempts,
        "runAfter": rfc3339(job.run_after),
        "startedAt": job.started_at.map(rfc3339),
        "finishedAt": job.finished_at.map(rfc3339),
        "errorCode": job.error_code,
        "businessId": job.business_id,
        "campaignId": job.campaign_id,
        "createdAt": rfc3339(job.created_at),
    })
}

fn encode_cursor(at: DateTime<Utc>, id: Uuid) -> String {
    URL_SAFE_NO_PAD.encode(format!("{}.{id}", at.timestamp_micros()))
}

fn decode_cursor(text: &str) -> Option<(DateTime<Utc>, Uuid)> {
    let raw = URL_SAFE_NO_PAD.decode(text).ok()?;
    let raw = String::from_utf8(raw).ok()?;
    let (micros, id) = raw.split_once('.')?;
    let at = DateTime::from_timestamp_micros(micros.parse().ok()?)?;
    Some((at, Uuid::try_parse(id).ok()?))
}

const STATUSES: [&str; 6] = [
    "queued",
    "claimed",
    "running",
    "done",
    "failed",
    "cancelled",
];

#[derive(Deserialize)]
struct ListQuery {
    agent: Option<String>,
    status: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}

async fn list_jobs(
    State(st): State<JobsState>,
    me: CurrentAdmin,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let agents: Vec<String> = match q.agent.as_deref() {
        None | Some("") => buzz_core::ss::p2_runtime::ALL_AGENTS
            .iter()
            .map(|a| a.as_str().to_owned())
            .collect(),
        Some(slug) => vec![AgentSlug::parse(slug)
            .ok_or_else(|| bad_field("That is not one of the agents."))?
            .as_str()
            .to_owned()],
    };
    let status = match q.status.as_deref() {
        None | Some("") => None,
        Some(s) => Some(
            STATUSES
                .iter()
                .find(|known| **known == s)
                .copied()
                .ok_or_else(|| bad_field("That is not a job status."))?,
        ),
    };
    let after = match q.cursor.as_deref() {
        None | Some("") => None,
        Some(c) => {
            Some(decode_cursor(c).ok_or_else(|| bad_field("That page marker is not valid."))?)
        }
    };
    let limit = q.limit.unwrap_or(50).clamp(1, MAX_PAGE);

    let mut conn = st.pool.acquire().await?;
    let mut rows = store::list_page(&mut conn, &agents, status, after, limit + 1).await?;
    let next = if rows.len() as i64 > limit {
        rows.truncate(limit as usize);
        rows.last().map(|j| encode_cursor(j.created_at, j.id))
    } else {
        None
    };
    Ok(Json(json!({
        "jobs": rows.iter().map(job_json).collect::<Vec<_>>(),
        "nextCursor": next,
    })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WaitingQuery {
    computer_id: Uuid,
}

async fn waiting_route(
    State(st): State<JobsState>,
    me: CurrentAdmin,
    Query(q): Query<WaitingQuery>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let mut conn = st.pool.acquire().await?;
    if store::computer_device(&mut conn, q.computer_id)
        .await?
        .is_none()
    {
        return Err(ApiError::not_found());
    }
    let agents = store::agents(&mut conn).await?;
    let slugs: Vec<String> = agents
        .iter()
        .filter(|a| claim_allowed(q.computer_id, a))
        .map(|a| a.slug.clone())
        .collect();
    let by_agent = store::waiting_by_agent(&mut conn, &slugs).await?;
    let total: i64 = by_agent.iter().map(|(_, n)| n).sum();
    let per_agent: serde_json::Map<String, Value> = by_agent
        .into_iter()
        .map(|(slug, n)| (slug, json!(n)))
        .collect();
    Ok(Json(json!({
        "computerId": q.computer_id,
        "waiting": total,
        "agents": per_agent,
    })))
}
