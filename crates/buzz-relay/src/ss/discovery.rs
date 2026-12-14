//! Discovery search proxy and prospect ingest (P2-T22): the Scout's tools for buying pages of
//! Outscraper results and scoring what they find.
//!
//! * `POST /api/ss/agent/discovery/search { campaignId }` runs the next page: it checks the job
//!   scope, that the campaign is finding (`campaigns::page_allowed`), that the page still fits
//!   the budget and the month (`discovery_usage`), and the test-mode `PaidSearch` effect; then it
//!   asks Outscraper with the sealed key from `ss_connections`, stores the prospects (a number on
//!   the stop list is skipped and counted blocked, a place already known is skipped), writes the
//!   page's `ss_campaign_runs` row once, adds the cost to the campaign and the results to the
//!   month, and lets `campaigns::continue_finding` complete the campaign at its target or budget.
//!   One find job buys one page; the job's repeated call for that page is free (the run row the
//!   job claimed is found again and nothing is bought twice), and a retry of a claimed page
//!   whose buy never landed re-runs every check above before the provider is called again.
//!   When the job finishes, the jobs
//!   route calls `continue_finding`, which queues the next page's job.
//! * `GET /api/ss/agent/campaigns/{id}`: the job's campaign, for the page it is about to buy.
//! * `GET /api/ss/agent/prospects/{id}/facts`: what scoring reads about one prospect (never its
//!   number).
//! * `POST /api/ss/agent/prospects/{id}/observations { observations, fitNoteMatch }`: the agent's
//!   website observations, validated by Colony's qualify contract; the server computes the fit
//!   score (T14) from the stored rating and reviews and stores it. An observation set with a
//!   `not_checked` signal leaves the score null.
//!
//! Cost shape (one page is 20 results; the store module states each query's shape and the scale
//! test measures them at 500,000 businesses): scope and campaign checks are primary key probes
//! under the campaign row lock; the page claim is one insert on the `(campaign_id, page_no)`
//! unique index; storing is one `unnest` insert probed on the three unique indexes; the stop
//! check is one probe per number on the stop list's unique index; charging and usage are one
//! primary key update each. The provider call happens outside any transaction.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use buzz_core::ss::clock::Clock;
use buzz_core::ss::jobs::JobType;
use buzz_core::ss::testmode::Effect;
use buzz_core::tenant::SS_COMMUNITY_ID;
use chrono::{Datelike, NaiveDate};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;
use zeroize::Zeroizing;

use buzz_core::qualify::{
    validate_qualify_observation_action, QualifyObservation, QualifyObservationAction,
    QualifySignal,
};
use buzz_core::ss::fit::{self, ObservationState};
use buzz_db::ss_discovery_runs::{self as store, ProspectToStore, RunRow};

use super::activity::{self, Actor, Entry, Target};
use super::campaigns;
use super::connections::{self, ConnectionKind};
use super::job_token::{self, JobAuth};
use super::permission::ApiError;
use super::settings;
use super::stop_list;

/// Results one page buys (Outscraper pages in steps of 20).
pub const PAGE_SIZE: i32 = 20;
/// The setting that prices one result, in cents.
pub const COST_PER_RESULT_KEY: &str = "discovery.cost_per_result_cents";
/// The setting that says how good a fit counts as strong.
pub const STRONG_FIT_KEY: &str = "discovery.strong_fit_min";

const MAX_BODY_BYTES: usize = 64 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const POLL_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_POLL_ATTEMPTS: usize = 30;
const MAX_UPSTREAM_BYTES: usize = 8 * 1024 * 1024;
/// Where asynchronous Outscraper requests are polled (the same host Colony's client uses).
const POLL_BASE: &str = "https://api.outscraper.cloud";

/// What the discovery routes hold.
#[derive(Clone)]
pub struct DiscoveryState {
    /// The relay's database pool, running as `ss_app`.
    pub pool: PgPool,
    /// Where "now" comes from (the relay's clock, the test clock on dev and canary).
    pub clock: Arc<dyn Clock>,
    /// The connections state: the KEK that opens the sealed Outscraper key.
    pub connections: Arc<connections::ConnectionsState>,
    /// The search provider. `None` builds the Outscraper client from the sealed key per call;
    /// tests inject a client pointed at a local stub (or a fake).
    pub provider: Option<Arc<dyn SearchProvider>>,
    /// The most results one month may buy through this proxy.
    pub monthly_cap: i32,
    /// The search API base to build the provider against. `None` reads `SS_OUTSCRAPER_API_BASE`
    /// (the deployed redirect to a stub, canary); tests point it at their mock server.
    pub search_base: Option<String>,
    /// The poll base for asynchronous provider replies. `None` uses Outscraper's poll host;
    /// tests point it at their mock server too.
    pub poll_base: Option<String>,
}

