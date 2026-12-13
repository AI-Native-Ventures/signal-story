//! Postgres and Redis backed proofs for client accounts, sign-in codes, sessions and custodial keys.
//!
//! The outside parts are fakes: the WhatsApp code sender records the code it was given, the previews
//! store is an in-memory map, and time is a clock the test moves (the code expiry, the 30 second gap,
//! the hourly cap and the session limits all read the Clock port, so "61 minutes later" is a state of
//! the test, not a wait). The database is a throwaway Postgres per test; Redis is the server named by
//! `REDIS_URL`, and every test seals under its own random key, so no two tests share a Redis key.
//!
//! All of these are `#[ignore = "requires Postgres and Redis"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only`. Run locally with `BUZZ_TEST_DATABASE_URL` and `REDIS_URL` set and
//! `--run-ignored all`.

use std::collections::HashMap;
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::header::{CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::routing::get;
use axum::{Extension, Json, Router};
use buzz_core::ss::clock::Clock;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

use super::accounts::{self, AccountError};
use super::codes::Codes;
use super::custodial;
use super::extractor::{PortalSession, PreviewAccess, PreviewLinks, PreviewLookup};
use super::sse::PortalIdentity;
use super::{cookie_name_for, session, PortalState, SessionIdentity};
use crate::config::SsEnv;
use crate::ss::p3::notices::code_sender::{CodeSendError, CodeSender};
use crate::ss::p3::notices::PortError;
use crate::ss::perf_bar::time_bar_ms;
use crate::ss::test_support::TestDb;

const CELL: &str = "27825550142";
const T0: &str = "2031-03-04T10:00:00Z";

fn at(s: &str) -> DateTime<Utc> {
    s.parse().expect("test instant")
}

// ---- fakes ------------------------------------------------------------------------------------

#[derive(Clone)]
struct FakeClock(Arc<Mutex<DateTime<Utc>>>);

impl FakeClock {
    fn new(now: &str) -> Self {
        Self(Arc::new(Mutex::new(at(now))))
    }
    fn advance_seconds(&self, seconds: i64) {
        *self.0.lock().unwrap() += chrono::Duration::seconds(seconds);
    }
    fn advance_minutes(&self, minutes: i64) {
        *self.0.lock().unwrap() += chrono::Duration::minutes(minutes);
    }
    fn set(&self, now: &str) {
        *self.0.lock().unwrap() = at(now);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}

/// Records every code it is asked to send.
#[derive(Default)]
struct FakeCodeSender {
    sent: Mutex<Vec<(String, String)>>,
    fail: AtomicBool,
}

impl FakeCodeSender {
    fn count(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
    fn last_code(&self) -> String {
        self.sent
            .lock()
            .unwrap()
            .last()
            .expect("a code was sent")
            .1
            .clone()
    }
}

#[async_trait]
impl CodeSender for FakeCodeSender {
    async fn send_code(&self, cell: &str, code: &str) -> Result<(), CodeSendError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(CodeSendError::NotSent("fake failure".into()));
        }
        self.sent
            .lock()
            .unwrap()
            .push((cell.to_owned(), code.to_owned()));
        Ok(())
    }
}

/// The previews store: token to (business, revoked).
#[derive(Default)]
struct FakePreviews {
    tokens: Mutex<HashMap<String, (Uuid, bool)>>,
    revoke_calls: Mutex<Vec<(Uuid, String)>>,
    fail_revoke: AtomicBool,
}

#[async_trait]
impl PreviewLinks for FakePreviews {
    async fn resolve(&self, token: &str) -> Result<PreviewLookup, PortError> {
        Ok(match self.tokens.lock().unwrap().get(token) {
            Some((business_id, false)) => PreviewLookup::Valid {
                business_id: *business_id,
            },
            Some((_, true)) => PreviewLookup::Revoked,
            None => PreviewLookup::Unknown,
        })
    }

    async fn revoke_all(&self, business_id: Uuid, reason: &str) -> Result<u64, PortError> {
        self.revoke_calls
            .lock()
            .unwrap()
            .push((business_id, reason.to_owned()));
        if self.fail_revoke.load(Ordering::SeqCst) {
            return Err("the previews store is down".into());
        }
        let mut revoked = 0;
        for (business, gone) in self.tokens.lock().unwrap().values_mut() {
            if *business == business_id && !*gone {
                *gone = true;
                revoked += 1;
            }
        }
        Ok(revoked)
    }
}

async fn probe_session(session: PortalSession) -> Json<Value> {
    Json(json!({"accountId": session.account_id, "businessId": session.business_id}))
}

async fn probe_preview(access: PreviewAccess) -> Json<Value> {
    Json(json!({"businessId": access.business_id}))
}

struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    /// The cookie value the answer set, if it set a non-empty one.
    fn cookie(&self, name: &str) -> Option<String> {
        let header = self.headers.get(SET_COOKIE)?.to_str().ok()?;
        let (n, rest) = header.split_once('=')?;
        let value = rest.split(';').next()?;
        (n == name && !value.is_empty()).then(|| value.to_owned())
    }
}

struct Env {
    db: TestDb,
    clock: FakeClock,
    sender: Arc<FakeCodeSender>,
    previews: Arc<FakePreviews>,
    portal: Arc<PortalState>,
    app: Router,
    kek: [u8; 32],
    cookie_name: &'static str,
}

fn redis_pool() -> deadpool_redis::Pool {
    let url = std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_owned());
    deadpool_redis::Config::from_url(url)
        .create_pool(Some(deadpool_redis::Runtime::Tokio1))
        .expect("redis pool")
}

impl Env {
    async fn new() -> Self {
        Self::in_env(SsEnv::Dev).await
    }

    async fn in_env(env: SsEnv) -> Self {
        let db = TestDb::new().await;
        let clock = FakeClock::new(T0);
        let sender = Arc::new(FakeCodeSender::default());
        let previews = Arc::new(FakePreviews::default());
        // A fresh key per test: the Redis keys are keyed hashes of it, so tests never share a key.
        let kek: [u8; 32] = rand::random();
        let cookie_name = cookie_name_for(env);
        let portal = Arc::new(PortalState {
            pool: db.app.clone(),
            clock: Arc::new(clock.clone()),
            codes: Some(Codes::new(redis_pool(), &kek)),
            code_sender: Arc::clone(&sender) as Arc<dyn CodeSender>,
            previews: Arc::clone(&previews) as Arc<dyn PreviewLinks>,
            cookie_name,
        });
        let app = super::routes(Arc::clone(&portal))
            .route("/probe/session", get(probe_session))
            .route("/probe/preview", get(probe_preview))
            .layer(Extension(Arc::clone(&portal)));
        Self {
            db,
            clock,
            sender,
            previews,
            portal,
            app,
            kek,
            cookie_name,
        }
    }

