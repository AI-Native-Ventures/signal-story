//! Postgres-backed proofs for `GET /api/ss/home`.
//!
//! All `#[ignore = "requires Postgres"]`: the Postgres lane runs them with `--run-ignored
//! ignored-only` (the module name contains `postgres_tests`). Run locally with
//! `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`.
//!
//! The router under test is `ss::session::routes`, the same function the relay serves, with
//! real NIP-98 signed requests, the real device lookup and the restricted `ss_app` role. The
//! clock is fixed so the greeting and the date are exact.

use std::sync::Arc;

use async_trait::async_trait;
use axum::body::{to_bytes, Body};
use axum::http::{Method, Request};
use axum::Router;
use base64::Engine as _;
use buzz_core::ss::roles::Role;
use chrono::{DateTime, TimeZone, Utc};
use nostr::{EventBuilder, Keys, Kind, Tag};
use serde_json::Value;
use tower::ServiceExt;
use uuid::Uuid;

use super::email::{EmailSender, MailError};
use super::invites::Clock;
use super::session::{routes, CloseOutcome, Delivery, SocketCloser, SsAuth};
use super::test_support::TestDb;

const ORIGIN: &str = "https://api.canary.signalstory.co.za";

struct NoMail;

#[async_trait]
impl EmailSender for NoMail {
    async fn send(&self, _: &str, _: &str, _: &str, _: &str) -> Result<String, MailError> {
        Ok("unused".to_owned())
    }
}

struct NoSockets;

#[async_trait]
impl SocketCloser for NoSockets {
    async fn close_device(&self, _: &str) -> CloseOutcome {
        CloseOutcome {
            closed: 0,
            others_told: true,
        }
    }
}

struct FreshReplay;

impl buzz_auth::Nip98ReplayGuard for FreshReplay {
    fn try_mark_in_scope<'a>(
        &'a self,
        _scope: &'a str,
        _event_id: &'a nostr::EventId,
        _ttl_secs: u64,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<bool, buzz_auth::AuthError>> + Send + 'a>,
    > {
        Box::pin(async { Ok(true) })
    }
}

/// Always the same moment.
struct FixedClock(DateTime<Utc>);

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
}

impl buzz_core::ss::clock::Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
}

struct Device(Keys);

struct App {
    db: TestDb,
    router: Router,
}

impl App {
    /// `now` is the clock the relay reads.
    async fn new(now: DateTime<Utc>) -> Self {
        let db = TestDb::new().await;
        let redis = deadpool_redis::Config::from_url("redis://127.0.0.1:1")
            .create_pool(Some(deadpool_redis::Runtime::Tokio1))
            .expect("a lazy redis pool");
        let auth = Arc::new(SsAuth {
            pool: db.app.clone(),
            redis: redis.clone(),
            limiter: Arc::new(buzz_pubsub::rate_limiter::RedisRateLimiter::new(redis)),
            replay: Arc::new(FreshReplay),
            mailer: Arc::new(NoMail),
            closer: Arc::new(NoSockets),
            origin: Some(ORIGIN.to_owned()),
            hash_key: Some(rand::random::<[u8; 32]>()),
            link_ttl: std::time::Duration::from_secs(900),
            delivery: Delivery::Inline,
            connections: crate::ss::connections::ConnectionsState::new(
                db.app.clone(),
                None,
                Arc::new(crate::ss::connections::Checks::new()),
            ),
            clock: Arc::new(FixedClock(now)),
            relay_clock: Arc::new(FixedClock(now)),
        });
        Self {
            router: routes(auth),
            db,
        }
    }

    /// An admin with `role` and one signed-in device.
    async fn admin(&self, role: Role, name: &str) -> Device {
        let tag = Uuid::new_v4().simple().to_string();
        let mut conn = self.db.app.acquire().await.expect("acquire");
        let id = buzz_db::ss_admins::insert(
            &mut conn,
            &format!("admin-{}@example.test", &tag[..12]),
            name,
            role.as_str(),
            None,
        )
        .await
        .expect("insert the admin");
        drop(conn);
        let device = Device(Keys::generate());
        sqlx::query(
            "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform) \
             VALUES ($1, $2, 'Test laptop', 'macos')",
        )
        .bind(device.0.public_key().to_hex())
        .bind(id)
        .execute(&self.db.app)
        .await
        .expect("insert the device");
        device
    }

    fn nip98(device: &Device, uri: &str) -> String {
        let tags = vec![
            Tag::parse(["u", &format!("{ORIGIN}{uri}")]).expect("u tag"),
            Tag::parse(["method", "GET"]).expect("method tag"),
            Tag::parse(["nonce", &Uuid::new_v4().simple().to_string()]).expect("nonce tag"),
        ];
        let event = EventBuilder::new(Kind::HttpAuth, "")
            .tags(tags)
            .sign_with_keys(&device.0)
            .expect("sign NIP-98 event");
        let json = serde_json::to_string(&event).expect("event json");
        format!(
            "Nostr {}",
            base64::engine::general_purpose::STANDARD.encode(json.as_bytes())
        )
    }

    /// GET `/api/ss/home`, signed as `device` (or not signed at all).
    async fn home(&self, device: Option<&Device>) -> (u16, Value) {
        let uri = "/api/ss/home";
        let mut request = Request::builder().method(Method::GET).uri(uri);
        if let Some(device) = device {
            request = request.header("authorization", Self::nip98(device, uri));
        }
        let response = self
            .router
            .clone()
            .oneshot(request.body(Body::empty()).expect("build the request"))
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
}

/// 7 December 2026, 06:00 UTC: 08:00 in Johannesburg.
fn monday_morning() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 7, 6, 0, 0)
        .single()
        .expect("a valid time")
}