impl axum::extract::FromRef<DiscoveryState> for PgPool {
    fn from_ref(state: &DiscoveryState) -> PgPool {
        state.pool.clone()
    }
}

// ---- the provider ----------------------------------------------------------------------------

/// One place a provider page returned, reduced to what a prospect needs.
#[derive(Debug, Clone, PartialEq)]
pub struct RawPlace {
    /// Business name.
    pub name: String,
    /// Google place id, when given.
    pub place_id: Option<String>,
    /// Phone as digits only, when the provider gave a usable one.
    pub wa_id: Option<String>,
    /// Website address, when given.
    pub website: Option<String>,
    /// Email address, when given.
    pub email: Option<String>,
    /// Rating times 100.
    pub rating_hundredths: Option<i32>,
    /// Review count.
    pub review_count: Option<i32>,
    /// City, when given.
    pub city: Option<String>,
    /// Street address, when given.
    pub address: Option<String>,
}

/// Why a provider page could not be bought. Carries no provider detail (and never the key).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderError {
    /// The key was rejected.
    Auth,
    /// The account has no credits.
    Credits,
    /// The provider is busy.
    Busy,
    /// The provider did not answer usefully.
    Unavailable,
}

/// One page of search results from a provider.
#[async_trait]
pub trait SearchProvider: Send + Sync {
    /// Buy one page: `limit` results starting at `skip` for `query` (and `region`, when known).
    async fn search_page(
        &self,
        query: &str,
        region: Option<&str>,
        limit: u32,
        skip: u32,
    ) -> Result<Vec<RawPlace>, ProviderError>;
}

/// The Outscraper client: Colony's `api/discovery.rs` wire shape (`maps/search-v3`, asynchronous
/// requests polled to completion, the key in a sensitive header, no redirects), with the sealed
/// key from `ss_connections` instead of the relay operator's environment key.
pub struct OutscraperProvider {
    search_base: Option<String>,
    poll_base: Option<String>,
    key: Zeroizing<String>,
    client: reqwest::Client,
    poll_interval: Duration,
}

impl OutscraperProvider {
    /// A client against `search_base` (and `poll_base` for asynchronous replies).
    pub fn new(search_base: &str, poll_base: &str, key: Zeroizing<String>) -> Self {
        Self {
            search_base: super::connections::probe::valid_base(search_base),
            poll_base: super::connections::probe::valid_base(poll_base),
            key,
            client: reqwest::Client::builder()
                .timeout(REQUEST_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap_or_else(|_| reqwest::Client::new()),
            poll_interval: Duration::from_secs(2),
        }
    }

    /// Shorten the poll wait (tests).
    #[cfg(test)]
    pub fn with_poll_interval(mut self, interval: Duration) -> Self {
        self.poll_interval = interval;
        self
    }
}

fn digits_only(phone: &str) -> Option<String> {
    let digits: String = phone.chars().filter(char::is_ascii_digit).collect();
    (6..=15_usize).contains(&digits.len()).then_some(digits)
}

fn place_text(
    row: &serde_json::Map<String, Value>,
    keys: &[&str],
    max_chars: usize,
) -> Option<String> {
    keys.iter().find_map(|key| {
        row.get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(|value| value.chars().take(max_chars).collect())
    })
}

fn normalize_place(row: &Value) -> Option<RawPlace> {
    let object = row.as_object()?;
    let name = place_text(object, &["name"], 200)?;
    let number = |keys: &[&str]| -> Option<f64> {
        keys.iter().find_map(|key| match object.get(*key) {
            Some(Value::Number(n)) => n.as_f64(),
            Some(Value::String(text)) => text.trim().parse().ok(),
            _ => None,
        })
    };
    let rating = number(&["rating"])
        .filter(|r| (0.0..=5.0).contains(r))
        .map(|r| (r * 100.0).round() as i32);
    let reviews = number(&["reviews"])
        .filter(|r| *r >= 0.0)
        .map(|r| r.round() as i32);
    Some(RawPlace {
        name,
        place_id: place_text(object, &["place_id", "google_id"], 256),
        wa_id: place_text(object, &["phone"], 50).and_then(|p| digits_only(&p)),
        website: place_text(object, &["website", "site"], 2048)
            .filter(|w| url::Url::parse(w).is_ok()),
        email: place_text(object, &["email_1", "email"], 254).filter(|e| e.contains('@')),
        rating_hundredths: rating,
        review_count: reviews,
        city: place_text(object, &["city"], 120),
        address: place_text(object, &["full_address", "address"], 400),
    })
}

fn result_rows(body: &Value) -> Vec<&Value> {
    let Some(data) = body.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };
    match data.first() {
        Some(Value::Array(rows)) => rows.iter().collect(),
        Some(Value::Object(_)) => data.iter().collect(),
        _ => Vec::new(),
    }
}

