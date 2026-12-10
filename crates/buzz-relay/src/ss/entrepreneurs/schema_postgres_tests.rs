//! Postgres-backed proofs for the Phase 5 schema (migrations 1400 to 1406), its settings, the
//! batch route and the activity actor.
//!
//! Each test names the guard it depends on; removing that guard makes the test fail. Every write
//! that is meant to be refused is made through the `ss_app` pool, the role the deployed relay
//! uses, so a refusal proves the role's rights and not the owner's, except where a test says it
//! runs as the owner (the append-only triggers refuse the owner too).
//!
//! All Postgres tests are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (module name contains `postgres_tests`), and the Rust lane skips
//! them. Run locally with `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`. The tests with no
//! `#[ignore]` read the migration files only and run everywhere.

use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::Router;
use buzz_core::ss::clock::SystemClock;
use buzz_core::ss::roles::Role;
use buzz_db::ss_entrepreneurs::rows;
use chrono::NaiveDate;
use serde_json::{json, Value};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{Connection, PgConnection, PgPool};
use tower::ServiceExt;
use uuid::Uuid;

use super::ports::{Fakes, Ports};
use super::settings::defs;
use super::{jobs, EntrepreneurState};
use crate::ss::activity::{self, Actor, ActorRef, Entry, Filter, Target};
use crate::ss::settings;
use crate::ss::test_support::{TestAdmin, TestApp, TestDb};

const MESSAGE_LEDGER: &str = "ss ledger is append-only";

/// The twenty four tables the Phase 5 migrations create, in the order they are created.
const P5_TABLES: [&str; 24] = [
    "ss_entrepreneurs",
    "ss_applications",
    "ss_agreement_versions",
    "ss_agreement_signatures",
    "ss_team_sessions",
    "ss_entrepreneur_bank",
    "ss_training_steps",
    "ss_training_progress",
    "ss_quiz_attempts",
    "ss_practice_calls",
    "ss_guide_topics",
    "ss_calls",
    "ss_call_attempts",
    "ss_call_helpful",
    "ss_business_entrepreneur",
    "ss_step_credits",
    "ss_commission_queries",
    "ss_support_assignments",
    "ss_absence_events",
    "ss_cover_days",
    "ss_payout_runs",
    "ss_payout_lines",
    "ss_entrepreneur_alerts",
    "ss_client_notes",
];

/// The four append-only ledgers: no UPDATE, DELETE or TRUNCATE for anyone.
const LEDGERS: [&str; 4] = [
    "ss_step_credits",
    "ss_call_attempts",
    "ss_absence_events",
    "ss_cover_days",
];

/// Tables whose rows the app role may not change or delete (history that must stay as written).
const NO_UPDATE_NO_DELETE: [&str; 3] = [
    "ss_agreement_versions",
    "ss_agreement_signatures",
    "ss_quiz_attempts",
];

/// Tables the app role may change but not delete.
const NO_DELETE: [&str; 12] = [
    "ss_entrepreneurs",
    "ss_applications",
    "ss_training_steps",
    "ss_practice_calls",
    "ss_guide_topics",
    "ss_calls",
    "ss_call_helpful",
    "ss_business_entrepreneur",
    "ss_commission_queries",
    "ss_support_assignments",
    "ss_entrepreneur_alerts",
    "ss_client_notes",
];

/// Tables the app role may change and delete (sessions expire, a draft run's lines are rebuilt,
/// bank details can be erased, training progress can be reset).
const FULL_ROW_RIGHTS: [&str; 5] = [
    "ss_team_sessions",
    "ss_entrepreneur_bank",
    "ss_training_progress",
    "ss_payout_runs",
    "ss_payout_lines",
];

fn migrations_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations")
}

fn phase_five_files() -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = std::fs::read_dir(migrations_dir())
        .expect("read the migrations directory")
        .map(|entry| entry.expect("migration entry").path())
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.to_owned();
            let number: u32 = name.get(..4)?.parse().ok()?;
            (1400..=1499).contains(&number).then(|| {
                (
                    name,
                    std::fs::read_to_string(&path).expect("read a migration"),
                )
            })
        })
        .collect();
    files.sort();
    files
}

// ---- helpers --------------------------------------------------------------------------------

fn text_of(err: &sqlx::Error) -> String {
    err.to_string()
}

fn constraint_of(err: &sqlx::Error) -> Option<String> {
    err.as_database_error()
        .and_then(|e| e.constraint().map(str::to_owned))
}

fn sqlstate_of(err: &sqlx::Error) -> Option<String> {
    err.as_database_error()
        .and_then(|e| e.code().map(|c| c.to_string()))
}

async fn exec(pool: &PgPool, sql: &str) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(pool)
        .await
        .map(|_| ())
}

async fn person(pool: &PgPool) -> Uuid {
    let n = Uuid::new_v4().as_u128() % 10_000_000;
    sqlx::query_scalar("INSERT INTO ss_entrepreneurs (name, cell) VALUES ($1, $2) RETURNING id")
        .bind(format!("Test person {n}"))
        .bind(format!("+2782{n:07}"))
        .fetch_one(pool)
        .await
        .expect("insert an entrepreneur")
}

async fn credit(
    pool: &PgPool,
    business: Uuid,
    step: &str,
    person: Option<Uuid>,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_step_credits (business_id, step, entrepreneur_id, evidence) \
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(business)
    .bind(step)
    .bind(person)
    .bind(json!({"quote": "yes, send it"}))
    .fetch_one(pool)
    .await
}

async fn reversal(
    pool: &PgPool,
    credit_id: Uuid,
    business: Uuid,
    step: &str,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_step_credits (business_id, step, evidence, reverses_id, reason) \
         VALUES ($1, $2, $3, $4, 'an admin took it back') RETURNING id",
    )
    .bind(business)
    .bind(step)
    .bind(json!({"admin": "changed"}))
    .bind(credit_id)
    .fetch_one(pool)
    .await
}

async fn call_for(pool: &PgPool, business: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO ss_calls (business_id, reason) VALUES ($1, 'offer_ignored') RETURNING id",
    )
    .bind(business)
    .fetch_one(pool)
    .await
    .expect("insert a call")
}

async fn attempt(pool: &PgPool, call: Uuid, business: Uuid, who: Uuid, try_no: i32) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO ss_call_attempts (call_id, business_id, entrepreneur_id, try_no, result) \
         VALUES ($1, $2, $3, $4, 'no_answer') RETURNING id",
    )
    .bind(call)
    .bind(business)
    .bind(who)
    .bind(try_no)
    .fetch_one(pool)
    .await
    .expect("insert an attempt")
}

fn day(year: i32, month: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(year, month, d).expect("a real date")
}

async fn cover_day_row(
    pool: &PgPool,
    on: NaiveDate,
    business: Uuid,
    cover: Uuid,
    away: Uuid,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_cover_days \
             (day, business_id, cover_entrepreneur_id, covers_for_entrepreneur_id, kind, evidence_ref) \
         VALUES ($1, $2, $3, $4, 'call', $5) RETURNING id",
    )
    .bind(on)
    .bind(business)
    .bind(cover)
    .bind(away)
    .bind(Uuid::new_v4())
    .fetch_one(pool)
    .await
}

/// One row in each ledger table, made as the owner. Returns the table name and the row id.
async fn one_row_in_each_ledger(db: &TestDb) -> Vec<(&'static str, Uuid)> {
    let a = person(&db.owner).await;
    let b = person(&db.owner).await;
    let business = Uuid::new_v4();
    let call = call_for(&db.owner, business).await;
    let attempt_id = attempt(&db.owner, call, business, a, 1).await;
    let credit_id = credit(&db.owner, business, "got_yes", Some(a))
        .await
        .expect("a credit");
    let absence_id: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_absence_events (entrepreneur_id, kind, at) \
         VALUES ($1, 'pause_start', '2026-12-08') RETURNING id",
    )
    .bind(a)
    .fetch_one(&db.owner)
    .await
    .expect("an absence event");
    let cover_id = cover_day_row(&db.owner, day(2026, 12, 9), business, b, a)
        .await
        .expect("a cover day");
    vec![
        ("ss_step_credits", credit_id),
        ("ss_call_attempts", attempt_id),
        ("ss_absence_events", absence_id),
        ("ss_cover_days", cover_id),
    ]
}

// ---- no database ----------------------------------------------------------------------------

