//! Postgres backed proofs for computers, heartbeats, the offline alert and the agents' home.
//!
//! All `#[ignore = "requires Postgres"]` like the other Signal Story database tests: the Postgres
//! lane runs them with `--run-ignored ignored-only`. Run locally with `BUZZ_TEST_DATABASE_URL` set
//! and `--run-ignored all`.
//!
//! The router under test is `ss::session::routes`, the same function the relay serves, with real
//! NIP-98 signed requests, the real device lookup and the restricted `ss_app` database role. Only
//! the mailer, the socket closer and the replay guard (Redis) are stand-ins, and none of them is
//! touched by these routes. Every computer is a real device key signed in as an admin.

use std::sync::Arc;

use async_trait::async_trait;
use axum::body::{to_bytes, Body};
use axum::http::{Method, Request};
use axum::Router;
use base64::Engine as _;
use buzz_core::ss::roles::Role;
use nostr::{EventBuilder, Keys, Kind, Tag};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

use super::computers::{run_offline_check, OfflineCheck};
use super::email::{EmailSender, MailError};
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

/// A device key signed in as an admin: one computer's key.
#[derive(Clone)]
struct Device {
    keys: Keys,
}

impl Device {
    fn pubkey(&self) -> String {
        self.keys.public_key().to_hex()
    }
}

struct Reply {
    status: u16,
    body: Vec<u8>,
}

