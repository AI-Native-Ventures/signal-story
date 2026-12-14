//! Postgres and Redis backed proofs for Signal Story sign-in by e-mailed link and for devices.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (module name contains `postgres_tests`), and the Rust lane skips
//! them. Run locally with `BUZZ_TEST_DATABASE_URL` and `BUZZ_TEST_REDIS_URL` set and
//! `--run-ignored all`.
//!
//! The router under test is `ss::session::routes`, the same function the relay serves, with real
//! NIP-98 signed requests, the real replay guard, the real Redis rate limiter and the restricted
//! `ss_app` database role. Only the mailer (records mail) and, in most tests, the socket closer
//! (records which devices it was asked to close) are stand-ins. Every test builds its own hash key,
//! so no test sees another's Redis counters.

use std::collections::HashMap;
use std::sync::atomic::AtomicU8;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::body::{to_bytes, Body};
use axum::http::{HeaderMap, Method, Request};
use axum::Router;
use base64::Engine as _;
use buzz_core::ss::roles::Role;
use buzz_core::tenant::{CommunityId, SS_COMMUNITY_ID};
use nostr::secp256k1::Message;
use nostr::{EventBuilder, Keys, Kind, Tag};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt;
use uuid::Uuid;

use super::auth_link::gap_key_for;
use super::email::{EmailSender, MailError};
use super::session::{routes, CloseOutcome, Delivery, SocketCloser, SsAuth};
use super::test_support::TestDb;

const ORIGIN: &str = "https://api.canary.signalstory.co.za";
const LINK_PREFIX: &str = "https://api.canary.signalstory.co.za/auth/link?t=";

fn redis_url() -> String {
    std::env::var("BUZZ_TEST_REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_owned())
}

// ---- stand-ins --------------------------------------------------------------------------------

/// One mail the recording mailer was asked to send.
#[derive(Debug, Clone)]
struct SentMail {
    to: String,
    text: String,
    html: String,
}

#[derive(Clone, Default)]
struct RecordingMailer {
    sent: Arc<Mutex<Vec<SentMail>>>,
    fail: Arc<Mutex<bool>>,
}

impl RecordingMailer {
    fn last(&self) -> Option<SentMail> {
        self.sent.lock().expect("mail lock").last().cloned()
    }

    fn count(&self) -> usize {
        self.sent.lock().expect("mail lock").len()
    }

    fn set_failing(&self, fail: bool) {
        *self.fail.lock().expect("mail lock") = fail;
    }
}

#[async_trait]
impl EmailSender for RecordingMailer {
    async fn send(
        &self,
        to: &str,
        _subject: &str,
        html: &str,
        text: &str,
    ) -> Result<String, MailError> {
        if *self.fail.lock().expect("mail lock") {
            return Err(MailError::Provider(500));
        }
        self.sent.lock().expect("mail lock").push(SentMail {
            to: to.to_owned(),
            text: text.to_owned(),
            html: html.to_owned(),
        });
        Ok("mail_test".to_owned())
    }
}

#[derive(Clone, Default)]
struct RecordingCloser {
    closed: Arc<Mutex<Vec<String>>>,
}

impl RecordingCloser {
    fn closed(&self) -> Vec<String> {
        self.closed.lock().expect("closer lock").clone()
    }
}

#[async_trait]
impl SocketCloser for RecordingCloser {
    async fn close_device(&self, pubkey_hex: &str) -> CloseOutcome {
        self.closed
            .lock()
            .expect("closer lock")
            .push(pubkey_hex.to_owned());
        CloseOutcome {
            closed: 1,
            others_told: true,
        }
    }
}

/// A computer's key.
struct TestDevice {
    keys: Keys,
}

impl TestDevice {
    fn new() -> Self {
        Self {
            keys: Keys::generate(),
        }
    }

    fn pubkey(&self) -> String {
        self.keys.public_key().to_hex()
    }
}

struct TestResponse {
    status: u16,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl TestResponse {
    fn status(&self) -> u16 {
        self.status
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn error(&self) -> Option<String> {
        self.json()["error"].as_str().map(str::to_owned)
    }
}

/// The admin made for a test.
#[derive(Clone)]
struct TestAdmin {
    id: Uuid,
    email: String,
}

struct Options {
    origin: Option<String>,
    link_ttl: Duration,
    closer: Option<Arc<dyn SocketCloser>>,
    /// A replay guard to use instead of the real Redis one.
    replay: Option<Arc<dyn buzz_auth::Nip98ReplayGuard>>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            origin: Some(ORIGIN.to_owned()),
            link_ttl: Duration::from_secs(15 * 60),
            closer: None,
            replay: None,
        }
    }
}

/// A replay guard whose Redis is down.
struct DownReplayGuard;

impl buzz_auth::Nip98ReplayGuard for DownReplayGuard {
    fn try_mark_in_scope<'a>(
        &'a self,
        _scope: &'a str,
        _event_id: &'a nostr::EventId,
        _ttl_secs: u64,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<bool, buzz_auth::AuthError>> + Send + 'a>,
    > {
        Box::pin(async { Err(buzz_auth::AuthError::Internal("redis down".to_owned())) })
    }
}

struct AuthApp {
    db: TestDb,
    router: Router,
    mailer: RecordingMailer,
    closer: RecordingCloser,
    hash_key: [u8; 32],
    redis: deadpool_redis::Pool,
    /// An active Everything admin, made at the start.
    ada: TestAdmin,
    device_a: TestDevice,
    device_b: TestDevice,
}

impl AuthApp {
    async fn new() -> Self {
        Self::build(Options::default()).await
    }

    async fn with_link_ttl(ttl: Duration) -> Self {
        Self::build(Options {
            link_ttl: ttl,
            ..Options::default()
        })
        .await
    }

    async fn build(options: Options) -> Self {
        let db = TestDb::new().await;
        Self::build_with(db, options).await
    }

    /// The same app over a database the test already made, with its own socket closer.
    async fn build_on(db: TestDb, closer: Option<Arc<dyn SocketCloser>>) -> Self {
        Self::build_with(
            db,
            Options {
                closer,
                ..Options::default()
            },
        )
        .await
    }

    async fn build_with(db: TestDb, options: Options) -> Self {
        let redis = deadpool_redis::Config::from_url(redis_url())
            .create_pool(Some(deadpool_redis::Runtime::Tokio1))
            .expect("redis pool");
        let mailer = RecordingMailer::default();
        let closer = RecordingCloser::default();
        let hash_key = rand::random::<[u8; 32]>();
        let auth = Arc::new(SsAuth {
            pool: db.app.clone(),
            redis: redis.clone(),
            limiter: Arc::new(buzz_pubsub::rate_limiter::RedisRateLimiter::new(
                redis.clone(),
            )),
            replay: options.replay.unwrap_or_else(|| {
                Arc::new(buzz_pubsub::RedisNip98ReplayGuard::new(redis.clone()))
            }),
            mailer: Arc::new(mailer.clone()),
            closer: options
                .closer
                .unwrap_or_else(|| Arc::new(closer.clone()) as Arc<dyn SocketCloser>),
            origin: options.origin,
            hash_key: Some(hash_key),
            link_ttl: options.link_ttl,
            delivery: Delivery::Inline,
            connections: crate::ss::connections::ConnectionsState::new(
                db.app.clone(),
                None,
                Arc::new(crate::ss::connections::Checks::new()),
            ),
            clock: Arc::new(super::invites::SystemClock),
            relay_clock: Arc::new(buzz_core::ss::clock::SystemClock),
        });
        let router = routes(auth);
        let ada = Self::make_admin(&db, "ada@example.test", "Ada", Role::Everything).await;
        Self {
            db,
            router,
            mailer,
            closer,
            hash_key,
            redis,
            ada,
            device_a: TestDevice::new(),
            device_b: TestDevice::new(),
        }
    }

    async fn make_admin(db: &TestDb, email: &str, name: &str, role: Role) -> TestAdmin {
        let mut conn = db.app.acquire().await.expect("acquire");
        let id = buzz_db::ss_admins::insert(&mut conn, email, name, role.as_str(), None)
            .await
            .expect("insert the test admin");
        TestAdmin {
            id,
            email: email.to_owned(),
        }
    }

    async fn other_admin(&self, role: Role) -> TestAdmin {
        let tag = Uuid::new_v4().simple().to_string();
        Self::make_admin(
            &self.db,
            &format!("admin-{}@example.test", &tag[..12]),
            "Test admin",
            role,
        )
        .await
    }

    // ---- requests ---------------------------------------------------------------------------

    async fn send(
        &self,
        method: Method,
        uri: &str,
        body: Option<String>,
        auth: Option<String>,
        headers: &[(&str, &str)],
    ) -> TestResponse {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(auth) = auth {
            request = request.header("authorization", auth);
        }
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let body = match body {
            Some(text) => {
                request = request.header("content-type", "application/json");
                Body::from(text)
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
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("read the body");
        TestResponse {
            status,
            headers,
            body: bytes.to_vec(),
        }
    }

    async fn get(&self, uri: &str) -> TestResponse {
        self.send(Method::GET, uri, None, None, &[]).await
    }

    async fn post(&self, uri: &str, body: Value) -> TestResponse {
        self.send(Method::POST, uri, Some(body.to_string()), None, &[])
            .await
    }

    async fn post_from(&self, uri: &str, body: Value, ip: &str) -> TestResponse {
        self.send(
            Method::POST,
            uri,
            Some(body.to_string()),
            None,
            &[("fly-client-ip", ip)],
        )
        .await
    }

    /// A NIP-98 `Authorization` header for `device`, signed for this exact request.
    fn nip98(&self, device: &TestDevice, method: &str, uri: &str, body: Option<&str>) -> String {
        // A NIP-98 event id is a hash of its fields and the time in whole seconds, so two
        // identical requests signed in the same second would share an id and the second would
        // be refused as a replay. Every real client request therefore carries a random nonce.
        let mut tags = vec![
            Tag::parse(["u", &format!("{ORIGIN}{uri}")]).expect("u tag"),
            Tag::parse(["method", method]).expect("method tag"),
            Tag::parse(["nonce", &Uuid::new_v4().simple().to_string()]).expect("nonce tag"),
        ];
        if let Some(body) = body {
            let hash: [u8; 32] = Sha256::digest(body.as_bytes()).into();
            tags.push(Tag::parse(["payload", &hex::encode(hash)]).expect("payload tag"));
        }
        let event = EventBuilder::new(Kind::HttpAuth, "")
            .tags(tags)
            .sign_with_keys(&device.keys)
            .expect("sign NIP-98 event");
        let json = serde_json::to_string(&event).expect("event json");
        format!(
            "Nostr {}",
            base64::engine::general_purpose::STANDARD.encode(json.as_bytes())
        )
    }

    async fn signed_get(&self, device: &TestDevice, uri: &str) -> TestResponse {
        let auth = self.nip98(device, "GET", uri, None);
        self.send(Method::GET, uri, None, Some(auth), &[]).await
    }

    async fn signed_post(&self, device: &TestDevice, uri: &str, body: Value) -> TestResponse {
        let text = body.to_string();
        let auth = self.nip98(device, "POST", uri, Some(&text));
        self.send(Method::POST, uri, Some(text), Some(auth), &[])
            .await
    }

    // ---- sign-in steps ----------------------------------------------------------------------

    async fn clear_gap(&self, email: &str) {
        let mut redis = self.redis.get().await.expect("redis");
        let _: i64 = redis::cmd("DEL")
            .arg(gap_key_for(&self.hash_key, email))
            .query_async(&mut *redis)
            .await
            .expect("clear the resend gap");
    }

    /// Ask for a link as `email` (clearing the 30 second gap first) and return the token from the
    /// mail.
    async fn request_link_token(&self, email: &str) -> String {
        self.clear_gap(email).await;
        let res = self
            .post("/api/ss/auth/link", json!({ "email": email }))
            .await;
        assert_eq!(res.status(), 202, "{}", res.text());
        token_in(&self.mailer.last().expect("a mail was sent").text)
    }

    fn exchange_body(token: &str, device: &TestDevice) -> Value {
        json!({
            "token": token,
            "devicePubkey": device.pubkey(),
            "deviceName": "Test laptop",
            "platform": "macos",
            "signature": device_signature(&device.keys, token),
        })
    }

    async fn exchange(&self, token: &str, device: &TestDevice) -> TestResponse {
        self.post("/api/ss/auth/exchange", Self::exchange_body(token, device))
            .await
    }

    /// Ask for a link, exchange it and return the device that is now signed in.
    async fn signed_in_device(&self, admin: &TestAdmin) -> TestDevice {
        let device = TestDevice::new();
        let token = self.request_link_token(&admin.email).await;
        let res = self.exchange(&token, &device).await;
        assert_eq!(res.status(), 200, "{}", res.text());
        device
    }

    async fn live_device_count(&self, admin: &TestAdmin) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM ss_admin_devices WHERE admin_id = $1 AND revoked_at IS NULL",
        )
        .bind(admin.id)
        .fetch_one(&self.db.owner)
        .await
        .expect("count devices")
    }
}

/// The 43 character token after `t=` in a mail (or a link).
fn token_in(text: &str) -> String {
    let start = text.find("/auth/link?t=").expect("a link in the mail") + "/auth/link?t=".len();
    let token: String = text[start..].chars().take(43).collect();
    assert_eq!(token.len(), 43, "token is 43 characters: {token}");
    assert!(
        token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
        "token is base64url: {token}"
    );
    token
}

/// What the app signs: BIP-340 over `sha256("signalstory-auth:" + token)`.
fn device_signature(keys: &Keys, token: &str) -> String {
    let digest: [u8; 32] = Sha256::digest(format!("signalstory-auth:{token}").as_bytes()).into();
    keys.sign_schnorr(&Message::from_digest(digest)).to_string()
}

// ---- the brief's tests --------------------------------------------------------------------------

/// Guard: the link route finds the admin by address and mails a 43 character token link.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn invited_admin_gets_a_link() {
    let t = AuthApp::new().await;
    let res = t
        .post("/api/ss/auth/link", json!({"email": t.ada.email}))
        .await;
    assert_eq!(res.status(), 202);
    let mail = t.mailer.last().expect("a mail");
    assert_eq!(mail.to, "ada@example.test");
    assert!(mail.text.contains(LINK_PREFIX), "{}", mail.text);
    let token = token_in(&mail.text);
    assert!(mail.html.contains(&format!("{LINK_PREFIX}{token}")));
    assert!(mail.text.contains("This link works once, for 15 minutes."));
}

