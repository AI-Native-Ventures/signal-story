//! Postgres backed proofs for the Campaigns worker server (P2-T21).
//!
//! All `#[ignore = "requires Postgres"]` like the other Signal Story database tests: the Postgres
//! lane runs them with `--run-ignored ignored-only`. The routes under test are
//! `campaigns::router`, the same function the relay serves, behind the test sign-in layer.
//!
//! `SS_SCALE=full` seeds the phase's ten-times size (500,000 businesses) for the plan checks;
//! without it a small set is seeded so the lane stays fast. Run locally with
//! `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all --no-capture` to read the plans.

use std::sync::Arc;

use buzz_core::ss::roles::Role;
use serde_json::{json, Value};
use uuid::Uuid;

use super::campaigns;
use super::perf_bar::time_bar_ms;
use super::test_support::{ManualClock, TestApp, TestClient};

struct Fixture {
    app: TestApp,
    client: TestClient,
    admin: Uuid,
    clock: Arc<ManualClock>,
}

impl Fixture {
    async fn new() -> Self {
        let app = TestApp::new().await;
        let clock = Arc::new(ManualClock::default());
        let admin = app.owner_admin.clone();
        let routes = campaigns::router(app.db.app.clone(), clock.clone());
        let client = app.as_admin_with(&admin, routes);
        Self {
            app,
            client,
            admin: admin.id,
            clock,
        }
    }

    fn router(&self) -> axum::Router {
        campaigns::router(self.app.db.app.clone(), self.clock.clone())
    }

    async fn as_role(&self, role: Role) -> TestClient {
        let other = self.app.admin(role).await;
        self.app.as_admin_with(&other, self.router())
    }

    fn body(name: &str) -> Value {
        json!({
            "name": name,
            "typeIds": ["bakery", "salon"],
            "location": "Cape Town",
            "target": 500,
            "fitNote": "Needs a website",
            "budgetCents": 5000,
            "budgetApproved": true,
        })
    }

    async fn start(&self, name: &str) -> Uuid {
        let r = self
            .client
            .post("/api/ss/campaigns", Self::body(name))
            .await;
        assert_eq!(r.status(), 201, "{}", r.text());
        Uuid::parse_str(r.json()["id"].as_str().expect("an id")).expect("a uuid")
    }