impl Reply {
    fn status(&self) -> u16 {
        self.status
    }
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
    fn error(&self) -> Option<String> {
        self.json()["error"].as_str().map(str::to_owned)
    }
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// One computer as the tests hold it: its id and the device that is it.
#[derive(Clone)]
struct Computer {
    id: String,
    device: Device,
}

struct App {
    db: TestDb,
    router: Router,
    ada: Uuid,
    /// The office Mac mini's device and the laptop's device, both signed in as ada.
    dev_mac: Device,
    dev_laptop: Device,
}

impl App {
    async fn new() -> Self {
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
            clock: Arc::new(super::invites::SystemClock),
            relay_clock: Arc::new(buzz_core::ss::clock::SystemClock),
        });
        let router = routes(auth);
        let mut conn = db.app.acquire().await.expect("acquire");
        let ada = buzz_db::ss_admins::insert(
            &mut conn,
            "ada@example.test",
            "Ada",
            Role::Everything.as_str(),
            None,
        )
        .await
        .expect("insert ada");
        for (slug, cap) in super::admins::AGENT_SEED {
            buzz_db::ss_admins::insert_agent(&mut conn, slug, ada, cap)
                .await
                .expect("seed the agents");
        }
        drop(conn);
        let app = Self {
            db,
            router,
            ada,
            dev_mac: Device {
                keys: Keys::generate(),
            },
            dev_laptop: Device {
                keys: Keys::generate(),
            },
        };
        app.sign_in(&app.dev_mac, app.ada, "Office Mac mini").await;
        app.sign_in(&app.dev_laptop, app.ada, "Laptop").await;
        app
    }

    /// Put a device key into `ss_admin_devices` for `admin`, as the sign-in exchange does.
    async fn sign_in(&self, device: &Device, admin: Uuid, name: &str) {
        sqlx::query(
            "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform) \
             VALUES ($1, $2, $3, 'macos')",
        )
        .bind(device.pubkey())
        .bind(admin)
        .bind(name)
        .execute(&self.db.app)
        .await
        .expect("insert the device");
    }

    /// Another admin with `role` and one signed-in device.
    async fn other_admin(&self, role: Role) -> Device {
        let tag = Uuid::new_v4().simple().to_string();
        let mut conn = self.db.app.acquire().await.expect("acquire");
        let id = buzz_db::ss_admins::insert(
            &mut conn,
            &format!("admin-{}@example.test", &tag[..12]),
            "Test admin",
            role.as_str(),
            None,
        )
        .await
        .expect("insert the admin");
        drop(conn);
        let device = Device {
            keys: Keys::generate(),
        };
        self.sign_in(&device, id, "Test laptop").await;
        device
    }

    fn nip98(device: &Device, method: &str, uri: &str, body: Option<&str>) -> String {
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

    async fn send(
        &self,
        device: Option<&Device>,
        method: Method,
        uri: &str,
        body: Option<String>,
    ) -> Reply {
        let mut request = Request::builder().method(method.clone()).uri(uri);
        if let Some(device) = device {
            request = request.header(
                "authorization",
                Self::nip98(device, method.as_str(), uri, body.as_deref()),
            );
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
        Reply {
            status,
            body: bytes.to_vec(),
        }
    }

    async fn get(&self, device: &Device, uri: &str) -> Reply {
        self.send(Some(device), Method::GET, uri, None).await
    }

    async fn post(&self, device: &Device, uri: &str, body: Value) -> Reply {
        self.send(Some(device), Method::POST, uri, Some(body.to_string()))
            .await
    }

    async fn patch(&self, device: &Device, uri: &str, body: Value) -> Reply {
        self.send(Some(device), Method::PATCH, uri, Some(body.to_string()))
            .await
    }

    async fn put(&self, device: &Device, uri: &str, body: Value) -> Reply {
        self.send(Some(device), Method::PUT, uri, Some(body.to_string()))
            .await
    }

    // ---- the vocabulary the brief's tests use ----------------------------------------------

    /// Link `device` as a computer called `name`. Panics unless it works.
    async fn register_computer(&self, device: &Device, name: &str) -> Computer {
        let res = self
            .post(
                device,
                "/api/ss/computers",
                json!({"name": name, "platform": "macos", "appVersion": "0.1.0"}),
            )
            .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        Computer {
            id: res.json()["id"].as_str().expect("an id").to_owned(),
            device: device.clone(),
        }
    }

    async fn set_home(&self, computer: &Computer) -> Reply {
        self.post(
            &self.dev_mac,
            "/api/ss/agents/home",
            json!({"computerId": computer.id}),
        )
        .await
    }

    async fn computers(&self) -> Value {
        let res = self.get(&self.dev_mac, "/api/ss/computers").await;
        assert_eq!(res.status(), 200, "{}", res.text());
        res.json()
    }

    fn by_name(list: &Value, name: &str) -> Value {
        list["computers"]
            .as_array()
            .expect("a computers array")
            .iter()
            .find(|c| c["name"] == name)
            .unwrap_or_else(|| panic!("no computer named {name}"))
            .clone()
    }

    fn by_id(list: &Value, id: &str) -> Value {
        list["computers"]
            .as_array()
            .expect("a computers array")
            .iter()
            .find(|c| c["id"] == id)
            .unwrap_or_else(|| panic!("no computer {id}"))
            .clone()
    }

    fn heartbeat_body() -> Value {
        json!({
            "appVersion": "0.1.1",
            "buildsFolder": "/Users/test/SignalStory/builds",
            "buildsFolderBytes": 123456,
        })
    }

    async fn heartbeat(&self, computer: &Computer) -> Reply {
        self.post(
            &computer.device,
            &format!("/api/ss/computers/{}/heartbeat", computer.id),
            Self::heartbeat_body(),
        )
        .await
    }

    /// Pretend the computer's last heartbeat was `secs` seconds ago.
    async fn age_heartbeat(&self, computer: &Computer, secs: i64) {
        sqlx::query(
            "UPDATE ss_computers SET last_heartbeat_at = now() - $2 * interval '1 second' \
             WHERE id = $1::uuid",
        )
        .bind(&computer.id)
        .bind(secs)
        .execute(&self.db.owner)
        .await
        .expect("age the heartbeat");
    }

    /// Insert `n` computers (each with its own device) older than any computer linked through
    /// the routes, oldest first. Returns their ids in that order.
    async fn seed_computers(&self, n: i32) -> Vec<Uuid> {
        sqlx::query(
            "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform) \
             SELECT 'f' || lpad(to_hex(g), 63, '0'), $1, 'Seed ' || g, 'macos' \
             FROM generate_series(1, $2) g",
        )
        .bind(self.ada)
        .bind(n)
        .execute(&self.db.owner)
        .await
        .expect("seed devices");
        sqlx::query_scalar(
            "INSERT INTO ss_computers (device_pubkey, name, platform, app_version, linked_by, created_at) \
             SELECT 'f' || lpad(to_hex(g), 63, '0'), 'Seed ' || g, 'macos', '0.1.0', $1, \
                    now() - ($2 - g + 1) * interval '1 minute' \
             FROM generate_series(1, $2) g \
             ORDER BY g \
             RETURNING id",
        )
        .bind(self.ada)
        .bind(n)
        .fetch_all(&self.db.owner)
        .await
        .expect("seed computers")
    }

    async fn run_scheduler_tick(&self) -> OfflineCheck {
        run_offline_check(&self.db.app)
            .await
            .expect("the check runs")
    }

    /// Every alert of `kind`, newest first, as `(target, cleared)`.
    async fn alerts(&self, kind: &str) -> Vec<(String, bool)> {
        sqlx::query_as(
            "SELECT target, cleared_at IS NOT NULL FROM ss_alerts WHERE kind = $1 \
             ORDER BY created_at DESC, id",
        )
        .bind(kind)
        .fetch_all(&self.db.owner)
        .await
        .expect("read alerts")
    }

    async fn activity_actions(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT action FROM audit_log WHERE actor_kind IS NOT NULL ORDER BY id")
            .fetch_all(&self.db.owner)
            .await
            .expect("read activity")
    }
}

// ---- the brief's tests --------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn first_computer_becomes_home_second_stands_by() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let laptop = t
        .register_computer(&t.dev_laptop, "Ada's MacBook Pro")
        .await;
    assert_eq!(t.set_home(&office).await.status(), 200);
    let second = t.set_home(&laptop).await;
    assert_eq!(second.status(), 409);
    assert_eq!(second.error().as_deref(), Some("agents_have_a_home"));
    let list = t.computers().await;
    let office_view = App::by_name(&list, "Office Mac mini");
    assert_eq!(office_view["agents"].as_array().expect("agents").len(), 7);
    assert_eq!(office_view["role"], "home");
    assert_eq!(
        office_view["agents"],
        json!([
            "scout",
            "designer",
            "publisher",
            "messenger",
            "support",
            "success",
            "bookkeeper"
        ]),
        "agents are in board order"
    );
    let laptop_view = App::by_name(&list, "Ada's MacBook Pro");
    assert_eq!(laptop_view["role"], "standing_by");
    assert_eq!(laptop_view["agents"], json!([]));
    assert_eq!(list["agentsHaveHome"], true);
    // The refused call changed nothing.
    let homes: Vec<Option<Uuid>> =
        sqlx::query_scalar("SELECT DISTINCT home_computer_id FROM ss_agents")
            .fetch_all(&t.db.owner)
            .await
            .expect("read homes");
    assert_eq!(
        homes,
        vec![Some(Uuid::parse_str(&office.id).expect("uuid"))]
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn online_follows_heartbeats() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let heartbeat = t.heartbeat(&office).await;
    assert_eq!(heartbeat.status(), 200, "{}", heartbeat.text());
    assert_eq!(heartbeat.json()["heartbeatSeconds"], 30);
    assert_eq!(App::by_id(&t.computers().await, &office.id)["online"], true);

    // 3 x 30 seconds is the line: 89 seconds is online, 91 is not.
    t.age_heartbeat(&office, 89).await;
    assert_eq!(App::by_id(&t.computers().await, &office.id)["online"], true);
    t.age_heartbeat(&office, 91).await;
    assert_eq!(
        App::by_id(&t.computers().await, &office.id)["online"],
        false
    );

    // A heartbeat brings it back, and its folder facts are stored.
    assert_eq!(t.heartbeat(&office).await.status(), 200);
    let view = App::by_id(&t.computers().await, &office.id);
    assert_eq!(view["online"], true);
    assert_eq!(view["buildsFolder"], "/Users/test/SignalStory/builds");
    assert_eq!(view["buildsFolderBytes"], 123456);
    assert_eq!(view["appVersion"], "0.1.1");

    // The line follows the setting: at 10 seconds the line is 30.
    let res = t
        .put(
            &t.dev_mac,
            "/api/ss/settings/computers.heartbeat_seconds",
            json!({"value": 10}),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    t.age_heartbeat(&office, 31).await;
    assert_eq!(
        App::by_id(&t.computers().await, &office.id)["online"],
        false
    );
    t.age_heartbeat(&office, 29).await;
    assert_eq!(App::by_id(&t.computers().await, &office.id)["online"], true);
    assert_eq!(t.heartbeat(&office).await.json()["heartbeatSeconds"], 10);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn signed_out_device_cannot_heartbeat() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    assert_eq!(t.heartbeat(&office).await.status(), 200);

    sqlx::query("UPDATE ss_admin_devices SET revoked_at = now() WHERE pubkey = $1")
        .bind(t.dev_mac.pubkey())
        .execute(&t.db.owner)
        .await
        .expect("sign the device out");
    let res = t.heartbeat(&office).await;
    assert_eq!(res.status(), 401);
    assert_eq!(res.error().as_deref(), Some("device_signed_out"));

    // The refused heartbeat did not move the clock.
    t.age_heartbeat(&office, 600).await;
    assert_eq!(t.heartbeat(&office).await.status(), 401);
    let at: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT last_heartbeat_at FROM ss_computers WHERE id = $1::uuid")
            .bind(&office.id)
            .fetch_one(&t.db.owner)
            .await
            .expect("read the heartbeat");
    assert!(chrono::Utc::now() - at > chrono::Duration::seconds(590));

    // And with no sign-in at all there is no heartbeat either.
    let nobody = t
        .send(
            None,
            Method::POST,
            &format!("/api/ss/computers/{}/heartbeat", office.id),
            Some(App::heartbeat_body().to_string()),
        )
        .await;
    assert_eq!(nobody.status(), 401);
    assert_eq!(nobody.error().as_deref(), Some("not_signed_in"));
}

/// Counts the statements sqlx logs while it is installed.
#[derive(Clone, Default)]
struct StatementCounter(Arc<std::sync::atomic::AtomicUsize>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for StatementCounter {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        if event.metadata().target() == "sqlx::query" {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn computers_list_is_one_query() {
    use tracing_subscriber::layer::SubscriberExt;
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let _laptop = t
        .register_computer(&t.dev_laptop, "Ada's MacBook Pro")
        .await;
    assert_eq!(t.set_home(&office).await.status(), 200);
    // Some AI status so the join has something to find.
    let mut body = App::heartbeat_body();
    body["ai"] = json!({
        "runner": "claude_code", "signedIn": true, "testOk": true,
        "checkedAt": "2026-12-10T08:00:00Z", "detail": "ok",
    });
    assert_eq!(
        t.post(
            &office.device,
            &format!("/api/ss/computers/{}/heartbeat", office.id),
            body
        )
        .await
        .status(),
        200
    );

    let counter = StatementCounter::default();
    let subscriber = tracing_subscriber::registry().with(counter.clone());
    let guard = tracing::subscriber::set_default(subscriber);
    let rows = super::computers::fetch_for_test(&t.db.app, &t.dev_mac.pubkey())
        .await
        .expect("list");
    drop(guard);
    assert_eq!(rows, 2);
    assert_eq!(
        counter.0.load(std::sync::atomic::Ordering::SeqCst),
        1,
        "listing computers with agents and AI status is one statement"
    );

    // The counter really counts: a second statement is seen.
    let counter = StatementCounter::default();
    let subscriber = tracing_subscriber::registry().with(counter.clone());
    let guard = tracing::subscriber::set_default(subscriber);
    let _ = super::computers::fetch_for_test(&t.db.app, &t.dev_mac.pubkey()).await;
    let _ = super::computers::fetch_for_test(&t.db.app, &t.dev_mac.pubkey()).await;
    drop(guard);
    assert_eq!(counter.0.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn home_computer_offline_raises_one_alert() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    assert_eq!(t.set_home(&office).await.status(), 200);

    // 14 minutes of silence is not enough (the setting is 15).
    t.age_heartbeat(&office, 14 * 60).await;
    assert_eq!(
        t.run_scheduler_tick().await,
        OfflineCheck::Ran {
            raised: 0,
            cleared: 0
        }
    );
    assert!(t.alerts("computer_offline").await.is_empty());

    t.age_heartbeat(&office, 16 * 60).await;
    assert_eq!(
        t.run_scheduler_tick().await,
        OfflineCheck::Ran {
            raised: 1,
            cleared: 0
        }
    );
    assert_eq!(
        t.run_scheduler_tick().await,
        OfflineCheck::Ran {
            raised: 0,
            cleared: 0
        }
    );
    let alerts = t.alerts("computer_offline").await;
    assert_eq!(alerts.len(), 1, "two ticks raise one alert");
    assert_eq!(alerts[0], (office.id.clone(), false));

    assert_eq!(t.heartbeat(&office).await.status(), 200);
    assert!(t
        .alerts("computer_offline")
        .await
        .iter()
        .all(|(_, cleared)| *cleared));

    // Silent again: a NEW alert is raised, the old one stays cleared.
    t.age_heartbeat(&office, 16 * 60).await;
    t.run_scheduler_tick().await;
    let alerts = t.alerts("computer_offline").await;
    assert_eq!(alerts.len(), 2);
    assert_eq!(alerts.iter().filter(|(_, cleared)| !*cleared).count(), 1);
}

// ---- more guards --------------------------------------------------------------------------------

/// A computer that is not anyone's home going quiet is not an alert (the laptop stands by).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_standing_by_computer_going_quiet_raises_nothing() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let laptop = t
        .register_computer(&t.dev_laptop, "Ada's MacBook Pro")
        .await;
    assert_eq!(t.set_home(&office).await.status(), 200);
    t.age_heartbeat(&laptop, 3 * 3600).await;
    assert_eq!(
        t.run_scheduler_tick().await,
        OfflineCheck::Ran {
            raised: 0,
            cleared: 0
        }
    );
    assert!(t.alerts("computer_offline").await.is_empty());
}

/// Guard: when another relay machine holds the lock, this machine's tick does nothing; once the
/// lock is free it works.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn only_one_machine_runs_the_offline_check() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    assert_eq!(t.set_home(&office).await.status(), 200);
    t.age_heartbeat(&office, 16 * 60).await;

    let mut other_machine = t.db.app.begin().await.expect("begin");
    let held: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))")
            .bind("ss:computers:offline-check")
            .fetch_one(&mut *other_machine)
            .await
            .expect("take the lock");
    assert!(held);
    assert_eq!(t.run_scheduler_tick().await, OfflineCheck::Skipped);
    assert!(t.alerts("computer_offline").await.is_empty());
    other_machine.rollback().await.expect("release");

    assert_eq!(
        t.run_scheduler_tick().await,
        OfflineCheck::Ran {
            raised: 1,
            cleared: 0
        }
    );
}

/// Guard: an open alert for a computer that is no longer silent is cleared by the check itself
/// (for example the threshold was raised), and one that is still silent is kept.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_check_clears_alerts_that_no_longer_apply() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    assert_eq!(t.set_home(&office).await.status(), 200);
    t.age_heartbeat(&office, 16 * 60).await;
    t.run_scheduler_tick().await;
    assert_eq!(t.alerts("computer_offline").await.len(), 1);

    // An unrelated open alert of another kind is never touched.
    sqlx::query("INSERT INTO ss_alerts (kind, target) VALUES ('connection_failing', 'payfast')")
        .execute(&t.db.owner)
        .await
        .expect("insert an alert");

    // Raise the threshold to 30 minutes: 16 minutes of silence no longer counts.
    let res = t
        .put(
            &t.dev_mac,
            "/api/ss/settings/computers.offline_alert_minutes",
            json!({"value": 30}),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    assert_eq!(
        t.run_scheduler_tick().await,
        OfflineCheck::Ran {
            raised: 0,
            cleared: 1
        }
    );
    assert!(t.alerts("computer_offline").await.iter().all(|(_, c)| *c));
    assert_eq!(
        t.alerts("connection_failing").await,
        vec![("payfast".to_owned(), false)]
    );
}

/// Guard: a device can only heartbeat its own computer, and the answer for someone else's id is
/// the same 404 as for an id nobody has.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_device_can_only_heartbeat_its_own_computer() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let laptop = t
        .register_computer(&t.dev_laptop, "Ada's MacBook Pro")
        .await;
    t.age_heartbeat(&office, 600).await;

    let wrong = t
        .post(
            &laptop.device,
            &format!("/api/ss/computers/{}/heartbeat", office.id),
            App::heartbeat_body(),
        )
        .await;
    assert_eq!(wrong.status(), 404);
    let unknown = t
        .post(
            &laptop.device,
            &format!("/api/ss/computers/{}/heartbeat", Uuid::new_v4()),
            App::heartbeat_body(),
        )
        .await;
    assert_eq!(unknown.status(), 404);
    assert_eq!(wrong.json(), unknown.json(), "no hint which ids exist");
    let garbage = t
        .post(
            &laptop.device,
            "/api/ss/computers/not-an-id/heartbeat",
            App::heartbeat_body(),
        )
        .await;
    assert_eq!(garbage.status(), 404);
    // The office computer's clock did not move.
    assert_eq!(
        App::by_id(&t.computers().await, &office.id)["online"],
        false
    );

    // A device with no computer at all gets the same answer.
    let third = Device {
        keys: Keys::generate(),
    };
    t.sign_in(&third, t.ada, "Third").await;
    let none = t
        .post(
            &third,
            &format!("/api/ss/computers/{}/heartbeat", office.id),
            App::heartbeat_body(),
        )
        .await;
    assert_eq!(none.status(), 404);
}

/// Guard: roles. Linking, renaming and choosing the home need "change agent instructions";
/// reading needs "see home"; a heartbeat needs nothing beyond being the computer's own device.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn roles_decide_who_may_change_and_who_may_look() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let run_the_day = t.other_admin(Role::RunTheDay).await;
    let see_money = t.other_admin(Role::SeeMoney).await;

    for device in [&run_the_day, &see_money] {
        let res = t
            .post(
                device,
                "/api/ss/computers",
                json!({"name": "X", "platform": "macos", "appVersion": "0.1.0"}),
            )
            .await;
        assert_eq!(res.status(), 403);
    }
    assert_eq!(
        t.patch(
            &run_the_day,
            &format!("/api/ss/computers/{}", office.id),
            json!({"name": "Renamed"})
        )
        .await
        .status(),
        403
    );
    assert_eq!(
        t.post(
            &run_the_day,
            "/api/ss/agents/home",
            json!({"computerId": office.id})
        )
        .await
        .status(),
        403
    );
    assert_eq!(t.get(&run_the_day, "/api/ss/computers").await.status(), 200);
    assert_eq!(t.get(&run_the_day, "/api/ss/agents").await.status(), 200);
    assert_eq!(t.get(&see_money, "/api/ss/computers").await.status(), 403);
    assert_eq!(t.get(&see_money, "/api/ss/agents").await.status(), 403);
    // Nothing was linked, renamed or homed.
    assert_eq!(
        t.computers().await["computers"]
            .as_array()
            .expect("list")
            .len(),
        1
    );
    assert_eq!(
        App::by_id(&t.computers().await, &office.id)["name"],
        "Office Mac mini"
    );
    assert_eq!(t.computers().await["agentsHaveHome"], false);
}