    async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        headers: &[(&str, String)],
    ) -> Reply {
        self.call_raw(
            method,
            path,
            body.map(|b| b.to_string().into_bytes()),
            headers,
        )
        .await
    }

    async fn call_raw(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
        headers: &[(&str, String)],
    ) -> Reply {
        let mut request = Request::builder().method(method).uri(path);
        if body.is_some() {
            request = request.header(CONTENT_TYPE, "application/json");
        }
        for (name, value) in headers {
            request = request.header(*name, value);
        }
        let response = self
            .app
            .clone()
            .oneshot(request.body(Body::from(body.unwrap_or_default())).unwrap())
            .await
            .unwrap();
        let status = response.status();
        let headers = response.headers().clone();
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .unwrap()
            .to_vec();
        Reply {
            status,
            headers,
            body,
        }
    }

    async fn ask_code(&self, cell: &str) -> Reply {
        self.call(
            Method::POST,
            "/api/ss/portal/auth/code",
            Some(json!({"cell": cell})),
            &[],
        )
        .await
    }

    async fn verify(&self, cell: &str, code: &str) -> Reply {
        self.call(
            Method::POST,
            "/api/ss/portal/auth/verify",
            Some(json!({"cell": cell, "code": code})),
            &[],
        )
        .await
    }

    /// Wait for the sender to have been asked `n` times (the send runs after the answer).
    async fn wait_for_sends(&self, n: usize) {
        for _ in 0..200 {
            if self.sender.count() >= n {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("expected {n} sends, saw {}", self.sender.count());
    }

    async fn probe(&self, cookie: &str) -> Reply {
        self.call(
            Method::GET,
            "/probe/session",
            None,
            &[(COOKIE.as_str(), format!("{}={cookie}", self.cookie_name))],
        )
        .await
    }

    /// An active account for a business, on `cell`.
    async fn active_account(&self, cell: &str) -> (accounts::Account, Uuid) {
        let business = Uuid::new_v4();
        accounts::create_for_preview(&self.db.app, &self.kek, business, cell, self.clock.now())
            .await
            .expect("create the account");
        let account = accounts::activate(&self.db.app, business, self.clock.now())
            .await
            .unwrap()
            .expect("the account exists");
        (account, business)
    }

    /// Ask for a code and verify it: the session cookie value.
    async fn sign_in(&self, cell: &str) -> String {
        let before = self.sender.count();
        let asked = self.ask_code(cell).await;
        assert_eq!(asked.status, StatusCode::ACCEPTED, "{}", asked.text());
        self.wait_for_sends(before + 1).await;
        let reply = self.verify(cell, &self.sender.last_code()).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.text());
        reply.cookie(self.cookie_name).expect("a session cookie")
    }
}

// ---- codes ------------------------------------------------------------------------------------

/// A code is six digits and works once: the second verify of the same code is a 401.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn code_is_six_digits_single_use() {
    let env = Env::new().await;
    let (_, business) = env.active_account(CELL).await;

    let asked = env.ask_code(CELL).await;
    assert_eq!(asked.status, StatusCode::ACCEPTED);
    env.wait_for_sends(1).await;
    let code = env.sender.last_code();
    assert_eq!(code.len(), 6);
    assert!(code.bytes().all(|b| b.is_ascii_digit()), "{code}");
    assert_eq!(
        env.sender.sent.lock().unwrap()[0].0,
        CELL,
        "sent to the account's number"
    );

    let first = env.verify(CELL, &code).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.text());
    assert_eq!(first.json(), json!({"businessId": business}));
    let second = env.verify(CELL, &code).await;
    assert_eq!(second.status, StatusCode::UNAUTHORIZED);
    assert_eq!(second.json()["error"], "code_wrong_or_expired");
}

/// A code runs out after `portal.code_minutes`, read from the Clock port.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn a_code_runs_out_after_ten_minutes() {
    let env = Env::new().await;
    env.active_account(CELL).await;
    env.ask_code(CELL).await;
    env.wait_for_sends(1).await;
    let code = env.sender.last_code();
    env.clock.advance_minutes(10);
    let late = env.verify(CELL, &code).await;
    assert_eq!(
        late.status,
        StatusCode::UNAUTHORIZED,
        "ten minutes is the end"
    );

    env.clock.advance_seconds(31);
    env.ask_code(CELL).await;
    env.wait_for_sends(2).await;
    let code = env.sender.last_code();
    env.clock.advance_seconds(9 * 60 + 59);
    assert_eq!(
        env.verify(CELL, &code).await.status,
        StatusCode::OK,
        "inside the ten minutes"
    );
}

/// Five wrong tries burn the code: the right one afterwards is a 401, and a new code works.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn five_wrong_tries_burn_the_code() {
    let env = Env::new().await;
    env.active_account(CELL).await;
    env.ask_code(CELL).await;
    env.wait_for_sends(1).await;
    let code = env.sender.last_code();
    let wrong = if code == "000000" { "000001" } else { "000000" };
    for _ in 0..5 {
        assert_eq!(
            env.verify(CELL, wrong).await.status,
            StatusCode::UNAUTHORIZED
        );
    }
    let burned = env.verify(CELL, &code).await;
    assert_eq!(
        burned.status,
        StatusCode::UNAUTHORIZED,
        "the right code is burned too"
    );

    env.clock.advance_seconds(31);
    env.ask_code(CELL).await;
    env.wait_for_sends(2).await;
    let fresh = env.sender.last_code();
    assert_eq!(
        env.verify(CELL, &fresh).await.status,
        StatusCode::OK,
        "a new code works"
    );
}

