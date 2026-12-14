//! Postgres-backed proofs for Signal Story typed settings and the default community.
//!
//! Each test names the guard it depends on; removing that guard makes the test fail.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (module name contains `postgres_tests`), and the Rust lane
//! (`rust-ci`) skips them. Run locally with `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`.

use axum::http::{Method, StatusCode};
use buzz_core::ss::roles::Role;
use serde_json::{json, Value};
use uuid::Uuid;

use super::activity::Actor;
use super::settings::{self, SettingError};
use super::test_support::{TestApp, TestClient, TestDb};

#[tokio::test]
#[ignore = "requires Postgres"]
async fn setting_versions_and_logs() {
    let t = TestDb::new().await;
    assert_eq!(
        settings::get(&t.app, "computers.offline_alert_minutes")
            .await
            .unwrap(),
        json!(15)
    );
    let v = settings::set_in_tx(
        &t.app,
        "computers.offline_alert_minutes",
        json!(20),
        Actor::admin(t.owner_admin),
    )
    .await
    .unwrap();
    assert_eq!(v, 2);
    assert_eq!(
        settings::get(&t.app, "computers.offline_alert_minutes")
            .await
            .unwrap(),
        json!(20)
    );
    let log = t.last_activity().await;
    assert_eq!(log.action, "setting.changed");
    assert_eq!(
        log.details,
        json!({"key": "computers.offline_alert_minutes", "from": 15, "to": 20})
    );
    assert_eq!(log.actor_kind, "person");
    assert_eq!(log.actor_id, Some(t.owner_admin.to_string()));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn setting_type_is_enforced() {
    let t = TestDb::new().await;
    let actor = Actor::admin(t.owner_admin);
    let err = settings::set_in_tx(
        &t.app,
        "computers.takeover_minutes",
        json!("ten"),
        actor.clone(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, SettingError::TypeMismatch { .. }), "{err:?}");
    let err = settings::set_in_tx(
        &t.app,
        "computers.takeover_minutes",
        json!(0),
        actor.clone(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, SettingError::OutOfRange { .. }), "{err:?}");
    let err = settings::set_in_tx(&t.app, "computers.takeover_minutes", json!(121), actor)
        .await
        .unwrap_err();
    assert!(matches!(err, SettingError::OutOfRange { .. }), "{err:?}");
    // A refused value leaves no version and no activity line behind.
    assert_eq!(
        settings::get(&t.app, "computers.takeover_minutes")
            .await
            .unwrap(),
        json!(10)
    );
    assert_eq!(t.activity_count().await, 0);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn unknown_key_is_refused_on_read_and_write() {
    let t = TestDb::new().await;
    let err = settings::get(&t.app, "nope.nothing").await.unwrap_err();
    assert!(matches!(err, SettingError::UnknownKey(_)), "{err:?}");
    let err = settings::set_in_tx(
        &t.app,
        "nope.nothing",
        json!(1),
        Actor::admin(t.owner_admin),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, SettingError::UnknownKey(_)), "{err:?}");
}

/// Guard: migration 1001 seeds version 1 of every Phase 1 key with its default, so the first
/// change is version 2 and the "from" in the activity line is never invented.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn migration_seeds_every_phase_one_default_as_version_one() {
    let t = TestDb::new().await;
    // Later phases chain their settings into the same registry but are not seeded: a key with no
    // row reads as its default at version 1 (see `set_checked`). Only Phase 1's keys, the ones
    // migration 1001 seeds, are listed here, by key: areas are shared between phases (`computers`).
    const PHASE_ONE_KEYS: [&str; 5] = [
        "computers.takeover_minutes",
        "computers.offline_alert_minutes",
        "computers.heartbeat_seconds",
        "connections.check_interval_minutes",
        "connections.failures_before_attention",
    ];
    let phase_one: Vec<_> = buzz_core::ss::settings::defs()
        .iter()
        .filter(|d| PHASE_ONE_KEYS.contains(&d.key))
        .collect();
    for d in &phase_one {
        assert_eq!(
            settings::get(&t.app, d.key).await.unwrap(),
            d.default,
            "{}",
            d.key
        );
    }
    let seeded: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_settings WHERE version = 1")
        .fetch_one(&t.owner)
        .await
        .unwrap();
    assert_eq!(seeded as usize, phase_one.len());
}

