//! Postgres-backed proofs for the connections framework: sealed keys, the health-check trait, the
//! failure threshold, the one-machine-at-a-time scheduler and the routes.
//!
//! Each test names the guard it depends on; removing that guard makes the test fail.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (module name contains `postgres_tests`). Run locally with
//! `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`.

use std::future::Future;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use buzz_core::ss::roles::Role;
use serde_json::{json, Value};
use sqlx::Row;

use super::scheduler::{Scheduler, TickReport};
use super::{
    claim, open_sealed, record_outcome, run_claimed, save, CheckResult, Checks, ConnectionKind,
    ConnectionsState, HealthCheck, Recorded,
};
use crate::ss::activity::Actor;
use crate::ss::settings;
use crate::ss::test_support::{TestApp, TEST_SECRETS_KEK};

// ---- fakes ------------------------------------------------------------------------------------

#[derive(Clone)]
enum Behaviour {
    Ok(Value),
    Fail(String),
    Hang,
    Panic,
}

/// A check that does what the test says and remembers how it was called.
#[derive(Clone)]
struct FakeCheck {
    kind: ConnectionKind,
    behaviour: Arc<Mutex<Behaviour>>,
    delay: Duration,
    calls: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<Seen>>>,
}

/// One call the check saw: the key it was given and the config.
type Seen = (Option<String>, Value);