async fn read_limited(response: reqwest::Response) -> Result<Vec<u8>, ProviderError> {
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| ProviderError::Unavailable)?;
        if body.len().saturating_add(chunk.len()) > MAX_UPSTREAM_BYTES {
            return Err(ProviderError::Unavailable);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

fn failure_for(status: u16) -> ProviderError {
    match status {
        401 | 403 => ProviderError::Auth,
        402 => ProviderError::Credits,
        429 => ProviderError::Busy,
        _ => ProviderError::Unavailable,
    }
}

async fn get_json(
    client: &reqwest::Client,
    url: url::Url,
    key_header: reqwest::header::HeaderValue,
    timeout: Duration,
) -> Result<Value, ProviderError> {
    let response = client
        .get(url)
        .header("x-api-key", key_header)
        .timeout(timeout)
        .send()
        .await
        .map_err(|_| ProviderError::Unavailable)?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(failure_for(status));
    }
    let body = read_limited(response).await?;
    serde_json::from_slice(&body).map_err(|_| ProviderError::Unavailable)
}

fn body_failed(body: &Value) -> bool {
    matches!(body.get("error"), Some(Value::Bool(true)))
        || matches!(body.get("error"), Some(Value::String(text)) if !text.trim().is_empty())
        || body.get("status").and_then(Value::as_str) == Some("Error")
}

#[async_trait]
impl SearchProvider for OutscraperProvider {
    async fn search_page(
        &self,
        query: &str,
        region: Option<&str>,
        limit: u32,
        skip: u32,
    ) -> Result<Vec<RawPlace>, ProviderError> {
        let (Some(search_base), Some(key_header)) = (
            self.search_base.as_deref(),
            connections::outscraper::key_header(&self.key),
        ) else {
            return Err(ProviderError::Unavailable);
        };
        let mut url = url::Url::parse(&format!("{search_base}/maps/search-v3"))
            .map_err(|_| ProviderError::Unavailable)?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("query", query);
            pairs.append_pair("limit", &limit.to_string());
            pairs.append_pair("organizationsPerQueryLimit", &limit.to_string());
            pairs.append_pair("skipPlaces", &skip.to_string());
            pairs.append_pair("language", "en");
            pairs.append_pair("async", "false");
            if let Some(region) = region {
                pairs.append_pair("region", region);
            }
        }
        let first = get_json(&self.client, url, key_header.clone(), REQUEST_TIMEOUT).await?;
        if body_failed(&first) {
            return Err(ProviderError::Unavailable);
        }
        let body = if first.get("status").and_then(Value::as_str) == Some("Pending") {
            let id = first
                .get("id")
                .and_then(Value::as_str)
                .filter(|id| {
                    (1..=128).contains(&id.len())
                        && id
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                })
                .ok_or(ProviderError::Unavailable)?
                .to_owned();
            let poll_base = self
                .poll_base
                .as_deref()
                .ok_or(ProviderError::Unavailable)?;
            let mut done = None;
            for _ in 0..MAX_POLL_ATTEMPTS {
                tokio::time::sleep(self.poll_interval).await;
                let url = url::Url::parse(&format!("{poll_base}/requests/{id}"))
                    .map_err(|_| ProviderError::Unavailable)?;
                let polled = get_json(&self.client, url, key_header.clone(), POLL_TIMEOUT).await?;
                if body_failed(&polled) {
                    return Err(ProviderError::Unavailable);
                }
                if polled.get("status").and_then(Value::as_str) == Some("Success") {
                    done = Some(polled);
                    break;
                }
            }
            done.ok_or(ProviderError::Unavailable)?
        } else {
            first
        };
        Ok(result_rows(&body)
            .iter()
            .take(limit as usize)
            .filter_map(|row| normalize_place(row))
            .collect())
    }
}

// ---- errors ----------------------------------------------------------------------------------

fn refuse(status: StatusCode, code: &'static str, message: &'static str) -> Response {
    ApiError {
        status,
        code,
        message,
    }
    .into_response()
}

fn job_scope() -> Response {
    refuse(
        StatusCode::FORBIDDEN,
        "job_scope",
        "This job may not use that campaign.",
    )
}