/// Guard: an address that is not an admin is answered exactly like one that is, and gets no mail.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn unknown_email_gets_202_and_no_mail() {
    let t = AuthApp::new().await;
    let stranger = t
        .post(
            "/api/ss/auth/link",
            json!({"email": "stranger@example.test"}),
        )
        .await;
    assert_eq!(stranger.status(), 202);
    assert!(t.mailer.last().is_none());
    let known = t
        .post("/api/ss/auth/link", json!({"email": t.ada.email}))
        .await;
    assert_eq!(known.status(), 202);
    assert_eq!(
        stranger.json(),
        known.json(),
        "a stranger and an admin get the same answer"
    );
    // Malformed requests are answered the same way and send nothing.
    for body in [json!({"email": "not an email"}), json!({"nope": 1})] {
        let res = t.post("/api/ss/auth/link", body).await;
        assert_eq!(res.status(), 202);
    }
    assert_eq!(t.mailer.count(), 1);
}

/// The admin lookups `buzz_ss_link_lookups_total` counted since the last call, by `kind` label.
/// A snapshot of the debugging recorder takes the counters it reads, so each call is a delta and
/// must be read once.
fn link_lookups_since_last_read(
    snapshotter: &metrics_util::debugging::Snapshotter,
) -> HashMap<String, u64> {
    use metrics_util::debugging::DebugValue;
    let mut counted = HashMap::new();
    for (key, _, _, value) in snapshotter.snapshot().into_vec() {
        if key.key().name() != "buzz_ss_link_lookups_total" {
            continue;
        }
        let kind = key
            .key()
            .labels()
            .find(|l| l.key() == "kind")
            .map(|l| l.value().to_owned())
            .unwrap_or_default();
        // A counter that was read before stays registered at zero; it counted nothing now.
        if let DebugValue::Counter(n) = value {
            if n > 0 {
                *counted.entry(kind).or_insert(0) += n;
            }
        }
    }
    counted
}