impl FakeCheck {
    fn new(kind: &str, behaviour: Behaviour) -> Self {
        Self {
            kind: ConnectionKind::parse(kind).expect("a real kind"),
            behaviour: Arc::new(Mutex::new(behaviour)),
            delay: Duration::ZERO,
            calls: Arc::new(AtomicUsize::new(0)),
            seen: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn passing(kind: &str) -> Self {
        Self::new(kind, Behaviour::Ok(json!({})))
    }

    fn failing(kind: &str, code: &str) -> Self {
        Self::new(kind, Behaviour::Fail(code.to_owned()))
    }

    /// Counts its calls into `calls` and takes 300 ms, so two machines that both ran would overlap.
    fn counting(kind: &str, calls: Arc<AtomicUsize>) -> Self {
        let mut check = Self::passing(kind);
        check.calls = calls;
        check.delay = Duration::from_millis(300);
        check
    }

    fn set(&self, behaviour: Behaviour) {
        *self.behaviour.lock().unwrap() = behaviour;
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl HealthCheck for FakeCheck {
    fn kind(&self) -> ConnectionKind {
        self.kind
    }

    async fn check(&self, secret: Option<&str>, config: &Value) -> CheckResult {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.seen
            .lock()
            .unwrap()
            .push((secret.map(str::to_owned), config.clone()));
        if !self.delay.is_zero() {
            tokio::time::sleep(self.delay).await;
        }
        let behaviour = self.behaviour.lock().unwrap().clone();
        match behaviour {
            Behaviour::Ok(detail) => CheckResult::Ok { detail },
            Behaviour::Fail(code) => CheckResult::Failed { code },
            Behaviour::Hang => {
                tokio::time::sleep(Duration::from_secs(3600)).await;
                CheckResult::Ok { detail: json!({}) }
            }
            Behaviour::Panic => panic!("the check blew up"),
        }
    }
}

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

/// Everything logged, at every level, while `f` runs on this thread.
struct Logs {
    text: String,
}

async fn capture_logs<F, Fut>(f: F) -> Logs
where
    F: FnOnce() -> Fut,
    Fut: Future,
{
    let sink = Sink::default();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .with_writer(sink.clone())
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    let _ = f().await;
    drop(guard);
    let text = String::from_utf8_lossy(&sink.0.lock().unwrap()).into_owned();
    Logs { text }
}

#[derive(Debug)]
struct ConnRow {
    status: String,
    failures: i32,
    last_error: Option<String>,
    version: i64,
}

struct Alert {
    cleared_at: Option<chrono::DateTime<chrono::Utc>>,
}

/// Another relay machine: its own scheduler over the same database.
struct Machine(Scheduler);

impl Machine {
    async fn scheduler_tick(&self) -> TickReport {
        self.0.tick().await.expect("a tick")
    }
}

impl TestApp {
    /// A database with `check` registered and its connection saved (without running the check).
    async fn with_check(check: FakeCheck) -> Self {
        let kind = check.kind;
        let t = Self::with_checks(Checks::new().with(Arc::new(check))).await;
        t.connect(kind).await;
        t
    }

    /// Save a key for `kind` straight away, without running its check, and let it wait a while:
    /// a save claims its own check (`last_checked_at = now()`), so the row is put back to "never
    /// checked" for the tests that want the scheduler or a manual check to find it due.
    async fn connect(&self, kind: ConnectionKind) {
        save(
            &self.connections,
            self.owner_admin.id,
            kind,
            Some(&format!("test-key-for-{kind}")),
            None,
        )
        .await
        .expect("save a key");
        sqlx::query("UPDATE ss_connections SET last_checked_at = NULL WHERE kind = $1")
            .bind(kind.as_str())
            .execute(&self.db.owner)
            .await
            .expect("let the account wait");
    }

    async fn connection(&self, kind: &str) -> ConnRow {
        let row = sqlx::query(
            "SELECT status, consecutive_failures, last_error_code, settings_version \
             FROM ss_connections WHERE kind = $1",
        )
        .bind(kind)
        .fetch_one(&self.db.owner)
        .await
        .expect("read the connection");
        ConnRow {
            status: row.get("status"),
            failures: row.get("consecutive_failures"),
            last_error: row.get("last_error_code"),
            version: row.get("settings_version"),
        }
    }

    async fn alerts(&self, kind: &str) -> Vec<Alert> {
        sqlx::query(
            "SELECT cleared_at FROM ss_alerts \
             WHERE kind = 'connection_needs_attention' AND target = $1",
        )
        .bind(kind)
        .fetch_all(&self.db.owner)
        .await
        .expect("read alerts")
        .into_iter()
        .map(|row| Alert {
            cleared_at: row.get("cleared_at"),
        })
        .collect()
    }

    async fn open_secret(&self, kind: &str) -> String {
        let row = sqlx::query("SELECT sealed_secret, kek_id FROM ss_connections WHERE kind = $1")
            .bind(kind)
            .fetch_one(&self.db.owner)
            .await
            .expect("read the sealed key");
        let stored: Vec<u8> = row.get("sealed_secret");
        let kek_id: String = row.get("kek_id");
        open_sealed(
            &TEST_SECRETS_KEK,
            ConnectionKind::parse(kind).expect("a kind"),
            &kek_id,
            &stored,
        )
        .expect("open the sealed key")
        .as_str()
        .to_owned()
    }

    async fn lines(&self, action: &str) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
            .bind(action)
            .fetch_one(&self.db.owner)
            .await
            .expect("count lines")
    }

    fn scheduler(&self) -> Scheduler {
        Scheduler::new(Arc::clone(&self.connections))
    }

    async fn scheduler_tick(&self) -> TickReport {
        self.scheduler().tick().await.expect("a tick")
    }

    fn second_instance(&self) -> Machine {
        Machine(self.scheduler())
    }

    /// Make every connected account due, then tick.
    async fn run_scheduler_tick_due_all(&self) -> TickReport {
        self.make_all_due().await;
        self.scheduler_tick().await
    }

    async fn make_all_due(&self) {
        sqlx::query(
            "UPDATE ss_connections SET last_checked_at = now() - interval '1 day' \
             WHERE status <> 'not_connected'",
        )
        .execute(&self.db.owner)
        .await
        .expect("backdate");
    }
}

fn with_state(t: &TestApp, timeout: Duration) -> ConnectionsState {
    ConnectionsState {
        pool: t.connections.pool.clone(),
        kek: t.connections.kek.clone(),
        checks: Arc::clone(&t.connections.checks),
        check_timeout: timeout,
    }
}

// ---- keys -------------------------------------------------------------------------------------

/// Guards: the trim on save, the seal, and that no body or log line carries the key.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn secret_is_trimmed_sealed_and_never_returned() {
    let t =
        TestApp::with_checks(Checks::new().with(Arc::new(FakeCheck::passing("cloudflare")))).await;
    let key = "cf_abcdefghijklmnop1234";
    let mut posted = None;
    let mut listed = None;
    let mut checked = None;
    let logs = capture_logs(|| async {
        posted = Some(
            t.as_admin(&t.owner_admin)
                .post(
                    "/api/ss/connections/cloudflare",
                    json!({"secret": "  cf_abcdefghijklmnop1234\n", "config": {"zone": "signalstory.co.za"}}),
                )
                .await,
        );
        listed = Some(t.as_admin(&t.owner_admin).get("/api/ss/connections").await);
        t.make_all_due().await;
        checked = Some(
            t.as_admin(&t.owner_admin)
                .post("/api/ss/connections/cloudflare/check", json!({}))
                .await,
        );
        t.run_scheduler_tick_due_all().await;
    })
    .await;
    let posted = posted.unwrap();
    let body = listed.unwrap().text();
    assert_eq!(posted.status(), 200, "{}", posted.text());
    assert!(!body.contains(key));
    assert!(body.contains("\"secretLast4\":\"1234\""));
    assert!(
        !posted.text().contains(key),
        "the save answer echoes the key"
    );
    assert!(!checked.unwrap().text().contains(key));
    // The logs are not empty (the check logged), and none of them has the key or any of it.
    assert!(logs.text.contains("connection check"), "{}", logs.text);
    assert!(!logs.text.contains(key));
    assert!(!logs.text.contains("abcdefghijklmnop"));
    assert_eq!(t.open_secret("cloudflare").await, key);
    // Sealed, not stored as text, and the activity line carries only the kind.
    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT sealed_secret FROM ss_connections WHERE kind = 'cloudflare'")
            .fetch_one(&t.db.owner)
            .await
            .unwrap();
    assert!(!stored.windows(key.len()).any(|w| w == key.as_bytes()));
    let line = t.db.last_activity().await;
    assert!(!line.details.to_string().contains("abcdefghijklmnop"));
    let all_lines: Vec<Value> = sqlx::query_scalar("SELECT detail FROM audit_log")
        .fetch_all(&t.db.owner)
        .await
        .unwrap();
    assert!(all_lines
        .iter()
        .all(|d| !d.to_string().contains("abcdefghijklmnop")));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_check_gets_the_opened_key_and_the_saved_config() {
    let check = FakeCheck::passing("github");
    let t = TestApp::with_checks(Checks::new().with(Arc::new(check.clone()))).await;
    let answer = t
        .as_admin(&t.owner_admin)
        .post(
            "/api/ss/connections/github",
            json!({"secret": " ghp_0123456789abcdef \n", "config": {"org": "example-org"}}),
        )
        .await;
    assert_eq!(answer.status(), 200);
    let json = answer.json();
    assert_eq!(json["status"], "healthy");
    assert_eq!(json["check"], json!({"ok": true}));
    assert_eq!(json["secretLast4"], "cdef");
    let seen = check.seen.lock().unwrap().clone();
    assert_eq!(
        seen,
        vec![(
            Some("ghp_0123456789abcdef".to_owned()),
            json!({"org": "example-org"})
        )]
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failed_check_on_save_is_reported_and_counted() {
    let check = FakeCheck::failing("cloudflare", "token_inactive");
    let t = TestApp::with_checks(Checks::new().with(Arc::new(check))).await;
    let answer = t
        .as_admin(&t.owner_admin)
        .post(
            "/api/ss/connections/cloudflare",
            json!({"secret": "cf_a_long_enough_key"}),
        )
        .await;
    let json = answer.json();
    assert_eq!(json["status"], "checking");
    assert_eq!(
        json["check"],
        json!({"ok": false, "code": "token_inactive"})
    );
    assert_eq!(json["lastErrorCode"], "token_inactive");
    assert_eq!(t.connection("cloudflare").await.failures, 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn bad_keys_and_bad_bodies_are_refused_and_nothing_is_stored() {
    let t = TestApp::new().await;
    let post = |body: Value| {
        let client = t.as_admin(&t.owner_admin);
        async move { client.post("/api/ss/connections/cloudflare", body).await }
    };
    let cases = [
        (json!({"secret": "   \n"}), "secret_empty"),
        (
            json!({"secret": "abc\ndef-ghi-jkl"}),
            "secret_bad_characters",
        ),
        (
            json!({"secret": "abc\u{0}def-ghi"}),
            "secret_bad_characters",
        ),
        (json!({"secret": "x".repeat(2049)}), "secret_too_long"),
        (
            json!({"secret": "a-real-looking-key", "config": ["not", "an", "object"]}),
            "bad_config",
        ),
        (
            json!({"secret": "a-real-looking-key", "config": {"big": "x".repeat(5000)}}),
            "bad_config",
        ),
        (json!({"secret": 12345678}), "bad_body"),
    ];
    for (body, code) in cases {
        let answer = post(body).await;
        assert_eq!(answer.status(), 400, "{code}: {}", answer.text());
        assert_eq!(answer.json()["error"], code);
    }
    let answer = t
        .as_admin(&t.owner_admin)
        .post(
            "/api/ss/connections/nonsense",
            json!({"secret": "a-real-looking-key"}),
        )
        .await;
    assert_eq!(answer.status(), 404);
    assert_eq!(answer.json()["error"], "unknown_connection");
    assert_eq!(t.connection("cloudflare").await.status, "not_connected");
    assert_eq!(t.lines("connection.connected").await, 0);
}

/// Guard: no key can be saved without `SS_SECRETS_KEK` (fail closed).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn without_the_secrets_key_nothing_is_saved() {
    let t = TestApp::with_checks_and_kek(Checks::new(), None).await;
    let answer = t
        .as_admin(&t.owner_admin)
        .post(
            "/api/ss/connections/cloudflare",
            json!({"secret": "a-real-looking-key"}),
        )
        .await;
    assert_eq!(answer.status(), 503);
    assert_eq!(answer.json()["error"], "secrets_key_missing");
    assert_eq!(t.connection("cloudflare").await.status, "not_connected");
    // An account that is not reached with a key (PayFast is shared with Colony) needs none.
    let answer = t
        .as_admin(&t.owner_admin)
        .post("/api/ss/connections/payfast", json!({"config": {"a": 1}}))
        .await;
    assert_eq!(answer.status(), 200, "{}", answer.text());
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_short_key_is_kept_but_its_last_four_are_not_shown() {
    let t = TestApp::new().await;
    t.as_admin(&t.owner_admin)
        .post("/api/ss/connections/logo_dev", json!({"secret": "abc1234"}))
        .await;
    let body = t
        .as_admin(&t.owner_admin)
        .get("/api/ss/connections")
        .await
        .json();
    let row = body["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["kind"] == "logo_dev")
        .unwrap()
        .clone();
    assert_eq!(row["secretLast4"], Value::Null);
    assert_eq!(t.open_secret("logo_dev").await, "abc1234");
}

// ---- saving -----------------------------------------------------------------------------------

/// Guard: the save is its own claim (`last_checked_at = now()` in the save's update). Right after
/// the save commits, a scheduler tick and a manual check find nothing to run, so the one check that
/// follows the save is the only one and one bad key counts as one failure, not two.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_save_racing_a_scheduler_tick_counts_one_failure() {
    let check = FakeCheck::failing("github", "bad_credentials");
    let t = TestApp::with_checks(Checks::new().with(Arc::new(check.clone()))).await;
    let claimed = save(
        &t.connections,
        t.owner_admin.id,
        ConnectionKind::Github,
        Some("a-github-key-0001"),
        None,
    )
    .await
    .unwrap();
    // The milliseconds after the commit: the scheduler ticks, and someone asks for a check.
    let report = t.scheduler_tick().await;
    assert_eq!(
        report.checked, 0,
        "the scheduler must not claim a fresh save"
    );
    let manual = t
        .as_admin(&t.owner_admin)
        .post("/api/ss/connections/github/check", json!({}))
        .await
        .json();
    assert_eq!(manual["skipped"], true);
    assert_eq!(t.scheduler_tick().await.checked, 0);
    // The save's own check runs once.
    run_claimed(&t.connections, &claimed).await.unwrap();
    assert_eq!(check.calls(), 1);
    let row = t.connection("github").await;
    assert_eq!((row.status.as_str(), row.failures), ("checking", 1));
    assert!(t.alerts("github").await.is_empty());
}

/// The same through the route: save, then the scheduler and a manual check straight after.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn saving_through_the_route_runs_one_check_and_one_failure() {
    let check = FakeCheck::failing("github", "bad_credentials");
    let t = TestApp::with_checks(Checks::new().with(Arc::new(check.clone()))).await;
    let answer = t
        .as_admin(&t.owner_admin)
        .post(
            "/api/ss/connections/github",
            json!({"secret": "a-github-key-0001"}),
        )
        .await;
    assert_eq!(answer.status(), 200, "{}", answer.text());
    assert_eq!(t.scheduler_tick().await.checked, 0);
    let manual = t
        .as_admin(&t.owner_admin)
        .post("/api/ss/connections/github/check", json!({}))
        .await
        .json();
    assert_eq!(manual["skipped"], true);
    assert_eq!(check.calls(), 1);
    assert_eq!(t.connection("github").await.failures, 1);
}

/// Guard: a first save of an account that is reached with a key needs the key. Nothing is stored,
/// the account is not counted as connected, and no activity line is written.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_first_save_without_a_key_is_refused() {
    let t = TestApp::new().await;
    for body in [json!({}), json!({"config": {"zone": "signalstory.co.za"}})] {
        let answer = t
            .as_admin(&t.owner_admin)
            .post("/api/ss/connections/cloudflare", body)
            .await;
        assert_eq!(answer.status(), 422, "{}", answer.text());
        assert_eq!(answer.json()["error"], "key_required");
    }
    let row = t.connection("cloudflare").await;
    assert_eq!(row.status, "not_connected");
    assert_eq!(row.version, 0);
    assert_eq!(t.lines("connection.connected").await, 0);
    let list = t
        .as_admin(&t.owner_admin)
        .get("/api/ss/connections")
        .await
        .json();
    assert_eq!(list["connected"], 0);
    // An account that is not reached with a key still connects without one.
    let answer = t
        .as_admin(&t.owner_admin)
        .post("/api/ss/connections/payfast", json!({}))
        .await;
    assert_eq!(answer.status(), 200, "{}", answer.text());
    assert_eq!(t.connection("payfast").await.status, "checking");
}

/// Guard: a save of config only, on an account that already has its key, changes the config and
/// nothing else: the key stays, and status, failure count and the open alert are not reset.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_config_only_save_leaves_the_status_the_key_and_the_alert_alone() {
    let check = FakeCheck::failing("github", "bad_credentials");
    let t = TestApp::with_check(check.clone()).await;
    t.run_scheduler_tick_due_all().await;
    t.run_scheduler_tick_due_all().await;
    assert_eq!(t.connection("github").await.status, "needs_attention");
    let answer = t
        .as_admin(&t.owner_admin)
        .post(
            "/api/ss/connections/github",
            json!({"config": {"org": "example-org"}}),
        )
        .await;
    assert_eq!(answer.status(), 200, "{}", answer.text());
    let row = t.connection("github").await;
    // Its own check ran and failed again: counted on top of the two before, not from zero.
    assert_eq!((row.status.as_str(), row.failures), ("needs_attention", 3));
    let alerts = t.alerts("github").await;
    assert_eq!(alerts.len(), 1);
    assert!(alerts[0].cleared_at.is_none());
    assert_eq!(t.lines("connection.needs_attention").await, 1);
    assert_eq!(t.open_secret("github").await, "test-key-for-github");
    let seen = check.seen.lock().unwrap().last().cloned().unwrap();
    assert_eq!(seen.0.as_deref(), Some("test-key-for-github"));
    assert_eq!(seen.1, json!({"org": "example-org"}));
}

/// Guard: a save with no `config` keeps the config already saved.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_save_without_config_keeps_the_saved_config() {
    let check = FakeCheck::passing("cloudflare");
    let t = TestApp::with_checks(Checks::new().with(Arc::new(check.clone()))).await;
    let post = |body: Value| {
        let client = t.as_admin(&t.owner_admin);
        async move { client.post("/api/ss/connections/cloudflare", body).await }
    };
    post(json!({"secret": "cf_first_key_value", "config": {"zone": "signalstory.co.za"}})).await;
    post(json!({"secret": "cf_second_key_value"})).await;
    let config: Value = sqlx::query_scalar("SELECT config FROM ss_connections WHERE kind = $1")
        .bind("cloudflare")
        .fetch_one(&t.db.owner)
        .await
        .unwrap();
    assert_eq!(config, json!({"zone": "signalstory.co.za"}));
    assert_eq!(t.open_secret("cloudflare").await, "cf_second_key_value");
    let seen = check.seen.lock().unwrap().last().cloned().unwrap();
    assert_eq!(seen.1, json!({"zone": "signalstory.co.za"}));
}

/// Guard: a new key clears the open alert, so the next failure run is a new alert and one new
/// `connection.needs_attention` line (not a second line for the same open alert).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_new_key_clears_the_open_alert() {
    let check = FakeCheck::failing("github", "bad_credentials");
    let t = TestApp::with_check(check.clone()).await;
    t.run_scheduler_tick_due_all().await;
    t.run_scheduler_tick_due_all().await;
    assert_eq!(t.connection("github").await.status, "needs_attention");
    assert_eq!(t.lines("connection.needs_attention").await, 1);

    let answer = t
        .as_admin(&t.owner_admin)
        .post(
            "/api/ss/connections/github",
            json!({"secret": "a-brand-new-github-key"}),
        )
        .await;
    assert_eq!(answer.status(), 200, "{}", answer.text());
    let alerts = t.alerts("github").await;
    assert_eq!(alerts.len(), 1);
    assert!(
        alerts[0].cleared_at.is_some(),
        "the alert about the old key is over"
    );
    let list = t
        .as_admin(&t.owner_admin)
        .get("/api/ss/connections")
        .await
        .json();
    assert_eq!(list["needYou"], 0);

    // The new key fails too: a new episode, one new alert, one new line.
    t.run_scheduler_tick_due_all().await;
    assert_eq!(t.connection("github").await.status, "needs_attention");
    let alerts = t.alerts("github").await;
    assert_eq!(alerts.len(), 2);
    assert_eq!(alerts.iter().filter(|a| a.cleared_at.is_none()).count(), 1);
    assert_eq!(t.lines("connection.needs_attention").await, 2);
}

/// The key is stored before its check runs. If the outcome cannot be recorded (here: a trigger refuses the alert
/// the first failure raises), the route still answers with the saved
/// account and says the check was not recorded, instead of a 500 over a key that is saved.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_check_that_cannot_be_recorded_after_a_save_is_not_a_server_error() {
    let t = TestApp::with_checks(
        Checks::new().with(Arc::new(FakeCheck::failing("github", "bad_credentials"))),
    )
    .await;
    settings::set_in_tx(
        &t.db.app,
        "connections.failures_before_attention",
        json!(1),
        Actor::admin(t.owner_admin.id),
    )
    .await
    .unwrap();
    for statement in [
        "CREATE FUNCTION refuse_alerts() RETURNS trigger LANGUAGE plpgsql \
         AS $$ BEGIN RAISE EXCEPTION 'alerts are out of reach'; END $$",
        "CREATE TRIGGER refuse_alerts BEFORE INSERT ON ss_alerts \
         FOR EACH ROW EXECUTE FUNCTION refuse_alerts()",
    ] {
        sqlx::query(statement).execute(&t.db.owner).await.unwrap();
    }
    let answer = t
        .as_admin(&t.owner_admin)
        .post(
            "/api/ss/connections/github",
            json!({"secret": "a-github-key-0001"}),
        )
        .await;
    assert_eq!(answer.status(), 200, "{}", answer.text());
    let json = answer.json();
    assert_eq!(
        json["check"],
        json!({"ok": false, "code": "check_not_recorded"})
    );
    assert_eq!(json["status"], "checking");
    assert_eq!(t.open_secret("github").await, "a-github-key-0001");
    // Nothing half-recorded: the outcome's transaction rolled back whole.
    assert_eq!(t.connection("github").await.failures, 0);
}

// ---- who may ----------------------------------------------------------------------------------

/// Guard: every connections route asks for the Everything role's permission.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn only_an_everything_admin_may_use_the_routes() {
    let t = TestApp::with_check(FakeCheck::passing("github")).await;
    let others = [
        Some(t.admin(Role::RunTheDay).await),
        Some(t.admin(Role::SeeMoney).await),
        None,
    ];
    for admin in others {
        let client = match &admin {
            Some(a) => t.as_admin(a),
            None => t.anonymous(),
        };
        let want = if admin.is_some() { 403 } else { 401 };
        assert_eq!(client.get("/api/ss/connections").await.status(), want);
        assert_eq!(
            client
                .post(
                    "/api/ss/connections/github",
                    json!({"secret": "a-real-looking-key"})
                )
                .await
                .status(),
            want
        );
        assert_eq!(
            client
                .post("/api/ss/connections/github/check", json!({}))
                .await
                .status(),
            want
        );
    }
    // Nothing changed.
    assert_eq!(t.open_secret("github").await, "test-key-for-github");
}