/// Guard: the seven files named in the brief exist, nothing else lives in the 14xx range, every
/// table is registered as Signal Story global in the file that creates it, no file has an
/// em-dash, and every file leaves its business ids as plain uuids and says why.
#[test]
fn schema_files_are_the_named_ones_and_register_every_table() {
    let files = phase_five_files();
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "1400_ss_entrepreneurs.sql",
            "1401_ss_training.sql",
            "1402_ss_calls.sql",
            "1403_ss_step_credits.sql",
            "1404_ss_support_absence.sql",
            "1405_ss_payouts.sql",
            "1406_ss_alerts_notes.sql",
        ]
    );
    let mut created = Vec::new();
    for (name, sql) in &files {
        assert!(!sql.contains('\u{2014}'), "{name} has an em-dash");
        assert!(
            sql.lines()
                .take_while(|l| l.starts_with("--") || l.is_empty())
                .any(|l| l.contains("COST SHAPE")),
            "{name}: the header must state the cost shape"
        );
        for line in sql.lines() {
            if let Some(rest) = line.strip_prefix("CREATE TABLE ") {
                created.push(rest.split_whitespace().next().expect("a name").to_owned());
            }
        }
        for table in created
            .iter()
            .filter(|t| sql.contains(&format!("CREATE TABLE {t} ")))
        {
            assert!(
                sql.contains(&format!("('{table}',")),
                "{name}: {table} is not in _operator_global_tables"
            );
        }
    }
    assert_eq!(created, P5_TABLES);
    // 1407 is reserved for the cross-phase foreign keys (Task 36).
    assert!(!names.iter().any(|n| n.starts_with("1407")));
    for (name, sql) in &files {
        let flat = sql.replace("\n-- ", " ");
        assert!(
            flat.contains("MIGRATION 1407 IS RESERVED"),
            "{name} does not say that 1407 is reserved"
        );
    }
}

/// Guard: `P5_TABLES` and the privilege lists below partition the tables (each table is in exactly
/// one rights list), so a new table cannot be forgotten by the grant test.
#[test]
fn the_privilege_lists_cover_every_table_once() {
    let mut seen: Vec<&str> = Vec::new();
    for list in [
        &LEDGERS[..],
        &NO_UPDATE_NO_DELETE[..],
        &NO_DELETE[..],
        &FULL_ROW_RIGHTS[..],
    ] {
        seen.extend(list.iter());
    }
    seen.sort_unstable();
    let mut expect = P5_TABLES.to_vec();
    expect.sort_unstable();
    assert_eq!(seen, expect);
}

// ---- migrations -----------------------------------------------------------------------------

/// Migrations 1400 to 1406 apply in order on a database built from nothing and on one that stood
/// at 1399, and the second path leaves the same tables as the first.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn migrations_apply_in_order() {
    // On a database built from nothing (the test template runs every migration as the owner).
    let db = TestDb::new().await;
    let versions: Vec<i64> = sqlx::query_scalar(
        "SELECT version FROM _sqlx_migrations WHERE success ORDER BY installed_on, version",
    )
    .fetch_all(&db.owner)
    .await
    .expect("read the migration ledger");
    let mut sorted = versions.clone();
    sorted.sort_unstable();
    assert_eq!(
        versions, sorted,
        "migrations were not applied in version order"
    );
    for version in 1400..=1406 {
        assert!(
            versions.contains(&version),
            "migration {version} did not apply"
        );
    }
    assert!(
        !versions.contains(&1407),
        "1407 is reserved and has no file"
    );
    for table in P5_TABLES {
        assert!(exists(&db.owner, table).await, "{table} is missing");
    }

    // On a database that stood at 1399: build it to 1399, check nothing of Phase 5 exists, then
    // apply the rest.
    let admin_url = crate::test_support::database_url();
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(&admin_url)
        .await
        .expect("connect to the test server");
    let name = format!("ss_p5_t26_{}", Uuid::new_v4().simple());
    exec(&admin, &format!("CREATE DATABASE {name}"))
        .await
        .expect("create");
    let result = async {
        let options = PgConnectOptions::from_str(&admin_url)
            .expect("parse the url")
            .database(&name);
        let mut conn = PgConnection::connect_with(&options).await?;
        let migrator = sqlx::migrate::Migrator::new(migrations_dir().as_path())
            .await
            .expect("load the migrations");
        migrator
            .run_to(1399, &mut conn)
            .await
            .expect("migrate to 1399");
        let top: i64 = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations")
            .fetch_one(&mut conn)
            .await?;
        assert!(top <= 1399, "the database is at {top}, not at 1399");
        let before: Vec<String> = sqlx::query_scalar(
            "SELECT tablename::text FROM pg_tables WHERE schemaname = 'public' \
             AND tablename = ANY($1)",
        )
        .bind(
            P5_TABLES
                .iter()
                .map(|t| (*t).to_owned())
                .collect::<Vec<_>>(),
        )
        .fetch_all(&mut conn)
        .await?;
        assert!(
            before.is_empty(),
            "Phase 5 tables exist at 1399: {before:?}"
        );
        migrator.run(&mut conn).await.expect("migrate the rest");
        let after: Vec<String> = sqlx::query_scalar(
            "SELECT tablename::text FROM pg_tables WHERE schemaname = 'public' \
             AND tablename = ANY($1) ORDER BY tablename",
        )
        .bind(
            P5_TABLES
                .iter()
                .map(|t| (*t).to_owned())
                .collect::<Vec<_>>(),
        )
        .fetch_all(&mut conn)
        .await?;
        let mut expect: Vec<String> = P5_TABLES.iter().map(|t| (*t).to_owned()).collect();
        expect.sort();
        assert_eq!(after, expect);
        // Running again changes nothing.
        migrator
            .run(&mut conn)
            .await
            .expect("a second run is a no-op");
        conn.close().await?;
        Ok::<(), sqlx::Error>(())
    }
    .await;
    let _ = exec(
        &admin,
        &format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"),
    )
    .await;
    result.expect("migrate from 1399");
}

async fn exists(pool: &PgPool, table: &str) -> bool {
    sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
        .bind(format!("public.{table}"))
        .fetch_one(pool)
        .await
        .expect("look for the table")
}

// ---- the ledgers ----------------------------------------------------------------------------

/// Guard: the row triggers and the statement trigger of `ss_ledger_refuse_change` (refuse the
/// owner) and the REVOKE in each migration (refuse `ss_app`). Each ledger table gets all three
/// statements as both roles.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn ledger_tables_refuse_update_and_delete() {
    let db = TestDb::new().await;
    let rows = one_row_in_each_ledger(&db).await;
    assert_eq!(rows.len(), LEDGERS.len());
    for (table, id) in &rows {
        let update = match *table {
            "ss_step_credits" => "UPDATE ss_step_credits SET reason = 'edited'",
            "ss_call_attempts" => "UPDATE ss_call_attempts SET note = 'edited'",
            "ss_absence_events" => "UPDATE ss_absence_events SET created_by = gen_random_uuid()",
            _ => "UPDATE ss_cover_days SET kind = 'change'",
        };
        let statements = [
            format!("{update} WHERE id = '{id}'"),
            format!("DELETE FROM {table} WHERE id = '{id}'"),
            // CASCADE: a table another table points at cannot be truncated without it, and
            // Postgres refuses that before any trigger runs.
            format!("TRUNCATE {table} CASCADE"),
        ];
        for sql in &statements {
            // The owner is refused by the trigger.
            let err = exec(&db.owner, sql)
                .await
                .expect_err("the owner is refused");
            assert!(
                text_of(&err).contains(MESSAGE_LEDGER),
                "{sql} as owner: {}",
                text_of(&err)
            );
            // The app role is refused by privilege before any trigger could run.
            let err = exec(&db.app, sql)
                .await
                .expect_err("the app role is refused");
            assert!(
                text_of(&err).contains("permission denied"),
                "{sql} as ss_app: {}",
                text_of(&err)
            );
        }
        // The row is untouched and still readable and insertable as the app role.
        let n: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE id = '{id}'"
        )))
        .fetch_one(&db.app)
        .await
        .expect("the app role can read a ledger");
        assert_eq!(n, 1, "{table}");
    }
    // No UPDATE, DELETE or TRUNCATE grant, and SELECT and INSERT stay.
    for table in LEDGERS {
        for (privilege, expected) in [
            ("SELECT", true),
            ("INSERT", true),
            ("UPDATE", false),
            ("DELETE", false),
            ("TRUNCATE", false),
        ] {
            assert_eq!(
                has_privilege(&db, table, privilege).await,
                expected,
                "{table} {privilege}"
            );
        }
    }
}

async fn has_privilege(db: &TestDb, table: &str, privilege: &str) -> bool {
    sqlx::query_scalar("SELECT has_table_privilege('ss_app', $1, $2)")
        .bind(format!("public.{table}"))
        .bind(privilege)
        .fetch_one(&db.owner)
        .await
        .expect("read the privilege")
}

/// Guard: each migration's REVOKE statements. Every Phase 5 table is checked for SELECT, INSERT,
/// UPDATE, DELETE and TRUNCATE against the list it belongs to.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_app_role_has_exactly_the_rights_each_table_needs() {
    let db = TestDb::new().await;
    for table in P5_TABLES {
        let (update, delete) = if LEDGERS.contains(&table) || NO_UPDATE_NO_DELETE.contains(&table) {
            (false, false)
        } else if NO_DELETE.contains(&table) {
            (true, false)
        } else {
            assert!(
                FULL_ROW_RIGHTS.contains(&table),
                "{table} is in no rights list"
            );
            (true, true)
        };
        assert!(has_privilege(&db, table, "SELECT").await, "{table} SELECT");
        assert!(has_privilege(&db, table, "INSERT").await, "{table} INSERT");
        assert_eq!(
            has_privilege(&db, table, "UPDATE").await,
            update,
            "{table} UPDATE"
        );
        assert_eq!(
            has_privilege(&db, table, "DELETE").await,
            delete,
            "{table} DELETE"
        );
        assert!(
            !has_privilege(&db, table, "TRUNCATE").await,
            "{table} TRUNCATE"
        );
    }
}