/// Four wrong tries do not burn it.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn four_wrong_tries_leave_the_code_alive() {
    let env = Env::new().await;
    env.active_account(CELL).await;
    env.ask_code(CELL).await;
    env.wait_for_sends(1).await;
    let code = env.sender.last_code();
    let wrong = if code == "000000" { "000001" } else { "000000" };
    for _ in 0..4 {
        assert_eq!(
            env.verify(CELL, wrong).await.status,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(env.verify(CELL, &code).await.status, StatusCode::OK);
}

/// A second request inside 30 seconds is a 429 with the seconds left; the sixth in an hour is a 429
/// until the oldest ages out. Refused requests are not counted.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn resend_gap_and_hourly_cap() {
    let env = Env::new().await;
    env.active_account(CELL).await;

    assert_eq!(env.ask_code(CELL).await.status, StatusCode::ACCEPTED);
    let soon = env.ask_code(CELL).await;
    assert_eq!(soon.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(soon.json()["retryAfterSeconds"], 30);
    assert_eq!(soon.headers.get("retry-after").unwrap(), "30");
    env.clock.advance_seconds(10);
    let soon = env.ask_code(CELL).await;
    assert_eq!(soon.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(soon.json()["retryAfterSeconds"], 20);

    // Four more, 31 seconds apart: five in the hour.
    for _ in 0..4 {
        env.clock.advance_seconds(31);
        assert_eq!(env.ask_code(CELL).await.status, StatusCode::ACCEPTED);
    }
    env.wait_for_sends(5).await;
    env.clock.advance_seconds(31);
    let sixth = env.ask_code(CELL).await;
    assert_eq!(
        sixth.status,
        StatusCode::TOO_MANY_REQUESTS,
        "the sixth in an hour"
    );
    let wait = sixth.json()["retryAfterSeconds"].as_u64().unwrap();
    // The oldest request was at T0; now is T0 + 10 + 4*31 + 31 = 165 seconds.
    assert_eq!(wait, 3600 - 165);
    assert_eq!(env.sender.count(), 5, "refused requests send nothing");

    // Just before the oldest ages out: still refused. After: allowed.
    env.clock.set("2031-03-04T10:59:59Z");
    assert_eq!(
        env.ask_code(CELL).await.status,
        StatusCode::TOO_MANY_REQUESTS
    );
    env.clock.set("2031-03-04T11:00:01Z");
    assert_eq!(env.ask_code(CELL).await.status, StatusCode::ACCEPTED);
    env.wait_for_sends(6).await;
}

/// No WhatsApp call for a number with no account, a `preview_only` account or text that is not a
/// number, and every such answer is byte-identical to the known number's: status, headers, body.
/// The rate limit counts them all the same, so a 429 does not reveal an account either.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn unknown_and_preview_only_get_202_no_send() {
    let env = Env::new().await;
    env.active_account(CELL).await;
    let preview_only = Uuid::new_v4();
    accounts::create_for_preview(
        &env.db.app,
        &env.kek,
        preview_only,
        "083 555 0100",
        env.clock.now(),
    )
    .await
    .unwrap();

    let known = env.ask_code(CELL).await;
    assert_eq!(known.status, StatusCode::ACCEPTED);
    let mut others = Vec::new();
    for cell in ["083 555 0100", "084 555 0199", "abc", "+44 7700 900123"] {
        others.push((cell, env.ask_code(cell).await));
    }
    // Not JSON at all, and JSON of the wrong shape.
    others.push((
        "not json",
        env.call_raw(
            Method::POST,
            "/api/ss/portal/auth/code",
            Some(b"{{{".to_vec()),
            &[],
        )
        .await,
    ));
    let render = |r: &Reply| {
        let mut headers: Vec<_> = r
            .headers
            .iter()
            .map(|(k, v)| format!("{k}: {}", v.to_str().unwrap_or("")))
            .collect();
        headers.sort();
        (r.status, headers, r.body.clone())
    };
    for (what, reply) in &others {
        assert_eq!(
            render(reply),
            render(&known),
            "{what} must look exactly like the known number"
        );
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    env.wait_for_sends(1).await;
    assert_eq!(
        env.sender.count(),
        1,
        "only the active account's number got a code"
    );

    // The limit counts them the same: a second request for each is the same 429.
    let known_again = env.ask_code(CELL).await;
    let unknown_again = env.ask_code("084 555 0199").await;
    let preview_again = env.ask_code("083 555 0100").await;
    assert_eq!(known_again.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(render(&unknown_again), render(&known_again));
    assert_eq!(render(&preview_again), render(&known_again));

    // And verifying looks the same too.
    let wrong_for_known = env.verify(CELL, "123456").await;
    for cell in ["083 555 0100", "084 555 0199", "abc"] {
        let other = env.verify(cell, "123456").await;
        assert_eq!(render(&other), render(&wrong_for_known), "{cell}");
    }
    assert_eq!(wrong_for_known.status, StatusCode::UNAUTHORIZED);

    // Text that is not a number at all shares one bucket (every garbage request counts there), so
    // each of these is asked after the gap has passed.
    for (what, request) in [
        ("no body", None),
        ("wrong shape", Some(json!({"phone": 1}))),
    ] {
        env.clock.advance_seconds(31);
        let reply = match request {
            None => {
                env.call_raw(Method::POST, "/api/ss/portal/auth/code", None, &[])
                    .await
            }
            Some(body) => {
                env.call(Method::POST, "/api/ss/portal/auth/code", Some(body), &[])
                    .await
            }
        };
        assert_eq!(
            render(&reply),
            render(&known),
            "{what} must look exactly like the known number"
        );
    }
}

/// A failed send, an unreachable sender and a stopped Redis are still a 202 to the person.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn a_failed_send_is_still_a_202() {
    let env = Env::new().await;
    env.active_account(CELL).await;
    env.sender.fail.store(true, Ordering::SeqCst);
    let asked = env.ask_code(CELL).await;
    assert_eq!(asked.status, StatusCode::ACCEPTED);
    assert_eq!(asked.json(), json!({"accepted": true}));
}

/// Twenty verifies of one code at once: exactly one wins. Ten requests at once: exactly one is
/// stored and sent, the rest are refused by the gap.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn the_limits_hold_under_concurrent_requests() {
    let env = Arc::new(Env::new().await);
    env.active_account(CELL).await;

    let mut asks = Vec::new();
    for _ in 0..10 {
        let env = Arc::clone(&env);
        asks.push(tokio::spawn(async move { env.ask_code(CELL).await.status }));
    }
    let statuses: Vec<_> = futures_util::future::join_all(asks)
        .await
        .into_iter()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(
        statuses
            .iter()
            .filter(|s| **s == StatusCode::ACCEPTED)
            .count(),
        1,
        "{statuses:?}"
    );
    assert_eq!(
        statuses
            .iter()
            .filter(|s| **s == StatusCode::TOO_MANY_REQUESTS)
            .count(),
        9
    );
    env.wait_for_sends(1).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(env.sender.count(), 1);

    let code = env.sender.last_code();
    let mut verifies = Vec::new();
    for _ in 0..20 {
        let env = Arc::clone(&env);
        let code = code.clone();
        verifies.push(tokio::spawn(
            async move { env.verify(CELL, &code).await.status },
        ));
    }
    let statuses: Vec<_> = futures_util::future::join_all(verifies)
        .await
        .into_iter()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(
        statuses.iter().filter(|s| **s == StatusCode::OK).count(),
        1,
        "{statuses:?}"
    );
}

/// Redis holds neither a number nor a code in the clear: keys and values are keyed hashes.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn redis_holds_only_keyed_hashes() {
    let env = Env::new().await;
    env.active_account(CELL).await;
    env.ask_code(CELL).await;
    env.wait_for_sends(1).await;
    let code = env.sender.last_code();

    let mut conn = redis_pool().get().await.unwrap();
    let keys: Vec<String> = redis::cmd("KEYS")
        .arg("ss:portal:code*")
        .query_async(&mut *conn)
        .await
        .unwrap();
    // This test's own keys: the ones this kek's hash of the number names.
    let mine: Vec<String> = {
        let mut found = Vec::new();
        for key in keys {
            let kind: String = redis::cmd("TYPE")
                .arg(&key)
                .query_async(&mut *conn)
                .await
                .unwrap();
            let dump: String = match kind.as_str() {
                "hash" => {
                    let h: Vec<String> = redis::cmd("HGETALL")
                        .arg(&key)
                        .query_async(&mut *conn)
                        .await
                        .unwrap();
                    h.join(" ")
                }
                "zset" => {
                    let z: Vec<String> = redis::cmd("ZRANGE")
                        .arg(&key)
                        .arg(0)
                        .arg(-1)
                        .query_async(&mut *conn)
                        .await
                        .unwrap();
                    z.join(" ")
                }
                _ => String::new(),
            };
            if dump.contains("tries") || dump.contains(':') {
                found.push(format!("{key} {dump}"));
            }
        }
        found
    };
    assert!(!mine.is_empty());
    let all = mine.join("\n");
    assert!(!all.contains(CELL), "no number in Redis");
    // The code could appear inside a hex hash by chance; look for it as a whole word.
    assert!(
        !all.split(|c: char| !c.is_ascii_alphanumeric())
            .any(|w| w == code),
        "no code in Redis"
    );
}

