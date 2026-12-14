//! Postgres and Redis backed proofs for the entrepreneur WhatsApp code sign-in and portal sessions
//! (`auth.rs`). Every test builds the real router (`team_router`) over a fresh database, the
//! real Redis, the recording fake notices port and a movable clock, so a refusal comes from the
//! code under test and not from the test.
//!
//! Test names start with `team_auth_` so `cargo nextest run -p buzz-relay -E 'test(/team_auth/)'`
//! runs them all. Each test names the guard it depends on; removing that guard fails it.
//!
//! Run locally with `BUZZ_TEST_DATABASE_URL` and `BUZZ_TEST_REDIS_URL` set and `--run-ignored all`.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::{HeaderMap, Method};
use axum::routing::{get, post};
use axum::{Json, Router};
use buzz_core::ss::clock::Clock;
use buzz_core::ss::roles::Role;
use buzz_core::ss_entrepreneurs::lifecycle::Status;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

use super::auth::{
    self, normalize_cell, CurrentEntrepreneur, Issued, TeamAuth, TeamError, TeamLimits,
    ALERT_CAPPED, ALERT_SURGE, CAPPED_CODE, CAPPED_MESSAGE, UNLOCK_ACTION,
};
use super::ports::{Fakes, NoticesCall, NoticesPort, PortError, PortResult, Ports};
use super::EntrepreneurState;
use crate::ss::permission::CurrentAdmin;
use crate::ss::session::Delivery;
use crate::ss::test_support::TestDb;

const TEAM_HOST: &str = "team.example.test";
const TEAM_ORIGIN: &str = "https://team.example.test";
/// Thabo M., the board's 555 number.
const THABO: &str = "+27735550118";

fn redis_url() -> String {
    std::env::var("BUZZ_TEST_REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_owned())
}

/// A clock a test moves by hand.
struct TestClock(Mutex<DateTime<Utc>>);

impl TestClock {
    fn advance(&self, by: Duration) {
        let mut now = self.0.lock().expect("clock");
        *now += by;
    }

    fn set(&self, at: DateTime<Utc>) {
        *self.0.lock().expect("clock") = at;
    }
}

impl Clock for TestClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().expect("clock")
    }
}

/// What a request got back.
struct Answer {
    status: u16,
    headers: HeaderMap,
    body: Value,
}

impl Answer {
    fn error(&self) -> &str {
        self.body["error"].as_str().unwrap_or_default()
    }

    /// The token in the `Set-Cookie` header, when there is one.
    fn cookie_token(&self) -> Option<String> {
        let line = self.headers.get("set-cookie")?.to_str().ok()?;
        let value = line.strip_prefix("ss_team=")?.split(';').next()?;
        (!value.is_empty()).then(|| value.to_owned())
    }
}

/// `/api/ss/team/calls`: a route that needs a working status, the way a later task's route will.
async fn calls_probe(me: CurrentEntrepreneur) -> Result<Json<Value>, TeamError> {
    me.require_status(&[Status::Trial, Status::Active])?;
    Ok(Json(json!({"calls": []})))
}

/// A mutating route behind the extractor.
async fn calls_post_probe(me: CurrentEntrepreneur) -> Json<Value> {
    Json(json!({"id": me.id}))
}

struct Harness {
    db: TestDb,
    router: Router,
    team: Arc<TeamAuth>,
    fakes: Fakes,
    clock: Arc<TestClock>,
    redis: deadpool_redis::Pool,
    ip: String,
}

impl Harness {
    async fn new() -> Self {
        Self::with_ports(None).await
    }

    /// `notices` replaces the notices port of the fakes (to make a delivery fail).
    async fn with_ports(notices: Option<Arc<dyn NoticesPort>>) -> Self {
        Self::build(notices, TeamLimits::default(), Delivery::Inline).await
    }

    /// Other caps than the rulings' (a test that needs many codes, or a low surge line).
    async fn with_limits(limits: TeamLimits) -> Self {
        Self::build(None, limits, Delivery::Inline).await
    }

    async fn build(
        notices: Option<Arc<dyn NoticesPort>>,
        limits: TeamLimits,
        delivery: Delivery,
    ) -> Self {
        let db = TestDb::new().await;
        let redis = deadpool_redis::Config::from_url(redis_url())
            .create_pool(Some(deadpool_redis::Runtime::Tokio1))
            .expect("redis pool");
        // A random key per test: every Redis key is derived from it, so no test sees another's.
        let hash_key = rand::random::<[u8; 32]>();
        let team = Arc::new(
            TeamAuth::new(redis.clone(), hash_key, TEAM_HOST, false)
                .with_delivery(delivery)
                .with_limits(limits),
        );
        let (mut ports, fakes) = Ports::fakes();
        if let Some(notices) = notices {
            ports.notices = notices;
        }
        let clock = Arc::new(TestClock(Mutex::new(Utc::now())));
        let state = EntrepreneurState::new(db.app.clone(), ports, clock.clone());
        // The same mounting as production (`team_router`), plus two probe routes behind the
        // extractor.
        let router = auth::with_team(
            Router::<EntrepreneurState>::new()
                .merge(auth::routes())
                .route(
                    "/api/ss/team/calls",
                    get(calls_probe).post(calls_post_probe),
                )
                .route("/api/ss/team/other", post(calls_post_probe)),
            team.clone(),
        )
        .with_state(state);
        let ip = format!(
            "10.{}.{}.{}",
            rand::random::<u8>(),
            rand::random::<u8>(),
            rand::random::<u8>()
        );
        Self {
            db,
            router,
            team,
            fakes,
            clock,
            redis,
            ip,
        }
    }

    /// Send a request with the team site's `Origin` and this test's address.
    async fn send(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        token: Option<&str>,
    ) -> Answer {
        self.send_with(method, uri, body, token, Some(TEAM_ORIGIN), &self.ip)
            .await
    }

