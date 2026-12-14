//! Postgres backed proofs for the discovery search proxy and prospect ingest (P2-T22).
//!
//! All `#[ignore = "requires Postgres"]` like the other Signal Story database tests: the Postgres
//! lane runs them with `--run-ignored ignored-only`. The routes under test are
//! `discovery::router` (the same function the relay serves) with the seal of `ss_connections`
//! opened for real, against a local stub of the Outscraper API (`probe::mock`). No real search,
//! no real key.
//!
//! `SS_SCALE=full` seeds the phase's ten-times size (500,000 businesses) for the plan check;
//! without it a small set is seeded so the lane stays fast.

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::Method;
use axum::Router;
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

use buzz_core::ss::p2_runtime::TESTMODE_GLOBAL_KEY;

use super::campaigns;
use super::connections::{probe::mock, ConnectionKind};
use super::discovery::{self, DiscoveryState};
use super::jobs::{self, JobsState};
use super::perf_bar::time_bar_ms;
use super::settings;
use super::test_support::{ManualClock, TestApp, TestClient};

const KEY: &str = "os-test-key-0123456789abcdef";

async fn bearer_call(
    router: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let mut request = Request::builder()
        .method(Method::from_bytes(method.as_bytes()).expect("a method"))
        .uri(uri);
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let body = match body {
        Some(value) => {
            request = request.header("content-type", "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(request.body(body).expect("build the request"))
        .await
        .expect("the router answers");
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("read the body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// `n` provider rows starting at `first` (rating 4.6, 38 reviews unless varied by the caller).
fn places(n: i64, first: i64) -> Value {
    let rows: Vec<Value> = (0..n)
        .map(|k| {
            let i = first + k;
            json!({
                "name": format!("Bakery {i}"),
                "place_id": format!("place-{i}"),
                "phone": format!("+27 82 555 {i:04}"),
                "website": "https://example.test",
                "rating": 4.6,
                "reviews": 38,
                "city": "Cape Town",
            })
        })
        .collect();
    json!({ "data": [rows] })
}

struct Fixture {
    app: TestApp,
    clock: Arc<ManualClock>,
    admin: TestClient,
    admin_id: Uuid,
    computer: Uuid,
}

impl Fixture {
    async fn new() -> Self {
        let app = TestApp::new().await;
        let clock = Arc::new(ManualClock::default());
        let owner = app.owner_admin.clone();
        let computer: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_computers (device_pubkey, name, platform, app_version, linked_by) \
             VALUES ($1, 'Studio Mac', 'macos', '0.1.0', $2) RETURNING id",
        )
        .bind(&owner.device)
        .bind(owner.id)
        .fetch_one(&app.db.owner)
        .await
        .expect("insert a computer");
        for slug in [
            "scout",
            "messenger",
            "designer",
            "support",
            "success",
            "publisher",
            "bookkeeper",
        ] {
            let home = (slug == "scout").then_some(computer);
            sqlx::query(
                "INSERT INTO ss_agents (slug, owner_admin_id, daily_job_cap, home_computer_id) \
                 VALUES ($1, $2, 100, $3) \
                 ON CONFLICT (slug) DO UPDATE SET owner_admin_id = EXCLUDED.owner_admin_id, \
                     home_computer_id = EXCLUDED.home_computer_id, daily_job_cap = 100",
            )
            .bind(slug)
            .bind(owner.id)
            .bind(home)
            .execute(&app.db.owner)
            .await
            .expect("insert an agent");
        }
        Self {
            admin_id: owner.id,
            admin: app.as_admin_with(&owner, campaigns::router(app.db.app.clone(), clock.clone())),
            app,
            clock,
            computer,
        }
    }

    fn routes(&self, base: &str, monthly_cap: i32) -> Router {
        self.routes_with(base, monthly_cap, None)
    }

    fn routes_with(
        &self,
        base: &str,
        monthly_cap: i32,
        provider: Option<Arc<dyn discovery::SearchProvider>>,
    ) -> Router {
        discovery::router(DiscoveryState {
            pool: self.app.db.app.clone(),
            clock: self.clock.clone(),
            connections: Arc::clone(&self.app.connections),
            provider,
            monthly_cap,
            search_base: Some(base.to_owned()),
            poll_base: Some(base.to_owned()),
        })
        .merge(campaigns::router(
            self.app.db.app.clone(),
            self.clock.clone(),
        ))
        .merge(jobs::router(JobsState {
            pool: self.app.db.app.clone(),
            clock: self.clock.clone(),
        }))
    }

    async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
            .fetch_one(&self.app.db.owner)
            .await
            .expect("count")
    }

    /// Seal the Outscraper key the proxy opens.
    async fn seal_key(&self) {
        super::connections::save(
            &self.app.connections,
            self.admin_id,
            ConnectionKind::Outscraper,
            Some(KEY),
            None,
        )
        .await
        .expect("seal the key");
    }

    async fn start(&self, budget_cents: i64, target: i64) -> Uuid {
        let r = self
            .admin
            .post(
                "/api/ss/campaigns",
                json!({
                    "name": "Bakery hunt",
                    "typeIds": ["bakery"],
                    "location": "Cape Town",
                    "target": target,
                    "budgetCents": budget_cents,
                    "budgetApproved": true,
                }),
            )
            .await;
        assert_eq!(r.status(), 201, "{}", r.text());
        Uuid::parse_str(r.json()["id"].as_str().expect("an id")).expect("a uuid")
    }

    /// Claim the next Scout job on the home computer. Returns (job id, token).
    async fn claim(&self, router: &Router) -> (Uuid, String) {
        let client = self
            .app
            .as_admin_with(&self.app.owner_admin, router.clone());
        let r = client
            .post("/api/ss/jobs/claim", json!({ "computerId": self.computer }))
            .await;
        assert_eq!(r.status(), 200, "{}", r.text());
        (
            Uuid::parse_str(r.json()["job"]["id"].as_str().expect("job id")).expect("uuid"),
            r.json()["job"]["claimToken"]
                .as_str()
                .expect("a token")
                .to_owned(),
        )
    }

    async fn search(&self, router: &Router, token: &str, campaign: Uuid) -> (u16, Value) {
        bearer_call(
            router,
            "POST",
            "/api/ss/agent/discovery/search",
            Some(token),
            Some(json!({ "campaignId": campaign })),
        )
        .await
    }

    async fn campaign_counters(&self, campaign: Uuid) -> (i32, i64, String) {
        sqlx::query_as("SELECT found_count, spent_cents, status FROM ss_campaigns WHERE id = $1")
            .bind(campaign)
            .fetch_one(&self.app.db.owner)
            .await
            .expect("the campaign")
    }

    async fn mock_with_page(&self, page: Value) -> (String, mock::Mock) {
        let (base, stub) = mock::start().await;
        stub.on("GET /maps/search-v3", mock::Answer::json(200, page));
        (base, stub)
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn one_page_stores_twenty_and_charges_1500() {
    let f = Fixture::new().await;
    f.seal_key().await;
    let (base, stub) = f.mock_with_page(places(20, 1)).await;
    let router = f.routes(&base, 2000);
    let campaign = f.start(400_000, 412).await;
    let (_job, token) = f.claim(&router).await;

    let (status, body) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["results"], 20);
    assert_eq!(body["stored"], 20);
    assert_eq!(body["blocked"], 0);
    assert_eq!(body["costCents"], 1500, "20 results at 75 cents");
    assert_eq!(body["simulated"], false);
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_businesses WHERE campaign_id = '{campaign}'"
        ))
        .await,
        20
    );
    let (found, spent, _status) = f.campaign_counters(campaign).await;
    assert_eq!((found, spent), (20, 1500));
    let ok_runs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ss_campaign_runs WHERE campaign_id = $1 AND status = 'ok'",
    )
    .bind(campaign)
    .fetch_one(&f.app.db.owner)
    .await
    .expect("ok runs");
    assert_eq!(ok_runs, 1);
    assert_eq!(stub.count("GET"), 1, "one provider call");
    let seen = stub.requests();
    assert_eq!(
        seen[0].headers.get("x-api-key").map(String::as_str),
        Some(KEY),
        "the sealed key travels only as the provider header"
    );
    assert!(
        !seen[0].uri.contains(KEY),
        "the key is never in the provider URL: {}",
        seen[0].uri
    );
    assert!(
        f.count(&format!(
            "SELECT count(*) FROM discovery_usage WHERE community_id = '{}' AND results = 20",
            buzz_core::tenant::SS_COMMUNITY_ID
        ))
        .await
            >= 1,
        "the month counted the page"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn repeat_page_is_free() {
    let f = Fixture::new().await;
    f.seal_key().await;
    let (base, stub) = f.mock_with_page(places(20, 100)).await;
    let router = f.routes(&base, 2000);
    let campaign = f.start(400_000, 412).await;
    let (_job, token) = f.claim(&router).await;

    let (status, first) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 200, "{first}");
    let (status, second) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 200, "{second}");
    assert_eq!(
        second["cached"], true,
        "the retry is answered from the run row"
    );
    assert_eq!(second["pageNo"], first["pageNo"]);
    assert_eq!(stub.count("GET"), 1, "the provider was not asked twice");
    let (found, spent, _) = f.campaign_counters(campaign).await;
    assert_eq!((found, spent), (20, 1500), "charged once");
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_businesses WHERE campaign_id = '{campaign}'"
        ))
        .await,
        20
    );
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_campaign_runs WHERE campaign_id = '{campaign}'"
        ))
        .await,
        1,
        "one run row for the page"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn budget_stops_the_search() {
    let f = Fixture::new().await;
    f.seal_key().await;
    let (base, stub) = f.mock_with_page(places(20, 200)).await;
    let router = f.routes(&base, 2000);
    // R400 budget, R399.50 already spent: a 20-result page (R15) cannot fit.
    let campaign = f.start(40_000, 412).await;
    sqlx::query("UPDATE ss_campaigns SET spent_cents = 39950 WHERE id = $1")
        .bind(campaign)
        .execute(&f.app.db.owner)
        .await
        .expect("seed the spend");
    let (_job, token) = f.claim(&router).await;

    let (status, body) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"], "budget_exhausted");
    let (_found, spent, status) = f.campaign_counters(campaign).await;
    assert_eq!(status, "complete", "the campaign completes at the budget");
    assert_eq!(spent, 39950, "nothing more was spent");
    assert_eq!(stub.count("GET"), 0, "the provider was never called");
    assert_eq!(
        f.count("SELECT count(*) FROM audit_log WHERE action = 'campaign.completed'")
            .await,
        1
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn test_mode_calls_nothing() {
    let f = Fixture::new().await;
    f.seal_key().await;
    let (base, stub) = f.mock_with_page(places(20, 300)).await;
    let router = f.routes(&base, 2000);
    let campaign = f.start(400_000, 412).await;
    let (_job, token) = f.claim(&router).await;
    // Global test mode on.
    let mut tx = f.app.db.app.begin().await.expect("begin");
    settings::change_conn(
        &mut tx,
        TESTMODE_GLOBAL_KEY,
        json!(true),
        super::activity::Actor::admin(f.admin_id),
    )
    .await
    .expect("test mode on");
    tx.commit().await.expect("commit");

    let (status, body) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["simulated"], true);
    assert_eq!(body["stored"], 0);
    assert_eq!(
        stub.count("GET"),
        0,
        "the mock Outscraper got zero requests"
    );
    assert_eq!(
        f.count("SELECT count(*) FROM ss_businesses").await,
        0,
        "no prospect row was written"
    );
    assert_eq!(
        f.count("SELECT count(*) FROM discovery_usage").await,
        0,
        "the month is unchanged"
    );
    assert_eq!(
        f.count("SELECT count(*) FROM audit_log WHERE action = 'test.simulated'")
            .await,
        1,
        "the simulation was written once"
    );
    let (found, spent, _) = f.campaign_counters(campaign).await;
    assert_eq!((found, spent), (0, 0));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn job_scope() {
    let f = Fixture::new().await;
    f.seal_key().await;
    let (base, _stub) = f.mock_with_page(places(20, 400)).await;
    let router = f.routes(&base, 2000);
    let a = f.start(400_000, 412).await;
    let (_job_a, token_a) = f.claim(&router).await;
    let b = f.start(400_000, 412).await;

    let (status, body) = f.search(&router, &token_a, b).await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(body["error"], "job_scope");
    let (status, body) = bearer_call(
        &router,
        "GET",
        &format!("/api/ss/agent/campaigns/{b}"),
        Some(&token_a),
        None,
    )
    .await;
    assert_eq!(status, 403, "{body}");
    assert_eq!(body["error"], "job_scope");
    // Its own campaign answers.
    let (status, body) = bearer_call(
        &router,
        "GET",
        &format!("/api/ss/agent/campaigns/{a}"),
        Some(&token_a),
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["id"], a.to_string());
    assert_eq!(body["status"], "finding");
    let _ = b;
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn scores_are_server_side() {
    let f = Fixture::new().await;
    f.seal_key().await;
    let (base, _stub) = f.mock_with_page(places(2, 500)).await;
    let router = f.routes(&base, 2000);
    let campaign = f.start(400_000, 412).await;
    let (_job, token) = f.claim(&router).await;
    let (status, body) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 200, "{body}");

    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM ss_businesses WHERE campaign_id = $1 ORDER BY name LIMIT 2",
    )
    .bind(campaign)
    .fetch_all(&f.app.db.owner)
    .await
    .expect("prospects");
    assert_eq!(ids.len(), 2);
    let run_id = Uuid::new_v4();

    // NO_WEBSITE at confidence 1 (30) with a 4.6 rating (12) and 38 reviews (4): 46, Possible.
    let (status, body) = bearer_call(
        &router,
        "POST",
        &format!("/api/ss/agent/prospects/{}/observations", ids[0]),
        Some(&token),
        Some(json!({
            "fitNoteMatch": true,
            "observations": [{
                "signal": "NO_WEBSITE",
                "state": "observed",
                "value": "no website",
                "confidence": 1.0,
                "evidenceUrls": [],
                "observedAt": 1762000000_i64,
                "runId": run_id,
            }],
        })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["fitScore"], 46, "30 + 12 + 4, computed by the server");
    assert_eq!(body["band"], "possible");
    let stored: Option<i16> =
        sqlx::query_scalar("SELECT fit_score FROM ss_businesses WHERE id = $1")
            .bind(ids[0])
            .fetch_one(&f.app.db.owner)
            .await
            .expect("the scored row");
    assert_eq!(stored, Some(46));

    // One not_checked observation leaves the score null.
    let (status, body) = bearer_call(
        &router,
        "POST",
        &format!("/api/ss/agent/prospects/{}/observations", ids[1]),
        Some(&token),
        Some(json!({
            "observations": [
                {
                    "signal": "NO_WEBSITE",
                    "state": "observed",
                    "value": "no website",
                    "confidence": 1.0,
                    "evidenceUrls": [],
                    "observedAt": 1762000000_i64,
                    "runId": run_id,
                },
                {
                    "signal": "SITE_DOWN",
                    "state": "not_checked",
                    "confidence": 0.0,
                    "evidenceUrls": [],
                    "observedAt": 1762000000_i64,
                    "runId": run_id,
                    "notCheckedReason": "site blocked the check",
                },
            ],
        })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["fitScore"], Value::Null);
    let stored: Option<i16> =
        sqlx::query_scalar("SELECT fit_score FROM ss_businesses WHERE id = $1")
            .bind(ids[1])
            .fetch_one(&f.app.db.owner)
            .await
            .expect("the unscored row");
    assert_eq!(stored, None);

    // The facts endpoint shows the Maps numbers the score used, never a phone number.
    let (status, body) = bearer_call(
        &router,
        "GET",
        &format!("/api/ss/agent/prospects/{}/facts", ids[0]),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["ratingHundredths"], 460);
    assert_eq!(body["reviewCount"], 38);
    assert_eq!(body["hasWhatsapp"], true);
    assert!(
        !body.to_string().contains("2782555"),
        "no number leaves: {body}"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn key_never_logged() {
    let f = Fixture::new().await;
    f.seal_key().await;
    let (base, stub) = f.mock_with_page(places(3, 600)).await;
    let router = f.routes(&base, 2000);
    let campaign = f.start(400_000, 412).await;
    let (_job, token) = f.claim(&router).await;

    let (status, body) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 200, "{body}");
    assert!(!body.to_string().contains(KEY), "the success body: {body}");

    // The provider rejects the key: the error body still carries nothing.
    stub.on(
        "GET /maps/search-v3",
        mock::Answer::json(401, json!({ "error": "bad key" })),
    );
    let second = f.start(400_000, 412).await;
    let (_job2, token2) = f.claim(&router).await;
    let (status, body) = f.search(&router, &token2, second).await;
    assert_eq!(status, 502, "{body}");
    assert!(!body.to_string().contains(KEY), "the error body: {body}");

    let leaked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_log WHERE detail::text LIKE '%' || $1 || '%'",
    )
    .bind(KEY)
    .fetch_one(&f.app.db.owner)
    .await
    .expect("scan the activity log");
    assert_eq!(leaked, 0, "the key is absent from the activity log");
    let stored: String = sqlx::query_scalar(
        "SELECT coalesce(detail::text, '') FROM ss_connections WHERE kind = 'outscraper'",
    )
    .fetch_one(&f.app.db.owner)
    .await
    .expect("the connection detail");
    assert!(
        !stored.contains(KEY),
        "the key is absent from connection detail"
    );
    assert!(
        stub.requests()
            .iter()
            .all(|r| !r.uri.contains(KEY) && !r.body.contains(KEY)),
        "the key traveled only in the provider header"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn finished_find_job_queues_the_next_page() {
    let f = Fixture::new().await;
    f.seal_key().await;
    let (base, _stub) = f.mock_with_page(places(20, 700)).await;
    let router = f.routes(&base, 2000);
    let campaign = f.start(400_000, 412).await;
    let (job, token) = f.claim(&router).await;
    let (status, body) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 200, "{body}");
    let (found, spent, _) = f.campaign_counters(campaign).await;
    assert_eq!((found, spent), (20, 1500), "the page moved the counters");

    // Finishing the job queues the next page (continue_finding, wired in the jobs route).
    let (status, body) = bearer_call(
        &router,
        "POST",
        &format!("/api/ss/jobs/{job}/complete"),
        Some(&token),
        Some(json!({ "result": {} })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let queued: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ss_agent_jobs \
         WHERE campaign_id = $1 AND job_type = 'scout_find_prospects' AND status = 'queued'",
    )
    .bind(campaign)
    .fetch_one(&f.app.db.owner)
    .await
    .expect("queued jobs");
    assert_eq!(queued, 1, "the next page was queued by continue_finding");

    // Claiming it and pausing the campaign stops the next page at the server seam.
    let (_job2, token2) = f.claim(&router).await;
    let r = f
        .admin
        .post(&format!("/api/ss/campaigns/{campaign}/pause"), json!({}))
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let mut conn = f.app.db.app.acquire().await.expect("acquire");
    assert!(
        !campaigns::page_allowed(&mut conn, campaign)
            .await
            .expect("page allowed"),
        "page_allowed refuses while paused"
    );
    drop(conn);
    let (status, body) = f.search(&router, &token2, campaign).await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"], "campaign_not_finding");
}

fn full_size() -> bool {
    std::env::var("SS_SCALE").as_deref() == Ok("full")
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn discovery_queries_stay_fast_at_ten_times_size() {
    let f = Fixture::new().await;
    let total: i64 = if full_size() { 500_000 } else { 20_000 };
    f.app.db.seed_leads(total).await;
    let campaign = f.start(400_000, 412).await;
    let prospects: Vec<buzz_db::ss_discovery_runs::ProspectToStore> = (0..20)
        .map(|k| buzz_db::ss_discovery_runs::ProspectToStore {
            name: format!("Scale Bakery {k}"),
            wa_id: Some(format!("2782{:07}", k)),
            email: None,
            website: None,
            industry_id: Some("bakery".to_owned()),
            business_type_id: Some("bakery".to_owned()),
            location: Some("Cape Town".to_owned()),
            area_key: "cape town".to_owned(),
            google_place_id: Some(format!("scale-{k}")),
            dedupe_key: buzz_db::ss_businesses::dedupe_key(
                &format!("Scale Bakery {k}"),
                "Cape Town",
            ),
            rating_hundredths: Some(460),
            review_count: Some(38),
        })
        .collect();
    let mut tx = f.app.db.owner.begin().await.expect("begin");
    let plan = buzz_db::ss_discovery_runs::explain_insert_prospects(&mut tx, campaign, &prospects)
        .await
        .expect("explain the page insert");
    tx.rollback().await.expect("rollback");
    println!("PAGE INSERT\n{plan}\n");
    assert!(
        !plan.contains("Seq Scan on ss_businesses"),
        "one page insert probes the unique indexes, never scans the table:\n{plan}"
    );
    let ms: f64 = plan
        .lines()
        .find_map(|l| l.trim().strip_prefix("Execution Time:"))
        .and_then(|t| t.trim().trim_end_matches("ms").trim().parse().ok())
        .expect("a plan with an execution time");
    assert!(
        ms < time_bar_ms(200.0),
        "storing one page took {ms} ms at {total} businesses"
    );
}

struct NoMail;

#[async_trait::async_trait]
impl super::email::EmailSender for NoMail {
    async fn send(
        &self,
        _to: &str,
        _subject: &str,
        _html: &str,
        _text: &str,
    ) -> Result<String, super::email::MailError> {
        Ok("none".to_owned())
    }
}

struct NoSockets;

#[async_trait::async_trait]
impl super::session::SocketCloser for NoSockets {
    async fn close_device(&self, _pubkey_hex: &str) -> super::session::CloseOutcome {
        super::session::CloseOutcome {
            closed: 0,
            others_told: true,
        }
    }
}

/// The session router mounts campaigns and daily lists on the relay clock from `SsAuth` (the
/// test clock in the deployed wiring), never a fresh system clock.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn session_routes_read_the_relay_clock() {
    use axum::middleware::Next;
    use buzz_core::ss::roles::Role;
    use tower::ServiceExt;

    let db = super::test_support::TestDb::new().await;
    let mut conn = db.app.acquire().await.expect("acquire");
    let admin_id = buzz_db::ss_admins::insert(
        &mut conn,
        "ada@example.test",
        "Ada",
        Role::Everything.as_str(),
        None,
    )
    .await
    .expect("insert the admin");
    drop(conn);

    let frozen = Arc::new(ManualClock::default());
    let at = chrono::DateTime::parse_from_rfc3339("2031-05-06T07:08:09Z")
        .expect("a date")
        .with_timezone(&chrono::Utc);
    frozen.set(at);
    let redis = deadpool_redis::Config::from_url("redis://127.0.0.1:1")
        .create_pool(Some(deadpool_redis::Runtime::Tokio1))
        .expect("a lazy redis pool");
    let auth = Arc::new(super::session::SsAuth {
        pool: db.app.clone(),
        redis: redis.clone(),
        limiter: Arc::new(buzz_pubsub::rate_limiter::RedisRateLimiter::new(
            redis.clone(),
        )),
        replay: Arc::new(buzz_pubsub::RedisNip98ReplayGuard::new(redis)),
        mailer: Arc::new(NoMail),
        closer: Arc::new(NoSockets),
        origin: None,
        hash_key: None,
        link_ttl: std::time::Duration::from_secs(900),
        delivery: super::session::Delivery::Inline,
        connections: super::connections::ConnectionsState::new(
            db.app.clone(),
            None,
            Arc::new(super::connections::Checks::new()),
        ),
        clock: Arc::new(super::invites::SystemClock),
        relay_clock: frozen.clone() as Arc<dyn buzz_core::ss::clock::Clock>,
    });
    let me = super::permission::CurrentAdmin {
        id: admin_id,
        role: Role::Everything,
        device_pubkey: "d".repeat(64),
    };
    let router = super::session::routes(auth).layer(axum::middleware::from_fn(
        move |mut request: axum::extract::Request, next: Next| {
            let me = me.clone();
            async move {
                request.extensions_mut().insert(me);
                next.run(request).await
            }
        },
    ));

    async fn call(router: &Router, method: Method, uri: &str, body: Option<Value>) -> (u16, Value) {
        let mut request = Request::builder().method(method).uri(uri);
        let body = match body {
            Some(value) => {
                request = request.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        let response = router
            .clone()
            .oneshot(request.body(body).expect("build the request"))
            .await
            .expect("the router answers");
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("read the body");
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    let (status, body) = call(
        &router,
        Method::POST,
        "/api/ss/campaigns",
        Some(json!({
            "name": "Clocked by the session",
            "typeIds": ["bakery"],
            "location": "Cape Town",
            "target": 10,
            "budgetCents": 5000,
            "budgetApproved": true,
        })),
    )
    .await;
    assert_eq!(status, 201, "{body}");
    assert_eq!(
        body["startedAt"], "2031-05-06T07:08:09Z",
        "the campaign stamps the relay clock the session mounted"
    );
    let (status, body) = call(&router, Method::GET, "/api/ss/lists", None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["date"], "2031-05-06",
        "the lists day follows the same clock (09:08 Johannesburg)"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn stopped_numbers_are_blocked_not_stored() {
    let f = Fixture::new().await;
    f.seal_key().await;
    let (base, _stub) = f.mock_with_page(places(4, 800)).await;
    let router = f.routes(&base, 2000);
    let campaign = f.start(400_000, 412).await;
    // The second place's number is on the stop list before the page lands.
    sqlx::query(
        "INSERT INTO ss_stop_list (wa_id, reason_kind, source, added_by_kind, added_by_id) \
         VALUES ('27825550801', 'manual', 'owner', 'admin', $1)",
    )
    .bind(f.admin_id.to_string())
    .execute(&f.app.db.owner)
    .await
    .expect("stop the number");
    let (_job, token) = f.claim(&router).await;
    let (status, body) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["results"], 4);
    assert_eq!(body["stored"], 3, "the stopped place is skipped");
    assert_eq!(body["blocked"], 1, "and counted blocked");
    assert_eq!(
        body["costCents"], 300,
        "the provider charged for all 4 results"
    );
    let (found, spent, _) = f.campaign_counters(campaign).await;
    assert_eq!((found, spent), (3, 300));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn asynchronous_replies_are_polled_to_completion() {
    let f = Fixture::new().await;
    let (base, stub) = mock::start().await;
    stub.on(
        "GET /maps/search-v3",
        mock::Answer::json(200, json!({ "status": "Pending", "id": "req-1" })),
    );
    let mut done = places(2, 900);
    done["status"] = json!("Success");
    stub.on("GET /requests/req-1", mock::Answer::json(200, done));
    let provider: Arc<dyn discovery::SearchProvider> = Arc::new(
        discovery::OutscraperProvider::new(&base, &base, zeroize::Zeroizing::new(KEY.to_owned()))
            .with_poll_interval(std::time::Duration::from_millis(1)),
    );
    let router = f.routes_with(&base, 2000, Some(provider));
    let campaign = f.start(400_000, 412).await;
    let (_job, token) = f.claim(&router).await;
    let (status, body) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["stored"], 2);
    assert!(
        stub.requests()
            .iter()
            .any(|r| r.uri.contains("/requests/req-1")),
        "the pending request was polled: {:?}",
        stub.requests()
            .iter()
            .map(|r| r.uri.clone())
            .collect::<Vec<_>>()
    );
}

/// A retry of a claimed page whose buy failed must run the same pre-provider checks as a fresh
/// page. Pausing the campaign between the failed buy and the retry refuses the retry and the
/// provider is never called a second time.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn retry_after_a_pause_does_not_buy_a_page() {
    let f = Fixture::new().await;
    f.seal_key().await;
    let (base, stub) = mock::start().await;
    stub.on(
        "GET /maps/search-v3",
        mock::Answer::json(429, json!({ "error": "busy" })),
    );
    let router = f.routes(&base, 2000);
    let campaign = f.start(400_000, 412).await;
    let (_job, token) = f.claim(&router).await;

    let (status, body) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 502, "{body}");
    assert_eq!(body["error"], "discovery_provider_busy");
    assert_eq!(
        stub.count("GET"),
        1,
        "the failed buy called the provider once"
    );
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_campaign_runs \
             WHERE campaign_id = '{campaign}' AND status = 'failed' AND error_code = 'provider_busy'"
        ))
        .await,
        1,
        "the claimed page was recorded failed"
    );

    // The provider would answer now, but the campaign is paused first.
    stub.on(
        "GET /maps/search-v3",
        mock::Answer::json(200, places(20, 1200)),
    );
    let r = f
        .admin
        .post(&format!("/api/ss/campaigns/{campaign}/pause"), json!({}))
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());

    let (status, body) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"], "campaign_not_finding");
    assert_eq!(
        stub.count("GET"),
        1,
        "the retry never called the provider while paused"
    );
    let (found, spent, _) = f.campaign_counters(campaign).await;
    assert_eq!((found, spent), (0, 0), "nothing was bought or charged");
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_businesses WHERE campaign_id = '{campaign}'"
        ))
        .await,
        0
    );
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_campaign_runs \
             WHERE campaign_id = '{campaign}' AND status = 'ok'"
        ))
        .await,
        0,
        "the claimed page did not land"
    );
}

