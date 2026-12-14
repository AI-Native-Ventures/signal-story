//! Postgres and Redis backed proofs for inviting an admin and accepting the invite.
//!
//! All of these are `#[ignore = "requires Postgres"]` (the Postgres lane runs them; the Rust lane
//! skips them). The router under test is `ss::session::routes`, the one the relay serves, with real
//! NIP-98 signed requests from the inviting admin's device key, the real replay guard and rate
//! limiter, and the restricted `ss_app` role. Only the mailer (records mail), the socket closer and
//! the clock (moved by the tests to expire an invite) are stand-ins.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::body::{to_bytes, Body};
use axum::http::{Method, Request};
use axum::Router;
use base64::Engine as _;
use buzz_core::ss::roles::Role;
use chrono::{DateTime, Utc};
use nostr::secp256k1::Message;
use nostr::{EventBuilder, Keys, Kind, Tag};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

use super::activity::{self, Filter};
use super::email::{EmailSender, MailError};
use super::invites::{Clock, INVITE_SIGNATURE_PREFIX};
use super::session::{routes, CloseOutcome, Delivery, SocketCloser, SsAuth};
use super::test_support::TestDb;

const ORIGIN: &str = "https://api.canary.signalstory.co.za";
const INVITE_LINK: &str = "/auth/invite?t=";

fn redis_url() -> String {
    std::env::var("BUZZ_TEST_REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_owned())
}

// ---- stand-ins --------------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct SentMail {
    to: String,
    subject: String,
    text: String,
    html: String,
}

#[derive(Clone, Default)]
struct RecordingMailer {
    sent: Arc<Mutex<Vec<SentMail>>>,
    fail: Arc<Mutex<bool>>,
    /// A connection that is not the request's: with it the mailer looks at what is saved at the
    /// moment a mail is handed over.
    probe: Arc<Mutex<Option<sqlx::PgPool>>>,
    /// For each mail sent, how many invite rows and `admin.invited` activity rows were already
    /// committed when it went out.
    saved_at_send: Arc<Mutex<Vec<(i64, i64)>>>,
}

impl RecordingMailer {
    fn count(&self) -> usize {
        self.sent.lock().expect("mail lock").len()
    }

    fn set_failing(&self, fail: bool) {
        *self.fail.lock().expect("mail lock") = fail;
    }

    fn last_to(&self, email: &str) -> Option<SentMail> {
        self.sent
            .lock()
            .expect("mail lock")
            .iter()
            .rev()
            .find(|m| m.to == email)
            .cloned()
    }

    /// The 43 character invite token in the newest mail to `email`.
    fn last_invite_token(&self, email: &str) -> String {
        let mail = self.last_to(email).expect("an invite mail was sent");
        let start = mail.text.find(INVITE_LINK).expect("an invite link") + INVITE_LINK.len();
        let token: String = mail.text[start..].chars().take(43).collect();
        assert_eq!(token.len(), 43, "token is 43 characters: {token}");
        assert!(token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
        token
    }
}

#[async_trait]
impl EmailSender for RecordingMailer {
    async fn send(
        &self,
        to: &str,
        subject: &str,
        html: &str,
        text: &str,
    ) -> Result<String, MailError> {
        let probe = self.probe.lock().expect("mail lock").clone();
        if let Some(pool) = probe {
            let invites: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_admin_invites")
                .fetch_one(&pool)
                .await
                .expect("count invites at send");
            let logged: i64 =
                sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'admin.invited'")
                    .fetch_one(&pool)
                    .await
                    .expect("count activity at send");
            self.saved_at_send
                .lock()
                .expect("mail lock")
                .push((invites, logged));
        }
        if *self.fail.lock().expect("mail lock") {
            return Err(MailError::Provider(500));
        }
        self.sent.lock().expect("mail lock").push(SentMail {
            to: to.to_owned(),
            subject: subject.to_owned(),
            text: text.to_owned(),
            html: html.to_owned(),
        });
        Ok("mail_test".to_owned())
    }
}

struct QuietCloser;

#[async_trait]
impl SocketCloser for QuietCloser {
    async fn close_device(&self, _pubkey_hex: &str) -> CloseOutcome {
        CloseOutcome {
            closed: 0,
            others_told: true,
        }
    }
}

/// A clock the test moves.
#[derive(Clone)]
struct TestClock(Arc<Mutex<DateTime<Utc>>>);

impl TestClock {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(Utc::now())))
    }

    fn advance(&self, by: chrono::Duration) {
        let mut now = self.0.lock().expect("clock lock");
        *now += by;
    }
}

impl Clock for TestClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().expect("clock lock")
    }
}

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

/// An admin made for a test, with the device they sign requests with.
struct TestAdmin {
    id: Uuid,
    device: TestDevice,
}

struct InviteApp {
    db: TestDb,
    router: Router,
    mailer: RecordingMailer,
    clock: TestClock,
    /// The Everything admin (test admin `ada`).
    ada: TestAdmin,
}

fn sha(text: &str) -> [u8; 32] {
    Sha256::digest(text.as_bytes()).into()
}

impl InviteApp {
    async fn new() -> Self {
        Self::on(TestDb::new().await).await
    }