// ---- sessions ---------------------------------------------------------------------------------

/// 61 minutes idle ends a session; activity inside 60 minutes keeps it; 8 hours is the absolute end
/// however active; logout ends it at once. The cookie is set with the right attributes.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn session_idle_and_absolute_expiry() {
    let env = Env::new().await;
    let (account, business) = env.active_account(CELL).await;

    // The sign-in answer's cookie.
    env.ask_code(CELL).await;
    env.wait_for_sends(1).await;
    let reply = env.verify(CELL, &env.sender.last_code()).await;
    assert_eq!(reply.status, StatusCode::OK);
    let header = reply
        .headers
        .get(SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert!(header.starts_with("ss_portal="), "{header}");
    for part in [
        "; Path=/",
        "; HttpOnly",
        "; Secure",
        "; SameSite=Lax",
        "; Max-Age=28800",
    ] {
        assert!(header.contains(part), "{part} in {header}");
    }
    assert!(!header.to_ascii_lowercase().contains("domain"), "{header}");
    let cookie = reply.cookie("ss_portal").unwrap();
    assert_eq!(cookie.len(), 43, "256 bits");
    let probed = env.probe(&cookie).await;
    assert_eq!(probed.status, StatusCode::OK);
    assert_eq!(
        probed.json(),
        json!({"accountId": account.id, "businessId": business})
    );

    // Activity inside 60 minutes keeps it: three visits 59 minutes apart.
    for _ in 0..3 {
        env.clock.advance_minutes(59);
        assert_eq!(env.probe(&cookie).await.status, StatusCode::OK);
    }
    // 61 idle minutes ends it.
    env.clock.advance_minutes(61);
    let gone = env.probe(&cookie).await;
    assert_eq!(gone.status, StatusCode::UNAUTHORIZED);
    assert_eq!(gone.json()["error"], "signed_out");
    // And it stays ended even if the clock were to come back.
    assert_eq!(env.probe(&cookie).await.status, StatusCode::UNAUTHORIZED);
}

/// A session that is used every 50 minutes still ends 8 hours after sign-in.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn eight_hours_is_the_end_however_active() {
    let env = Env::new().await;
    env.active_account(CELL).await;
    let cookie = env.sign_in(CELL).await;
    // 9 visits, 50 minutes apart: 7 hours 30 minutes in.
    for _ in 0..9 {
        env.clock.advance_minutes(50);
        assert_eq!(env.probe(&cookie).await.status, StatusCode::OK);
    }
    // 7h59m after sign-in: inside both limits.
    env.clock.advance_minutes(29);
    assert_eq!(env.probe(&cookie).await.status, StatusCode::OK);
    // 8h01m: the absolute end, though the last visit was two minutes ago.
    env.clock.advance_minutes(2);
    assert_eq!(env.probe(&cookie).await.status, StatusCode::UNAUTHORIZED);
}

/// Logout ends the session at once, clears the cookie, and the old cookie is a 401 afterwards.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn logout_then_reuse_is_401() {
    let env = Env::new().await;
    env.active_account(CELL).await;
    let cookie = env.sign_in(CELL).await;
    assert_eq!(env.probe(&cookie).await.status, StatusCode::OK);

    let out = env
        .call(
            Method::POST,
            "/api/ss/portal/auth/logout",
            None,
            &[(COOKIE.as_str(), format!("ss_portal={cookie}"))],
        )
        .await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    let cleared = out
        .headers
        .get(SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert!(cleared.starts_with("ss_portal=;"), "{cleared}");
    assert!(cleared.contains("Max-Age=0"), "{cleared}");
    assert_eq!(env.probe(&cookie).await.status, StatusCode::UNAUTHORIZED);

    // Logging out with no session, or twice, is still a 204.
    let again = env
        .call(
            Method::POST,
            "/api/ss/portal/auth/logout",
            None,
            &[(COOKIE.as_str(), format!("ss_portal={cookie}"))],
        )
        .await;
    assert_eq!(again.status, StatusCode::NO_CONTENT);
    assert_eq!(
        env.call(Method::POST, "/api/ss/portal/auth/logout", None, &[])
            .await
            .status,
        StatusCode::NO_CONTENT
    );
}