// ---- the list ---------------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn list_has_fifteen_rows_in_board_order() {
    let t = TestApp::new().await;
    let body = t
        .as_admin(&t.owner_admin)
        .get("/api/ss/connections")
        .await
        .json();
    let rows = body["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 15);
    assert_eq!(rows[0]["kind"], "whatsapp_business");
    assert_eq!(rows[14]["kind"], "file_storage");
    let kinds: Vec<&str> = rows.iter().map(|r| r["kind"].as_str().unwrap()).collect();
    let want: Vec<&str> = ConnectionKind::ALL.iter().map(|k| k.as_str()).collect();
    assert_eq!(kinds, want);
    assert_eq!(rows[2]["mode"], "shared_with_colony");
    assert_eq!(rows[11]["mode"], "by_browser");
    // The relay sends the kind and the group; the words are the screen's (the i18n catalogue).
    assert_eq!(rows[7]["group"], "building_and_hosting");
    for row in rows {
        for words in ["name", "usedFor", "usedBy"] {
            assert!(row.get(words).is_none(), "{words} is screen text");
        }
    }
    assert_eq!(body["total"], 15);
    assert_eq!(body["connected"], 0);
    assert_eq!(body["needYou"], 0);
    assert!(rows.iter().all(|r| r["status"] == "not_connected"));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn header_counts_come_from_one_grouped_query_and_follow_the_statuses() {
    let t = TestApp::new().await;
    for (kind, status) in [
        ("whatsapp_business", "healthy"),
        ("email_sending", "healthy"),
        ("payfast", "checking"),
        ("github", "needs_attention"),
    ] {
        sqlx::query("UPDATE ss_connections SET status = $2 WHERE kind = $1")
            .bind(kind)
            .bind(status)
            .execute(&t.db.owner)
            .await
            .unwrap();
    }
    let body = t
        .as_admin(&t.owner_admin)
        .get("/api/ss/connections")
        .await
        .json();
    assert_eq!(body["connected"], 3);
    assert_eq!(body["needYou"], 1);
    assert_eq!(body["total"], 15);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_app_role_cannot_delete_a_connection() {
    let t = TestApp::new().await;
    let err = sqlx::query("DELETE FROM ss_connections WHERE kind = 'github'")
        .execute(&t.db.app)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("permission denied"), "{err}");
    let err = sqlx::query(
        "UPDATE ss_connections SET status = 'healthy', sealed_secret = '\\x00'::bytea \
         WHERE kind = 'github'",
    )
    .execute(&t.db.app)
    .await
    .unwrap_err();
    assert!(
        err.to_string().contains("ss_connections_secret_has_kek"),
        "{err}"
    );
}

/// Ruling R121: `ss_alerts` is the one shared definition. A kind is 1 to 64 characters and a target
/// 1 to 200; the app role cannot delete an alert. The alert this task raises fits both limits.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_refuse_a_too_long_kind_or_target_and_cannot_be_deleted_by_the_app() {
    let t = TestApp::new().await;
    let insert = |kind: String, target: String| {
        let pool = t.db.app.clone();
        async move {
            sqlx::query("INSERT INTO ss_alerts (kind, target) VALUES ($1, $2)")
                .bind(kind)
                .bind(target)
                .execute(&pool)
                .await
        }
    };
    for (kind, target) in [
        ("k".repeat(65), "github".to_owned()),
        (String::new(), "github".to_owned()),
        ("connection_needs_attention".to_owned(), "t".repeat(201)),
        ("connection_needs_attention".to_owned(), String::new()),
    ] {
        let err = insert(kind.clone(), target.clone()).await.unwrap_err();
        assert!(
            err.to_string().contains("check constraint"),
            "{} / {}: {err}",
            kind.len(),
            target.len()
        );
    }
    // The longest allowed values, and the alert this task raises, fit.
    insert("k".repeat(64), "t".repeat(200)).await.unwrap();
    let longest_target = ConnectionKind::ALL
        .iter()
        .map(|k| k.as_str().len())
        .max()
        .unwrap();
    assert!(longest_target <= 200 && "connection_needs_attention".len() <= 64);
    insert(
        "connection_needs_attention".to_owned(),
        "google_business_profile".to_owned(),
    )
    .await
    .unwrap();
    let err = sqlx::query("DELETE FROM ss_alerts")
        .execute(&t.db.app)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("permission denied"), "{err}");
}