    async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
            .fetch_one(&self.app.db.owner)
            .await
            .expect("count")
    }

    async fn find_jobs(&self, campaign: Uuid, status: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM ss_agent_jobs \
             WHERE campaign_id = $1 AND job_type = 'scout_find_prospects' AND status = $2",
        )
        .bind(campaign)
        .bind(status)
        .fetch_one(&self.app.db.owner)
        .await
        .expect("count jobs")
    }

    /// `n` prospects of `campaign`: the first `strong` score 90 (the rest 40), the first
    /// `accepted` are accepted.
    async fn prospects(&self, campaign: Uuid, n: i64, strong: i64, accepted: i64) {
        let before = self.count("SELECT count(*) FROM ss_businesses").await;
        sqlx::query(
            "INSERT INTO ss_businesses \
                 (name, wa_id, industry_id, business_type_id, location, area_key, \
                  google_place_id, dedupe_key, rating_hundredths, review_count, source, \
                  campaign_id, fit_score, fit_signals, accepted_at, accepted_by, stage, \
                  stage_changed_at, last_activity_at) \
             SELECT 'Prospect ' || k, '27' || lpad((k + $6)::text, 9, '0'), 'industry', 'bakery', \
                    'Cape Town', 'area', 'p-' || $1::text || '-' || k, 'd-' || $1::text || '-' || k, \
                    450, 12, 'scout', $1::uuid, \
                    CASE WHEN k <= $2 THEN 90 ELSE 40 END, '[\"NO_WEBSITE\"]'::jsonb, \
                    CASE WHEN k <= $3 THEN now() END, CASE WHEN k <= $3 THEN $4::uuid END, \
                    'not_contacted', now(), now() \
             FROM generate_series(1, $5::bigint) k",
        )
        .bind(campaign)
        .bind(strong)
        .bind(accepted)
        .bind(self.admin)
        .bind(n)
        .bind(before)
        .execute(&self.app.db.owner)
        .await
        .expect("insert prospects");
    }

    async fn ids(&self, campaign: Uuid, n: i64) -> Vec<Uuid> {
        sqlx::query_scalar(
            "SELECT id FROM ss_businesses WHERE campaign_id = $1 ORDER BY id LIMIT $2",
        )
        .bind(campaign)
        .bind(n)
        .fetch_all(&self.app.db.owner)
        .await
        .expect("ids")
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn budget_approval_required() {
    let f = Fixture::new().await;
    let mut body = Fixture::body("No approval");
    body["budgetApproved"] = json!(false);
    let r = f.client.post("/api/ss/campaigns", body).await;
    assert_eq!(r.status(), 422, "{}", r.text());
    assert_eq!(r.json()["error"], "budget_not_approved");

    let mut missing = Fixture::body("Missing");
    missing
        .as_object_mut()
        .expect("object")
        .remove("budgetApproved");
    let r = f.client.post("/api/ss/campaigns", missing).await;
    assert_eq!(r.status(), 400, "{}", r.text());

    assert_eq!(f.count("SELECT count(*) FROM ss_campaigns").await, 0);
    assert_eq!(f.count("SELECT count(*) FROM ss_agent_jobs").await, 0);
    assert_eq!(
        f.count("SELECT count(*) FROM audit_log WHERE action LIKE 'campaign.%'")
            .await,
        0,
        "a refusal writes nothing"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn start_enqueues_one_job() {
    let f = Fixture::new().await;
    let id = f.start("Cape Town bakeries").await;
    assert_eq!(f.find_jobs(id, "queued").await, 1);
    let (kind, agent): (String, String) =
        sqlx::query_as("SELECT origin_kind, agent_slug FROM ss_agent_jobs WHERE campaign_id = $1")
            .bind(id)
            .fetch_one(&f.app.db.owner)
            .await
            .expect("the job");
    assert_eq!(kind, "admin_approval");
    assert_eq!(agent, "scout");

    let one = f.client.get(&format!("/api/ss/campaigns/{id}")).await;
    assert_eq!(one.status(), 200, "{}", one.text());
    let view = one.json();
    assert_eq!(view["status"], "finding");
    assert_eq!(view["budgetCents"], 5000);
    assert_eq!(view["strongFitMin"], 85);
    assert!(view["budgetApprovedAt"].is_string());
    assert_eq!(view["counts"]["all"], 0);

    let list = f.client.get("/api/ss/campaigns").await;
    assert_eq!(list.status(), 200);
    assert_eq!(list.json()["campaigns"].as_array().expect("array").len(), 1);

    // Starting a second campaign queues its own job and no other.
    let second = f.start("Second").await;
    assert_eq!(f.find_jobs(second, "queued").await, 1);
    assert_eq!(f.find_jobs(id, "queued").await, 1);
    assert_eq!(
        f.count("SELECT count(*) FROM audit_log WHERE action = 'campaign.started'")
            .await,
        2
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn pause_stops_new_jobs_cancel_clears_queue() {
    let f = Fixture::new().await;
    let id = f.start("Pausable").await;
    assert_eq!(f.find_jobs(id, "queued").await, 1);

    let r = f
        .client
        .post(&format!("/api/ss/campaigns/{id}/pause"), json!({}))
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(r.json()["status"], "paused");
    assert_eq!(
        f.find_jobs(id, "queued").await,
        0,
        "pause takes the queued job off"
    );
    assert_eq!(f.find_jobs(id, "cancelled").await, 1);

    // The rule that queues the next page does nothing while paused.
    let mut tx = f.app.db.app.begin().await.expect("begin");
    let queued = campaigns::continue_finding(&mut tx, id, chrono::Utc::now())
        .await
        .expect("continue");
    tx.commit().await.expect("commit");
    assert!(queued.is_none());
    assert_eq!(f.find_jobs(id, "queued").await, 0);
    let mut conn = f.app.db.app.acquire().await.expect("acquire");
    assert!(!campaigns::page_allowed(&mut conn, id)
        .await
        .expect("allowed"));
    drop(conn);

    // Pausing again is a no-op, not an error.
    let again = f
        .client
        .post(&format!("/api/ss/campaigns/{id}/pause"), json!({}))
        .await;
    assert_eq!(again.status(), 200);

    // Resume brings the work back, once.
    let r = f
        .client
        .post(&format!("/api/ss/campaigns/{id}/resume"), json!({}))
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(r.json()["status"], "finding");
    assert_eq!(f.find_jobs(id, "queued").await, 1);
    let r = f
        .client
        .post(&format!("/api/ss/campaigns/{id}/resume"), json!({}))
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(
        f.find_jobs(id, "queued").await,
        1,
        "resume twice queues one job"
    );

    // Cancel clears the queue and nothing more is queued, ever.
    let r = f
        .client
        .post(&format!("/api/ss/campaigns/{id}/cancel"), json!({}))
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(r.json()["status"], "cancelled");
    assert_eq!(f.find_jobs(id, "queued").await, 0);
    let mut tx = f.app.db.app.begin().await.expect("begin");
    assert!(campaigns::continue_finding(&mut tx, id, chrono::Utc::now())
        .await
        .expect("continue")
        .is_none());
    tx.commit().await.expect("commit");
    assert_eq!(f.find_jobs(id, "queued").await, 0);

    // A cancelled campaign cannot be resumed or paused.
    for action in ["resume", "pause"] {
        let r = f
            .client
            .post(&format!("/api/ss/campaigns/{id}/{action}"), json!({}))
            .await;
        assert_eq!(r.status(), 409, "{action}: {}", r.text());
        assert_eq!(r.json()["error"], "wrong_status");
    }
    assert_eq!(
        f.count("SELECT count(*) FROM audit_log WHERE action = 'campaign.paused'")
            .await,
        1,
        "the second pause wrote no line"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn prospect_tabs() {
    let f = Fixture::new().await;
    let id = f.start("Tabs").await;
    f.prospects(id, 412, 231, 380).await;

    let all = f
        .client
        .get(&format!(
            "/api/ss/campaigns/{id}/prospects?tab=all&sort=fit&limit=200"
        ))
        .await;
    assert_eq!(all.status(), 200, "{}", all.text());
    let counts = &all.json()["counts"];
    assert_eq!(counts["all"], 412);
    assert_eq!(counts["strong"], 231);
    assert_eq!(counts["accepted"], 380);
    assert_eq!(counts["notAccepted"], 32);

    // Each tab pages through exactly its rows, best fit first, with no row twice.
    for (tab, expected) in [
        ("all", 412),
        ("strong", 231),
        ("accepted", 380),
        ("not_accepted", 32),
    ] {
        let mut seen = std::collections::HashSet::new();
        let mut cursor: Option<String> = None;
        let mut last_fit = i64::MAX;
        loop {
            let mut uri = format!("/api/ss/campaigns/{id}/prospects?tab={tab}&sort=fit&limit=100");
            if let Some(c) = &cursor {
                uri.push_str(&format!("&cursor={c}"));
            }
            let r = f.client.get(&uri).await;
            assert_eq!(r.status(), 200, "{tab}: {}", r.text());
            let page = r.json();
            for row in page["prospects"].as_array().expect("rows") {
                assert!(
                    seen.insert(row["id"].as_str().expect("id").to_owned()),
                    "{tab}"
                );
                let fit = row["fit"].as_i64().unwrap_or(-1);
                assert!(fit <= last_fit, "{tab}: best fit first");
                last_fit = fit;
                assert!(row.get("waId").is_none() && row.get("waNumber").is_none());
                assert!(row["name"].is_string());
                match tab {
                    "strong" => assert_eq!(row["fitLabel"], "strong"),
                    "accepted" => assert_eq!(row["accepted"], true),
                    "not_accepted" => assert_eq!(row["accepted"], false),
                    _ => {}
                }
            }
            match page["nextCursor"].as_str() {
                Some(c) => cursor = Some(c.to_owned()),
                None => break,
            }
        }
        assert_eq!(seen.len(), expected, "{tab}");
    }

    let bad = f
        .client
        .get(&format!("/api/ss/campaigns/{id}/prospects?tab=nope"))
        .await;
    assert_eq!(bad.status(), 400);
    let bad = f
        .client
        .get(&format!("/api/ss/campaigns/{id}/prospects?cursor=garbage"))
        .await;
    assert_eq!(bad.status(), 400);
    assert_eq!(bad.json()["error"], "bad_cursor");
    let missing = f
        .client
        .get(&format!("/api/ss/campaigns/{}/prospects", Uuid::new_v4()))
        .await;
    assert_eq!(missing.status(), 404);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn accept_is_idempotent() {
    let f = Fixture::new().await;
    let id = f.start("Accepting").await;
    let other = f.start("Other campaign").await;
    f.prospects(id, 40, 10, 0).await;
    f.prospects(other, 5, 0, 0).await;
    let ids = f.ids(id, 30).await;
    let foreign = f.ids(other, 2).await;

    let uri = format!("/api/ss/campaigns/{id}/accept");
    let first = f.client.post(&uri, json!({"ids": ids})).await;
    assert_eq!(first.status(), 200, "{}", first.text());
    assert_eq!(first.json()["accepted"], 30);
    assert_eq!(first.json()["alreadyAccepted"], 0);
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_businesses WHERE campaign_id = '{id}' AND accepted_at IS NOT NULL"
        ))
        .await,
        30
    );
    let events = f
        .count("SELECT count(*) FROM audit_log WHERE action = 'lead.accepted'")
        .await;
    assert_eq!(events, 30);

    let second = f.client.post(&uri, json!({"ids": ids})).await;
    assert_eq!(second.status(), 200);
    assert_eq!(second.json()["accepted"], 0);
    assert_eq!(second.json()["alreadyAccepted"], 30);
    assert_eq!(
        f.count("SELECT count(*) FROM audit_log WHERE action = 'lead.accepted'")
            .await,
        events,
        "the second call wrote no lines"
    );
    let stamps: i64 = f
        .count(&format!(
            "SELECT count(DISTINCT accepted_at) FROM ss_businesses WHERE campaign_id = '{id}' AND accepted_at IS NOT NULL"
        ))
        .await;
    assert_eq!(
        stamps, 1,
        "one statement, one moment, and a repeat changes nothing"
    );

    // Another campaign's prospects are skipped, not accepted.
    let mixed: Vec<Uuid> = ids.iter().take(3).chain(foreign.iter()).copied().collect();
    let r = f.client.post(&uri, json!({"ids": mixed})).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.json()["accepted"], 0);
    assert_eq!(r.json()["skipped"], 2);
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_businesses WHERE campaign_id = '{other}' AND accepted_at IS NOT NULL"
        ))
        .await,
        0
    );

    // More than 500, none and unknown ids.
    let many: Vec<Uuid> = (0..501).map(|_| Uuid::new_v4()).collect();
    let r = f.client.post(&uri, json!({"ids": many})).await;
    assert_eq!(r.status(), 422);
    assert_eq!(r.json()["error"], "too_many_ids");
    let r = f.client.post(&uri, json!({"ids": []})).await;
    assert_eq!(r.status(), 422);
    let r = f.client.post(&uri, json!({"ids": [Uuid::new_v4()]})).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.json()["skipped"], 1);

    // Two admins accepting the same ids at once change each row once.
    let rest = f.ids(id, 40).await;
    let a = f.client.clone();
    let other_admin = f.app.admin(Role::RunTheDay).await;
    let b = f.app.as_admin_with(&other_admin, f.router());
    let (ra, rb) = tokio::join!(
        a.post(&uri, json!({"ids": rest})),
        b.post(&uri, json!({"ids": rest})),
    );
    assert_eq!(ra.status(), 200);
    assert_eq!(rb.status(), 200);
    let total =
        ra.json()["accepted"].as_i64().unwrap_or(-1) + rb.json()["accepted"].as_i64().unwrap_or(-1);
    assert_eq!(
        total, 10,
        "40 ids, 30 already accepted: the other 10 change once"
    );
    assert_eq!(
        f.count("SELECT count(*) FROM audit_log WHERE action = 'lead.accepted'")
            .await,
        40
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn see_money_forbidden() {
    let f = Fixture::new().await;
    let id = f.start("Hidden").await;
    f.prospects(id, 3, 1, 0).await;
    let money = f.as_role(Role::SeeMoney).await;
    let ids = f.ids(id, 1).await;

    for (what, response) in [
        ("list", money.get("/api/ss/campaigns").await),
        ("one", money.get(&format!("/api/ss/campaigns/{id}")).await),
        (
            "prospects",
            money
                .get(&format!("/api/ss/campaigns/{id}/prospects"))
                .await,
        ),
        (
            "start",
            money
                .post("/api/ss/campaigns", Fixture::body("Sneaky"))
                .await,
        ),
        (
            "pause",
            money
                .post(&format!("/api/ss/campaigns/{id}/pause"), json!({}))
                .await,
        ),
        (
            "resume",
            money
                .post(&format!("/api/ss/campaigns/{id}/resume"), json!({}))
                .await,
        ),
        (
            "cancel",
            money
                .post(&format!("/api/ss/campaigns/{id}/cancel"), json!({}))
                .await,
        ),
        (
            "accept",
            money
                .post(
                    &format!("/api/ss/campaigns/{id}/accept"),
                    json!({"ids": ids}),
                )
                .await,
        ),
    ] {
        assert_eq!(response.status(), 403, "{what}: {}", response.text());
    }
    assert_eq!(f.count("SELECT count(*) FROM ss_campaigns").await, 1);
    assert_eq!(
        f.find_jobs(id, "queued").await,
        1,
        "nothing was paused or cancelled"
    );
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_businesses WHERE campaign_id = '{id}' AND accepted_at IS NOT NULL"
        ))
        .await,
        0
    );

    // Signed out is 401.
    let anon = f.app.anonymous_with(f.router());
    assert_eq!(anon.get("/api/ss/campaigns").await.status(), 401);
    // RunTheDay may.
    let runner = f.as_role(Role::RunTheDay).await;
    assert_eq!(runner.get("/api/ss/campaigns").await.status(), 200);
}