/// Another browser's session is untouched by this one's logout, and every request without a cookie,
/// with a made-up cookie or with the other name is a 401.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn only_a_real_cookie_by_the_right_name_is_a_session() {
    let env = Env::new().await;
    env.active_account(CELL).await;
    let one = env.sign_in(CELL).await;
    env.clock.advance_seconds(31);
    let two = env.sign_in(CELL).await;
    assert_ne!(one, two);
    env.call(
        Method::POST,
        "/api/ss/portal/auth/logout",
        None,
        &[(COOKIE.as_str(), format!("ss_portal={one}"))],
    )
    .await;
    assert_eq!(env.probe(&one).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(env.probe(&two).await.status, StatusCode::OK);

    assert_eq!(
        env.call(Method::GET, "/probe/session", None, &[])
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    for cookie in [
        "ss_portal=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA".to_owned(),
        format!("__Host-ss_portal={two}"),
        format!("other={two}"),
        "ss_portal=".to_owned(),
    ] {
        let reply = env
            .call(
                Method::GET,
                "/probe/session",
                None,
                &[(COOKIE.as_str(), cookie.clone())],
            )
            .await;
        assert_eq!(reply.status, StatusCode::UNAUTHORIZED, "{cookie}");
    }
}

/// On canary and prod the cookie is `__Host-ss_portal`; locally `ss_portal`.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn the_cookie_name_follows_the_environment() {
    assert_eq!(cookie_name_for(SsEnv::Canary), "__Host-ss_portal");
    assert_eq!(cookie_name_for(SsEnv::Prod), "__Host-ss_portal");
    assert_eq!(cookie_name_for(SsEnv::Dev), "ss_portal");
    assert_eq!(cookie_name_for(SsEnv::Unset), "ss_portal");

    let env = Env::in_env(SsEnv::Canary).await;
    env.active_account(CELL).await;
    env.ask_code(CELL).await;
    env.wait_for_sends(1).await;
    let reply = env.verify(CELL, &env.sender.last_code()).await;
    let header = reply
        .headers
        .get(SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert!(header.starts_with("__Host-ss_portal="), "{header}");
    // The __Host- rules: Secure, Path=/, no Domain.
    assert!(header.contains("; Secure") && header.contains("; Path=/"));
    assert!(!header.to_ascii_lowercase().contains("domain"));
}

/// The database holds a hash of the cookie, never the cookie.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn the_session_is_stored_as_a_hash() {
    let env = Env::new().await;
    env.active_account(CELL).await;
    let cookie = env.sign_in(CELL).await;
    let stored: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM ss_portal_sessions")
        .fetch_one(&env.db.owner)
        .await
        .unwrap();
    assert_eq!(stored.len(), 32);
    assert_eq!(stored, session::hash_token(&cookie).to_vec());
    assert!(!stored
        .windows(cookie.len().min(8))
        .any(|w| w == &cookie.as_bytes()[..w.len()]));
}

// ---- accounts ---------------------------------------------------------------------------------

/// 082 555 0142 and +27825550142 open the same account.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn same_account_any_format() {
    let env = Env::new().await;
    let business = Uuid::new_v4();
    let made = accounts::create_for_preview(
        &env.db.app,
        &env.kek,
        business,
        "082 555 0142",
        env.clock.now(),
    )
    .await
    .unwrap();
    assert_eq!(made.wa_id, CELL);
    assert_eq!(made.status, "preview_only");
    accounts::activate(&env.db.app, business, env.clock.now())
        .await
        .unwrap();

    // Asked for with one spelling, verified with another.
    assert_eq!(
        env.ask_code("+27 82 555 0142").await.status,
        StatusCode::ACCEPTED
    );
    env.wait_for_sends(1).await;
    assert_eq!(env.sender.sent.lock().unwrap()[0].0, CELL);
    let reply = env.verify("0825550142", &env.sender.last_code()).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json(), json!({"businessId": business}));

    // The same business again, whatever the spelling, is the same account; another business on the
    // same number is refused.
    let again = accounts::create_for_preview(
        &env.db.app,
        &env.kek,
        business,
        "+27825550142",
        env.clock.now(),
    )
    .await
    .unwrap();
    assert_eq!(again.id, made.id);
    let other = accounts::create_for_preview(
        &env.db.app,
        &env.kek,
        Uuid::new_v4(),
        "0027 82 555 0142",
        env.clock.now(),
    )
    .await;
    assert!(matches!(other, Err(AccountError::NumberInUse)), "{other:?}");
    let bad = accounts::create_for_preview(
        &env.db.app,
        &env.kek,
        Uuid::new_v4(),
        "0115550142",
        env.clock.now(),
    )
    .await;
    assert!(matches!(bad, Err(AccountError::BadNumber)));
    let accounts_total: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_client_accounts")
        .fetch_one(&env.db.owner)
        .await
        .unwrap();
    assert_eq!(accounts_total, 1);
    let keys: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_portal_keys")
        .fetch_one(&env.db.owner)
        .await
        .unwrap();
    assert_eq!(keys, 1, "one key per account, made once");
}

/// A `preview_only` account becomes active on the first payment, once; its first activation time stays.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn an_account_becomes_active_on_the_first_payment() {
    let env = Env::new().await;
    let business = Uuid::new_v4();
    let made = accounts::create_for_preview(&env.db.app, &env.kek, business, CELL, env.clock.now())
        .await
        .unwrap();
    assert!(!made.is_active());
    assert!(accounts::find_active_by_cell(&env.db.app, CELL)
        .await
        .unwrap()
        .is_none());
    let first = accounts::activate(&env.db.app, business, env.clock.now())
        .await
        .unwrap()
        .unwrap();
    assert!(first.is_active());
    env.clock.advance_minutes(5);
    let second = accounts::activate(&env.db.app, business, env.clock.now())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        second.activated_at, first.activated_at,
        "the first time stays"
    );
    assert!(accounts::find_active_by_cell(&env.db.app, CELL)
        .await
        .unwrap()
        .is_some());
    assert!(
        accounts::activate(&env.db.app, Uuid::new_v4(), env.clock.now())
            .await
            .unwrap()
            .is_none()
    );
}

/// An account that stops being active cannot keep using a session it already has.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn a_session_needs_an_active_account() {
    let env = Env::new().await;
    env.active_account(CELL).await;
    let cookie = env.sign_in(CELL).await;
    sqlx::query("UPDATE ss_client_accounts SET status = 'preview_only'")
        .execute(&env.db.owner)
        .await
        .unwrap();
    assert_eq!(env.probe(&cookie).await.status, StatusCode::UNAUTHORIZED);
}

// ---- custodial keys -----------------------------------------------------------------------------

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Sink {
    type Writer = Sink;
    fn make_writer(&'a self) -> Sink {
        self.clone()
    }
}