    async fn on(db: TestDb) -> Self {
        let redis = deadpool_redis::Config::from_url(redis_url())
            .create_pool(Some(deadpool_redis::Runtime::Tokio1))
            .expect("redis pool");
        let mailer = RecordingMailer::default();
        let clock = TestClock::new();
        let auth = Arc::new(SsAuth {
            pool: db.app.clone(),
            redis: redis.clone(),
            limiter: Arc::new(buzz_pubsub::rate_limiter::RedisRateLimiter::new(
                redis.clone(),
            )),
            replay: Arc::new(buzz_pubsub::RedisNip98ReplayGuard::new(redis.clone())),
            mailer: Arc::new(mailer.clone()),
            closer: Arc::new(QuietCloser),
            origin: Some(ORIGIN.to_owned()),
            hash_key: Some(rand::random::<[u8; 32]>()),
            link_ttl: Duration::from_secs(15 * 60),
            delivery: Delivery::Inline,
            connections: crate::ss::connections::ConnectionsState::new(
                db.app.clone(),
                None,
                Arc::new(crate::ss::connections::Checks::new()),
            ),
            clock: Arc::new(clock.clone()),
            relay_clock: Arc::new(buzz_core::ss::clock::SystemClock),
        });
        let router = routes(auth);
        let ada = Self::make_admin(&db, "ada@example.test", "Ada", Role::Everything).await;
        Self {
            db,
            router,
            mailer,
            clock,
            ada,
        }
    }

    async fn make_admin(db: &TestDb, email: &str, name: &str, role: Role) -> TestAdmin {
        let mut conn = db.app.acquire().await.expect("acquire");
        let id = buzz_db::ss_admins::insert(&mut conn, email, name, role.as_str(), None)
            .await
            .expect("insert the test admin");
        let device = TestDevice::new();
        sqlx::query(
            "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform) \
             VALUES ($1, $2, 'Test laptop', 'macos')",
        )
        .bind(device.pubkey())
        .bind(id)
        .execute(&mut *conn)
        .await
        .expect("insert the test device");
        TestAdmin { id, device }
    }

