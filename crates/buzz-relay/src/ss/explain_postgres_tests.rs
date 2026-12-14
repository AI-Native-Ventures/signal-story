//! EXPLAIN (ANALYZE, BUFFERS) for every query Task 9 added, at ten times the size Signal Story is
//! expected to reach: 10,000 admins, 100,000 devices and 100,000 invites (the live tables will
//! hold tens of rows). Each statement must be an index lookup, never a scan of a big table, and
//! finish well under a second.
//!
//! The statements below are the ones in `buzz_db::ss_admins` with their parameters written in as
//! literals (EXPLAIN cannot take bind values); the column lists are trimmed because the plan does
//! not depend on them. Writes run inside a transaction that is rolled back.
//!
//! Run with `--run-ignored all --nocapture` to print the plans.

use super::test_support::TestDb;

/// Execution time in milliseconds from an EXPLAIN ANALYZE plan.
fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

async fn explain(tx: &mut sqlx::PgConnection, name: &str, statement: &str) -> f64 {
    // The first run warms the cache; the second is the one that counts.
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
    let time_bar = crate::ss::perf_bar::time_bar_ms(250.0);
    assert!(
        ms < time_bar,
        "{name} took {ms} ms (bar {time_bar} ms):\n{plan}"
    );
    ms
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn every_new_query_is_an_index_lookup_at_ten_times_the_size() {
    let db = TestDb::new().await;

    sqlx::raw_sql(
        "INSERT INTO ss_admins (email, name, role, status) \
           SELECT 'admin' || g || '@example.test', 'Admin ' || g, \
                  (ARRAY['everything','run_the_day','see_money'])[1 + g % 3], \
                  CASE WHEN g % 50 = 0 THEN 'removed' ELSE 'active' END \
           FROM generate_series(1, 10000) g; \
         WITH a AS (SELECT id, row_number() OVER (ORDER BY email) AS rn FROM ss_admins) \
           INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform, last_seen_at, revoked_at) \
           SELECT md5(g::text) || md5((g + 1)::text), a.id, 'Mac ' || g, \
                  CASE WHEN g % 2 = 0 THEN 'macos' ELSE 'windows' END, \
                  now() - (g % 1000) * interval '1 minute', \
                  CASE WHEN g % 10 = 0 THEN now() END \
           FROM generate_series(1, 100000) g JOIN a ON a.rn = 1 + g % 10000; \
         INSERT INTO ss_admin_invites (email, role, token_hash, invited_by, expires_at) \
           SELECT 'invitee' || g || '@example.test', 'run_the_day', \
                  decode(md5(g::text) || md5(g::text || 'x'), 'hex'), \
                  (SELECT id FROM ss_admins ORDER BY email LIMIT 1), now() + interval '7 days' \
           FROM generate_series(1, 100000) g; \
         ANALYZE ss_admins; ANALYZE ss_admin_devices; ANALYZE ss_admin_invites;",
    )
    .execute(&db.owner)
    .await
    .expect("seed ten times the live size");

    for (table, rows) in [
        ("ss_admins", 10_000),
        ("ss_admin_devices", 100_000),
        ("ss_admin_invites", 100_000),
    ] {
        let n: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(&db.owner)
                .await
                .expect("count");
        assert!(n >= rows, "{table} has {n} rows");
    }

    // A live device of an active admin, with other devices on the same admin.
    let (email, pubkey, admin_id): (String, String, uuid::Uuid) = sqlx::query_as(
        "SELECT a.email, d.pubkey, a.id FROM ss_admin_devices d \
         JOIN ss_admins a ON a.id = d.admin_id \
         WHERE d.revoked_at IS NULL AND a.status = 'active' AND d.last_seen_at < now() - interval '5 minutes' \
         ORDER BY d.pubkey LIMIT 1 OFFSET 5000",
    )
    .fetch_one(&db.owner)
    .await
    .expect("a device to look up");
    let mixed_case_email = email.to_uppercase();
    let token_hash: String = sqlx::query_scalar(
        "SELECT encode(token_hash, 'hex') FROM ss_admin_invites ORDER BY email LIMIT 1 OFFSET 777",
    )
    .fetch_one(&db.owner)
    .await
    .expect("an invite");
    let new_key = "f".repeat(64);

    // As the relay runs: the restricted ss_app role, writes rolled back.
    let mut tx = db.app.begin().await.expect("begin");
    let mut times = Vec::new();
    for (name, statement) in [
        (
            "active_by_email",
            format!(
                "SELECT id, email, name, role, status FROM ss_admins \
                 WHERE email = lower('{mixed_case_email}') AND status = 'active'"
            ),
        ),
        (
            "device_state (every signed request, NIP-42/98 check, 30 s socket recheck, each write)",
            format!(
                "SELECT a.id AS admin_id, a.role, a.status AS admin_status, \
                        d.revoked_at IS NOT NULL AS revoked \
                 FROM ss_admin_devices d JOIN ss_admins a ON a.id = d.admin_id \
                 WHERE d.pubkey = '{pubkey}'"
            ),
        ),
        (
            "register_device (existing key, same admin)",
            format!(
                "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform, last_city) \
                 VALUES ('{pubkey}', '{admin_id}', 'Mac', 'macos', 'Cape Town') \
                 ON CONFLICT (pubkey) DO UPDATE \
                    SET name = EXCLUDED.name, platform = EXCLUDED.platform, last_seen_at = now(), \
                        last_city = EXCLUDED.last_city, revoked_at = NULL \
                    WHERE ss_admin_devices.admin_id = EXCLUDED.admin_id \
                 RETURNING admin_id"
            ),
        ),
        (
            "register_device (new key)",
            format!(
                "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform, last_city) \
                 VALUES ('{new_key}', '{admin_id}', 'Mac', 'macos', NULL) \
                 ON CONFLICT (pubkey) DO UPDATE SET name = EXCLUDED.name \
                    WHERE ss_admin_devices.admin_id = EXCLUDED.admin_id \
                 RETURNING admin_id"
            ),
        ),
        (
            "touch_device",
            format!(
                "UPDATE ss_admin_devices SET last_seen_at = now(), \
                        last_city = COALESCE('Durban', last_city) \
                 WHERE pubkey = '{pubkey}' AND revoked_at IS NULL \
                   AND last_seen_at < now() - interval '60 seconds'"
            ),
        ),
        (
            "live_devices",
            format!(
                "SELECT pubkey, name, platform, last_seen_at, last_city \
                 FROM ss_admin_devices WHERE admin_id = '{admin_id}' AND revoked_at IS NULL \
                 ORDER BY last_seen_at DESC, pubkey"
            ),
        ),
        (
            "revoke_device",
            format!(
                "UPDATE ss_admin_devices SET revoked_at = now() \
                 WHERE pubkey = '{pubkey}' AND admin_id = '{admin_id}' AND revoked_at IS NULL"
            ),
        ),
        (
            "revoke_all_devices",
            format!(
                "UPDATE ss_admin_devices SET revoked_at = now() \
                 WHERE admin_id = '{admin_id}' AND revoked_at IS NULL RETURNING pubkey"
            ),
        ),
        (
            "invite by token hash (Task 11 will run this)",
            format!(
                "SELECT id, email, role, expires_at, accepted_at FROM ss_admin_invites \
                 WHERE token_hash = decode('{token_hash}', 'hex')"
            ),
        ),
        (
            "invite by email (Task 11 will run this)",
            "SELECT id, role, expires_at FROM ss_admin_invites \
             WHERE email = lower('Invitee777@Example.Test')"
                .to_owned(),
        ),
    ] {
        let ms = explain(&mut tx, name, &statement).await;
        times.push((name, ms));
    }
    tx.rollback().await.expect("rollback");

    eprintln!("==== execution times at 10,000 admins / 100,000 devices / 100,000 invites");
    for (name, ms) in &times {
        eprintln!("{ms:>9.3} ms  {name}");
    }
}

/// A value for one bind parameter of a production statement.
enum Bind {
    Text(String),
    Int(i64),
    Uuid(uuid::Uuid),
    TextList(Vec<String>),
}

/// EXPLAIN (ANALYZE, BUFFERS) a production statement with real bind values. Returns the plan text
/// and the execution time of the last of three runs (the first two warm the cache). Each run is
/// rolled back to a savepoint, so a write sees the same rows every time.
async fn explain_bound(
    conn: &mut sqlx::PgConnection,
    name: &str,
    sql: &str,
    binds: &[Bind],
) -> (String, f64) {
    let mut plan = String::new();
    for _ in 0..3 {
        let mut query = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {sql}"
        )));
        for bind in binds {
            query = match bind {
                Bind::Text(v) => query.bind(v.clone()),
                Bind::Int(v) => query.bind(*v),
                Bind::Uuid(v) => query.bind(*v),
                Bind::TextList(v) => query.bind(v.clone()),
            };
        }
        sqlx::query("SAVEPOINT explain_run")
            .execute(&mut *conn)
            .await
            .expect("savepoint");
        plan = query
            .fetch_all(&mut *conn)
            .await
            .expect("explain")
            .join("\n");
        sqlx::query("ROLLBACK TO SAVEPOINT explain_run")
            .execute(&mut *conn)
            .await
            .expect("rollback to savepoint");
    }
    eprintln!("---- {name}\n{plan}\n");
    let ms = execution_ms(&plan);
    (plan, ms)
}