/// Guard: the route is mounted by `session::routes` and answers the signed-in admin.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn home_answers_the_signed_in_admin_with_zeros() {
    let app = App::new(monday_morning()).await;
    let ada = app.admin(Role::Everything, "Ada Lovelace").await;
    let (status, home) = app.home(Some(&ada)).await;
    assert_eq!(status, 200, "{home}");
    assert_eq!(home["firstName"], "Ada");
    assert_eq!(home["period"], "morning");
    assert_eq!(home["dateLabel"], "Monday 7 December");
    assert_eq!(home["needsCount"], 0);
    assert_eq!(home["clients"]["paying"], 0);
    assert_eq!(home["clients"]["goal"], 500);
    assert_eq!(home["money"]["monthlyCents"], 0);
    assert_eq!(home["pipeline"]["worthCents"], 0);
    assert_eq!(home["revenueChart"]["month"], "December");
    assert_eq!(
        home["revenueChart"]["points"].as_array().map(Vec::len),
        Some(7)
    );
    for list in ["needs", "comingUp", "newestClients"] {
        assert_eq!(home[list].as_array().map(Vec::len), Some(0), "{list}");
    }
    assert_eq!(
        home["entrepreneurs"]["rows"].as_array().map(Vec::len),
        Some(0)
    );
    assert!(home["sending"].is_null());
}

/// Guard: the greeting reads the clock in Johannesburg, not UTC.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn home_greets_by_johannesburg_time() {
    // 15:30 UTC is 17:30 in Johannesburg: still the afternoon.
    let afternoon = Utc
        .with_ymd_and_hms(2026, 12, 7, 15, 30, 0)
        .single()
        .expect("a valid time");
    let app = App::new(afternoon).await;
    let ada = app.admin(Role::Everything, "Ada").await;
    assert_eq!(app.home(Some(&ada)).await.1["period"], "afternoon");
    // 16:30 UTC is 18:30: evening.
    let evening = Utc
        .with_ymd_and_hms(2026, 12, 7, 16, 30, 0)
        .single()
        .expect("a valid time");
    let app = App::new(evening).await;
    let ada = app.admin(Role::Everything, "Ada").await;
    assert_eq!(app.home(Some(&ada)).await.1["period"], "evening");
}

/// Guard: money is left out for a role without `SeeRevenue`.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn home_sends_no_money_to_run_the_day() {
    let app = App::new(monday_morning()).await;
    let thabo = app.admin(Role::RunTheDay, "Thabo M.").await;
    let (status, home) = app.home(Some(&thabo)).await;
    assert_eq!(status, 200, "{home}");
    assert_eq!(home["firstName"], "Thabo");
    for null in ["money", "revenueChart", "addOns"] {
        assert!(home[null].is_null(), "{null} must be null: {home}");
    }
    assert!(home["pipeline"]["worthCents"].is_null());
    assert!(home["pipeline"]["expectedCents"].is_null());
    assert!(home["entrepreneurs"]["owedCents"].is_null());
    // The count of pipeline owners is not money: it stays.
    assert_eq!(home["pipeline"]["count"], 0);
}

/// Guard: `require(SeeHomePipelineNeeds)`: See money may not open Home. Nobody signed in gets 401.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn home_refuses_see_money_and_the_signed_out() {
    let app = App::new(monday_morning()).await;
    let grace = app.admin(Role::SeeMoney, "Grace").await;
    let (status, body) = app.home(Some(&grace)).await;
    assert_eq!(status, 403);
    assert_eq!(body["error"], "not_allowed");
    let (status, _) = app.home(None).await;
    assert_eq!(status, 401);
}

fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

/// Cost shape: Home's only Phase 1 query is the admin's own row by primary key. At ten times the
/// expected size (10,000 admins) it must be an index lookup, never a scan, and finish in well
/// under a second. Run with `--nocapture` to print the plan.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn home_query_is_a_primary_key_lookup_at_ten_times_the_size() {
    let db = TestDb::new().await;
    sqlx::raw_sql(
        "INSERT INTO ss_admins (email, name, role, status) \
         SELECT 'admin' || g || '@example.test', 'Admin ' || g, 'everything', 'active' \
         FROM generate_series(1, 10000) g",
    )
    .execute(&db.owner)
    .await
    .expect("seed 10,000 admins");
    sqlx::raw_sql("ANALYZE ss_admins")
        .execute(&db.owner)
        .await
        .expect("analyze");
    let id: Uuid =
        sqlx::query_scalar("SELECT id FROM ss_admins WHERE email = 'admin5000@example.test'")
            .fetch_one(&db.owner)
            .await
            .expect("an admin");
    // The production string itself, with the id bound as the route binds it.
    let statement = format!("EXPLAIN (ANALYZE, BUFFERS) {}", super::home::ADMIN_NAME_SQL);
    let explain = || async {
        sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(statement.clone()))
            .bind(id)
            .fetch_all(&db.owner)
            .await
            .expect("explain")
    };
    // The first run warms the cache; the second is the one that counts.
    let _ = explain().await;
    let plan = explain().await.join("\n");
    eprintln!("---- home admin lookup\n{plan}\n");
    assert!(
        !plan.contains("Seq Scan"),
        "the lookup scans the table:\n{plan}"
    );
    let ms = execution_ms(&plan);
    let time_bar = crate::ss::perf_bar::time_bar_ms(50.0);
    assert!(
        ms < time_bar,
        "the lookup took {ms} ms (bar {time_bar} ms):\n{plan}"
    );
}
