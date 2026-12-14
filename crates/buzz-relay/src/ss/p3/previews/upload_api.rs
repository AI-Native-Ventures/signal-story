//! The Designer's two tool endpoints for a preview (P3-T15).
//!
//! * `GET  /api/ss/agent/previews/{preview_id}/job-input`: what the Designer reads
//!   ([`super::job_input`]).
//! * `POST /api/ss/agent/previews/{preview_id}/bundle`: one zip, 25 MB at most (413 while
//!   streaming), read safely ([`super::bundle`]), lint by the site checker, then recorded
//!   ([`super::versions::record`]). Answers:
//!   * `200 { version, versionId, state, heldReason? }`: the bundle is a version. `state` is
//!     `ready`, or `held_back` with `heldReason` `self_check` or `spot_check` (a person looks
//!     first). The same zip again answers 200 with `unchanged: true`.
//!   * `422 { error: "bundle_rejected", findings, triesLeft, heldBack }`: the check found
//!     something that blocks. The row and its findings are kept, no file is written. When this
//!     was the last try (`designer.tries_before_hold`), `heldBack` is true and the preview is held
//!     back (`lint_failed`).
//!   * `409 held_back`: the preview is held back; no upload is taken until a person sends it back.
//!   * `413 too_large`, `401`/`409 job_reassigned` (the claim token), `403 wrong_job`.
//!
//! Who may call: the claim token of a claimed `designer` job (Phase 2 [`verify`](crate::ss::job_token::verify)),
//! whose job the queue port says is for THIS preview, under the generation that is still current.
//! A token of another agent or another job is `403 wrong_job` and one from an older generation
//! (another computer owns the agent now) is `409 job_reassigned`, the code the runner already
//! treats as "stop".
//!
//! Cost shape (per upload): the body is streamed once to a temp file; the archive is read once
//! (bounded by the limits in [`super::bundle`]); the check is one pass over at most 25 MB and
//! 2,000 files; the database sees about ten statements by primary key or unique index and one
//! counter bump; the store sees one write per file. No query per file.

use std::io::Seek;
use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use sqlx::PgPool;
use ss_sitecheck::{check, Bundle, BusinessFacts as SiteFacts, Code, Finding, Limits, Report};
use uuid::Uuid;

use super::bundle::{self, SpoolError, UnzipError};
use super::db_ports::{DbBusiness, DbJobs};
use super::job_input::{self, JobInputError};
use super::state::PreviewState;
use super::store::{self, Preview};
use super::versions::{
    self, content_type_for_path, version_key, Candidate, Outcome, RecordError, SiteStore,
};
use crate::ss::job_token::{bearer, verify};
use crate::ss::p3::ports::{
    BusinessFacts, BusinessPort, ClockPort, JobQueuePort, JobScope, Phase2Clock, PortError, Ports,
};
use crate::ss::permission::ApiError;

/// What the upload routes need. Only the ports the upload path calls: business facts, the job
/// queue fence and the clock. Tests build it from the fake ports; production from
/// [`UploadState::from_state`].
#[derive(Clone)]
pub struct UploadState {
    /// The restricted `ss_app` pool.
    pub pool: PgPool,
    /// Business facts and the owner's contact.
    pub business: Arc<dyn BusinessPort>,
    /// The job queue and its generation fence.
    pub jobs: Arc<dyn JobQueuePort>,
    /// The clock (business times through `now_for`).
    pub clock: Arc<dyn ClockPort>,
    /// Where the files of a version are written.
    pub store: Arc<dyn SiteStore>,
    /// The site checker's limits.
    pub limits: Arc<Limits>,
}

impl UploadState {
    /// State with the checker's default limits, over the given ports.
    pub fn new(pool: PgPool, ports: Ports, store: Arc<dyn SiteStore>) -> Self {
        Self {
            pool,
            business: ports.business,
            jobs: ports.jobs,
            clock: ports.clock,
            store,
            limits: Arc::new(Limits::default()),
        }
    }

    /// The state a running relay serves with: the production business and job ports over the
    /// relay's pool, its clock, and the media storage as the site store.
    pub fn from_state(state: &Arc<crate::state::AppState>) -> Self {
        let pool = state.db.ss_writer_pool().clone();
        let clock: Arc<dyn ClockPort> = Arc::new(Phase2Clock(Arc::clone(&state.clock)));
        Self {
            business: Arc::new(DbBusiness::new(pool.clone(), Arc::clone(&clock))),
            jobs: Arc::new(DbJobs::new(pool.clone(), Arc::clone(&clock))),
            clock,
            pool,
            store: Arc::new(versions::MediaSiteStore(Arc::clone(&state.media_storage))),
            limits: Arc::new(Limits::default()),
        }
    }
}