fn provider_failed(kind: ProviderError) -> Response {
    let (code, message) = match kind {
        ProviderError::Auth => (
            "discovery_provider_auth",
            "The search provider rejected the key.",
        ),
        ProviderError::Credits => (
            "discovery_provider_credits",
            "The search provider has no credits left.",
        ),
        ProviderError::Busy => (
            "discovery_provider_busy",
            "The search provider is busy. Try again in a minute.",
        ),
        ProviderError::Unavailable => (
            "discovery_provider_unavailable",
            "The search provider did not answer. Try again.",
        ),
    };
    refuse(StatusCode::BAD_GATEWAY, code, message)
}

fn not_configured() -> Response {
    refuse(
        StatusCode::BAD_GATEWAY,
        "discovery_not_configured",
        "Prospect search is not set up yet.",
    )
}

fn db(error: sqlx::Error) -> Response {
    ApiError::from(error).into_response()
}

/// First day of the UTC month containing `now` (the usage counter's month).
fn month_start(now: chrono::DateTime<chrono::Utc>) -> NaiveDate {
    NaiveDate::from_ymd_opt(now.year(), now.month(), 1).unwrap_or_else(|| now.date_naive())
}

async fn setting_cents(conn: &mut PgConnection, key: &str, fallback: i64) -> Result<i64, Response> {
    let value = settings::get_conn(conn, key)
        .await
        .map_err(|e| match e {
            settings::SettingError::Database(db) => ApiError::from(db),
            _ => ApiError::internal(),
        })
        .map_err(IntoResponse::into_response)?;
    Ok(value.as_i64().unwrap_or(fallback))
}

/// The sealed Outscraper key, opened for one call. Never logged, never returned.
async fn sealed_key(state: &DiscoveryState) -> Result<Zeroizing<String>, Response> {
    let Some(kek) = state.connections.kek.as_deref() else {
        return Err(not_configured());
    };
    let mut conn = state.pool.acquire().await.map_err(db)?;
    let row: Option<(Option<Vec<u8>>, Option<String>)> = sqlx::query_as(
        "SELECT sealed_secret, kek_id FROM ss_connections WHERE kind = 'outscraper'",
    )
    .fetch_optional(&mut *conn)
    .await
    .map_err(db)?;
    let (Some(sealed), Some(kek_id)) = row.unwrap_or((None, None)) else {
        return Err(not_configured());
    };
    connections::open_sealed(kek, ConnectionKind::Outscraper, &kek_id, &sealed)
        .map_err(|_| not_configured())
}

async fn provider_for(state: &DiscoveryState) -> Result<Arc<dyn SearchProvider>, Response> {
    if let Some(provider) = &state.provider {
        return Ok(Arc::clone(provider));
    }
    let key = sealed_key(state).await?;
    let base = state
        .search_base
        .clone()
        .or_else(super::p2_config::outscraper_base)
        .ok_or_else(not_configured)?;
    let poll_base = state.poll_base.as_deref().unwrap_or(POLL_BASE);
    Ok(Arc::new(OutscraperProvider::new(&base, poll_base, key)) as Arc<dyn SearchProvider>)
}

// ---- POST /api/ss/agent/discovery/search ------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchBody {
    #[serde(rename = "campaignId")]
    campaign_id: Uuid,
}

/// What the pre-provider transaction decided.
enum Claim {
    /// Buy this page (the run row is claimed; its outcome is recorded after the call).
    Buy {
        run: RunRow,
        job_id: Uuid,
        query: String,
        cost_per_result: i64,
    },
}

fn page_json(
    campaign: &buzz_db::ss_campaigns::CampaignRow,
    run: &RunRow,
    stored: i64,
    blocked: i64,
    cached: bool,
) -> Value {
    json!({
        "campaignId": campaign.id,
        "pageNo": run.page_no,
        "results": run.results,
        "stored": stored,
        "blocked": blocked,
        "costCents": run.cost_cents,
        "spentCents": campaign.spent_cents,
        "found": campaign.found_count,
        "target": campaign.target,
        "status": campaign.status,
        "cached": cached,
        "simulated": false,
    })
}

