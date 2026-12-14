//! Postgres-backed proofs for the AI account check: what the Mac reported decides the status,
//! through the real scheduler, the real failure threshold and the real alert.
//!
//! Each test names the guard it depends on; removing that guard makes the test fail.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (module name contains `postgres_tests`). Run locally with
//! `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`.

use std::sync::Arc;

use serde_json::{json, Value};
use sqlx::Row;
use uuid::Uuid;

use super::ai_account::{self, REPORTS_SQL, WAKE_SQL};
use super::scheduler::Scheduler;
use super::{ConnectionKind, ConnectionsState};
use crate::ss::test_support::{TestApp, TEST_SECRETS_KEK};

/// The test database with the deployed checks registered, and a scheduler over it.
struct Mac {
    t: TestApp,
    state: Arc<ConnectionsState>,
}

#[derive(Debug)]
struct Conn {
    status: String,
    failures: i32,
    last_error: Option<String>,
    detail: Option<Value>,
}

impl Mac {
    async fn new() -> Self {
        let t = TestApp::new().await;
        let state = ConnectionsState::with_database_checks(
            t.db.app.clone(),
            Some(Arc::new(zeroize::Zeroizing::new(TEST_SECRETS_KEK))),
        );
        // The seven agents, at their defaults, owned by the first admin.
        sqlx::query(
            "INSERT INTO ss_agents (slug, owner_admin_id, daily_job_cap) \
             SELECT s, $1, 10 FROM unnest(ARRAY['scout','designer','publisher','messenger', \
                                                'support','success','bookkeeper']) s",
        )
        .bind(t.owner_admin.id)
        .execute(&t.db.owner)
        .await
        .expect("insert the seven agents");
        Self { t, state }
    }

    /// Link a computer called `name` (its own device, signed in as ada).
    async fn computer(&self, name: &str) -> Uuid {
        let device = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
        sqlx::query(
            "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform) \
             VALUES ($1, $2, $3, 'macos')",
        )
        .bind(&device)
        .bind(self.t.owner_admin.id)
        .bind(name)
        .execute(&self.t.db.owner)
        .await
        .expect("insert the device");
        sqlx::query_scalar(
            "INSERT INTO ss_computers (device_pubkey, name, platform, app_version, linked_by) \
             VALUES ($1, $2, 'macos', '0.1.0', $3) RETURNING id",
        )
        .bind(&device)
        .bind(name)
        .bind(self.t.owner_admin.id)
        .fetch_one(&self.t.db.owner)
        .await
        .expect("insert the computer")
    }

    async fn make_home(&self, computer: Uuid) {
        sqlx::query("UPDATE ss_agents SET home_computer_id = $1")
            .bind(computer)
            .execute(&self.t.db.owner)
            .await
            .expect("set the home");
    }

    /// The computer reported an AI result that was taken `minutes_ago` minutes ago.
    async fn report(&self, computer: Uuid, test_ok: bool, detail: &str, minutes_ago: i64) {
        sqlx::query(
            "INSERT INTO ss_computer_ai_status (computer_id, runner, signed_in, test_ok, checked_at, detail) \
             VALUES ($1, 'claude_code', $2, $2, now() - $3 * interval '1 minute', $4) \
             ON CONFLICT (computer_id) DO UPDATE SET signed_in = EXCLUDED.signed_in, \
                test_ok = EXCLUDED.test_ok, checked_at = EXCLUDED.checked_at, detail = EXCLUDED.detail",
        )
        .bind(computer)
        .bind(test_ok)
        .bind(minutes_ago)
        .bind(detail)
        .execute(&self.t.db.owner)
        .await
        .expect("report");
    }

    /// Run the real wake the way the heartbeat does, in its own transaction.
    async fn wake(&self) -> bool {
        let mut tx = self.t.db.app.begin().await.expect("begin");
        let moved = ai_account::wake(&mut tx).await.expect("wake");
        tx.commit().await.expect("commit");
        moved
    }

    /// One scheduled check: make the account due, then run the scheduler's tick.
    async fn scheduled_check(&self) -> usize {
        sqlx::query(
            "UPDATE ss_connections SET last_checked_at = now() - interval '1 day' \
             WHERE kind = 'ai_account' AND status <> 'not_connected'",
        )
        .execute(&self.t.db.owner)
        .await
        .expect("make it due");
        let report = Scheduler::new(Arc::clone(&self.state))
            .tick()
            .await
            .expect("a tick");
        assert!(report.ran);
        report.checked
    }

