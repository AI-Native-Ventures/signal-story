//! Test support for Signal Story Postgres tests.
//!
//! [`TestDb`] makes one throwaway database per test on the server named by
//! `BUZZ_TEST_DATABASE_URL` (or `TEST_DATABASE_URL`, or `DATABASE_URL`), runs every migration as
//! the connecting (owner) role, and hands out a second pool that runs as the restricted `ss_app`
//! role, the way the deployed relay does. The database is dropped when the value is dropped.
//!
//! Migrating 81 files costs seconds, so the migrated schema is built once per server into a
//! template database named after a fingerprint of the migrations directory; each test then
//! copies the template. A changed migration changes the fingerprint and builds a new template.
//! (Old templates stay behind on the throwaway server; drop them by hand when it matters.)

use std::path::Path;
use std::str::FromStr;
use std::sync::{Arc, Mutex};

use axum::body::{to_bytes, Body};
use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::Router;
use buzz_core::ss::roles::Role;
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{PgConnection, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

use super::activity;
pub use super::p2_seed::SeedStats;

/// The newest activity line, as the tests read it.
#[derive(Debug, Clone)]
pub struct ActivityLine {
    /// Dotted action name, for example `setting.changed`.
    pub action: String,
    /// What the action carried.
    pub details: Value,
    /// `person`, `agent` or `system`.
    pub actor_kind: String,
    /// The acting person (admin id) or agent (slug), when there is one.
    pub actor_id: Option<String>,
    /// What the line was about: `admin`, `setting`, ...
    pub target_kind: String,
    /// Which one (an admin id, a setting key, ...).
    pub target_id: String,
}

/// One throwaway migrated database with an owner pool and an `ss_app` pool.
pub struct TestDb {
    /// Pool that runs as the connecting role (owner of every table).
    pub owner: PgPool,
    /// Pool whose connections run `SET ROLE ss_app`. A test stand-in: in deployment the relay
    /// logs in as `ss_app` directly (never as the owner followed by SET ROLE, which could
    /// RESET ROLE), so privileges and triggers are exercised the same way here.
    pub app: PgPool,
    /// A stand-in admin id for the activity helpers (any uuid; the activity log does not check
    /// it against `ss_admins`). `TestApp` makes real admins with real ids.
    pub owner_admin: Uuid,
    admin_url: String,
    name: String,
}

impl TestDb {
    /// Create the database, migrate it as owner and open both pools.
    pub async fn new() -> Self {
        let admin_url = crate::test_support::database_url();
        let admin = PgPoolOptions::new()
            .max_connections(2)
            .connect(&admin_url)
            .await
            .expect("connect to the test Postgres server");

        // The role is cluster-wide, so parallel tests race to create it; losing is fine.
        sqlx::raw_sql(
            "DO $$ BEGIN \
               IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN \
                 CREATE ROLE ss_app NOLOGIN; \
               END IF; \
             EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL; \
             END $$",
        )
        .execute(&admin)
        .await
        .expect("create role ss_app");
        // The owner needs membership to SET ROLE (a superuser has it already; ignore a refusal).
        let _ = sqlx::raw_sql("GRANT ss_app TO CURRENT_USER")
            .execute(&admin)
            .await;

        let template = ensure_template(&admin, &admin_url).await;
        let name = format!("ss_t6_{}", Uuid::new_v4().simple());
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE {name} TEMPLATE {template}"
        )))
        .execute(&admin)
        .await
        .expect("create the test database from the template");
        admin.close().await;

        let options = PgConnectOptions::from_str(&admin_url)
            .expect("parse the test database url")
            .database(&name);
        let owner = PgPoolOptions::new()
            .max_connections(4)
            .connect_with(options.clone())
            .await
            .expect("connect owner pool");
        let app = PgPoolOptions::new()
            .max_connections(4)
            .after_connect(|conn, _meta| {
                Box::pin(async move {
                    sqlx::raw_sql("SET ROLE ss_app").execute(&mut *conn).await?;
                    Ok(())
                })
            })
            .connect_with(options)
            .await
            .expect("connect app pool");

        Self {
            owner,
            app,
            owner_admin: Uuid::new_v4(),
            admin_url,
            name,
        }
    }

    /// The newest activity line, read through `activity::page` as the app role.
    pub async fn last_activity(&self) -> ActivityLine {
        let page = activity::page(&self.app, activity::Filter::default(), None, 1)
            .await
            .expect("read the activity log");
        let row = page
            .rows
            .into_iter()
            .next()
            .expect("an activity line exists");
        ActivityLine {
            action: row.action,
            details: row.details,
            actor_kind: row.actor.kind,
            actor_id: row.actor.id,
            target_kind: row.target.kind,
            target_id: row.target.id,
        }
    }

    /// How many activity lines exist (Colony's own audit entries are not counted).
    pub async fn activity_count(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE actor_kind IS NOT NULL")
            .fetch_one(&self.owner)
            .await
            .expect("count activity")
    }

    /// A pool that logs in as `user` with `password` to this test's database (a real login, so
    /// `session_user` is that role, unlike the app pool, which switches role after logging in).
    pub async fn connect_as(&self, user: &str, password: &str) -> PgPool {
        let options = PgConnectOptions::from_str(&self.admin_url)
            .expect("parse the test database url")
            .database(&self.name)
            .username(user)
            .password(password);
        PgPoolOptions::new()
            .max_connections(2)
            .connect_with(options)
            .await
            .expect("connect as the login role")
    }

    /// Record one line through the real write path (as the app role) and return its id.
    pub async fn record_sample(&self) -> i64 {
        self.record_one("admin.signed_in", activity::Actor::admin(self.owner_admin))
            .await
    }

    /// Record `n` lines through the real write path, one transaction each.
    pub async fn record_n(&self, n: usize) {
        for i in 0..n {
            let (action, actor) = match i % 3 {
                0 => ("admin.signed_in", activity::Actor::admin(self.owner_admin)),
                1 => (
                    "agents.home_set",
                    activity::Actor::agent("scout", self.owner_admin),
                ),
                _ => ("connection.healthy", activity::Actor::system()),
            };
            self.record_one(action, actor).await;
        }
    }

    async fn record_one(&self, action: &str, actor: activity::Actor) -> i64 {
        let mut tx = self.app.begin().await.expect("begin");
        let id = activity::record(
            &mut tx,
            activity::Entry {
                actor,
                action,
                target: activity::Target::new("admin", self.owner_admin),
                details: serde_json::json!({"note": "sample"}),
            },
        )
        .await
        .expect("record a line");
        tx.commit().await.expect("commit");
        id
    }

    /// Insert `n` lines that all happened at the same instant, straight into the table (as owner).
    /// Their hashes are placeholders: use this to test paging, not the chain.
    pub async fn record_n_at_same_instant(&self, n: i64) {
        self.insert_lines_at(
            n,
            "2026-12-01T10:00:00.000001Z",
            "admin.signed_in",
            "person",
        )
        .await;
    }

    /// Insert `n` placeholder-hash lines at `at` for `actor_kind` (`person` uses the stand-in
    /// admin id, `agent` uses `scout` owned by it, `system` has no id).
    pub async fn insert_lines_at(&self, n: i64, at: &str, action: &str, actor_kind: &str) {
        sqlx::query(
            "INSERT INTO audit_log \
                 (community_id, seq, hash, action, detail, created_at, \
                  actor_kind, actor_id, owner_admin_id, target_kind, target_id) \
             SELECT $1, base.seq + g, sha256(convert_to(gen_random_uuid()::text, 'UTF8')), \
                    $3, '{}'::jsonb, $2::timestamptz, \
                    $4, \
                    CASE $4 WHEN 'person' THEN $5 WHEN 'agent' THEN 'scout' END, \
                    CASE $4 WHEN 'agent' THEN $5::uuid END, \
                    'admin', $5 \
             FROM (SELECT coalesce(max(seq), 0) AS seq FROM audit_log WHERE community_id = $1) base, \
                  generate_series(1, $6::bigint) g",
        )
        .bind(buzz_core::tenant::SS_COMMUNITY_ID)
        .bind(at)
        .bind(action)
        .bind(actor_kind)
        .bind(self.owner_admin.to_string())
        .bind(n)
        .execute(&self.owner)
        .await
        .expect("insert placeholder lines");
    }
}