/// Guard (I1): the public routes cap the body at 16 KiB while it is read. A 17 KiB body gets 413
/// in the `{error, message}` shape and costs nothing behind it: no rate-limit slot (25 of them
/// from one IP leave that IP's 20 a minute untouched), no database lookup, no mail.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_body_over_16_kib_is_refused_before_any_limit_or_lookup() {
    let recorder = metrics_util::debugging::DebuggingRecorder::new();
    let snapshotter = recorder.snapshotter();
    let _guard = metrics::set_default_local_recorder(&recorder);
    let t = AuthApp::new().await;
    let ip = ("fly-client-ip", "203.0.113.9");
    let big = format!(r#"{{"email":"{}@example.test"}}"#, "x".repeat(17 * 1024));
    assert!(big.len() > 16 * 1024);

    for uri in ["/api/ss/auth/link", "/api/ss/auth/exchange"] {
        for _ in 0..25 {
            let res = t
                .send(Method::POST, uri, Some(big.clone()), None, &[ip])
                .await;
            assert_eq!(res.status(), 413, "{uri}");
            assert_eq!(res.error().as_deref(), Some("body_too_large"), "{uri}");
            assert!(res.json()["message"].is_string(), "{uri}");
        }
    }
    assert!(
        link_lookups_since_last_read(&snapshotter).is_empty(),
        "no database lookup"
    );
    assert_eq!(t.mailer.count(), 0);

    // The same address is still free to ask: nothing above took one of its 20 slots a minute.
    let res = t
        .post_from("/api/ss/auth/link", json!({"email": t.ada.email}), ip.1)
        .await;
    assert_eq!(res.status(), 202, "{}", res.text());
    assert_eq!(t.mailer.count(), 1);
    assert_eq!(
        link_lookups_since_last_read(&snapshotter),
        HashMap::from([("address".to_owned(), 1)])
    );

    // A body just under the cap is read and parsed like any other.
    let pad = "y".repeat(16 * 1024 - 64);
    let under = format!(r#"{{"email":"a@example.test","pad":"{pad}"}}"#);
    assert!(under.len() < 16 * 1024);
    let res = t
        .send(
            Method::POST,
            "/api/ss/auth/link",
            Some(under),
            None,
            &[("fly-client-ip", "203.0.113.10")],
        )
        .await;
    assert_eq!(res.status(), 202);
}

/// Guard (minor 1): a mail that never left must not make the person wait 30 seconds to ask
/// again. The hourly count stays spent.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_mail_that_never_left_does_not_hold_the_resend_gap() {
    let t = AuthApp::new().await;
    t.mailer.set_failing(true);
    let res = t
        .post("/api/ss/auth/link", json!({"email": t.ada.email}))
        .await;
    assert_eq!(res.status(), 202);
    assert_eq!(t.mailer.count(), 0);

    // No clear_gap here: the failed send released it.
    t.mailer.set_failing(false);
    let res = t
        .post("/api/ss/auth/link", json!({"email": t.ada.email}))
        .await;
    assert_eq!(res.status(), 202, "{}", res.text());
    assert_eq!(t.mailer.count(), 1);

    // A mail that did leave still holds the gap.
    let res = t
        .post("/api/ss/auth/link", json!({"email": t.ada.email}))
        .await;
    assert_eq!(res.status(), 429);
    assert_eq!(res.error().as_deref(), Some("too_soon"));
}

/// Minor 2: the production constructor `SsAuth::from_state` builds from the relay's own state and
/// serves the real routes; with no origin or account key configured, sign-in is off and says
/// nothing different.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_relay_wiring_builds_and_stays_off_until_configured() {
    let db = TestDb::new().await;
    let state = crate::state::tests::test_state_with_database_pool(db.app.clone()).await;
    let auth = SsAuth::from_state(&state);
    assert!(auth.ready().is_none(), "the test config has no origin");
    let router = routes(auth);

    let res = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/ss/auth/link")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"email":"ada@example.test"}"#))
                .expect("request"),
        )
        .await
        .expect("answer");
    assert_eq!(res.status().as_u16(), 202);

    let res = router
        .oneshot(
            Request::builder()
                .uri("/api/ss/me")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("answer");
    assert_eq!(res.status().as_u16(), 401);
}

/// Minor 2, with sign-in switched on: `SsAuth::from_state` over a relay state that has
/// `SS_PUBLIC_ORIGIN`, a sender and the account key builds a ready auth, derives its hash key from
/// that account key, and a link request for a real admin gets as far as the mail (which fails
/// here, there being no Resend key) while an unknown address gets none.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn the_relay_wiring_with_origin_and_key_reaches_the_mail() {
    let kek = [7u8; 32];
    let db = TestDb::new().await;
    let mut state = crate::state::tests::test_state_with_database_pool(db.app.clone()).await;
    let redis = deadpool_redis::Config::from_url(redis_url())
        .create_pool(Some(deadpool_redis::Runtime::Tokio1))
        .expect("redis pool");
    {
        let state = Arc::get_mut(&mut state).expect("the test state is not shared yet");
        state.redis_pool = redis.clone();
        state.admission_rate_limiter = Arc::new(buzz_pubsub::rate_limiter::RedisRateLimiter::new(
            redis.clone(),
        ));
        state.nip98_replay = Arc::new(buzz_pubsub::RedisNip98ReplayGuard::new(redis.clone()));
        let config = Arc::make_mut(&mut state.config);
        config.ss.public_origin = Some(ORIGIN.to_owned());
        config.ss.mail_from = Some("Signal Story <no-reply@example.invalid>".to_owned());
        config.accounts =
            crate::config::AccountConfig::test_config(Some(kek), None, Vec::new(), None);
    }
    let auth = SsAuth::from_state(&state);
    let (origin, key) = auth.ready().expect("origin and account key are set");
    assert_eq!(origin, ORIGIN);
    assert_eq!(key, &super::session::derive_hash_key(&kek));
    let router = routes(auth);

    // A random address each run: the 30 second gap lives in Redis under a key derived from `kek`.
    let tag = Uuid::new_v4().simple().to_string();
    let email = format!("wired-{}@example.test", &tag[..12]);
    let mut conn = db.app.acquire().await.expect("acquire");
    buzz_db::ss_admins::insert(&mut conn, &email, "Wired", "everything", None)
        .await
        .expect("insert the admin");
    drop(conn);

    let recorder = metrics_util::debugging::DebuggingRecorder::new();
    let snapshotter = recorder.snapshotter();
    let _guard = metrics::set_default_local_recorder(&recorder);
    let ask = |email: String| {
        let router = router.clone();
        async move {
            router
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/api/ss/auth/link")
                        .header("content-type", "application/json")
                        .body(Body::from(json!({ "email": email }).to_string()))
                        .expect("request"),
                )
                .await
                .expect("answer")
                .status()
                .as_u16()
        }
    };
    assert_eq!(ask(email).await, 202);
    let mut failed = 0;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        for (key, _, _, value) in snapshotter.snapshot().into_vec() {
            if key.key().name() == "buzz_ss_link_mail_total"
                && key.key().labels().any(|l| l.value() == "failed")
            {
                if let metrics_util::debugging::DebugValue::Counter(n) = value {
                    failed += n;
                }
            }
        }
        if failed > 0 {
            break;
        }
    }
    assert_eq!(failed, 1, "the real admin's request reached the mail step");

    let stranger = format!("nobody-{}@example.test", &tag[..12]);
    assert_eq!(ask(stranger).await, 202);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let more: u64 = snapshotter
        .snapshot()
        .into_vec()
        .into_iter()
        .filter(|(key, ..)| key.key().name() == "buzz_ss_link_mail_total")
        .filter_map(|(_, _, _, value)| match value {
            metrics_util::debugging::DebugValue::Counter(n) => Some(n),
            _ => None,
        })
        .sum();
    assert_eq!(more, 0, "an unknown address sends nothing");
}

/// Minor 9: when Redis, and with it the replay guard, is down, a signed request is answered 503
/// `replay_check_unavailable` in the `{error, message}` shape, not 401: the caller did nothing
/// wrong and must not be told to sign in again.
#[tokio::test]
#[ignore = "requires Postgres and Redis"]
async fn a_replay_guard_outage_is_a_503_not_a_signature_failure() {
    let t = AuthApp::build(Options {
        replay: Some(Arc::new(DownReplayGuard)),
        ..Options::default()
    })
    .await;
    let res = t.signed_get(&t.device_a, "/api/ss/me").await;
    assert_eq!(res.status(), 503, "{}", res.text());
    assert_eq!(res.error().as_deref(), Some("replay_check_unavailable"));
    assert!(res.json()["message"].is_string());
    assert_eq!(res.json().as_object().map(|o| o.len()), Some(2));
}