    async fn send_with(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        token: Option<&str>,
        origin: Option<&str>,
        ip: &str,
    ) -> Answer {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header("fly-client-ip", ip);
        if let Some(origin) = origin {
            request = request.header("origin", origin);
        }
        if let Some(token) = token {
            request = request.header("cookie", format!("other=1; ss_team={token}; theme=light"));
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
            .oneshot(request.body(body).expect("request"))
            .await
            .expect("the router answers");
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
        Answer {
            status,
            headers,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    /// A POST as a signed-in admin of `role` (the relay's admin layer puts the admin in the request;
    /// the test does the same), with no body.
    async fn post_as_admin(&self, uri: &str, role: Option<Role>) -> Answer {
        let mut request = Request::builder()
            .method(Method::POST)
            .uri(uri)
            .header("fly-client-ip", &self.ip);
        if let Some(role) = role {
            request = request.extension(CurrentAdmin {
                id: self.db.owner_admin,
                role,
                device_pubkey: "0".repeat(64),
            });
        }
        let response = self
            .router
            .clone()
            .oneshot(request.body(Body::empty()).expect("request"))
            .await
            .expect("the router answers");
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
        Answer {
            status,
            headers,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    async fn post(&self, uri: &str, body: Value) -> Answer {
        self.send(Method::POST, uri, Some(body), None).await
    }

    async fn get_as(&self, uri: &str, token: &str) -> Answer {
        self.send(Method::GET, uri, None, Some(token)).await
    }

    async fn person(&self, name: &str, cell: &str, status: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO ss_entrepreneurs (name, cell, status) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(name)
        .bind(cell)
        .bind(status)
        .fetch_one(&self.db.owner)
        .await
        .expect("insert the entrepreneur")
    }

    /// The code the fake notices port holds for `cell` (the newest), if any.
    fn code_for(&self, cell: &str) -> Option<String> {
        self.fakes
            .notices
            .calls
            .calls()
            .into_iter()
            .rev()
            .find_map(|call| match call {
                NoticesCall::Code { cell: c, code, .. } if c == cell => Some(code),
                _ => None,
            })
    }

    fn codes_sent(&self) -> usize {
        self.fakes
            .notices
            .calls
            .calls()
            .iter()
            .filter(|call| matches!(call, NoticesCall::Code { .. }))
            .count()
    }

    /// Let the next code for `cell` through: the 30 second gap is real time, so a test clears it.
    async fn clear_gap(&self, cell: &str) {
        let mut conn = self.redis.get().await.expect("redis");
        let _: i64 = redis::cmd("DEL")
            .arg(self.team.gap_key_for(cell))
            .query_async(&mut *conn)
            .await
            .expect("del");
    }

    /// Let the next code for `cell` through the hourly count too (the 24 hour caps stay).
    async fn clear_hour(&self, cell: &str) {
        let mut conn = self.redis.get().await.expect("redis");
        let _: i64 = redis::cmd("DEL")
            .arg(&self.team.keys_for(cell)[3])
            .query_async(&mut *conn)
            .await
            .expect("del");
    }

    /// Ask for a code from address number `n`, past the gap and the hourly limits of the number
    /// (the 24 hour caps and the address limit are what a test then meets).
    async fn ask(&self, cell: &str, n: usize) -> Answer {
        self.clear_gap(cell).await;
        self.clear_hour(cell).await;
        self.send_with(
            Method::POST,
            "/api/ss/team/auth/code",
            Some(json!({"cell": cell})),
            None,
            Some(TEAM_ORIGIN),
            &format!("10.4.{}.{}", n / 200, n % 200),
        )
        .await
    }

    /// The open alerts of `kind`: `(target, detail)`.
    async fn alerts(&self, kind: &str) -> Vec<(String, Value)> {
        sqlx::query_as(
            "SELECT target, detail FROM ss_alerts WHERE kind = $1 AND cleared_at IS NULL",
        )
        .bind(kind)
        .fetch_all(&self.db.owner)
        .await
        .expect("alerts")
    }

    /// Ask for a code and sign in with it: the answer of `/auth/verify`.
    async fn sign_in(&self, cell: &str) -> Answer {
        self.clear_gap(cell).await;
        let asked = self
            .post("/api/ss/team/auth/code", json!({"cell": cell}))
            .await;
        assert_eq!(asked.status, 202, "{:?}", asked.body);
        let code = self.code_for(cell).expect("a code was sent");
        self.post(
            "/api/ss/team/auth/verify",
            json!({"cell": cell, "code": code}),
        )
        .await
    }
}

impl Harness {
    /// Sign in with a code made straight in Redis and a fresh address `n`, past the hourly limits
    /// (for tests that need many sessions, not the limits).
    async fn sign_in_direct(&self, cell: &str, n: usize) -> Answer {
        // Sessions are ordered by the clock they were made with, so each is a second apart.
        self.clock.advance(Duration::seconds(1));
        let code = self.team_issue(cell).await;
        self.send_with(
            Method::POST,
            "/api/ss/team/auth/verify",
            Some(json!({"cell": cell, "code": code})),
            None,
            Some(TEAM_ORIGIN),
            &format!("10.6.6.{n}"),
        )
        .await
    }
}

// ---- the code -------------------------------------------------------------------------------

/// Guard: only a person on file (who has not left) is sent a code, and both get the same answer.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_known_number_gets_a_code_unknown_does_not() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    h.person("Sipho N.", "+27735550199", "left").await;

    let known = h
        .post("/api/ss/team/auth/code", json!({"cell": "073 555 0118"}))
        .await;
    let stranger = h
        .post("/api/ss/team/auth/code", json!({"cell": "+27735550177"}))
        .await;
    let left = h
        .post("/api/ss/team/auth/code", json!({"cell": "+27735550199"}))
        .await;
    let junk = h
        .post("/api/ss/team/auth/code", json!({"cell": "not a number"}))
        .await;

    assert_eq!(known.status, 202);
    assert_eq!(stranger.status, 202);
    assert_eq!(left.status, 202);
    assert_eq!(junk.status, 202);
    // The answers are the same, byte for byte, so they tell nothing about who is on file.
    assert_eq!(known.body, stranger.body);
    assert_eq!(known.body, left.body);
    assert_eq!(known.body, junk.body);

    let code = h.code_for(THABO).expect("the known number has a code");
    assert_eq!(code.len(), 6);
    assert!(code.bytes().all(|b| b.is_ascii_digit()), "{code}");
    assert_eq!(h.codes_sent(), 1, "one code, to the one person on file");
    assert!(h.code_for("+27735550177").is_none());
    assert!(h.code_for("+27735550199").is_none());
    // It was sent in their language.
    assert!(matches!(
        h.fakes.notices.calls.calls()[0],
        NoticesCall::Code { ref language, .. } if language == "en"
    ));
}

/// Guards: the try counter ends a code on the fifth wrong try, a right code is spent once, the 30
/// second gap and both hourly limits.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_code_is_single_use_and_wrong_tries_end_it() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let url = "/api/ss/team/auth/verify";

    h.post("/api/ss/team/auth/code", json!({"cell": THABO}))
        .await;
    let code = h.code_for(THABO).expect("code");
    let wrong = if code == "000000" { "000001" } else { "000000" };
    for _ in 0..5 {
        let answer = h.post(url, json!({"cell": THABO, "code": wrong})).await;
        assert_eq!(answer.status, 401);
        assert_eq!(answer.error(), "wrong_code");
    }
    // Five wrong tries killed it: the right code no longer works.
    let right_too_late = h.post(url, json!({"cell": THABO, "code": code})).await;
    assert_eq!(right_too_late.status, 401);
    assert_eq!(right_too_late.error(), "wrong_code");
    assert!(right_too_late.cookie_token().is_none());

    // A resend within 30 seconds is refused, and says how long.
    let too_soon = h
        .post("/api/ss/team/auth/code", json!({"cell": THABO}))
        .await;
    assert_eq!(too_soon.status, 429);
    assert_eq!(too_soon.body["retryAfterSeconds"], 30);
    assert_eq!(too_soon.error(), "too_soon");
    assert_eq!(h.codes_sent(), 1, "the refused resend sent nothing");

    // Four wrong tries, then the right one still works: and only once.
    h.clear_gap(THABO).await;
    h.post("/api/ss/team/auth/code", json!({"cell": THABO}))
        .await;
    let code = h.code_for(THABO).expect("second code");
    let wrong = if code == "000000" { "000001" } else { "000000" };
    for _ in 0..4 {
        h.post(url, json!({"cell": THABO, "code": wrong})).await;
    }
    let ok = h.post(url, json!({"cell": THABO, "code": code})).await;
    assert_eq!(ok.status, 200, "{:?}", ok.body);
    let again = h.post(url, json!({"cell": THABO, "code": code})).await;
    assert_eq!(again.status, 401, "a code is spent by its first use");
}

/// Guard: the per number hourly limit (five codes, the sixth is refused), counted for every
/// number alike.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_sixth_code_in_an_hour_for_a_number_is_refused() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    for n in 0..5 {
        h.clear_gap(THABO).await;
        // A different address each time, so only the number's own limit can refuse.
        let answer = h
            .send_with(
                Method::POST,
                "/api/ss/team/auth/code",
                Some(json!({"cell": THABO})),
                None,
                Some(TEAM_ORIGIN),
                &format!("10.9.9.{n}"),
            )
            .await;
        assert_eq!(answer.status, 202, "code {n}: {:?}", answer.body);
    }
    h.clear_gap(THABO).await;
    let sixth = h
        .send_with(
            Method::POST,
            "/api/ss/team/auth/code",
            Some(json!({"cell": THABO})),
            None,
            Some(TEAM_ORIGIN),
            "10.9.9.200",
        )
        .await;
    assert_eq!(sixth.status, 429);
    assert_eq!(sixth.error(), "too_many_codes");
    assert!(sixth.body["retryAfterSeconds"].as_u64().unwrap_or(0) > 0);
    assert_eq!(h.codes_sent(), 5);

    // A stranger's number counts the same, so the refusal does not give them away.
    for n in 0..5 {
        h.clear_gap("+27735550177").await;
        let answer = h
            .send_with(
                Method::POST,
                "/api/ss/team/auth/code",
                Some(json!({"cell": "+27735550177"})),
                None,
                Some(TEAM_ORIGIN),
                &format!("10.8.8.{n}"),
            )
            .await;
        assert_eq!(answer.status, 202);
    }
    h.clear_gap("+27735550177").await;
    let stranger = h
        .send_with(
            Method::POST,
            "/api/ss/team/auth/code",
            Some(json!({"cell": "+27735550177"})),
            None,
            Some(TEAM_ORIGIN),
            "10.8.8.200",
        )
        .await;
    assert_eq!(stranger.status, 429);
    assert!(stranger.body["retryAfterSeconds"].is_u64());
}

/// Guard: the per address hourly limit, whatever the numbers asked for.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_sixth_code_in_an_hour_from_an_address_is_refused() {
    let h = Harness::new().await;
    for n in 0..5 {
        let cell = format!("+2773555010{n}");
        h.person("Person", &cell, "active").await;
        let answer = h
            .post("/api/ss/team/auth/code", json!({"cell": cell}))
            .await;
        assert_eq!(answer.status, 202, "request {n}");
    }
    let sixth = h
        .post("/api/ss/team/auth/code", json!({"cell": "+27735550109"}))
        .await;
    assert_eq!(sixth.status, 429);
    assert_eq!(sixth.error(), "too_many_codes");
    assert_eq!(h.codes_sent(), 5);
}

/// Guard: a code that could not be delivered is left as it is (like the decoy code of a number
/// nobody holds) and the 30 second gap stays, so a failed send is no sign that a number is on
/// file; the error text never carries the code.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_undelivered_code_stays_like_a_decoy_and_is_never_logged() {
    #[derive(Debug)]
    struct Echo(Mutex<Vec<String>>);
    #[async_trait::async_trait]
    impl NoticesPort for Echo {
        async fn send_code(&self, _cell: &str, code: &str, _language: &str) -> PortResult<()> {
            self.0.lock().expect("lock").push(code.to_owned());
            Err(PortError::Failed(format!("provider refused code {code}")))
        }
        async fn notify_entrepreneur(&self, _: Uuid, _: &str, _: &[String]) -> PortResult<()> {
            Ok(())
        }
        async fn send_invite(&self, _: &str, _: &str, _: &str) -> PortResult<()> {
            Ok(())
        }
    }
    let echo = Arc::new(Echo(Mutex::new(Vec::new())));
    let h = Harness::with_ports(Some(echo.clone())).await;
    h.person("Thabo M.", THABO, "active").await;

    let logs = capture_logs();
    let first = h
        .post("/api/ss/team/auth/code", json!({"cell": THABO}))
        .await;
    assert_eq!(first.status, 202);
    // The gap stays, as it does for a number nobody holds: a second request at once is refused.
    let second = h
        .post("/api/ss/team/auth/code", json!({"cell": THABO}))
        .await;
    assert_eq!(second.status, 429, "{:?}", second.body);
    assert_eq!(second.error(), "too_soon");
    let stranger = h
        .post("/api/ss/team/auth/code", json!({"cell": "+27735550177"}))
        .await;
    assert_eq!(stranger.status, 202);
    let stranger_again = h
        .post("/api/ss/team/auth/code", json!({"cell": "+27735550177"}))
        .await;
    assert_eq!(stranger_again.status, second.status);
    assert_eq!(stranger_again.body, second.body);
    // After the gap the person asks again.
    h.clear_gap(THABO).await;
    let third = h
        .post("/api/ss/team/auth/code", json!({"cell": THABO}))
        .await;
    assert_eq!(third.status, 202, "{:?}", third.body);

    let codes = echo.0.lock().expect("lock").clone();
    assert_eq!(codes.len(), 2);
    let text = logs.text();
    assert!(
        text.contains("not delivered"),
        "the failure is logged: {text}"
    );
    for code in codes {
        assert!(!text.contains(&code), "a code reached the log: {text}");
    }
    // The undelivered code is still held, as a stranger's decoy code is: the newest one works.
    let used = h
        .post(
            "/api/ss/team/auth/verify",
            json!({"cell": THABO, "code": echo.0.lock().expect("lock")[1]}),
        )
        .await;
    assert_eq!(used.status, 200, "{:?}", used.body);
}