async fn search(
    State(st): State<DiscoveryState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Response, Response> {
    let body: SearchBody = serde_json::from_slice(&body)
        .map_err(|_| refuse(StatusCode::BAD_REQUEST, "bad_body", "Send { campaignId }."))?;
    let campaign_id = body.campaign_id;
    let now = st.clock.now();

    // Transaction 1: the job, the scope, the campaign lock, every pre-provider check, and the
    // page claim. Commits so a simulation line, a completion and the claim survive the call out.
    let claim = {
        let mut tx = st.pool.begin().await.map_err(db)?;
        let job = job_token::verify(&mut tx, job_token::bearer(&headers), true)
            .await
            .map_err(|e| ApiError::from(e).into_response())?;
        let auth = JobAuth::from_job(&job).map_err(IntoResponse::into_response)?;
        if !matches!(
            auth.job_type,
            JobType::ScoutFindProspects | JobType::ScoutReadPages
        ) || !auth.scope.allows_campaign(campaign_id)
        {
            return Err(job_scope());
        }
        let campaign = buzz_db::ss_campaigns::get_for_update(&mut tx, campaign_id)
            .await
            .map_err(db)?
            .ok_or_else(ApiError::not_found)
            .map_err(IntoResponse::into_response)?;

        // A retry of the page this job already bought is free.
        let claimed = store::run_for_job(&mut tx, campaign_id, auth.job_id)
            .await
            .map_err(db)?;
        if let Some(run) = &claimed {
            if run.status == "ok" {
                let view = page_json(&campaign, run, i64::from(run.results), 0, true);
                tx.rollback().await.map_err(db)?;
                return Ok(Json(view).into_response());
            }
        }
        // Every buy runs the same pre-provider checks, a fresh page and a retry of a claimed
        // page whose buy never landed alike. The claimed page is bought again under its same
        // page number, but only once the checks pass now.
        {
            if campaign.status != "finding" {
                return Err(refuse(
                    StatusCode::CONFLICT,
                    "campaign_not_finding",
                    "This campaign is not finding prospects.",
                ));
            }
            if campaign.found_count >= campaign.target {
                campaigns::continue_finding(&mut tx, campaign_id, now)
                    .await
                    .map_err(IntoResponse::into_response)?;
                tx.commit().await.map_err(db)?;
                return Err(refuse(
                    StatusCode::CONFLICT,
                    "campaign_complete",
                    "This campaign already found its target.",
                ));
            }
            let cost_per_result = setting_cents(&mut tx, COST_PER_RESULT_KEY, 75).await?;
            let page_cost = i64::from(PAGE_SIZE) * cost_per_result;
            if campaign.spent_cents + page_cost > campaign.budget_cents {
                // The next page does not fit the budget: the campaign is complete.
                buzz_db::ss_campaigns::set_status(&mut tx, campaign_id, "complete", Some(now))
                    .await
                    .map_err(db)?;
                activity::record(
                    &mut tx,
                    Entry {
                        actor: Actor::system(),
                        action: "campaign.completed",
                        target: Target::new("campaign", campaign_id),
                        details: json!({
                            "found": campaign.found_count,
                            "target": campaign.target,
                            "spentCents": campaign.spent_cents,
                            "budgetCents": campaign.budget_cents,
                        }),
                    },
                )
                .await
                .map_err(|e| ApiError::from(e).into_response())?;
                tx.commit().await.map_err(db)?;
                return Err(refuse(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "budget_exhausted",
                    "The next page does not fit this campaign's budget.",
                ));
            }
            let used = store::usage_this_month(&mut tx, SS_COMMUNITY_ID, month_start(now))
                .await
                .map_err(db)?;
            if i64::from(used) + i64::from(PAGE_SIZE) > i64::from(st.monthly_cap) {
                return Err(refuse(
                    StatusCode::TOO_MANY_REQUESTS,
                    "monthly_limit",
                    "This month's prospect search allowance is used up.",
                ));
            }
            let page_no_preview = match &claimed {
                Some(run) => run.page_no,
                None => store::next_page_no(&mut tx, campaign_id)
                    .await
                    .map_err(db)?,
            };
            let decision = super::testmode::effect(
                &mut tx,
                buzz_core::ss::jobs::AgentSlug::Scout,
                Effect::PaidSearch,
                &campaign_id.to_string(),
            )
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "paid search effect decision failed; refusing");
                ApiError::internal().into_response()
            })?;
            if decision == buzz_core::ss::testmode::Decision::Simulate {
                tx.commit().await.map_err(db)?;
                return Ok(Json(json!({
                    "campaignId": campaign_id,
                    "pageNo": page_no_preview,
                    "results": 0,
                    "stored": 0,
                    "blocked": 0,
                    "costCents": 0,
                    "spentCents": campaign.spent_cents,
                    "found": campaign.found_count,
                    "target": campaign.target,
                    "status": campaign.status,
                    "cached": false,
                    "simulated": true,
                }))
                .into_response());
            }
            let query = search_query(&campaign);
            let run = match claimed {
                Some(run) => run,
                None => store::claim_page(&mut tx, campaign_id, page_no_preview, auth.job_id, now)
                    .await
                    .map_err(db)?
                    .ok_or_else(|| ApiError::internal().into_response())?,
            };
            tx.commit().await.map_err(db)?;
            Claim::Buy {
                run,
                job_id: auth.job_id,
                query,
                cost_per_result,
            }
        }
    };
    let Claim::Buy {
        run,
        job_id,
        query,
        cost_per_result,
    } = claim;

    // The provider call, outside any transaction (it can take a minute).
    let provider = provider_for(&st).await;
    let places = match provider {
        Ok(provider) => {
            let skip = u32::try_from((run.page_no - 1) * PAGE_SIZE).unwrap_or(0);
            match provider
                .search_page(&query, None, PAGE_SIZE as u32, skip)
                .await
            {
                Ok(places) => places,
                Err(kind) => {
                    fail_run(&st, run.id, kind).await;
                    return Err(provider_failed(kind));
                }
            }
        }
        Err(response) => {
            fail_run(&st, run.id, ProviderError::Unavailable).await;
            return Err(response);
        }
    };

    // Transaction 2: store, charge, count, and let the campaign complete if it is done.
    let mut tx = st.pool.begin().await.map_err(db)?;
    let campaign = buzz_db::ss_campaigns::get_for_update(&mut tx, campaign_id)
        .await
        .map_err(db)?
        .ok_or_else(ApiError::not_found)
        .map_err(IntoResponse::into_response)?;
    let fresh = store::run_for_job(&mut tx, campaign_id, job_id)
        .await
        .map_err(db)?;
    if fresh
        .as_ref()
        .is_some_and(|r| r.id == run.id && r.status == "ok")
    {
        // Another call of this job landed the page meanwhile: free.
        let view = page_json(&campaign, &fresh.expect("checked"), 0, 0, true);
        tx.rollback().await.map_err(db)?;
        return Ok(Json(view).into_response());
    }
    let numbers: Vec<String> = places.iter().filter_map(|p| p.wa_id.clone()).collect();
    let stopped = stop_list::contains_any(&mut tx, &numbers)
        .await
        .map_err(db)?;
    let blocked = numbers
        .iter()
        .filter(|n| stopped.contains(n.as_str()))
        .count() as i64;
    let first_type = campaign
        .business_type_ids
        .first()
        .cloned()
        .or_else(|| campaign.search_tags.first().cloned());
    let to_store: Vec<ProspectToStore> = places
        .iter()
        .filter(|p| p.wa_id.as_deref().is_none_or(|wa| !stopped.contains(wa)))
        .map(|p| {
            let area = p
                .city
                .clone()
                .or_else(|| p.address.clone())
                .unwrap_or_else(|| campaign.location.clone());
            ProspectToStore {
                name: p.name.clone(),
                wa_id: p.wa_id.clone(),
                email: p.email.clone(),
                website: p.website.clone(),
                industry_id: first_type.clone(),
                business_type_id: first_type.clone(),
                location: Some(area.clone()),
                area_key: area.clone(),
                google_place_id: p.place_id.clone(),
                dedupe_key: buzz_db::ss_businesses::dedupe_key(&p.name, &area),
                rating_hundredths: p.rating_hundredths,
                review_count: p.review_count,
            }
        })
        .collect();
    let inserted = store::insert_prospects(&mut tx, campaign_id, &to_store)
        .await
        .map_err(db)?;
    let results = i32::try_from(places.len()).unwrap_or(i32::MAX);
    let cost_cents = i64::from(results) * cost_per_result;
    store::finish_run(&mut tx, run.id, results, cost_cents, "ok", None)
        .await
        .map_err(db)?;
    store::charge_campaign(
        &mut tx,
        campaign_id,
        i32::try_from(inserted.len()).unwrap_or(i32::MAX),
        cost_cents,
    )
    .await
    .map_err(db)?;
    store::add_usage(&mut tx, SS_COMMUNITY_ID, month_start(now), results, now)
        .await
        .map_err(db)?;
    campaigns::continue_finding(&mut tx, campaign_id, now)
        .await
        .map_err(IntoResponse::into_response)?;
    let updated = buzz_db::ss_campaigns::get(&mut tx, campaign_id)
        .await
        .map_err(db)?
        .ok_or_else(ApiError::internal)
        .map_err(IntoResponse::into_response)?;
    let finished = RunRow {
        results,
        cost_cents,
        ..run.clone()
    };
    let view = page_json(&updated, &finished, inserted.len() as i64, blocked, false);
    tx.commit().await.map_err(db)?;
    Ok(Json(view).into_response())
}