/// Guard: the one-live-credit trigger. A second live credit for a business and step fails; after
/// a reversing row a new one is accepted; a reversal must match the credit it undoes; a credit with
/// no evidence is refused; two inserts at the same moment leave exactly one.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn one_live_step_credit_per_business_step() {
    let db = TestDb::new().await;
    let pool = &db.app;
    let (a, b) = (person(pool).await, person(pool).await);
    let business = Uuid::new_v4();

    let first = credit(pool, business, "got_yes", Some(a))
        .await
        .expect("the first credit");
    let err = credit(pool, business, "got_yes", Some(b))
        .await
        .expect_err("a second live credit");
    assert_eq!(sqlstate_of(&err).as_deref(), Some("23505"), "{err}");
    assert_eq!(
        constraint_of(&err).as_deref(),
        Some("ss_step_credits_one_live_per_business_step")
    );
    // Another step, and another business, are separate.
    credit(pool, business, "brought_in", Some(a))
        .await
        .expect("another step");
    credit(pool, Uuid::new_v4(), "got_yes", Some(b))
        .await
        .expect("another business");

    // A reversal must match the credit it undoes.
    let other = credit(pool, Uuid::new_v4(), "got_yes", Some(a))
        .await
        .expect("a credit");
    let wrong = reversal(pool, other, business, "got_yes")
        .await
        .expect_err("another business");
    assert_eq!(
        constraint_of(&wrong).as_deref(),
        Some("ss_step_credits_reversal_matches_credit"),
        "{wrong}"
    );
    let wrong = reversal(pool, first, business, "brought_in")
        .await
        .expect_err("another step");
    assert_eq!(
        constraint_of(&wrong).as_deref(),
        Some("ss_step_credits_reversal_matches_credit"),
        "{wrong}"
    );
    let missing = reversal(pool, Uuid::new_v4(), business, "got_yes")
        .await
        .expect_err("no such credit");
    assert!(sqlstate_of(&missing).is_some(), "{missing}");

    // A reversing row with no reason, and a credit with no evidence, are refused.
    let no_reason = sqlx::query(
        "INSERT INTO ss_step_credits (business_id, step, evidence, reverses_id) \
         VALUES ($1, 'got_yes', '{\"a\": 1}', $2)",
    )
    .bind(business)
    .bind(first)
    .execute(pool)
    .await
    .expect_err("a reversal needs a reason");
    assert_eq!(
        constraint_of(&no_reason).as_deref(),
        Some("ss_step_credits_reversal_has_reason")
    );
    for evidence in [json!({}), json!([1]), json!("text"), json!(null)] {
        let refused = sqlx::query(
            "INSERT INTO ss_step_credits (business_id, step, evidence) VALUES ($1, 'got_yes', $2)",
        )
        .bind(Uuid::new_v4())
        .bind(&evidence)
        .execute(pool)
        .await;
        assert!(refused.is_err(), "evidence {evidence} was accepted");
    }

    // After a reversing row a new credit is accepted, and the old one cannot be reversed twice.
    reversal(pool, first, business, "got_yes")
        .await
        .expect("reverse the live credit");
    let twice = reversal(pool, first, business, "got_yes")
        .await
        .expect_err("reversed twice");
    assert_eq!(sqlstate_of(&twice).as_deref(), Some("23505"), "{twice}");
    let second = credit(pool, business, "got_yes", Some(b))
        .await
        .expect("a new credit after the reversal");
    assert_ne!(first, second);
    // ... and that one is live again.
    credit(pool, business, "got_yes", Some(a))
        .await
        .expect_err("live again");

    // Two inserts at the same moment leave exactly one live credit. Eight at once, half as the
    // owner (the trigger holds for every role).
    let racing = Uuid::new_v4();
    let mut tasks = Vec::new();
    for i in 0..8 {
        let pool = if i % 2 == 0 {
            db.app.clone()
        } else {
            db.owner.clone()
        };
        tasks.push(tokio::spawn(async move {
            credit(&pool, racing, "got_payment", None).await
        }));
    }
    let mut accepted = 0;
    for task in tasks {
        match task.await.expect("the task ran") {
            Ok(_) => accepted += 1,
            Err(e) => assert_eq!(sqlstate_of(&e).as_deref(), Some("23505"), "{e}"),
        }
    }
    assert_eq!(accepted, 1, "exactly one parallel insert is accepted");
    let live: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ss_step_credits c WHERE c.business_id = $1 AND c.step = 'got_payment' \
         AND c.reverses_id IS NULL AND NOT EXISTS (SELECT 1 FROM ss_step_credits r WHERE r.reverses_id = c.id)",
    )
    .bind(racing)
    .fetch_one(&db.owner)
    .await
    .expect("count");
    assert_eq!(live, 1);
}

/// Guard: the unique partial index on the open ownership row, and the two on open support rows.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn one_entrepreneur_per_business_at_a_time() {
    let db = TestDb::new().await;
    let pool = &db.app;
    let (a, b) = (person(pool).await, person(pool).await);
    let business = Uuid::new_v4();
    let open = |who: Uuid, via: &'static str| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO ss_business_entrepreneur (business_id, entrepreneur_id, via) \
                 VALUES ($1, $2, $3) RETURNING id",
            )
            .bind(business)
            .bind(who)
            .bind(via)
            .fetch_one(&pool)
            .await
        }
    };
    let first = open(a, "link").await.expect("the first owner");
    let err = open(b, "admin").await.expect_err("a second open owner");
    assert_eq!(
        constraint_of(&err).as_deref(),
        Some("ss_business_entrepreneur_one_open"),
        "{err}"
    );
    // Closing the row hands the business over, with history kept.
    sqlx::query("UPDATE ss_business_entrepreneur SET to_at = now() WHERE id = $1")
        .bind(first)
        .execute(pool)
        .await
        .expect("close the row");
    open(b, "admin").await.expect("the next owner");
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_business_entrepreneur WHERE business_id = $1")
            .bind(business)
            .fetch_one(pool)
            .await
            .expect("count");
    assert_eq!(rows, 2);
    // A row cannot end before it starts.
    let backwards = sqlx::query(
        "INSERT INTO ss_business_entrepreneur (business_id, entrepreneur_id, via, from_at, to_at) \
         VALUES ($1, $2, 'link', now(), now() - interval '1 day')",
    )
    .bind(Uuid::new_v4())
    .bind(a)
    .execute(pool)
    .await;
    assert!(backwards.is_err());
}

/// Guard: the two unique partial indexes on `ss_support_assignments` and the check that a cover
/// row names whom it covers for.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn one_primary_supporter_and_one_cover_per_business() {
    let db = TestDb::new().await;
    let pool = &db.app;
    let (a, b, c) = (person(pool).await, person(pool).await, person(pool).await);
    let business = Uuid::new_v4();
    let primary = |who: Option<Uuid>| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO ss_support_assignments (business_id, entrepreneur_id, kind) \
                 VALUES ($1, $2, 'primary') RETURNING id",
            )
            .bind(business)
            .bind(who)
            .fetch_one(&pool)
            .await
        }
    };
    let cover = |who: Uuid, away: Option<Uuid>| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>(
                "INSERT INTO ss_support_assignments (business_id, entrepreneur_id, kind, covers_for) \
                 VALUES ($1, $2, 'cover', $3) RETURNING id",
            )
            .bind(business)
            .bind(who)
            .bind(away)
            .fetch_one(&pool)
            .await
        }
    };
    let first = primary(Some(a)).await.expect("the primary supporter");
    let err = primary(Some(b)).await.expect_err("a second open primary");
    assert_eq!(
        constraint_of(&err).as_deref(),
        Some("ss_support_assignments_one_open_primary"),
        "{err}"
    );
    // Success looks after the client when nobody does: null counts as a supporter too.
    let err = primary(None)
        .await
        .expect_err("a second open primary, Success this time");
    assert_eq!(
        constraint_of(&err).as_deref(),
        Some("ss_support_assignments_one_open_primary"),
        "{err}"
    );
    // One open cover beside the primary, and no second.
    let first_cover = cover(b, Some(a)).await.expect("the cover");
    let err = cover(c, Some(a)).await.expect_err("a second open cover");
    assert_eq!(
        constraint_of(&err).as_deref(),
        Some("ss_support_assignments_one_open_cover"),
        "{err}"
    );
    // A cover row names whom it covers for, and a primary row does not.
    let err = cover(c, None).await.expect_err("a cover for nobody");
    assert_eq!(
        constraint_of(&err).as_deref(),
        Some("ss_support_assignments_cover_names_who"),
        "{err}"
    );
    let err = sqlx::query(
        "INSERT INTO ss_support_assignments (business_id, entrepreneur_id, kind, covers_for) \
         VALUES ($1, $2, 'primary', $3)",
    )
    .bind(Uuid::new_v4())
    .bind(a)
    .bind(b)
    .execute(pool)
    .await
    .expect_err("a primary that covers for someone");
    assert_eq!(
        constraint_of(&err).as_deref(),
        Some("ss_support_assignments_cover_names_who"),
        "{err}"
    );
    // Closing both lets the next ones in.
    sqlx::query("UPDATE ss_support_assignments SET to_at = now() WHERE id = ANY($1)")
        .bind(vec![first, first_cover])
        .execute(pool)
        .await
        .expect("close them");
    primary(Some(b)).await.expect("the next primary");
    cover(c, Some(b)).await.expect("the next cover");
}