/// Guard (finding 5): a number on file whose send fails behaves exactly like a number nobody
/// holds, step for step: the same status and body for each of 4 code requests and the wrong tries
/// (15 counted, then the 16th), both capped at the same step. Nothing is released, so the wrong
/// tries keep counting toward the 24 hour cap.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_a_failed_send_leaves_a_known_number_like_a_stranger() {
    #[derive(Debug, Default)]
    struct Down(Mutex<Vec<String>>);
    #[async_trait::async_trait]
    impl NoticesPort for Down {
        async fn send_code(&self, _cell: &str, code: &str, _language: &str) -> PortResult<()> {
            self.0.lock().expect("lock").push(code.to_owned());
            Err(PortError::Failed("provider down".to_owned()))
        }
        async fn notify_entrepreneur(&self, _: Uuid, _: &str, _: &[String]) -> PortResult<()> {
            Ok(())
        }
        async fn send_invite(&self, _: &str, _: &str, _: &str) -> PortResult<()> {
            Ok(())
        }
    }
    let down = Arc::new(Down::default());
    let h = Harness::with_ports(Some(down.clone())).await;
    h.person("Thabo M.", THABO, "active").await;
    let stranger = "+27735550177";
    let mut traces: Vec<Vec<(u16, Value)>> = Vec::new();
    for (i, cell) in [THABO, stranger].into_iter().enumerate() {
        let mut trace = Vec::new();
        for n in 0..3 {
            let asked = h.ask(cell, i * 10 + n).await;
            trace.push((asked.status, asked.body));
            // 111111 is wrong unless it is the code that was (not) delivered (one in a million).
            let guess = match down.0.lock().expect("lock").last().map(String::as_str) {
                Some("111111") if cell == THABO => "222222",
                _ => "111111",
            };
            for _ in 0..5 {
                let tried = h.verify_from_afar(cell, guess).await;
                trace.push((tried.status, tried.body));
            }
        }
        let fourth = h.ask(cell, i * 10 + 5).await;
        trace.push((fourth.status, fourth.body));
        let sixteenth = h.verify_from_afar(cell, "111111").await;
        trace.push((sixteenth.status, sixteenth.body));
        traces.push(trace);
    }
    assert_eq!(traces[0].len(), 3 * 6 + 2);
    assert_eq!(traces[0], traces[1], "a failed send told the numbers apart");
    let (fourth_status, fourth_body) = &traces[0][3 * 6];
    assert_eq!(*fourth_status, 429, "{fourth_body:?}");
    assert_eq!(fourth_body["error"], CAPPED_CODE);
    assert_eq!(traces[0][3 * 6 + 1].0, 429);
    // All three sends to the number on file failed.
    assert_eq!(down.0.lock().expect("lock").len(), 3);
}

// ---- the session ----------------------------------------------------------------------------

/// Guards: the cookie flags, and only the token's hash is stored.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_session_cookie_flags_and_hash_only() {
    let h = Harness::new().await;
    let id = h.person("Thabo M.", THABO, "trial").await;
    let answer = h.sign_in(THABO).await;
    assert_eq!(answer.status, 200, "{:?}", answer.body);
    assert_eq!(answer.body["status"], "trial");
    assert_eq!(answer.body["nextStep"], "active");
    assert_eq!(answer.headers["cache-control"], "no-store");

    let line = answer.headers["set-cookie"]
        .to_str()
        .expect("cookie")
        .to_owned();
    for flag in [
        "HttpOnly",
        "Secure",
        "SameSite=Lax",
        "Path=/",
        "Max-Age=2592000",
    ] {
        assert!(line.contains(flag), "{flag} missing from {line}");
    }
    let token = answer.cookie_token().expect("a token");
    assert_eq!(token.len(), 43);

    // The table holds the SHA-256 of the token, and nowhere the token itself.
    let rows: Vec<(Uuid, Vec<u8>, DateTime<Utc>)> =
        sqlx::query_as("SELECT entrepreneur_id, token_hash, expires_at FROM ss_team_sessions")
            .fetch_all(&h.db.owner)
            .await
            .expect("sessions");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, id);
    assert_eq!(rows[0].1, Sha256::digest(token.as_bytes()).to_vec());
    let dump: String =
        sqlx::query_scalar("SELECT string_agg(t::text, ' ') FROM ss_team_sessions t")
            .fetch_one(&h.db.owner)
            .await
            .expect("dump");
    assert!(!dump.contains(&token), "the token is stored in clear");
    let expires = rows[0].2;
    let expected = h.clock.now() + Duration::days(30);
    assert!(
        (expires - expected).num_seconds().abs() < 5,
        "{expires} vs {expected}"
    );
    // The code proved the number.
    let confirmed: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT cell_confirmed_at FROM ss_entrepreneurs WHERE id = $1")
            .bind(id)
            .fetch_one(&h.db.owner)
            .await
            .expect("confirmed");
    assert!(confirmed.is_some());

    // And the cookie works.
    let me = h.get_as("/api/ss/team/me", &token).await;
    assert_eq!(me.status, 200);
    assert_eq!(me.body["name"], "Thabo M.");
    assert_eq!(me.body["id"], id.to_string());
    assert_eq!(me.headers["cache-control"], "no-store");
}

/// Guards: `require_status`, the `declined` step, and a person who left.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_status_gates() {
    let h = Harness::new().await;
    h.person("Nandi P.", "+27735550101", "applied").await;
    h.person("Zanele D.", "+27735550102", "declined").await;
    h.person("Thabo M.", THABO, "trial").await;
    let left = h.person("Sipho N.", "+27735550104", "active").await;

    let applied_in = h.sign_in("+27735550101").await;
    assert_eq!(applied_in.body["status"], "applied");
    assert_eq!(applied_in.body["nextStep"], "sent");
    let applied_token = applied_in.cookie_token().expect("token");
    let calls = h.get_as("/api/ss/team/calls", &applied_token).await;
    assert_eq!(calls.status, 403);
    assert_eq!(calls.error(), "not_yet");
    assert_eq!(calls.body["status"], "applied");
    // They can still see who they are.
    assert_eq!(
        h.get_as("/api/ss/team/me", &applied_token).await.status,
        200
    );

    let declined_in = h.sign_in("+27735550102").await;
    assert_eq!(declined_in.status, 200);
    assert_eq!(declined_in.body["nextStep"], "declined");
    let declined_token = declined_in.cookie_token().expect("token");
    assert_eq!(
        h.get_as("/api/ss/team/calls", &declined_token).await.status,
        403
    );
    let me = h.get_as("/api/ss/team/me", &declined_token).await;
    assert_eq!(me.body["nextStep"], "declined");

    let trial_in = h.sign_in(THABO).await;
    let trial_token = trial_in.cookie_token().expect("token");
    assert_eq!(
        h.get_as("/api/ss/team/calls", &trial_token).await.status,
        200
    );

    // Active, then they leave: the session they hold stops working at once.
    let left_in = h.sign_in("+27735550104").await;
    let left_token = left_in.cookie_token().expect("token");
    assert_eq!(h.get_as("/api/ss/team/me", &left_token).await.status, 200);
    sqlx::query("UPDATE ss_entrepreneurs SET status = 'left' WHERE id = $1")
        .bind(left)
        .execute(&h.db.owner)
        .await
        .expect("leave");
    let gone = h.get_as("/api/ss/team/me", &left_token).await;
    assert_eq!(gone.status, 401);
    assert_eq!(gone.error(), "not_signed_in");
    assert_eq!(
        h.get_as("/api/ss/team/calls", &left_token).await.status,
        401
    );
    // And they cannot sign in again: no code goes out, and a code cannot be had.
    let before = h.codes_sent();
    h.clear_gap("+27735550104").await;
    assert_eq!(
        h.post("/api/ss/team/auth/code", json!({"cell": "+27735550104"}))
            .await
            .status,
        202
    );
    assert_eq!(h.codes_sent(), before);

    // No cookie, a made up token, an unknown token: all 401.
    assert_eq!(
        h.send(Method::GET, "/api/ss/team/me", None, None)
            .await
            .status,
        401
    );
    let made_up = URL_SAFE_43;
    assert_eq!(h.get_as("/api/ss/team/me", made_up).await.status, 401);
    assert_eq!(h.get_as("/api/ss/team/me", "short").await.status, 401);
}

const URL_SAFE_43: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

/// Guard: a status that needs a signature moves to `agreement`, and signing moves it on.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_next_step_follows_the_agreement() {
    let h = Harness::new().await;
    let id = h.person("Nandi P.", THABO, "approved").await;
    sqlx::query("INSERT INTO ss_agreement_versions (version, lines) VALUES (1, '[]'::jsonb)")
        .execute(&h.db.owner)
        .await
        .expect("version 1");
    let answer = h.sign_in(THABO).await;
    assert_eq!(answer.body["nextStep"], "agreement");
    let token = answer.cookie_token().expect("token");
    let me = h.get_as("/api/ss/team/me", &token).await;
    assert_eq!(me.body["nextStep"], "agreement");
    assert_eq!(me.body["needsSignature"], true);

    sqlx::query(
        "INSERT INTO ss_agreement_signatures (entrepreneur_id, version, evidence) \
         VALUES ($1, 1, '{}'::jsonb)",
    )
    .bind(id)
    .execute(&h.db.owner)
    .await
    .expect("sign");
    assert_eq!(
        h.get_as("/api/ss/team/me", &token).await.body["nextStep"],
        "training"
    );

    // A new version asks again.
    sqlx::query("INSERT INTO ss_agreement_versions (version, lines) VALUES (2, '[]'::jsonb)")
        .execute(&h.db.owner)
        .await
        .expect("version 2");
    assert_eq!(
        h.get_as("/api/ss/team/me", &token).await.body["nextStep"],
        "agreement"
    );
}

/// Guard: the `Origin` check on every mutation, through the extractor and on the sign-in routes.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_origin_check() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let signed_in = h.sign_in(THABO).await;
    let token = signed_in.cookie_token().expect("token");

    for origin in [
        None,
        Some("https://evil.example"),
        Some("http://team.example.test"),
        Some("null"),
    ] {
        // Ask for a code, check a code, sign out: all refused before anything is read.
        for uri in [
            "/api/ss/team/auth/code",
            "/api/ss/team/auth/verify",
            "/api/ss/team/auth/signout",
        ] {
            let answer = h
                .send_with(
                    Method::POST,
                    uri,
                    Some(json!({"cell": THABO, "code": "123456"})),
                    Some(&token),
                    origin,
                    &h.ip,
                )
                .await;
            assert_eq!(answer.status, 403, "{uri} with {origin:?}");
            assert_eq!(answer.error(), "bad_origin");
        }
        // Mutations behind the extractor, from a signed-in browser on another site.
        for (method, uri, body) in [
            (Method::PATCH, "/api/ss/team/me", json!({"language": "fr"})),
            (
                Method::POST,
                "/api/ss/team/tips/seen",
                json!({"tip": "calls"}),
            ),
            (Method::POST, "/api/ss/team/calls", json!({})),
            (Method::POST, "/api/ss/team/other", json!({})),
        ] {
            let answer = h
                .send_with(method, uri, Some(body), Some(&token), origin, &h.ip)
                .await;
            assert_eq!(answer.status, 403, "{uri} with {origin:?}");
            assert_eq!(answer.error(), "bad_origin");
        }
        // A read does not need an Origin.
        let read = h
            .send_with(
                Method::GET,
                "/api/ss/team/me",
                None,
                Some(&token),
                origin,
                &h.ip,
            )
            .await;
        assert_eq!(read.status, 200);
    }
    // Nothing changed behind the refusals, and the right Origin works.
    let language: String = sqlx::query_scalar("SELECT language FROM ss_entrepreneurs")
        .fetch_one(&h.db.owner)
        .await
        .expect("language");
    assert_eq!(language, "en");
    let ok = h
        .send(
            Method::POST,
            "/api/ss/team/other",
            Some(json!({})),
            Some(&token),
        )
        .await;
    assert_eq!(ok.status, 200);
}

