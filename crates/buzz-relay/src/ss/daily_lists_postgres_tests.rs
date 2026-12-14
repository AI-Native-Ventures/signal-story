//! Postgres backed proofs for the daily offer lists (P2-T26).
//!
//! All `#[ignore = "requires Postgres"]` like the other Signal Story database tests: the Postgres
//! lane runs them with `--run-ignored ignored-only`. The routes under test are
//! `daily_lists::router` (the admin's routes and the Messenger's tools), the same function the
//! relay serves. The clock is the test app's manual one; the Johannesburg day and the list ready
//! time follow it.
//!
//! `SS_SCALE=full` seeds the phase's ten-times size (500,000 businesses) for the plan checks;
//! without it a small set is seeded so the lane stays fast.

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::Method;
use axum::Router;
use buzz_core::ss::roles::Role;
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

use super::daily_lists::{self, local_date};
use super::jobs::{self, JobsState};
use super::perf_bar::time_bar_ms;
use super::settings_messaging_postgres_tests::connection;
use super::test_support::{ManualClock, TestAdmin, TestApp, TestClient};

/// 16:00 in Johannesburg on 10 December 2026: the list ready time.
fn ready_time() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 10, 14, 0, 0)
        .single()
        .expect("a date")
}

/// The day the lists made at [`ready_time`] are for.
const SEND_DAY: &str = "2026-12-11";

struct Fixture {
    app: TestApp,
    clock: Arc<ManualClock>,
    admin: TestAdmin,
    client: TestClient,
    number: Uuid,
    computer: Uuid,
}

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

impl Fixture {
    async fn new() -> Self {
        let app = TestApp::new().await;
        let clock = Arc::new(ManualClock::default());
        clock.set(ready_time());
        let admin = app.owner_admin.clone();

        // The agents, and the Mac the Messenger lives on.
        let computer: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_computers (device_pubkey, name, platform, app_version, linked_by) \
             VALUES ($1, 'Studio Mac', 'macos', '0.1.0', $2) RETURNING id",
        )
        .bind(&admin.device)
        .bind(admin.id)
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
            let home = (slug == "messenger").then_some(computer);
            sqlx::query(
                "INSERT INTO ss_agents (slug, owner_admin_id, daily_job_cap, home_computer_id) \
                 VALUES ($1, $2, 100, $3) \
                 ON CONFLICT (slug) DO UPDATE SET owner_admin_id = EXCLUDED.owner_admin_id, \
                     home_computer_id = EXCLUDED.home_computer_id, daily_job_cap = 100",
            )
            .bind(slug)
            .bind(admin.id)
            .bind(home)
            .execute(&app.db.owner)
            .await
            .expect("insert an agent");
        }
        let number = connection(&app.db.owner, 1, "Sunrise Web", "GREEN", 30).await;
        template(&app, "APPROVED").await;

        let routes = Self::routes(&app, &clock);
        let client = app.as_admin_with(&admin, routes);
        Self {
            app,
            clock,
            admin,
            client,
            number,
            computer,
        }
    }

    fn routes(app: &TestApp, clock: &Arc<ManualClock>) -> Router {
        daily_lists::router(app.db.app.clone(), clock.clone()).merge(jobs::router(JobsState {
            pool: app.db.app.clone(),
            clock: clock.clone(),
        }))
    }

    fn router(&self) -> Router {
        Self::routes(&self.app, &self.clock)
    }

    async fn client_as(&self, role: Role) -> TestClient {
        let other = self.app.admin(role).await;
        self.app.as_admin_with(&other, self.router())
    }

    async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
            .fetch_one(&self.app.db.owner)
            .await
            .expect("count")
    }

    /// Outgoing offer messages on the Colony queue.
    async fn offers(&self) -> i64 {
        self.count(
            "SELECT count(*) FROM whatsapp_messages \
             WHERE direction = 'out' AND idempotency_key LIKE 'list:%'",
        )
        .await
    }

    /// `n` accepted, not contacted businesses with a WhatsApp number, best fit first: the first
    /// has fit 100 and each next one a point less. `tag` keeps names and numbers apart between
    /// calls.
    async fn leads(&self, n: i64) {
        let before = self.count("SELECT count(*) FROM ss_businesses").await;
        sqlx::query(
            "INSERT INTO ss_businesses \
                 (name, contact_name, wa_id, industry_id, business_type_id, location, area_key, \
                  google_place_id, dedupe_key, rating_hundredths, review_count, source, fit_score, \
                  fit_signals, accepted_at, accepted_by, stage, stage_changed_at, last_activity_at) \
             SELECT 'Business ' || (k + $1), 'Contact ' || (k + $1), \
                    '278' || lpad((k + $1)::text, 8, '0'), 'industry', 'bakery', 'Cape Town', 'area', \
                    'place-' || (k + $1), 'dedupe-' || (k + $1), 450, 12, 'scout', \
                    GREATEST(100 - k, 1)::smallint, '[\"NO_WEBSITE\"]'::jsonb, now(), $2::uuid, \
                    'not_contacted', now(), now() \
             FROM generate_series(1, $3::bigint) k",
        )
        .bind(before)
        .bind(self.admin.id)
        .bind(n)
        .execute(&self.app.db.owner)
        .await
        .expect("insert leads");
    }

    /// Run the scheduler step and return the id of the list for the number.
    async fn tick(&self) -> daily_lists::TickReport {
        daily_lists::tick(&self.app.db.app, self.clock.as_ref())
            .await
            .expect("tick")
    }

    async fn list_id(&self) -> Uuid {
        sqlx::query_scalar("SELECT id FROM ss_daily_lists WHERE whatsapp_connection_id = $1 AND send_date = $2::date")
            .bind(self.number)
            .bind(SEND_DAY)
            .fetch_one(&self.app.db.owner)
            .await
            .expect("the list")
    }

    async fn list_status(&self, list: Uuid) -> String {
        sqlx::query_scalar("SELECT status FROM ss_daily_lists WHERE id = $1")
            .bind(list)
            .fetch_one(&self.app.db.owner)
            .await
            .expect("status")
    }

    /// Claim the Messenger's job on the home computer. Returns the token.
    async fn claim(&self) -> String {
        let r = self
            .client
            .post("/api/ss/jobs/claim", json!({ "computerId": self.computer }))
            .await;
        assert_eq!(r.status(), 200, "{}", r.text());
        r.json()["job"]["claimToken"]
            .as_str()
            .expect("a token")
            .to_owned()
    }

    /// The Messenger reads the candidates and keeps them all with clean names.
    async fn review_all(&self, list: Uuid, token: &str) -> (u16, Value) {
        let router = self.router();
        let (status, body) = bearer_call(
            &router,
            "GET",
            &format!("/api/ss/agent/lists/{list}/candidates"),
            Some(token),
            None,
        )
        .await;
        assert_eq!(status, 200, "{body}");
        let items: Vec<Value> = body["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .map(|c| {
                json!({
                    "businessId": c["businessId"],
                    "ownerFirstName": "Thandi",
                    "displayName": format!("Studio {}", c["position"]),
                    "keep": true,
                    "note": null,
                })
            })
            .collect();
        bearer_call(
            &router,
            "POST",
            &format!("/api/ss/agent/lists/{list}/submit"),
            Some(token),
            Some(json!({ "items": items })),
        )
        .await
    }

    /// Seed `n` leads, make the list at the ready time, and let the Messenger review it: the list
    /// needs an ok.
    async fn ready_list(&self, n: i64) -> Uuid {
        self.leads(n).await;
        let report = self.tick().await;
        assert_eq!(report.prepared, 1);
        let list = self.list_id().await;
        let token = self.claim().await;
        let (status, body) = self.review_all(list, &token).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(self.list_status(list).await, "needs_ok");
        list
    }

    async fn approve(&self, list: Uuid, expected: i64) -> (u16, Value) {
        let r = self
            .client
            .post(
                &format!("/api/ss/lists/{list}/approve"),
                json!({ "expectedCount": expected }),
            )
            .await;
        (r.status(), r.json())
    }
}