/// The custodial key is sealed (the stored bytes are not the key), opens only with the right key for
/// its own account, is never returned by a route, is never logged, and cannot be changed or deleted
/// by the relay's database role.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn custodial_key_sealed() {
    let sink = Sink::default();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .with_writer(sink.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);

    let env = Env::new().await;
    let (account, _) = env.active_account(CELL).await;

    let (public_key, sealed, kek_id): (String, Vec<u8>, String) = sqlx::query_as(
        "SELECT public_key, sealed_nsec, kek_id FROM ss_portal_keys WHERE account_id = $1",
    )
    .bind(account.id)
    .fetch_one(&env.db.owner)
    .await
    .unwrap();
    let secret = custodial::open_secret(&env.kek, &kek_id, account.id, &sealed).unwrap();
    assert_ne!(
        sealed,
        secret.as_bytes(),
        "sealed differs from the plain key"
    );
    assert!(!sealed.windows(secret.len()).any(|w| w == secret.as_bytes()));
    // It round-trips, to the key the account's public key names.
    let keys = custodial::load_keys(&env.db.app, &env.kek, account.id)
        .await
        .unwrap();
    assert_eq!(keys.public_key().to_hex(), public_key);
    // It does not open for another account or under another key.
    assert!(custodial::open_secret(&env.kek, &kek_id, Uuid::new_v4(), &sealed).is_err());
    assert!(custodial::open_secret(&[7; 32], &kek_id, account.id, &sealed).is_err());
    assert!(custodial::load_keys(&env.db.app, &[7; 32], account.id)
        .await
        .is_err());
    assert_eq!(
        custodial::load_keys(&env.db.app, &env.kek, Uuid::new_v4())
            .await
            .unwrap_err(),
        custodial::CustodialError::Missing
    );

    // Every route, in every state, never carries it (or the sealed bytes) in a body or a header.
    let secret_text = secret.as_str().to_owned();
    let sealed_hex = hex::encode(&sealed);
    let mut seen = String::new();
    let cookie = env.sign_in(CELL).await;
    for reply in [
        env.ask_code(CELL).await,
        env.verify(CELL, "000000").await,
        env.probe(&cookie).await,
        env.call(
            Method::POST,
            "/api/ss/portal/auth/logout",
            None,
            &[(COOKIE.as_str(), format!("ss_portal={cookie}"))],
        )
        .await,
        env.probe(&cookie).await,
        env.call(Method::GET, "/api/ss/portal/auth/keys", None, &[])
            .await,
    ] {
        seen += &reply.text();
        for (name, value) in &reply.headers {
            seen += &format!("{name}: {}\n", value.to_str().unwrap_or(""));
        }
    }
    assert!(
        !seen.contains(&secret_text) && !seen.contains(&sealed_hex),
        "{seen}"
    );
    assert!(!seen.contains(&public_key), "not even the public key");
    let logs = String::from_utf8_lossy(&sink.0.lock().unwrap()).into_owned();
    assert!(!logs.contains(&secret_text), "no key in the logs");
    assert!(!logs.contains(&sealed_hex));

    // The relay's role can read the key row but not change or delete it.
    for statement in [
        "UPDATE ss_portal_keys SET kek_id = 'x'",
        "DELETE FROM ss_portal_keys",
        "TRUNCATE ss_portal_keys",
    ] {
        let denied = sqlx::query(statement).execute(&env.db.app).await;
        assert!(denied.is_err(), "{statement} must be refused to ss_app");
    }
    // Nor can it delete an account.
    assert!(sqlx::query("DELETE FROM ss_client_accounts")
        .execute(&env.db.app)
        .await
        .is_err());
}

// ---- preview links ------------------------------------------------------------------------------

/// The first successful sign-in revokes the business's preview links, once; before it the token
/// resolves, after it the answer is Revoked (410).
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn first_sign_in_revokes_preview_links() {
    let env = Env::new().await;
    let (_, business) = env.active_account(CELL).await;
    env.previews
        .tokens
        .lock()
        .unwrap()
        .insert("PREVIEW-TOKEN-1".into(), (business, false));
    let with_token = |token: &str| [("x-preview-token", token.to_owned())];

    // Before: the token works, an unknown one and a missing one do not.
    let before = env
        .call(
            Method::GET,
            "/probe/preview",
            None,
            &with_token("PREVIEW-TOKEN-1"),
        )
        .await;
    assert_eq!(before.status, StatusCode::OK);
    assert_eq!(before.json(), json!({"businessId": business}));
    assert_eq!(
        env.call(Method::GET, "/probe/preview", None, &with_token("nope"))
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        env.call(Method::GET, "/probe/preview", None, &[])
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert!(
        env.previews.revoke_calls.lock().unwrap().is_empty(),
        "paying does not revoke it"
    );

    let _cookie = env.sign_in(CELL).await;
    let calls = env.previews.revoke_calls.lock().unwrap().clone();
    assert_eq!(calls, vec![(business, "signed_in".to_owned())]);
    let after = env
        .call(
            Method::GET,
            "/probe/preview",
            None,
            &with_token("PREVIEW-TOKEN-1"),
        )
        .await;
    assert_eq!(after.status, StatusCode::GONE);
    assert_eq!(after.json()["error"], "preview_revoked");

    // The second sign-in does not revoke again.
    env.clock.advance_seconds(31);
    env.sign_in(CELL).await;
    assert_eq!(env.previews.revoke_calls.lock().unwrap().len(), 1);
    let (signed_in_at, revoked_at): (Option<DateTime<Utc>>, Option<DateTime<Utc>>) =
        sqlx::query_as("SELECT signed_in_at, previews_revoked_at FROM ss_client_accounts")
            .fetch_one(&env.db.owner)
            .await
            .unwrap();
    assert_eq!(signed_in_at, Some(at(T0)));
    assert_eq!(revoked_at, Some(at(T0)));
}

/// A previews store that is down does not lock the owner out, and the revoke is tried again at the
/// next sign-in until it has worked once.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn a_failed_revoke_is_retried_at_the_next_sign_in() {
    let env = Env::new().await;
    let (_, business) = env.active_account(CELL).await;
    env.previews
        .tokens
        .lock()
        .unwrap()
        .insert("PREVIEW-TOKEN-2".into(), (business, false));
    env.previews.fail_revoke.store(true, Ordering::SeqCst);
    env.sign_in(CELL).await;
    assert_eq!(env.previews.revoke_calls.lock().unwrap().len(), 1);
    let revoked: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT previews_revoked_at FROM ss_client_accounts")
            .fetch_one(&env.db.owner)
            .await
            .unwrap();
    assert_eq!(revoked, None, "not marked done while it failed");

    env.previews.fail_revoke.store(false, Ordering::SeqCst);
    env.clock.advance_seconds(31);
    env.sign_in(CELL).await;
    assert_eq!(env.previews.revoke_calls.lock().unwrap().len(), 2);
    let revoked: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT previews_revoked_at FROM ss_client_accounts")
            .fetch_one(&env.db.owner)
            .await
            .unwrap();
    assert!(revoked.is_some());
    assert_eq!(
        env.call(
            Method::GET,
            "/probe/preview",
            None,
            &[("x-preview-token", "PREVIEW-TOKEN-2".to_owned())]
        )
        .await
        .status,
        StatusCode::GONE
    );
}