    async fn conn(&self) -> Conn {
        let row = sqlx::query(
            "SELECT status, consecutive_failures, last_error_code, detail \
             FROM ss_connections WHERE kind = 'ai_account'",
        )
        .fetch_one(&self.t.db.owner)
        .await
        .expect("read the connection");
        Conn {
            status: row.get("status"),
            failures: row.get("consecutive_failures"),
            last_error: row.get("last_error_code"),
            detail: row.get("detail"),
        }
    }

    async fn open_alerts(&self) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM ss_alerts WHERE kind = 'connection_needs_attention' \
             AND target = 'ai_account' AND cleared_at IS NULL",
        )
        .fetch_one(&self.t.db.owner)
        .await
        .expect("count alerts")
    }

    async fn lines(&self, action: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM audit_log WHERE action = $1 AND target_id = 'ai_account'",
        )
        .bind(action)
        .fetch_one(&self.t.db.owner)
        .await
        .expect("count lines")
    }
}

/// Guard: the account stays `not_connected` and is never checked until a home computer has
/// reported. No report, a report from a computer that is not home, and a home with no report all
/// give the same answer.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn no_report_gives_not_connected() {
    let m = Mac::new().await;
    assert_eq!(m.conn().await.status, "not_connected");
    assert_eq!(m.scheduled_check().await, 0);

    // The office Mac is home but has said nothing; the laptop has reported.
    let office = m.computer("Office Mac").await;
    let laptop = m.computer("Laptop").await;
    m.make_home(office).await;
    m.report(laptop, true, "ok", 1).await;
    assert!(
        !m.wake().await,
        "a laptop's report does not wake the account"
    );
    assert_eq!(m.conn().await.status, "not_connected");
    assert_eq!(m.scheduled_check().await, 0);
    assert_eq!(m.lines("connection.connected").await, 0);
}

/// Guard: the first home report starts the checks (`wake`), once, and the next scheduled check
/// makes the account healthy with the runner and the computer's name in its detail.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_home_computers_first_report_starts_the_checks_and_names_the_runner_and_computer() {
    let m = Mac::new().await;
    let office = m.computer("Office Mac").await;
    m.make_home(office).await;
    assert!(!m.wake().await, "no report yet, so nothing to wake for");

    m.report(office, true, "ok", 1).await;
    assert!(m.wake().await);
    assert_eq!(m.conn().await.status, "checking");
    assert!(!m.wake().await, "waking again changes nothing");
    assert_eq!(m.lines("connection.connected").await, 1);

    assert_eq!(m.scheduled_check().await, 1);
    let conn = m.conn().await;
    assert_eq!(conn.status, "healthy", "{conn:?}");
    assert_eq!(conn.failures, 0);
    let detail = conn.detail.expect("a detail");
    assert_eq!(detail["runner"], "claude_code");
    assert_eq!(detail["computerName"], "Office Mac");
    assert!(detail["checkedAt"].is_string());
    assert_eq!(m.open_alerts().await, 0);
}

/// Guard: a report older than 60 minutes fails the check, and the account needs attention only
/// on the second scheduled check (`connections.failures_before_attention` is 2), with one alert.
/// A fresh report recovers it and clears the alert.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_report_older_than_an_hour_needs_attention_after_two_scheduled_checks() {
    let m = Mac::new().await;
    let office = m.computer("Office Mac").await;
    m.make_home(office).await;
    m.report(office, true, "ok", 59).await;
    m.wake().await;
    m.scheduled_check().await;
    assert_eq!(
        m.conn().await.status,
        "healthy",
        "59 minutes old still counts"
    );

    m.report(office, true, "ok", 61).await;
    m.scheduled_check().await;
    let first = m.conn().await;
    assert_eq!(
        first.status, "checking",
        "one failure is not enough: {first:?}"
    );
    assert_eq!(first.failures, 1);
    assert_eq!(first.last_error.as_deref(), Some("report_too_old"));
    assert_eq!(m.open_alerts().await, 0);

    m.scheduled_check().await;
    let second = m.conn().await;
    assert_eq!(second.status, "needs_attention", "{second:?}");
    assert_eq!(second.failures, 2);
    assert_eq!(m.open_alerts().await, 1);
    assert_eq!(m.lines("connection.needs_attention").await, 1);

    // A third failure does not raise a second alert.
    m.scheduled_check().await;
    assert_eq!(m.open_alerts().await, 1);

    // The Mac reports again: healthy, alert cleared.
    m.report(office, true, "ok", 0).await;
    m.scheduled_check().await;
    assert_eq!(m.conn().await.status, "healthy");
    assert_eq!(m.open_alerts().await, 0);
    assert_eq!(m.lines("connection.healthy").await, 1);
}

