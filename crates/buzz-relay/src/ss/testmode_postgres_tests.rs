//! Postgres backed proofs for test mode and the test clock (P2-T31).
//!
//! All `#[ignore = "requires Postgres"]` like the other Signal Story database tests: the Postgres
//! lane runs them with `--run-ignored ignored-only`. Run locally with `BUZZ_TEST_DATABASE_URL` set
//! and `--run-ignored all`.
//!
//! The routes under test are `testmode::router`, the same function the relay serves (it adds the
//! sign-in layer around it), over the restricted `ss_app` role. The sign-in layer is stood in for
//! by the device lookup the real layer ends in (`load_current_admin`).

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::Router;
use buzz_core::ss::clock::{Clock, TestClockAllowed};
use buzz_core::ss::jobs::AgentSlug;
use buzz_core::ss::roles::Role;
use buzz_core::ss::testmode::{Decision, Effect};
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use super::test_support::TestDb;
use super::testmode::{self, StoreClock, TestModeState};
use crate::config::SsEnv;

const DEVICE_HEADER: &str = "x-test-device";

const ALL_EFFECTS: [Effect; 4] = [
    Effect::SendWhatsapp,
    Effect::PaidSearch,
    Effect::PublishLive,
    Effect::Charge,
];

async fn test_sign_in(State(pool): State<PgPool>, mut request: Request, next: Next) -> Response {
    let device = request
        .headers()
        .get(DEVICE_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    if let Some(device) = device {
        if let Ok(Some(admin)) = super::permission::load_current_admin(&pool, &device).await {
            request.extensions_mut().insert(admin);
        }
    }
    next.run(request).await
}

struct Fixture {
    db: TestDb,
    router: Router,
    clock: Arc<StoreClock>,
    everything: String,
    run_the_day: String,
    see_money: String,
    admin: Uuid,
}

fn allowed() -> TestClockAllowed {
    TestClockAllowed::check(Some("dev"), Some("1"))
        .expect("dev allows the test clock")
        .expect("requested")
}

async fn insert_admin(db: &TestDb, email: &str, role: Role) -> (Uuid, String) {
    let mut conn = db.app.acquire().await.expect("acquire");
    let id = buzz_db::ss_admins::insert(&mut conn, email, "Test admin", role.as_str(), None)
        .await
        .expect("insert an admin");
    let device = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform) VALUES ($1, $2, 'Mac', 'macos')",
    )
    .bind(&device)
    .bind(id)
    .execute(&db.owner)
    .await
    .expect("insert a device");
    (id, device)
}

impl Fixture {
    async fn new() -> Self {
        Self::build(true).await
    }

    /// `with_clock: false` is a production-shaped deployment: no test clock at all.
    async fn build(with_clock: bool) -> Self {
        Self::build_in(with_clock, SsEnv::Dev).await
    }

    /// `env` is where the relay says it runs: the clock routes are mounted on dev and canary only.
    async fn build_in(with_clock: bool, env: SsEnv) -> Self {
        let db = TestDb::new().await;
        let (admin, everything) = insert_admin(&db, "ada@example.test", Role::Everything).await;
        let (_, run_the_day) = insert_admin(&db, "run@example.test", Role::RunTheDay).await;
        let (_, see_money) = insert_admin(&db, "money@example.test", Role::SeeMoney).await;
        for slug in [
            "scout",
            "messenger",
            "designer",
            "support",
            "success",
            "publisher",
            "bookkeeper",
        ] {
            sqlx::query(
                "INSERT INTO ss_agents (slug, owner_admin_id, daily_job_cap) VALUES ($1, $2, 100)",
            )
            .bind(slug)
            .bind(admin)
            .execute(&db.owner)
            .await
            .expect("insert an agent");
        }
        let clock = Arc::new(StoreClock::new(allowed()));
        let router = testmode::router(TestModeState {
            pool: db.app.clone(),
            clock: with_clock.then(|| Arc::clone(&clock)),
            env,
        })
        .layer(middleware::from_fn_with_state(db.app.clone(), test_sign_in));
        Self {
            db,
            router,
            clock,
            everything,
            run_the_day,
            see_money,
            admin,
        }
    }