/// Guard: `set_in_tx` joins the caller's transaction, so a rolled back caller leaves neither a
/// new version nor an activity line.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn change_and_activity_commit_or_roll_back_together() {
    let t = TestDb::new().await;
    let mut tx = t.app.begin().await.unwrap();
    let v = settings::set_in_tx(
        &mut *tx,
        "computers.heartbeat_seconds",
        json!(60),
        Actor::admin(t.owner_admin),
    )
    .await
    .unwrap();
    assert_eq!(v, 2);
    tx.rollback().await.unwrap();
    assert_eq!(
        settings::get(&t.app, "computers.heartbeat_seconds")
            .await
            .unwrap(),
        json!(30)
    );
    assert_eq!(t.activity_count().await, 0);

    let mut tx = t.app.begin().await.unwrap();
    settings::set_in_tx(
        &mut *tx,
        "computers.heartbeat_seconds",
        json!(60),
        Actor::admin(t.owner_admin),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(t.activity_count().await, 1);
}

/// Guard: the per-key lock. Eight admins changing one setting at once must get eight distinct
/// versions and no primary key error.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires Postgres"]
async fn concurrent_changes_get_distinct_versions() {
    let t = TestDb::new().await;
    let mut tasks = Vec::new();
    for i in 0..8 {
        let pool = t.app.clone();
        let actor = Actor::admin(t.owner_admin);
        tasks.push(tokio::spawn(async move {
            settings::set_in_tx(
                &pool,
                "connections.check_interval_minutes",
                json!(10 + i),
                actor,
            )
            .await
        }));
    }
    let mut versions = Vec::new();
    for task in tasks {
        versions.push(task.await.unwrap().expect("no change is lost"));
    }
    versions.sort_unstable();
    assert_eq!(versions, (2..=9).collect::<Vec<i32>>());
    assert_eq!(t.activity_count().await, 8);
}

/// Guard: migration 1002. The app role can read and append settings, but cannot rewrite history
/// and cannot change the schema.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn cluster_global_app_role_is_append_only_on_settings_and_cannot_change_schema() {
    let t = TestDb::new().await;
    sqlx::query("SELECT count(*) FROM ss_settings")
        .fetch_one(&t.app)
        .await
        .expect("app can read settings");
    for sql in [
        "UPDATE ss_settings SET value = '99'::jsonb",
        "DELETE FROM ss_settings",
        "TRUNCATE ss_settings",
        "CREATE TABLE ss_app_made_this (id int)",
        "DROP TABLE ss_settings",
    ] {
        let err = sqlx::raw_sql(sql).execute(&t.app).await.expect_err(sql);
        assert!(
            err.to_string().contains("permission denied")
                || err.to_string().contains("must be owner"),
            "{sql}: {err}"
        );
    }
    // Tables the relay already uses stay writable for the app role.
    sqlx::query("SELECT count(*) FROM events")
        .fetch_one(&t.app)
        .await
        .expect("app can read the existing relay tables");
}

/// The tables migration 1002 made append-only: the set at the time it was written. Migration 1002
/// is immutable once applied, so this list never grows (`migration_1002_list_matches_this_file`
/// keeps it equal to the migration's text). A table added later goes in [`APPEND_ONLY_LATER`].
const APPEND_ONLY_1002: [&str; 6] = [
    "ss_settings",
    "ss_activity_stub",
    "audit_log",
    "relay_operator_audit",
    "relay_operator_read_audit",
    "relay_operator_email_login_audit",
];