    async fn admin(&self, role: Role) -> TestAdmin {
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
    ) -> TestResponse {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(auth) = auth {
            request = request.header("authorization", auth);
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
        let bytes = to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("read the body");
        TestResponse {
            status,
            body: bytes.to_vec(),
        }
    }

    async fn post(&self, uri: &str, body: Value) -> TestResponse {
        self.send(Method::POST, uri, Some(body.to_string()), None)
            .await
    }

    async fn get(&self, uri: &str) -> TestResponse {
        self.send(Method::GET, uri, None, None).await
    }

    fn nip98(&self, device: &TestDevice, method: &str, uri: &str, body: Option<&str>) -> String {
        let mut tags = vec![
            Tag::parse(["u", &format!("{ORIGIN}{uri}")]).expect("u tag"),
            Tag::parse(["method", method]).expect("method tag"),
            Tag::parse(["nonce", &Uuid::new_v4().simple().to_string()]).expect("nonce tag"),
        ];
        if let Some(body) = body {
            tags.push(Tag::parse(["payload", &hex::encode(sha(body))]).expect("payload tag"));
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

    async fn signed_post(&self, admin: &TestAdmin, uri: &str, body: Value) -> TestResponse {
        let text = body.to_string();
        let auth = self.nip98(&admin.device, "POST", uri, Some(&text));
        self.send(Method::POST, uri, Some(text), Some(auth)).await
    }

    async fn signed_get(&self, device: &TestDevice, uri: &str) -> TestResponse {
        let auth = self.nip98(device, "GET", uri, None);
        self.send(Method::GET, uri, None, Some(auth)).await
    }

    // ---- steps ------------------------------------------------------------------------------

    async fn invite(&self, by: &TestAdmin, email: &str, role: &str) -> TestResponse {
        self.invite_with(
            by,
            json!({"email": email, "role": role, "name": "Edmund M."}),
        )
        .await
    }

    async fn invite_with(&self, by: &TestAdmin, body: Value) -> TestResponse {
        self.signed_post(by, "/api/ss/admins/invites", body).await
    }

    fn exchange_body(token: &str, device: &TestDevice, extra: Value) -> Value {
        let digest = sha(&format!("{INVITE_SIGNATURE_PREFIX}{token}"));
        let mut body = json!({
            "inviteToken": token,
            "devicePubkey": device.pubkey(),
            "deviceName": "Invitee laptop",
            "platform": "windows",
            "signature": device
                .keys
                .sign_schnorr(&Message::from_digest(digest))
                .to_string(),
        });
        for (key, value) in extra.as_object().expect("extra is an object") {
            body[key] = value.clone();
        }
        body
    }

    async fn exchange_invite(
        &self,
        token: &str,
        device: &TestDevice,
        extra: Value,
    ) -> TestResponse {
        self.post(
            "/api/ss/auth/exchange",
            Self::exchange_body(token, device, extra),
        )
        .await
    }

    /// Invite `email` as `role` by Ada and return the token from the mail.
    async fn invited_token(&self, email: &str, role: &str) -> String {
        let res = self.invite(&self.ada, email, role).await;
        assert_eq!(res.status(), 201, "{}", res.text());
        self.mailer.last_invite_token(email)
    }

    /// Activity actions, oldest first.
    async fn activity_actions(&self) -> Vec<String> {
        let page = activity::page(&self.db.app, Filter::default(), None, 200)
            .await
            .expect("read the activity log");
        let mut actions: Vec<String> = page.rows.into_iter().map(|r| r.action).collect();
        actions.reverse();
        actions
    }

    async fn invite_row(&self, email: &str) -> (Option<DateTime<Utc>>, DateTime<Utc>) {
        sqlx::query_as("SELECT accepted_at, expires_at FROM ss_admin_invites WHERE email = $1")
            .bind(email)
            .fetch_one(&self.db.owner)
            .await
            .expect("the invite row")
    }

    async fn admin_count(&self, email: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM ss_admins WHERE email = $1")
            .bind(email)
            .fetch_one(&self.db.owner)
            .await
            .expect("count admins")
    }
}

// ---- the brief's tests --------------------------------------------------------------------------

/// An Everything admin invites; the person accepts in the app; they are an admin with the role,
/// a signed-in device and a name and cell; the link works once.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn invite_then_accept_signs_in() {
    let t = InviteApp::new().await;
    let res = t.invite(&t.ada, "edmund@example.test", "run_the_day").await;
    assert_eq!(res.status(), 201, "{}", res.text());
    assert_eq!(res.json()["email"], "edmund@example.test");
    assert_eq!(res.json()["name"], "Edmund M.");
    assert_eq!(res.json()["role"], "run_the_day");
    let tok = t.mailer.last_invite_token("edmund@example.test");
    let mail = t.mailer.last_to("edmund@example.test").expect("the mail");
    assert!(mail.text.contains(&format!("{ORIGIN}/auth/invite?t={tok}")));
    assert!(mail.html.contains(&format!("{ORIGIN}/auth/invite?t={tok}")));
    assert_eq!(mail.subject, "Ada invited you to run Signal Story");
    assert!(mail.text.contains("This invite works for 7 days."));
    assert!(mail.html.contains("Accept invite"));

    let device_b = TestDevice::new();
    let res = t
        .exchange_invite(
            &tok,
            &device_b,
            json!({"name": "Test Invitee", "cell": "0725550164"}),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    assert_eq!(res.json()["role"], "run_the_day");
    let admin_id: Uuid = res.json()["adminId"]
        .as_str()
        .expect("an admin id")
        .parse()
        .expect("a uuid");

    // The admin exists with what they typed, created by the inviter.
    let (name, cell, role, status, created_by): (String, Option<String>, String, String, Uuid) =
        sqlx::query_as("SELECT name, cell, role, status, created_by FROM ss_admins WHERE id = $1")
            .bind(admin_id)
            .fetch_one(&t.db.owner)
            .await
            .expect("the new admin");
    assert_eq!(
        (
            name.as_str(),
            cell.as_deref(),
            role.as_str(),
            status.as_str()
        ),
        ("Test Invitee", Some("0725550164"), "run_the_day", "active")
    );
    assert_eq!(created_by, t.ada.id);
    assert!(t.invite_row("edmund@example.test").await.0.is_some());

    // The registered device now signs requests as that admin, with the invited role.
    let me = t.signed_get(&device_b, "/api/ss/me").await;
    assert_eq!(me.status(), 200, "{}", me.text());
    assert_eq!(me.json()["email"], "edmund@example.test");
    assert_eq!(me.json()["role"], "run_the_day");

    // The invite works once: another computer cannot use it.
    let device_c = TestDevice::new();
    let again = t
        .exchange_invite(&tok, &device_c, json!({"name": "x"}))
        .await;
    assert_eq!(again.status(), 401);
    assert_eq!(again.error().as_deref(), Some("link_used_or_expired"));
    assert_eq!(t.admin_count("edmund@example.test").await, 1);

    assert_eq!(
        t.activity_actions().await[..2],
        ["admin.invited", "admin.invite_accepted"]
    );
}

/// An invite is good for 7 days and not an hour more.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn invite_expires_after_7_days() {
    let t = InviteApp::new().await;
    let tok = t.invited_token("late@example.test", "run_the_day").await;
    let (_, expires_at) = t.invite_row("late@example.test").await;
    let lifetime = expires_at - t.clock.now();
    assert!(
        (lifetime - chrono::Duration::days(7)).abs() < chrono::Duration::seconds(1),
        "expires 7 days out, got {lifetime}"
    );

    // Day 6: still good, and previewing does not spend it.
    t.clock.advance(chrono::Duration::days(6));
    let preview = t
        .post("/api/ss/auth/invite/preview", json!({"inviteToken": tok}))
        .await;
    assert_eq!(preview.status(), 200, "{}", preview.text());

    // Day 8: gone, for the preview and for the exchange.
    t.clock.advance(chrono::Duration::days(2));
    let preview = t
        .post("/api/ss/auth/invite/preview", json!({"inviteToken": tok}))
        .await;
    assert_eq!(preview.status(), 401);
    assert_eq!(preview.error().as_deref(), Some("link_used_or_expired"));
    let res = t
        .exchange_invite(&tok, &TestDevice::new(), json!({"name": "Late"}))
        .await;
    assert_eq!(res.status(), 401);
    assert_eq!(res.error().as_deref(), Some("link_used_or_expired"));
    assert_eq!(t.admin_count("late@example.test").await, 0);
}

/// Only an admin who may invite can: see money and run the day get 403, nothing is mailed or saved.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn see_money_admin_cannot_invite() {
    let t = InviteApp::new().await;
    for role in [Role::SeeMoney, Role::RunTheDay] {
        let admin = t.admin(role).await;
        let res = t.invite(&admin, "nope@example.test", "everything").await;
        assert_eq!(res.status(), 403, "{role:?}");
        assert_eq!(res.error().as_deref(), Some("not_allowed"));
    }
    assert_eq!(t.mailer.count(), 0);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_admin_invites")
        .fetch_one(&t.db.owner)
        .await
        .expect("count");
    assert_eq!(rows, 0);
    assert!(t.activity_actions().await.is_empty());

    // Not signed in at all is a 401, not a 403.
    let res = t
        .post(
            "/api/ss/admins/invites",
            json!({"email": "x@example.test", "role": "see_money", "name": "X"}),
        )
        .await;
    assert_eq!(res.status(), 401);
}

// ---- security shape -----------------------------------------------------------------------------

/// A mail scanner that opens the link page cannot spend the invite: the page never reads the
/// database, and the invite is still good afterwards.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn opening_the_invite_page_does_not_spend_the_invite() {
    let t = InviteApp::new().await;
    let tok = t.invited_token("scan@example.test", "see_money").await;
    for _ in 0..3 {
        let page = t.get(&format!("/auth/invite?t={tok}")).await;
        assert_eq!(page.status(), 200);
        assert!(page
            .text()
            .contains(&format!("href=\"signalstory://auth?invite={tok}\"")));
    }
    assert!(t.invite_row("scan@example.test").await.0.is_none());
    let res = t
        .exchange_invite(&tok, &TestDevice::new(), json!({"name": "Scan"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
}

/// Two computers accepting the same invite at once: exactly one gets in.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_accepts_at_once_let_exactly_one_in() {
    let t = InviteApp::new().await;
    let tok = t.invited_token("race@example.test", "run_the_day").await;
    let (a, b) = (TestDevice::new(), TestDevice::new());
    let (ra, rb) = tokio::join!(
        t.exchange_invite(&tok, &a, json!({"name": "Race A"})),
        t.exchange_invite(&tok, &b, json!({"name": "Race B"})),
    );
    let mut statuses = [ra.status(), rb.status()];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 401], "{} / {}", ra.text(), rb.text());
    assert_eq!(t.admin_count("race@example.test").await, 1);
    let devices: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_admin_devices WHERE name = $1")
        .bind("Invitee laptop")
        .fetch_one(&t.db.owner)
        .await
        .expect("count devices");
    assert_eq!(devices, 1);
}