    async fn call(
        &self,
        method: &str,
        uri: &str,
        device: Option<&str>,
        body: Option<Value>,
    ) -> (u16, Value) {
        let mut request = Request::builder()
            .method(Method::from_bytes(method.as_bytes()).expect("a method"))
            .uri(uri);
        if let Some(device) = device {
            request = request.header(DEVICE_HEADER, device);
        }
        let body = match body {
            Some(value) => {
                request = request.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        let response = self
            .router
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

    async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
            .fetch_one(&self.db.owner)
            .await
            .expect("count")
    }

    /// Ask the one question every effect asks, in its own transaction, and commit it.
    async fn effect(&self, agent: AgentSlug, effect: Effect, target: &str) -> Decision {
        let mut tx = self.db.app.begin().await.expect("begin");
        let decision = testmode::effect(&mut tx, agent, effect, target)
            .await
            .expect("effect");
        tx.commit().await.expect("commit");
        decision
    }

    async fn simulated_lines(&self) -> i64 {
        self.count("SELECT count(*) FROM audit_log WHERE action = 'test.simulated'")
            .await
    }
}

fn within_a_second(a: DateTime<Utc>, b: DateTime<Utc>) -> bool {
    (a - b).num_milliseconds().abs() < 1000
}

// ---- test mode --------------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn global_on_simulates_every_effect() {
    let f = Fixture::new().await;
    // Off: everything runs and nothing is written.
    for effect in ALL_EFFECTS {
        assert_eq!(
            f.effect(AgentSlug::Messenger, effect, "list-1").await,
            Decision::Run
        );
    }
    assert_eq!(f.simulated_lines().await, 0);

    let (status, body) = f
        .call(
            "PUT",
            "/api/ss/testmode",
            Some(&f.everything),
            Some(json!({"global": true})),
        )
        .await;
    assert_eq!(
        (status, body["global"].as_bool()),
        (200, Some(true)),
        "{body}"
    );
    for effect in ALL_EFFECTS {
        assert_eq!(
            f.effect(AgentSlug::Scout, effect, "business-7").await,
            Decision::Simulate,
            "{effect:?}"
        );
    }
    // One test.simulated line for each of the four effects.
    assert_eq!(f.simulated_lines().await, 4);
    let kinds: Vec<String> = sqlx::query_scalar(
        "SELECT detail->>'effect' FROM audit_log WHERE action = 'test.simulated' ORDER BY seq",
    )
    .fetch_all(&f.db.owner)
    .await
    .expect("lines");
    assert_eq!(
        kinds,
        ["send_whatsapp", "paid_search", "publish_live", "charge"]
    );
    let line = f.db.last_activity().await;
    assert_eq!(line.action, "test.simulated");
    assert_eq!(line.actor_kind, "agent");
    assert_eq!(line.actor_id.as_deref(), Some("scout"));
    assert_eq!(
        line.details,
        json!({"agent": "scout", "effect": "charge", "target": "business-7"})
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn per_agent_only_that_agent() {
    let f = Fixture::new().await;
    let (status, body) = f
        .call(
            "PUT",
            "/api/ss/testmode/agents/messenger",
            Some(&f.everything),
            Some(json!({"on": true})),
        )
        .await;
    assert_eq!((status, body["on"].as_bool()), (200, Some(true)), "{body}");
    assert_eq!(
        f.effect(AgentSlug::Messenger, Effect::SendWhatsapp, "row-1")
            .await,
        Decision::Simulate
    );
    assert_eq!(
        f.effect(AgentSlug::Scout, Effect::PaidSearch, "campaign-1")
            .await,
        Decision::Run
    );
    assert_eq!(f.simulated_lines().await, 1);
    let (_, body) = f
        .call("GET", "/api/ss/testmode", Some(&f.everything), None)
        .await;
    assert_eq!(body["global"], false);
    assert_eq!(body["agents"]["messenger"], true);
    assert_eq!(body["agents"]["scout"], false);
    assert_eq!(body["agents"].as_object().expect("agents").len(), 7);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn turning_off_needs_the_permission() {
    let f = Fixture::new().await;
    f.call(
        "PUT",
        "/api/ss/testmode",
        Some(&f.everything),
        Some(json!({"global": true})),
    )
    .await;
    // Run the day does not hold ChangeAgentInstructions: every write is refused, on and off.
    for (method, uri, body) in [
        ("PUT", "/api/ss/testmode", json!({"global": false})),
        ("PUT", "/api/ss/testmode", json!({"global": true})),
        ("PUT", "/api/ss/testmode/agents/scout", json!({"on": true})),
    ] {
        let (status, out) = f
            .call(method, uri, Some(&f.run_the_day), Some(body.clone()))
            .await;
        assert_eq!(
            (status, out["error"].as_str()),
            (403, Some("not_allowed")),
            "{uri} {body}"
        );
        let (status, _) = f.call(method, uri, Some(&f.see_money), Some(body)).await;
        assert_eq!(status, 403);
    }
    let (_, body) = f
        .call("GET", "/api/ss/testmode", Some(&f.everything), None)
        .await;
    assert_eq!(body["global"], true, "still on");
    // Anyone signed in can read it (a banner shows it); nobody signed in cannot.
    let (status, _) = f
        .call("GET", "/api/ss/testmode", Some(&f.run_the_day), None)
        .await;
    assert_eq!(status, 200);
    let (status, _) = f
        .call("GET", "/api/ss/testmode", Some(&f.see_money), None)
        .await;
    assert_eq!(status, 200);
    let (status, _) = f.call("GET", "/api/ss/testmode", None, None).await;
    assert_eq!(status, 401);
    let (status, _) = f
        .call(
            "PUT",
            "/api/ss/testmode",
            None,
            Some(json!({"global": false})),
        )
        .await;
    assert_eq!(status, 401);
    // An admin who holds it turns it off.
    let (status, _) = f
        .call(
            "PUT",
            "/api/ss/testmode",
            Some(&f.everything),
            Some(json!({"global": false})),
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(
        f.effect(AgentSlug::Scout, Effect::Charge, "x").await,
        Decision::Run
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_change_is_logged_and_a_repeat_is_not() {
    let f = Fixture::new().await;
    let (status, _) = f
        .call(
            "PUT",
            "/api/ss/testmode",
            Some(&f.everything),
            Some(json!({"global": true})),
        )
        .await;
    assert_eq!(status, 200);
    let line = f.db.last_activity().await;
    assert_eq!(line.action, "testmode.changed");
    assert_eq!(line.actor_id.as_deref(), Some(f.admin.to_string().as_str()));
    assert_eq!(
        line.details,
        json!({"scope": "global", "from": false, "to": true})
    );
    // The generic setting line is there as well.
    assert_eq!(
        f.count("SELECT count(*) FROM audit_log WHERE action = 'setting.changed'")
            .await,
        1
    );
    // The same value again changes nothing and logs nothing.
    let before = f.db.activity_count().await;
    let (status, _) = f
        .call(
            "PUT",
            "/api/ss/testmode",
            Some(&f.everything),
            Some(json!({"global": true})),
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(f.db.activity_count().await, before);
    // A per agent change names the agent.
    f.call(
        "PUT",
        "/api/ss/testmode/agents/designer",
        Some(&f.everything),
        Some(json!({"on": true})),
    )
    .await;
    let line = f.db.last_activity().await;
    assert_eq!(line.action, "testmode.changed");
    assert_eq!(
        line.details,
        json!({"scope": "designer", "from": false, "to": true})
    );
}

/// The `from` of each `testmode.changed` or `clock.changed` line, in order, with its `to`.
async fn change_chain(f: &Fixture, action: &str, key: &str) -> Vec<(Value, Value)> {
    let rows: Vec<Value> =
        sqlx::query_scalar("SELECT detail FROM audit_log WHERE action = $1 ORDER BY seq")
            .bind(action)
            .fetch_all(&f.db.owner)
            .await
            .expect("lines");
    rows.into_iter()
        .filter(|d| key.is_empty() || d["scope"] == key)
        .map(|d| (d["from"].clone(), d["to"].clone()))
        .collect()
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_changes_at_once_log_the_value_they_replaced() {
    let f = Fixture::new().await;
    for round in 0..6 {
        // Alternating values from four callers at once.
        let calls = (0..4).map(|i| {
            let on = (round + i) % 2 == 0;
            f.call(
                "PUT",
                "/api/ss/testmode",
                Some(&f.everything),
                Some(json!({"global": on})),
            )
        });
        for (status, body) in futures::future::join_all(calls).await {
            assert_eq!(status, 200, "{body}");
        }
    }
    let chain = change_chain(&f, "testmode.changed", "global").await;
    assert!(!chain.is_empty());
    let mut expected_from = json!(false);
    for (from, to) in &chain {
        assert_eq!(
            from, &expected_from,
            "every line names the value it replaced: {chain:?}"
        );
        assert_ne!(from, to, "a line is a real change: {chain:?}");
        expected_from = to.clone();
    }
    let (_, now) = f
        .call("GET", "/api/ss/testmode", Some(&f.everything), None)
        .await;
    assert_eq!(
        now["global"], expected_from,
        "the last line is the value in force"
    );
    // The same value at once: one change, one line.
    let before = chain.len();
    f.call(
        "PUT",
        "/api/ss/testmode",
        Some(&f.everything),
        Some(json!({"global": false})),
    )
    .await;
    let again = futures::future::join_all((0..4).map(|_| {
        f.call(
            "PUT",
            "/api/ss/testmode",
            Some(&f.everything),
            Some(json!({"global": true})),
        )
    }))
    .await;
    assert!(again.iter().all(|(s, _)| *s == 200));
    let after = change_chain(&f, "testmode.changed", "global").await;
    let added = after.len() - before;
    assert!(
        added <= 2,
        "false then true, not one line per caller: {after:?}"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_clock_changes_at_once_log_the_value_they_replaced() {
    let f = Fixture::new().await;
    for round in 0..4 {
        let calls = (0..4).map(|i| {
            let offset = 3_600 * (1 + (round * 4 + i) % 3);
            f.call(
                "PUT",
                "/api/ss/test/clock",
                Some(&f.everything),
                Some(json!({"offsetSeconds": offset})),
            )
        });
        for (status, body) in futures::future::join_all(calls).await {
            assert_eq!(status, 200, "{body}");
        }
    }
    let chain = change_chain(&f, "clock.changed", "").await;
    assert!(!chain.is_empty());
    let mut expected_from = json!(0);
    for (from, to) in &chain {
        assert_eq!(
            from, &expected_from,
            "every line names the value it replaced: {chain:?}"
        );
        assert_ne!(from, to, "a line is a real change: {chain:?}");
        expected_from = to.clone();
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_test_mode_bodies_are_strict() {
    let f = Fixture::new().await;
    for (uri, body) in [
        ("/api/ss/testmode", json!({})),
        ("/api/ss/testmode", json!({"global": "yes"})),
        (
            "/api/ss/testmode",
            json!({"global": true, "agent": "scout"}),
        ),
        ("/api/ss/testmode/agents/scout", json!({"global": true})),
        ("/api/ss/testmode/agents/scout", json!({"on": 1})),
    ] {
        let (status, _) = f
            .call("PUT", uri, Some(&f.everything), Some(body.clone()))
            .await;
        assert_eq!(status, 400, "{uri} {body}");
    }
    let (status, _) = f
        .call(
            "PUT",
            "/api/ss/testmode/agents/ceo",
            Some(&f.everything),
            Some(json!({"on": true})),
        )
        .await;
    assert_eq!(status, 404);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_simulation_line_commits_with_the_work_and_cuts_its_target() {
    let f = Fixture::new().await;
    f.call(
        "PUT",
        "/api/ss/testmode",
        Some(&f.everything),
        Some(json!({"global": true})),
    )
    .await;
    // Rolled back with the caller: no line.
    let mut tx = f.db.app.begin().await.expect("begin");
    let decision = testmode::effect(&mut tx, AgentSlug::Scout, Effect::PaidSearch, "business-1")
        .await
        .expect("effect");
    assert_eq!(decision, Decision::Simulate);
    tx.rollback().await.expect("rollback");
    assert_eq!(f.simulated_lines().await, 0);
    // A long target is cut.
    let long = "x".repeat(500);
    f.effect(AgentSlug::Scout, Effect::PaidSearch, &long).await;
    let line = f.db.last_activity().await;
    assert_eq!(line.details["target"].as_str().map(str::len), Some(200));
}

// ---- the test clock ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn clock_is_logged() {
    let f = Fixture::new().await;
    let before = Utc::now();
    let (status, body) = f
        .call(
            "PUT",
            "/api/ss/test/clock",
            Some(&f.everything),
            Some(json!({"offsetSeconds": 259_200})),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let line = f.db.last_activity().await;
    assert_eq!(line.action, "clock.changed");
    assert_eq!(line.details, json!({"from": 0, "to": 259_200}));
    assert_eq!(line.actor_id.as_deref(), Some(f.admin.to_string().as_str()));
    // The stored value, and the clock the relay reads.
    assert_eq!(
        super::settings::get(&f.db.app, "test.clock_offset_seconds")
            .await
            .expect("get"),
        json!(259_200)
    );
    assert!(within_a_second(f.clock.now(), before + Duration::days(3)));
    // A second change records the previous value, and zero puts the clock back.
    f.call(
        "PUT",
        "/api/ss/test/clock",
        Some(&f.everything),
        Some(json!({"offsetSeconds": 0})),
    )
    .await;
    let line = f.db.last_activity().await;
    assert_eq!(line.details, json!({"from": 259_200, "to": 0}));
    assert!(within_a_second(f.clock.now(), Utc::now()));
    // Reading it.
    let (_, body) = f
        .call("GET", "/api/ss/test/clock", Some(&f.everything), None)
        .await;
    assert_eq!(body["offsetSeconds"], 0);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_clock_routes_are_for_everything_admins_only() {
    let f = Fixture::new().await;
    let business = Uuid::new_v4();
    for device in [&f.run_the_day, &f.see_money] {
        for (method, uri, body) in [
            ("GET", "/api/ss/test/clock".to_owned(), None),
            (
                "PUT",
                "/api/ss/test/clock".to_owned(),
                Some(json!({"offsetSeconds": 60})),
            ),
            ("GET", format!("/api/ss/test/clock/{business}"), None),
            (
                "PUT",
                format!("/api/ss/test/clock/{business}"),
                Some(json!({"advanceSeconds": 60})),
            ),
        ] {
            let (status, out) = f.call(method, &uri, Some(device), body).await;
            assert_eq!(
                (status, out["error"].as_str()),
                (403, Some("not_allowed")),
                "{method} {uri}"
            );
        }
    }
    let (status, _) = f.call("GET", "/api/ss/test/clock", None, None).await;
    assert_eq!(status, 401);
    assert_eq!(f.clock.global_offset(), 0);
    assert_eq!(f.count("SELECT count(*) FROM ss_test_clock").await, 0);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_business_clock_moves_that_business_only() {
    let f = Fixture::new().await;
    let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
    let before = Utc::now();
    let (status, body) = f
        .call(
            "PUT",
            &format!("/api/ss/test/clock/{a}"),
            Some(&f.everything),
            Some(json!({"advanceSeconds": 86_400, "forceDecline": true})),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        (
            body["offsetSeconds"].as_i64(),
            body["forceDecline"].as_bool()
        ),
        (Some(86_400), Some(true))
    );
    assert!(within_a_second(
        f.clock.now_for(a),
        before + Duration::days(1)
    ));
    assert!(
        within_a_second(f.clock.now_for(b), before),
        "another business is not moved"
    );
    assert!(
        within_a_second(f.clock.now(), before),
        "nor is the global clock"
    );
    // Advancing again adds to what is there.
    f.call(
        "PUT",
        &format!("/api/ss/test/clock/{a}"),
        Some(&f.everything),
        Some(json!({"advanceSeconds": 3_600})),
    )
    .await;
    let line = f.db.last_activity().await;
    assert_eq!(line.action, "testclock.advanced");
    assert_eq!(line.target_id, a.to_string());
    assert_eq!(
        line.details,
        json!({"business_id": a, "from": 86_400, "to": 90_000, "forceDecline": true}),
        "force decline stays until it is changed"
    );
    let (_, body) = f
        .call(
            "GET",
            &format!("/api/ss/test/clock/{a}"),
            Some(&f.everything),
            None,
        )
        .await;
    assert_eq!(body["offsetSeconds"], 90_000);
    assert_eq!(body["forceDecline"], true);
    let (_, body) = f
        .call(
            "GET",
            &format!("/api/ss/test/clock/{b}"),
            Some(&f.everything),
            None,
        )
        .await;
    assert_eq!(
        (
            body["offsetSeconds"].as_i64(),
            body["forceDecline"].as_bool()
        ),
        (Some(0), Some(false))
    );
    // The stored row.
    let (offset, force): (i64, bool) = sqlx::query_as(
        "SELECT offset_seconds, force_decline FROM ss_test_clock WHERE business_id = $1",
    )
    .bind(a)
    .fetch_one(&f.db.owner)
    .await
    .expect("row");
    assert_eq!((offset, force), (90_000, true));
    // setTo: the business's clock should read this moment now.
    let target = Utc::now() + Duration::days(30);
    f.call(
        "PUT",
        &format!("/api/ss/test/clock/{a}"),
        Some(&f.everything),
        Some(json!({"setTo": target.to_rfc3339(), "forceDecline": false})),
    )
    .await;
    assert!(within_a_second(f.clock.now_for(a), target));
    assert!(within_a_second(f.clock.now_for(b), Utc::now()));
    // With a global offset set, the business clock still reads the asked moment.
    f.call(
        "PUT",
        "/api/ss/test/clock",
        Some(&f.everything),
        Some(json!({"offsetSeconds": 3_600})),
    )
    .await;
    f.call(
        "PUT",
        &format!("/api/ss/test/clock/{a}"),
        Some(&f.everything),
        Some(json!({"setTo": target.to_rfc3339()})),
    )
    .await;
    assert!(within_a_second(f.clock.now_for(a), target));
    // Only the flag.
    let (status, body) = f
        .call(
            "PUT",
            &format!("/api/ss/test/clock/{b}"),
            Some(&f.everything),
            Some(json!({"forceDecline": true})),
        )
        .await;
    assert_eq!(
        (status, body["offsetSeconds"].as_i64()),
        (200, Some(0)),
        "{body}"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_business_clock_body_is_strict_and_bounded() {
    let f = Fixture::new().await;
    let business = Uuid::new_v4();
    let uri = format!("/api/ss/test/clock/{business}");
    for body in [
        json!({}),
        json!({"advanceSeconds": 1, "setTo": "2027-01-01T00:00:00Z"}),
        json!({"advanceSeconds": "soon"}),
        json!({"setTo": "tomorrow"}),
        json!({"advanceSeconds": 1, "extra": true}),
    ] {
        let (status, _) = f
            .call("PUT", &uri, Some(&f.everything), Some(body.clone()))
            .await;
        assert_eq!(status, 400, "{body}");
    }
    for body in [
        json!({"advanceSeconds": 400_000_000}),
        json!({"advanceSeconds": i64::MAX}),
        json!({"setTo": "2099-01-01T00:00:00Z"}),
    ] {
        let (status, out) = f
            .call("PUT", &uri, Some(&f.everything), Some(body.clone()))
            .await;
        assert_eq!(
            (status, out["error"].as_str()),
            (422, Some("out_of_range")),
            "{body}"
        );
    }
    let (status, _) = f
        .call(
            "PUT",
            "/api/ss/test/clock",
            Some(&f.everything),
            Some(json!({"offsetSeconds": 400_000_000})),
        )
        .await;
    assert_eq!(status, 422);
    let (status, _) = f
        .call(
            "PUT",
            "/api/ss/test/clock",
            Some(&f.everything),
            Some(json!({"offsetSeconds": "a"})),
        )
        .await;
    assert_eq!(status, 400);
    let (status, _) = f
        .call(
            "GET",
            "/api/ss/test/clock/not-a-uuid",
            Some(&f.everything),
            None,
        )
        .await;
    assert_eq!(status, 400);
    assert_eq!(
        f.count("SELECT count(*) FROM ss_test_clock WHERE offset_seconds <> 0")
            .await,
        0
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn another_machines_change_reaches_this_one_on_refresh() {
    let f = Fixture::new().await;
    let business = Uuid::new_v4();
    // Another relay machine changed the stored values.
    sqlx::query("INSERT INTO ss_test_clock (business_id, offset_seconds) VALUES ($1, 7200)")
        .bind(business)
        .execute(&f.db.owner)
        .await
        .expect("row");
    super::settings::set_in_tx(
        &f.db.app,
        "test.clock_offset_seconds",
        json!(600),
        super::activity::Actor::admin(f.admin),
    )
    .await
    .expect("set");
    assert_eq!(f.clock.global_offset(), 0);
    f.clock.refresh(&f.db.app).await.expect("refresh");
    assert_eq!(f.clock.global_offset(), 600);
    let now = Utc::now();
    assert!(within_a_second(f.clock.now(), now + Duration::seconds(600)));
    assert!(within_a_second(
        f.clock.now_for(business),
        now + Duration::seconds(7800)
    ));
    // A row removed elsewhere is gone after the next refresh.
    sqlx::query("DELETE FROM ss_test_clock")
        .execute(&f.db.owner)
        .await
        .expect("delete");
    f.clock.refresh(&f.db.app).await.expect("refresh");
    assert!(within_a_second(
        f.clock.now_for(business),
        now + Duration::seconds(600)
    ));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn prod_has_no_clock_route() {
    // A production-shaped deployment: SS_ENV is prod, so the startup guard issues no witness,
    // there is no test clock, and the clock routes are not mounted.
    let witness = TestClockAllowed::check(Some("prod"), None).expect("no request, no refusal");
    assert!(witness.is_none());
    let f = Fixture::build(false).await;
    let business = Uuid::new_v4();
    for (method, uri, body) in [
        ("GET", "/api/ss/test/clock".to_owned(), None),
        (
            "PUT",
            "/api/ss/test/clock".to_owned(),
            Some(json!({"offsetSeconds": 259_200})),
        ),
        ("GET", format!("/api/ss/test/clock/{business}"), None),
        (
            "PUT",
            format!("/api/ss/test/clock/{business}"),
            Some(json!({"advanceSeconds": 60})),
        ),
    ] {
        // 404 for the admin who would be allowed on dev, not 403.
        let (status, _) = f.call(method, &uri, Some(&f.everything), body).await;
        assert_eq!(status, 404, "{method} {uri}");
    }
    assert_eq!(f.count("SELECT count(*) FROM ss_test_clock").await, 0);
    // Test mode itself is not a test-only route: it exists everywhere.
    let (status, _) = f
        .call("GET", "/api/ss/testmode", Some(&f.everything), None)
        .await;
    assert_eq!(status, 200);
}

/// The mount gate by itself. Here the handlers WOULD serve (the state holds a test clock) and the
/// admin is allowed, so only the mount condition decides: outside dev and canary the four clock
/// routes answer 404 through the real router, and on dev and canary the same state serves them.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_clock_routes_are_mounted_on_dev_and_canary_only() {
    let business = Uuid::new_v4();
    for env in [SsEnv::Prod, SsEnv::Unset] {
        let f = Fixture::build_in(true, env).await;
        for (method, uri, body) in [
            ("GET", "/api/ss/test/clock".to_owned(), None),
            (
                "PUT",
                "/api/ss/test/clock".to_owned(),
                Some(json!({"offsetSeconds": 259_200})),
            ),
            ("GET", format!("/api/ss/test/clock/{business}"), None),
            (
                "PUT",
                format!("/api/ss/test/clock/{business}"),
                Some(json!({"advanceSeconds": 60})),
            ),
        ] {
            let (status, _) = f.call(method, &uri, Some(&f.everything), body).await;
            assert_eq!(status, 404, "{env:?} {method} {uri}");
        }
        assert_eq!(
            f.clock.global_offset(),
            0,
            "{env:?}: the clock did not move"
        );
        assert_eq!(f.count("SELECT count(*) FROM ss_test_clock").await, 0);
    }
    for env in [SsEnv::Dev, SsEnv::Canary] {
        let f = Fixture::build_in(true, env).await;
        let (status, _) = f
            .call("GET", "/api/ss/test/clock", Some(&f.everything), None)
            .await;
        assert_eq!(status, 200, "{env:?}");
        let (status, _) = f
            .call(
                "PUT",
                &format!("/api/ss/test/clock/{business}"),
                Some(&f.everything),
                Some(json!({"advanceSeconds": 60})),
            )
            .await;
        assert_eq!(status, 200, "{env:?}");
    }
}

/// The relay refuses to start with the test clock asked for outside dev and canary.
#[test]
fn the_relay_refuses_the_test_clock_on_prod_at_start() {
    for env in ["prod", "", "staging"] {
        let lookup = |key: &str| match key {
            "SS_ENV" => Some(env.to_owned()),
            "SS_TEST_CLOCK" => Some("1".to_owned()),
            _ => None,
        };
        let err = crate::config::ss_test_clock_from_lookup(lookup)
            .expect_err("the test clock is refused");
        assert!(
            err.to_string().contains("SS_TEST_CLOCK is not allowed"),
            "{err}"
        );
    }
    for env in ["dev", "canary"] {
        let lookup = |key: &str| match key {
            "SS_ENV" => Some(env.to_owned()),
            "SS_TEST_CLOCK" => Some("1".to_owned()),
            _ => None,
        };
        assert!(crate::config::ss_test_clock_from_lookup(lookup)
            .expect("allowed")
            .is_some());
    }
}