// ---- TestApp: the admin routes over a throwaway database --------------------------------------

/// An admin made for a test, with the device key they "sign in" with.
#[derive(Debug, Clone)]
pub struct TestAdmin {
    /// The admin's id.
    pub id: Uuid,
    /// Their email (under example.test).
    pub email: String,
    /// The role they were created with.
    pub role: Role,
    /// The 64 hex character device key the test client presents as this admin.
    pub device: String,
}

// Used by Task 9's sign-in tests; unused until it lands.
#[allow(dead_code)]
/// One mail the fake mailer was asked to send. Task 9 implements its `EmailSender` on
/// [`FakeMailer`] and fills this in.
#[derive(Debug, Clone)]
pub struct SentMail {
    /// Recipient.
    pub to: String,
    /// Subject line.
    pub subject: String,
    /// Plain text body.
    pub text: String,
}

// Used by Task 9's sign-in tests; unused until it lands.
#[allow(dead_code)]
/// Collects mail instead of sending it.
#[derive(Clone, Default)]
pub struct FakeMailer {
    sent: Arc<Mutex<Vec<SentMail>>>,
}

#[allow(dead_code)]
impl FakeMailer {
    /// Record one mail.
    pub fn push(&self, mail: SentMail) {
        self.sent.lock().expect("mailer lock").push(mail);
    }

