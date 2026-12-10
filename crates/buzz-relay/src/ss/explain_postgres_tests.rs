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
    assert!(ms < 250.0, "{name} took {ms} ms:\n{plan}");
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