/// The database keeps a keyed hash, never the token; the activity log never holds it either.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_token_is_never_stored() {
    let t = InviteApp::new().await;
    let tok = t.invited_token("hash@example.test", "run_the_day").await;
    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT token_hash FROM ss_admin_invites WHERE email = $1")
            .bind("hash@example.test")
            .fetch_one(&t.db.owner)
            .await
            .expect("the hash");
    assert_eq!(stored.len(), 32);
    assert_ne!(stored, sha(&tok).to_vec(), "a keyed hash, not a plain one");
    assert!(!hex::encode(&stored).contains(&tok));
    t.exchange_invite(&tok, &TestDevice::new(), json!({"name": "Hash"}))
        .await;
    let page = activity::page(&t.db.app, Filter::default(), None, 50)
        .await
        .expect("activity");
    for row in page.rows {
        assert!(
            !row.details.to_string().contains(&tok),
            "the token is not in {}",
            row.action
        );
    }
}

/// A wrong signature does not spend a good invite, and a sign-in signature is not an invite one.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_wrong_signature_does_not_spend_the_invite() {
    let t = InviteApp::new().await;
    let tok = t.invited_token("sig@example.test", "run_the_day").await;
    let device = TestDevice::new();

    let mut forged = InviteApp::exchange_body(&tok, &device, json!({"name": "Sig"}));
    forged["signature"] = json!("0".repeat(128));
    let res = t.post("/api/ss/auth/exchange", forged).await;
    assert_eq!(res.status(), 401);
    assert_eq!(res.error().as_deref(), Some("bad_signature"));

    // The signature the app makes for a SIGN-IN link, reused on an invite.
    let digest = sha(&format!("signalstory-auth:{tok}"));
    let mut wrong_prefix = InviteApp::exchange_body(&tok, &device, json!({"name": "Sig"}));
    wrong_prefix["signature"] = json!(device
        .keys
        .sign_schnorr(&Message::from_digest(digest))
        .to_string());
    let res = t.post("/api/ss/auth/exchange", wrong_prefix).await;
    assert_eq!(res.status(), 401);
    assert_eq!(res.error().as_deref(), Some("bad_signature"));

    assert!(t.invite_row("sig@example.test").await.0.is_none());
    let res = t
        .exchange_invite(&tok, &device, json!({"name": "Sig"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
}

/// An invite is only good while the admin who sent it is still active and may still invite.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_invite_dies_with_the_admin_who_sent_it() {
    let t = InviteApp::new().await;
    let boss = t.admin(Role::Everything).await;
    let res = t.invite(&boss, "orphan@example.test", "run_the_day").await;
    assert_eq!(res.status(), 201, "{}", res.text());
    let tok = t.mailer.last_invite_token("orphan@example.test");

    sqlx::query("UPDATE ss_admins SET status = 'removed' WHERE id = $1")
        .bind(boss.id)
        .execute(&t.db.owner)
        .await
        .expect("remove the inviter");
    let preview = t
        .post("/api/ss/auth/invite/preview", json!({"inviteToken": tok}))
        .await;
    assert_eq!(preview.status(), 401);
    let res = t
        .exchange_invite(&tok, &TestDevice::new(), json!({"name": "Orphan"}))
        .await;
    assert_eq!(res.status(), 401);
    assert_eq!(res.error().as_deref(), Some("link_used_or_expired"));
    assert_eq!(t.admin_count("orphan@example.test").await, 0);
    assert!(
        t.invite_row("orphan@example.test").await.0.is_none(),
        "a refused accept leaves the row as it was"
    );

    // A demoted inviter loses the right to have their invites accepted, too.
    let boss2 = t.admin(Role::Everything).await;
    t.invite(&boss2, "demoted@example.test", "run_the_day")
        .await;
    let tok = t.mailer.last_invite_token("demoted@example.test");
    sqlx::query("UPDATE ss_admins SET role = 'run_the_day' WHERE id = $1")
        .bind(boss2.id)
        .execute(&t.db.owner)
        .await
        .expect("demote the inviter");
    let preview = t
        .post("/api/ss/auth/invite/preview", json!({"inviteToken": tok}))
        .await;
    assert_eq!(
        preview.status(),
        401,
        "the preview shows the expired card, not a good invite: {}",
        preview.text()
    );
    assert_eq!(preview.error().as_deref(), Some("link_used_or_expired"));
    let res = t
        .exchange_invite(&tok, &TestDevice::new(), json!({"name": "Demoted"}))
        .await;
    assert_eq!(res.status(), 401);
    assert_eq!(t.admin_count("demoted@example.test").await, 0);
}

/// A person who joins without typing a name gets the name the inviting admin typed; one who types
/// a name keeps their own.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_name_comes_from_the_invite_unless_the_person_corrects_it() {
    let t = InviteApp::new().await;
    let tok = t.invited_token("noname@example.test", "run_the_day").await;
    let res = t.exchange_invite(&tok, &TestDevice::new(), json!({})).await;
    assert_eq!(res.status(), 200, "{}", res.text());
    let name: String = sqlx::query_scalar("SELECT name FROM ss_admins WHERE email = $1")
        .bind("noname@example.test")
        .fetch_one(&t.db.owner)
        .await
        .expect("the admin");
    assert_eq!(name, "Edmund M.", "the name typed on the invite");

    // An invite made before migration 1008 has no name: with none typed, the accept is refused
    // and the invite stays unspent.
    let tok = t.invited_token("legacy@example.test", "see_money").await;
    sqlx::query("UPDATE ss_admin_invites SET name = NULL WHERE email = $1")
        .bind("legacy@example.test")
        .execute(&t.db.owner)
        .await
        .expect("clear the name");
    let res = t.exchange_invite(&tok, &TestDevice::new(), json!({})).await;
    assert_eq!(res.status(), 400);
    assert_eq!(res.error().as_deref(), Some("invalid_field"));
    assert!(t.invite_row("legacy@example.test").await.0.is_none());
    let res = t
        .exchange_invite(&tok, &TestDevice::new(), json!({"name": "Typed Now"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
}

/// The inviting admin picks how long the invite works: 1 to 30 whole days, 7 when left out.
/// Outside that, or not a whole number, is a 400 `invalid_days` and nothing is saved or mailed.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_invite_works_for_the_days_picked_from_1_to_30() {
    let t = InviteApp::new().await;
    let invite = |email: &str, days: Value| json!({"email": email, "role": "see_money", "name": "Days", "days": days});

    // The bounds are refused, with a field error, and nothing is mailed or saved.
    for (i, days) in [
        json!(0),
        json!(31),
        json!(-1),
        json!(1000),
        json!(3.5),
        json!("7"),
        json!(true),
    ]
    .into_iter()
    .enumerate()
    {
        let res = t
            .invite_with(
                &t.ada,
                invite(&format!("bad{i}@example.test"), days.clone()),
            )
            .await;
        assert_eq!(res.status(), 400, "{days}");
        assert_eq!(res.error().as_deref(), Some("invalid_days"), "{days}");
    }
    assert_eq!(t.mailer.count(), 0);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_admin_invites")
        .fetch_one(&t.db.owner)
        .await
        .expect("count");
    assert_eq!(rows, 0);

    // 1 day: works at 23 hours, gone at 25.
    let res = t
        .invite_with(&t.ada, invite("one@example.test", json!(1)))
        .await;
    assert_eq!(res.status(), 201, "{}", res.text());
    let tok = t.mailer.last_invite_token("one@example.test");
    assert!(t
        .mailer
        .last_to("one@example.test")
        .expect("mail")
        .text
        .contains("This invite works for 1 day."));
    t.clock.advance(chrono::Duration::hours(23));
    let res = t
        .post("/api/ss/auth/invite/preview", json!({"inviteToken": tok}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    t.clock.advance(chrono::Duration::hours(2));
    let res = t.exchange_invite(&tok, &TestDevice::new(), json!({})).await;
    assert_eq!(res.status(), 401, "1 day is 1 day");

    // 30 days: works at day 29, gone at day 31.
    let res = t
        .invite_with(&t.ada, invite("thirty@example.test", json!(30)))
        .await;
    assert_eq!(res.status(), 201, "{}", res.text());
    let tok = t.mailer.last_invite_token("thirty@example.test");
    assert!(t
        .mailer
        .last_to("thirty@example.test")
        .expect("mail")
        .text
        .contains("This invite works for 30 days."));
    t.clock.advance(chrono::Duration::days(29));
    let res = t
        .post("/api/ss/auth/invite/preview", json!({"inviteToken": tok}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    t.clock.advance(chrono::Duration::days(2));
    let res = t.exchange_invite(&tok, &TestDevice::new(), json!({})).await;
    assert_eq!(res.status(), 401, "30 days is 30 days");

    // Left out or null is 7 days.
    for (i, body) in [
        json!({"email": "d1@example.test", "role": "see_money", "name": "D"}),
        json!({"email": "d2@example.test", "role": "see_money", "name": "D", "days": null}),
    ]
    .into_iter()
    .enumerate()
    {
        let res = t.invite_with(&t.ada, body).await;
        assert_eq!(res.status(), 201, "{}", res.text());
        let (_, expires_at) = t.invite_row(&format!("d{}@example.test", i + 1)).await;
        let lifetime = expires_at - t.clock.now();
        assert!(
            (lifetime - chrono::Duration::days(7)).abs() < chrono::Duration::seconds(1),
            "default is 7 days, got {lifetime}"
        );
    }
}

// ---- sending rules ------------------------------------------------------------------------------

/// Inviting an address that is already an admin is refused and mails nothing.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn inviting_an_admin_is_refused() {
    let t = InviteApp::new().await;
    let res = t.invite(&t.ada, "ADA@example.test", "see_money").await;
    assert_eq!(res.status(), 409);
    assert_eq!(res.error().as_deref(), Some("already_admin"));
    assert_eq!(t.mailer.count(), 0);
    assert!(t.activity_actions().await.is_empty());
}

/// A second invite inside 30 seconds is refused; later one replaces the first, whose token dies.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_second_invite_waits_30_seconds_and_replaces_the_first() {
    let t = InviteApp::new().await;
    let first = t.invited_token("twice@example.test", "see_money").await;
    let res = t.invite(&t.ada, "twice@example.test", "run_the_day").await;
    assert_eq!(res.status(), 429);
    assert_eq!(res.error().as_deref(), Some("too_soon"));
    assert_eq!(t.mailer.count(), 1);

    t.clock.advance(chrono::Duration::seconds(31));
    let second = t.invited_token("twice@example.test", "run_the_day").await;
    assert_ne!(first, second);
    assert_eq!(t.mailer.count(), 2);
    let res = t
        .exchange_invite(&first, &TestDevice::new(), json!({"name": "Twice"}))
        .await;
    assert_eq!(res.status(), 401, "the first invite was replaced");
    let res = t
        .exchange_invite(&second, &TestDevice::new(), json!({"name": "Twice"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    assert_eq!(res.json()["role"], "run_the_day", "the newest role wins");
}

/// Order one: the invite is saved and logged before the mail goes out, so a link in an inbox always
/// points at a saved invite (a commit that fails after the send can no longer leave a dead link).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_invite_is_saved_before_the_mail_goes_out() {
    let t = InviteApp::new().await;
    *t.mailer.probe.lock().expect("mail lock") = Some(t.db.owner.clone());
    let res = t.invite(&t.ada, "order@example.test", "run_the_day").await;
    assert_eq!(res.status(), 201, "{}", res.text());
    assert_eq!(t.mailer.count(), 1);
    assert_eq!(
        *t.mailer.saved_at_send.lock().expect("mail lock"),
        vec![(1, 1)],
        "the invite row and its activity entry were committed when the mail was handed over"
    );
    // And the link in that mail is good.
    let tok = t.mailer.last_invite_token("order@example.test");
    let preview = t
        .post("/api/ss/auth/invite/preview", json!({"inviteToken": tok}))
        .await;
    assert_eq!(preview.status(), 200, "{}", preview.text());
}

/// Order two: a mail that cannot be sent leaves the saved invite in place and says so, and a
/// second POST (the resend) works at once, makes a new token, and kills the one nobody received.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failed_mail_keeps_the_saved_invite_and_a_second_post_resends() {
    let t = InviteApp::new().await;
    t.mailer.set_failing(true);
    let res = t.invite(&t.ada, "flaky@example.test", "run_the_day").await;
    assert_eq!(res.status(), 502);
    assert_eq!(res.error().as_deref(), Some("mail_not_sent"));
    assert!(
        res.json()["message"]
            .as_str()
            .expect("a message")
            .contains("saved"),
        "the answer says the invite is saved: {}",
        res.text()
    );
    assert_eq!(t.mailer.count(), 0);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_admin_invites")
        .fetch_one(&t.db.owner)
        .await
        .expect("count");
    assert_eq!(rows, 1, "the invite stays saved");
    assert_eq!(t.activity_actions().await, vec!["admin.invited"]);
    let lost: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM ss_admin_invites")
        .fetch_one(&t.db.owner)
        .await
        .expect("the saved hash");

    t.mailer.set_failing(false);
    let res = t.invite(&t.ada, "flaky@example.test", "run_the_day").await;
    assert_eq!(res.status(), 201, "a resend at once: {}", res.text());
    assert_eq!(t.mailer.count(), 1);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_admin_invites")
        .fetch_one(&t.db.owner)
        .await
        .expect("count");
    assert_eq!(rows, 1, "still one invite for the address");
    let now: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM ss_admin_invites")
        .fetch_one(&t.db.owner)
        .await
        .expect("the new hash");
    assert_ne!(lost, now, "the resend made a new token");
    let tok = t.mailer.last_invite_token("flaky@example.test");
    let res = t
        .exchange_invite(&tok, &TestDevice::new(), json!({"name": "Flaky"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
}

/// Bad input is a 400 and changes nothing.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn bad_invites_and_bad_accepts_are_refused_without_a_trace() {
    let t = InviteApp::new().await;
    for (body, code) in [
        (
            json!({"email": "not an email", "role": "see_money", "name": "X"}),
            "invalid_email",
        ),
        (
            json!({"email": "x@example.test", "role": "owner", "name": "X"}),
            "unknown_role",
        ),
        (json!({"email": "x@example.test", "name": "X"}), "bad_body"),
        (
            json!({"email": "x@example.test", "role": "see_money"}),
            "bad_body",
        ),
        (
            json!({"email": "x@example.test", "role": "see_money", "name": "  "}),
            "invalid_field",
        ),
        (
            json!({"email": "x@example.test", "role": "see_money", "name": "n".repeat(101)}),
            "invalid_field",
        ),
    ] {
        let res = t.invite_with(&t.ada, body.clone()).await;
        assert_eq!(res.status(), 400, "{code} {body}");
        assert_eq!(res.error().as_deref(), Some(code));
    }
    assert_eq!(t.mailer.count(), 0);

    let tok = t.invited_token("fields@example.test", "run_the_day").await;
    for extra in [
        json!({"name": "   "}),
        json!({"name": "x".repeat(101)}),
        json!({"name": "Ok", "cell": "call me"}),
        json!({"name": "Ok", "cell": "1".repeat(33)}),
    ] {
        let res = t
            .exchange_invite(&tok, &TestDevice::new(), extra.clone())
            .await;
        assert_eq!(res.status(), 400, "{extra}");
        assert_eq!(res.error().as_deref(), Some("invalid_field"));
    }
    assert!(t.invite_row("fields@example.test").await.0.is_none());
    // A blank cell is no cell.
    let res = t
        .exchange_invite(
            &tok,
            &TestDevice::new(),
            json!({"name": "Ok", "cell": "  "}),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
}

// ---- accepting rules ----------------------------------------------------------------------------

/// A computer that is signed in as someone else cannot be taken over by an invite, and the invite
/// is not spent by the refusal.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_device_that_belongs_to_another_admin_keeps_the_invite_unspent() {
    let t = InviteApp::new().await;
    let tok = t.invited_token("dev@example.test", "run_the_day").await;
    let res = t
        .exchange_invite(&tok, &t.ada.device, json!({"name": "Dev"}))
        .await;
    assert_eq!(res.status(), 409);
    assert_eq!(res.error().as_deref(), Some("device_in_use"));
    assert_eq!(t.admin_count("dev@example.test").await, 0);
    assert!(t.invite_row("dev@example.test").await.0.is_none());
    let res = t
        .exchange_invite(&tok, &TestDevice::new(), json!({"name": "Dev"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
}

/// Someone who was removed can be invited back: same row, new role, signed in again.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_removed_admin_can_be_invited_back() {
    let t = InviteApp::new().await;
    let tok = t.invited_token("back@example.test", "see_money").await;
    let first = t
        .exchange_invite(&tok, &TestDevice::new(), json!({"name": "Back One"}))
        .await;
    assert_eq!(first.status(), 200, "{}", first.text());
    let admin_id = first.json()["adminId"].as_str().expect("id").to_owned();
    sqlx::query("UPDATE ss_admins SET status = 'removed' WHERE id = $1::uuid")
        .bind(&admin_id)
        .execute(&t.db.owner)
        .await
        .expect("remove them");

    t.clock.advance(chrono::Duration::minutes(5));
    let tok = t.invited_token("back@example.test", "run_the_day").await;
    let device = TestDevice::new();
    let second = t
        .exchange_invite(
            &tok,
            &device,
            json!({"name": "Back Two", "cell": "0825550101"}),
        )
        .await;
    assert_eq!(second.status(), 200, "{}", second.text());
    assert_eq!(second.json()["adminId"].as_str(), Some(admin_id.as_str()));
    let me = t.signed_get(&device, "/api/ss/me").await;
    assert_eq!(me.json()["role"], "run_the_day");
    assert_eq!(me.json()["name"], "Back Two");
    assert_eq!(t.admin_count("back@example.test").await, 1);
}

/// What the accept screen is told: who invited, the role. Strangers get nothing.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_preview_names_the_inviter_and_the_role() {
    let t = InviteApp::new().await;
    let tok = t.invited_token("view@example.test", "run_the_day").await;
    let res = t
        .post("/api/ss/auth/invite/preview", json!({"inviteToken": tok}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    assert_eq!(res.json()["inviterName"], "Ada");
    assert_eq!(res.json()["name"], "Edmund M.");
    assert_eq!(res.json()["role"], "run_the_day");
    assert_eq!(res.json()["email"], "view@example.test");
    for bad in [
        json!({"inviteToken": "x"}),
        json!({"inviteToken": "a".repeat(43)}),
    ] {
        let res = t.post("/api/ss/auth/invite/preview", bad).await;
        assert_eq!(res.status(), 401);
    }
}

// ---- cost shape ---------------------------------------------------------------------------------

fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

/// Every statement the invite routes run is an index lookup at ten times the size Signal Story
/// is expected to reach (the live tables will hold tens of rows): 10,000 admins and 100,000
/// invites. Run with `--nocapture` to print the plans and the times.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn every_invite_query_is_an_index_lookup_at_ten_times_the_size() {
    let db = TestDb::new().await;
    sqlx::raw_sql(
        "INSERT INTO ss_admins (email, name, role, status) \
           SELECT 'admin' || g || '@example.test', 'Admin ' || g, \
                  (ARRAY['everything','run_the_day','see_money'])[1 + g % 3], \
                  CASE WHEN g % 50 = 0 THEN 'removed' ELSE 'active' END \
           FROM generate_series(1, 10000) g; \
         INSERT INTO ss_admin_invites (email, role, token_hash, invited_by, expires_at, accepted_at) \
           SELECT 'invitee' || g || '@example.test', 'run_the_day', \
                  decode(md5(g::text) || md5(g::text || 'x'), 'hex'), \
                  (SELECT id FROM ss_admins ORDER BY email LIMIT 1), now() + interval '7 days', \
                  CASE WHEN g % 10 = 0 THEN now() END \
           FROM generate_series(1, 100000) g; \
         ANALYZE ss_admins; ANALYZE ss_admin_invites;",
    )
    .execute(&db.owner)
    .await
    .expect("seed ten times the live size");

    let (token_hash, email, inviter): (String, String, Uuid) = sqlx::query_as(
        "SELECT encode(i.token_hash, 'hex'), i.email, i.invited_by FROM ss_admin_invites i \
         WHERE i.accepted_at IS NULL ORDER BY i.email LIMIT 1 OFFSET 777",
    )
    .fetch_one(&db.owner)
    .await
    .expect("an invite");

    let mut tx = db.app.begin().await.expect("begin");
    let mut times = Vec::new();
    for (name, statement) in [
        (
            "upsert (new address)",
            "INSERT INTO ss_admin_invites (email, role, token_hash, invited_by, expires_at, created_at, name) \
             VALUES ('fresh@example.test', 'see_money', decode(repeat('ab', 32), 'hex'), \
                     (SELECT id FROM ss_admins ORDER BY id LIMIT 1), now() + interval '7 days', now(), 'Fresh') \
             ON CONFLICT (email) DO UPDATE SET token_hash = EXCLUDED.token_hash \
             WHERE ss_admin_invites.created_at <= now() - make_interval(secs => 30.0) \
             RETURNING id"
                .to_owned(),
        ),
        (
            "upsert (address already invited)",
            format!(
                "INSERT INTO ss_admin_invites (email, role, token_hash, invited_by, expires_at, created_at, name) \
                 VALUES ('{email}', 'see_money', decode(repeat('cd', 32), 'hex'), '{inviter}', \
                         now() + interval '7 days', now(), 'Again') \
                 ON CONFLICT (email) DO UPDATE SET token_hash = EXCLUDED.token_hash, \
                    name = EXCLUDED.name, \
                    accepted_at = NULL, created_at = EXCLUDED.created_at \
                 WHERE ss_admin_invites.created_at <= now() - make_interval(secs => 30.0) \
                 RETURNING id"
            ),
        ),
        (
            "spend",
            format!(
                "UPDATE ss_admin_invites SET accepted_at = now() \
                 WHERE token_hash = decode('{token_hash}', 'hex') AND accepted_at IS NULL \
                   AND expires_at > now() RETURNING id, email, role, invited_by, name"
            ),
        ),
        (
            "preview",
            format!(
                "SELECT i.email, i.role, a.name, i.name, i.expires_at \
                 FROM ss_admin_invites i JOIN ss_admins a ON a.id = i.invited_by \
                 WHERE i.token_hash = decode('{token_hash}', 'hex') AND i.accepted_at IS NULL \
                   AND i.expires_at > now() AND a.status = 'active'"
            ),
        ),
        (
            "status_by_email",
            "SELECT status FROM ss_admins WHERE email = lower('Admin777@Example.Test')".to_owned(),
        ),
        (
            "insert_invited (a removed admin comes back)",
            "INSERT INTO ss_admins (email, name, cell, role, created_by) \
             VALUES (lower('admin50@example.test'), 'Back', NULL, 'run_the_day', NULL) \
             ON CONFLICT (email) DO UPDATE SET status = 'active', name = EXCLUDED.name, \
                cell = EXCLUDED.cell, role = EXCLUDED.role, created_by = EXCLUDED.created_by \
             WHERE ss_admins.status = 'removed' RETURNING id"
                .to_owned(),
        ),
    ] {
        for _ in 0..2 {
            let _ = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
                "EXPLAIN (ANALYZE, BUFFERS) {statement}"
            )))
            .fetch_all(&mut *tx)
            .await
            .expect("explain");
        }
        let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {statement}"
        )))
        .fetch_all(&mut *tx)
        .await
        .expect("explain");
        let plan = lines.join("\n");
        eprintln!("---- {name}\n{plan}\n");
        assert!(!plan.contains("Seq Scan"), "{name} scans a table:\n{plan}");
        let ms = execution_ms(&plan);
        let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
        assert!(ms < time_bar, "{name} took {ms} ms (bar {time_bar} ms):\n{plan}");
        times.push((name, ms));
    }
    tx.rollback().await.expect("rollback");
    eprintln!("==== execution times at 10,000 admins / 100,000 invites");
    for (name, ms) in &times {
        eprintln!("{ms:>9.3} ms  {name}");
    }
}