// ---- payouts --------------------------------------------------------------------------------

async fn draft_run(pool: &PgPool, month: NaiveDate) -> Uuid {
    sqlx::query_scalar("INSERT INTO ss_payout_runs (month, pay_date) VALUES ($1, $2) RETURNING id")
        .bind(month)
        .bind(day(month.year_of(), month.month_of(), 28))
        .fetch_one(pool)
        .await
        .expect("insert a draft run")
}

trait DateParts {
    fn year_of(&self) -> i32;
    fn month_of(&self) -> u32;
}

impl DateParts for NaiveDate {
    fn year_of(&self) -> i32 {
        chrono::Datelike::year(self)
    }
    fn month_of(&self) -> u32 {
        chrono::Datelike::month(self)
    }
}

async fn line(pool: &PgPool, run: Uuid, who: Uuid, cents: i64) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_payout_lines (run_id, entrepreneur_id, kind, business_id, cents) \
         VALUES ($1, $2, 'commission', $3, $4) RETURNING id",
    )
    .bind(run)
    .bind(who)
    .bind(Uuid::new_v4())
    .bind(cents)
    .fetch_one(pool)
    .await
}

async fn approve(pool: &PgPool, run: Uuid, admin: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_payout_runs SET state = 'approved', approved_by = $2, approved_at = now(), \
                lines_hash = sha256('lines'::bytea) WHERE id = $1",
    )
    .bind(run)
    .bind(admin)
    .execute(pool)
    .await
    .map(|_| ())
}

/// Guard: the freeze triggers on `ss_payout_lines` and `ss_payout_runs`, and the `FOR SHARE` read
/// that makes a line written during approval either part of it or refused.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn payout_lines_frozen_after_approval() {
    let t = TestApp::new().await;
    let pool = &t.db.app;
    let who = person(pool).await;
    let admin = t.owner_admin.id;
    let run = draft_run(pool, day(2026, 12, 1)).await;

    // A draft's lines can be inserted, changed and deleted.
    let kept = line(pool, run, who, 10_000)
        .await
        .expect("insert on a draft");
    let doomed = line(pool, run, who, 500).await.expect("insert on a draft");
    sqlx::query("UPDATE ss_payout_lines SET cents = 12_000 WHERE id = $1")
        .bind(kept)
        .execute(pool)
        .await
        .expect("update on a draft");
    sqlx::query("DELETE FROM ss_payout_lines WHERE id = $1")
        .bind(doomed)
        .execute(pool)
        .await
        .expect("delete on a draft");
    // Only an adjustment may be negative.
    let negative = line(pool, run, who, -1)
        .await
        .expect_err("a negative commission");
    assert_eq!(
        constraint_of(&negative).as_deref(),
        Some("ss_payout_lines_only_adjustments_are_negative")
    );
    // A run cannot be approved without a signer, a time and a hash, and a draft cannot be paid.
    let unsigned = sqlx::query("UPDATE ss_payout_runs SET state = 'approved' WHERE id = $1")
        .bind(run)
        .execute(pool)
        .await
        .expect_err("approval needs a signer");
    assert_eq!(
        constraint_of(&unsigned).as_deref(),
        Some("ss_payout_runs_approved_is_signed")
    );
    let skipped = sqlx::query(
        "UPDATE ss_payout_runs SET state = 'paid', paid_at = now(), approved_by = $2, \
                approved_at = now(), lines_hash = sha256('x'::bytea) WHERE id = $1",
    )
    .bind(run)
    .bind(admin)
    .execute(pool)
    .await
    .expect_err("a draft cannot be paid");
    assert!(
        text_of(&skipped).contains("must be approved before it is paid"),
        "{skipped}"
    );

    approve(pool, run, admin).await.expect("approve the run");

    // Frozen: insert, update (the amount, and moving the line to another run) and delete all fail,
    // for the app role and for the owner.
    let other = draft_run(pool, day(2027, 1, 1)).await;
    for pool in [&t.db.app, &t.db.owner] {
        let err = line(pool, run, who, 1)
            .await
            .expect_err("insert on an approved run");
        assert!(text_of(&err).contains("frozen"), "{err}");
        let err = sqlx::query("UPDATE ss_payout_lines SET cents = 1 WHERE id = $1")
            .bind(kept)
            .execute(pool)
            .await
            .expect_err("update on an approved run");
        assert!(text_of(&err).contains("frozen"), "{err}");
        let err = sqlx::query("UPDATE ss_payout_lines SET run_id = $2 WHERE id = $1")
            .bind(kept)
            .bind(other)
            .execute(pool)
            .await
            .expect_err("move a line out of an approved run");
        assert!(text_of(&err).contains("frozen"), "{err}");
        let err = sqlx::query("DELETE FROM ss_payout_lines WHERE id = $1")
            .bind(kept)
            .execute(pool)
            .await
            .expect_err("delete on an approved run");
        assert!(text_of(&err).contains("frozen"), "{err}");
    }
    // Nor can a line be moved INTO an approved run from a draft.
    let drifter = line(pool, other, who, 7)
        .await
        .expect("a line on another draft");
    let err = sqlx::query("UPDATE ss_payout_lines SET run_id = $2 WHERE id = $1")
        .bind(drifter)
        .bind(run)
        .execute(pool)
        .await
        .expect_err("move a line into an approved run");
    assert!(text_of(&err).contains("frozen"), "{err}");
    let cents: i64 = sqlx::query_scalar("SELECT cents FROM ss_payout_lines WHERE id = $1")
        .bind(kept)
        .fetch_one(pool)
        .await
        .expect("read the line");
    assert_eq!(cents, 12_000, "the frozen line is unchanged");

    // The approved run itself: nothing but "paid" may change, and it cannot be deleted.
    for sql in [
        format!("UPDATE ss_payout_runs SET total_cents = 1 WHERE id = '{run}'"),
        format!("UPDATE ss_payout_runs SET pay_date = pay_date + 1 WHERE id = '{run}'"),
        format!("UPDATE ss_payout_runs SET state = 'draft', approved_by = NULL, approved_at = NULL WHERE id = '{run}'"),
        format!("UPDATE ss_payout_runs SET lines_hash = sha256('other'::bytea) WHERE id = '{run}'"),
        format!("DELETE FROM ss_payout_runs WHERE id = '{run}'"),
    ] {
        let err = exec(pool, &sql).await.expect_err("the approved run is frozen");
        assert!(text_of(&err).contains("frozen") || text_of(&err).contains("cannot be deleted"), "{sql}: {err}");
    }
    sqlx::query("UPDATE ss_payout_runs SET state = 'paid', paid_at = now() WHERE id = $1")
        .bind(run)
        .execute(pool)
        .await
        .expect("an approved run may become paid");
    let err = exec(
        pool,
        &format!("UPDATE ss_payout_runs SET paid_at = now() WHERE id = '{run}'"),
    )
    .await
    .expect_err("a paid run is frozen");
    assert!(text_of(&err).contains("frozen"), "{err}");
    // A draft run can still be deleted (with no lines).
    exec(
        pool,
        &format!("DELETE FROM ss_payout_lines WHERE run_id = '{other}'"),
    )
    .await
    .expect("clear");
    exec(
        pool,
        &format!("DELETE FROM ss_payout_runs WHERE id = '{other}'"),
    )
    .await
    .expect("a draft run can be deleted");
}

/// Guard: `FOR SHARE` in `ss_payout_lines_freeze`. A line inserted while the approval is still
/// open waits for it and is then refused; without the lock it would see a draft and slip in.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_line_written_during_approval_is_refused_not_lost() {
    let t = TestApp::new().await;
    let who = person(&t.db.app).await;
    let run = draft_run(&t.db.app, day(2026, 12, 1)).await;
    let admin = t.owner_admin.id;

    let mut approving = t.db.owner.begin().await.expect("begin the approval");
    sqlx::query(
        "UPDATE ss_payout_runs SET state = 'approved', approved_by = $2, approved_at = now(), \
                lines_hash = sha256('lines'::bytea) WHERE id = $1",
    )
    .bind(run)
    .bind(admin)
    .execute(&mut *approving)
    .await
    .expect("approve, not yet committed");

    let writer_pool = t.db.app.clone();
    let writer = tokio::spawn(async move { line(&writer_pool, run, who, 100).await });
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(
        !writer.is_finished(),
        "the line did not wait for the approval"
    );
    approving.commit().await.expect("commit the approval");
    let outcome = tokio::time::timeout(Duration::from_secs(10), writer)
        .await
        .expect("the writer finishes once the approval commits")
        .expect("the task ran");
    let err = outcome.expect_err("the line is refused after the approval");
    assert!(text_of(&err).contains("frozen"), "{err}");
    let lines: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_payout_lines WHERE run_id = $1")
        .bind(run)
        .fetch_one(&t.db.owner)
        .await
        .expect("count");
    assert_eq!(lines, 0);
}

// ---- other constraints ----------------------------------------------------------------------