/// Guard: bad input is refused before it is stored.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn bad_input_is_refused() {
    let t = App::new().await;
    let link = |body: Value| t.post(&t.dev_mac, "/api/ss/computers", body);
    for body in [
        json!({"name": "", "platform": "macos", "appVersion": "0.1.0"}),
        json!({"name": "x".repeat(101), "platform": "macos", "appVersion": "0.1.0"}),
        json!({"name": "Mac", "platform": "linux", "appVersion": "0.1.0"}),
        json!({"name": "Mac", "platform": "macos", "appVersion": "not a version"}),
        json!({"name": "Mac", "platform": "macos"}),
        json!({"name": "Mac", "platform": "macos", "appVersion": "0.1.0", "deviceId": "x"}),
        json!({"name": "Mac", "platform": "macos", "appVersion": "0.1.0", "linkedBy": Uuid::new_v4()}),
    ] {
        assert_eq!(link(body.clone()).await.status(), 400, "{body}");
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_computers")
        .fetch_one(&t.db.owner)
        .await
        .expect("count");
    assert_eq!(count, 0);

    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let beat = |body: Value| async {
        t.post(
            &office.device,
            &format!("/api/ss/computers/{}/heartbeat", office.id),
            body,
        )
        .await
    };
    let mut bad_bodies = vec![
        json!({"appVersion": "0.1.1", "buildsFolder": "/x", "buildsFolderBytes": -1}),
        json!({"appVersion": "0.1.1", "buildsFolder": "/x"}),
        json!({"appVersion": "", "buildsFolder": "/x", "buildsFolderBytes": 1}),
        json!({"appVersion": "0.1.1", "buildsFolder": "x".repeat(1025), "buildsFolderBytes": 1}),
        json!({"appVersion": "0.1.1", "buildsFolder": "/x", "buildsFolderBytes": 1, "extra": 1}),
        json!({"appVersion": "0.1.1", "buildsFolder": "/x", "buildsFolderBytes": 1.5}),
    ];
    for ai in [
        json!({"runner": "gpt", "signedIn": true, "testOk": true, "checkedAt": "2026-12-10T08:00:00Z", "detail": "ok"}),
        json!({"runner": "codex", "signedIn": true, "testOk": true, "checkedAt": "2026-12-10T08:00:00Z", "detail": "fine"}),
        json!({"runner": "codex", "signedIn": true, "testOk": true, "checkedAt": "today", "detail": "ok"}),
        json!({"runner": "codex", "signedIn": true, "testOk": true, "checkedAt": "2026-12-10T08:00:00Z", "detail": "ok", "secret": "x"}),
    ] {
        let mut body = App::heartbeat_body();
        body["ai"] = ai;
        bad_bodies.push(body);
    }
    for body in bad_bodies {
        assert_eq!(beat(body.clone()).await.status(), 400, "{body}");
    }
    let ai_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_computer_ai_status")
        .fetch_one(&t.db.owner)
        .await
        .expect("count");
    assert_eq!(ai_rows, 0);
}