/// Append-only tables added by later migrations. Add a table here in the same change as the
/// migration that revokes UPDATE, DELETE and TRUNCATE on it from `ss_app`; the tests below then
/// prove the refusal for it, and the guard stops it being forgotten.
const APPEND_ONLY_LATER: [&str; 9] = [
    "ss_subscription_events",
    "ss_mrr_snapshots",
    "ss_stage_events",
    "ss_job_steps",
    "ss_trust_ledger",
    "ss_stand_in_runs",
    "ss_agent_instructions",
    "ss_preview_events",
    "ss_test_effects",
];

/// Listed tables that a later migration has dropped. `ss_activity_stub` moved here when migration
/// 1003 dropped it (the activity log is `audit_log`). A listed table that does not exist fails the tests unless it is named here, and a
/// table named here that still exists fails them too, so neither list can silently go stale.
const RETIRED: [&str; 1] = ["ss_activity_stub"];

/// Every table that must be append-only for `ss_app`, including retired ones.
fn append_only_list() -> Vec<String> {
    APPEND_ONLY_1002
        .iter()
        .chain(APPEND_ONLY_LATER.iter())
        .map(|name| (*name).to_owned())
        .collect()
}

/// The listed tables that exist in this database. A listed table that is missing is a failure
/// unless it is in [`RETIRED`]; a retired table that exists, or one that was never listed, is a
/// failure too.
async fn existing_append_only_tables(t: &TestDb) -> Vec<String> {
    let list = append_only_list();
    for retired in RETIRED {
        assert!(
            list.iter().any(|name| name == retired),
            "{retired} is in RETIRED but was never in an append-only list"
        );
    }
    let mut existing = Vec::new();
    for name in list {
        let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
            .bind(&name)
            .fetch_one(&t.owner)
            .await
            .unwrap();
        match (exists, RETIRED.contains(&name.as_str())) {
            (true, false) => existing.push(name),
            (false, true) => {}
            (true, true) => panic!("{name} is in RETIRED but still exists: take it out of RETIRED"),
            (false, false) => panic!(
                "{name} is in the append-only list but not in the database: if a migration \
                 dropped it, add it to RETIRED"
            ),
        }
    }
    existing
}

/// Guard: the 1002 constant above is the migration's own list, not a copy that can drift. Needs
/// no database, so it runs in the Rust lane.
#[test]
fn migration_1002_list_matches_this_file() {
    const GRANTS: &str = include_str!("../../../../migrations/1002_ss_app_grants.sql");
    let between = GRANTS
        .split("-- begin append-only list")
        .nth(1)
        .and_then(|rest| rest.split("-- end append-only list").next())
        .expect("migration 1002 has the begin and end markers around the append-only list");
    let in_migration: Vec<&str> = between
        .lines()
        .filter_map(|line| {
            line.trim()
                .trim_end_matches(',')
                .strip_prefix('\'')?
                .strip_suffix('\'')
        })
        .collect();
    assert_eq!(in_migration, APPEND_ONLY_1002);
}

fn is_permission_denied(err: &sqlx::Error) -> bool {
    err.to_string().contains("permission denied")
}

async fn run_as_app(t: &TestDb, sql: String) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(&t.app)
        .await
        .map(|_| ())
}