/// The computer statements at ten times the size this install is expected to reach: 2,000
/// computers (a real install has a handful), 20,000 alerts of which 90 percent are cleared, one
/// open alert per computer. Run with `--nocapture` to print the plans.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn computer_queries_stay_fast_at_ten_times_the_size() {
    use super::computers::{
        CLEAR_ONE_ALERT_SQL, CLEAR_SQL, HEARTBEAT_SQL, LIST_SQL, OFFLINE_ALERT, RAISE_SQL,
    };
    let db = TestDb::new().await;
    sqlx::raw_sql(
        "INSERT INTO ss_admins (id, email, name, role) \
           VALUES ('00000000-0000-0000-0000-000000000001', 'ada@example.test', 'Ada', 'everything'); \
         INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform) \
           SELECT lpad(to_hex(g), 64, '0'), '00000000-0000-0000-0000-000000000001', 'Dev ' || g, 'macos' \
           FROM generate_series(1, 2000) g; \
         INSERT INTO ss_computers (device_pubkey, name, platform, app_version, builds_folder, \
                                   builds_folder_bytes, last_heartbeat_at, linked_by, created_at) \
           SELECT lpad(to_hex(g), 64, '0'), 'Computer ' || g, 'macos', '0.1.0', '~/SignalStory/builds', \
                  3100000000, now() - (g * interval '1 minute'), \
                  '00000000-0000-0000-0000-000000000001', now() - (g * interval '1 second') \
           FROM generate_series(1, 2000) g; \
         INSERT INTO ss_computer_ai_status (computer_id, runner, signed_in, test_ok, checked_at, detail) \
           SELECT id, 'claude_code', true, true, now(), 'ok' FROM ss_computers; \
         INSERT INTO ss_agents (slug, owner_admin_id, daily_job_cap, home_computer_id) \
           SELECT s, '00000000-0000-0000-0000-000000000001', \
                  10, (SELECT id FROM ss_computers WHERE name = 'Computer 1000') \
           FROM unnest(ARRAY['scout','designer','publisher','messenger','support','success','bookkeeper']) s; \
         WITH c AS (SELECT id, row_number() OVER (ORDER BY name) AS rn FROM ss_computers) \
           INSERT INTO ss_alerts (kind, target, detail, created_at, cleared_at) \
           SELECT 'computer_offline', c.id::text, '{}'::jsonb, now() - (g * interval '1 second'), \
                  CASE WHEN g <= 2000 THEN NULL ELSE now() END \
           FROM generate_series(1, 20000) g JOIN c ON c.rn = 1 + (g - 1) % 2000; \
         ANALYZE ss_admin_devices; ANALYZE ss_computers; ANALYZE ss_computer_ai_status; \
         ANALYZE ss_agents; ANALYZE ss_alerts;",
    )
    .execute(&db.owner)
    .await
    .expect("seed ten times the live size");
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ss_alerts WHERE kind = 'computer_offline' AND cleared_at IS NULL",
    )
    .fetch_one(&db.owner)
    .await
    .expect("open alerts");
    assert_eq!(open, 2000);

    let (target_id, target_key): (uuid::Uuid, String) =
        sqlx::query_as("SELECT id, device_pubkey FROM ss_computers WHERE name = 'Computer 1500'")
            .fetch_one(&db.owner)
            .await
            .expect("a computer");
    let order: Vec<String> = [
        "scout",
        "designer",
        "publisher",
        "messenger",
        "support",
        "success",
        "bookkeeper",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();

    // As the relay runs: the restricted ss_app role. Everything is rolled back.
    let mut tx = db.app.begin().await.expect("begin");
    let mut times: Vec<(&str, f64)> = Vec::new();

    let (plan, ms) = explain_bound(
        &mut tx,
        "list (one statement)",
        LIST_SQL,
        &[
            Bind::Int(30),
            Bind::TextList(order),
            Bind::Int(200),
            Bind::Text(target_key.clone()),
        ],
    )
    .await;
    let time_bar = crate::ss::perf_bar::time_bar_ms(250.0);
    assert!(
        ms < time_bar,
        "list took {ms} ms (bar {time_bar} ms):\n{plan}"
    );
    times.push(("list (200 of 2,000 computers)", ms));

    let (plan, ms) = explain_bound(
        &mut tx,
        "heartbeat write",
        HEARTBEAT_SQL,
        &[
            Bind::Uuid(target_id),
            Bind::Text(target_key),
            Bind::Text("0.1.1".to_owned()),
            Bind::Text("~/x".to_owned()),
            Bind::Int(5),
        ],
    )
    .await;
    assert!(
        plan.contains("Index Scan using ss_computers_") && !plan.contains("Seq Scan"),
        "the heartbeat write is an index lookup (primary key or the device key):\n{plan}"
    );
    let time_bar = crate::ss::perf_bar::time_bar_ms(50.0);
    assert!(
        ms < time_bar,
        "heartbeat write took {ms} ms (bar {time_bar} ms):\n{plan}"
    );
    times.push(("heartbeat write", ms));

    let (plan, ms) = explain_bound(
        &mut tx,
        "heartbeat alert clear",
        CLEAR_ONE_ALERT_SQL,
        &[
            Bind::Text(OFFLINE_ALERT.to_owned()),
            Bind::Text(target_id.to_string()),
        ],
    )
    .await;
    assert!(
        plan.contains("ss_alerts_one_open"),
        "the alert clear uses the open-alert index:\n{plan}"
    );
    assert!(!plan.contains("Seq Scan"), "the alert clear scans:\n{plan}");
    let time_bar = crate::ss::perf_bar::time_bar_ms(50.0);
    assert!(
        ms < time_bar,
        "heartbeat alert clear took {ms} ms (bar {time_bar} ms):\n{plan}"
    );
    times.push(("heartbeat alert clear", ms));

    let (plan, ms) = explain_bound(
        &mut tx,
        "offline check raise",
        RAISE_SQL,
        &[Bind::Text(OFFLINE_ALERT.to_owned()), Bind::Int(15)],
    )
    .await;
    let time_bar = crate::ss::perf_bar::time_bar_ms(250.0);
    assert!(
        ms < time_bar,
        "offline raise took {ms} ms (bar {time_bar} ms):\n{plan}"
    );
    times.push(("offline check raise", ms));

    let (plan, ms) = explain_bound(
        &mut tx,
        "offline check clear (2,000 open alerts among 20,000)",
        CLEAR_SQL,
        &[Bind::Text(OFFLINE_ALERT.to_owned()), Bind::Int(15)],
    )
    .await;
    assert!(
        plan.contains("ss_alerts_one_open"),
        "the clear reads the open alerts through the partial index:\n{plan}"
    );
    assert!(
        !plan.contains("Seq Scan on ss_alerts"),
        "the clear scans every alert:\n{plan}"
    );
    let time_bar = crate::ss::perf_bar::time_bar_ms(250.0);
    assert!(
        ms < time_bar,
        "offline clear took {ms} ms (bar {time_bar} ms):\n{plan}"
    );
    times.push(("offline check clear", ms));
    tx.rollback().await.expect("rollback");

    eprintln!("==== execution times at 2,000 computers / 20,000 alerts (90% cleared)");
    for (name, ms) in &times {
        eprintln!("{ms:>9.3} ms  {name}");
    }
}