/// Guard (minor 6): every address, known, unknown or malformed, costs exactly one admin lookup.
/// A malformed one is looked up as a fixed probe address, so removing the probe fails this.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn every_address_costs_one_lookup_known_unknown_or_malformed() {
    let recorder = metrics_util::debugging::DebuggingRecorder::new();
    let snapshotter = recorder.snapshotter();
    let _guard = metrics::set_default_local_recorder(&recorder);
    let t = AuthApp::new().await;
    for (email, kind) in [
        (t.ada.email.as_str(), "address"),
        ("stranger@example.test", "address"),
        ("not an email", "probe"),
        ("ada@exämple.test", "probe"),
        ("", "probe"),
    ] {
        let _ = link_lookups_since_last_read(&snapshotter);
        let res = t.post("/api/ss/auth/link", json!({ "email": email })).await;
        assert_eq!(res.status(), 202, "{email:?}");
        assert_eq!(
            link_lookups_since_last_read(&snapshotter),
            HashMap::from([(kind.to_owned(), 1)]),
            "{email:?} costs exactly one lookup, of kind {kind}"
        );
    }
    assert_eq!(t.mailer.count(), 1, "only the admin got a mail");
}

/// Guard: `GET /auth/link` never touches the token. A scanner can open it any number of times.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn opening_the_link_page_does_not_use_the_token() {
    let t = AuthApp::new().await;
    let token = t.request_link_token(&t.ada.email).await;
    for _ in 0..2 {
        let page = t.get(&format!("/auth/link?t={token}")).await;
        assert_eq!(page.status(), 200);
        assert!(page
            .text()
            .contains(&format!("signalstory://auth?t={token}")));
        assert_eq!(
            page.headers.get("cache-control").map(|v| v.as_bytes()),
            Some(&b"no-store"[..])
        );
        assert_eq!(
            page.headers.get("referrer-policy").map(|v| v.as_bytes()),
            Some(&b"no-referrer"[..])
        );
    }
    assert_eq!(t.exchange(&token, &t.device_a).await.status(), 200);
}

/// Guard: `GETDEL` spends the token once; the Redis TTL expires it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn token_is_single_use_and_expires() {
    let t = AuthApp::new().await;
    let token = t.request_link_token(&t.ada.email).await;
    assert_eq!(t.exchange(&token, &t.device_a).await.status(), 200);
    let res = t.exchange(&token, &t.device_b).await;
    assert_eq!(
        (res.status(), res.error().as_deref()),
        (401, Some("link_used_or_expired"))
    );

    let t2 = AuthApp::with_link_ttl(Duration::from_secs(1)).await;
    let token = t2.request_link_token(&t2.ada.email).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let res = t2.exchange(&token, &t2.device_a).await;
    assert_eq!(
        (res.status(), res.error().as_deref()),
        (401, Some("link_used_or_expired"))
    );
}

/// Guard: the 30 second gap and the 5 an hour cap, both per address and both before the lookup.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn resend_gap_and_hourly_cap() {
    let t = AuthApp::new().await;
    let first = t
        .post("/api/ss/auth/link", json!({"email": t.ada.email}))
        .await;
    assert_eq!(first.status(), 202);
    let res = t
        .post("/api/ss/auth/link", json!({"email": t.ada.email}))
        .await;
    assert_eq!(
        (res.status(), res.json()["retryAfterSeconds"].as_u64()),
        (429, Some(30))
    );
    // The same address in another spelling is the same address.
    let res = t
        .post("/api/ss/auth/link", json!({"email": " ADA@Example.test "}))
        .await;
    assert_eq!(res.status(), 429);
    // An unknown address gets the same gap, so the gap says nothing about who is an admin.
    let stranger = json!({"email": "stranger@example.test"});
    assert_eq!(
        t.post("/api/ss/auth/link", stranger.clone()).await.status(),
        202
    );
    let res = t.post("/api/ss/auth/link", stranger).await;
    assert_eq!(
        (res.status(), res.json()["retryAfterSeconds"].as_u64()),
        (429, Some(30))
    );
    assert_eq!(t.mailer.count(), 1, "the refused requests sent nothing");

    // Four more links (five in the hour), then the sixth is refused with a retry time.
    for _ in 0..4 {
        t.request_link_token(&t.ada.email).await;
    }
    assert_eq!(t.mailer.count(), 5);
    t.clear_gap(&t.ada.email).await;
    let res = t
        .post("/api/ss/auth/link", json!({"email": t.ada.email}))
        .await;
    assert_eq!(res.status(), 429);
    assert_eq!(res.error().as_deref(), Some("too_many_links"));
    let retry = res.json()["retryAfterSeconds"]
        .as_u64()
        .expect("retry time");
    assert!((1..=3600).contains(&retry), "{retry}");
    assert_eq!(t.mailer.count(), 5, "the sixth link was not sent");
}

/// Guard: the per-IP limit (the one Colony's e-mail sign-in uses, with its own counter).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn one_address_cannot_ask_for_links_without_end() {
    let t = AuthApp::new().await;
    for i in 0..20 {
        let res = t
            .post_from(
                "/api/ss/auth/link",
                json!({"email": format!("person{i}@example.test")}),
                "203.0.113.9",
            )
            .await;
        assert_eq!(res.status(), 202, "request {i}");
    }
    let res = t
        .post_from(
            "/api/ss/auth/link",
            json!({"email": "person99@example.test"}),
            "203.0.113.9",
        )
        .await;
    assert_eq!(
        (res.status(), res.error().as_deref()),
        (429, Some("slow_down"))
    );
    // Another source address is not held back by it.
    let other = t
        .post_from(
            "/api/ss/auth/link",
            json!({"email": "person100@example.test"}),
            "203.0.113.10",
        )
        .await;
    assert_eq!(other.status(), 202);
}

/// Guard: sign-out revokes in the database (every later request and NIP-42 or NIP-98 attempt is
/// refused with `device_signed_out`) and asks the closer to close the device's sockets.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn signed_out_device_is_refused_everywhere() {
    let t = AuthApp::new().await;
    let dev = t.signed_in_device(&t.ada).await;
    assert_eq!(t.signed_get(&dev, "/api/ss/me").await.status(), 200);

    let res = t
        .signed_post(
            &dev,
            &format!("/api/ss/devices/{}/sign-out", dev.pubkey()),
            json!({}),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    assert_eq!(t.closer.closed(), vec![dev.pubkey()]);

    let res = t.signed_get(&dev, "/api/ss/me").await;
    assert_eq!(
        (res.status(), res.error().as_deref()),
        (401, Some("device_signed_out"))
    );
    let res = t.signed_get(&dev, "/api/ss/devices").await;
    assert_eq!(res.error().as_deref(), Some("device_signed_out"));
    let line = t.db.last_activity().await;
    assert_eq!(line.action, "admin.signed_out");
    assert_eq!(line.details["scope"], "device");
    assert_eq!(line.actor_id, Some(t.ada.id.to_string()));
}