async fn template(app: &TestApp, status: &str) {
    sqlx::query(
        "INSERT INTO whatsapp_templates \
             (community_id, name, language, category, status, waba_id, body, slots) \
         VALUES ($1, 'first_offer', 'en', 'MARKETING', $2, 'waba-1', \
                 'Hi {{1}}, we made a free website preview for {{2}}. Want to see it?', 2) \
         ON CONFLICT (community_id, waba_id, name, language) DO UPDATE SET status = EXCLUDED.status",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(status)
    .execute(&app.db.owner)
    .await
    .expect("insert the template");
}

// ---- the agent's tools -----------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn agent_cannot_add_a_business() {
    let f = Fixture::new().await;
    f.leads(30).await;
    // Two more leads the rules leave out: one not accepted, one already contacted.
    let outsiders: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO ss_businesses \
             (name, wa_id, industry_id, business_type_id, location, area_key, google_place_id, \
              dedupe_key, rating_hundredths, review_count, source, fit_score, fit_signals, \
              accepted_at, accepted_by, stage, stage_changed_at, last_activity_at) \
         VALUES ('Outsider A', '27990000001', 'i', 'bakery', 'Cape Town', 'a', 'po-a', 'do-a', 1, 1, \
                 'scout', 99, '[]'::jsonb, NULL, NULL, 'not_contacted', now(), now()), \
                ('Outsider B', '27990000002', 'i', 'bakery', 'Cape Town', 'a', 'po-b', 'do-b', 1, 1, \
                 'scout', 99, '[]'::jsonb, now(), $1, 'offer_sent', now(), now()) \
         RETURNING id",
    )
    .bind(f.admin.id)
    .fetch_all(&f.app.db.owner)
    .await
    .expect("outsiders");
    assert_eq!(f.tick().await.prepared, 1);
    let list = f.list_id().await;
    let token = f.claim().await;
    let router = f.router();

    let (_, candidates) = bearer_call(
        &router,
        "GET",
        &format!("/api/ss/agent/lists/{list}/candidates"),
        Some(&token),
        None,
    )
    .await;
    let ids: Vec<Value> = candidates["candidates"]
        .as_array()
        .expect("candidates")
        .iter()
        .map(|c| c["businessId"].clone())
        .collect();
    assert_eq!(ids.len(), 30, "only the rules' 30 are shown");
    assert!(
        !candidates.to_string().contains("27820") && !candidates.to_string().contains("wa_id"),
        "the agent never sees a number"
    );

    for outsider in &outsiders {
        let mut items: Vec<Value> = ids
            .iter()
            .map(|id| {
                json!({"businessId": id, "ownerFirstName": "Thandi", "displayName": "Studio", "keep": true})
            })
            .collect();
        items.push(json!({
            "businessId": outsider, "ownerFirstName": "Sipho", "displayName": "Added", "keep": true
        }));
        let (status, body) = bearer_call(
            &router,
            "POST",
            &format!("/api/ss/agent/lists/{list}/submit"),
            Some(&token),
            Some(json!({ "items": items })),
        )
        .await;
        assert_eq!(status, 422, "{body}");
        assert_eq!(body["error"], "not_a_candidate");
    }
    assert_eq!(
        f.list_status(list).await,
        "drafting",
        "a refused submit changes nothing"
    );
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_daily_list_items WHERE list_id = '{list}'"
        ))
        .await,
        30
    );
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_daily_list_items WHERE list_id = '{list}' AND state <> 'candidate'"
        ))
        .await,
        0
    );

    // No token, a stale token and another list are refused.
    let (status, _) = bearer_call(
        &router,
        "GET",
        &format!("/api/ss/agent/lists/{list}/candidates"),
        None,
        None,
    )
    .await;
    assert_eq!(status, 401);
    let (status, body) = bearer_call(
        &router,
        "GET",
        &format!("/api/ss/agent/lists/{}/candidates", Uuid::new_v4()),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, 403, "{body}");
    // An admin's session is not a job token.
    assert_eq!(
        f.client
            .get(&format!("/api/ss/agent/lists/{list}/candidates"))
            .await
            .status(),
        401
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn name_rules() {
    let f = Fixture::new().await;
    f.leads(3).await;
    f.tick().await;
    let list = f.list_id().await;
    let token = f.claim().await;
    let router = f.router();
    let (_, candidates) = bearer_call(
        &router,
        "GET",
        &format!("/api/ss/agent/lists/{list}/candidates"),
        Some(&token),
        None,
    )
    .await;
    let ids: Vec<Value> = candidates["candidates"]
        .as_array()
        .expect("candidates")
        .iter()
        .map(|c| c["businessId"].clone())
        .collect();
    let submit = |owner: &'static str, display: &'static str| {
        let ids = ids.clone();
        let router = router.clone();
        let token = token.clone();
        async move {
            let items: Vec<Value> = ids
                .iter()
                .map(|id| {
                    json!({"businessId": id, "ownerFirstName": owner, "displayName": display, "keep": true})
                })
                .collect();
            bearer_call(
                &router,
                "POST",
                &format!("/api/ss/agent/lists/{list}/submit"),
                Some(&token),
                Some(json!({ "items": items })),
            )
            .await
        }
    };

    for display in [
        "SUNRISE UPHOLSTERY\nhttp://x.co",
        "Sunrise\nUpholstery",
        "www.sunrise.co.za",
        "mail me at info@sunrise",
        "",
    ] {
        let (status, body) = submit("Thandi", display).await;
        assert_eq!(status, 422, "{display:?}: {body}");
        assert_eq!(body["error"], "invalid_display_name", "{display:?}");
    }
    let (status, body) = submit("R2D2", "Studio 54").await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"], "invalid_owner_first_name");
    for owner in ["", "Vusi Dlamini", "Vusi1"] {
        let (status, body) = submit(owner, "Studio 54").await;
        assert_eq!(status, 422, "{owner:?}: {body}");
    }
    assert_eq!(
        f.list_status(list).await,
        "drafting",
        "refusals change nothing"
    );

    let (status, body) = submit("Thandi", "Studio 54").await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(f.list_status(list).await, "needs_ok");
    let names: Vec<String> =
        sqlx::query_scalar("SELECT display_name FROM ss_daily_list_items WHERE list_id = $1")
            .bind(list)
            .fetch_all(&f.app.db.owner)
            .await
            .expect("names");
    assert!(names.iter().all(|n| n == "Studio 54"));
}

// ---- the admin's list ------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn approve_rechecks_the_stop_list() {
    let f = Fixture::new().await;
    let list = f.ready_list(30).await;
    // One of the 30 opts out after the list was drawn up and before the admin approves.
    let (business, wa_id): (Uuid, String) = sqlx::query_as(
        "SELECT b.id, b.wa_id FROM ss_daily_list_items i JOIN ss_businesses b ON b.id = i.business_id \
         WHERE i.list_id = $1 AND i.position = 7",
    )
    .bind(list)
    .fetch_one(&f.app.db.owner)
    .await
    .expect("one item");
    sqlx::query(
        "INSERT INTO ss_stop_list (wa_id, said, reason_kind, source, added_by_kind) \
         VALUES ($1, 'Stop', 'stop_word', 'inbound', 'owner')",
    )
    .bind(&wa_id)
    .execute(&f.app.db.owner)
    .await
    .expect("stop one");

    let (status, body) = f.approve(list, 30).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["queued"], 29);
    assert_eq!(body["heldByStop"], 1);
    assert_eq!(f.offers().await, 29);
    let state: String = sqlx::query_scalar(
        "SELECT state FROM ss_daily_list_items WHERE list_id = $1 AND business_id = $2",
    )
    .bind(list)
    .bind(business)
    .fetch_one(&f.app.db.owner)
    .await
    .expect("state");
    assert_eq!(state, "held_by_stop");
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM whatsapp_messages WHERE wa_id = '{wa_id}' AND direction = 'out'"
        ))
        .await,
        0,
        "the stopped number gets no message"
    );

    let view = f.client.get(&format!("/api/ss/lists/{list}")).await;
    assert_eq!(view.status(), 200, "{}", view.text());
    let view = view.json();
    assert_eq!(view["heldBack"], 1);
    assert_eq!(view["status"], "approved");
    assert_eq!(view["costCents"], 29 * 150);
    assert!(
        !view.to_string().contains(&wa_id),
        "an offer never carries a number"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn approve_needs_the_count_the_admin_saw() {
    let f = Fixture::new().await;
    let list = f.ready_list(30).await;

    let (status, body) = f.approve(list, 29).await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"], "list_changed");
    assert_eq!(body["currentCount"], 30);
    assert_eq!(f.offers().await, 0);
    assert_eq!(f.list_status(list).await, "needs_ok");

    // The admin takes one off, so the count they saw is now 29, and a stale 30 is refused.
    let business: Uuid = sqlx::query_scalar(
        "SELECT business_id FROM ss_daily_list_items WHERE list_id = $1 AND position = 3",
    )
    .bind(list)
    .fetch_one(&f.app.db.owner)
    .await
    .expect("an item");
    let removed = f
        .client
        .post(
            &format!("/api/ss/lists/{list}/remove"),
            json!({ "businessId": business }),
        )
        .await;
    assert_eq!(removed.status(), 200, "{}", removed.text());
    assert_eq!(removed.json()["count"], 29);
    let again = f
        .client
        .post(
            &format!("/api/ss/lists/{list}/remove"),
            json!({ "businessId": business }),
        )
        .await;
    assert_eq!(again.status(), 200, "removing twice is not an error");
    assert_eq!(again.json()["count"], 29);
    let (status, body) = f.approve(list, 30).await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"], "list_changed");
    assert_eq!(body["currentCount"], 29);
    assert_eq!(f.offers().await, 0);

    let (status, body) = f.approve(list, 29).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["queued"], 29);
    assert_eq!(f.offers().await, 29);

    // A business that is not on the list.
    let r = f
        .client
        .post(
            &format!("/api/ss/lists/{list}/remove"),
            json!({ "businessId": Uuid::new_v4() }),
        )
        .await;
    assert!(
        r.status() == 404 || r.status() == 409,
        "an approved list is not edited: {}",
        r.text()
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn template_not_approved_blocks() {
    let f = Fixture::new().await;
    let list = f.ready_list(30).await;
    for status in ["PENDING", "REJECTED", "PAUSED"] {
        template(&f.app, status).await;
        let (code, body) = f.approve(list, 30).await;
        assert_eq!(code, 409, "{status}: {body}");
        assert_eq!(body["error"], "template_not_approved", "{status}");
    }
    sqlx::query("DELETE FROM whatsapp_templates WHERE name = 'first_offer'")
        .execute(&f.app.db.owner)
        .await
        .expect("remove the template");
    let (code, body) = f.approve(list, 30).await;
    assert_eq!(code, 409, "{body}");
    assert_eq!(
        body["error"], "template_not_approved",
        "a missing template too"
    );
    assert_eq!(f.offers().await, 0, "nothing was queued");
    assert_eq!(f.list_status(list).await, "needs_ok");

    // The header says what Meta says.
    template(&f.app, "PENDING").await;
    let view = f.client.get(&format!("/api/ss/lists/{list}")).await.json();
    assert_eq!(view["template"]["status"], "In review");

    template(&f.app, "APPROVED").await;
    let (code, body) = f.approve(list, 30).await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(f.offers().await, 30);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn paused_number_blocks() {
    let f = Fixture::new().await;
    let list = f.ready_list(30).await;
    sqlx::query("UPDATE whatsapp_connections SET owner_paused = true, owner_paused_by = decode(repeat('ab', 32), 'hex'), owner_paused_at = now() WHERE id = $1")
        .bind(f.number)
        .execute(&f.app.db.owner)
        .await
        .expect("pause the number");
    let (code, body) = f.approve(list, 30).await;
    assert_eq!(code, 409, "{body}");
    assert_eq!(body["error"], "number_paused");
    assert_eq!(f.offers().await, 0);
    assert_eq!(f.list_status(list).await, "needs_ok");

    sqlx::query("UPDATE whatsapp_connections SET owner_paused = false, owner_paused_by = NULL, owner_paused_at = NULL WHERE id = $1")
        .bind(f.number)
        .execute(&f.app.db.owner)
        .await
        .expect("resume the number");
    let (code, body) = f.approve(list, 30).await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(f.offers().await, 30);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn cost_for_30_is_4500_cents() {
    let f = Fixture::new().await;
    let list = f.ready_list(30).await;
    let before = f.client.get(&format!("/api/ss/lists/{list}")).await.json();
    assert_eq!(before["count"], 30);
    assert_eq!(
        before["costCents"], 4500,
        "the admin sees the cost before approving"
    );
    assert_eq!(before["checkedAgainstStopList"], true);
    assert_eq!(before["startsAt"], "08:00");
    assert_eq!(before["endsAt"], "18:00");
    assert_eq!(before["template"]["status"], "Approved");
    assert_eq!(before["number"]["name"], "Number 1");

    let (code, body) = f.approve(list, 30).await;
    assert_eq!(code, 200, "{body}");
    assert_eq!(body["costCents"], 4500);
    let (cost, count): (i64, i32) =
        sqlx::query_as("SELECT cost_cents, item_count FROM ss_daily_lists WHERE id = $1")
            .bind(list)
            .fetch_one(&f.app.db.owner)
            .await
            .expect("the list");
    assert_eq!((cost, count), (4500, 30));
    let first: String = body["firstSendAt"].as_str().expect("planned").to_owned();
    let last: String = body["lastSendAt"].as_str().expect("planned").to_owned();
    assert!(first <= last);
    assert_eq!(
        f.count("SELECT count(*) FROM audit_log WHERE action = 'list.approved'")
            .await,
        1
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn approve_twice_is_idempotent() {
    let f = Fixture::new().await;
    let list = f.ready_list(30).await;
    let (code, first) = f.approve(list, 30).await;
    assert_eq!(code, 200, "{first}");
    assert_eq!(first["alreadyApproved"], false);
    let (code, second) = f.approve(list, 30).await;
    assert_eq!(code, 200, "{second}");
    assert_eq!(second["alreadyApproved"], true);
    assert_eq!(second["queued"], 30);
    assert_eq!(f.offers().await, 30, "30 rows, not 60");
    assert_eq!(
        f.count("SELECT count(*) FROM audit_log WHERE action = 'list.approved'")
            .await,
        1
    );
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_daily_list_items WHERE list_id = '{list}' AND state = 'queued' AND whatsapp_message_id IS NOT NULL"
        ))
        .await,
        30
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_admins_approve_at_once() {
    let f = Fixture::new().await;
    let list = f.ready_list(30).await;
    let other = f.app.admin(Role::RunTheDay).await;
    let second = f.app.as_admin_with(&other, f.router());
    let uri = format!("/api/ss/lists/{list}/approve");
    let (a, b) = tokio::join!(
        f.client.post(&uri, json!({"expectedCount": 30})),
        second.post(&uri, json!({"expectedCount": 30})),
    );
    assert_eq!(a.status(), 200, "{}", a.text());
    assert_eq!(b.status(), 200, "{}", b.text());
    let repeats = [a.json(), b.json()]
        .iter()
        .filter(|r| r["alreadyApproved"] == true)
        .count();
    assert_eq!(repeats, 1, "one approved, the other saw it done");
    assert_eq!(f.offers().await, 30, "exactly 30 rows");
    assert_eq!(
        f.count("SELECT count(*) FROM audit_log WHERE action = 'list.approved'")
            .await,
        1
    );
    assert_eq!(f.list_status(list).await, "approved");
}

// ---- the scheduler step ----------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn no_approval_no_send() {
    let f = Fixture::new().await;
    let list = f.ready_list(30).await;

    // The send day opens at 08:00 Johannesburg (06:00Z). Nothing goes without an approval.
    f.clock.set(
        Utc.with_ymd_and_hms(2026, 12, 11, 7, 0, 0)
            .single()
            .expect("a date"),
    );
    f.tick().await;
    assert_eq!(f.offers().await, 0, "zero queued rows past 08:00");
    assert_eq!(
        f.count("SELECT count(*) FROM whatsapp_messages WHERE direction = 'out'")
            .await,
        0
    );
    assert_eq!(f.list_status(list).await, "needs_ok");

    // Still open just before the window ends.
    f.clock.set(
        Utc.with_ymd_and_hms(2026, 12, 11, 15, 59, 0)
            .single()
            .expect("a date"),
    );
    f.tick().await;
    assert_eq!(f.list_status(list).await, "needs_ok");

    // 18:00 Johannesburg (16:00Z): the list is missed.
    f.clock.set(
        Utc.with_ymd_and_hms(2026, 12, 11, 16, 0, 0)
            .single()
            .expect("a date"),
    );
    let report = f.tick().await;
    assert_eq!(report.missed, 1);
    assert_eq!(f.list_status(list).await, "missed");
    assert_eq!(f.offers().await, 0);
    assert_eq!(
        f.count("SELECT count(*) FROM audit_log WHERE action = 'list.missed'")
            .await,
        1
    );
    // Running the step again does not miss it twice.
    assert_eq!(f.tick().await.missed, 0);

    // It cannot be approved now.
    let (code, body) = f.approve(list, 30).await;
    assert_eq!(code, 409, "{body}");
    assert_eq!(f.offers().await, 0);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn ready_time_is_johannesburg() {
    let f = Fixture::new().await;
    f.leads(10).await;
    // A second number that is paused gets no list.
    let paused = connection(&f.app.db.owner, 2, "Moonlight Web", "GREEN", 30).await;
    sqlx::query("UPDATE whatsapp_connections SET owner_paused = true, owner_paused_by = decode(repeat('ab', 32), 'hex'), owner_paused_at = now() WHERE id = $1")
        .bind(paused)
        .execute(&f.app.db.owner)
        .await
        .expect("pause");

    f.clock.set(
        Utc.with_ymd_and_hms(2026, 12, 10, 13, 59, 0)
            .single()
            .expect("a date"),
    );
    assert_eq!(f.tick().await.prepared, 0);
    assert_eq!(
        f.count("SELECT count(*) FROM ss_daily_lists").await,
        0,
        "13:59Z is 15:59 there"
    );

    f.clock.set(ready_time());
    assert_eq!(f.tick().await.prepared, 1, "14:00Z is 16:00 there");
    assert_eq!(f.count("SELECT count(*) FROM ss_daily_lists").await, 1);
    let list = f.list_id().await;
    let (date, status, template): (chrono::NaiveDate, String, String) =
        sqlx::query_as("SELECT send_date, status, template_name FROM ss_daily_lists WHERE id = $1")
            .bind(list)
            .fetch_one(&f.app.db.owner)
            .await
            .expect("the list");
    assert_eq!(date.to_string(), SEND_DAY, "tomorrow in Johannesburg");
    assert_eq!(local_date(ready_time()).to_string(), "2026-12-10");
    assert_eq!(status, "drafting");
    assert_eq!(template, "first_offer");
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_daily_lists WHERE whatsapp_connection_id = '{paused}'"
        ))
        .await,
        0
    );
    let (kind, reference, job_type): (String, String, String) = sqlx::query_as(
        "SELECT origin_kind, origin_ref, job_type FROM ss_agent_jobs WHERE job_type = 'messenger_prepare_list'",
    )
    .fetch_one(&f.app.db.owner)
    .await
    .expect("one prepare job");
    assert_eq!((kind.as_str(), reference.as_str()), ("rule", "list_ready"));
    assert_eq!(job_type, "messenger_prepare_list");
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_daily_list_items WHERE list_id = '{list}'"
        ))
        .await,
        10
    );

    // Ticking again, at once or later the same day, makes nothing more.
    assert_eq!(f.tick().await.prepared, 0);
    f.clock.set(
        Utc.with_ymd_and_hms(2026, 12, 10, 20, 0, 0)
            .single()
            .expect("a date"),
    );
    assert_eq!(f.tick().await.prepared, 0);
    assert_eq!(f.count("SELECT count(*) FROM ss_daily_lists").await, 1);
    assert_eq!(
        f.count("SELECT count(*) FROM ss_agent_jobs WHERE job_type = 'messenger_prepare_list'")
            .await,
        1
    );

    // Two relay machines ticking at once make one list per number.
    let g = Fixture::new().await;
    g.leads(10).await;
    let pool = g.app.db.app.clone();
    let clock = g.clock.clone();
    let (a, b) = tokio::join!(
        daily_lists::tick(&pool, clock.as_ref()),
        daily_lists::tick(&pool, clock.as_ref()),
    );
    let (a, b) = (a.expect("tick"), b.expect("tick"));
    assert_eq!(a.prepared + b.prepared, 1);
    assert_eq!(g.count("SELECT count(*) FROM ss_daily_lists").await, 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn candidates_follow_the_rules() {
    let f = Fixture::new().await;
    // 40 good leads, fit 99 down to 60, and a cap of 30 on the number.
    f.leads(40).await;
    // One with no number, one stop-listed by number, one stop-listed by business, one not
    // accepted, one contacted, one already on another open list, one unscored.
    sqlx::query("UPDATE ss_businesses SET wa_id = NULL WHERE name = 'Business 1'")
        .execute(&f.app.db.owner)
        .await
        .expect("no number");
    sqlx::query(
        "INSERT INTO ss_stop_list (wa_id, said, reason_kind, source, added_by_kind) \
         SELECT wa_id, 'Stop', 'stop_word', 'inbound', 'owner' FROM ss_businesses WHERE name = 'Business 2'",
    )
    .execute(&f.app.db.owner)
    .await
    .expect("stop by number");
    sqlx::query(
        "INSERT INTO ss_stop_list (wa_id, business_id, said, reason_kind, source, added_by_kind) \
         SELECT '27770000001', id, 'Stop', 'stop_word', 'inbound', 'owner' FROM ss_businesses WHERE name = 'Business 3'",
    )
    .execute(&f.app.db.owner)
    .await
    .expect("stop by business");
    sqlx::query(
        "UPDATE ss_businesses SET accepted_at = NULL, accepted_by = NULL WHERE name = 'Business 4'",
    )
    .execute(&f.app.db.owner)
    .await
    .expect("not accepted");
    sqlx::query("UPDATE ss_businesses SET stage = 'offer_sent' WHERE name = 'Business 5'")
        .execute(&f.app.db.owner)
        .await
        .expect("contacted");
    sqlx::query("UPDATE ss_businesses SET fit_score = NULL WHERE name = 'Business 40'")
        .execute(&f.app.db.owner)
        .await
        .expect("unscored");
    // Business 6 is on another number's open list for the same day.
    let other = connection(&f.app.db.owner, 2, "Moonlight Web", "GREEN", 30).await;
    let other_list: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_daily_lists (send_date, whatsapp_connection_id, template_name, status) \
         VALUES ('2026-12-11', $1, 'first_offer', 'needs_ok') RETURNING id",
    )
    .bind(other)
    .fetch_one(&f.app.db.owner)
    .await
    .expect("another list");
    sqlx::query(
        "INSERT INTO ss_daily_list_items (list_id, business_id, position, display_name, state) \
         SELECT $1, id, 1, name, 'kept' FROM ss_businesses WHERE name = 'Business 6'",
    )
    .bind(other_list)
    .execute(&f.app.db.owner)
    .await
    .expect("on another list");
    sqlx::query("UPDATE whatsapp_connections SET owner_paused = true, owner_paused_by = decode(repeat('ab', 32), 'hex'), owner_paused_at = now() WHERE id = $1")
        .bind(other)
        .execute(&f.app.db.owner)
        .await
        .expect("so only one number prepares");

    f.tick().await;
    let list = f.list_id().await;
    let names: Vec<String> = sqlx::query_scalar(
        "SELECT b.name FROM ss_daily_list_items i JOIN ss_businesses b ON b.id = i.business_id \
         WHERE i.list_id = $1 ORDER BY i.position",
    )
    .bind(list)
    .fetch_all(&f.app.db.owner)
    .await
    .expect("names");
    assert_eq!(names.len(), 30, "the number's daily cap");
    for left_out in [1, 2, 3, 4, 5, 6] {
        assert!(
            !names.contains(&format!("Business {left_out}")),
            "Business {left_out} must not be offered"
        );
    }
    // Best fit first: Business 7 has the best fit left (fit 100 - 7).
    assert_eq!(names[0], "Business 7");
    assert_eq!(names[1], "Business 8");
    assert_eq!(names[29], "Business 36", "30 of the 34 left, best first");
    assert!(
        !names.contains(&"Business 40".to_owned()),
        "the unscored one goes last"
    );
    let fits: Vec<Option<i16>> = sqlx::query_scalar(
        "SELECT fit_at_prep FROM ss_daily_list_items WHERE list_id = $1 ORDER BY position",
    )
    .bind(list)
    .fetch_all(&f.app.db.owner)
    .await
    .expect("fits");
    assert!(fits.windows(2).all(|w| w[0] >= w[1]));

    // The minimum fit: with the floor at 80 nothing is left to offer on the next day (the list is
    // cancelled and no job is queued); at 60 the three scored leads below the first list's 30 go on.
    let jobs_before = f
        .count("SELECT count(*) FROM ss_agent_jobs WHERE job_type = 'messenger_prepare_list'")
        .await;
    for (floor, day, expected) in [(80, "2026-12-12", 0_i64), (60, "2026-12-13", 3)] {
        super::settings::set_in_tx(
            &f.app.db.app,
            "outreach.min_fit_score",
            json!(floor),
            super::activity::Actor::admin(f.admin.id),
        )
        .await
        .expect("set the floor");
        let date: chrono::NaiveDate = day.parse().expect("a date");
        let mut tx = f.app.db.app.begin().await.expect("begin");
        let made = daily_lists::prepare(&mut tx, f.number, date, ready_time())
            .await
            .expect("prepare");
        tx.commit().await.expect("commit");
        let (status, count): (String, i64) = sqlx::query_as(
            "SELECT l.status, (SELECT count(*) FROM ss_daily_list_items WHERE list_id = l.id) \
             FROM ss_daily_lists l WHERE l.id = $1",
        )
        .bind(made)
        .fetch_one(&f.app.db.owner)
        .await
        .expect("the list");
        assert_eq!(count, expected, "floor {floor}");
        assert_eq!(
            status,
            if expected == 0 {
                "cancelled"
            } else {
                "drafting"
            },
            "floor {floor}"
        );
        // The same call again finds the same list.
        let mut tx = f.app.db.app.begin().await.expect("begin");
        let again = daily_lists::prepare(&mut tx, f.number, date, ready_time())
            .await
            .expect("prepare again");
        tx.commit().await.expect("commit");
        assert_eq!(again, made);
    }
    assert_eq!(
        f.count("SELECT count(*) FROM ss_agent_jobs WHERE job_type = 'messenger_prepare_list'")
            .await,
        jobs_before + 1,
        "only the list with candidates asked the Messenger"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn money_role_and_signed_out_are_refused() {
    let f = Fixture::new().await;
    let list = f.ready_list(30).await;
    let money = f.client_as(Role::SeeMoney).await;
    for (what, response) in [
        (
            "lists",
            money.get(&format!("/api/ss/lists?date={SEND_DAY}")).await,
        ),
        ("one", money.get(&format!("/api/ss/lists/{list}")).await),
        (
            "approve",
            money
                .post(
                    &format!("/api/ss/lists/{list}/approve"),
                    json!({"expectedCount": 30}),
                )
                .await,
        ),
        (
            "hold",
            money
                .post(&format!("/api/ss/lists/{list}/hold"), json!({}))
                .await,
        ),
        (
            "remove",
            money
                .post(
                    &format!("/api/ss/lists/{list}/remove"),
                    json!({"businessId": Uuid::new_v4()}),
                )
                .await,
        ),
    ] {
        assert_eq!(response.status(), 403, "{what}: {}", response.text());
    }
    assert_eq!(f.offers().await, 0);
    let anon = f.app.anonymous_with(f.router());
    assert_eq!(
        anon.get(&format!("/api/ss/lists?date={SEND_DAY}"))
            .await
            .status(),
        401
    );

    // The day's lists, one per number, then hold and the held list approves.
    let day = f
        .client
        .get(&format!("/api/ss/lists?date={SEND_DAY}"))
        .await;
    assert_eq!(day.status(), 200, "{}", day.text());
    assert_eq!(day.json()["lists"].as_array().expect("lists").len(), 1);
    assert_eq!(day.json()["lists"][0]["status"], "needs_ok");
    let held = f
        .client
        .post(&format!("/api/ss/lists/{list}/hold"), json!({}))
        .await;
    assert_eq!(held.status(), 200, "{}", held.text());
    assert_eq!(held.json()["status"], "held");
    let (code, body) = f.approve(list, 30).await;
    assert_eq!(code, 200, "a held list may still be approved: {body}");

    // The items page by keyset, best fit first, with no number in them.
    let mut seen = std::collections::HashSet::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut uri = format!("/api/ss/lists/{list}?sort=fit&limit=10");
        if let Some(c) = &cursor {
            uri.push_str(&format!("&cursor={c}"));
        }
        let page = f.client.get(&uri).await;
        assert_eq!(page.status(), 200, "{}", page.text());
        let page = page.json();
        for item in page["items"].as_array().expect("items") {
            assert!(seen.insert(item["businessId"].as_str().expect("id").to_owned()));
            assert!(item.get("waId").is_none());
        }
        match page["nextCursor"].as_str() {
            Some(c) => cursor = Some(c.to_owned()),
            None => break,
        }
    }
    assert_eq!(seen.len(), 30);
    let bad = f
        .client
        .get(&format!("/api/ss/lists/{list}?cursor=garbage"))
        .await;
    assert_eq!(bad.status(), 400);
}

// ---- speed -----------------------------------------------------------------------------------

fn full_size() -> bool {
    std::env::var("SS_SCALE").as_deref() == Ok("full")
}

fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|l| l.trim().strip_prefix("Execution Time:"))
        .and_then(|t| t.trim().trim_end_matches("ms").trim().parse().ok())
        .expect("a plan with an execution time")
}