/// The AI status a heartbeat carries is stored, replaced by the next one, and listed.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn ai_status_is_stored_and_listed() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    assert_eq!(
        App::by_id(&t.computers().await, &office.id)["ai"],
        Value::Null
    );
    let send = |ai: Value| async {
        let mut body = App::heartbeat_body();
        body["ai"] = ai;
        t.post(
            &office.device,
            &format!("/api/ss/computers/{}/heartbeat", office.id),
            body,
        )
        .await
    };
    let res = send(json!({
        "runner": "claude_code", "signedIn": false, "testOk": false,
        "checkedAt": "2026-12-10T08:00:00Z", "detail": "not_signed_in",
    }))
    .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    assert_eq!(
        App::by_id(&t.computers().await, &office.id)["ai"],
        json!({
            "runner": "claude_code", "signedIn": false, "testOk": false,
            "checkedAt": "2026-12-10T08:00:00Z", "detail": "not_signed_in",
        })
    );
    assert_eq!(
        send(json!({
            "runner": "codex", "signedIn": true, "testOk": true,
            "checkedAt": "2026-12-10T08:05:00Z", "detail": "ok",
        }))
        .await
        .status(),
        200
    );
    let view = App::by_id(&t.computers().await, &office.id);
    assert_eq!(view["ai"]["runner"], "codex");
    assert_eq!(view["ai"]["detail"], "ok");
    // A heartbeat without `ai` keeps the last status.
    assert_eq!(t.heartbeat(&office).await.status(), 200);
    assert_eq!(
        App::by_id(&t.computers().await, &office.id)["ai"]["runner"],
        "codex"
    );
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_computer_ai_status")
        .fetch_one(&t.db.owner)
        .await
        .expect("count");
    assert_eq!(rows, 1, "one row per computer");
}