fn search_query(campaign: &buzz_db::ss_campaigns::CampaignRow) -> String {
    let terms = if campaign.search_tags.is_empty() {
        campaign.business_type_ids.join(" ")
    } else {
        campaign.search_tags.join(" ")
    };
    format!("{terms}, {}", campaign.location)
}

async fn fail_run(state: &DiscoveryState, run_id: Uuid, kind: ProviderError) {
    let code = match kind {
        ProviderError::Auth => "provider_auth",
        ProviderError::Credits => "provider_credits",
        ProviderError::Busy => "provider_busy",
        ProviderError::Unavailable => "provider_unavailable",
    };
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(_) => return,
    };
    let _ = store::finish_run(&mut conn, run_id, 0, 0, "failed", Some(code)).await;
}

// ---- GET campaign / facts, POST observations ---------------------------------------------------

fn scope_allows(auth: &JobAuth, campaign: Option<Uuid>, prospect: Uuid) -> bool {
    matches!(
        auth.job_type,
        JobType::ScoutFindProspects | JobType::ScoutReadPages
    ) && (auth.scope.allows_prospect(prospect)
        || campaign.is_some_and(|c| auth.scope.allows_campaign(c)))
}

async fn one_campaign(
    State(st): State<DiscoveryState>,
    auth: JobAuth,
    Path(id): Path<Uuid>,
) -> Result<Response, Response> {
    if !matches!(
        auth.job_type,
        JobType::ScoutFindProspects | JobType::ScoutReadPages
    ) || !auth.scope.allows_campaign(id)
    {
        return Err(job_scope());
    }
    let mut conn = st.pool.acquire().await.map_err(db)?;
    let campaign = buzz_db::ss_campaigns::get(&mut conn, id)
        .await
        .map_err(db)?
        .ok_or_else(|| ApiError::not_found().into_response())?;
    Ok(Json(campaigns::campaign_json(&campaign)).into_response())
}