/// The candidate query at ten times the launch size: 500,000 businesses, a tenth of a million stop
/// list entries, and 500,000 list items. 60 candidates must come out in under 100 ms from the
/// next-to-offer index, with no sort of the table.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn candidate_query_stays_fast_at_ten_times_size() {
    let f = Fixture::new().await;
    let (businesses, stops, items) = if full_size() {
        (500_000, 100_000, 500_000)
    } else {
        (20_000, 2_000, 5_000)
    };
    let leads = f.app.db.seed_leads(businesses).await;
    let stop_list = f.app.db.seed_stop_list(stops).await;
    let list_items = f.app.db.seed_list_items(items).await;
    println!(
        "seeded {} businesses in {:?}, {} stop entries in {:?}, {} list items in {:?}",
        leads.rows,
        leads.elapsed,
        stop_list.rows,
        stop_list.elapsed,
        list_items.rows,
        list_items.elapsed
    );

    let mut conn = f.app.db.owner.acquire().await.expect("acquire");
    for (cap, min_fit) in [(60_i64, 0_i16), (60, 85), (1000, 0)] {
        let plan = buzz_db::ss_daily_lists::explain_candidates(&mut conn, cap, min_fit)
            .await
            .expect("explain");
        println!("CANDIDATES cap {cap} min_fit {min_fit}\n{plan}\n");
        assert!(
            plan.contains("ss_businesses_next_to_offer_idx"),
            "the candidates come off the next-to-offer index:\n{plan}"
        );
        assert!(!plan.contains("Seq Scan on ss_businesses"), "{plan}");
        assert!(
            !plan.contains("Sort Method"),
            "no sort of the table:\n{plan}"
        );
        let bar = if cap == 60 { 100.0 } else { 300.0 };
        let ms = execution_ms(&plan);
        assert!(
            ms < time_bar_ms(bar),
            "cap {cap} min_fit {min_fit} took {ms} ms"
        );
    }

    // And the whole step, through prepare: the list of 30 for the number.
    let started = std::time::Instant::now();
    let report = f.tick().await;
    let took = started.elapsed().as_secs_f64() * 1000.0;
    println!("tick (prepare one list of up to 30): {took:.1} ms");
    assert_eq!(report.prepared, 1);
    let list = f.list_id().await;
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_daily_list_items WHERE list_id = '{list}'"
        ))
        .await,
        30
    );
    assert!(took < time_bar_ms(1000.0), "the tick took {took} ms");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn template_with_too_many_slots_blocks() {
    let f = Fixture::new().await;
    let list = f.ready_list(5).await;
    sqlx::query(
        "UPDATE whatsapp_templates SET body = 'Hi {{1}}, preview for {{2}} in {{3}}', slots = 3 WHERE name = 'first_offer'",
    )
    .execute(&f.app.db.owner)
    .await
    .expect(" widen the template");
    let (code, body) = f.approve(list, 5).await;
    assert_eq!(code, 409, "{body}");
    assert_eq!(body["error"], "template_not_supported");
    assert_eq!(f.offers().await, 0);
    assert_eq!(f.list_status(list).await, "needs_ok");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn duplicate_item_and_invalid_note_are_refused_over_http() {
    let f = Fixture::new().await;
    f.leads(3).await;
    f.tick().await;
    let list = f.list_id().await;
    let token = f.claim().await;
    let router = f.router();
    let (_, candidates) = bearer_call(
        &router,
        "GET",
        &format!("/api/ss/agent/lists/{list}/candidates"),
        Some(&token),
        None,
    )
    .await;
    let ids: Vec<Value> = candidates["candidates"]
        .as_array()
        .expect("candidates")
        .iter()
        .map(|c| c["businessId"].clone())
        .collect();
    assert_eq!(ids.len(), 3);
    let item = |id: &Value| json!({"businessId": id, "ownerFirstName": "Thandi", "displayName": "Studio", "keep": true});
    // The same business twice in one submit.
    let items = vec![item(&ids[0]), item(&ids[0]), item(&ids[1])];
    let (status, body) = bearer_call(
        &router,
        "POST",
        &format!("/api/ss/agent/lists/{list}/submit"),
        Some(&token),
        Some(json!({ "items": items })),
    )
    .await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"], "duplicate_item");
    assert_eq!(f.list_status(list).await, "drafting", "nothing changed");

    // A note that is too long.
    let mut bad = item(&ids[0]);
    bad["note"] = json!("n".repeat(201));
    let items = vec![bad, item(&ids[1]), item(&ids[2])];
    let (status, body) = bearer_call(
        &router,
        "POST",
        &format!("/api/ss/agent/lists/{list}/submit"),
        Some(&token),
        Some(json!({ "items": items })),
    )
    .await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"], "invalid_note");
    assert_eq!(f.list_status(list).await, "drafting", "nothing changed");
    assert_eq!(
        f.count(&format!(
            "SELECT count(*) FROM ss_daily_list_items WHERE list_id = '{list}' AND state <> 'candidate'"
        ))
        .await,
        0
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn prepare_refuses_a_paused_number() {
    let f = Fixture::new().await;
    f.leads(5).await;
    sqlx::query("UPDATE whatsapp_connections SET owner_paused = true, owner_paused_by = decode(repeat('ab', 32), 'hex'), owner_paused_at = now() WHERE id = $1")
        .bind(f.number)
        .execute(&f.app.db.owner)
        .await
        .expect("pause the number");
    let mut tx = f.app.db.app.begin().await.expect("begin");
    let tomorrow = local_date(ready_time()).succ_opt().expect("tomorrow");
    let err = daily_lists::prepare(&mut tx, f.number, tomorrow, ready_time())
        .await
        .expect_err("a paused number gets no list");
    assert!(
        matches!(err, daily_lists::ListError::NumberPaused),
        "{err:?}"
    );
    tx.rollback().await.expect("rollback");
    assert_eq!(f.count("SELECT count(*) FROM ss_daily_lists").await, 0);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn offers_pin_the_contact_and_carry_the_connection() {
    let f = Fixture::new().await;
    let list = f.ready_list(3).await;
    let other = connection(&f.app.db.owner, 2, "Other brand", "GREEN", 30).await;
    let (business, wa): (Uuid, String) = sqlx::query_as(
        "SELECT i.business_id, b.wa_id FROM ss_daily_list_items i          JOIN ss_businesses b ON b.id = i.business_id          WHERE i.list_id = $1 ORDER BY i.position LIMIT 1",
    )
    .bind(list)
    .fetch_one(&f.app.db.owner)
    .await
    .expect("the first offer");
    sqlx::query(
        "INSERT INTO whatsapp_contacts (community_id, wa_id, display_name, connection_id)          VALUES ($1, $2, 'First', $3)",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(&wa)
    .bind(other)
    .execute(&f.app.db.owner)
    .await
    .expect("a contact pinned to the wrong number");
    let (code, body) = f.approve(list, 3).await;
    assert_eq!(code, 200, "{body}");
    let pinned: Uuid =
        sqlx::query_scalar("SELECT connection_id FROM whatsapp_contacts WHERE wa_id = $1")
            .bind(&wa)
            .fetch_one(&f.app.db.owner)
            .await
            .expect("the contact");
    assert_eq!(
        pinned, f.number,
        "the offer re-pins the contact to its number"
    );
    let sent_from: Uuid = sqlx::query_scalar(
        "SELECT connection_id FROM whatsapp_messages          WHERE direction = 'out' AND idempotency_key = $1",
    )
    .bind(format!("list:{list}:{business}"))
    .fetch_one(&f.app.db.owner)
    .await
    .expect("the message");
    assert_eq!(sent_from, f.number, "the message carries its connection");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn approve_twice_reports_the_same_blocked_count() {
    let f = Fixture::new().await;
    let list = f.ready_list(4).await;
    // One business moves on after the review: it is blocked at approval.
    sqlx::query(
        "UPDATE ss_businesses SET stage = 'offer_sent'          WHERE id = (SELECT business_id FROM ss_daily_list_items WHERE list_id = $1 ORDER BY position LIMIT 1)",
    )
    .bind(list)
    .execute(&f.app.db.owner)
    .await
    .expect("move one on");
    let (code, first) = f.approve(list, 4).await;
    assert_eq!(code, 200, "{first}");
    assert_eq!(first["blocked"], 1);
    assert_eq!(first["queued"], 3);
    let (code, second) = f.approve(list, 4).await;
    assert_eq!(code, 200, "{second}");
    assert_eq!(second["alreadyApproved"], true);
    assert_eq!(
        second["blocked"], 1,
        "the repeat agrees with the first answer"
    );
    assert_eq!(second["queued"], 3);
}