/// Guard: the unique open call per business, the call states and the (call, try) key.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_have_one_open_row_per_business_and_one_attempt_per_try() {
    let db = TestDb::new().await;
    let pool = &db.app;
    let who = person(pool).await;
    let business = Uuid::new_v4();
    let call = call_for(pool, business).await;
    let err =
        sqlx::query("INSERT INTO ss_calls (business_id, reason) VALUES ($1, 'preview_unpaid')")
            .bind(business)
            .execute(pool)
            .await
            .expect_err("a second open call");
    assert_eq!(
        constraint_of(&err).as_deref(),
        Some("ss_calls_one_open_per_business"),
        "{err}"
    );

    // A call nobody has taken has no person; a closed call has a close time.
    let err = sqlx::query(
        "INSERT INTO ss_calls (business_id, reason, entrepreneur_id) VALUES ($1, 'offer_ignored', $2)",
    )
    .bind(Uuid::new_v4())
    .bind(who)
    .execute(pool)
    .await
    .expect_err("an unassigned call with a person");
    assert_eq!(
        constraint_of(&err).as_deref(),
        Some("ss_calls_unassigned_has_no_person")
    );
    let err = sqlx::query("UPDATE ss_calls SET state = 'done' WHERE id = $1")
        .bind(call)
        .execute(pool)
        .await
        .expect_err("done without a close time");
    assert_eq!(
        constraint_of(&err).as_deref(),
        Some("ss_calls_closed_matches_state")
    );
    sqlx::query("UPDATE ss_calls SET state = 'done', closed_at = now() WHERE id = $1")
        .bind(call)
        .execute(pool)
        .await
        .expect("close the call");
    // Once closed, the business can have a new open call.
    call_for(pool, business).await;

    attempt(pool, call, business, who, 1).await;
    let err = sqlx::query(
        "INSERT INTO ss_call_attempts (call_id, business_id, entrepreneur_id, try_no, result) \
         VALUES ($1, $2, $3, 1, 'no_answer')",
    )
    .bind(call)
    .bind(business)
    .bind(who)
    .execute(pool)
    .await
    .expect_err("the same try twice");
    assert_eq!(
        constraint_of(&err).as_deref(),
        Some("ss_call_attempts_try_unique")
    );
    attempt(pool, call, business, who, 2).await;
}

/// Guard: one entrepreneur per cell and per start link, the cell shape, and that the app role can
/// make and change but not delete one.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn entrepreneurs_are_unique_by_cell_and_link() {
    let db = TestDb::new().await;
    let pool = &db.app;
    let id = person(pool).await;
    let cell: String = sqlx::query_scalar("SELECT cell FROM ss_entrepreneurs WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .expect("read the cell");
    let err = sqlx::query("INSERT INTO ss_entrepreneurs (name, cell) VALUES ('Again', $1)")
        .bind(&cell)
        .execute(pool)
        .await
        .expect_err("the same cell twice");
    assert_eq!(sqlstate_of(&err).as_deref(), Some("23505"));
    for bad in [
        "0821234567",
        "+0821234567",
        "+27 82 123 4567",
        "+2782",
        "082",
    ] {
        let err = sqlx::query("INSERT INTO ss_entrepreneurs (name, cell) VALUES ('Bad', $1)")
            .bind(bad)
            .execute(pool)
            .await
            .expect_err("a cell that is not E.164");
        assert_eq!(sqlstate_of(&err).as_deref(), Some("23514"), "{bad}: {err}");
    }
    sqlx::query("UPDATE ss_entrepreneurs SET link_slug = 'nandi-p' WHERE id = $1")
        .bind(id)
        .execute(pool)
        .await
        .expect("set a slug");
    let other = person(pool).await;
    let err = sqlx::query("UPDATE ss_entrepreneurs SET link_slug = 'nandi-p' WHERE id = $1")
        .bind(other)
        .execute(pool)
        .await
        .expect_err("the same slug twice");
    assert_eq!(sqlstate_of(&err).as_deref(), Some("23505"));
    let err = exec(
        pool,
        &format!("DELETE FROM ss_entrepreneurs WHERE id = '{id}'"),
    )
    .await
    .expect_err("the app role cannot delete a person");
    assert!(text_of(&err).contains("permission denied"));
}

// ---- cover evidence -------------------------------------------------------------------------

/// Guard: `cover_evidence::note` finds whom the cover is for from the open cover assignment, notes
/// a day once however much evidence there is (also when two requests race), writes nothing when
/// the person is not covering that business that day, and accepts a new day after a reversal.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn cover_evidence_notes_a_day_once() {
    use buzz_db::ss_entrepreneurs::cover_evidence::{note, note_for, CoverKind};

    let db = TestDb::new().await;
    let pool = &db.app;
    let (away, cover, stranger) = (person(pool).await, person(pool).await, person(pool).await);
    let business = Uuid::new_v4();
    let evidence = Uuid::new_v4();

    // Not covering anyone yet: nothing is written.
    let mut conn = pool.acquire().await.expect("acquire");
    assert_eq!(
        note(
            &mut conn,
            day(2026, 12, 9),
            business,
            cover,
            CoverKind::Call,
            evidence
        )
        .await
        .expect("note"),
        None
    );
    drop(conn);

    // The cover starts on 8 December (Johannesburg) and ends on 11 December at noon.
    sqlx::query(
        "INSERT INTO ss_support_assignments \
             (business_id, entrepreneur_id, kind, covers_for, from_at, to_at) \
         VALUES ($1, $2, 'cover', $3, '2026-12-07T22:00:00Z', '2026-12-11T10:00:00Z')",
    )
    .bind(business)
    .bind(cover)
    .bind(away)
    .execute(pool)
    .await
    .expect("cover assignment");

    let mut conn = pool.acquire().await.expect("acquire");
    // Inside the cover: noted, for the person being covered.
    let id = note(
        &mut conn,
        day(2026, 12, 9),
        business,
        cover,
        CoverKind::Call,
        evidence,
    )
    .await
    .expect("note")
    .expect("a new cover day");
    let row: rows::CoverDayRow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {} FROM ss_cover_days WHERE id = $1",
        rows::COVER_DAY_COLUMNS
    )))
    .bind(id)
    .fetch_one(&mut *conn)
    .await
    .expect("read it");
    assert_eq!(row.covers_for_entrepreneur_id, away);
    assert_eq!(row.cover_entrepreneur_id, cover);
    assert_eq!(row.kind, "call");
    assert_eq!(row.day, day(2026, 12, 9));
    // The same day again, with other evidence: still one.
    assert_eq!(
        note(
            &mut conn,
            day(2026, 12, 9),
            business,
            cover,
            CoverKind::Question,
            Uuid::new_v4()
        )
        .await
        .expect("note"),
        None
    );
    // The day the cover starts (8 December Johannesburg) and the day it ends count; 7 and 12 do not.
    for (d, counts) in [(7, false), (8, true), (11, true), (12, false)] {
        let noted = note(
            &mut conn,
            day(2026, 12, d),
            business,
            cover,
            CoverKind::Change,
            Uuid::new_v4(),
        )
        .await
        .expect("note");
        assert_eq!(noted.is_some(), counts, "12/{d}");
    }
    // Someone who is not the cover for this business is not noted.
    assert_eq!(
        note(
            &mut conn,
            day(2026, 12, 9),
            business,
            stranger,
            CoverKind::Call,
            evidence
        )
        .await
        .expect("note"),
        None
    );
    drop(conn);

    // Two requests at the same moment for a fresh day: one row.
    let racing_day = day(2026, 12, 10);
    let mut tasks = Vec::new();
    for _ in 0..6 {
        let pool = db.app.clone();
        tasks.push(tokio::spawn(async move {
            let mut conn = pool.acquire().await.expect("acquire");
            note_for(
                &mut conn,
                racing_day,
                business,
                cover,
                away,
                CoverKind::Call,
                Uuid::new_v4(),
            )
            .await
        }));
    }
    let mut created = 0;
    for task in tasks {
        if task
            .await
            .expect("the task ran")
            .expect("no error, however many race")
            .is_some()
        {
            created += 1;
        }
    }
    assert_eq!(created, 1);

    // A reversing row takes the day back, and the day can be noted again.
    let live: Uuid = sqlx::query_scalar(
        "SELECT id FROM ss_cover_days WHERE day = $1 AND business_id = $2 AND reverses_id IS NULL",
    )
    .bind(racing_day)
    .bind(business)
    .fetch_one(pool)
    .await
    .expect("the live row");
    sqlx::query(
        "INSERT INTO ss_cover_days \
             (day, business_id, cover_entrepreneur_id, covers_for_entrepreneur_id, kind, evidence_ref, reverses_id) \
         VALUES ($1, $2, $3, $4, 'call', $5, $6)",
    )
    .bind(racing_day)
    .bind(business)
    .bind(cover)
    .bind(away)
    .bind(Uuid::new_v4())
    .bind(live)
    .execute(pool)
    .await
    .expect("reverse it");
    let mut conn = pool.acquire().await.expect("acquire");
    assert!(
        note(
            &mut conn,
            racing_day,
            business,
            cover,
            CoverKind::Call,
            Uuid::new_v4()
        )
        .await
        .expect("note")
        .is_some(),
        "a day can be noted again after its row was reversed"
    );
    // A reversal must match the row it undoes, and nobody covers themselves.
    let err = sqlx::query(
        "INSERT INTO ss_cover_days \
             (day, business_id, cover_entrepreneur_id, covers_for_entrepreneur_id, kind, evidence_ref, reverses_id) \
         VALUES ($1, $2, $3, $4, 'call', $5, $6)",
    )
    .bind(day(2026, 12, 20))
    .bind(business)
    .bind(cover)
    .bind(away)
    .bind(Uuid::new_v4())
    .bind(live)
    .execute(pool)
    .await
    .expect_err("a reversal for another day");
    assert_eq!(
        constraint_of(&err).as_deref(),
        Some("ss_cover_days_reversal_matches_row"),
        "{err}"
    );
    let err = cover_day_row(pool, day(2026, 12, 21), business, away, away)
        .await
        .expect_err("covering yourself");
    assert_eq!(
        constraint_of(&err).as_deref(),
        Some("ss_cover_days_nobody_covers_themselves")
    );
}

