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
use axum::{Extension, Json, Router};
use buzz_core::ss::clock::Clock;
use buzz_core::ss_entrepreneurs::lifecycle::Status;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

use super::auth::{self, normalize_cell, CurrentEntrepreneur, TeamAuth, TeamError};
use super::ports::{Fakes, NoticesCall, NoticesPort, PortError, PortResult, Ports};
use super::EntrepreneurState;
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
        let db = TestDb::new().await;
        let redis = deadpool_redis::Config::from_url(redis_url())
            .create_pool(Some(deadpool_redis::Runtime::Tokio1))
            .expect("redis pool");
        // A random key per test: every Redis key is derived from it, so no test sees another's.
        let hash_key = rand::random::<[u8; 32]>();
        let team = Arc::new(
            TeamAuth::new(redis.clone(), hash_key, TEAM_HOST, false)
                .with_delivery(Delivery::Inline),
        );
        let (mut ports, fakes) = Ports::fakes();
        if let Some(notices) = notices {
            ports.notices = notices;
        }
        let clock = Arc::new(TestClock(Mutex::new(Utc::now())));
        let state = EntrepreneurState::new(db.app.clone(), ports, clock.clone());
        let router = Router::<EntrepreneurState>::new()
            .merge(auth::routes())
            .route(
                "/api/ss/team/calls",
                get(calls_probe).post(calls_post_probe),
            )
            .route("/api/ss/team/other", post(calls_post_probe))
            .layer(Extension(team.clone()))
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
        let code = self.team.issue_code(cell).await.expect("a code");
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
    assert_eq!(stranger.body["retryAfterSeconds"].is_u64(), true);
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

/// Guard: a code that could not be delivered is forgotten and frees the person to ask again
/// straight away; the error text never carries the code.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_undelivered_code_is_released_and_never_logged() {
    #[derive(Debug)]
    struct Echo(Mutex<Vec<String>>);
    #[async_trait::async_trait]
    impl NoticesPort for Echo {
        async fn send_code(&self, _cell: &str, code: &str, _language: &str) -> PortResult<()> {
            self.0.lock().expect("lock").push(code.to_owned());
            Err(PortError::Failed(format!("provider refused code {code}")))
        }
        async fn notify_entrepreneur(&self, _: Uuid, _: &str, _: &str) -> PortResult<()> {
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
    // The gap was released, so the person can ask again at once (no clear_gap here).
    let second = h
        .post("/api/ss/team/auth/code", json!({"cell": THABO}))
        .await;
    assert_eq!(second.status, 202, "{:?}", second.body);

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
    // The undelivered code is gone: it cannot be used.
    let used = h
        .post(
            "/api/ss/team/auth/verify",
            json!({"cell": THABO, "code": echo.0.lock().expect("lock")[0]}),
        )
        .await;
    assert_eq!(used.status, 401);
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
    h.person("Lindiwe K.", "+27735550102", "declined").await;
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

/// Guards: expiry reads the clock, an idle session slides, and `/me` sends the cookie again.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_session_slides_and_expires_with_the_clock() {
    let h = Harness::new().await;
    h.person("Thabo M.", THABO, "active").await;
    let token = h.sign_in(THABO).await.cookie_token().expect("token");

    // A request within the hour does not write.
    h.clock.advance(Duration::minutes(30));
    let quiet = h.get_as("/api/ss/team/me", &token).await;
    assert_eq!(quiet.status, 200);
    assert!(quiet.headers.get("set-cookie").is_none());

    // Day 29: still in. The request slides the session 30 days from now and /me re-sends the cookie.
    h.clock.advance(Duration::days(29));
    let slid = h.get_as("/api/ss/team/me", &token).await;
    assert_eq!(slid.status, 200);
    assert!(slid.headers["set-cookie"]
        .to_str()
        .expect("c")
        .contains(&token));
    let expires: DateTime<Utc> = sqlx::query_scalar("SELECT expires_at FROM ss_team_sessions")
        .fetch_one(&h.db.owner)
        .await
        .expect("expires");
    assert!(
        (expires - (h.clock.now() + Duration::days(30)))
            .num_seconds()
            .abs()
            < 2
    );

    // Because it slid, day 58 (29 days on) is still in; 31 days of silence is out.
    h.clock.advance(Duration::days(29));
    assert_eq!(h.get_as("/api/ss/team/me", &token).await.status, 200);
    h.clock.advance(Duration::days(31));
    assert_eq!(h.get_as("/api/ss/team/me", &token).await.status, 401);
}

/// Guard: at most ten live sessions per person; the eleventh ends the oldest.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_a_person_keeps_at_most_ten_live_sessions() {
    let h = Harness::new().await;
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

/// Speed: `/auth/verify` p95 under 50 ms (the whole request: Redis check, person lookup and the
/// session transaction), measured over 200 sign-ins at 10 times the expected number of people.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn team_auth_verify_p95_under_50_ms_at_ten_times_size() {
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
    assert!(p95.as_millis() < 50, "p95 {p95:?}");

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
    assert!(me_times[189].as_millis() < 50);
}

impl Harness {
    /// Make a code for `cell` the way `/auth/code` does, without the gap and the hourly limits.
    async fn team_issue(&self, cell: &str) -> String {
        self.team.issue_code(cell).await.expect("a code")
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
        "INSERT INTO ss_team_sessions (entrepreneur_id, token_hash, last_seen_at, expires_at, revoked_at) \
         SELECT e.id, decode(md5(random()::text || g::text) || md5(g::text || random()::text), 'hex'), \
                now(), now() + interval '30 days', CASE WHEN g % 3 = 0 THEN now() END \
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
/// under 5 ms; the plans are printed with `--nocapture`.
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
                "SELECT s.id, s.entrepreneur_id, s.last_seen_at, e.status FROM ss_team_sessions s \
                 JOIN ss_entrepreneurs e ON e.id = s.entrepreneur_id \
                 WHERE s.token_hash = decode('{hash}', 'hex') AND s.revoked_at IS NULL AND s.expires_at > now()"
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
        assert!(ms < 5.0, "{name} took {ms} ms:\n{text}");
    }
}