/// Guard: the relay's real membership gate (NIP-42 and every NIP-98 entry point) and the real
/// connection manager. A live socket authenticated as the device is cancelled by sign-out; the
/// device's next NIP-42 or NIP-98 attempt is refused; a key nobody registered never passes, even
/// though the test relay does not require membership for other communities.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn signed_out_device_socket_is_closed_and_membership_refused() {
    use crate::api::relay_members::{
        check_relay_membership, enforce_relay_membership, MembershipDecision,
    };

    // The relay state shares the test database; its Redis is unreachable on purpose, so the
    // cross-machine publish fails and the answer must say so.
    let db = TestDb::new().await;
    let state = crate::state::tests::test_state_with_database_pool(db.app.clone()).await;
    assert!(
        !state.config.require_relay_membership,
        "the gate must not depend on require_relay_membership"
    );
    let closer = Arc::new(super::devices::RelaySocketCloser::new(
        Arc::clone(&state),
        "api.canary.signalstory.co.za",
    ));
    let t = AuthApp::build_on(db, Some(closer as Arc<dyn SocketCloser>)).await;

    let dev = t.signed_in_device(&t.ada).await;
    let pubkey_bytes = hex::decode(dev.pubkey()).expect("hex");
    let community = CommunityId::from_uuid(SS_COMMUNITY_ID);

    // A live socket, authenticated as the device (the NIP-42 path ends in exactly these calls).
    let conn_id = Uuid::new_v4();
    let (tx, _rx) = mpsc::channel(8);
    let (ctrl_tx, mut ctrl_rx) = mpsc::channel(8);
    let cancel = CancellationToken::new();
    state.conn_manager.register(
        conn_id,
        tx,
        ctrl_tx,
        None,
        cancel.clone(),
        community,
        Arc::new(AtomicU8::new(0)),
        Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        3,
    );
    state
        .conn_manager
        .set_authenticated_pubkey(conn_id, pubkey_bytes.clone());

    assert_eq!(
        check_relay_membership(&state, community, &pubkey_bytes, None, None).await,
        Ok(MembershipDecision::Member)
    );
    assert!(
        enforce_relay_membership(&state, community, &pubkey_bytes, None, None)
            .await
            .is_ok()
    );
    assert!(!cancel.is_cancelled());

    let res = t
        .signed_post(
            &dev,
            &format!("/api/ss/devices/{}/sign-out", dev.pubkey()),
            json!({}),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    assert_eq!(res.json()["socketsClosed"], 1);
    assert_eq!(
        res.json()["otherMachinesTold"],
        false,
        "the publish to other machines failed here and the answer says so"
    );
    tokio::time::timeout(Duration::from_secs(2), cancel.cancelled())
        .await
        .expect("the socket was closed within 2 seconds");
    let frame = ctrl_rx.try_recv().expect("the reason frame was queued");
    assert!(
        format!("{frame:?}").contains("device_signed_out"),
        "{frame:?}"
    );

    // Later attempts: NIP-98 (HTTP) and NIP-42 (the WebSocket gate) both read the database.
    assert_eq!(
        check_relay_membership(&state, community, &pubkey_bytes, None, None).await,
        Ok(MembershipDecision::DeviceSignedOut)
    );
    let refused = enforce_relay_membership(&state, community, &pubkey_bytes, None, None)
        .await
        .expect_err("a signed out device is refused");
    assert_eq!(refused.0.as_u16(), 401);
    assert_eq!(refused.1 .0["error"], "device_signed_out");
    let res = t.signed_get(&dev, "/api/ss/me").await;
    assert_eq!(res.error().as_deref(), Some("device_signed_out"));

    // A key that was never registered is not a member either, and is not "signed out".
    let stranger = Keys::generate().public_key().to_bytes();
    assert_eq!(
        check_relay_membership(&state, community, &stranger, None, None).await,
        Ok(MembershipDecision::Denied)
    );
}

/// An open socket the connection manager does not know: the stand-in for a socket on another
/// relay machine, which only the database (and never the local close) can reach.
fn remote_socket(
    pubkey: nostr::PublicKey,
) -> (
    Arc<crate::connection::ConnectionState>,
    mpsc::Receiver<axum::extract::ws::Message>,
) {
    use crate::connection::{AuthState, ConnectionState};
    let (send_tx, rx) = mpsc::channel(8);
    let (ctrl_tx, _ctrl_rx) = mpsc::channel(8);
    let conn = ConnectionState {
        conn_id: Uuid::new_v4(),
        tenant: buzz_core::TenantContext::resolved(
            CommunityId::from_uuid(SS_COMMUNITY_ID),
            "api.canary.signalstory.co.za".to_owned(),
        ),
        remote_addr: "127.0.0.1:1234".parse().expect("socket addr"),
        auth_state: std::sync::Mutex::new(AuthState::Authenticated(buzz_auth::AuthContext {
            pubkey,
            scopes: Vec::new(),
            channel_ids: None,
            auth_method: buzz_auth::AuthMethod::Nip42,
            agent_owner_pubkey: None,
        })),
        subscriptions: Arc::new(tokio::sync::Mutex::new(HashMap::new())),
        send_tx,
        ctrl_tx,
        cancel: CancellationToken::new(),
        backpressure_count: Arc::new(AtomicU8::new(0)),
        grace_limit: 3,
    };
    (Arc::new(conn), rx)
}

/// Ruling R82: the cross-machine close is a speed-up, not the guarantee. Sign a device out while
/// the publish to other machines fails and the socket is one this machine cannot reach; the
/// socket is still closed by its next recheck, which reads the database, and a write from it is
/// refused before any recheck is due. The 30 second cadence itself is proven with a paused clock
/// in `ss::socket_guard::tests`; here the lookup is the real one.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_unreachable_socket_is_closed_by_its_next_recheck_when_the_publish_fails() {
    use super::socket_guard::{check_once, write_verdict, Recheck, StateLookup, WriteVerdict};

    let db = TestDb::new().await;
    let state = crate::state::tests::test_state_with_database_pool(db.app.clone()).await;
    let closer = Arc::new(super::devices::RelaySocketCloser::new(
        Arc::clone(&state),
        "api.canary.signalstory.co.za",
    ));
    let t = AuthApp::build_on(db, Some(closer as Arc<dyn SocketCloser>)).await;
    let lookup = StateLookup(Arc::clone(&state));

    let dev = t.signed_in_device(&t.ada).await;
    let (socket, mut frames) = remote_socket(dev.keys.public_key());
    let (other, _other_frames) = remote_socket(Keys::generate().public_key());

    // Before sign-out the socket is fine, may write, and the unrelated key is not a device.
    assert_eq!(check_once(&socket, &lookup).await, Recheck::Active);
    assert_eq!(write_verdict(&socket, &lookup).await, WriteVerdict::Allowed);
    assert_eq!(check_once(&other, &lookup).await, Recheck::Closed);

    let res = t
        .signed_post(
            &dev,
            &format!("/api/ss/devices/{}/sign-out", dev.pubkey()),
            json!({}),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    assert_eq!(res.json()["otherMachinesTold"], false, "the publish failed");
    assert!(
        !socket.cancel.is_cancelled(),
        "nothing on this machine reaches that socket"
    );

    // A write goes first: refused at once, no recheck needed, and the socket is closed with it.
    assert_eq!(
        write_verdict(&socket, &lookup).await,
        WriteVerdict::SignedOut
    );
    assert!(socket.cancel.is_cancelled());
    let notice = frames.try_recv().expect("the socket was told why");
    assert!(format!("{notice:?}").contains("signed out"), "{notice:?}");

    // The recheck alone does the same for a socket that never writes.
    let (idle, _idle_frames) = remote_socket(dev.keys.public_key());
    assert_eq!(check_once(&idle, &lookup).await, Recheck::Closed);
    assert!(idle.cancel.is_cancelled());
}

/// Removing the admin ends their sockets by the same recheck.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_unreachable_socket_of_a_removed_admin_is_closed_by_the_recheck() {
    use super::socket_guard::{check_once, Recheck, StateLookup};

    let db = TestDb::new().await;
    let state = crate::state::tests::test_state_with_database_pool(db.app.clone()).await;
    let owner_pool = db.owner.clone();
    let t = AuthApp::build_on(db, None).await;
    let lookup = StateLookup(Arc::clone(&state));

    let dev = t.signed_in_device(&t.ada).await;
    let (socket, _frames) = remote_socket(dev.keys.public_key());
    assert_eq!(check_once(&socket, &lookup).await, Recheck::Active);

    sqlx::query("UPDATE ss_admins SET status = 'removed' WHERE id = $1")
        .bind(t.ada.id)
        .execute(&owner_pool)
        .await
        .expect("remove the admin");
    assert_eq!(check_once(&socket, &lookup).await, Recheck::Closed);
    assert!(socket.cancel.is_cancelled());
}

/// R88: a registered agent key (a `relay_members` row in the Signal Story community, not an admin
/// device) keeps its socket through the recheck and may write; a key that is neither is closed.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_registered_agent_key_keeps_its_socket_through_the_recheck() {
    use super::socket_guard::{check_once, write_verdict, Recheck, StateLookup, WriteVerdict};

    let db = TestDb::new().await;
    let state = crate::state::tests::test_state_with_database_pool(db.app.clone()).await;
    let owner_pool = db.owner.clone();
    let _t = AuthApp::build_on(db, None).await;
    let lookup = StateLookup(Arc::clone(&state));

    let agent = Keys::generate();
    sqlx::query("INSERT INTO relay_members (community_id, pubkey, role) VALUES ($1, $2, 'member')")
        .bind(buzz_core::tenant::SS_COMMUNITY_ID)
        .bind(agent.public_key().to_hex())
        .execute(&owner_pool)
        .await
        .expect("register the agent key");

    let (socket, _frames) = remote_socket(agent.public_key());
    assert_eq!(check_once(&socket, &lookup).await, Recheck::Active);
    assert_eq!(write_verdict(&socket, &lookup).await, WriteVerdict::Allowed);
    assert!(!socket.cancel.is_cancelled());

    let (stranger, _frames) = remote_socket(Keys::generate().public_key());
    assert_eq!(check_once(&stranger, &lookup).await, Recheck::Closed);
}