// ---- rows.rs --------------------------------------------------------------------------------

/// Guard: `rows.rs`. Each struct and column list matches its table, column for column: the list is
/// exactly the table's columns (a migration that adds one without a change in `rows.rs` fails
/// here) and one real row decodes through the struct.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn row_structs_match_their_tables() {
    let db = TestDb::new().await;
    let pool = &db.owner;
    let a = person(pool).await;
    let b = person(pool).await;
    let business = Uuid::new_v4();
    let call = call_for(pool, business).await;
    let attempt_id = attempt(pool, call, business, a, 1).await;
    credit(pool, business, "got_yes", Some(a))
        .await
        .expect("credit");
    sqlx::query("INSERT INTO ss_business_entrepreneur (business_id, entrepreneur_id, via) VALUES ($1, $2, 'link')")
        .bind(business)
        .bind(a)
        .execute(pool)
        .await
        .expect("ownership");
    sqlx::query("INSERT INTO ss_support_assignments (business_id, entrepreneur_id, kind) VALUES ($1, $2, 'primary')")
        .bind(business)
        .bind(a)
        .execute(pool)
        .await
        .expect("support");
    sqlx::query("INSERT INTO ss_absence_events (entrepreneur_id, kind, at, until) VALUES ($1, 'break_start', '2026-12-08', '2026-12-22')")
        .bind(a)
        .execute(pool)
        .await
        .expect("absence");
    cover_day_row(pool, day(2026, 12, 9), business, b, a)
        .await
        .expect("cover day");
    let run = draft_run(pool, day(2026, 12, 1)).await;
    line(pool, run, a, 100).await.expect("line");
    let _ = attempt_id;

    macro_rules! check {
        ($table:literal, $columns:expr, $row:ty) => {{
            let mut listed: Vec<String> =
                $columns.split(',').map(|c| c.trim().to_owned()).collect();
            listed.sort();
            let mut actual: Vec<String> = sqlx::query_scalar(
                "SELECT column_name::text FROM information_schema.columns \
                 WHERE table_schema = 'public' AND table_name = $1",
            )
            .bind($table)
            .fetch_all(pool)
            .await
            .expect("read the columns");
            actual.sort();
            assert_eq!(
                listed, actual,
                "the column list for {} is not the table's columns",
                $table
            );
            let row: $row = sqlx::query_as(sqlx::AssertSqlSafe(format!(
                "SELECT {} FROM {} LIMIT 1",
                $columns, $table
            )))
            .fetch_one(pool)
            .await
            .unwrap_or_else(|e| panic!("{} does not decode: {e}", $table));
            let _ = row;
        }};
    }
    check!(
        "ss_entrepreneurs",
        rows::ENTREPRENEUR_COLUMNS,
        rows::EntrepreneurRow
    );
    check!("ss_calls", rows::CALL_COLUMNS, rows::CallRow);
    check!(
        "ss_call_attempts",
        rows::CALL_ATTEMPT_COLUMNS,
        rows::CallAttemptRow
    );
    check!(
        "ss_business_entrepreneur",
        rows::BUSINESS_ENTREPRENEUR_COLUMNS,
        rows::BusinessEntrepreneurRow
    );
    check!(
        "ss_step_credits",
        rows::STEP_CREDIT_COLUMNS,
        rows::StepCreditRow
    );
    check!(
        "ss_support_assignments",
        rows::SUPPORT_ASSIGNMENT_COLUMNS,
        rows::SupportAssignmentRow
    );
    check!(
        "ss_absence_events",
        rows::ABSENCE_EVENT_COLUMNS,
        rows::AbsenceEventRow
    );
    check!("ss_cover_days", rows::COVER_DAY_COLUMNS, rows::CoverDayRow);
    check!(
        "ss_payout_runs",
        rows::PAYOUT_RUN_COLUMNS,
        rows::PayoutRunRow
    );
    check!(
        "ss_payout_lines",
        rows::PAYOUT_LINE_COLUMNS,
        rows::PayoutLineRow
    );
}

// ---- settings -------------------------------------------------------------------------------

/// Guard: the settings registry of this phase and the lookup in `ss::settings`. Reads of keys
/// nobody has changed return the default at version 1.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn defaults() {
    let db = TestDb::new().await;
    for (key, expected) in [
        ("entrepreneurs.max_active", json!(6)),
        ("commission.step_bps.got_payment", json!(1000)),
        ("support.pay_cents", json!(20_000)),
        ("calls.chat_days", json!(7)),
        ("payouts.day", json!(0)),
    ] {
        let (version, value) = settings::get_versioned(&db.app, key).await.expect(key);
        assert_eq!((version, &value), (1, &expected), "{key}");
    }
    // Every key of the phase reads back as its own default, and Phase 1's keys are untouched.
    for def in defs() {
        let value = settings::get(&db.app, def.key).await.expect(def.key);
        assert_eq!(value, def.default, "{}", def.key);
    }
    assert_eq!(
        settings::get(&db.app, "computers.takeover_minutes")
            .await
            .expect("phase 1 key"),
        json!(10)
    );
    assert!(settings::get(&db.app, "entrepreneurs.nope").await.is_err());
    // Changing one through the shared path validates against this phase's ranges and words.
    let who = Actor::Person(db.owner_admin);
    assert!(
        settings::set_in_tx(&db.app, "entrepreneurs.max_active", json!(0), who.clone())
            .await
            .is_err()
    );
    assert!(settings::set_in_tx(
        &db.app,
        "apply.who_can_apply",
        json!("everyone"),
        who.clone()
    )
    .await
    .is_err());
    assert_eq!(
        settings::set_in_tx(&db.app, "apply.who_can_apply", json!("invited"), who)
            .await
            .expect("a valid word"),
        2
    );
}

// ---- the batch route ------------------------------------------------------------------------

/// The phase's routes over a throwaway database, signed in through the real device lookup, with
/// the activity route beside them.
struct BatchApp {
    app: TestApp,
    router: Router,
    fakes: Fakes,
}

impl BatchApp {
    async fn new() -> Self {
        let app = TestApp::new().await;
        let (ports, fakes) = Ports::fakes();
        let state = EntrepreneurState::new(app.db.app.clone(), ports, Arc::new(SystemClock));
        let router = Router::new()
            .merge(super::router(state))
            .merge(activity::router(app.db.app.clone()))
            .merge(settings::router(app.db.app.clone()))
            .layer(middleware::from_fn_with_state(app.db.app.clone(), sign_in));
        Self { app, router, fakes }
    }

    async fn send(
        &self,
        method: Method,
        uri: &str,
        who: Option<&TestAdmin>,
        body: Option<String>,
    ) -> (u16, Value) {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(admin) = who {
            request = request.header("x-test-device", &admin.device);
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
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn batch(&self, who: Option<&TestAdmin>, body: Value) -> (u16, Value) {
        self.send(
            Method::POST,
            "/api/ss/entrepreneurs/settings/batch",
            who,
            Some(body.to_string()),
        )
        .await
    }

    async fn version_of(&self, key: &str) -> (i32, Value) {
        settings::get_versioned(&self.app.db.app, key)
            .await
            .expect(key)
    }

    async fn setting_lines(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'setting.changed'")
            .fetch_one(&self.app.db.owner)
            .await
            .expect("count")
    }
}

/// Stand-in for the Task 9 sign-in layer, as `TestApp` has one: the device key in the header goes
/// through the real lookup.
async fn sign_in(State(pool): State<PgPool>, mut request: Request, next: Next) -> Response {
    let device = request
        .headers()
        .get("x-test-device")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    if let Some(device) = device {
        if let Ok(Some(admin)) = crate::ss::permission::load_current_admin(&pool, &device).await {
            request.extensions_mut().insert(admin);
        }
    }
    next.run(request).await
}

/// Guard: the one transaction in `settings_batch::post_batch` and the checks before it. One value
/// out of range refuses all three; nothing is saved and no line is written. All valid saves three
/// versions with three `setting.changed` lines. A key of another phase is `key_not_allowed`, and
/// a role without `ChangePricesCommission` gets 403.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn batch_is_atomic() {
    let t = BatchApp::new().await;
    let ada = t.app.owner_admin.clone();

    let lines_before = t.setting_lines().await;
    let (status, body) = t
        .batch(
            Some(&ada),
            json!({"changes": [
                {"key": "entrepreneurs.max_active", "value": 8},
                {"key": "commission.step_bps.got_yes", "value": 1500},
                {"key": "calls.chat_days", "value": 0},
            ]}),
        )
        .await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["error"], "out_of_range");
    assert_eq!(body["key"], "calls.chat_days");
    for (key, default) in [
        ("entrepreneurs.max_active", json!(6)),
        ("commission.step_bps.got_yes", json!(1000)),
        ("calls.chat_days", json!(7)),
    ] {
        assert_eq!(t.version_of(key).await, (1, default), "{key} was saved");
    }
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_settings WHERE key LIKE 'entrepreneurs.%' OR key LIKE 'commission.%' OR key LIKE 'calls.%'")
        .fetch_one(&t.app.db.owner)
        .await
        .expect("count");
    assert_eq!(stored, 0, "a refused batch stored a row");
    assert_eq!(
        t.setting_lines().await,
        lines_before,
        "a refused batch wrote a line"
    );