/// Guard: signing out ends every session of the person, on every device, and clears the cookie.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_signout_kills_the_session_everywhere() {
    let h = Harness::new().await;
    let id = h.person("Thabo M.", THABO, "active").await;
    h.person("Nomsa B.", "+27735550105", "active").await;
    let phone = h.sign_in(THABO).await.cookie_token().expect("token");
    let laptop = h.sign_in(THABO).await.cookie_token().expect("token");
    let other = h
        .sign_in("+27735550105")
        .await
        .cookie_token()
        .expect("token");
    assert_ne!(phone, laptop);
    for token in [&phone, &laptop, &other] {
        assert_eq!(h.get_as("/api/ss/team/me", token).await.status, 200);
    }

    let out = h
        .send(
            Method::POST,
            "/api/ss/team/auth/signout",
            None,
            Some(&phone),
        )
        .await;
    assert_eq!(out.status, 204);
    let cookie = out.headers["set-cookie"].to_str().expect("cookie");
    assert!(
        cookie.starts_with("ss_team=;") && cookie.contains("Max-Age=0"),
        "{cookie}"
    );

    for token in [&phone, &laptop] {
        let answer = h.get_as("/api/ss/team/me", token).await;
        assert_eq!(answer.status, 401, "a session survived the sign out");
    }
    // Someone else's session is not touched.
    assert_eq!(h.get_as("/api/ss/team/me", &other).await.status, 200);
    let live: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ss_team_sessions WHERE entrepreneur_id = $1 AND revoked_at IS NULL",
    )
    .bind(id)
    .fetch_one(&h.db.owner)
    .await
    .expect("count");
    assert_eq!(live, 0);

    // Signing out with no session is a quiet 204 that still clears the cookie.
    let again = h
        .send(
            Method::POST,
            "/api/ss/team/auth/signout",
            None,
            Some(&phone),
        )
        .await;
    assert_eq!(again.status, 204);
    assert!(again.headers.get("set-cookie").is_some());
}

/// Guards: expiry reads the clock; an idle session slides and `/me` sends the cookie again for the
/// time that is left; and a session never outlives its absolute lifetime, however active.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_session_slides_but_never_past_its_absolute_end() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let token = h.sign_in(THABO).await.cookie_token().expect("token");
    let created: DateTime<Utc> = sqlx::query_scalar("SELECT created_at FROM ss_team_sessions")
        .fetch_one(&h.db.owner)
        .await
        .expect("created");
    assert!(
        (created - h.clock.now()).num_seconds().abs() < 2,
        "created_at comes from the clock"
    );
    let absolute_end = created + Duration::days(30);

    // A request within the hour does not write.
    h.clock.advance(Duration::minutes(30));
    let quiet = h.get_as("/api/ss/team/me", &token).await;
    assert_eq!(quiet.status, 200);
    assert!(quiet.headers.get("set-cookie").is_none());

    // Day 10: the request slides the session, but not past the absolute end; the cookie is sent
    // again for the 20 days that are left, not for 30.
    h.clock.advance(Duration::days(10));
    let slid = h.get_as("/api/ss/team/me", &token).await;
    assert_eq!(slid.status, 200);
    let line = slid.headers["set-cookie"].to_str().expect("c").to_owned();
    assert!(line.contains(&token), "{line}");
    let max_age: i64 = line
        .split("Max-Age=")
        .nth(1)
        .and_then(|rest| rest.split(';').next())
        .and_then(|n| n.trim().parse().ok())
        .expect("a Max-Age");
    let left = (absolute_end - h.clock.now()).num_seconds();
    assert!(
        (max_age - left).abs() < 5,
        "Max-Age {max_age} vs {left} seconds left"
    );
    let expires: DateTime<Utc> = sqlx::query_scalar("SELECT expires_at FROM ss_team_sessions")
        .fetch_one(&h.db.owner)
        .await
        .expect("expires");
    assert!(
        (expires - absolute_end).num_seconds().abs() < 2,
        "expires_at {expires} was moved past the absolute end {absolute_end}"
    );

    // Day 29: still in, with a day left on the cookie.
    h.clock.advance(Duration::days(19));
    let late = h.get_as("/api/ss/team/me", &token).await;
    assert_eq!(late.status, 200);
    assert!(late.headers["set-cookie"]
        .to_str()
        .expect("c")
        .contains("Max-Age=8"));

    // Day 31: out, although it was used two days ago. Activity does not extend it ...
    h.clock.advance(Duration::days(2));
    assert_eq!(h.get_as("/api/ss/team/me", &token).await.status, 401);
    // ... and a row whose expires_at was pushed on by hand is still out: the lookup reads
    // created_at too.
    sqlx::query("UPDATE ss_team_sessions SET expires_at = now() + interval '90 days'")
        .execute(&h.db.owner)
        .await
        .expect("push");
    assert_eq!(h.get_as("/api/ss/team/me", &token).await.status, 401);
}

/// Guard: an idle session ends at 30 days of silence, as before.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_idle_session_expires_with_the_clock() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let token = h.sign_in(THABO).await.cookie_token().expect("token");
    h.clock.advance(Duration::days(29));
    assert_eq!(h.get_as("/api/ss/team/me", &token).await.status, 200);
    h.clock.advance(Duration::days(2));
    assert_eq!(h.get_as("/api/ss/team/me", &token).await.status, 401);
}

/// Guard: at most ten live sessions per person; the eleventh ends the oldest.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_a_person_keeps_at_most_ten_live_sessions() {
    // Eleven codes for one number is past the daily cap of the rulings, so raise it here.
    let h = Harness::with_limits(TeamLimits {
        codes_per_number_window: 100,
        ..TeamLimits::default()
    })
    .await;
    h.person("Thabo M.", THABO, "active").await;
    let mut tokens = Vec::new();
    for n in 0..11 {
        tokens.push(
            h.sign_in_direct(THABO, n)
                .await
                .cookie_token()
                .expect("token"),
        );
    }
    assert_eq!(h.get_as("/api/ss/team/me", &tokens[0]).await.status, 401);
    for token in &tokens[1..] {
        assert_eq!(h.get_as("/api/ss/team/me", token).await.status, 200);
    }
}

/// Guard: `PATCH /me` and `POST /tips/seen` change only what they are asked to.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_me_updates_language_notices_and_tips() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let token = h.sign_in(THABO).await.cookie_token().expect("token");

    let me = h.get_as("/api/ss/team/me", &token).await;
    assert_eq!(me.body["language"], "en");
    assert_eq!(me.body["notifyWhatsapp"], true);
    assert_eq!(me.body["tipsSeen"], json!([]));

    let patch = |body: Value| h.send(Method::PATCH, "/api/ss/team/me", Some(body), Some(&token));
    let both = patch(json!({"language": "fr", "notifyWhatsapp": false})).await;
    assert_eq!(both.status, 200);
    assert_eq!(both.body["language"], "fr");
    assert_eq!(both.body["notifyWhatsapp"], false);
    // One field leaves the other alone.
    let one = patch(json!({"notifyWhatsapp": true})).await;
    assert_eq!(one.body["language"], "fr");
    assert_eq!(one.body["notifyWhatsapp"], true);
    for bad in [
        json!({}),
        json!({"language": "de"}),
        json!({"name": "Other"}),
        json!({"language": 3}),
    ] {
        assert_eq!(patch(bad.clone()).await.status, 400, "{bad}");
    }

    let tip = |tip: &str| {
        h.send(
            Method::POST,
            "/api/ss/team/tips/seen",
            Some(json!({"tip": tip})),
            Some(&token),
        )
    };
    assert_eq!(
        tip("call-list").await.body["tipsSeen"],
        json!(["call-list"])
    );
    assert_eq!(
        tip("call-list").await.body["tipsSeen"],
        json!(["call-list"])
    );
    assert_eq!(
        tip("earnings.first").await.body["tipsSeen"],
        json!(["call-list", "earnings.first"])
    );
    assert_eq!(tip("").await.status, 400);
    assert_eq!(tip("has space").await.status, 400);
    assert_eq!(tip(&"x".repeat(65)).await.status, 400);
}

// ---- the caps across codes (Ruling R141) ----------------------------------------------------

/// Redis `ZADD` of `n` entries scored now into `key` (fills a window as if `n` events just happened).
async fn fill_window(h: &Harness, key: &str, n: usize, age_micros: i64) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_micros() as i64;
    let mut conn = h.redis.get().await.expect("redis");
    for i in 0..n {
        let _: i64 = redis::cmd("ZADD")
            .arg(key)
            .arg(now - age_micros)
            .arg(format!("seed-{i}"))
            .query_async(&mut *conn)
            .await
            .expect("zadd");
    }
}

/// Guard: 15 wrong tries across codes in 24 hours end the number's tries and its new codes. Three
/// codes burn five wrong tries each; a fourth code is refused honestly (`team_sign_in_capped`,
/// nothing sent), so is a 16th wrong try, and ONE alert names the number by a keyed tag.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_after_fifteen_wrong_tries_there_is_no_new_code_and_no_sixteenth_try() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let url = "/api/ss/team/auth/verify";
    let mut wrong = "000000";
    for n in 0..3 {
        let asked = h.ask(THABO, n).await;
        assert_eq!(asked.status, 202);
        let code = h.code_for(THABO).expect("a code");
        wrong = if code == "000000" { "000001" } else { "000000" };
        for _ in 0..5 {
            let answer = h.post(url, json!({"cell": THABO, "code": wrong})).await;
            assert_eq!(answer.status, 401);
        }
    }
    assert_eq!(h.codes_sent(), 3);
    assert!(h.alerts(ALERT_CAPPED).await.is_empty());

    let logs = capture_logs();
    // The fourth code: refused, and told why.
    let fourth = h.ask(THABO, 3).await;
    assert_eq!(fourth.status, 429, "{:?}", fourth.body);
    assert_eq!(fourth.error(), CAPPED_CODE);
    assert_eq!(fourth.body["message"], CAPPED_MESSAGE);
    assert_eq!(h.codes_sent(), 3, "no fourth code was sent");
    // The 16th wrong try is refused the same way, and checks nothing.
    let sixteenth = h.post(url, json!({"cell": THABO, "code": wrong})).await;
    assert_eq!(sixteenth.status, 429);
    assert_eq!(sixteenth.error(), CAPPED_CODE);
    // Asking again changes nothing, and is logged and raised once only.
    let again = h.ask(THABO, 4).await;
    assert_eq!(again.status, 429);
    assert_eq!(h.codes_sent(), 3);
    let alerts = h.alerts(ALERT_CAPPED).await;
    assert_eq!(alerts.len(), 1, "one alert for the window: {alerts:?}");
    let day = (h.clock.now() + Duration::hours(2)).format("%Y-%m-%d");
    assert_eq!(alerts[0].0, format!("{}:{day}", h.team.cell_tag(THABO)));
    assert_eq!(alerts[0].1["cap"], "wrong_tries");
    assert!(
        !alerts[0].0.contains("7355501"),
        "the alert names the number"
    );
    assert!(!alerts[0].1.to_string().contains("7355501"));
    let text = logs.text();
    assert_eq!(
        text.matches("hit its cap").count(),
        1,
        "logged once per window: {text}"
    );
    assert!(
        !text.contains("7355501"),
        "the number is in the log: {text}"
    );
}