fn facts_json(facts: &store::FactsRow) -> Value {
    json!({
        "id": facts.id,
        "name": facts.name,
        "website": facts.website,
        "industryId": facts.industry_id,
        "businessTypeId": facts.business_type_id,
        "location": facts.location,
        "ratingHundredths": facts.rating_hundredths,
        "reviewCount": facts.review_count,
        "hasWhatsapp": facts.has_whatsapp,
        "fit": facts.fit_score,
        "fitSignals": facts.fit_signals,
    })
}

async fn facts(
    State(st): State<DiscoveryState>,
    auth: JobAuth,
    Path(id): Path<Uuid>,
) -> Result<Response, Response> {
    let mut conn = st.pool.acquire().await.map_err(db)?;
    let facts = store::prospect_facts(&mut conn, id)
        .await
        .map_err(db)?
        .ok_or_else(|| ApiError::not_found().into_response())?;
    if !scope_allows(&auth, facts.campaign_id, id) {
        return Err(job_scope());
    }
    Ok(Json(facts_json(&facts)).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ObservationsBody {
    observations: Vec<QualifyObservation>,
    #[serde(default)]
    fit_note_match: Option<bool>,
}

fn fit_signal(signal: QualifySignal) -> fit::Signal {
    match signal {
        QualifySignal::NoWebsite => fit::Signal::NoWebsite,
        QualifySignal::SiteDown => fit::Signal::SiteDown,
        QualifySignal::NoHttps => fit::Signal::NoHttps,
        QualifySignal::NotMobileFriendly => fit::Signal::NotMobileFriendly,
        QualifySignal::NoOnlineBooking => fit::Signal::NoOnlineBooking,
        QualifySignal::NoWhatsappLink => fit::Signal::NoWhatsappLink,
        QualifySignal::HasWhatsappLink => fit::Signal::HasWhatsappLink,
        QualifySignal::RunningAds => fit::Signal::RunningAds,
        QualifySignal::StaleSite => fit::Signal::StaleSite,
        QualifySignal::SiteBuilder => fit::Signal::SiteBuilder,
        QualifySignal::IncumbentBuilder => fit::Signal::IncumbentBuilder,
        QualifySignal::SocialLinks => fit::Signal::SocialLinks,
        QualifySignal::PublicEmail => fit::Signal::PublicEmail,
    }
}

async fn observations(
    State(st): State<DiscoveryState>,
    auth: JobAuth,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, Response> {
    let body: ObservationsBody = serde_json::from_slice(&body).map_err(|_| {
        refuse(
            StatusCode::BAD_REQUEST,
            "bad_body",
            "Send { observations, fitNoteMatch }.",
        )
    })?;
    let invalid = || {
        refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_observations",
            "Those observations do not pass the qualification checks.",
        )
    };
    let run_id = body
        .observations
        .first()
        .map(|o| o.run_id)
        .ok_or_else(invalid)?;
    if body.observations.iter().any(|o| o.run_id != run_id) {
        return Err(invalid());
    }
    let mut checked_signals: Vec<QualifySignal> = Vec::new();
    for observation in &body.observations {
        if !checked_signals.contains(&observation.signal) {
            checked_signals.push(observation.signal);
        }
    }
    let action = QualifyObservationAction {
        schema_version: buzz_core::business_records::BUSINESS_RECORD_SCHEMA_VERSION,
        lead_id: id,
        run_id,
        expected_head_event_id: None,
        checked_signals,
        observations: body.observations.clone(),
    };
    validate_qualify_observation_action(&action).map_err(|_| invalid())?;

    let now = st.clock.now();
    let mut tx = st.pool.begin().await.map_err(db)?;
    let facts = store::prospect_facts(&mut tx, id)
        .await
        .map_err(db)?
        .ok_or_else(|| ApiError::not_found().into_response())?;
    if !scope_allows(&auth, facts.campaign_id, id) {
        return Err(job_scope());
    }
    let scored = fit::score(&fit::FitInput {
        rating_hundredths: facts.rating_hundredths.map(i64::from),
        review_count: facts.review_count.map(i64::from),
        observations: body
            .observations
            .iter()
            .map(|o| fit::Observation {
                signal: fit_signal(o.signal),
                state: match o.state {
                    buzz_core::qualify::QualifyObservationState::Observed => {
                        ObservationState::Observed
                    }
                    buzz_core::qualify::QualifyObservationState::NotChecked => {
                        ObservationState::NotChecked
                    }
                },
                confidence: o.confidence,
            })
            .collect(),
    });
    let strong = setting_cents(&mut tx, STRONG_FIT_KEY, 85)
        .await
        .map(|v| i16::try_from(v).unwrap_or(85))?;
    let (score, band, parts) = match &scored {
        Some(fit_score) => (
            Some(i16::from(fit_score.score)),
            Some(
                match fit::band(fit_score.score, u8::try_from(strong).unwrap_or(85)) {
                    fit::Band::Strong => "strong",
                    fit::Band::Possible => "possible",
                },
            ),
            serde_json::to_value(&fit_score.parts).unwrap_or(Value::Null),
        ),
        None => (None, None, Value::Null),
    };
    let signals = json!({
        "parts": parts,
        "fitNoteMatch": body.fit_note_match,
        "observations": body.observations.iter().map(|o| json!({
            "signal": o.signal,
            "state": o.state,
            "confidence": o.confidence,
        })).collect::<Vec<_>>(),
    });
    store::set_fit(&mut tx, id, score, signals, now)
        .await
        .map_err(db)?;
    tx.commit().await.map_err(db)?;
    Ok(Json(json!({
        "businessId": id,
        "fitScore": score,
        "band": band,
        "parts": parts,
    }))
    .into_response())
}

/// The Scout's discovery tools. Every route needs a job claim token for the named campaign.
pub fn router(state: DiscoveryState) -> Router {
    Router::new()
        .route("/api/ss/agent/discovery/search", post(search))
        .route("/api/ss/agent/campaigns/{id}", get(one_campaign))
        .route("/api/ss/agent/prospects/{id}/facts", get(facts))
        .route(
            "/api/ss/agent/prospects/{id}/observations",
            post(observations),
        )
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones_become_digits_or_nothing() {
        assert_eq!(
            digits_only("+27 82 555 0144").as_deref(),
            Some("27825550144")
        );
        assert_eq!(digits_only("(082) 555-0144").as_deref(), Some("0825550144"));
        assert_eq!(digits_only("call us"), None);
        assert_eq!(digits_only("123"), None);
    }

    #[test]
    fn a_page_of_outscraper_rows_normalizes() {
        let body = json!({
            "data": [[
                {"name": "Bakery One", "place_id": "p1", "phone": "+27 82 555 0001",
                 "rating": 4.6, "reviews": 38, "website": "https://example.test"},
                {"phone": "no name row"},
                {"name": "Salon Two", "rating": 9.9, "reviews": -1}
            ]]
        });
        let rows = result_rows(&body);
        let places: Vec<RawPlace> = rows.iter().filter_map(|r| normalize_place(r)).collect();
        assert_eq!(places.len(), 2);
        assert_eq!(places[0].wa_id.as_deref(), Some("27825550001"));
        assert_eq!(places[0].rating_hundredths, Some(460));
        assert_eq!(places[0].review_count, Some(38));
        assert_eq!(
            places[1].rating_hundredths, None,
            "an out of range rating is dropped"
        );
    }

    #[test]
    fn the_month_starts_on_the_first() {
        let now = chrono::DateTime::parse_from_rfc3339("2026-12-19T10:00:00Z")
            .expect("a date")
            .with_timezone(&chrono::Utc);
        assert_eq!(
            month_start(now),
            NaiveDate::from_ymd_opt(2026, 12, 1).expect("a date")
        );
    }
}