/// Linking twice returns the same computer, keeps its name and writes one activity line.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn linking_twice_returns_the_same_computer() {
    let t = App::new().await;
    let first = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let again = t
        .post(
            &t.dev_mac,
            "/api/ss/computers",
            json!({"name": "Another name", "platform": "windows", "appVersion": "0.2.0"}),
        )
        .await;
    assert_eq!(again.status(), 200);
    assert_eq!(again.json()["id"], first.id);
    let view = App::by_id(&t.computers().await, &first.id);
    assert_eq!(
        view["name"], "Office Mac mini",
        "the name changes only by rename"
    );
    assert_eq!(view["platform"], "windows");
    assert_eq!(view["appVersion"], "0.2.0");
    assert_eq!(view["thisComputer"], true);
    let linked = t
        .activity_actions()
        .await
        .iter()
        .filter(|a| *a == "computer.linked")
        .count();
    assert_eq!(linked, 1);
    // Another device is another computer.
    let laptop = t.register_computer(&t.dev_laptop, "Laptop").await;
    assert_ne!(laptop.id, first.id);
    let list = t.computers().await;
    assert_eq!(App::by_id(&list, &first.id)["thisComputer"], true);
    assert_eq!(App::by_id(&list, &laptop.id)["thisComputer"], false);
}

/// Rename writes one activity line with before and after, and a same-name rename writes none.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rename_is_logged() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let uri = format!("/api/ss/computers/{}", office.id);
    let res = t
        .patch(&t.dev_mac, &uri, json!({"name": "  Studio Mac  "}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    assert_eq!(res.json()["name"], "Studio Mac");
    assert_eq!(
        App::by_id(&t.computers().await, &office.id)["name"],
        "Studio Mac"
    );
    assert_eq!(
        t.patch(&t.dev_mac, &uri, json!({"name": "Studio Mac"}))
            .await
            .status(),
        200
    );
    let line = t.db.last_activity().await;
    assert_eq!(line.action, "computer.renamed");
    assert_eq!(
        line.details,
        json!({"from": "Office Mac mini", "to": "Studio Mac"})
    );
    assert_eq!(line.target_kind, "computer");
    assert_eq!(line.target_id, office.id);
    let renamed = t
        .activity_actions()
        .await
        .iter()
        .filter(|a| *a == "computer.renamed")
        .count();
    assert_eq!(renamed, 1);
    for bad in [
        json!({"name": ""}),
        json!({"name": "x".repeat(101)}),
        json!({}),
        json!({"name": "A", "platform": "windows"}),
    ] {
        assert_eq!(
            t.patch(&t.dev_mac, &uri, bad.clone()).await.status(),
            400,
            "{bad}"
        );
    }
    assert_eq!(
        t.patch(
            &t.dev_mac,
            &format!("/api/ss/computers/{}", Uuid::new_v4()),
            json!({"name": "Ghost"})
        )
        .await
        .status(),
        404
    );
}

/// Guard: two computers asking to be home at the same moment: one wins, one stands by.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_simultaneous_home_requests_have_one_winner() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let laptop = t
        .register_computer(&t.dev_laptop, "Ada's MacBook Pro")
        .await;
    let (a, b) = tokio::join!(t.set_home(&office), t.set_home(&laptop));
    let mut statuses = [a.status(), b.status()];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409]);
    let distinct: i64 =
        sqlx::query_scalar("SELECT count(DISTINCT home_computer_id) FROM ss_agents")
            .fetch_one(&t.db.owner)
            .await
            .expect("count");
    assert_eq!(distinct, 1, "all seven agents share one home");
    let homed = t
        .activity_actions()
        .await
        .iter()
        .filter(|a| *a == "agents.home_set")
        .count();
    assert_eq!(homed, 1);
}

/// Guard, made deterministic: a home request that arrives while another computer's home is
/// still being written must wait for it and then stand by. A plain `SELECT` (no row lock) would
/// read the old rows, see no home, and overwrite the winner once the lock cleared.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_home_request_waits_for_a_home_in_flight_and_then_stands_by() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let laptop = t
        .register_computer(&t.dev_laptop, "Ada's MacBook Pro")
        .await;
    let office_id: Uuid = office.id.parse().expect("a uuid");

    // The first computer's home is written but not yet committed.
    let mut winner = t.db.owner.begin().await.expect("begin");
    sqlx::query("UPDATE ss_agents SET home_computer_id = $1")
        .bind(office_id)
        .execute(&mut *winner)
        .await
        .expect("write the winner's home");

    let pending = t.set_home(&laptop);
    tokio::pin!(pending);
    tokio::select! {
        _ = &mut pending => panic!("the second request finished while the first home was in flight"),
        () = tokio::time::sleep(std::time::Duration::from_millis(500)) => {}
    }
    winner.commit().await.expect("commit");

    let res = pending.await;
    assert_eq!(res.status(), 409, "{}", res.text());
    assert_eq!(res.json()["error"], "agents_have_a_home");
    let homes: Vec<Uuid> = sqlx::query_scalar("SELECT DISTINCT home_computer_id FROM ss_agents")
        .fetch_all(&t.db.owner)
        .await
        .expect("homes");
    assert_eq!(homes, [office_id], "the first computer keeps the agents");
}