/// Guard: migration 1002's append-only list. For every table named there, the app role can read
/// and append, and every UPDATE, DELETE and TRUNCATE is refused by Postgres itself.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn cluster_global_app_role_is_refused_on_every_append_only_table() {
    let t = TestDb::new().await;
    for table in existing_append_only_tables(&t).await {
        let column: String = sqlx::query_scalar(
            "SELECT attname::text FROM pg_attribute \
             WHERE attrelid = $1::regclass AND attnum > 0 AND NOT attisdropped \
               AND attidentity = '' AND attgenerated = '' \
             ORDER BY attnum LIMIT 1",
        )
        .bind(&table)
        .fetch_one(&t.owner)
        .await
        .unwrap_or_else(|e| panic!("{table} is in the list but not in the database: {e}"));

        run_as_app(&t, format!("SELECT count(*) FROM {table}"))
            .await
            .unwrap_or_else(|e| panic!("{table}: app can read: {e}"));
        let can_insert: bool =
            sqlx::query_scalar("SELECT has_table_privilege('ss_app', $1, 'INSERT')")
                .bind(&table)
                .fetch_one(&t.owner)
                .await
                .unwrap();
        assert!(can_insert, "{table}: the app must still be able to append");

        for sql in [
            format!("UPDATE {table} SET {column} = {column}"),
            format!("DELETE FROM {table}"),
            format!("TRUNCATE {table}"),
        ] {
            let err = run_as_app(&t, sql.clone())
                .await
                .expect_err(&format!("{sql} must be refused"));
            assert!(is_permission_denied(&err), "{sql}: {err}");
        }
    }
}

/// Every table in `public` (not a partition) whose name contains "audit" or "activity" that the
/// list does not name.
async fn unlisted_history_tables(t: &TestDb, list: &[String]) -> Vec<String> {
    let found: Vec<String> = sqlx::query_scalar(
        "SELECT c.relname::text FROM pg_class c \
         JOIN pg_namespace n ON n.oid = c.relnamespace \
         WHERE n.nspname = 'public' AND c.relkind IN ('r', 'p') AND NOT c.relispartition \
           AND c.relname ~* '(audit|activity)' \
         ORDER BY 1",
    )
    .fetch_all(&t.owner)
    .await
    .unwrap();
    // The name match is not vacuous: `audit_log` is the permanent history table (Task 7 alters it,
    // it is never dropped), and it matches. Nothing here depends on how many tables match, so
    // dropping `ss_activity_stub` later does not change this check.
    assert!(
        found.iter().any(|name| name == "audit_log"),
        "the name match no longer finds audit_log, so it guards nothing: {found:?}"
    );
    found.into_iter().filter(|n| !list.contains(n)).collect()
}

/// Guard: a new audit or activity table cannot be forgotten. The blanket grant and the default
/// privileges give every table UPDATE and DELETE, so a history table that is not in the list is
/// open to the app role.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn cluster_global_every_audit_or_activity_table_is_in_the_append_only_list() {
    let t = TestDb::new().await;
    let list = append_only_list();
    // Also fails when a listed table is gone without being retired, or retired but still there.
    existing_append_only_tables(&t).await;
    assert_eq!(
        unlisted_history_tables(&t, &list).await,
        Vec::<String>::new(),
        "revoke UPDATE, DELETE and TRUNCATE for ss_app in the migration that creates these \
         tables and add them to APPEND_ONLY_LATER in this file"
    );

    // The guard bites: a new table that looks like history and is not in the list is reported,
    // and is in fact fully writable by the app role until it is listed.
    sqlx::raw_sql("CREATE TABLE ss_future_audit_trail (id int, note text)")
        .execute(&t.owner)
        .await
        .unwrap();
    assert_eq!(
        unlisted_history_tables(&t, &list).await,
        vec!["ss_future_audit_trail".to_string()]
    );
    run_as_app(&t, "DELETE FROM ss_future_audit_trail".to_string())
        .await
        .expect("an unlisted table really is open to the app role");
}