// ---- speed -----------------------------------------------------------------------------------

fn full_size() -> bool {
    std::env::var("SS_SCALE").as_deref() == Ok("full")
}

/// The measured execution time in a plan, in milliseconds.
fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|l| l.trim().strip_prefix("Execution Time:"))
        .and_then(|t| t.trim().trim_end_matches("ms").trim().parse().ok())
        .expect("a plan with an execution time")
}

/// The campaign screens at ten times the launch size: 500,000 businesses, one campaign of 20,000
/// prospects among them. The plans must use the campaign index (no scan of the table), the tab
/// counts must be one grouped query, and an accept of 500 ids must finish under 200 ms.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn campaign_queries_stay_fast_at_ten_times_size() {
    let f = Fixture::new().await;
    let total: i64 = if full_size() { 500_000 } else { 20_000 };
    let mine: i64 = if full_size() { 20_000 } else { 5_000 };
    f.app.db.seed_leads(total).await;
    let id = f.start("Scale").await;
    // The campaign's own prospects, a third strong, nine in ten accepted.
    sqlx::query(
        "INSERT INTO ss_businesses \
             (name, wa_id, industry_id, business_type_id, location, area_key, google_place_id, \
              dedupe_key, rating_hundredths, review_count, source, campaign_id, fit_score, \
              fit_signals, accepted_at, accepted_by, stage, stage_changed_at, last_activity_at) \
         SELECT 'Mine ' || k, '29' || lpad(k::text, 9, '0'), 'industry', 'bakery', 'Cape Town', \
                'area', 'mine-' || k, 'mine-' || k, 450, 12, 'scout', $1::uuid, \
                CASE WHEN k % 17 = 0 THEN NULL ELSE (k % 101)::smallint END, '[]'::jsonb, \
                CASE WHEN k % 10 = 0 THEN NULL ELSE now() END, \
                CASE WHEN k % 10 = 0 THEN NULL ELSE $2::uuid END, \
                'not_contacted', now(), now() \
         FROM generate_series(1, $3::bigint) k",
    )
    .bind(id)
    .bind(f.admin)
    .bind(mine)
    .execute(&f.app.db.owner)
    .await
    .expect("seed the campaign");
    sqlx::raw_sql("VACUUM (ANALYZE) ss_businesses")
        .execute(&f.app.db.owner)
        .await
        .expect("analyze");

    let mut conn = f.app.db.owner.acquire().await.expect("acquire");
    let tab_plan = buzz_db::ss_campaigns::explain_tab_counts(&mut conn, id, 85)
        .await
        .expect("explain the counts");
    println!("TAB COUNTS\n{tab_plan}\n");
    assert!(
        tab_plan.contains("ss_businesses_campaign_idx"),
        "the tab counts read the campaign index, not the table:\n{tab_plan}"
    );
    assert!(!tab_plan.contains("Seq Scan"), "{tab_plan}");
    assert_eq!(
        tab_plan.matches("Aggregate").count(),
        1,
        "one grouped query:\n{tab_plan}"
    );
    let ms = execution_ms(&tab_plan);
    assert!(ms < time_bar_ms(100.0), "tab counts took {ms} ms");

    for tab in [
        buzz_db::ss_campaigns::Tab::All,
        buzz_db::ss_campaigns::Tab::Strong,
        buzz_db::ss_campaigns::Tab::Accepted,
        buzz_db::ss_campaigns::Tab::NotAccepted,
    ] {
        let plan = buzz_db::ss_campaigns::explain_prospects_page(&mut conn, id, tab, 85, None, 51)
            .await
            .expect("explain a page");
        println!("PAGE {tab:?}\n{plan}\n");
        assert!(
            !plan.contains("Seq Scan on ss_businesses"),
            "{tab:?}:\n{plan}"
        );
        let ms = execution_ms(&plan);
        assert!(ms < time_bar_ms(100.0), "{tab:?} first page took {ms} ms");
    }
    // A deep page by the cursor reads no more than the first.
    let deep = buzz_db::ss_campaigns::explain_prospects_page(
        &mut conn,
        id,
        buzz_db::ss_campaigns::Tab::All,
        85,
        Some((40, Uuid::nil())),
        51,
    )
    .await
    .expect("explain a deep page");
    println!("DEEP PAGE\n{deep}\n");
    assert!(!deep.contains("Seq Scan on ss_businesses"), "{deep}");
    assert!(execution_ms(&deep) < time_bar_ms(100.0), "{deep}");

    // Accept 500 ids in one statement.
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM ss_businesses WHERE campaign_id = $1 AND accepted_at IS NULL \
         ORDER BY id LIMIT 500",
    )
    .bind(id)
    .fetch_all(&f.app.db.owner)
    .await
    .expect("ids");
    assert_eq!(ids.len(), 500);
    let mut tx = f.app.db.owner.begin().await.expect("begin");
    let plan =
        buzz_db::ss_campaigns::explain_accept(&mut tx, id, &ids, f.admin, chrono::Utc::now())
            .await
            .expect("explain the accept");
    tx.rollback().await.expect("rollback");
    println!("ACCEPT 500\n{plan}\n");
    assert!(!plan.contains("Seq Scan on ss_businesses"), "{plan}");
    let ms = execution_ms(&plan);
    assert!(ms < time_bar_ms(200.0), "accepting 500 took {ms} ms");

    // And through the route, the whole call (events and activity lines included).
    let started = std::time::Instant::now();
    let r = f
        .client
        .post(
            &format!("/api/ss/campaigns/{id}/accept"),
            json!({"ids": ids}),
        )
        .await;
    let took = started.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(r.json()["accepted"], 500);
    println!("ACCEPT 500 through the route: {took:.1} ms");
    assert!(took < time_bar_ms(2000.0), "the accept call took {took} ms");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn campaign_field_validations_and_parent_check() {
    let f = Fixture::new().await;
    let cases: Vec<(&str, Value, &str)> = vec![
        ("empty_name", json!({ "name": "  " }), "invalid_name"),
        (
            "long_name",
            json!({ "name": "x".repeat(201) }),
            "invalid_name",
        ),
        (
            "control_name",
            json!({ "name": "Bad\nName" }),
            "invalid_name",
        ),
        (
            "empty_location",
            json!({ "location": "" }),
            "invalid_location",
        ),
        ("no_types", json!({ "typeIds": [] }), "invalid_type_ids"),
        (
            "blank_type",
            json!({ "typeIds": ["bakery", " "] }),
            "invalid_type_ids",
        ),
        ("zero_target", json!({ "target": 0 }), "invalid_target"),
        ("huge_target", json!({ "target": 10001 }), "invalid_target"),
        ("zero_budget", json!({ "budgetCents": 0 }), "invalid_budget"),
        (
            "negative_budget",
            json!({ "budgetCents": -5 }),
            "invalid_budget",
        ),
        (
            "long_fit_note",
            json!({ "fitNote": "x".repeat(2001) }),
            "invalid_fit_note",
        ),
    ];
    for (what, patch, error) in cases {
        let mut body = Fixture::body("Bad");
        body.as_object_mut()
            .expect("object")
            .extend(patch.as_object().expect("patch").clone());
        let r = f.client.post("/api/ss/campaigns", body).await;
        assert_eq!(r.status(), 422, "{what}: {}", r.text());
        assert_eq!(r.json()["error"], error, "{what}");
    }
    // A parent that does not exist refuses the start and creates nothing.
    let mut body = Fixture::body("Orphan");
    body["parentId"] = json!(Uuid::new_v4());
    let r = f.client.post("/api/ss/campaigns", body).await;
    assert_eq!(r.status(), 422, "{}", r.text());
    assert_eq!(r.json()["error"], "parent_not_found");
    assert_eq!(f.count("SELECT count(*) FROM ss_campaigns").await, 0);
    assert_eq!(f.count("SELECT count(*) FROM ss_agent_jobs").await, 0);

    // A real parent is accepted and recorded.
    let parent = f.start("Parent").await;
    let mut body = Fixture::body("Child");
    body["parentId"] = json!(parent);
    let r = f.client.post("/api/ss/campaigns", body).await;
    assert_eq!(r.status(), 201, "{}", r.text());
    assert_eq!(r.json()["parentId"], parent.to_string());
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn resume_a_finished_campaign_completes_it() {
    let f = Fixture::new().await;
    let id = f.start("Done already").await;
    // The campaign found its target while finding, then was paused.
    sqlx::query("UPDATE ss_campaigns SET found_count = target, spent_cents = 100 WHERE id = $1")
        .bind(id)
        .execute(&f.app.db.owner)
        .await
        .expect("seed counters");
    let r = f
        .client
        .post(&format!("/api/ss/campaigns/{id}/pause"), json!({}))
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let r = f
        .client
        .post(&format!("/api/ss/campaigns/{id}/resume"), json!({}))
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(
        r.json()["status"],
        "complete",
        "resuming past the target completes instead of finding again"
    );
    assert_eq!(f.find_jobs(id, "queued").await, 0, "no find job is queued");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn accept_stamps_the_relay_clock() {
    let f = Fixture::new().await;
    let at = chrono::DateTime::parse_from_rfc3339("2030-03-04T10:00:00Z")
        .expect("a date")
        .with_timezone(&chrono::Utc);
    f.clock.set(at);
    let id = f.start("Clocked").await;
    f.prospects(id, 3, 0, 0).await;
    let ids = f.ids(id, 2).await;
    let r = f
        .client
        .post(
            &format!("/api/ss/campaigns/{id}/accept"),
            json!({"ids": ids}),
        )
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(r.json()["accepted"], 2);
    let stamped: chrono::DateTime<chrono::Utc> = sqlx::query_scalar(
        "SELECT min(accepted_at) FROM ss_businesses WHERE campaign_id = $1 AND accepted_at IS NOT NULL",
    )
    .bind(id)
    .fetch_one(&f.app.db.owner)
    .await
    .expect("the stamp");
    assert_eq!(
        stamped, at,
        "accepted_at comes from the Clock, not SQL now()"
    );
}