impl std::fmt::Debug for UploadState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UploadState")
    }
}

/// The two routes. They carry no sign-in layer: the claim token is the credential.
pub fn router(state: UploadState) -> Router {
    Router::new()
        .route(
            "/api/ss/agent/previews/{preview_id}/job-input",
            get(get_job_input),
        )
        .route(
            "/api/ss/agent/previews/{preview_id}/bundle",
            post(post_bundle),
        )
        // The body is streamed and counted by `bundle::spool`; no extractor buffers it.
        .layer(DefaultBodyLimit::disable())
        .with_state(state)
}

fn wrong_job() -> ApiError {
    ApiError {
        status: StatusCode::FORBIDDEN,
        code: "wrong_job",
        message: "This job is not for this preview.",
    }
}

fn reassigned() -> ApiError {
    ApiError {
        status: StatusCode::CONFLICT,
        code: "job_reassigned",
        message: "This job was given to another run.",
    }
}

fn held_back() -> ApiError {
    ApiError {
        status: StatusCode::CONFLICT,
        code: "held_back",
        message: "This preview is held back until a person sends it back.",
    }
}

fn wrong_state() -> ApiError {
    ApiError {
        status: StatusCode::CONFLICT,
        code: "wrong_state",
        message: "This preview is not being built.",
    }
}

fn unavailable(code: &'static str, message: &'static str) -> ApiError {
    ApiError {
        status: StatusCode::SERVICE_UNAVAILABLE,
        code,
        message,
    }
}

fn internal(context: &str, error: &dyn std::fmt::Display) -> ApiError {
    tracing::error!(%error, "{context}");
    ApiError::internal()
}

/// Check the claim token for a call about `preview_id`. `post_bundle` calls this three times:
/// at the start, after the spool and the check, and again before the version commits, so a
/// takeover during the upload refuses it instead of landing its version.
async fn authorize(
    state: &UploadState,
    headers: &HeaderMap,
    preview_id: Uuid,
) -> Result<(), ApiError> {
    let mut conn = state.pool.acquire().await?;
    let job = verify(&mut conn, bearer(headers), false).await?;
    drop(conn);
    if job.agent_slug != "designer" {
        return Err(wrong_job());
    }
    let current = state
        .jobs
        .validate_job(job.id, JobScope::Preview(preview_id))
        .await
        .map_err(|e| match e {
            PortError::WrongScope | PortError::NotFound => wrong_job(),
            PortError::StaleGeneration => reassigned(),
            other => internal("the job queue port failed", &other),
        })?;
    // The token carries the generation it was claimed under; it must be the current one.
    if current.0 != job.claim_generation {
        return Err(reassigned());
    }
    Ok(())
}

fn port_down(error: &PortError) -> ApiError {
    tracing::error!(%error, "a business port call failed");
    unavailable(
        "business_unavailable",
        "The business facts are not available. Try again.",
    )
}

/// The preview row, whatever its state.
async fn fetch_preview(pool: &PgPool, preview_id: Uuid) -> Result<Preview, ApiError> {
    let mut conn = pool.acquire().await?;
    store::get(&mut conn, preview_id)
        .await
        .map_err(|e| internal("reading a preview failed", &e))?
        .ok_or_else(ApiError::not_found)
}

/// The preview, when it is one the Designer may work on (building, or changes asked).
async fn open_preview(pool: &PgPool, preview_id: Uuid) -> Result<Preview, ApiError> {
    let preview = fetch_preview(pool, preview_id).await?;
    match preview.state {
        PreviewState::HeldBack => Err(held_back()),
        PreviewState::Building | PreviewState::ChangesAsked => Ok(preview),
        _ => Err(wrong_state()),
    }
}