/// Guard: a live code cannot be used once the number is over its wrong tries of the window (the
/// check stops before it looks at the code), and the wrong-try window is what ends it.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_wrong_try_cap_blocks_a_live_code() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let url = "/api/ss/team/auth/verify";
    h.ask(THABO, 0).await;
    let code = h.code_for(THABO).expect("a code");
    // 14 wrong tries already in the window: one more is allowed, then none.
    fill_window(&h, &h.team.wrong_window_key_for(THABO), 14, 1_000).await;
    let wrong = if code == "000000" { "000001" } else { "000000" };
    assert_eq!(
        h.post(url, json!({"cell": THABO, "code": wrong}))
            .await
            .status,
        401
    );
    // The 15th wrong try is in: the right code is refused, and no session is made.
    let right = h.post(url, json!({"cell": THABO, "code": code})).await;
    assert_eq!(right.status, 429, "{:?}", right.body);
    assert_eq!(right.error(), CAPPED_CODE);
    assert!(right.cookie_token().is_none());
    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_team_sessions")
        .fetch_one(&h.db.owner)
        .await
        .expect("count");
    assert_eq!(sessions, 0);
    assert_eq!(h.alerts(ALERT_CAPPED).await.len(), 1);
}

/// Guards: the 11th code for a number in 24 hours is not sent (an honest refusal, one alert and
/// one log line for a number on file), and a number nobody holds gets the identical refusal and
/// writes no alert.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_eleventh_code_in_a_day_is_not_sent() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let stranger = "+27735550177";
    for n in 0..10 {
        assert_eq!(h.ask(THABO, n).await.status, 202);
        assert_eq!(h.ask(stranger, 20 + n).await.status, 202);
    }
    assert_eq!(h.codes_sent(), 10);
    let logs = capture_logs();
    let eleventh = h.ask(THABO, 40).await;
    assert_eq!(eleventh.status, 429);
    assert_eq!(eleventh.error(), CAPPED_CODE);
    assert_eq!(h.codes_sent(), 10, "the 11th code was not sent");
    // The stranger is capped the same way, with the same answer.
    let stranger_eleventh = h.ask(stranger, 41).await;
    assert_eq!(stranger_eleventh.status, eleventh.status);
    assert_eq!(stranger_eleventh.body, eleventh.body);
    // Once more: still one alert, for the number on file, still one log line.
    h.ask(THABO, 42).await;
    h.ask(stranger, 43).await;
    let alerts = h.alerts(ALERT_CAPPED).await;
    assert_eq!(alerts.len(), 1, "one, for the number on file: {alerts:?}");
    assert!(alerts[0].0.starts_with(&h.team.cell_tag(THABO)));
    assert_eq!(alerts[0].1["cap"], "codes");
    assert_eq!(logs.text().matches("hit its cap").count(), 1);
    assert!(!logs.text().contains("7355501"));
    // The code the number holds is still the 10th, and still works.
    let code = h.code_for(THABO).expect("the tenth code");
    let ok = h
        .post(
            "/api/ss/team/auth/verify",
            json!({"cell": THABO, "code": code}),
        )
        .await;
    assert_eq!(ok.status, 200, "{:?}", ok.body);
}

/// Guard: the window is rolling. Ten codes older than 24 hours do not count.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_codes_older_than_the_window_do_not_count() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let day_and_an_hour = (25 * 3600) * 1_000_000;
    fill_window(&h, &h.team.keys_for(THABO)[4], 10, day_and_an_hour).await;
    assert_eq!(h.ask(THABO, 0).await.status, 202);
    assert_eq!(h.codes_sent(), 1, "a code was sent: the old ones aged out");
    assert!(h.alerts(ALERT_CAPPED).await.is_empty());
}

/// Guards: a global count of codes sent in an hour raises ONE surge alert once the count is at the
/// line, never blocks a send, and still raises it if the write that would have raised it failed.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_send_surge_raises_one_alert_and_never_blocks() {
    let h = Harness::with_limits(TeamLimits {
        sends_per_hour_surge: 3,
        ..TeamLimits::default()
    })
    .await;
    for n in 0..6 {
        let cell = format!("+2773555020{n}");
        h.person("Person", &cell, "active").await;
        assert_eq!(h.ask(&cell, n).await.status, 202, "request {n}");
        let alerts = h.alerts(ALERT_SURGE).await;
        // The third send reaches the line of 3.
        assert_eq!(
            alerts.len(),
            usize::from(n >= 2),
            "after send {n}: {alerts:?}"
        );
    }
    assert_eq!(h.codes_sent(), 6, "sending was never blocked");
    let alerts = h.alerts(ALERT_SURGE).await;
    assert_eq!(alerts[0].1["line"], 3);
}

#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_surge_alert_survives_a_failed_write() {
    let h = Harness::with_limits(TeamLimits {
        sends_per_hour_surge: 3,
        ..TeamLimits::default()
    })
    .await;
    // The table is gone for the sends that reach the line: their alert write fails.
    sqlx::query("ALTER TABLE ss_alerts RENAME TO ss_alerts_gone")
        .execute(&h.db.owner)
        .await
        .expect("rename");
    for n in 0..5 {
        let cell = format!("+2773555021{n}");
        h.person("Person", &cell, "active").await;
        assert_eq!(h.ask(&cell, n).await.status, 202, "request {n}");
    }
    sqlx::query("ALTER TABLE ss_alerts_gone RENAME TO ss_alerts")
        .execute(&h.db.owner)
        .await
        .expect("rename back");
    assert!(h.alerts(ALERT_SURGE).await.is_empty());
    // The next send still raises it, because the failed writes did not use up the hour's flag.
    for n in 5..8 {
        let cell = format!("+2773555021{n}");
        h.person("Person", &cell, "active").await;
        assert_eq!(h.ask(&cell, n).await.status, 202, "request {n}");
    }
    assert_eq!(h.alerts(ALERT_SURGE).await.len(), 1);
    assert_eq!(h.codes_sent(), 8);
}

/// Guard: a number nobody holds does the same Redis work as one on file (a code is made and kept
/// under the same keys), and nothing is sent.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_unknown_number_costs_the_same_redis_work() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let stranger = "+27735550177";
    assert_eq!(h.ask(THABO, 0).await.status, 202);
    assert_eq!(h.ask(stranger, 1).await.status, 202);
    assert_eq!(h.codes_sent(), 1);
    let mut conn = h.redis.get().await.expect("redis");
    for cell in [THABO, stranger] {
        // code, tries, gap, hour, codes of the window (the wrong tries window waits for a wrong try).
        for key in h.team.keys_for(cell).iter().take(5) {
            let exists: i64 = redis::cmd("EXISTS")
                .arg(key)
                .query_async(&mut *conn)
                .await
                .expect("exists");
            assert_eq!(exists, 1, "{cell}: {key} was not written");
        }
    }
}

/// Guard: Redis holds neither a code nor a number nor an address in clear, in keys or in values.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_redis_holds_no_code_and_no_number_in_clear() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let asked = h
        .post("/api/ss/team/auth/code", json!({"cell": THABO}))
        .await;
    assert_eq!(asked.status, 202);
    let code = h.code_for(THABO).expect("a code");
    let wrong = if code == "000000" { "000001" } else { "000000" };
    h.post(
        "/api/ss/team/auth/verify",
        json!({"cell": THABO, "code": wrong}),
    )
    .await;
    let mut conn = h.redis.get().await.expect("redis");
    let keys: Vec<String> = redis::cmd("KEYS")
        .arg("ss:team:*")
        .query_async(&mut *conn)
        .await
        .expect("keys");
    assert!(keys.len() >= 6, "{keys:?}");
    let digits = &THABO[1..];
    for key in &keys {
        assert!(!key.contains(digits), "a key holds the number: {key}");
        assert!(!key.contains("0735550118"), "a key holds the number: {key}");
    }
    for key in h.team.keys_for(THABO) {
        let kind: String = redis::cmd("TYPE")
            .arg(&key)
            .query_async(&mut *conn)
            .await
            .expect("type");
        let value = match kind.as_str() {
            "string" => redis::cmd("GET")
                .arg(&key)
                .query_async::<Option<String>>(&mut *conn)
                .await
                .expect("get")
                .unwrap_or_default(),
            "zset" => redis::cmd("ZRANGE")
                .arg(&key)
                .arg(0)
                .arg(-1)
                .arg("WITHSCORES")
                .query_async::<Vec<String>>(&mut *conn)
                .await
                .expect("zrange")
                .join(" "),
            _ => String::new(),
        };
        assert!(!value.contains(digits), "{key} holds the number: {value}");
        assert!(!value.contains(&code), "{key} holds the code: {value}");
    }
    // The stored code is a keyed hash of it (64 hex digits), not the code.
    let stored: String = redis::cmd("GET")
        .arg(&h.team.keys_for(THABO)[0])
        .query_async(&mut *conn)
        .await
        .expect("code");
    assert_eq!(stored.len(), 64);
    assert_eq!(stored, h.team.code_hash(THABO, &code));
    // No key names the address either.
    for key in &keys {
        assert!(!key.contains(&h.ip), "a key holds the address: {key}");
    }
}