/// A signed-out device that also holds a roster row, whatever its role, stays out: the device
/// verdict comes first and the roster is never read for it. Checked at the gate, at the write
/// gate and at the recheck, for `member`, `admin` and `owner` rows.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_signed_out_device_with_a_roster_row_stays_out() {
    use super::socket_guard::{check_once, write_verdict, Recheck, StateLookup, WriteVerdict};
    use crate::api::relay_members::{check_relay_membership, MembershipDecision};

    let db = TestDb::new().await;
    let state = crate::state::tests::test_state_with_database_pool(db.app.clone()).await;
    let owner_pool = db.owner.clone();
    let t = AuthApp::build_on(db, None).await;
    let lookup = StateLookup(Arc::clone(&state));
    let community = CommunityId::from_uuid(SS_COMMUNITY_ID);

    let dev = t.signed_in_device(&t.ada).await;
    let res = t
        .signed_post(
            &dev,
            &format!("/api/ss/devices/{}/sign-out", dev.pubkey()),
            json!({}),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());

    sqlx::query("INSERT INTO relay_members (community_id, pubkey, role) VALUES ($1, $2, 'member')")
        .bind(SS_COMMUNITY_ID)
        .bind(dev.pubkey())
        .execute(&owner_pool)
        .await
        .expect("insert the roster row");

    for role in ["member", "admin", "owner"] {
        sqlx::query("UPDATE relay_members SET role = $3 WHERE community_id = $1 AND pubkey = $2")
            .bind(SS_COMMUNITY_ID)
            .bind(dev.pubkey())
            .bind(role)
            .execute(&owner_pool)
            .await
            .expect("set the role");
        let decision = check_relay_membership(
            &state,
            community,
            dev.keys.public_key().as_bytes(),
            None,
            None,
        )
        .await
        .expect("membership check");
        assert_eq!(decision, MembershipDecision::DeviceSignedOut, "{role} row");

        let (socket, _frames) = remote_socket(dev.keys.public_key());
        assert_eq!(
            write_verdict(&socket, &lookup).await,
            WriteVerdict::SignedOut,
            "{role} row"
        );
        let (idle, _idle_frames) = remote_socket(dev.keys.public_key());
        assert_eq!(
            check_once(&idle, &lookup).await,
            Recheck::Closed,
            "{role} row"
        );
        assert!(idle.cancel.is_cancelled());
    }
}

/// R91 at the recheck: a registered agent key whose roster row has a role other than `member`
/// (a roster admin or owner) is not admitted, so its socket is closed.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_roster_admin_or_owner_row_does_not_keep_a_socket_open() {
    use super::socket_guard::{check_once, Recheck, StateLookup};

    let db = TestDb::new().await;
    let state = crate::state::tests::test_state_with_database_pool(db.app.clone()).await;
    let owner_pool = db.owner.clone();
    let _t = AuthApp::build_on(db, None).await;
    let lookup = StateLookup(Arc::clone(&state));

    for (role, kept_open) in [("member", true), ("admin", false), ("owner", false)] {
        let keys = Keys::generate();
        sqlx::query("INSERT INTO relay_members (community_id, pubkey, role) VALUES ($1, $2, $3)")
            .bind(SS_COMMUNITY_ID)
            .bind(keys.public_key().to_hex())
            .bind(role)
            .execute(&owner_pool)
            .await
            .expect("insert the roster row");
        let (socket, _frames) = remote_socket(keys.public_key());
        let found = check_once(&socket, &lookup).await;
        assert_eq!(
            found,
            if kept_open {
                Recheck::Active
            } else {
                Recheck::Closed
            },
            "{role} row"
        );
    }
}

/// Guard: the token is never written to a log line, on the good path or any refusal.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn token_never_logged() {
    #[derive(Clone, Default)]
    struct LogBuf(Arc<Mutex<Vec<u8>>>);
    impl std::io::Write for LogBuf {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("log lock").extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for LogBuf {
        type Writer = LogBuf;
        fn make_writer(&'a self) -> LogBuf {
            self.clone()
        }
    }

    let t = AuthApp::new().await;
    let logs = LogBuf::default();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(logs.clone())
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .finish();
    // The test runtime is single threaded, so this default covers every task the routes run.
    let _guard = tracing::subscriber::set_default(subscriber);

    let token = t.request_link_token(&t.ada.email).await;
    t.get(&format!("/auth/link?t={token}")).await;
    assert_eq!(t.exchange(&token, &t.device_a).await.status(), 200);
    // Refusals: a spent token, a wrong signature, a token for another key, a failing mailer.
    assert_eq!(t.exchange(&token, &t.device_b).await.status(), 401);
    let fresh = t.request_link_token(&t.ada.email).await;
    let mut bad = AuthApp::exchange_body(&fresh, &t.device_b);
    bad["signature"] = json!("0".repeat(128));
    assert_eq!(t.post("/api/ss/auth/exchange", bad).await.status(), 401);
    t.mailer.set_failing(true);
    t.clear_gap(&t.ada.email).await;
    t.post("/api/ss/auth/link", json!({"email": t.ada.email}))
        .await;

    let log_text = String::from_utf8(logs.0.lock().expect("log lock").clone()).expect("utf8");
    assert!(!log_text.is_empty(), "the capture saw log lines at all");
    for secret in [&token, &fresh] {
        assert!(
            !log_text.contains(secret.as_str()),
            "a token is in the logs"
        );
    }
    assert!(
        !log_text.contains("ada@example.test"),
        "an address is in the logs"
    );

    // Nor is it stored: not in a Redis key or value, not in an activity line.
    let mut redis = t.redis.get().await.expect("redis");
    let keys: Vec<String> = redis::cmd("KEYS")
        .arg("ss:auth-*")
        .query_async(&mut *redis)
        .await
        .expect("keys");
    for key in keys {
        assert!(!key.contains(&token) && !key.contains(&fresh), "{key}");
        let value: Option<String> = redis::cmd("GET")
            .arg(&key)
            .query_async(&mut *redis)
            .await
            .unwrap_or(None);
        assert!(
            value.is_none_or(|v| !v.contains(&token) && !v.contains(&fresh)),
            "{key}"
        );
    }
    let activity: Vec<Value> =
        sqlx::query_scalar("SELECT detail FROM audit_log WHERE actor_kind IS NOT NULL ORDER BY id")
            .fetch_all(&t.db.owner)
            .await
            .expect("activity");
    assert!(!activity.is_empty());
    assert!(activity
        .iter()
        .all(|d| !d.to_string().contains(&token) && !d.to_string().contains(&fresh)));
}

// ---- more guards --------------------------------------------------------------------------------

/// Guard: the exchange registers the device, tells the caller the role, writes `admin.signed_in`,
/// and the device then works on the real admin routes.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn exchange_registers_the_device_and_signs_the_admin_in() {
    let t = AuthApp::new().await;
    let token = t.request_link_token(&t.ada.email).await;
    let res = t
        .send(
            Method::POST,
            "/api/ss/auth/exchange",
            Some(AuthApp::exchange_body(&token, &t.device_a).to_string()),
            None,
            &[("cf-ipcity", "Cape Town")],
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    assert_eq!(res.json()["adminId"], json!(t.ada.id));
    assert_eq!(res.json()["role"], "everything");

    let line = t.db.last_activity().await;
    assert_eq!(line.action, "admin.signed_in");
    assert_eq!(line.actor_id, Some(t.ada.id.to_string()));
    assert_eq!(line.details["devicePubkey"], json!(t.device_a.pubkey()));
    assert_eq!(line.details["platform"], "macos");

    let me = t.signed_get(&t.device_a, "/api/ss/me").await;
    assert_eq!(me.status(), 200, "{}", me.text());
    let devices = t.signed_get(&t.device_a, "/api/ss/devices").await;
    assert_eq!(devices.status(), 200);
    let list = devices.json();
    assert_eq!(list["devices"].as_array().map(Vec::len), Some(1));
    assert_eq!(list["devices"][0]["lastCity"], "Cape Town");
    assert_eq!(list["devices"][0]["current"], true);
    assert_eq!(list["devices"][0]["name"], "Test laptop");
}