/// R123: the list is cut at 200, but "the agents have a home" and "this is your computer" are
/// worked out over every computer, and the list says it was cut.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_long_list_is_cut_but_its_facts_are_not() {
    let t = App::new().await;
    let seeded = t.seed_computers(205).await;
    // The caller's own computer is the newest, so it falls outside the first 200.
    let mine = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    // The home is the 205th computer, also outside the first 200.
    let far: Uuid = sqlx::query_scalar("SELECT id FROM ss_computers WHERE name = 'Seed 205'")
        .fetch_one(&t.db.owner)
        .await
        .expect("the 205th computer");
    assert!(seeded.contains(&far));
    sqlx::query("UPDATE ss_agents SET home_computer_id = $1")
        .bind(far)
        .execute(&t.db.owner)
        .await
        .expect("home the agents");

    let list = t.computers().await;
    let shown = list["computers"].as_array().expect("computers");
    assert_eq!(shown.len(), 201, "the oldest 200 plus this device's own");
    assert_eq!(list["truncated"], true);
    assert_eq!(
        list["agentsHaveHome"], true,
        "the home is not in the cut, but it exists"
    );
    let me = App::by_id(&list, &mine.id);
    assert_eq!(me["thisComputer"], true);
    assert_eq!(
        shown.iter().filter(|c| c["thisComputer"] == true).count(),
        1
    );
    assert!(
        shown.iter().all(|c| c["id"] != far.to_string()),
        "the 205th is cut"
    );
    let linked: Vec<&str> = shown
        .iter()
        .map(|c| c["linkedAt"].as_str().expect("linkedAt"))
        .collect();
    assert!(linked.windows(2).all(|w| w[0] <= w[1]), "oldest first");

    // 200 or fewer computers: nothing is cut.
    let small = App::new().await;
    small
        .register_computer(&small.dev_mac, "Office Mac mini")
        .await;
    let list = small.computers().await;
    assert_eq!(list["truncated"], false);
    assert_eq!(list["agentsHaveHome"], false);
}

/// Linking again is a sign of life: it clears an open offline alert in the same transaction.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn relinking_clears_an_open_offline_alert() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    assert_eq!(t.set_home(&office).await.status(), 200);
    t.age_heartbeat(&office, 16 * 60).await;
    t.run_scheduler_tick().await;
    assert_eq!(
        t.alerts("computer_offline").await,
        [(office.id.clone(), false)]
    );

    let again = t
        .post(
            &t.dev_mac,
            "/api/ss/computers",
            json!({"name": "Office Mac mini", "platform": "macos", "appVersion": "0.1.0"}),
        )
        .await;
    assert_eq!(again.status(), 200, "{}", again.text());
    assert_eq!(
        t.alerts("computer_offline").await,
        [(office.id.clone(), true)],
        "the relink cleared the alert without waiting for a check"
    );
}

/// With no agent rows (the first admin was never set up) a home request says so.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn setting_a_home_with_no_agents_is_a_typed_conflict() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    sqlx::query("DELETE FROM ss_agents")
        .execute(&t.db.owner)
        .await
        .expect("remove the agents");
    let res = t.set_home(&office).await;
    assert_eq!(res.status(), 409, "{}", res.text());
    assert_eq!(res.error().as_deref(), Some("agents_not_set_up"));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_agents_list_shows_their_home_and_order() {
    let t = App::new().await;
    let before = t.get(&t.dev_mac, "/api/ss/agents").await;
    assert_eq!(before.status(), 200);
    let agents = before.json()["agents"].as_array().expect("agents").clone();
    let slugs: Vec<&str> = agents
        .iter()
        .map(|a| a["slug"].as_str().expect("slug"))
        .collect();
    assert_eq!(
        slugs,
        [
            "scout",
            "designer",
            "publisher",
            "messenger",
            "support",
            "success",
            "bookkeeper"
        ]
    );
    assert!(agents.iter().all(|a| a["homeComputerId"].is_null()));
    assert!(agents
        .iter()
        .all(|a| a["runner"] == "claude_code" && a["runsOn"] == "mac"));
    assert_eq!(agents[0]["dailyJobCap"], 100);
    assert_eq!(agents[1]["dailyJobCap"], 10, "designer is second");
    assert_eq!(agents[0]["ownerName"], "Ada");

    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let res = t.set_home(&office).await;
    assert_eq!(res.status(), 200, "{}", res.text());
    assert_eq!(res.json()["agents"], 7);
    let after = t.get(&t.dev_mac, "/api/ss/agents").await.json();
    for agent in after["agents"].as_array().expect("agents") {
        assert_eq!(agent["homeComputerId"], office.id);
        assert_eq!(agent["homeComputerName"], "Office Mac mini");
    }
    let line = t.db.last_activity().await;
    assert_eq!(line.action, "agents.home_set");
    assert_eq!(line.target_id, office.id);

    // An unknown computer is a 404 and a malformed body is a 400.
    assert_eq!(
        t.post(
            &t.dev_mac,
            "/api/ss/agents/home",
            json!({"computerId": Uuid::new_v4()})
        )
        .await
        .status(),
        404
    );
    assert_eq!(
        t.post(
            &t.dev_mac,
            "/api/ss/agents/home",
            json!({"computerId": "x"})
        )
        .await
        .status(),
        400
    );
    assert_eq!(
        t.post(
            &t.dev_mac,
            "/api/ss/agents/home",
            json!({"computerId": office.id, "agent": "scout"})
        )
        .await
        .status(),
        400
    );
}

/// Guard: no response ever carries a device key, and the database refuses a home that is not a
/// computer and a delete of a computer or an alert by the app role.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn keys_never_leave_and_the_database_keeps_its_rules() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    assert_eq!(t.set_home(&office).await.status(), 200);
    for uri in ["/api/ss/computers", "/api/ss/agents"] {
        let text = t.get(&t.dev_mac, uri).await.text();
        assert!(
            !text.contains(&t.dev_mac.pubkey()),
            "{uri} leaked a device key"
        );
        assert!(!text.contains("devicePubkey"), "{uri}");
    }

    let bad_home = sqlx::query("UPDATE ss_agents SET home_computer_id = $1 WHERE slug = 'scout'")
        .bind(Uuid::new_v4())
        .execute(&t.db.app)
        .await;
    assert!(
        bad_home.is_err(),
        "home_computer_id must point at a computer"
    );
    let delete = sqlx::query("DELETE FROM ss_computers")
        .execute(&t.db.app)
        .await;
    assert!(delete.is_err(), "ss_app cannot delete computers");
    sqlx::query("INSERT INTO ss_alerts (kind, target) VALUES ('x', 'y')")
        .execute(&t.db.app)
        .await
        .expect("insert an alert");
    let delete = sqlx::query("DELETE FROM ss_alerts")
        .execute(&t.db.app)
        .await;
    assert!(delete.is_err(), "ss_app cannot delete alerts");
    // One open alert per (kind, target).
    let twice = sqlx::query("INSERT INTO ss_alerts (kind, target) VALUES ('x', 'y')")
        .execute(&t.db.app)
        .await;
    assert!(
        twice.is_err(),
        "a second open alert for the same target is refused"
    );
}