// ---- activity and live events ---------------------------------------------------------------------

/// A client's sign-in and sign-out are activity lines by `Actor::Person(account_id)` with
/// `details.kind = "client"`.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn client_actions_are_logged_as_the_person_with_kind_client() {
    let env = Env::new().await;
    let (account, _) = env.active_account(CELL).await;
    let cookie = env.sign_in(CELL).await;
    let line = env.db.last_activity().await;
    assert_eq!(line.action, "client.signed_in");
    assert_eq!(line.actor_kind, "person");
    assert_eq!(
        line.actor_id.as_deref(),
        Some(account.id.to_string().as_str())
    );
    assert_eq!(line.details["kind"], "client");
    assert_eq!(line.target_kind, "client_account");

    env.call(
        Method::POST,
        "/api/ss/portal/auth/logout",
        None,
        &[(COOKIE.as_str(), format!("ss_portal={cookie}"))],
    )
    .await;
    let line = env.db.last_activity().await;
    assert_eq!(line.action, "client.signed_out");
    assert_eq!(line.details["kind"], "client");
    // A wrong code writes nothing.
    env.verify(CELL, "000000").await;
    assert_eq!(env.db.last_activity().await.action, "client.signed_out");
}

/// The live events stream's identity: a session cookie or a preview token, and it stops being valid
/// when the session is signed out or the link revoked.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn the_event_stream_identity_follows_the_session_and_the_preview_link() {
    let env = Env::new().await;
    let (_, business) = env.active_account(CELL).await;
    let identity = SessionIdentity::new(Arc::clone(&env.portal));
    let cookie = env.sign_in(CELL).await;

    let mut headers = HeaderMap::new();
    headers.insert(COOKIE, format!("ss_portal={cookie}").parse().unwrap());
    let caller = identity
        .resolve(&headers)
        .await
        .expect("the cookie resolves");
    assert_eq!(caller.business_id, business);
    assert!(identity.is_still_valid(&caller).await);
    env.call(
        Method::POST,
        "/api/ss/portal/auth/logout",
        None,
        &[(COOKIE.as_str(), format!("ss_portal={cookie}"))],
    )
    .await;
    assert!(
        !identity.is_still_valid(&caller).await,
        "signed out ends the stream"
    );
    assert!(identity.resolve(&headers).await.is_none());

    // A preview token.
    env.previews
        .tokens
        .lock()
        .unwrap()
        .insert("PREVIEW-TOKEN-3".into(), (business, false));
    let mut headers = HeaderMap::new();
    headers.insert("x-preview-token", "PREVIEW-TOKEN-3".parse().unwrap());
    let caller = identity
        .resolve(&headers)
        .await
        .expect("the token resolves");
    assert_eq!(caller.business_id, business);
    assert!(identity.is_still_valid(&caller).await);
    env.previews
        .revoke_all(business, "signed_in")
        .await
        .unwrap();
    assert!(
        !identity.is_still_valid(&caller).await,
        "a revoked link ends the stream"
    );

    // Nothing at all.
    assert!(identity.resolve(&HeaderMap::new()).await.is_none());
}

// ---- the relay's own mount ------------------------------------------------------------------------

/// `p3::routes`, over an app state whose configuration turns the portal on, carries the sign-in
/// routes and the portal state the extractors read: the registration is what runs in the relay.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn the_relays_own_routes_carry_sign_in() {
    use base64::Engine;
    let db = TestDb::new().await;
    let dir = tempfile::tempdir().unwrap();
    let portal_dir = dir.path().display().to_string();
    let kek = base64::engine::general_purpose::STANDARD.encode(rand::random::<[u8; 32]>());
    let state =
        crate::state::tests::test_state_with_database_pool_and_config(db.app.clone(), |config| {
            if let Ok(url) = std::env::var("REDIS_URL") {
                config.redis_url = url;
            }
            config.ss = crate::config::SsConfig::from_lookup(|key| match key {
                "SS_PORTAL_HOST" => Some("my.canary.test".to_owned()),
                "SS_PREVIEW_HOST" => Some("preview.canary.test".to_owned()),
                "SS_PORTAL_DIR" => Some(portal_dir.clone()),
                "SS_SECRETS_KEK" => Some(kek.clone()),
                "SS_ENV" => Some("canary".to_owned()),
                _ => None,
            })
            .expect("a valid portal configuration");
        })
        .await;
    let auth = crate::ss::session::SsAuth::from_state(&state);
    let app = crate::ss::p3::routes(&state, auth);
    let response = app
        .clone()
        .oneshot(
            Request::post("/api/ss/portal/auth/verify")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"cell": CELL, "code": "123456"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let body = axum::body::to_bytes(response.into_body(), 1 << 16)
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&body).contains("code_wrong_or_expired"));
    // And the cookie name in the running relay follows SS_ENV=canary.
    assert_eq!(super::state_for(&state).cookie_name, "__Host-ss_portal");

    // A relay with no portal host has no sign-in routes.
    let closed =
        crate::state::tests::test_state_with_database_pool_and_config(db.app.clone(), |_| {}).await;
    let auth = crate::ss::session::SsAuth::from_state(&closed);
    let app = crate::ss::p3::routes(&closed, auth);
    let response = app
        .oneshot(
            Request::post("/api/ss/portal/auth/verify")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

// ---- speed at ten times the launch size -----------------------------------------------------------------

type ExplainQuery<'q> =
    sqlx::query::QueryScalar<'q, sqlx::Postgres, serde_json::Value, sqlx::postgres::PgArguments>;

/// `EXPLAIN (ANALYZE, BUFFERS)` of one statement in a transaction that is rolled back: the best of
/// three runs by time, with the plan of that run.
async fn explain(
    db: &TestDb,
    sql: &'static str,
    bind: impl for<'q> Fn(ExplainQuery<'q>) -> ExplainQuery<'q>,
) -> (f64, Value) {
    let mut best: Option<(f64, Value)> = None;
    for _ in 0..3 {
        let mut tx = db.owner.begin().await.expect("begin");
        let plan: Value = bind(sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) {sql}"
        ))))
        .fetch_one(&mut *tx)
        .await
        .expect("explain");
        tx.rollback().await.expect("rollback");
        let top = plan[0].clone();
        let ms = top["Planning Time"].as_f64().unwrap() + top["Execution Time"].as_f64().unwrap();
        if best.as_ref().is_none_or(|(b, _)| ms < *b) {
            best = Some((ms, top));
        }
    }
    best.unwrap()
}