/// Guard: the signature check. A device that did not sign the token cannot register, and a bad
/// signature does not spend a good token.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn exchange_needs_the_device_to_sign_the_token() {
    let t = AuthApp::new().await;
    let token = t.request_link_token(&t.ada.email).await;

    // Signed by another key.
    let mut body = AuthApp::exchange_body(&token, &t.device_a);
    body["signature"] = json!(device_signature(&t.device_b.keys, &token));
    let res = t.post("/api/ss/auth/exchange", body).await;
    assert_eq!(
        (res.status(), res.error().as_deref()),
        (401, Some("bad_signature"))
    );
    // Signed for another token.
    let mut body = AuthApp::exchange_body(&token, &t.device_a);
    body["signature"] = json!(device_signature(&t.device_a.keys, &"A".repeat(43)));
    assert_eq!(t.post("/api/ss/auth/exchange", body).await.status(), 401);
    assert_eq!(t.live_device_count(&t.ada).await, 0);

    // The token was not spent by either attempt.
    assert_eq!(t.exchange(&token, &t.device_a).await.status(), 200);
    assert_eq!(t.live_device_count(&t.ada).await, 1);
}

/// Guard: malformed exchange requests are refused with 400 and register nothing.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn exchange_refuses_malformed_requests() {
    let t = AuthApp::new().await;
    let token = t.request_link_token(&t.ada.email).await;
    let good = AuthApp::exchange_body(&token, &t.device_a);
    let edits: [(&str, Value); 5] = [
        ("platform", json!("linux")),
        ("devicePubkey", json!("ABCDEF")),
        ("deviceName", json!("   ")),
        ("deviceName", json!("x".repeat(101))),
        ("signature", json!("short")),
    ];
    for (field, value) in edits {
        let mut body = good.clone();
        body[field] = value;
        let res = t.post("/api/ss/auth/exchange", body).await;
        assert_eq!(res.status(), 400, "{field}: {}", res.text());
    }
    let res = t
        .post("/api/ss/auth/exchange", json!({"token": token}))
        .await;
    assert_eq!(res.status(), 400);
    assert_eq!(t.live_device_count(&t.ada).await, 0);
    assert_eq!(
        t.exchange(&token, &t.device_a).await.status(),
        200,
        "token unspent"
    );
}

/// Guard: two exchanges of one token at the same moment: exactly one wins.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_exchanges_at_once_one_wins() {
    let t = AuthApp::new().await;
    for _ in 0..5 {
        let token = t.request_link_token(&t.ada.email).await;
        let a = TestDevice::new();
        let b = TestDevice::new();
        let (one, two) = tokio::join!(t.exchange(&token, &a), t.exchange(&token, &b));
        let mut statuses = [one.status(), two.status()];
        statuses.sort_unstable();
        assert_eq!(statuses, [200, 401]);
    }
}

/// Guard: an admin removed after the link was mailed cannot use it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_removed_admin_cannot_use_an_outstanding_link() {
    let t = AuthApp::new().await;
    let other = t.other_admin(Role::RunTheDay).await;
    let token = t.request_link_token(&other.email).await;
    sqlx::query("UPDATE ss_admins SET status = 'removed' WHERE id = $1")
        .bind(other.id)
        .execute(&t.db.owner)
        .await
        .expect("remove");
    let res = t.exchange(&token, &t.device_a).await;
    assert_eq!(
        (res.status(), res.error().as_deref()),
        (401, Some("link_used_or_expired"))
    );
    assert_eq!(t.live_device_count(&other).await, 0);
    // And a removed admin is not mailed a new one.
    let before = t.mailer.count();
    t.clear_gap(&other.email).await;
    t.post("/api/ss/auth/link", json!({"email": other.email}))
        .await;
    assert_eq!(t.mailer.count(), before);
}

/// Guard: one key belongs to one admin. A second admin cannot take over a registered key.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_device_key_cannot_be_taken_by_another_admin() {
    let t = AuthApp::new().await;
    let other = t.other_admin(Role::SeeMoney).await;
    let adas = t.signed_in_device(&t.ada).await;
    let token = t.request_link_token(&other.email).await;
    let res = t.exchange(&token, &adas).await;
    assert_eq!(
        (res.status(), res.error().as_deref()),
        (409, Some("device_in_use"))
    );
    assert_eq!(t.live_device_count(&other).await, 0);
    assert_eq!(t.signed_get(&adas, "/api/ss/me").await.status(), 200);
}

/// Guard: a signed-out key signs in again with a new link (same admin), and works again.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_signed_out_computer_can_sign_in_again() {
    let t = AuthApp::new().await;
    let dev = t.signed_in_device(&t.ada).await;
    let res = t
        .signed_post(&dev, "/api/ss/devices/sign-out-everywhere", json!({}))
        .await;
    assert_eq!(res.status(), 200);
    assert_eq!(t.signed_get(&dev, "/api/ss/me").await.status(), 401);

    let token = t.request_link_token(&t.ada.email).await;
    assert_eq!(t.exchange(&token, &dev).await.status(), 200);
    assert_eq!(t.signed_get(&dev, "/api/ss/me").await.status(), 200);
    assert_eq!(t.live_device_count(&t.ada).await, 1);
}

/// Guard: sign out everywhere ends every device of the admin and closes each one's sockets.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn sign_out_everywhere_ends_every_device() {
    let t = AuthApp::new().await;
    let one = t.signed_in_device(&t.ada).await;
    let two = t.signed_in_device(&t.ada).await;
    let other = t.other_admin(Role::RunTheDay).await;
    let others_device = t.signed_in_device(&other).await;

    let res = t
        .signed_post(&one, "/api/ss/devices/sign-out-everywhere", json!({}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    assert_eq!(res.json()["signedOut"], 2);
    let mut closed = t.closer.closed();
    closed.sort();
    let mut expected = vec![one.pubkey(), two.pubkey()];
    expected.sort();
    assert_eq!(closed, expected);
    for dev in [&one, &two] {
        let res = t.signed_get(dev, "/api/ss/me").await;
        assert_eq!(res.error().as_deref(), Some("device_signed_out"));
    }
    assert_eq!(
        t.signed_get(&others_device, "/api/ss/me").await.status(),
        200,
        "others untouched"
    );
    let line = t.db.last_activity().await;
    assert_eq!(line.action, "admin.signed_out_everywhere");
    assert_eq!(line.details["scope"], "everywhere");
    assert_eq!(line.details["devices"], 2);
}

/// Guard: an admin can only sign out their own devices, and learns nothing about others.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_admin_cannot_sign_out_someone_elses_device() {
    let t = AuthApp::new().await;
    let other = t.other_admin(Role::RunTheDay).await;
    let others_device = t.signed_in_device(&other).await;
    let adas = t.signed_in_device(&t.ada).await;
    for target in [
        others_device.pubkey(),
        Keys::generate().public_key().to_hex(),
        "zz".to_owned(),
    ] {
        let res = t
            .signed_post(
                &adas,
                &format!("/api/ss/devices/{target}/sign-out"),
                json!({}),
            )
            .await;
        assert_eq!(
            (res.status(), res.error().as_deref()),
            (404, Some("not_found")),
            "{target}"
        );
    }
    assert_eq!(
        t.signed_get(&others_device, "/api/ss/me").await.status(),
        200
    );
    assert!(t.closer.closed().is_empty());
}