    // All valid: three new versions and three lines.
    let (status, body) = t
        .batch(
            Some(&ada),
            json!({"changes": [
                {"key": "entrepreneurs.max_active", "value": 8},
                {"key": "commission.step_bps.got_yes", "value": 1500},
                {"key": "calls.chat_days", "value": 10},
            ]}),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let changes = body["changes"].as_array().expect("changes");
    assert_eq!(changes.len(), 3);
    assert_eq!(changes[0]["key"], "entrepreneurs.max_active");
    for change in changes {
        assert_eq!(change["version"], 2, "{change}");
    }
    assert_eq!(
        t.version_of("entrepreneurs.max_active").await,
        (2, json!(8))
    );
    assert_eq!(
        t.version_of("commission.step_bps.got_yes").await,
        (2, json!(1500))
    );
    assert_eq!(t.version_of("calls.chat_days").await, (2, json!(10)));
    assert_eq!(t.setting_lines().await, lines_before + 3);
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, "setting.changed");
    assert_eq!(line.actor_kind, "person");
    assert_eq!(line.actor_id.as_deref(), Some(ada.id.to_string().as_str()));
    let who = Some(ada.id.to_string());
    let changed_by: Vec<Option<uuid::Uuid>> = sqlx::query_scalar(
        "SELECT changed_by FROM ss_settings WHERE version = 2 AND key IN \
         ('entrepreneurs.max_active', 'commission.step_bps.got_yes', 'calls.chat_days')",
    )
    .fetch_all(&t.app.db.owner)
    .await
    .expect("read the rows");
    assert_eq!(changed_by.len(), 3);
    assert!(changed_by.iter().all(|c| c.map(|id| id.to_string()) == who));

    // Phase 6's key, a Phase 3 key and a made-up key under an allowed prefix are all refused.
    for key in [
        "people.stand_in_after_minutes",
        "billing.month_days",
        "support.answer_within_hours",
        "calls.nothing_like_it",
        "computers.takeover_minutes",
    ] {
        let (status, body) = t
            .batch(
                Some(&ada),
                json!({"changes": [
                    {"key": "calls.max_tries", "value": 4},
                    {"key": key, "value": 5},
                ]}),
            )
            .await;
        assert_eq!(status, 422, "{key}: {body}");
        assert_eq!(body["error"], "key_not_allowed", "{key}");
        assert_eq!(body["key"], key);
    }
    assert_eq!(
        t.version_of("calls.max_tries").await.0,
        1,
        "the valid key beside it was saved"
    );

    // Run the day may not change prices or commission.
    let thabo = t.app.admin(Role::RunTheDay).await;
    let (status, body) = t
        .batch(
            Some(&thabo),
            json!({"changes": [{"key": "calls.max_tries", "value": 4}]}),
        )
        .await;
    assert_eq!(
        (status, &body["error"]),
        (403, &json!("not_allowed")),
        "{body}"
    );
    assert_eq!(t.version_of("calls.max_tries").await.0, 1);
    // See money neither, and nobody signed in gets 401, before the body is looked at.
    let sam = t.app.admin(Role::SeeMoney).await;
    let (status, _) = t.batch(Some(&sam), json!({"changes": []})).await;
    assert_eq!(status, 403);
    let (status, body) = t.batch(None, json!({"changes": []})).await;
    assert_eq!((status, &body["error"]), (401, &json!("not_signed_in")));
    let _ = &t.fakes;
}

/// Guard: `permission_for` in `ss::settings` returns no permission for a Phase 5 key (it goes by key, not
/// area: `support` also holds a Phase 3 key), so the
/// single-key `PUT /api/ss/settings/{key}` is closed to every Phase 5 key (the batch route is the
/// only way to change them), even for an Everything admin, while `GET` still reads them. A Phase 1
/// key is the control: the same admin can change it through the same route.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_single_key_put_is_closed_to_phase_five_keys() {
    let t = BatchApp::new().await;
    let ada = t.app.owner_admin.clone();
    let lines = t.setting_lines().await;
    for def in defs() {
        let uri = format!("/api/ss/settings/{}", def.key);
        let (status, body) = t
            .send(
                Method::PUT,
                &uri,
                Some(&ada),
                Some(json!({"value": def.default}).to_string()),
            )
            .await;
        // The 403 body is the one every admin route answers a refused role with (`ApiError::not_allowed`).
        assert_eq!(
            (status, &body["error"]),
            (403, &json!("not_allowed")),
            "{}",
            def.key
        );
        // Reading still works, at the default and version 1.
        let (status, body) = t.send(Method::GET, &uri, Some(&ada), None).await;
        assert_eq!(status, 200, "{}: {body}", def.key);
        assert_eq!(body["version"], 1, "{}", def.key);
        assert_eq!(body["value"], def.default, "{}", def.key);
    }
    assert_eq!(t.setting_lines().await, lines, "a refused PUT wrote a line");
    let keys: Vec<String> = defs().iter().map(|d| d.key.to_owned()).collect();
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_settings WHERE key = ANY($1)")
        .bind(&keys)
        .fetch_one(&t.app.db.owner)
        .await
        .expect("count");
    assert_eq!(stored, 0, "a refused PUT stored a row");
    // Control: the Phase 1 key can be changed by the same admin through the same route.
    let (status, body) = t
        .send(
            Method::PUT,
            "/api/ss/settings/computers.takeover_minutes",
            Some(&ada),
            Some(json!({"value": 12}).to_string()),
        )
        .await;
    assert_eq!(status, 200, "{body}");
}

/// Guard: the checks before the transaction and the transaction itself. A stale version on the
/// second key (in key order) rolls back the first key's change, which was already made.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn batch_rolls_back_a_change_already_made() {
    let t = BatchApp::new().await;
    let ada = t.app.owner_admin.clone();
    // Move payouts.day on first, so a client that loaded version 1 is stale.
    let (status, _) = t
        .batch(
            Some(&ada),
            json!({"changes": [{"key": "payouts.day", "value": 5}]}),
        )
        .await;
    assert_eq!(status, 200);
    let lines = t.setting_lines().await;

    // "calls.max_tries" sorts before "payouts.day": it is changed first, then payouts.day is stale.
    let (status, body) = t
        .batch(
            Some(&ada),
            json!({"changes": [
                {"key": "payouts.day", "value": 6, "expected_version": 1},
                {"key": "calls.max_tries", "value": 4, "expected_version": 1},
            ]}),
        )
        .await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"], "stale_version");
    assert_eq!(body["key"], "payouts.day");
    assert_eq!(body["version"], 2);
    assert_eq!(body["value"], 5);
    assert_eq!(
        t.version_of("calls.max_tries").await.0,
        1,
        "the earlier change was not rolled back"
    );
    assert_eq!(t.version_of("payouts.day").await, (2, json!(5)));
    assert_eq!(
        t.setting_lines().await,
        lines,
        "a rolled back batch left a line"
    );

    // The right versions go through.
    let (status, body) = t
        .batch(
            Some(&ada),
            json!({"changes": [
                {"key": "payouts.day", "value": 6, "expected_version": 2},
                {"key": "calls.max_tries", "value": 4, "expected_version": 1},
            ]}),
        )
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(t.version_of("payouts.day").await, (3, json!(6)));
    assert_eq!(t.version_of("calls.max_tries").await, (2, json!(4)));
}