// ---- GET /api/ss/computers/this (the desktop gate's "do I have a row" question) ---------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn this_computer_is_404_before_first_run_and_the_list_row_after_linking() {
    let t = App::new().await;
    // Before first run: signed in, but no computer row for this device.
    let none = t.get(&t.dev_laptop, "/api/ss/computers/this").await;
    assert_eq!(none.status(), 404, "{}", none.text());
    assert_eq!(none.error().as_deref(), Some("not_found"));

    // Another device's row is not this device's row.
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let still_none = t.get(&t.dev_laptop, "/api/ss/computers/this").await;
    assert_eq!(still_none.status(), 404, "{}", still_none.text());

    // After linking: 200 and exactly the row the list gives this computer.
    let laptop = t.register_computer(&t.dev_laptop, "Laptop").await;
    let mine = t.get(&t.dev_laptop, "/api/ss/computers/this").await;
    assert_eq!(mine.status(), 200, "{}", mine.text());
    let list = t.get(&t.dev_laptop, "/api/ss/computers").await.json();
    assert_eq!(mine.json(), App::by_id(&list, &laptop.id));
    assert_eq!(mine.json()["id"], laptop.id.as_str());
    assert_eq!(mine.json()["thisComputer"], true);
    // And the office device sees its own.
    let office_row = t.get(&t.dev_mac, "/api/ss/computers/this").await;
    assert_eq!(office_row.status(), 200);
    assert_eq!(office_row.json()["id"], office.id.as_str());
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn this_computer_needs_a_session_and_never_answers_with_another_devices_row() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    // No session: 401.
    let unsigned = t
        .send(None, Method::GET, "/api/ss/computers/this", None)
        .await;
    assert_eq!(unsigned.status(), 401, "{}", unsigned.text());
    // A device key nobody signed in: 401, not the office row.
    let stranger = Device {
        keys: Keys::generate(),
    };
    let res = t.get(&stranger, "/api/ss/computers/this").await;
    assert_eq!(res.status(), 401, "{}", res.text());
    // A revoked device (signed out everywhere): 401, and the office device still gets its own row.
    let revoked = t.dev_laptop.clone();
    t.register_computer(&revoked, "Laptop").await;
    sqlx::query("UPDATE ss_admin_devices SET revoked_at = now() WHERE pubkey = $1")
        .bind(revoked.pubkey())
        .execute(&t.db.owner)
        .await
        .expect("sign the device out");
    let res = t.get(&revoked, "/api/ss/computers/this").await;
    assert_eq!(res.status(), 401, "{}", res.text());
    assert!(res.json().get("id").is_none());
    let mine = t.get(&t.dev_mac, "/api/ss/computers/this").await;
    assert_eq!(mine.status(), 200);
    assert_eq!(mine.json()["id"], office.id.as_str());
    // A removed admin's device is refused too.
    let other = t.other_admin(Role::Everything).await;
    t.register_computer(&other, "Other laptop").await;
    sqlx::query(
        "UPDATE ss_admins SET status = 'removed' \
         WHERE id = (SELECT admin_id FROM ss_admin_devices WHERE pubkey = $1)",
    )
    .bind(other.pubkey())
    .execute(&t.db.owner)
    .await
    .expect("remove the admin");
    let res = t.get(&other, "/api/ss/computers/this").await;
    assert_eq!(res.status(), 401, "{}", res.text());
}

/// Every route the computers router serves answers a signed request with something other than 405
/// ("method not allowed"), which is what a route missing from the table looks like when its path
/// still matches `/api/ss/computers/{id}`. The list is the one the desktop test checks its client
/// against, so a client call to a path in neither place fails one of the two.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn every_served_computers_route_is_in_the_route_table() {
    let t = App::new().await;
    let id = Uuid::new_v4();
    for (method, path) in super::computers::SERVED {
        let uri = path.replace("{id}", &id.to_string());
        let method = Method::from_bytes(method.as_bytes()).expect("a method");
        let res = t
            .send(
                Some(&t.dev_mac),
                method.clone(),
                &uri,
                Some("{}".to_owned()),
            )
            .await;
        assert_ne!(
            res.status(),
            405,
            "{method} {path} is not served: {}",
            res.text()
        );
    }
    // The list is not a superset trick: a method the router does not serve is a 405.
    let res = t
        .send(
            Some(&t.dev_mac),
            Method::DELETE,
            "/api/ss/computers/this",
            None,
        )
        .await;
    assert_eq!(res.status(), 405);
}

/// The desktop calls only computers routes the relay serves. The client's calls and the typed API's
/// documented routes under `desktop/src/ss` are read from the source and compared with
/// [`super::computers::SERVED`]. No database needed.
#[test]
fn the_desktop_only_calls_computers_routes_the_relay_serves() {
    use std::path::Path;

    fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                let source = [".ts", ".tsx"].iter().any(|ext| name.ends_with(ext));
                if source && !name.contains(".test.") {
                    out.push(path);
                }
            }
        }
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../desktop/src/ss");
    let mut files = Vec::new();
    walk(&root, &mut files);
    assert!(!files.is_empty(), "no desktop sources found under {root:?}");
    let mut found: Vec<(String, String)> = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).expect("read a desktop source");
        let mut from = 0;
        while let Some(at) = text[from..].find("/api/ss/computers") {
            let start = from + at;
            let rest = &text[start..];
            let end = rest
                .find(|c: char| c.is_whitespace() || "`'\"),;".contains(c))
                .unwrap_or(rest.len());
            let mut path = rest[..end].to_owned();
            // A template literal `${id}` is the route's `{id}`.
            while let (Some(a), Some(b)) = (path.find("${"), path.find('}')) {
                if b > a {
                    path.replace_range(a..=b, "{id}");
                } else {
                    break;
                }
            }
            // The method is the nearest HTTP verb before the path.
            let before = &text[start.saturating_sub(80)..start];
            let method = ["GET", "POST", "PATCH", "PUT", "DELETE"]
                .iter()
                .filter_map(|m| before.rfind(m).map(|p| (p, *m)))
                .max_by_key(|(p, _)| *p)
                .map(|(_, m)| m.to_owned());
            match method {
                Some(method) => found.push((method, path)),
                None => panic!("{file:?}: {path} has no HTTP method before it"),
            }
            from = start + end.max(1);
        }
    }
    assert!(
        found.contains(&("GET".to_owned(), "/api/ss/computers/this".to_owned())),
        "the scan must see the gate's own call: {found:?}"
    );
    assert!(
        found.len() >= 5,
        "the scan must see the typed API's routes: {found:?}"
    );
    for (method, path) in &found {
        assert!(
            super::computers::SERVED
                .iter()
                .any(|(m, p)| m == method && p == path),
            "the desktop calls {method} {path}, which the relay does not serve: {:?}",
            super::computers::SERVED
        );
    }
}

// ---- the AI account (P1-T18) -----------------------------------------------------------------