async fn get_job_input(
    State(state): State<UploadState>,
    Path(preview_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    authorize(&state, &headers, preview_id).await?;
    let preview = open_preview(&state.pool, preview_id).await?;
    let mut conn = state.pool.acquire().await?;
    let policy = versions::read_policy(&mut conn)
        .await
        .map_err(|e| internal("reading the designer settings failed", &e))?;
    let facts = state
        .business
        .facts(preview.business_id)
        .await
        .map_err(|e| port_down(&e))?;
    let owner = state
        .business
        .owner(preview.business_id)
        .await
        .map_err(|e| port_down(&e))?;
    let findings = versions::last_findings(&mut conn, preview.website_id)
        .await
        .map_err(|e| internal("reading the last findings failed", &e))?;
    let change_request = if preview.state == PreviewState::ChangesAsked {
        job_input::open_change_request(&mut conn, preview_id)
            .await
            .map_err(|e| internal("reading the change ask failed", &e))?
    } else {
        None
    };
    let tries_left = policy.tries_before_hold.saturating_sub(preview.tries);
    let answer = job_input::build(
        &facts,
        &owner.cell,
        tries_left,
        change_request.as_deref(),
        &findings,
    )
    .map_err(|e| match e {
        JobInputError::OwnerCellInFacts => ApiError {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: "owner_cell_in_facts",
            message: "The business facts hold a private number. A person must fix them.",
        },
    })?;
    Ok(Json(answer))
}

/// The checker's view of the business: public facts only, never the owner's cell.
fn site_facts(facts: &BusinessFacts) -> SiteFacts {
    let phone = facts
        .public_phone
        .as_deref()
        .map(|digits| {
            let only: String = digits.chars().filter(char::is_ascii_digit).collect();
            if only.is_empty() || only.starts_with('0') {
                only
            } else {
                format!("+{only}")
            }
        })
        .unwrap_or_default();
    SiteFacts {
        name: facts.name.clone(),
        phone_e164: phone.clone(),
        // The public number is also the WhatsApp number: both buttons are on every page.
        whatsapp_e164: (!phone.is_empty()).then(|| phone.clone()),
        address: facts.location.clone(),
        email: facts.email.clone(),
        facebook_url: None,
    }
}

/// What reading and checking a spooled zip came to.
struct Checked {
    bundle: Bundle,
    report: Report,
    manifest_json: Option<Vec<u8>>,
}

fn refusal(code: Code, detail: &str) -> Report {
    Report {
        findings: vec![Finding {
            code,
            blocking: true,
            file: None,
            detail: detail.to_owned(),
        }],
        truncated: false,
    }
}

/// Read the zip and run the checker. Blocking work, run off the async threads.
fn read_and_check(
    mut file: std::fs::File,
    len: u64,
    facts: &SiteFacts,
    limits: &Limits,
) -> Checked {
    if let Err(e) = file.rewind() {
        return Checked {
            bundle: Bundle::new(),
            report: refusal(
                Code::MissingIndex,
                &format!("the upload could not be read: {e}"),
            ),
            manifest_json: None,
        };
    }
    match bundle::unzip(&mut file, len, limits) {
        Ok(read) => {
            let report = check(&read.bundle, facts, limits);
            let manifest_json = read.bundle.get("manifest.json").map(<[u8]>::to_vec);
            Checked {
                bundle: read.bundle,
                report,
                manifest_json,
            }
        }
        Err(failure) => {
            let report = match failure.error {
                UnzipError::NotAZip(_) => refusal(
                    Code::MissingIndex,
                    "the upload is not a zip that could be read",
                ),
                UnzipError::TooManyEntries => refusal(
                    Code::TooManyFiles,
                    "the zip lists more entries than the limit",
                ),
                UnzipError::TooBig => {
                    refusal(Code::TooBig, "the zip unpacks to more than the limit")
                }
                UnzipError::Bomb => refusal(
                    Code::TooBig,
                    "the zip unpacks to far more than its packed size",
                ),
            };
            Checked {
                bundle: Bundle::new(),
                report,
                manifest_json: None,
            }
        }
    }
}

fn json_response(status: StatusCode, body: &Value) -> Response {
    (status, Json(body.clone())).into_response()
}

fn findings_view(findings: &[Finding]) -> Value {
    serde_json::to_value(findings).unwrap_or_else(|_| json!([]))
}

async fn post_bundle(
    State(state): State<UploadState>,
    Path(preview_id): Path<Uuid>,
    request: Request,
) -> Result<Response, ApiError> {
    let (parts, body) = request.into_parts();
    let headers = parts.headers.clone();
    authorize(&state, &headers, preview_id).await?;
    // Any state but held back reaches `versions::record`, which answers the same zip
    // again with 200 (unchanged) and any other upload for a finished preview with 409.
    let preview = fetch_preview(&state.pool, preview_id).await?;
    if preview.state == PreviewState::HeldBack {
        return Err(held_back());
    }

    let declared = parts
        .headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    let spooled = match bundle::spool(body, declared, bundle::MAX_ZIP_BYTES).await {
        Ok(spooled) => spooled,
        Err(SpoolError::TooLarge) => {
            return Ok(json_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                &json!({
                    "error": "too_large",
                    "message": "The zip is larger than 25 MB.",
                }),
            ));
        }
        Err(SpoolError::Io(e)) => {
            tracing::warn!(error = %e, "the bundle body could not be read");
            return Err(ApiError::bad_request(
                "bad_body",
                "The upload could not be read.",
            ));
        }
    };

    let facts = state
        .business
        .facts(preview.business_id)
        .await
        .map_err(|e| port_down(&e))?;
    let site = site_facts(&facts);
    let limits = Arc::clone(&state.limits);
    let (file, len, sha) = (spooled.file, spooled.len, spooled.sha256);
    let checked = tokio::task::spawn_blocking(move || read_and_check(file, len, &site, &limits))
        .await
        .map_err(|e| internal("the bundle check task failed", &e))?;

    // Spooling and checking took time: the claim may have been taken over meanwhile. Check
    // again before anything is recorded, and once more before the commit below.
    authorize(&state, &headers, preview_id).await?;
    let mut tx = state.pool.begin().await?;
    let policy = versions::read_policy(&mut tx)
        .await
        .map_err(|e| internal("reading the designer settings failed", &e))?;
    let candidate = Candidate {
        zip_sha256: sha,
        bundle: &checked.bundle,
        report: &checked.report,
        manifest_json: checked.manifest_json.as_deref(),
    };
    let outcome = match versions::record(
        &mut tx,
        state.clock.as_ref(),
        state.store.as_ref(),
        preview_id,
        &candidate,
        policy,
    )
    .await
    {
        Ok(outcome) => outcome,
        Err(RecordError::HeldBack) => return Err(held_back()),
        Err(RecordError::WrongState(_)) => return Err(wrong_state()),
        Err(RecordError::NotFound) => return Err(ApiError::not_found()),
        Err(RecordError::Store(e)) => {
            tracing::error!(error = %e, "the site store failed");
            return Err(unavailable(
                "store_unavailable",
                "The site files could not be stored. Try again.",
            ));
        }
        Err(other) => return Err(internal("recording a bundle failed", &other)),
    };
    // The last word before the commit: a takeover that landed while the files were written
    // refuses the whole upload. The transaction rolls back by dropping it, and the files this
    // recording wrote are removed again; files of an earlier recording are never touched.
    if let Err(error) = authorize(&state, &headers, preview_id).await {
        drop(tx);
        if let Outcome::Accepted {
            files_written: true,
            version,
            ..
        } = &outcome
        {
            for name in checked.bundle.names() {
                if content_type_for_path(name).is_some() {
                    let _ = state
                        .store
                        .delete(&version_key(preview.website_id, version.n, name))
                        .await;
                }
            }
        }
        return Err(error);
    }
    tx.commit().await?;

    Ok(match outcome {
        Outcome::Failed {
            findings,
            tries,
            held,
            ..
        } => json_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            &json!({
                "error": "bundle_rejected",
                "message": "The site check found something to fix.",
                "findings": findings_view(&findings),
                "triesLeft": policy.tries_before_hold.saturating_sub(tries).max(0),
                "heldBack": held,
            }),
        ),
        Outcome::Accepted {
            version, preview, ..
        } => json_response(
            StatusCode::OK,
            &accepted_body(version.n, version.id, &preview, false),
        ),
        Outcome::Same { version, preview } => json_response(
            StatusCode::OK,
            &accepted_body(version.n, version.id, &preview, true),
        ),
    })
}

fn accepted_body(n: i32, id: Uuid, preview: &Preview, unchanged: bool) -> Value {
    let mut body = json!({
        "version": n,
        "versionId": id,
        "state": preview.state.as_str(),
    });
    if let Some(reason) = preview.held_reason {
        body["heldReason"] = json!(reason.as_str());
    }
    if unchanged {
        body["unchanged"] = json!(true);
    }
    body
}