/// Guard: the checks in `check_all`. Bad words, types, shapes and sizes are refused whole.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn batch_refuses_bad_requests_whole() {
    let t = BatchApp::new().await;
    let ada = t.app.owner_admin.clone();
    let cases: Vec<(Value, u16, &str)> = vec![
        (json!({"changes": []}), 422, "empty_batch"),
        (
            json!({"changes": [
                {"key": "calls.max_tries", "value": 4},
                {"key": "calls.max_tries", "value": 5},
            ]}),
            422,
            "duplicate_key",
        ),
        (
            json!({"changes": [{"key": "apply.who_can_apply", "value": "everyone"}]}),
            422,
            "wrong_type",
        ),
        (
            json!({"changes": [{"key": "calls.max_tries", "value": "4"}]}),
            422,
            "wrong_type",
        ),
        (
            json!({"changes": [{"key": "calls.max_tries", "value": 4.5}]}),
            422,
            "wrong_type",
        ),
        (
            json!({"changes": [{"key": "guide.walk_through", "value": 1}]}),
            422,
            "wrong_type",
        ),
        (
            json!({"changes": [{"key": "support.pay_cents", "value": -1}]}),
            422,
            "out_of_range",
        ),
        (
            json!({"changes": [{"key": "payouts.day", "value": 29}]}),
            422,
            "out_of_range",
        ),
        (
            json!({"changes": [{"key": "payouts.day"}]}),
            400,
            "bad_body",
        ),
        (
            json!({"changes": [{"key": "payouts.day", "value": 3, "extra": true}]}),
            400,
            "bad_body",
        ),
        (json!({"settings": []}), 400, "bad_body"),
        (json!([1, 2]), 400, "bad_body"),
    ];
    for (body, status, code) in cases {
        let (got, answer) = t.batch(Some(&ada), body.clone()).await;
        assert_eq!(
            (got, answer["error"].as_str()),
            (status, Some(code)),
            "{body}: {answer}"
        );
    }
    // Not JSON at all.
    let (got, answer) = t
        .send(
            Method::POST,
            "/api/ss/entrepreneurs/settings/batch",
            Some(&ada),
            Some("not json".to_owned()),
        )
        .await;
    assert_eq!((got, answer["error"].as_str()), (400, Some("bad_body")));
    // Too many changes.
    let many: Vec<Value> = (0..=super::settings_batch::MAX_CHANGES)
        .map(|i| json!({"key": "calls.max_tries", "value": 3 + i % 2}))
        .collect();
    let (got, answer) = t.batch(Some(&ada), json!({"changes": many})).await;
    assert_eq!(
        (got, answer["error"].as_str()),
        (422, Some("too_many_changes"))
    );
    // Too large a body.
    let huge = json!({"changes": [{"key": "payouts.day", "value": "x".repeat(40_000)}]});
    let (got, _) = t.batch(Some(&ada), huge).await;
    assert_eq!(got, 413);
    // Nothing above saved anything.
    assert_eq!(t.setting_lines().await, 0);
    for def in defs() {
        assert_eq!(t.version_of(def.key).await.0, 1, "{}", def.key);
    }
}

/// Guard: keys are applied in key order. Two batches that name the same keys in opposite orders,
/// sent at once, both succeed instead of deadlocking one of them.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn overlapping_batches_do_not_deadlock() {
    let t = Arc::new(BatchApp::new().await);
    let ada = t.app.owner_admin.clone();
    for round in 0..5 {
        let a = {
            let t = Arc::clone(&t);
            let ada = ada.clone();
            tokio::spawn(async move {
                t.batch(
                    Some(&ada),
                    json!({"changes": [
                        {"key": "calls.max_tries", "value": 2 + round % 2},
                        {"key": "calls.chat_days", "value": 3 + round % 2},
                        {"key": "payouts.day", "value": 1 + round % 2},
                    ]}),
                )
                .await
            })
        };
        let b = {
            let t = Arc::clone(&t);
            let ada = ada.clone();
            tokio::spawn(async move {
                t.batch(
                    Some(&ada),
                    json!({"changes": [
                        {"key": "payouts.day", "value": 3 + round % 2},
                        {"key": "calls.chat_days", "value": 5 + round % 2},
                        {"key": "calls.max_tries", "value": 4 + round % 2},
                    ]}),
                )
                .await
            })
        };
        let (a, b) = (a.await.expect("task a"), b.await.expect("task b"));
        assert_eq!((a.0, b.0), (200, 200), "{a:?} {b:?}");
    }
    // Ten batches of three changes, each key at version 1 + 10.
    assert_eq!(t.version_of("payouts.day").await.0, 11);
}

// ---- the activity actor ---------------------------------------------------------------------

/// Guard: `Actor::Entrepreneur`. It is stored as actor kind `person` with the entrepreneur's id and
/// no owner, `activity::page` finds it with `who=person:<id>` (and not under another admin or
/// agent), and the HTTP route finds it too.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn actor_entrepreneur_logs_as_person() {
    let t = BatchApp::new().await;
    let db = &t.app.db;
    let nandi = person(&db.app).await;
    let mut tx = db.app.begin().await.expect("begin");
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::Entrepreneur(nandi),
            action: "admin.signed_in",
            target: Target::new("entrepreneur", nandi),
            details: json!({"note": "from the portal"}),
        },
    )
    .await
    .expect("record");
    tx.commit().await.expect("commit");
    // Another line by an admin, so the filter has something to leave out.
    db.record_sample().await;

    let (kind, id, owner): (String, Option<String>, Option<Uuid>) = sqlx::query_as(
        "SELECT actor_kind, actor_id, owner_admin_id FROM audit_log \
         WHERE target_id = $1 AND actor_kind IS NOT NULL",
    )
    .bind(nandi.to_string())
    .fetch_one(&db.owner)
    .await
    .expect("the stored line");
    assert_eq!(kind, "person");
    assert_eq!(id.as_deref(), Some(nandi.to_string().as_str()));
    assert_eq!(owner, None);
    assert_eq!(Actor::Entrepreneur(nandi).admin_id(), None);

    let page = activity::page(
        &db.app,
        Filter {
            who: Some(ActorRef::Person(nandi)),
            ..Filter::default()
        },
        None,
        50,
    )
    .await
    .expect("page");
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].actor.kind, "person");
    assert_eq!(
        page.rows[0].actor.id.as_deref(),
        Some(nandi.to_string().as_str())
    );
    assert_eq!(page.rows[0].target.kind, "entrepreneur");
    // Nobody else's lines come back under her id, and hers do not come back under theirs.
    let others = activity::page(
        &db.app,
        Filter {
            who: Some(ActorRef::Person(db.owner_admin)),
            ..Filter::default()
        },
        None,
        50,
    )
    .await
    .expect("page");
    assert_eq!(others.rows.len(), 1);
    assert_ne!(others.rows[0].id, page.rows[0].id);

    let (status, body) = t
        .send(
            Method::GET,
            &format!("/api/ss/activity?who=person:{nandi}"),
            Some(&t.app.owner_admin.clone()),
            None,
        )
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["rows"].as_array().map(Vec::len), Some(1));
}

// ---- jobs -----------------------------------------------------------------------------------

/// Guard: the advisory lock in `jobs::run_locked`. A job that is running on one machine is
/// skipped, not doubled, on another; once it ends it can run again; a failing job releases its
/// lock; and `register` hands the scheduler every job.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_job_runs_once_at_a_time() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let db = TestDb::new().await;
    let (ports, _) = Ports::fakes();
    let state = EntrepreneurState::new(db.app.clone(), ports, Arc::new(SystemClock));
    let runs = Arc::new(AtomicUsize::new(0));
    let (started_tx, started_rx) = tokio::sync::oneshot::channel::<()>();
    let started_tx = Arc::new(std::sync::Mutex::new(Some(started_tx)));
    let release = Arc::new(tokio::sync::Notify::new());
    let job = {
        let (runs, release, started_tx) = (
            Arc::clone(&runs),
            Arc::clone(&release),
            Arc::clone(&started_tx),
        );
        jobs::Job::new("lock_test", Duration::from_secs(300), move |_state| {
            let (runs, release, started_tx) = (
                Arc::clone(&runs),
                Arc::clone(&release),
                Arc::clone(&started_tx),
            );
            async move {
                runs.fetch_add(1, Ordering::SeqCst);
                if let Some(tx) = started_tx.lock().expect("lock").take() {
                    let _ = tx.send(());
                }
                release.notified().await;
                Ok(())
            }
        })
    };
    let first = {
        let (state, job) = (state.clone(), job.clone());
        tokio::spawn(async move { jobs::run_locked(&state, &job).await })
    };
    started_rx.await.expect("the job started");
    // A second machine tries while the first is inside the job.
    let skipped = jobs::run_locked(&state, &job).await.expect("run");
    assert_eq!(skipped, jobs::RunOutcome::SkippedLocked);
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    release.notify_one();
    let ran = first.await.expect("task").expect("run");
    assert_eq!(ran, jobs::RunOutcome::Ran);
    // Released: it can run again. (The notify permit is stored, so this run finishes at once.)
    release.notify_one();
    assert_eq!(
        jobs::run_locked(&state, &job).await.expect("run"),
        jobs::RunOutcome::Ran
    );
    assert_eq!(runs.load(Ordering::SeqCst), 2);

    // A job that fails, and one that panics, still release their lock.
    for panics in [false, true] {
        let failing = jobs::Job::new(
            "lock_test_failing",
            Duration::from_secs(300),
            move |_state| async move {
                if panics {
                    panic!("a job that panics");
                }
                Err(jobs::JobError::Other("it failed".to_owned()))
            },
        );
        let outcome = jobs::run_locked(&state, &failing).await;
        assert!(outcome.is_err(), "the failure is returned");
    }
    let ok = jobs::Job::new(
        "lock_test_failing",
        Duration::from_secs(300),
        |_state| async { Ok(()) },
    );
    assert_eq!(
        jobs::run_locked(&state, &ok).await.expect("run"),
        jobs::RunOutcome::Ran
    );

    // One registration hands over every job (none yet: every module is a stub).
    struct Collect(Vec<jobs::Job>);
    impl jobs::Scheduler for Collect {
        fn add(&mut self, job: jobs::Job) {
            self.0.push(job);
        }
    }
    let mut all = Collect(Vec::new());
    jobs::register(&mut all);
    assert_eq!(all.0.len(), jobs::all().len());
}