/// Guard: migration 1002 gives the app role no way to move a sequence. USAGE (nextval) and SELECT
/// only, for the sequences that exist and for ones created later.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn cluster_global_app_role_cannot_set_a_sequence() {
    let t = TestDb::new().await;
    // A sequence created after the migration, as a later migration would.
    sqlx::raw_sql("CREATE SEQUENCE ss_future_seq")
        .execute(&t.owner)
        .await
        .unwrap();
    let rows: Vec<(String, bool, bool, bool)> = sqlx::query_as(
        "SELECT sequencename::text, \
                has_sequence_privilege('ss_app', quote_ident(schemaname) || '.' || quote_ident(sequencename), 'USAGE'), \
                has_sequence_privilege('ss_app', quote_ident(schemaname) || '.' || quote_ident(sequencename), 'SELECT'), \
                has_sequence_privilege('ss_app', quote_ident(schemaname) || '.' || quote_ident(sequencename), 'UPDATE') \
         FROM pg_sequences WHERE schemaname = 'public' ORDER BY 1",
    )
    .fetch_all(&t.owner)
    .await
    .unwrap();
    assert!(
        rows.iter().any(|r| r.0 == "ss_future_seq") && rows.len() >= 2,
        "expected the existing sequences and the new one: {rows:?}"
    );
    for (name, usage, select, update) in &rows {
        assert!(*usage && *select, "{name}: app needs USAGE and SELECT");
        assert!(!*update, "{name}: app must not be able to setval");
    }

    // And the behaviour, not just the catalog: nextval works (a line that takes the next id),
    // setval is refused.
    t.record_sample().await;
    let err = run_as_app(
        &t,
        "SELECT setval(pg_get_serial_sequence('audit_log', 'id'), 1000000)".to_string(),
    )
    .await
    .expect_err("setval must be refused");
    assert!(is_permission_denied(&err), "{err}");
}

/// Guard: migration 1002. The migration ledger belongs to the owner role alone.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn cluster_global_app_role_has_no_access_to_the_migration_ledger() {
    let t = TestDb::new().await;
    for sql in [
        "SELECT count(*) FROM _sqlx_migrations",
        "INSERT INTO _sqlx_migrations DEFAULT VALUES",
        "UPDATE _sqlx_migrations SET success = true",
        "DELETE FROM _sqlx_migrations",
        "TRUNCATE _sqlx_migrations",
    ] {
        let err = run_as_app(&t, sql.to_string())
            .await
            .expect_err(&format!("{sql} must be refused"));
        assert!(is_permission_denied(&err), "{sql}: {err}");
    }
}

/// Guard: migration 1000. Signal Story has exactly one community, with the fixed id.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn default_community_row_exists() {
    let t = TestDb::new().await;
    let id: Uuid = sqlx::query_scalar("SELECT id FROM communities")
        .fetch_one(&t.app)
        .await
        .expect("exactly one community");
    assert_eq!(id, buzz_core::tenant::SS_COMMUNITY_ID);
    assert_eq!(id.to_string(), "5195e000-0000-4000-8000-000000000001");
}

// ---- HTTP, through the real sign-in path ------------------------------------------------------
//
// Every request goes through `TestApp`: the device key in the request is resolved by the real
// `load_current_admin`, which builds the `CurrentAdmin`; the settings routes turn it into an
// `AdminSession` from the admin's role. Nothing here builds a session by hand.