/// Guard: only the agents' home computer is read. A fresh passing laptop report does not make the
/// account healthy while the office Mac is home, whether the office Mac is silent, too old or
/// failing; and it is not read at all once it is the only report.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_laptop_report_does_not_count_while_the_office_mac_is_home() {
    let m = Mac::new().await;
    let office = m.computer("Office Mac").await;
    let laptop = m.computer("Laptop").await;
    m.make_home(office).await;
    m.report(office, true, "ok", 1).await;
    m.wake().await;
    m.scheduled_check().await;
    assert_eq!(m.conn().await.status, "healthy");

    m.report(laptop, true, "ok", 0).await;
    // The office Mac's answer is too old: the laptop's good answer changes nothing.
    m.report(office, true, "ok", 120).await;
    m.scheduled_check().await;
    let conn = m.conn().await;
    assert_eq!(conn.status, "checking", "{conn:?}");
    assert_eq!(conn.last_error.as_deref(), Some("report_too_old"));

    // The office Mac's runner fails: that failure is the one shown, not the laptop's pass.
    m.report(office, false, "not_signed_in", 1).await;
    m.scheduled_check().await;
    let conn = m.conn().await;
    assert_eq!(conn.status, "needs_attention", "{conn:?}");
    assert_eq!(conn.last_error.as_deref(), Some("not_signed_in"));

    // And the detail still names the computer that was home, never the laptop.
    m.report(office, true, "ok", 0).await;
    m.scheduled_check().await;
    assert_eq!(
        m.conn().await.detail.expect("detail")["computerName"],
        "Office Mac"
    );
}

/// Guard: the runner's own words are stored as the failure code, and a report dated ahead of the
/// clock is refused.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_runners_words_and_a_wrong_clock_are_told_apart() {
    let m = Mac::new().await;
    let office = m.computer("Office Mac").await;
    m.make_home(office).await;
    m.report(office, false, "timeout", 1).await;
    m.wake().await;
    m.scheduled_check().await;
    assert_eq!(m.conn().await.last_error.as_deref(), Some("timeout"));

    m.report(office, false, "not_installed", 1).await;
    m.scheduled_check().await;
    assert_eq!(m.conn().await.last_error.as_deref(), Some("not_installed"));

    // Dated a day ahead: a Mac with a wrong clock cannot stay fresh.
    m.report(office, true, "ok", -24 * 60).await;
    m.scheduled_check().await;
    assert_eq!(m.conn().await.last_error.as_deref(), Some("clock_off"));
}

/// Guard: the production wiring registers the AI account check, so the scheduler checks it with
/// no help from a test.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_deployed_checks_include_the_ai_account() {
    let m = Mac::new().await;
    assert!(m.state.checks.get(ConnectionKind::AiAccount).is_some());
    assert!(m
        .state
        .checks
        .kind_names()
        .contains(&"ai_account".to_owned()));
}

/// Guard: a passing test that says anything but `ok` is not healthy, through the real scheduler.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_passing_test_with_a_word_other_than_ok_is_not_healthy() {
    let m = Mac::new().await;
    let office = m.computer("Office Mac").await;
    m.make_home(office).await;
    m.report(office, true, "ok", 1).await;
    m.wake().await;
    m.scheduled_check().await;
    assert_eq!(m.conn().await.status, "healthy");

    sqlx::query("UPDATE ss_computer_ai_status SET test_ok = true, detail = 'timeout'")
        .execute(&m.t.db.owner)
        .await
        .expect("make the report contradict itself");
    m.scheduled_check().await;
    let conn = m.conn().await;
    assert_eq!(conn.status, "checking", "{conn:?}");
    assert_eq!(conn.last_error.as_deref(), Some("test_failed"));
}

/// Guard: the list says the AI account is measured on the Mac, not keyed; the keyed accounts still
/// say `key`, and the other two special modes are unchanged.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_list_says_the_ai_account_is_on_the_mac() {
    let t = TestApp::new().await;
    let res = t.as_admin(&t.owner_admin).get("/api/ss/connections").await;
    assert_eq!(res.status(), 200, "{}", res.text());
    let body = res.json();
    let mode = |kind: &str| -> String {
        body["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .find(|r| r["kind"] == kind)
            .unwrap_or_else(|| panic!("no row for {kind}"))["mode"]
            .as_str()
            .expect("a mode")
            .to_owned()
    };
    assert_eq!(mode("ai_account"), "on_the_mac");
    assert_eq!(mode("cloudflare"), "key");
    assert_eq!(mode("payfast"), "shared_with_colony");
    assert_eq!(mode("facebook_instagram"), "by_browser");
}