impl App {
    /// A heartbeat that carries an AI result that passed.
    async fn heartbeat_with_ai(&self, computer: &Computer) -> Reply {
        let mut body = Self::heartbeat_body();
        body["ai"] = json!({
            "runner": "claude_code", "signedIn": true, "testOk": true,
            "checkedAt": "2026-12-10T08:00:00Z", "detail": "ok",
        });
        self.post(
            &computer.device,
            &format!("/api/ss/computers/{}/heartbeat", computer.id),
            body,
        )
        .await
    }

    async fn ai_account_status(&self) -> String {
        sqlx::query_scalar("SELECT status FROM ss_connections WHERE kind = 'ai_account'")
            .fetch_one(&self.db.owner)
            .await
            .expect("read the AI account")
    }

    async fn ai_account_started_lines(&self) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM audit_log \
             WHERE action = 'connection.connected' AND target_id = 'ai_account'",
        )
        .fetch_one(&self.db.owner)
        .await
        .expect("count lines")
    }
}

/// Guard: the heartbeat route calls `ai_account::wake`, and only a report from the agents' home
/// computer starts the AI account's checks.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn only_the_home_computers_ai_report_starts_the_ai_account() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let laptop = t
        .register_computer(&t.dev_laptop, "Ada's MacBook Pro")
        .await;
    assert_eq!(t.ai_account_status().await, "not_connected");
    assert_eq!(t.set_home(&office).await.status(), 200);

    // A laptop's report, and a home heartbeat with no report, start nothing.
    assert_eq!(t.heartbeat_with_ai(&laptop).await.status(), 200);
    assert_eq!(t.heartbeat(&office).await.status(), 200);
    assert_eq!(t.ai_account_status().await, "not_connected");

    // The home computer's report does, once.
    assert_eq!(t.heartbeat_with_ai(&office).await.status(), 200);
    assert_eq!(t.ai_account_status().await, "checking");
    let due: bool = sqlx::query_scalar(
        "SELECT last_checked_at IS NULL FROM ss_connections WHERE kind = 'ai_account'",
    )
    .fetch_one(&t.db.owner)
    .await
    .expect("read");
    assert!(due, "the scheduler's next tick checks it");
    assert_eq!(t.heartbeat_with_ai(&office).await.status(), 200);
    assert_eq!(t.ai_account_started_lines().await, 1);
}

/// Guard: the AI status upsert only takes a newer result. A delayed or replayed older heartbeat
/// (a passing report) cannot replace a newer failing one, and the same time is not rewritten.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_older_ai_report_cannot_replace_a_newer_one() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let send = |checked_at: &'static str, test_ok: bool, detail: &'static str| {
        let office = office.clone();
        let t = &t;
        async move {
            let mut body = App::heartbeat_body();
            body["ai"] = json!({
                "runner": "claude_code", "signedIn": test_ok, "testOk": test_ok,
                "checkedAt": checked_at, "detail": detail,
            });
            let res = t
                .post(
                    &office.device,
                    &format!("/api/ss/computers/{}/heartbeat", office.id),
                    body,
                )
                .await;
            assert_eq!(res.status(), 200, "{}", res.text());
        }
    };
    let stored = || async {
        sqlx::query_as::<_, (bool, String, String)>(
            "SELECT test_ok, detail, checked_at::text FROM ss_computer_ai_status",
        )
        .fetch_one(&t.db.owner)
        .await
        .expect("read the status")
    };

    send("2026-12-10T08:00:00Z", true, "ok").await;
    // A newer failing report replaces it.
    send("2026-12-10T08:30:00Z", false, "timeout").await;
    assert_eq!(stored().await.1, "timeout");
    // The older passing one arrives late: it changes nothing.
    send("2026-12-10T08:00:00Z", true, "ok").await;
    let (test_ok, detail, _) = stored().await;
    assert!(!test_ok, "the newer failing report was kept");
    assert_eq!(detail, "timeout");
    // The same time again changes nothing either (a heartbeat repeats the last result).
    send("2026-12-10T08:30:00Z", true, "ok").await;
    assert_eq!(stored().await.1, "timeout");
    // A newer one still replaces it.
    send("2026-12-10T09:00:00Z", true, "ok").await;
    assert_eq!(stored().await.1, "ok");
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_computer_ai_status")
        .fetch_one(&t.db.owner)
        .await
        .expect("count");
    assert_eq!(rows, 1);
}

/// Guard: a report dated far ahead of the clock (a Mac whose clock was set ahead) is stored, but the
/// next correct report replaces it instead of being refused as older. A report only a little
/// ahead (inside the tolerance) is an ordinary newest report, and an older one still cannot
/// replace it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_future_dated_ai_report_does_not_block_the_correct_ones() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    let at = |minutes: i64| (chrono::Utc::now() + chrono::Duration::minutes(minutes)).to_rfc3339();
    let send = |checked_at: String, detail: &'static str| {
        let office = office.clone();
        let t = &t;
        async move {
            let mut body = App::heartbeat_body();
            body["ai"] = json!({
                "runner": "claude_code", "signedIn": detail == "ok", "testOk": detail == "ok",
                "checkedAt": checked_at, "detail": detail,
            });
            let res = t
                .post(
                    &office.device,
                    &format!("/api/ss/computers/{}/heartbeat", office.id),
                    body,
                )
                .await;
            assert_eq!(res.status(), 200, "{}", res.text());
        }
    };
    let stored = || async {
        sqlx::query_scalar::<_, String>("SELECT detail FROM ss_computer_ai_status")
            .fetch_one(&t.db.owner)
            .await
            .expect("read the status")
    };

    // One day ahead: stored (the judge calls it clock_off), and a correct report replaces it.
    send(at(24 * 60), "timeout").await;
    assert_eq!(stored().await, "timeout");
    send(at(-1), "ok").await;
    assert_eq!(
        stored().await,
        "ok",
        "the correct report replaced the future one"
    );

    // Inside the tolerance (4 minutes ahead) it is a normal newest report: an older one loses.
    send(at(4), "not_installed").await;
    assert_eq!(stored().await, "not_installed");
    send(at(-10), "ok").await;
    assert_eq!(
        stored().await,
        "not_installed",
        "an older, not future, report cannot replace a newer one"
    );
    // Just past the tolerance (6 minutes ahead) it is replaceable.
    send(at(6), "test_failed").await;
    assert_eq!(stored().await, "test_failed");
    send(at(-1), "ok").await;
    assert_eq!(stored().await, "ok");
}

/// Guard: setting the home calls `ai_account::wake` too, for a computer that reported before it
/// was given the agents.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn giving_a_reporting_computer_the_agents_starts_the_ai_account() {
    let t = App::new().await;
    let office = t.register_computer(&t.dev_mac, "Office Mac mini").await;
    assert_eq!(t.heartbeat_with_ai(&office).await.status(), 200);
    assert_eq!(t.ai_account_status().await, "not_connected");
    assert_eq!(t.set_home(&office).await.status(), 200);
    assert_eq!(t.ai_account_status().await, "checking");
    assert_eq!(t.ai_account_started_lines().await, 1);
}