    /// The newest mail, if any was sent.
    pub fn last(&self) -> Option<SentMail> {
        self.sent.lock().expect("mailer lock").last().cloned()
    }
}

/// What a test client got back.
pub struct TestResponse {
    status: u16,
    body: Vec<u8>,
}

impl TestResponse {
    /// The HTTP status as a number.
    pub fn status(&self) -> u16 {
        self.status
    }

    /// The body as text.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    /// The body as JSON (`Null` when it is not JSON).
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// Sends requests to the test router, signed in as one admin or as nobody.
#[derive(Clone)]
pub struct TestClient {
    router: Router,
    device: Option<String>,
}

impl TestClient {
    async fn send(&self, method: Method, uri: &str, body: Option<String>) -> TestResponse {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(device) = &self.device {
            request = request.header(TEST_DEVICE_HEADER, device);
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

    /// GET.
    pub async fn get(&self, uri: &str) -> TestResponse {
        self.send(Method::GET, uri, None).await
    }

    /// POST with a JSON body.
    #[allow(dead_code)] // Task 9
    pub async fn post(&self, uri: &str, body: Value) -> TestResponse {
        self.send(Method::POST, uri, Some(body.to_string())).await
    }

    /// PUT with a JSON body.
    pub async fn put(&self, uri: &str, body: Value) -> TestResponse {
        self.send(Method::PUT, uri, Some(body.to_string())).await
    }

    /// PATCH with a JSON body.
    pub async fn patch(&self, uri: &str, body: Value) -> TestResponse {
        self.send(Method::PATCH, uri, Some(body.to_string())).await
    }

    /// DELETE with no body.
    pub async fn delete(&self, uri: &str) -> TestResponse {
        self.send(Method::DELETE, uri, None).await
    }

    /// DELETE with a JSON body.
    pub async fn delete_with(&self, uri: &str, body: Value) -> TestResponse {
        self.send(Method::DELETE, uri, Some(body.to_string())).await
    }

    /// PATCH with raw text (to send bodies that are not valid JSON objects).
    pub async fn patch_raw(&self, uri: &str, body: &str) -> TestResponse {
        self.send(Method::PATCH, uri, Some(body.to_owned())).await
    }
}

/// The header the test sign-in layer reads. In deployment Task 9's NIP-98 check does this job.
const TEST_DEVICE_HEADER: &str = "x-test-device";

/// Stand-in for Task 9's sign-in layer: resolve the device key in the header with the real
/// lookup ([`super::permission::load_current_admin`], the same one deployment uses) and put the
/// result into the request. A request with no header, or an unknown, signed-out or removed
/// device, carries no admin and gets 401 from the extractor.
async fn test_sign_in(
    State(pool): State<sqlx::PgPool>,
    mut request: Request,
    next: Next,
) -> Response {
    let device = request
        .headers()
        .get(TEST_DEVICE_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    if let Some(device) = device {
        if let Ok(Some(admin)) = super::permission::load_current_admin(&pool, &device).await {
            request.extensions_mut().insert(admin);
        }
    }
    next.run(request).await
}

/// The Signal Story admin routes over a throwaway database, signed in through the real device
/// lookup. Later tasks add their routes and helpers here.
pub struct TestApp {
    /// The throwaway database.
    pub db: TestDb,
    /// The only Everything admin at the start (test admin `ada`, ada@example.test).
    pub owner_admin: TestAdmin,
    /// The fake mailer (filled by Task 9's sender).
    #[allow(dead_code)]
    pub mailer: FakeMailer,
    /// What the connections routes and scheduler share (pool, test key, the registered checks).
    pub connections: Arc<super::connections::ConnectionsState>,
    /// The clock the Phase 6 routes read. Real time until a test sets it.
    pub clock: Arc<ManualClock>,
    router: Router,
}

/// A clock a test can move: real time until [`ManualClock::set`], then frozen at that instant.
#[derive(Debug, Default)]
pub struct ManualClock {
    fixed: Mutex<Option<chrono::DateTime<chrono::Utc>>>,
}

impl ManualClock {
    /// Freeze the clock at `at`.
    pub fn set(&self, at: chrono::DateTime<chrono::Utc>) {
        if let Ok(mut fixed) = self.fixed.lock() {
            *fixed = Some(at);
        }
    }
}

impl buzz_core::ss::clock::Clock for ManualClock {
    fn now(&self) -> chrono::DateTime<chrono::Utc> {
        self.fixed
            .lock()
            .ok()
            .and_then(|fixed| *fixed)
            .unwrap_or_else(chrono::Utc::now)
    }
}

/// The secrets key every `TestApp` seals connection keys with.
pub const TEST_SECRETS_KEK: [u8; 32] = [0x5e; 32];

impl TestApp {
    /// A fresh database with one Everything admin.
    pub async fn new() -> Self {
        Self::with_checks(super::connections::Checks::new()).await
    }

    /// [`TestApp::new`] with these connection checks registered.
    pub async fn with_checks(checks: super::connections::Checks) -> Self {
        Self::with_checks_and_kek(checks, Some(TEST_SECRETS_KEK)).await
    }

    /// [`TestApp::with_checks`] with the secrets key set to `kek` (`None`: the server has none).
    pub async fn with_checks_and_kek(
        checks: super::connections::Checks,
        kek: Option<[u8; 32]>,
    ) -> Self {
        Self::with_all(checks, kek, None).await
    }

    /// [`TestApp::new`] with the Phase 6 routes wired to `wiring` (a moved clock, the approvals that
    /// exist, a stand-in port).
    pub async fn with_wiring(wiring: super::p6::Wiring) -> Self {
        Self::with_all(
            super::connections::Checks::new(),
            Some(TEST_SECRETS_KEK),
            Some(wiring),
        )
        .await
    }

    async fn with_all(
        checks: super::connections::Checks,
        kek: Option<[u8; 32]>,
        wiring: Option<super::p6::Wiring>,
    ) -> Self {
        let db = TestDb::new().await;
        let connections = super::connections::ConnectionsState::new(
            db.app.clone(),
            kek.map(|k| Arc::new(zeroize::Zeroizing::new(k))),
            Arc::new(checks),
        );
        // Without a wiring of its own the Phase 6 routes read `clock`, which a test moves with
        // `TestApp::clock`; a test that brings its own wiring brings its own clock.
        let clock = Arc::new(ManualClock::default());
        let wiring = wiring.unwrap_or_else(|| super::p6::Wiring::with_clock(clock.clone()));
        let router = Router::new()
            .merge(super::admins::router(db.app.clone()))
            .merge(super::settings::router(db.app.clone()))
            .merge(super::activity::router(db.app.clone()))
            .merge(super::connections::router(Arc::clone(&connections)))
            .merge(super::p6::routes(db.app.clone(), &wiring))
            .merge(super::leads::routes(db.app.clone()))
            .merge(super::pipeline::routes(
                db.app.clone(),
                Arc::new(buzz_core::ss::clock::SystemClock),
            ))
            .layer(middleware::from_fn_with_state(db.app.clone(), test_sign_in));
        let owner_admin = Self::make_admin(&db, "ada@example.test", "Ada", Role::Everything).await;
        Self {
            db,
            owner_admin,
            mailer: FakeMailer::default(),
            connections,
            clock,
            router,
        }
    }

    async fn make_admin(db: &TestDb, email: &str, name: &str, role: Role) -> TestAdmin {
        let mut conn = db.app.acquire().await.expect("acquire");
        let id = buzz_db::ss_admins::insert(&mut conn, email, name, role.as_str(), None)
            .await
            .expect("insert the test admin");
        let device = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        sqlx::query(
            "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform) \
             VALUES ($1, $2, 'Test laptop', 'macos')",
        )
        .bind(&device)
        .bind(id)
        .execute(&mut *conn)
        .await
        .expect("insert the test device");
        TestAdmin {
            id,
            email: email.to_owned(),
            role,
            device,
        }
    }

    /// Make another admin with `role`, signed in on one device.
    pub async fn admin(&self, role: Role) -> TestAdmin {
        let tag = Uuid::new_v4().simple().to_string();
        let email = format!("admin-{}@example.test", &tag[..12]);
        Self::make_admin(&self.db, &email, "Test admin", role).await
    }

    /// A client that signs every request with `admin`'s device key.
    pub fn as_admin(&self, admin: &TestAdmin) -> TestClient {
        TestClient {
            router: self.router.clone(),
            device: Some(admin.device.clone()),
        }
    }

    /// A client for `routes` (the routes of the module under test, built by the test with its own
    /// state) behind the same test sign-in, signed in as `admin`.
    pub fn client_for(&self, routes: Router, admin: &TestAdmin) -> TestClient {
        TestClient {
            router: routes.layer(middleware::from_fn_with_state(
                self.db.app.clone(),
                test_sign_in,
            )),
            device: Some(admin.device.clone()),
        }
    }

    /// A client that signs every request with `admin`'s device key and also reaches the routes of
    /// `extra` (a Phase 2 router a test builds itself), behind the same sign-in stand-in.
    pub fn as_admin_with(&self, admin: &TestAdmin, extra: Router) -> TestClient {
        let extra = extra.layer(middleware::from_fn_with_state(
            self.db.app.clone(),
            test_sign_in,
        ));
        TestClient {
            router: self.router.clone().merge(extra),
            device: Some(admin.device.clone()),
        }
    }

    /// A client with no sign-in that reaches the routes of `extra` (see [`Self::as_admin_with`]).
    pub fn anonymous_with(&self, extra: Router) -> TestClient {
        let extra = extra.layer(middleware::from_fn_with_state(
            self.db.app.clone(),
            test_sign_in,
        ));
        TestClient {
            router: self.router.clone().merge(extra),
            device: None,
        }
    }

    /// A client with no sign-in.
    pub fn anonymous(&self) -> TestClient {
        TestClient {
            router: self.router.clone(),
            device: None,
        }
    }

    /// GET without signing in.
    #[allow(dead_code)] // Task 9
    pub async fn get(&self, uri: &str) -> TestResponse {
        self.anonymous().get(uri).await
    }

    /// POST without signing in.
    #[allow(dead_code)] // Task 9
    pub async fn post(&self, uri: &str, body: Value) -> TestResponse {
        self.anonymous().post(uri, body).await
    }
}

/// A short fingerprint of every migration file (names and bytes, in order).
fn migrations_fingerprint() -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("read the migrations directory")
        .map(|entry| entry.expect("migration entry").path())
        .collect();
    files.sort();
    let mut hasher = Sha256::new();
    for file in files {
        hasher.update(file.file_name().expect("file name").as_encoded_bytes());
        hasher.update(std::fs::read(&file).expect("read a migration"));
    }
    hex::encode(&hasher.finalize()[..8])
}

/// The migrations are embedded into `buzz-db` when it is compiled (by the SQLx migrate macro), but the
/// template is named after the files on disk. After editing a `.sql` file without rebuilding
/// `buzz-db`, the migrator would apply the OLD text under the NEW name, and that wrong template
/// would then be reused by every later run. Compare what was applied (sqlx records the SHA-384 of
/// each file's text) with the files now on disk; `Some(message)` when they differ.
async fn embedded_migrations_differ_from_disk(pool: &PgPool) -> Option<String> {
    let applied: Vec<(i64, Vec<u8>)> =
        sqlx::query_as("SELECT version, checksum FROM _sqlx_migrations ORDER BY version")
            .fetch_all(pool)
            .await
            .expect("read the migration ledger");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    for (version, checksum) in applied {
        let prefix = format!("{version:04}_");
        let Some(file) = std::fs::read_dir(&dir)
            .expect("read the migrations directory")
            .map(|entry| entry.expect("migration entry").path())
            .find(|path| {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".sql"))
            })
        else {
            return Some(format!(
                "migration {version} was applied but has no file on disk: rebuild buzz-db"
            ));
        };
        let text = std::fs::read(&file).expect("read a migration");
        if sha2::Sha384::digest(&text).as_slice() != checksum.as_slice() {
            return Some(format!(
                "migration {} on disk differs from the one compiled into buzz-db: touch \
                 crates/buzz-db/src/runtime/migration.rs (or run `cargo clean -p buzz-db`) and run again",
                file.display()
            ));
        }
    }
    // A file on disk that the compiled-in set lacks (added after buzz-db was last built): the
    // template would silently miss it. Compiler caches that key on source text alone (sccache)
    // keep serving the old migration set until the source of `migration.rs` changes.
    let applied_versions: std::collections::HashSet<i64> =
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations")
            .fetch_all(pool)
            .await
            .expect("read the migration versions")
            .into_iter()
            .collect();
    for entry in std::fs::read_dir(&dir).expect("read the migrations directory") {
        let name = entry
            .expect("migration entry")
            .file_name()
            .to_string_lossy()
            .into_owned();
        let version = name
            .split('_')
            .next()
            .and_then(|digits| digits.parse::<i64>().ok());
        if let Some(version) = version.filter(|_| name.ends_with(".sql")) {
            if !applied_versions.contains(&version) {
                return Some(format!(
                    "migration {name} is on disk but was not compiled into buzz-db: change \
                     crates/buzz-db/src/runtime/migration.rs (a compiler cache keyed on source text \
                     ignores a mere touch) and run again"
                ));
            }
        }
    }
    None
}

/// Make sure the migrated template exists and return its name. Safe to call from many test
/// processes at once: one builds it under an advisory lock, the rest wait and reuse it. The lock
/// only covers processes connected to the same database; when each test has its own (the
/// PostgreSQL lane), several may build, and the first to publish wins (see the rename below).
async fn ensure_template(admin: &PgPool, admin_url: &str) -> String {
    let template = format!("ss_tpl_{}", migrations_fingerprint());
    let mut lock: sqlx::pool::PoolConnection<sqlx::Postgres> =
        admin.acquire().await.expect("acquire admin connection");
    let conn: &mut PgConnection = &mut lock;
    sqlx::query("SELECT pg_advisory_lock(5353054)")
        .execute(&mut *conn)
        .await
        .expect("take the template lock");
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
            .bind(&template)
            .fetch_one(&mut *conn)
            .await
            .expect("look for the template");
    if !exists {
        // Build under a temporary name and rename at the end, so a crashed build never leaves
        // a half-migrated database under the real template name.
        let building = format!("ss_tpl_building_{}", Uuid::new_v4().simple());
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {building}")))
            .execute(&mut *conn)
            .await
            .expect("create the template database");
        let options = PgConnectOptions::from_str(admin_url)
            .expect("parse the test database url")
            .database(&building);
        let pool = PgPoolOptions::new()
            .max_connections(2)
            .connect_with(options)
            .await
            .expect("connect to the template database");
        buzz_db::migration::run_migrations(&pool)
            .await
            .expect("run migrations as owner");
        let stale = embedded_migrations_differ_from_disk(&pool).await;
        pool.close().await;
        if let Some(message) = stale {
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS {building}"
            )))
            .execute(&mut *conn)
            .await
            .expect("drop the stale template");
            panic!("{message}");
        }
        match sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "ALTER DATABASE {building} RENAME TO {template}"
        )))
        .execute(&mut *conn)
        .await
        {
            Ok(_) => {}
            // Another process published the same template first (42P04, duplicate_database). The
            // advisory lock cannot prevent this under the PostgreSQL lane: advisory locks belong
            // to one database, and that lane gives every test its own database, so two tests that
            // both saw no template both built one. Theirs is identical (same fingerprint), so
            // drop ours and use it.
            Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("42P04") => {
                sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                    "DROP DATABASE IF EXISTS {building}"
                )))
                .execute(&mut *conn)
                .await
                .expect("drop the duplicate template build");
            }
            Err(error) => panic!("publish the template: {error:?}"),
        }
    }
    sqlx::query("SELECT pg_advisory_unlock(5353054)")
        .execute(&mut *conn)
        .await
        .expect("release the template lock");
    template
}

impl Drop for TestDb {
    fn drop(&mut self) {
        let admin_url = self.admin_url.clone();
        let name = self.name.clone();
        // Drop runs inside the test's runtime, so use a thread with its own small runtime.
        let _ = std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                if let Ok(admin) = PgPoolOptions::new()
                    .max_connections(1)
                    .connect(&admin_url)
                    .await
                {
                    let _ = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                        "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
                    )))
                    .execute(&admin)
                    .await;
                }
            });
        })
        .join();
    }
}