/// The same retry seam in test mode: a claimed page whose buy failed is simulated, never bought,
/// when test mode is on by the time of the retry.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn retry_in_test_mode_does_not_buy_a_page() {
    let f = Fixture::new().await;
    f.seal_key().await;
    let (base, stub) = mock::start().await;
    stub.on(
        "GET /maps/search-v3",
        mock::Answer::json(429, json!({ "error": "busy" })),
    );
    let router = f.routes(&base, 2000);
    let campaign = f.start(400_000, 412).await;
    let (_job, token) = f.claim(&router).await;

    let (status, body) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 502, "{body}");
    assert_eq!(body["error"], "discovery_provider_busy");
    assert_eq!(
        stub.count("GET"),
        1,
        "the failed buy called the provider once"
    );

    // The provider would answer now, but test mode is turned on first.
    stub.on(
        "GET /maps/search-v3",
        mock::Answer::json(200, places(20, 1300)),
    );
    let mut tx = f.app.db.app.begin().await.expect("begin");
    settings::change_conn(
        &mut tx,
        TESTMODE_GLOBAL_KEY,
        json!(true),
        super::activity::Actor::admin(f.admin_id),
    )
    .await
    .expect("test mode on");
    tx.commit().await.expect("commit");

    let (status, body) = f.search(&router, &token, campaign).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body["simulated"], true,
        "the retry is simulated, not bought"
    );
    assert_eq!(body["stored"], 0);
    assert_eq!(
        stub.count("GET"),
        1,
        "the retry never called the provider in test mode"
    );
    let (found, spent, _) = f.campaign_counters(campaign).await;
    assert_eq!((found, spent), (0, 0), "nothing was bought or charged");
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_businesses WHERE campaign_id = '{campaign}'"
        ))
        .await,
        0
    );
    assert_eq!(
        f.count("SELECT count(*) FROM discovery_usage").await,
        0,
        "the month is unchanged"
    );
}