/// Guard: the NIP-98 layer. A request is only as good as its signature, URL, body and freshness.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn signed_requests_are_checked_closely() {
    let t = AuthApp::new().await;
    let dev = t.signed_in_device(&t.ada).await;

    // Not signed at all, and signed by a key nobody registered: both just "not signed in".
    let res = t.get("/api/ss/me").await;
    assert_eq!(
        (res.status(), res.error().as_deref()),
        (401, Some("not_signed_in"))
    );
    let stranger = TestDevice::new();
    let res = t.signed_get(&stranger, "/api/ss/me").await;
    assert_eq!(
        (res.status(), res.error().as_deref()),
        (401, Some("not_signed_in"))
    );

    // Signed for another path.
    let auth = t.nip98(&dev, "GET", "/api/ss/devices", None);
    let res = t
        .send(Method::GET, "/api/ss/me", None, Some(auth), &[])
        .await;
    assert_eq!(
        (res.status(), res.error().as_deref()),
        (401, Some("invalid_signature"))
    );
    // Signed for another method.
    let auth = t.nip98(&dev, "POST", "/api/ss/me", None);
    let res = t
        .send(Method::GET, "/api/ss/me", None, Some(auth), &[])
        .await;
    assert_eq!(res.error().as_deref(), Some("invalid_signature"));
    // A body that is not the one that was signed.
    let auth = t.nip98(&dev, "PATCH", "/api/ss/me", Some(r#"{"name":"Ada"}"#));
    let res = t
        .send(
            Method::PATCH,
            "/api/ss/me",
            Some(r#"{"name":"Someone Else"}"#.to_owned()),
            Some(auth),
            &[],
        )
        .await;
    assert_eq!(res.error().as_deref(), Some("invalid_signature"));
    // A body with no payload tag.
    let auth = t.nip98(&dev, "PATCH", "/api/ss/me", None);
    let res = t
        .send(
            Method::PATCH,
            "/api/ss/me",
            Some(r#"{"name":"Ada"}"#.to_owned()),
            Some(auth),
            &[],
        )
        .await;
    assert_eq!(res.error().as_deref(), Some("invalid_signature"));
    // Garbage in the header.
    let res = t
        .send(
            Method::GET,
            "/api/ss/me",
            None,
            Some("Nostr !!!".to_owned()),
            &[],
        )
        .await;
    assert_eq!(res.error().as_deref(), Some("invalid_signature"));

    // The same signed request twice: the second is a replay.
    let auth = t.nip98(&dev, "GET", "/api/ss/me", None);
    let first = t
        .send(Method::GET, "/api/ss/me", None, Some(auth.clone()), &[])
        .await;
    assert_eq!(first.status(), 200);
    let again = t
        .send(Method::GET, "/api/ss/me", None, Some(auth), &[])
        .await;
    assert_eq!(
        (again.status(), again.error().as_deref()),
        (401, Some("replayed_request"))
    );

    // A signed body that matches goes through to the route.
    let res = t
        .send(
            Method::PATCH,
            "/api/ss/me",
            Some(r#"{"name":"Ada L"}"#.to_owned()),
            Some(t.nip98(&dev, "PATCH", "/api/ss/me", Some(r#"{"name":"Ada L"}"#))),
            &[],
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
}

/// Guard: the role is read from the database on each signed request, so a demotion bites at once.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_role_comes_from_the_database_on_every_request() {
    let t = AuthApp::new().await;
    let dev = t.signed_in_device(&t.ada).await;
    assert_eq!(t.signed_get(&dev, "/api/ss/admins").await.status(), 200);
    sqlx::query("UPDATE ss_admins SET role = 'see_money' WHERE id = $1")
        .bind(t.ada.id)
        .execute(&t.db.owner)
        .await
        .expect("demote");
    let res = t.signed_get(&dev, "/api/ss/admins").await;
    assert_eq!(
        (res.status(), res.error().as_deref()),
        (403, Some("not_allowed"))
    );
}

/// Guard: a removed admin's devices stop working (the removal also revokes them).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_removed_admins_device_is_signed_out() {
    let t = AuthApp::new().await;
    let other = t.other_admin(Role::RunTheDay).await;
    let dev = t.signed_in_device(&other).await;
    // A removal that does not revoke the device row still cannot get a request through.
    sqlx::query("UPDATE ss_admins SET status = 'removed' WHERE id = $1")
        .bind(other.id)
        .execute(&t.db.owner)
        .await
        .expect("remove");
    let res = t.signed_get(&dev, "/api/ss/me").await;
    assert_eq!(res.error().as_deref(), Some("device_signed_out"));
}

/// Guard: with no public origin (or no key) configured, sign-in is off: nothing is mailed and no
/// request is accepted as an admin.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn sign_in_is_off_without_a_public_origin() {
    let t = AuthApp::build(Options {
        origin: None,
        ..Options::default()
    })
    .await;
    let res = t
        .post("/api/ss/auth/link", json!({"email": t.ada.email}))
        .await;
    assert_eq!(res.status(), 202);
    assert_eq!(t.mailer.count(), 0);
    let res = t.exchange(&"A".repeat(43), &t.device_a).await;
    assert_eq!(res.status(), 401);
    let res = t.signed_get(&t.device_a, "/api/ss/me").await;
    assert_eq!(res.error().as_deref(), Some("not_signed_in"));
}

/// Guard: the address is found whatever its letter case (`lower($1)` in the lookup), and an
/// address with non-ASCII letters is refused before any lookup.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_address_is_found_in_any_letter_case() {
    let t = AuthApp::new().await;
    for spelling in ["ADA@EXAMPLE.TEST", "Ada@Example.Test", "  ada@example.test"] {
        t.clear_gap(&t.ada.email).await;
        let before = t.mailer.count();
        let res = t
            .post("/api/ss/auth/link", json!({ "email": spelling }))
            .await;
        assert_eq!(res.status(), 202, "{spelling}");
        assert_eq!(t.mailer.count(), before + 1, "{spelling}");
        assert_eq!(t.mailer.last().expect("mail").to, "ada@example.test");
    }
    let before = t.mailer.count();
    let res = t
        .post("/api/ss/auth/link", json!({"email": "ada@exämple.test"}))
        .await;
    assert_eq!(res.status(), 202);
    assert_eq!(t.mailer.count(), before);
}

/// Guard: migration 1005's constraints. One invite per lower-case address, a 32 byte token hash
/// that is unique, a known role, and no DELETE for the app login.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_invites_table_keeps_its_rules() {
    let t = AuthApp::new().await;
    let insert = |email: &str, role: &str, hash: Vec<u8>| {
        sqlx::query(
            "INSERT INTO ss_admin_invites (email, role, token_hash, invited_by, expires_at) \
             VALUES ($1, $2, $3, $4, now() + interval '7 days')",
        )
        .bind(email.to_owned())
        .bind(role.to_owned())
        .bind(hash)
        .bind(t.ada.id)
        .execute(&t.db.app)
    };
    insert("invitee@example.test", "run_the_day", vec![1; 32])
        .await
        .expect("a good invite is stored");
    for (why, result) in [
        (
            "upper case address",
            insert("Invitee2@example.test", "run_the_day", vec![2; 32]).await,
        ),
        (
            "same address twice",
            insert("invitee@example.test", "run_the_day", vec![3; 32]).await,
        ),
        (
            "short token hash",
            insert("a@example.test", "run_the_day", vec![4; 31]).await,
        ),
        (
            "same token hash twice",
            insert("b@example.test", "run_the_day", vec![1; 32]).await,
        ),
        (
            "unknown role",
            insert("c@example.test", "boss", vec![5; 32]).await,
        ),
    ] {
        assert!(result.is_err(), "{why} was accepted");
    }
    let deleted = sqlx::query("DELETE FROM ss_admin_invites")
        .execute(&t.db.app)
        .await;
    assert!(
        deleted.is_err(),
        "ss_app must not be able to DELETE invites"
    );
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_admin_invites")
        .fetch_one(&t.db.owner)
        .await
        .expect("count");
    assert_eq!(left, 1);
}

/// Guard: a signed request with a body over 16 KiB is refused before it is read in full.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_signed_body_over_16_kib_is_refused() {
    let t = AuthApp::new().await;
    let dev = t.signed_in_device(&t.ada).await;
    let big = json!({"name": "x".repeat(17 * 1024)}).to_string();
    let auth = t.nip98(&dev, "PATCH", "/api/ss/me", Some(&big));
    let res = t
        .send(Method::PATCH, "/api/ss/me", Some(big), Some(auth), &[])
        .await;
    assert_eq!(res.status(), 413);
    assert_eq!(res.error().as_deref(), Some("body_too_large"));
}

/// Guard: the link page never lets anything but a token into the page.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_link_page_refuses_what_is_not_a_token() {
    let t = AuthApp::new().await;
    for uri in [
        "/auth/link",
        "/auth/link?t=short",
        "/auth/link?t=%22%3E%3Cscript%3Ealert(1)%3C/script%3E",
    ] {
        let res = t.get(uri).await;
        assert_eq!(res.status(), 400, "{uri}");
        assert!(!res.text().contains("<script>"));
    }
}