async fn call(
    client: &TestClient,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let response = match (method, body) {
        (Method::GET, _) => client.get(uri).await,
        (Method::PUT, Some(body)) => client.put(uri, body).await,
        (method, body) => panic!("call() does not send {method} with {body:?}"),
    };
    (
        StatusCode::from_u16(response.status()).expect("a real status"),
        response.json(),
    )
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn http_get_returns_value_and_version_and_needs_a_session() {
    let t = TestApp::new().await;
    let uri = "/api/ss/settings/computers.heartbeat_seconds";

    let (status, _) = call(&t.anonymous(), Method::GET, uri, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Any signed-in admin may read, whatever the role.
    for role in Role::ALL {
        let admin = t.admin(role).await;
        let (status, body) = call(&t.as_admin(&admin), Method::GET, uri, None).await;
        assert_eq!(status, StatusCode::OK, "{role:?}");
        assert_eq!(
            body,
            json!({"key": "computers.heartbeat_seconds", "value": 30, "version": 1})
        );
    }

    let (status, body) = call(
        &t.as_admin(&t.owner_admin),
        Method::GET,
        "/api/ss/settings/nope.nothing",
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["code"], "unknown_setting");
}

/// Guard: `AdminSession::from(&CurrentAdmin)` and `permission_for`. A Run the day or See money
/// admin is refused on both areas, an Everything admin is allowed, and the activity line names
/// the admin who was signed in.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn http_put_needs_the_permission_for_the_area() {
    let t = TestApp::new().await;
    let computers = "/api/ss/settings/computers.takeover_minutes";
    let connections = "/api/ss/settings/connections.failures_before_attention";

    // Signed out.
    let (status, _) = call(
        &t.anonymous(),
        Method::PUT,
        computers,
        Some(json!({"value": 12})),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Signed in as a role that holds neither permission.
    for role in [Role::RunTheDay, Role::SeeMoney] {
        let admin = t.admin(role).await;
        for (uri, value) in [(computers, 12), (connections, 3)] {
            let (status, body) = call(
                &t.as_admin(&admin),
                Method::PUT,
                uri,
                Some(json!({"value": value})),
            )
            .await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{role:?} {uri}");
            assert_eq!(body["error"], "not_allowed");
        }
    }

    // Nothing changed and nothing was logged by the refusals.
    assert_eq!(t.db.activity_count().await, 0);
    assert_eq!(
        settings::get(&t.db.app, "computers.takeover_minutes")
            .await
            .unwrap(),
        json!(10)
    );
    assert_eq!(
        settings::get(&t.db.app, "connections.failures_before_attention")
            .await
            .unwrap(),
        json!(2)
    );

    // An Everything admin can change each area.
    let client = t.as_admin(&t.owner_admin);
    let (status, body) = call(&client, Method::PUT, computers, Some(json!({"value": 12}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({"key": "computers.takeover_minutes", "value": 12, "version": 2})
    );
    let (status, body) = call(&client, Method::PUT, connections, Some(json!({"value": 3}))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["version"], 2);
    assert_eq!(t.db.activity_count().await, 2);
    let line = t.db.last_activity().await;
    assert_eq!(line.action, "setting.changed");
    assert_eq!(line.actor_id, Some(t.owner_admin.id.to_string()));

    // An admin demoted after signing in is refused on the very next request.
    let second = t.admin(Role::Everything).await;
    let (status, _) = call(
        &t.as_admin(&second),
        Method::PUT,
        computers,
        Some(json!({"value": 13})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    sqlx::query("UPDATE ss_admins SET role = 'run_the_day' WHERE id = $1")
        .bind(second.id)
        .execute(&t.db.owner)
        .await
        .unwrap();
    let (status, _) = call(
        &t.as_admin(&second),
        Method::PUT,
        computers,
        Some(json!({"value": 14})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(
        settings::get(&t.db.app, "computers.takeover_minutes")
            .await
            .unwrap(),
        json!(13)
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn http_put_reports_wrong_type_and_out_of_range_plainly() {
    let t = TestApp::new().await;
    let uri = "/api/ss/settings/computers.takeover_minutes";
    let client = t.as_admin(&t.owner_admin);

    let (status, body) = call(&client, Method::PUT, uri, Some(json!({"value": "ten"}))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "wrong_type");

    let (status, body) = call(&client, Method::PUT, uri, Some(json!({"value": 0}))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "out_of_range");
    assert_eq!(body["min"], 1);
    assert_eq!(body["max"], 120);

    let (status, body) = call(
        &client,
        Method::PUT,
        "/api/ss/settings/nope.nothing",
        Some(json!({"value": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    // A body without "value" is a plain 400, not a server error.
    let (status, _) = call(&client, Method::PUT, uri, Some(json!({"nope": 1}))).await;
    assert!(
        status == StatusCode::BAD_REQUEST || status == StatusCode::UNPROCESSABLE_ENTITY,
        "{status}"
    );
    assert_eq!(t.db.activity_count().await, 0);
}

async fn stored_versions(t: &TestApp, key: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM ss_settings WHERE key = $1")
        .bind(key)
        .fetch_one(&t.db.owner)
        .await
        .unwrap()
}

/// Guard: `expected_version` on PUT. Two admins who both loaded version 1: the first wins, the
/// second gets 409 with what is now in force, and nothing of the second is stored or logged.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn http_put_with_a_stale_expected_version_is_409_and_stores_nothing() {
    let t = TestApp::new().await;
    let key = "computers.takeover_minutes";
    let uri = format!("/api/ss/settings/{key}");
    let client = t.as_admin(&t.owner_admin);

    let (status, body) = call(
        &client,
        Method::PUT,
        &uri,
        Some(json!({"value": 20, "expected_version": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["version"], 2);

    // The second writer also loaded version 1.
    let (status, body) = call(
        &client,
        Method::PUT,
        &uri,
        Some(json!({"value": 30, "expected_version": 1})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "stale_version");
    assert_eq!(body["version"], 2);
    assert_eq!(body["value"], 20);
    assert_eq!(
        stored_versions(&t, key).await,
        2,
        "the refused change stored nothing"
    );
    assert_eq!(t.db.activity_count().await, 1, "and logged nothing");
    assert_eq!(settings::get(&t.db.app, key).await.unwrap(), json!(20));

    // Retrying with the version it was told about works.
    let (status, body) = call(
        &client,
        Method::PUT,
        &uri,
        Some(json!({"value": 30, "expected_version": 2})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["version"], 3);

    // Without expected_version (or with null) nothing changes: the change goes through.
    for (value, body_json) in [
        (40, json!({"value": 40})),
        (50, json!({"value": 50, "expected_version": null})),
    ] {
        let (status, body) = call(&client, Method::PUT, &uri, Some(body_json)).await;
        assert_eq!(status, StatusCode::OK, "{value}: {body}");
    }
    assert_eq!(settings::get(&t.db.app, key).await.unwrap(), json!(50));

    // An expected_version that is not a whole number is a bad request, not a guess.
    let (status, body) = call(
        &client,
        Method::PUT,
        &uri,
        Some(json!({"value": 60, "expected_version": "two"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(settings::get(&t.db.app, key).await.unwrap(), json!(50));
}

/// Guard: the version check happens under the key's lock. Two writers racing with the same
/// expected_version: exactly one succeeds, the other is told 409.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires Postgres"]
async fn http_put_two_racing_writers_with_the_same_expected_version_one_wins() {
    let t = TestApp::new().await;
    let key = "connections.check_interval_minutes";
    let uri = format!("/api/ss/settings/{key}");
    let second = t.admin(Role::Everything).await;
    let client_a = t.as_admin(&t.owner_admin);
    let client_b = t.as_admin(&second);

    let a = call(
        &client_a,
        Method::PUT,
        &uri,
        Some(json!({"value": 20, "expected_version": 1})),
    );
    let b = call(
        &client_b,
        Method::PUT,
        &uri,
        Some(json!({"value": 25, "expected_version": 1})),
    );
    let ((status_a, body_a), (status_b, body_b)) = tokio::join!(a, b);

    let mut statuses = [status_a, status_b];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::OK, StatusCode::CONFLICT],
        "{body_a} / {body_b}"
    );
    let (winner_value, loser_body) = if status_a == StatusCode::OK {
        (20, body_b)
    } else {
        (25, body_a)
    };
    assert_eq!(loser_body["version"], 2);
    assert_eq!(loser_body["value"], winner_value);
    assert_eq!(stored_versions(&t, key).await, 2);
    assert_eq!(t.db.activity_count().await, 1);
    assert_eq!(
        settings::get(&t.db.app, key).await.unwrap(),
        json!(winner_value)
    );
}