/// Guard: in production mode (`Delivery::Background`) the answer does not wait for the send, the
/// code still arrives, and a failed send leaves the code and the gap as they are.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_background_delivery_answers_first_and_still_delivers() {
    #[derive(Debug, Default)]
    struct Slow {
        sent: Mutex<Vec<String>>,
        fail: std::sync::atomic::AtomicBool,
        failed: std::sync::atomic::AtomicUsize,
    }
    #[async_trait::async_trait]
    impl NoticesPort for Slow {
        async fn send_code(&self, _cell: &str, code: &str, _language: &str) -> PortResult<()> {
            tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
            if self.fail.load(std::sync::atomic::Ordering::SeqCst) {
                self.failed
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                return Err(PortError::Failed("down".to_owned()));
            }
            self.sent.lock().expect("lock").push(code.to_owned());
            Ok(())
        }
        async fn notify_entrepreneur(&self, _: Uuid, _: &str, _: &[String]) -> PortResult<()> {
            Ok(())
        }
        async fn send_invite(&self, _: &str, _: &str, _: &str) -> PortResult<()> {
            Ok(())
        }
    }
    let slow = Arc::new(Slow::default());
    let h = Harness::build(
        Some(slow.clone()),
        TeamLimits::default(),
        Delivery::Background,
    )
    .await;
    h.person("Thabo M.", THABO, "active").await;

    let started = Instant::now();
    let answer = h
        .post("/api/ss/team/auth/code", json!({"cell": THABO}))
        .await;
    assert_eq!(answer.status, 202);
    // Ruling R142: the wall clock is checked only on a quiet machine. Whatever the machine, the
    // answer came before the send (which takes 1.5 s) finished: nothing was sent yet.
    if strict_speed() {
        assert!(
            started.elapsed() < std::time::Duration::from_millis(300),
            "the answer waited for the send: {:?}",
            started.elapsed()
        );
    }
    assert!(
        slow.sent.lock().expect("lock").is_empty(),
        "sent before the answer"
    );
    for _ in 0..60 {
        if !slow.sent.lock().expect("lock").is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let code = slow
        .sent
        .lock()
        .expect("lock")
        .first()
        .cloned()
        .expect("the code arrived");
    let ok = h
        .post(
            "/api/ss/team/auth/verify",
            json!({"cell": THABO, "code": code}),
        )
        .await;
    assert_eq!(ok.status, 200, "{:?}", ok.body);

    // A failing send changes nothing, in the background too: the code and the gap stay.
    slow.fail.store(true, std::sync::atomic::Ordering::SeqCst);
    h.clear_gap(THABO).await;
    assert_eq!(
        h.post("/api/ss/team/auth/code", json!({"cell": THABO}))
            .await
            .status,
        202
    );
    for _ in 0..60 {
        if slow.failed.load(std::sync::atomic::Ordering::SeqCst) > 0 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(slow.failed.load(std::sync::atomic::Ordering::SeqCst), 1);
    // Give anything the failure might have done a moment to happen.
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let mut conn = h.redis.get().await.expect("redis");
    let keys = h.team.keys_for(THABO);
    for (name, key) in [("code", &keys[0]), ("gap", &keys[2])] {
        let held: i64 = redis::cmd("EXISTS")
            .arg(key)
            .query_async(&mut *conn)
            .await
            .expect("exists");
        assert_eq!(held, 1, "the failed send removed the {name}");
    }
}

/// Guard: the answer to a sign-in is worked out before the session is committed. When the
/// agreement lookup fails, the sign-in is refused and no session is left behind.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_sign_in_commits_no_session_when_its_answer_cannot_be_made() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "trial").await;
    sqlx::query("ALTER TABLE ss_agreement_versions RENAME TO ss_agreement_versions_gone")
        .execute(&h.db.owner)
        .await
        .expect("rename");
    let answer = h.sign_in(THABO).await;
    assert_eq!(answer.status, 503, "{:?}", answer.body);
    assert!(answer.cookie_token().is_none());
    let sessions: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_team_sessions")
        .fetch_one(&h.db.owner)
        .await
        .expect("count");
    assert_eq!(sessions, 0, "a session was committed without its answer");
}

/// Guard: the address limit counts codes that were issued, not requests the gap refused. One
/// number asked for twenty times in a row costs the address one code.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_address_limit_counts_issued_codes_only() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    assert_eq!(
        h.post("/api/ss/team/auth/code", json!({"cell": THABO}))
            .await
            .status,
        202
    );
    for _ in 0..20 {
        let refused = h
            .post("/api/ss/team/auth/code", json!({"cell": THABO}))
            .await;
        assert_eq!(refused.error(), "too_soon");
    }
    // Four more numbers from the same address still get a code: the refused requests cost nothing.
    for n in 0..4 {
        let cell = format!("+2773555030{n}");
        h.person("Person", &cell, "active").await;
        let answer = h
            .post("/api/ss/team/auth/code", json!({"cell": cell}))
            .await;
        assert_eq!(answer.status, 202, "number {n}: {:?}", answer.body);
    }
    assert_eq!(h.codes_sent(), 5);
    let sixth = h
        .post("/api/ss/team/auth/code", json!({"cell": "+27735550399"}))
        .await;
    assert_eq!(sixth.status, 429);
}

// ---- the capped refusal and the unlock (Ruling R158) ----------------------------------------

impl Harness {
    /// `/auth/verify` from a random address of its own, so the per address limit is not what a
    /// test meets.
    async fn verify_from_afar(&self, cell: &str, code: &str) -> Answer {
        let ip = format!("10.5.{}.{}", rand::random::<u8>(), rand::random::<u8>());
        self.send_with(
            Method::POST,
            "/api/ss/team/auth/verify",
            Some(json!({"cell": cell, "code": code})),
            None,
            Some(TEAM_ORIGIN),
            &ip,
        )
        .await
    }
}

/// Guard: a capped number is told so honestly by `/auth/code` and `/auth/verify`, and a number
/// nobody holds gets the very same answers and leaves no alert row.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_capped_answers_are_the_same_for_a_stranger() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let stranger = "+27735550177";
    let mut answers = Vec::new();
    for (i, cell) in [THABO, stranger].into_iter().enumerate() {
        for n in 0..3 {
            assert_eq!(h.ask(cell, i * 10 + n).await.status, 202);
            // 111111 is wrong unless it is the code (one in a million).
            let guess = match h.code_for(cell).as_deref() {
                Some("111111") => "222222",
                _ => "111111",
            };
            for _ in 0..5 {
                h.verify_from_afar(cell, guess).await;
            }
        }
        let code = h.ask(cell, i * 10 + 5).await;
        let verify = h.verify_from_afar(cell, "111111").await;
        answers.push((code, verify));
    }
    for (code, verify) in &answers {
        assert_eq!(code.status, 429, "{:?}", code.body);
        assert_eq!(code.error(), CAPPED_CODE);
        assert_eq!(code.body["message"], CAPPED_MESSAGE);
        assert_eq!(verify.status, 429, "{:?}", verify.body);
        assert_eq!(verify.error(), CAPPED_CODE);
    }
    assert_eq!(answers[0].0.body, answers[1].0.body);
    assert_eq!(answers[0].1.body, answers[1].1.body);
    // Only the number on file left an alert row.
    let alerts = h.alerts(ALERT_CAPPED).await;
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert!(alerts[0].0.starts_with(&h.team.cell_tag(THABO)));
    let all: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_alerts")
        .fetch_one(&h.db.owner)
        .await
        .expect("count");
    assert_eq!(all, 1);
}

/// Guard: a thousand numbers nobody holds, each capped, write no alert row (Ruling R159).
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_a_thousand_capped_strangers_write_no_alert_rows() {
    let h = Harness::new().await;
    for n in 0..1000 {
        let cell = format!("+2779{:07}", n);
        // The number has all its 24 hour codes already, so the next request is capped.
        fill_window(&h, &h.team.keys_for(&cell)[4], 10, 1_000).await;
        let answer = h.ask(&cell, n).await;
        assert_eq!(answer.status, 429, "number {n}: {:?}", answer.body);
    }
    let all: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_alerts")
        .fetch_one(&h.db.owner)
        .await
        .expect("count");
    assert_eq!(all, 0, "unknown numbers wrote alert rows");
    // And no once-per-window flag either: a stranger costs Redis no per-number note.
    let mut exists = redis::cmd("EXISTS");
    for n in 0..1000 {
        exists.arg(&h.team.keys_for(&format!("+2779{:07}", n))[6]);
    }
    let notes: i64 = exists
        .query_async(&mut *h.redis.get().await.expect("redis"))
        .await
        .expect("exists");
    assert_eq!(notes, 0);
}

/// Guard: one number on file, capped twice in a window, has one alert.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_a_capped_number_on_file_writes_one_alert_per_window() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    fill_window(&h, &h.team.keys_for(THABO)[4], 10, 1_000).await;
    assert_eq!(h.ask(THABO, 0).await.status, 429);
    assert_eq!(h.ask(THABO, 1).await.status, 429);
    assert_eq!(h.alerts(ALERT_CAPPED).await.len(), 1);
    let all: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_alerts")
        .fetch_one(&h.db.owner)
        .await
        .expect("count");
    assert_eq!(all, 1);
}

/// Guard: the clearing job ends a capped alert once its window has passed and a surge alert once
/// its hour is over, and leaves the open ones alone.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_ended_alerts_are_cleared() {
    let h = Harness::with_limits(TeamLimits {
        sends_per_hour_surge: 1,
        ..TeamLimits::default()
    })
    .await;
    h.person("Thabo M.", THABO, "active").await;
    fill_window(&h, &h.team.keys_for(THABO)[4], 10, 1_000).await;
    assert_eq!(h.ask(THABO, 0).await.status, 429);
    h.person("Nandi P.", "+27735550102", "active").await;
    assert_eq!(h.ask("+27735550102", 1).await.status, 202);
    assert_eq!(h.alerts(ALERT_CAPPED).await.len(), 1);
    assert_eq!(h.alerts(ALERT_SURGE).await.len(), 1);

    let job = auth::jobs().into_iter().next().expect("the clearing job");
    assert_eq!(job.name, "team_sign_in_alerts_clear");
    let state = EntrepreneurState::new(h.db.app.clone(), Ports::fakes().0, h.clock.clone());
    // Nothing has ended yet.
    job.run(&state).await.expect("job");
    assert_eq!(h.alerts(ALERT_CAPPED).await.len(), 1, "cleared too early");
    // A day and an hour later: both are over.
    h.clock.advance(Duration::hours(25));
    job.run(&state).await.expect("job");
    assert!(h.alerts(ALERT_CAPPED).await.is_empty());
    assert!(h.alerts(ALERT_SURGE).await.is_empty());
    let history: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_alerts WHERE cleared_at IS NOT NULL")
            .fetch_one(&h.db.owner)
            .await
            .expect("count");
    assert_eq!(history, 2, "cleared, not deleted");
}