// ---- failure counting -------------------------------------------------------------------------

/// Guards: the failure threshold, the one open alert, the one activity line.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_failures_need_attention_once() {
    let t = TestApp::with_check(FakeCheck::failing("cloudflare", "token_inactive")).await;
    t.run_scheduler_tick_due_all().await;
    assert_eq!(t.connection("cloudflare").await.status, "checking");
    assert!(t.alerts("cloudflare").await.is_empty());
    t.run_scheduler_tick_due_all().await;
    let row = t.connection("cloudflare").await;
    assert_eq!(row.status, "needs_attention");
    assert_eq!(row.failures, 2);
    assert_eq!(row.last_error.as_deref(), Some("token_inactive"));
    t.run_scheduler_tick_due_all().await;
    assert_eq!(t.connection("cloudflare").await.failures, 3);
    assert_eq!(t.alerts("cloudflare").await.len(), 1);
    assert_eq!(t.lines("connection.needs_attention").await, 1);
    let line = t.db.last_activity().await;
    assert_eq!(line.action, "connection.needs_attention");
    assert_eq!(line.actor_kind, "system");
    assert_eq!(line.target_id, "cloudflare");
    assert_eq!(line.details["code"], "token_inactive");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_threshold_is_the_setting_not_a_constant() {
    let t = TestApp::with_check(FakeCheck::failing("cloudflare", "token_inactive")).await;
    settings::set_in_tx(
        &t.db.app,
        "connections.failures_before_attention",
        json!(1),
        Actor::admin(t.owner_admin.id),
    )
    .await
    .unwrap();
    t.run_scheduler_tick_due_all().await;
    assert_eq!(t.connection("cloudflare").await.status, "needs_attention");
    assert_eq!(t.alerts("cloudflare").await.len(), 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_first_pass_after_attention_clears_the_alert_and_logs_healthy() {
    let check = FakeCheck::failing("github", "bad_credentials");
    let t = TestApp::with_check(check.clone()).await;
    t.run_scheduler_tick_due_all().await;
    t.run_scheduler_tick_due_all().await;
    assert_eq!(t.connection("github").await.status, "needs_attention");
    check.set(Behaviour::Ok(json!({"login": "example"})));
    t.run_scheduler_tick_due_all().await;
    let row = t.connection("github").await;
    assert_eq!(row.status, "healthy");
    assert_eq!(row.failures, 0);
    assert_eq!(row.last_error, None);
    let alerts = t.alerts("github").await;
    assert_eq!(alerts.len(), 1);
    assert!(alerts[0].cleared_at.is_some());
    assert_eq!(t.lines("connection.healthy").await, 1);
    // Staying healthy writes nothing more.
    t.run_scheduler_tick_due_all().await;
    assert_eq!(t.lines("connection.healthy").await, 1);
    // A new run of failures opens a second alert, because the first is cleared.
    check.set(Behaviour::Fail("bad_credentials".to_owned()));
    t.run_scheduler_tick_due_all().await;
    t.run_scheduler_tick_due_all().await;
    assert_eq!(t.alerts("github").await.len(), 2);
    assert_eq!(t.lines("connection.needs_attention").await, 2);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_pass_between_failures_resets_the_count() {
    let check = FakeCheck::failing("github", "bad_credentials");
    let t = TestApp::with_check(check.clone()).await;
    t.run_scheduler_tick_due_all().await;
    check.set(Behaviour::Ok(json!({})));
    t.run_scheduler_tick_due_all().await;
    check.set(Behaviour::Fail("bad_credentials".to_owned()));
    t.run_scheduler_tick_due_all().await;
    let row = t.connection("github").await;
    assert_eq!((row.status.as_str(), row.failures), ("checking", 1));
    assert!(t.alerts("github").await.is_empty());
}

/// Guard: `settings_version`. An outcome of a check that began before a new key was saved is
/// thrown away.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_old_keys_failure_does_not_count_against_a_new_key() {
    let t = TestApp::with_check(FakeCheck::failing("github", "bad_credentials")).await;
    let claimed = claim(&t.connections.pool, ConnectionKind::Github, 0.0)
        .await
        .unwrap()
        .expect("claimed");
    save(
        &t.connections,
        t.owner_admin.id,
        ConnectionKind::Github,
        Some("a-brand-new-github-key"),
        None,
    )
    .await
    .unwrap();
    let before = t.connection("github").await;
    let outcome = record_outcome(
        &t.connections,
        &claimed,
        &CheckResult::Failed {
            code: "bad_credentials".to_owned(),
        },
    )
    .await
    .unwrap();
    assert_eq!(outcome, Recorded::Discarded);
    let after = t.connection("github").await;
    assert_eq!((after.failures, after.status.as_str()), (0, "checking"));
    assert_eq!(after.version, before.version);
}

// ---- running a check --------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_check_that_panics_or_hangs_is_a_failure_not_a_crash() {
    let check = FakeCheck::new("github", Behaviour::Panic);
    let t = TestApp::with_check(check.clone()).await;
    let state = with_state(&t, Duration::from_millis(150));
    let claimed = claim(&state.pool, ConnectionKind::Github, 0.0)
        .await
        .unwrap()
        .unwrap();
    let (result, _) = run_claimed(&state, &claimed).await.unwrap().unwrap();
    assert_eq!(
        result,
        CheckResult::Failed {
            code: "check_crashed".to_owned()
        }
    );

    check.set(Behaviour::Hang);
    let claimed = claim(&state.pool, ConnectionKind::Github, 0.0)
        .await
        .unwrap()
        .unwrap();
    let started = std::time::Instant::now();
    let (result, _) = run_claimed(&state, &claimed).await.unwrap().unwrap();
    assert_eq!(
        result,
        CheckResult::Failed {
            code: "timeout".to_owned()
        }
    );
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(t.connection("github").await.failures, 2);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failure_code_with_odd_characters_is_stored_as_check_failed() {
    let t = TestApp::with_check(FakeCheck::failing("github", "Bearer ghp_secret leaked")).await;
    t.run_scheduler_tick_due_all().await;
    assert_eq!(
        t.connection("github").await.last_error.as_deref(),
        Some("check_failed")
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_kek_that_cannot_open_the_key_is_a_failure_with_its_own_code() {
    let t = TestApp::with_check(FakeCheck::passing("github")).await;
    let state = ConnectionsState {
        pool: t.connections.pool.clone(),
        kek: Some(Arc::new(zeroize::Zeroizing::new([0x01; 32]))),
        checks: Arc::clone(&t.connections.checks),
        check_timeout: Duration::from_secs(5),
    };
    let claimed = claim(&state.pool, ConnectionKind::Github, 0.0)
        .await
        .unwrap()
        .unwrap();
    let (result, _) = run_claimed(&state, &claimed).await.unwrap().unwrap();
    assert_eq!(
        result,
        CheckResult::Failed {
            code: "secret_unreadable".to_owned()
        }
    );
}

// ---- manual check -----------------------------------------------------------------------------

/// Guard: the 60 second gap on a manual check.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_manual_check_is_skipped_when_one_ran_under_a_minute_ago() {
    let check = FakeCheck::passing("github");
    let t = TestApp::with_check(check.clone()).await;
    let admin = t.as_admin(&t.owner_admin);
    let first = admin
        .post("/api/ss/connections/github/check", json!({}))
        .await
        .json();
    assert_eq!(first["skipped"], false);
    assert_eq!(first["check"], json!({"ok": true}));
    assert_eq!(first["status"], "healthy");
    let second = admin
        .post("/api/ss/connections/github/check", json!({}))
        .await
        .json();
    assert_eq!(second["skipped"], true);
    assert_eq!(second["reason"], "checked_recently");
    assert_eq!(check.calls(), 1);
    // After the gap it runs again.
    t.make_all_due().await;
    let third = admin
        .post("/api/ss/connections/github/check", json!({}))
        .await
        .json();
    assert_eq!(third["skipped"], false);
    assert_eq!(check.calls(), 2);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_manual_check_needs_a_connected_account_with_a_check() {
    let t = TestApp::with_checks(Checks::new().with(Arc::new(FakeCheck::passing("github")))).await;
    let admin = t.as_admin(&t.owner_admin);
    let answer = admin
        .post("/api/ss/connections/github/check", json!({}))
        .await;
    assert_eq!(
        (answer.status(), answer.json()["error"].clone()),
        (409, json!("not_connected"))
    );
    let answer = admin
        .post("/api/ss/connections/cloudflare/check", json!({}))
        .await;
    assert_eq!(
        (answer.status(), answer.json()["error"].clone()),
        (409, json!("no_check_yet"))
    );
    let answer = admin
        .post("/api/ss/connections/nonsense/check", json!({}))
        .await;
    assert_eq!(answer.status(), 404);
}

// ---- the scheduler ----------------------------------------------------------------------------

/// Guard: `pg_try_advisory_lock`. Two machines ticking together: one works, the other is told
/// it is not the one.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn only_one_machine_runs_checks() {
    let calls = Arc::new(AtomicUsize::new(0));
    let t = TestApp::with_check(FakeCheck::counting("github", calls.clone())).await;
    let second = t.second_instance();
    let (a, b) = tokio::join!(t.scheduler_tick(), second.scheduler_tick());
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        [a.ran, b.ran].iter().filter(|ran| **ran).count(),
        1,
        "{a:?} {b:?}"
    );
    assert_eq!(a.checked + b.checked, 1);
    assert_eq!(t.connection("github").await.status, "healthy");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_lock_is_free_again_after_a_tick() {
    let t = TestApp::with_check(FakeCheck::passing("github")).await;
    assert!(t.scheduler_tick().await.ran);
    let mut other = t.db.owner.acquire().await.unwrap();
    let got: bool =
        sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtext('ss_connection_checks'))")
            .fetch_one(&mut *other)
            .await
            .unwrap();
    assert!(got, "the lock is still held after the tick");
    assert!(
        !t.scheduler_tick().await.ran,
        "a second session holds it, so the tick must stand down"
    );
}

/// Guard: the lock guard's Drop. A tick that is cancelled while checking must not leave the lock
/// on a pooled connection.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_cancelled_tick_gives_up_the_lock() {
    let t = TestApp::with_check(FakeCheck::new("github", Behaviour::Hang)).await;
    t.make_all_due().await;
    let cancelled = tokio::time::timeout(Duration::from_millis(300), t.scheduler_tick()).await;
    assert!(
        cancelled.is_err(),
        "the tick should still be waiting on the hanging check"
    );
    let mut other = t.db.owner.acquire().await.unwrap();
    for _ in 0..50 {
        let got: bool =
            sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtext('ss_connection_checks'))")
                .fetch_one(&mut *other)
                .await
                .unwrap();
        if got {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("the lock was still held 5 seconds after the tick was cancelled");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn only_connected_accounts_that_are_due_and_have_a_check_run() {
    let github = FakeCheck::passing("github");
    let cloudflare = FakeCheck::passing("cloudflare");
    let payfast = FakeCheck::passing("payfast");
    let t = TestApp::with_checks(
        Checks::new()
            .with(Arc::new(github.clone()))
            .with(Arc::new(cloudflare.clone()))
            .with(Arc::new(payfast.clone())),
    )
    .await;
    // github: connected and never checked. cloudflare: checked a minute ago. payfast: no key.
    t.connect(ConnectionKind::Github).await;
    t.connect(ConnectionKind::Cloudflare).await;
    sqlx::query("UPDATE ss_connections SET last_checked_at = now() - interval '1 minute' WHERE kind = 'cloudflare'")
        .execute(&t.db.owner)
        .await
        .unwrap();
    // A connected account with no registered check is left alone (never claimed).
    t.connect(ConnectionKind::Outscraper).await;
    let report = t.scheduler_tick().await;
    assert_eq!(
        report,
        TickReport {
            ran: true,
            checked: 1
        }
    );
    assert_eq!(
        (github.calls(), cloudflare.calls(), payfast.calls()),
        (1, 0, 0)
    );
    // 16 minutes later cloudflare is due (the interval is 15), github is not.
    sqlx::query("UPDATE ss_connections SET last_checked_at = now() - interval '16 minutes' WHERE kind = 'cloudflare'")
        .execute(&t.db.owner)
        .await
        .unwrap();
    assert_eq!(t.scheduler_tick().await.checked, 1);
    assert_eq!((github.calls(), cloudflare.calls()), (1, 1));
    assert_eq!(t.connection("outscraper").await.status, "checking");
    let never: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT last_checked_at FROM ss_connections WHERE kind = 'outscraper'")
            .fetch_one(&t.db.owner)
            .await
            .unwrap();
    assert!(never.is_none());
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_interval_is_the_setting() {
    let check = FakeCheck::passing("github");
    let t = TestApp::with_check(check.clone()).await;
    t.scheduler_tick().await;
    assert_eq!(check.calls(), 1);
    sqlx::query("UPDATE ss_connections SET last_checked_at = now() - interval '10 minutes'")
        .execute(&t.db.owner)
        .await
        .unwrap();
    // 15 minute interval: 10 minutes ago is not due.
    t.scheduler_tick().await;
    assert_eq!(check.calls(), 1);
    settings::set_in_tx(
        &t.db.app,
        "connections.check_interval_minutes",
        json!(5),
        Actor::admin(t.owner_admin.id),
    )
    .await
    .unwrap();
    t.scheduler_tick().await;
    assert_eq!(check.calls(), 2);
}

// ---- speed ------------------------------------------------------------------------------------

fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

async fn explain(conn: &mut sqlx::PgConnection, name: &str, statement: &str) -> (String, f64) {
    let mut plan = String::new();
    for _ in 0..3 {
        let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {statement}"
        )))
        .fetch_all(&mut *conn)
        .await
        .expect("explain");
        plan = lines.join("\n");
    }
    eprintln!("---- {name}\n{plan}\n");
    let ms = execution_ms(&plan);
    (plan, ms)
}

/// The list and the scheduler's due-scan, measured. The real table has exactly 15 rows (the kind
/// is a CHECK), so the due-scan is also measured on a 150,000 row stand-in with the same index
/// (10,000 times the table) to show the plan stays an index range scan.
///
/// Run with `--run-ignored all --nocapture` to print the plans.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn list_and_due_scan_are_fast_and_the_scan_uses_the_index() {
    let t = TestApp::with_check(FakeCheck::passing("github")).await;
    let mut conn = t.db.owner.acquire().await.unwrap();

    let (_, list_ms) = explain(
        &mut conn,
        "list rows",
        "SELECT kind, status, secret_last4, detail, last_checked_at, last_ok_at, last_error_code FROM ss_connections",
    )
    .await;
    let (_, count_ms) = explain(
        &mut conn,
        "header counts",
        "SELECT status, count(*) AS n FROM ss_connections GROUP BY status",
    )
    .await;
    let time_bar = crate::ss::perf_bar::time_bar_ms(5.0);
    assert!(
        list_ms < time_bar && count_ms < time_bar,
        "{list_ms} {count_ms} (bar {time_bar} ms)"
    );

    sqlx::query("BEGIN").execute(&mut *conn).await.unwrap();
    let (_, claim_ms) = explain(
        &mut conn,
        "claim_due on the real 15 rows",
        "UPDATE ss_connections c SET last_checked_at = now() \
         FROM (SELECT kind FROM ss_connections \
               WHERE status <> 'not_connected' AND kind = ANY(ARRAY['github','cloudflare']) \
                 AND (last_checked_at IS NULL OR last_checked_at <= now() - make_interval(mins => 15)) \
               ORDER BY last_checked_at NULLS FIRST LIMIT 50 FOR UPDATE SKIP LOCKED) due \
         WHERE c.kind = due.kind RETURNING c.kind, c.sealed_secret, c.kek_id, c.config, c.settings_version",
    )
    .await;
    sqlx::query("ROLLBACK").execute(&mut *conn).await.unwrap();
    let time_bar = crate::ss::perf_bar::time_bar_ms(10.0);
    assert!(claim_ms < time_bar, "{claim_ms} (bar {time_bar} ms)");

    sqlx::raw_sql(
        "CREATE TABLE conn_big (kind text, status text, last_checked_at timestamptz); \
         INSERT INTO conn_big SELECT 'k' || g, \
                CASE WHEN g % 5 = 0 THEN 'not_connected' ELSE 'healthy' END, \
                now() - (g % 1000) * interval '1 second' - interval '1 minute' \
         FROM generate_series(1, 150000) g; \
         CREATE INDEX conn_big_due ON conn_big (last_checked_at NULLS FIRST) \
                WHERE status <> 'not_connected'; \
         ANALYZE conn_big;",
    )
    .execute(&mut *conn)
    .await
    .unwrap();
    let (plan, big_ms) = explain(
        &mut conn,
        "due-scan on 150,000 stand-in rows",
        "SELECT kind FROM conn_big WHERE status <> 'not_connected' \
           AND (last_checked_at IS NULL OR last_checked_at <= now() - make_interval(mins => 5)) \
         ORDER BY last_checked_at NULLS FIRST LIMIT 50",
    )
    .await;
    assert!(
        plan.contains("Index Scan") || plan.contains("Index Only Scan"),
        "{plan}"
    );
    assert!(
        !plan.contains("Seq Scan") && !plan.contains("Sort"),
        "{plan}"
    );
    let time_bar = crate::ss::perf_bar::time_bar_ms(10.0);
    assert!(big_ms < time_bar, "{big_ms} (bar {time_bar} ms)");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_sealed_key_cannot_be_moved_to_another_connection() {
    // Guard: the seal is bound to the kind (the AAD), so one row's sealed bytes copied to another
    // row cannot be opened there.
    let t = TestApp::new().await;
    t.connect(ConnectionKind::Github).await;
    sqlx::query(
        "UPDATE ss_connections d SET sealed_secret = s.sealed_secret, kek_id = s.kek_id \
         FROM ss_connections s WHERE s.kind = 'github' AND d.kind = 'cloudflare'",
    )
    .execute(&t.db.owner)
    .await
    .unwrap();
    let row =
        sqlx::query("SELECT sealed_secret, kek_id FROM ss_connections WHERE kind = 'cloudflare'")
            .fetch_one(&t.db.owner)
            .await
            .unwrap();
    let stored: Vec<u8> = row.get("sealed_secret");
    let kek_id: String = row.get("kek_id");
    assert!(open_sealed(
        &TEST_SECRETS_KEK,
        ConnectionKind::Cloudflare,
        &kek_id,
        &stored
    )
    .is_err());
}