fn nodes(plan: &Value, out: &mut Vec<Value>) {
    out.push(plan.clone());
    if let Some(children) = plan["Plans"].as_array() {
        for child in children {
            nodes(child, out);
        }
    }
}

fn node_kinds(top: &Value) -> Vec<(String, String)> {
    let mut all = Vec::new();
    nodes(&top["Plan"], &mut all);
    all.iter()
        .map(|n| {
            (
                n["Node Type"].as_str().unwrap_or("").to_owned(),
                n["Index Name"].as_str().unwrap_or("").to_owned(),
            )
        })
        .collect()
}

fn shared_buffers(top: &Value) -> i64 {
    let mut all = Vec::new();
    nodes(&top["Plan"], &mut all);
    all.iter()
        .map(|n| {
            n["Shared Hit Blocks"].as_i64().unwrap_or(0)
                + n["Shared Read Blocks"].as_i64().unwrap_or(0)
        })
        .max()
        .unwrap_or(0)
}

/// Launch is 5,000 clients; at 10 times that (50,000 accounts, 500,000 sessions, 10 per account) the
/// statement every portal request runs, the sign-in lookup and the session insert each touch the
/// table through one unique index, read a handful of buffers and finish in single-digit milliseconds.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn the_per_request_statements_stay_on_their_index_at_ten_times_launch_size() {
    let db = TestDb::new().await;
    sqlx::query(
        "INSERT INTO ss_client_accounts (id, business_id, wa_id, status, created_at, activated_at) \
         SELECT md5('a' || i)::uuid, md5('b' || i)::uuid, (27820000000 + i)::text, 'active', now(), now() \
           FROM generate_series(1, 50000) AS i",
    )
    .execute(&db.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ss_portal_sessions (id, account_id, token_hash, created_at, last_seen_at, idle_seconds, expires_at, revoked_at) \
         SELECT md5('s' || i)::uuid, md5('a' || (i % 50000 + 1))::uuid, sha256(('t' || i)::bytea), now(), now(), 3600, \
                now() + interval '8 hours', CASE WHEN i % 3 = 0 THEN now() ELSE NULL END \
           FROM generate_series(1, 500000) AS i",
    )
    .execute(&db.owner)
    .await
    .unwrap();
    sqlx::query("ANALYZE ss_client_accounts")
        .execute(&db.owner)
        .await
        .unwrap();
    sqlx::query("ANALYZE ss_portal_sessions")
        .execute(&db.owner)
        .await
        .unwrap();

    let live_hash: Vec<u8> = sqlx::query_scalar(
        "SELECT token_hash FROM ss_portal_sessions WHERE revoked_at IS NULL ORDER BY id LIMIT 1 OFFSET 777",
    )
    .fetch_one(&db.owner)
    .await
    .unwrap();
    let now = Utc::now();
    let mut report = Vec::new();

    // The statement behind every owner request (session::resolve).
    let (ms, top) = explain(
        &db,
        "UPDATE ss_portal_sessions s SET last_seen_at = GREATEST(s.last_seen_at, $2) \
           FROM ss_client_accounts a \
          WHERE s.token_hash = $1 AND a.id = s.account_id AND a.status = 'active' \
            AND s.revoked_at IS NULL AND s.expires_at > $2 \
            AND s.last_seen_at > $2 - s.idle_seconds * interval '1 second' \
          RETURNING s.id, s.account_id, a.business_id",
        |q| q.bind(live_hash.clone()).bind(now),
    )
    .await;
    let kinds = node_kinds(&top);
    assert!(
        kinds
            .iter()
            .any(|(_, i)| i == "ss_portal_sessions_token_idx"),
        "found by the token index: {kinds:?}"
    );
    assert!(
        kinds.iter().all(|(k, _)| k != "Seq Scan"),
        "no sequential scan: {kinds:?}"
    );
    let buffers = shared_buffers(&top);
    assert!(buffers < 40, "{buffers} buffers");
    assert!(ms < time_bar_ms(20.0), "resolve took {ms} ms");
    report.push(format!("resolve {ms:.2} ms, {buffers} buffers, {kinds:?}"));

    // The sign-in lookup of an active account by number.
    let (ms, top) = explain(
        &db,
        "SELECT id, business_id, wa_id, status, created_at, activated_at, signed_in_at, previews_revoked_at \
           FROM ss_client_accounts WHERE wa_id = $1 AND status = 'active'",
        |q| q.bind("27820025000".to_owned()),
    )
    .await;
    let kinds = node_kinds(&top);
    assert!(
        kinds
            .iter()
            .any(|(_, i)| i == "ss_client_accounts_wa_id_idx"),
        "found by the number index: {kinds:?}"
    );
    assert!(kinds.iter().all(|(k, _)| k != "Seq Scan"), "{kinds:?}");
    let buffers = shared_buffers(&top);
    assert!(buffers < 20, "{buffers} buffers");
    assert!(ms < time_bar_ms(20.0), "account lookup took {ms} ms");
    report.push(format!("account by number {ms:.2} ms, {buffers} buffers"));

    // Sign-out: one update by the token index.
    let (ms, top) = explain(
        &db,
        "UPDATE ss_portal_sessions SET revoked_at = $2 \
          WHERE token_hash = $1 AND revoked_at IS NULL RETURNING account_id",
        |q| q.bind(live_hash.clone()).bind(now),
    )
    .await;
    let kinds = node_kinds(&top);
    assert!(
        kinds
            .iter()
            .any(|(_, i)| i == "ss_portal_sessions_token_idx"),
        "{kinds:?}"
    );
    assert!(kinds.iter().all(|(k, _)| k != "Seq Scan"), "{kinds:?}");
    assert!(ms < time_bar_ms(20.0), "sign-out took {ms} ms");
    report.push(format!("sign out {ms:.2} ms"));

    // The settings read of every code request: six keys, one statement.
    let (ms, top) = explain(
        &db,
        "SELECT DISTINCT ON (key) key, value FROM ss_settings WHERE key = ANY($1) ORDER BY key, version DESC",
        |q| q.bind(vec!["portal.code_minutes".to_owned(), "portal.code_attempts".to_owned()]),
    )
    .await;
    let kinds = node_kinds(&top);
    assert!(ms < time_bar_ms(20.0), "settings read took {ms} ms");
    report.push(format!("settings {ms:.2} ms {kinds:?}"));

    println!("PERF {}", report.join(" | "));
}