/// Guards (one time source): the alert stamps come from the injected clock, the capped alert's
/// day is the Johannesburg day, and the clearing job compares against the same clock, so a clock
/// moved far from the database's own time neither mis-clears nor strands an alert.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_alerts_use_the_injected_clock_and_the_johannesburg_day() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    // 23:30 UTC on 10 December is already 11 December in Johannesburg, and 400 days from now.
    let at = chrono::TimeZone::with_ymd_and_hms(&Utc, 2028, 1, 10, 23, 30, 0)
        .single()
        .expect("time");
    h.clock.set(at);
    // Redis counts its windows by its own time, not the clock's.
    fill_window(&h, &h.team.keys_for(THABO)[4], 10, 1_000).await;
    assert_eq!(h.ask(THABO, 0).await.status, 429);
    let alerts = h.alerts(ALERT_CAPPED).await;
    assert_eq!(alerts.len(), 1, "{alerts:?}");
    assert_eq!(
        alerts[0].0,
        format!("{}:2028-01-11", h.team.cell_tag(THABO)),
        "the target is not the Johannesburg day"
    );
    let stamped: DateTime<Utc> =
        sqlx::query_scalar("SELECT created_at FROM ss_alerts WHERE kind = $1")
            .bind(ALERT_CAPPED)
            .fetch_one(&h.db.owner)
            .await
            .expect("created_at");
    assert_eq!(
        stamped.timestamp_millis(),
        at.timestamp_millis(),
        "created_at is not the clock's time"
    );

    let job = auth::jobs().into_iter().next().expect("the clearing job");
    let state = EntrepreneurState::new(h.db.app.clone(), Ports::fakes().0, h.clock.clone());
    job.run(&state).await.expect("job");
    assert_eq!(h.alerts(ALERT_CAPPED).await.len(), 1, "cleared too early");
    h.clock.advance(Duration::hours(25));
    job.run(&state).await.expect("job");
    assert!(h.alerts(ALERT_CAPPED).await.is_empty(), "never cleared");
    let cleared: DateTime<Utc> =
        sqlx::query_scalar("SELECT cleared_at FROM ss_alerts WHERE kind = $1")
            .bind(ALERT_CAPPED)
            .fetch_one(&h.db.owner)
            .await
            .expect("cleared_at");
    assert_eq!(cleared.timestamp_millis(), h.clock.now().timestamp_millis());
}

/// Guard (configured window): the clearing job clears a capped alert after the window the
/// deployment configured (an hour here), not a hard-coded 24 hours.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_the_clear_job_uses_the_configured_window() {
    let h = Harness::with_limits(TeamLimits {
        window_secs: 3600,
        ..TeamLimits::default()
    })
    .await;
    h.person("Thabo M.", THABO, "active").await;
    fill_window(&h, &h.team.keys_for(THABO)[4], 10, 1_000).await;
    assert_eq!(h.ask(THABO, 0).await.status, 429);
    assert_eq!(h.alerts(ALERT_CAPPED).await.len(), 1);
    let job = auth::jobs().into_iter().next().expect("the clearing job");
    let state = EntrepreneurState::new(h.db.app.clone(), Ports::fakes().0, h.clock.clone());
    h.clock.advance(Duration::minutes(30));
    job.run(&state).await.expect("job");
    assert_eq!(h.alerts(ALERT_CAPPED).await.len(), 1, "cleared too early");
    h.clock.advance(Duration::minutes(31));
    job.run(&state).await.expect("job");
    assert!(
        h.alerts(ALERT_CAPPED).await.is_empty(),
        "the configured window was not used"
    );
}

const UNLOCK: &str = "/api/ss/entrepreneurs/people";

/// Guards: an admin who may approve entrepreneurs unlocks a capped number: the owner can ask for
/// a code and use it again, the open alert is cleared, and one activity line names the person by
/// id, never by number.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_unlock_lets_a_capped_owner_back_in() {
    let h = Harness::new().await;
    let id = h.person("Thabo M.", THABO, "active").await;
    fill_window(&h, &h.team.keys_for(THABO)[4], 10, 1_000).await;
    let capped = h.ask(THABO, 0).await;
    assert_eq!(capped.status, 429);
    assert_eq!(h.alerts(ALERT_CAPPED).await.len(), 1);

    let url = format!("{UNLOCK}/{id}/unlock-sign-in");
    let done = h.post_as_admin(&url, Some(Role::RunTheDay)).await;
    assert_eq!(done.status, 200, "{:?}", done.body);
    assert_eq!(done.body["unlocked"], true);
    assert_eq!(done.headers["cache-control"], "no-store");
    assert!(
        h.alerts(ALERT_CAPPED).await.is_empty(),
        "the alert stays open"
    );

    // The owner asks for a code and signs in with it.
    let signed_in = h.sign_in(THABO).await;
    assert_eq!(signed_in.status, 200, "{:?}", signed_in.body);

    // One activity line, with the person's id and no number.
    let lines: Vec<(String, Option<String>, String, String, String)> = sqlx::query_as(
        "SELECT action, actor_id, target_kind, target_id, detail::text FROM audit_log \
         WHERE action = $1",
    )
    .bind(UNLOCK_ACTION)
    .fetch_all(&h.db.owner)
    .await
    .expect("lines");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(
        lines[0].1.as_deref(),
        Some(h.db.owner_admin.to_string().as_str())
    );
    assert_eq!(lines[0].2, "entrepreneur");
    assert_eq!(lines[0].3, id.to_string());
    assert!(!lines[0].4.contains("7355501"), "{}", lines[0].4);
    assert!(!format!("{lines:?}").contains("7355501"));
}

/// Guard (unlock order): the database part commits first. When it cannot (the activity table is
/// gone for the moment), nothing is unlocked: the route says so, the alert stays open and the
/// number is still capped. A repeat once the table is back unlocks it.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_unlock_changes_nothing_when_its_record_cannot_be_committed() {
    let h = Harness::new().await;
    let id = h.person("Thabo M.", THABO, "active").await;
    fill_window(&h, &h.team.keys_for(THABO)[4], 10, 1_000).await;
    assert_eq!(h.ask(THABO, 0).await.status, 429);
    let url = format!("{UNLOCK}/{id}/unlock-sign-in");

    sqlx::query("ALTER TABLE audit_log RENAME TO audit_log_gone")
        .execute(&h.db.owner)
        .await
        .expect("rename");
    let failed = h.post_as_admin(&url, Some(Role::RunTheDay)).await;
    sqlx::query("ALTER TABLE audit_log_gone RENAME TO audit_log")
        .execute(&h.db.owner)
        .await
        .expect("rename back");
    assert_eq!(failed.status, 503, "{:?}", failed.body);
    assert_eq!(
        h.alerts(ALERT_CAPPED).await.len(),
        1,
        "the alert was cleared"
    );
    let still = h.ask(THABO, 1).await;
    assert_eq!(still.status, 429, "unlocked without its record");
    assert_eq!(still.error(), CAPPED_CODE);

    let done = h.post_as_admin(&url, Some(Role::RunTheDay)).await;
    assert_eq!(done.status, 200, "{:?}", done.body);
    assert!(h.alerts(ALERT_CAPPED).await.is_empty());
    assert_eq!(h.ask(THABO, 2).await.status, 202);
}

/// Guard: a wrong-try cap is lifted the same way.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_unlock_lifts_the_wrong_try_cap() {
    let h = Harness::new().await;
    let id = h.person("Thabo M.", THABO, "active").await;
    h.ask(THABO, 0).await;
    fill_window(&h, &h.team.wrong_window_key_for(THABO), 15, 1_000).await;
    let code = h.code_for(THABO).expect("a code");
    let url = "/api/ss/team/auth/verify";
    assert_eq!(
        h.post(url, json!({"cell": THABO, "code": code}))
            .await
            .status,
        429
    );
    let done = h
        .post_as_admin(
            &format!("{UNLOCK}/{id}/unlock-sign-in"),
            Some(Role::Everything),
        )
        .await;
    assert_eq!(done.status, 200);
    assert_eq!(h.sign_in(THABO).await.status, 200);
}

/// Guards: who may unlock. A role without the permission gets 403 and nothing changes; with no
/// admin at all, 401; an unknown person, 404.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_unlock_needs_the_permission_that_manages_entrepreneurs() {
    let h = Harness::new().await;
    let id = h.person("Thabo M.", THABO, "active").await;
    fill_window(&h, &h.team.keys_for(THABO)[4], 10, 1_000).await;
    assert_eq!(h.ask(THABO, 0).await.status, 429);
    let url = format!("{UNLOCK}/{id}/unlock-sign-in");

    let money = h.post_as_admin(&url, Some(Role::SeeMoney)).await;
    assert_eq!(money.status, 403, "{:?}", money.body);
    assert_eq!(money.error(), "not_allowed");
    let nobody = h.post_as_admin(&url, None).await;
    assert_eq!(nobody.status, 401, "{:?}", nobody.body);
    let still_capped = h.ask(THABO, 1).await;
    assert_eq!(
        still_capped.status, 429,
        "a refused unlock changed something"
    );
    assert_eq!(h.alerts(ALERT_CAPPED).await.len(), 1);
    let lines: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
        .bind(UNLOCK_ACTION)
        .fetch_one(&h.db.owner)
        .await
        .expect("count");
    assert_eq!(lines, 0);

    let missing = h
        .post_as_admin(
            &format!("{UNLOCK}/{}/unlock-sign-in", Uuid::new_v4()),
            Some(Role::Everything),
        )
        .await;
    assert_eq!(missing.status, 404);
}

// ---- logs -----------------------------------------------------------------------------------

/// Guard: neither the code nor the token reaches a log line, even at the most verbose level.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_token_and_code_never_logged() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let logs = capture_logs();

    h.post("/api/ss/team/auth/code", json!({"cell": THABO}))
        .await;
    let code = h.code_for(THABO).expect("code");
    let wrong = if code == "000000" { "000001" } else { "000000" };
    h.post(
        "/api/ss/team/auth/verify",
        json!({"cell": THABO, "code": wrong}),
    )
    .await;
    let ok = h
        .post(
            "/api/ss/team/auth/verify",
            json!({"cell": THABO, "code": code}),
        )
        .await;
    let token = ok.cookie_token().expect("token");
    h.get_as("/api/ss/team/me", &token).await;
    h.send(
        Method::PATCH,
        "/api/ss/team/me",
        Some(json!({"language": "fr"})),
        Some(&token),
    )
    .await;
    h.send(
        Method::POST,
        "/api/ss/team/auth/signout",
        None,
        Some(&token),
    )
    .await;
    h.get_as("/api/ss/team/me", &token).await;

    let text = logs.text();
    assert!(
        !text.is_empty(),
        "the capture saw nothing, so it proves nothing"
    );
    assert!(!text.contains(&code), "the code is in the log");
    assert!(!text.contains(&token), "the token is in the log");
    assert!(
        !text.contains(&hex::encode(Sha256::digest(token.as_bytes()))),
        "the token hash is in the log"
    );
    // The Debug of the shared state shows no key either.
    assert!(!format!("{:?}", h.team).contains("hash_key"));
}