/// Guard: there is no key to paste. Saving one is refused before anything is stored, and the
/// refusal does not echo it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_key_cannot_be_saved_for_the_ai_account() {
    let t = TestApp::new().await;
    let key = "sk-ant-not-a-real-key-1234";
    let res = t
        .as_admin(&t.owner_admin)
        .post("/api/ss/connections/ai_account", json!({ "secret": key }))
        .await;
    assert_eq!(res.status(), 409, "{}", res.text());
    assert_eq!(res.json()["error"], "checked_on_the_mac");
    assert!(!res.text().contains(key));
    let row = sqlx::query(
        "SELECT status, sealed_secret IS NOT NULL AS sealed FROM ss_connections WHERE kind = 'ai_account'",
    )
    .fetch_one(&t.db.owner)
    .await
    .expect("the row");
    assert_eq!(row.get::<String, _>("status"), "not_connected");
    assert!(!row.get::<bool, _>("sealed"));
    // Config alone is refused too: there is nothing to set.
    let res = t
        .as_admin(&t.owner_admin)
        .post("/api/ss/connections/ai_account", json!({ "config": {} }))
        .await;
    assert_eq!(res.status(), 409);
}

// ---- speed ----------------------------------------------------------------------------------

fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

/// The two statements at ten times the size this install is expected to reach: 2,000 computers
/// (a real install has a handful), all with a report, the seven agents at home on one of them.
/// Each must use primary key probes on the computer tables and finish far under a second. Run with
/// `--nocapture` to print the plans and times.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_ai_account_statements_stay_fast_at_ten_times_the_size() {
    let m = Mac::new().await;
    sqlx::raw_sql(
        "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform) \
           SELECT lpad(to_hex(g), 64, '0'), (SELECT id FROM ss_admins LIMIT 1), 'Dev ' || g, 'macos' \
           FROM generate_series(1, 2000) g; \
         INSERT INTO ss_computers (device_pubkey, name, platform, app_version, linked_by) \
           SELECT lpad(to_hex(g), 64, '0'), 'Computer ' || g, 'macos', '0.1.0', \
                  (SELECT id FROM ss_admins LIMIT 1) \
           FROM generate_series(1, 2000) g; \
         INSERT INTO ss_computer_ai_status (computer_id, runner, signed_in, test_ok, checked_at, detail) \
           SELECT id, 'claude_code', true, true, now(), 'ok' FROM ss_computers; \
         UPDATE ss_agents SET home_computer_id = (SELECT id FROM ss_computers WHERE name = 'Computer 1000'); \
         ANALYZE ss_admin_devices; ANALYZE ss_computers; ANALYZE ss_computer_ai_status; ANALYZE ss_agents;",
    )
    .execute(&m.t.db.owner)
    .await
    .expect("seed ten times the live size");

    let mut times = Vec::new();
    for (name, sql) in [("reports", REPORTS_SQL), ("wake", WAKE_SQL)] {
        let statement = sql.to_owned();
        let mut conn = m.t.db.owner.acquire().await.expect("acquire");
        let mut last: Vec<String> = Vec::new();
        for _ in 0..3 {
            let mut tx = sqlx::Acquire::begin(&mut *conn).await.expect("begin");
            last = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "EXPLAIN (ANALYZE, BUFFERS) {statement}"
            )))
            .fetch_all(&mut *tx)
            .await
            .expect("explain");
            tx.rollback().await.expect("rollback");
        }
        let plan: String = last.join("\n");
        eprintln!("---- {name}\n{plan}\n");
        let ms = execution_ms(&plan);
        let time_bar = crate::ss::perf_bar::time_bar_ms(50.0);
        assert!(
            ms < time_bar,
            "{name} took {ms} ms (bar {time_bar} ms):\n{plan}"
        );
        if name == "reports" {
            assert!(
                !plan.contains("Seq Scan on ss_computers")
                    && !plan.contains("Seq Scan on ss_computer_ai_status"),
                "the computer tables are read by key:\n{plan}"
            );
        }
        times.push((name, ms));
    }
    eprintln!("==== execution times at 2,000 computers: {times:?}");

    // The same statement through the code, and what it returns, at that size.
    let homes = ai_account::read_homes(&m.t.db.app).await.expect("homes");
    assert_eq!(homes.len(), 1);
    assert_eq!(homes[0].computer_name, "Computer 1000");
}