/// A tracing subscriber that keeps every line (all levels) for the current test thread.
#[derive(Clone, Default)]
struct LogCapture(Arc<Mutex<Vec<u8>>>);

impl LogCapture {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().expect("log")).into_owned()
    }
}

impl std::io::Write for LogCapture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("log").extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogCapture {
    type Writer = LogCapture;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Start capturing this thread's tracing output until the returned guard value is dropped with
/// the test (the default subscriber is per thread, and these tests run on one).
fn capture_logs() -> CapturedLogs {
    let capture = LogCapture::default();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(capture.clone())
        .with_ansi(false)
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    CapturedLogs {
        capture,
        _guard: guard,
    }
}

struct CapturedLogs {
    capture: LogCapture,
    _guard: tracing::subscriber::DefaultGuard,
}

impl CapturedLogs {
    fn text(&self) -> String {
        self.capture.text()
    }
}

// ---- pure ----------------------------------------------------------------------------------

#[test]
fn team_auth_numbers_are_read_the_way_people_type_them() {
    for (typed, stored) in [
        ("073 555 0118", "+27735550118"),
        ("0735550118", "+27735550118"),
        ("+27 73 555 0118", "+27735550118"),
        ("27735550118", "+27735550118"),
        ("0027735550118", "+27735550118"),
        ("(073) 555-0118", "+27735550118"),
        ("+44 7700 900123", "+447700900123"),
        ("  +27735550118  ", "+27735550118"),
    ] {
        assert_eq!(normalize_cell(typed).as_deref(), Some(stored), "{typed}");
    }
    for bad in [
        "",
        "   ",
        "abc",
        "073 555 01x8",
        "12345",
        "+0123456789",
        "+1234567890123456",
        "7355501",
        "073+5550118",
        &"1".repeat(40),
    ] {
        assert_eq!(normalize_cell(bad), None, "{bad:?}");
    }
}

// ---- speed ---------------------------------------------------------------------------------

/// Ruling R142: the always-on speed checks are safe on a busy CI machine (verify p95 under 500 ms,
/// `/me` p95 under 100 ms, a statement under 50 ms); the strict ones (50 ms, 5 ms, 5 ms) run only
/// with `SS_PERF_STRICT=1`, on a quiet machine. The measurements are printed either way.
fn strict_speed() -> bool {
    std::env::var("SS_PERF_STRICT").is_ok_and(|v| v == "1")
}

/// Speed: `/auth/verify` p95 (the whole request: Redis check, person lookup and the session
/// transaction), measured over 200 sign-ins at 10 times the expected number of people. Under
/// 500 ms always, under 50 ms with `SS_PERF_STRICT=1`.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_verify_and_me_speed_at_ten_times_size() {
    let h = Harness::new().await;
    seed_ten_times(&h).await;
    let mut times = Vec::new();
    // The first 20 requests only warm the pools (new connections are not what is measured).
    for n in 0..220 {
        let cell = format!("+2770{:07}", n % 200 + 1);
        let code = h.team_issue(&cell).await;
        // A fresh address every 20 requests, so the per address limit is not what is measured.
        let ip = format!("10.7.{}.{}", n / 20, n % 20);
        let started = Instant::now();
        let answer = h
            .send_with(
                Method::POST,
                "/api/ss/team/auth/verify",
                Some(json!({"cell": cell, "code": code})),
                None,
                Some(TEAM_ORIGIN),
                &ip,
            )
            .await;
        if n >= 20 {
            times.push(started.elapsed());
        }
        assert_eq!(answer.status, 200, "{:?}", answer.body);
    }
    times.sort();
    let p95 = times[(times.len() * 95) / 100 - 1];
    let max = times.last().copied().unwrap_or_default();
    println!(
        "team_auth verify: p50 {:?} p95 {:?} max {:?}",
        times[times.len() / 2],
        p95,
        max
    );
    let verify_limit = if strict_speed() { 50 } else { 500 };
    assert!(
        p95.as_millis() < verify_limit,
        "verify p95 {p95:?} (limit {verify_limit} ms)"
    );

    // And the session lookup every other request pays.
    let token = h
        .sign_in("+27700000001")
        .await
        .cookie_token()
        .expect("token");
    let mut me_times = Vec::new();
    for _ in 0..200 {
        let started = Instant::now();
        assert_eq!(h.get_as("/api/ss/team/me", &token).await.status, 200);
        me_times.push(started.elapsed());
    }
    me_times.sort();
    println!(
        "team_auth /me: p50 {:?} p95 {:?}",
        me_times[100], me_times[189]
    );
    let me_limit = if strict_speed() { 5 } else { 100 };
    assert!(
        me_times[189].as_millis() < me_limit,
        "/me p95 {:?} (limit {me_limit} ms)",
        me_times[189]
    );
}

impl Harness {
    /// Make a code for `cell` the way `/auth/code` does, without the gap and the hourly limits.
    async fn team_issue(&self, cell: &str) -> String {
        match self.team.issue_code(cell).await.expect("redis") {
            Issued::Code { code, .. } => code,
            other => panic!("no code was made: {other:?}"),
        }
    }
}

/// 200 people and 5,000 sessions (a third ended), the Phase 5 expected size times ten.
async fn seed_ten_times(h: &Harness) {
    sqlx::query(
        "INSERT INTO ss_entrepreneurs (name, cell, status) \
         SELECT 'Person ' || g, '+2770' || lpad(g::text, 7, '0'), 'active' \
         FROM generate_series(1, 200) g",
    )
    .execute(&h.db.owner)
    .await
    .expect("people");
    sqlx::query(
        "INSERT INTO ss_team_sessions (entrepreneur_id, token_hash, last_seen_at, expires_at, revoked_at, created_at) \
         SELECT e.id, decode(md5(random()::text || g::text) || md5(g::text || random()::text), 'hex'), \
                now(), now() + interval '30 days', CASE WHEN g % 3 = 0 THEN now() END, \
                now() - interval '1 hour' \
         FROM ss_entrepreneurs e, generate_series(1, 25) g",
    )
    .execute(&h.db.owner)
    .await
    .expect("sessions");
    sqlx::query("INSERT INTO ss_agreement_versions (version, lines) SELECT v, '[]'::jsonb FROM generate_series(1, 5) v")
        .execute(&h.db.owner)
        .await
        .expect("versions");
    sqlx::query(
        "INSERT INTO ss_agreement_signatures (entrepreneur_id, version, evidence) \
         SELECT e.id, v, '{}'::jsonb FROM ss_entrepreneurs e, generate_series(1, 5) v",
    )
    .execute(&h.db.owner)
    .await
    .expect("signatures");
    sqlx::raw_sql("ANALYZE")
        .execute(&h.db.owner)
        .await
        .expect("analyze");
}

/// Speed: every statement the routes run, with EXPLAIN (ANALYZE, BUFFERS) at 10 times the
/// expected size. Each must use an index (no sequential scan of a table that grows) and run in
/// under 50 ms (5 ms with `SS_PERF_STRICT=1`); the plans are printed with `--nocapture`.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_every_query_uses_an_index_at_ten_times_size() {
    let h = Harness::new().await;
    seed_ten_times(&h).await;
    let (id, cell): (Uuid, String) =
        sqlx::query_as("SELECT id, cell FROM ss_entrepreneurs ORDER BY cell LIMIT 1 OFFSET 77")
            .fetch_one(&h.db.owner)
            .await
            .expect("person");
    let hash: String = sqlx::query_scalar(
        "SELECT encode(token_hash, 'hex') FROM ss_team_sessions WHERE entrepreneur_id = $1 \
         AND revoked_at IS NULL LIMIT 1",
    )
    .bind(id)
    .fetch_one(&h.db.owner)
    .await
    .expect("session");

    let queries = [
        (
            "person by cell",
            format!("SELECT id, language FROM ss_entrepreneurs WHERE cell = '{cell}' AND status <> 'left'"),
        ),
        (
            "session by token",
            format!(
                "SELECT s.id, s.entrepreneur_id, s.last_seen_at, s.created_at, e.status FROM ss_team_sessions s \
                 JOIN ss_entrepreneurs e ON e.id = s.entrepreneur_id \
                 WHERE s.token_hash = decode('{hash}', 'hex') AND s.revoked_at IS NULL AND s.expires_at > now() \
                   AND s.created_at > now() - interval '30 days'"
            ),
        ),
        (
            "cap live sessions",
            format!(
                "UPDATE ss_team_sessions SET revoked_at = now() WHERE entrepreneur_id = '{id}' \
                 AND revoked_at IS NULL AND id NOT IN (SELECT id FROM ss_team_sessions \
                 WHERE entrepreneur_id = '{id}' AND revoked_at IS NULL ORDER BY created_at DESC, id DESC LIMIT 10)"
            ),
        ),
        (
            "sign out everywhere",
            format!("UPDATE ss_team_sessions SET revoked_at = now() WHERE entrepreneur_id = '{id}' AND revoked_at IS NULL"),
        ),
        (
            "newest agreement and signature",
            format!(
                "SELECT (SELECT max(version) FROM ss_agreement_versions), \
                 (SELECT max(version) FROM ss_agreement_signatures WHERE entrepreneur_id = '{id}')"
            ),
        ),
    ];
    for (name, sql) in queries {
        let mut tx = h.db.owner.begin().await.expect("tx");
        // 200 people is too few rows for the planner to prefer an index over reading the table,
        // so ask it not to read the table: a plan that still needs one has no usable index.
        sqlx::raw_sql("SET LOCAL enable_seqscan = off")
            .execute(&mut *tx)
            .await
            .expect("set");
        let plan: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {sql}"
        )))
        .fetch_all(&mut *tx)
        .await
        .expect("explain");
        tx.rollback().await.expect("rollback");
        let text = plan.join("\n");
        println!("---- {name}\n{text}");
        for table in ["ss_team_sessions", "ss_entrepreneurs"] {
            assert!(
                !text.contains(&format!("Seq Scan on {table}")),
                "{name} scans {table} in full:\n{text}"
            );
        }
        let ms: f64 = text
            .lines()
            .find_map(|l| l.strip_prefix("Execution Time: "))
            .and_then(|l| l.trim_end_matches(" ms").parse().ok())
            .unwrap_or(f64::MAX);
        let limit = if strict_speed() { 5.0 } else { 50.0 };
        assert!(ms < limit, "{name} took {ms} ms (limit {limit}):\n{text}");
    }
}
