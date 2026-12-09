//! Postgres-backed proofs for the Phase 4 schema (migrations 1300 to 1309).
//!
//! Each test names the guard it depends on; removing that guard makes the test fail. Every write
//! that is meant to be refused is made through the `ss_app` pool, the role the deployed relay
//! uses, so a refusal proves the role's rights and not the owner's.
//!
//! All Postgres tests are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (module name contains `postgres_tests`), and the Rust lane
//! (`rust-ci`) skips them. Run locally with `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`.
//! The tests with no `#[ignore]` read the migration files only and run everywhere.

use std::path::Path;

use sqlx::Row;
use uuid::Uuid;

use super::test_support::TestDb;

/// Every table the Phase 4 migrations create, in the order they are created.
const P4_TABLES: [&str; 16] = [
    "ss_posts",
    "ss_post_weeks",
    "ss_client_prefs",
    "ss_requests",
    "ss_request_files",
    "ss_addons",
    "ss_client_access",
    "ss_golive",
    "ss_client_roles",
    "ss_charges",
    "ss_dunning",
    "ss_site_serving",
    "ss_subscription_events",
    "ss_cancellations",
    "ss_buyouts",
    "ss_mrr_snapshots",
];

/// The app role may not delete from these.
const NO_DELETE: [&str; 4] = [
    "ss_charges",
    "ss_subscription_events",
    "ss_cancellations",
    "ss_mrr_snapshots",
];

/// The app role may also not update these (append-only: insert and read only).
const APPEND_ONLY: [&str; 2] = ["ss_subscription_events", "ss_mrr_snapshots"];

const VERSIONS: [i64; 8] = [1300, 1301, 1302, 1303, 1304, 1305, 1306, 1309];

fn migration_files() -> Vec<(String, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    let mut files: Vec<(String, String)> = std::fs::read_dir(&dir)
        .expect("read the migrations directory")
        .map(|entry| entry.expect("migration entry").path())
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.to_owned();
            let number: u32 = name.get(..4)?.parse().ok()?;
            (1300..=1399).contains(&number).then(|| {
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

// ---- no database ---------------------------------------------------------------------------

/// Guard: the files named in the brief exist, nothing else lives in the 13xx range, and none of
/// them creates a clock table (the per-business test clock is Phase 2's migration 1106).
#[test]
fn p4_schema_files_are_the_named_ones_and_make_no_clock_table() {
    let files = migration_files();
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "1300_ss_p4_posts.sql",
            "1301_ss_p4_requests.sql",
            "1302_ss_p4_addons.sql",
            "1303_ss_p4_golive.sql",
            "1304_ss_p4_billing.sql",
            "1305_ss_p4_leaving.sql",
            "1306_ss_p4_revenue.sql",
            "1309_ss_p4_grants.sql",
        ]
    );
    for (name, sql) in &files {
        assert!(
            !sql.to_ascii_lowercase().contains("clock"),
            "{name} must not create or mention a clock table"
        );
        assert!(!sql.contains('\u{2014}'), "{name} has an em-dash");
    }
}

/// Guard: `P4_TABLES` is the migrations' own list of tables, not a copy that can drift, and each
/// table is registered as Signal Story global in the file that creates it.
#[test]
fn p4_schema_table_list_matches_the_migrations() {
    let mut created: Vec<String> = Vec::new();
    for (name, sql) in migration_files() {
        for line in sql.lines() {
            if let Some(rest) = line.strip_prefix("CREATE TABLE ") {
                let table = rest.split_whitespace().next().expect("table name");
                assert!(
                    sql.contains(&format!("('{table}',")),
                    "{name}: {table} is not registered in _operator_global_tables"
                );
                created.push(table.to_owned());
            }
        }
    }
    assert_eq!(created, P4_TABLES);
}

// ---- helpers --------------------------------------------------------------------------------

fn code(err: &sqlx::Error) -> String {
    err.as_database_error()
        .and_then(|e| e.code().map(|c| c.to_string()))
        .unwrap_or_else(|| format!("not a database error: {err}"))
}

const UNIQUE_VIOLATION: &str = "23505";
const CHECK_VIOLATION: &str = "23514";
const FOREIGN_KEY_VIOLATION: &str = "23503";
const PERMISSION_DENIED: &str = "42501";

async fn insert_charge(
    t: &TestDb,
    business: Uuid,
    key: &str,
    reference: &str,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_charges (business_id, kind, cycle_end, amount_cents, reference, \
                                 idempotency_key, due_on) \
         VALUES ($1, 'cycle', DATE '2026-12-25', 30000, $2, $3, DATE '2026-12-25') RETURNING id",
    )
    .bind(business)
    .bind(reference)
    .bind(key)
    .fetch_one(&t.app)
    .await
}

async fn insert_dunning(t: &TestDb, business: Uuid) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_dunning (business_id, state, failed_on, amount_cents) \
         VALUES ($1, 'retrying', DATE '2026-11-25', 30000) RETURNING id",
    )
    .bind(business)
    .fetch_one(&t.app)
    .await
}

async fn insert_cancellation(t: &TestDb, business: Uuid) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_cancellations (business_id, option, effective_on) \
         VALUES ($1, 'cancel', DATE '2026-12-25') RETURNING id",
    )
    .bind(business)
    .fetch_one(&t.app)
    .await
}

async fn insert_post(t: &TestDb, business: Uuid, slot: i16) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_posts (business_id, week_start, slot, goes_out_at, visible_from, body, \
                               targets, mode) \
         VALUES ($1, DATE '2026-12-14', $2, now(), now(), 'Hello', ARRAY['facebook'], 'we_post') \
         RETURNING id",
    )
    .bind(business)
    .bind(slot)
    .fetch_one(&t.app)
    .await
}

async fn insert_addon(t: &TestDb, business: Uuid, kind: &str) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_addons (business_id, kind, price_cents, with_party) \
         VALUES ($1, $2, 30000, 'success') RETURNING id",
    )
    .bind(business)
    .bind(kind)
    .fetch_one(&t.app)
    .await
}

// ---- the tests ------------------------------------------------------------------------------

/// Guard: the migrations apply on a fresh database (the test database is built from them) and the
/// migrator can run again with nothing left to do. The eight Phase 4 versions are in the ledger,
/// every Phase 4 table exists, and no table named for a clock was added.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_migrations_apply_clean_and_twice() {
    let t = TestDb::new().await;
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(&t.owner)
        .await
        .unwrap();
    buzz_db::migration::run_migrations(&t.owner)
        .await
        .expect("a second run applies nothing and succeeds");
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM _sqlx_migrations")
        .fetch_one(&t.owner)
        .await
        .unwrap();
    assert_eq!(before, after, "the second run must not apply anything");

    let versions: Vec<i64> = sqlx::query_scalar(
        "SELECT version FROM _sqlx_migrations WHERE version BETWEEN 1300 AND 1399 \
           AND success ORDER BY version",
    )
    .fetch_all(&t.owner)
    .await
    .unwrap();
    assert_eq!(versions, VERSIONS);

    for table in P4_TABLES {
        let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
            .bind(table)
            .fetch_one(&t.owner)
            .await
            .unwrap();
        assert!(exists, "{table} was not created");
    }
}

/// Guard: money is whole cents in bigint. The four columns the brief names, and every column in
/// the Phase 4 tables whose name ends in `_cents`, are bigint (never numeric, real or integer).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_money_columns_are_bigint() {
    let t = TestDb::new().await;
    for (table, column) in [
        ("ss_charges", "amount_cents"),
        ("ss_addons", "price_cents"),
        ("ss_buyouts", "price_cents"),
        ("ss_dunning", "amount_cents"),
    ] {
        let kind: String = sqlx::query_scalar(
            "SELECT data_type FROM information_schema.columns \
             WHERE table_schema = 'public' AND table_name = $1 AND column_name = $2",
        )
        .bind(table)
        .bind(column)
        .fetch_one(&t.owner)
        .await
        .unwrap_or_else(|e| panic!("{table}.{column}: {e}"));
        assert_eq!(kind, "bigint", "{table}.{column}");
    }
    let money: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text, data_type::text \
         FROM information_schema.columns \
         WHERE table_schema = 'public' AND table_name = ANY($1) AND column_name LIKE '%\\_cents'",
    )
    .bind(P4_TABLES.map(String::from).to_vec())
    .fetch_all(&t.owner)
    .await
    .unwrap();
    assert_eq!(money.len(), 11, "the money columns changed: {money:?}");
    for (table, column, kind) in money {
        assert_eq!(kind, "bigint", "{table}.{column}");
    }
}

/// Guard: `ss_charges.idempotency_key` is unique. Two relays running the 25th at once, or a retry
/// of the same attempt, hit a unique violation instead of making a second charge row.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_duplicate_charge_key_is_a_unique_violation() {
    let t = TestDb::new().await;
    let business = Uuid::new_v4();
    let key = "cycle:b1:2026-12-25";
    insert_charge(&t, business, key, "SS-1001")
        .await
        .expect("the first attempt is recorded");

    // Same key, a fresh reference: still refused.
    let err = insert_charge(&t, business, key, "SS-1002")
        .await
        .expect_err("a second row for the same attempt");
    assert_eq!(code(&err), UNIQUE_VIOLATION, "{err}");
    assert!(err.to_string().contains("idempotency_key"), "{err}");

    // Same reference, a fresh key: refused too (a reference names one payment).
    let err = insert_charge(&t, business, "cycle:b1:2027-01-25", "SS-1001")
        .await
        .expect_err("a reference is used once");
    assert_eq!(code(&err), UNIQUE_VIOLATION, "{err}");

    // A different attempt is a different row.
    insert_charge(&t, business, "cycle:b1:2027-01-25", "SS-1003")
        .await
        .expect("the next month is its own attempt");
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_charges")
        .fetch_one(&t.owner)
        .await
        .unwrap();
    assert_eq!(rows, 2);

    // Two inserts racing on the same key: exactly one row.
    let a = insert_charge(&t, business, "cycle:b2:2026-12-25", "SS-2001");
    let b = insert_charge(&t, business, "cycle:b2:2026-12-25", "SS-2002");
    let (a, b) = tokio::join!(a, b);
    assert_eq!(
        [a.is_ok(), b.is_ok()].iter().filter(|ok| **ok).count(),
        1,
        "{a:?} / {b:?}"
    );
}

/// Guard: every payment reference starts SS. PayFast's own number is not one.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_charge_reference_must_start_ss() {
    let t = TestDb::new().await;
    let business = Uuid::new_v4();
    let err = insert_charge(&t, business, "cycle:b1:2026-12-25", "1482-2291-07")
        .await
        .expect_err("a reference that does not start SS");
    assert_eq!(code(&err), CHECK_VIOLATION, "{err}");
    for bad in ["", "SS", "ss-1", "XSS-1", " SS-1"] {
        let err = insert_charge(&t, business, "cycle:b1:2026-12-25", bad)
            .await
            .expect_err(bad);
        assert_eq!(code(&err), CHECK_VIOLATION, "{bad:?}: {err}");
    }
    insert_charge(&t, business, "cycle:b1:2026-12-25", "SS-2026-12-0001")
        .await
        .expect("a reference that starts SS");
}

/// Guard: money columns refuse a negative amount, the kind and status lists are closed, and the
/// lines column holds a list.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_charge_checks() {
    let t = TestDb::new().await;
    let business = Uuid::new_v4();
    for (label, sql) in [
        (
            "negative amount",
            "INSERT INTO ss_charges (business_id, kind, cycle_end, amount_cents, reference, \
             idempotency_key, due_on) VALUES ($1, 'cycle', DATE '2026-12-25', -1, 'SS-1', 'k1', DATE '2026-12-25')",
        ),
        (
            "negative credit",
            "INSERT INTO ss_charges (business_id, kind, cycle_end, amount_cents, credit_used_cents, \
             reference, idempotency_key, due_on) VALUES ($1, 'cycle', DATE '2026-12-25', 100, -5, 'SS-2', 'k2', DATE '2026-12-25')",
        ),
        (
            "unknown kind",
            "INSERT INTO ss_charges (business_id, kind, cycle_end, amount_cents, reference, \
             idempotency_key, due_on) VALUES ($1, 'gift', DATE '2026-12-25', 100, 'SS-3', 'k3', DATE '2026-12-25')",
        ),
        (
            "unknown status",
            "INSERT INTO ss_charges (business_id, kind, cycle_end, amount_cents, reference, \
             idempotency_key, due_on, status) VALUES ($1, 'cycle', DATE '2026-12-25', 100, 'SS-4', 'k4', DATE '2026-12-25', 'maybe')",
        ),
        (
            "lines not a list",
            "INSERT INTO ss_charges (business_id, kind, cycle_end, amount_cents, reference, \
             idempotency_key, due_on, lines) VALUES ($1, 'cycle', DATE '2026-12-25', 100, 'SS-5', 'k5', DATE '2026-12-25', '{}'::jsonb)",
        ),
        (
            "empty idempotency key",
            "INSERT INTO ss_charges (business_id, kind, cycle_end, amount_cents, reference, \
             idempotency_key, due_on) VALUES ($1, 'cycle', DATE '2026-12-25', 100, 'SS-6', '', DATE '2026-12-25')",
        ),
    ] {
        let err = sqlx::query(sql)
            .bind(business)
            .execute(&t.app)
            .await
            .expect_err(label);
        assert_eq!(code(&err), CHECK_VIOLATION, "{label}: {err}");
    }
}

/// Guard: `ss_dunning_one_open_idx`. One open failed payment per business; a resolved row does not
/// block a new failure; another business is unaffected.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_one_open_failed_payment_per_business() {
    let t = TestDb::new().await;
    let business = Uuid::new_v4();
    let first = insert_dunning(&t, business).await.expect("first failure");
    let err = insert_dunning(&t, business)
        .await
        .expect_err("a second open failure for the same business");
    assert_eq!(code(&err), UNIQUE_VIOLATION, "{err}");
    insert_dunning(&t, Uuid::new_v4())
        .await
        .expect("another business has its own");

    sqlx::query("UPDATE ss_dunning SET resolved_at = now() WHERE id = $1")
        .bind(first)
        .execute(&t.app)
        .await
        .expect("the app role can resolve a row");
    insert_dunning(&t, business)
        .await
        .expect("a resolved row does not block a new failure");
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_dunning WHERE business_id = $1")
        .bind(business)
        .fetch_one(&t.owner)
        .await
        .unwrap();
    assert_eq!(rows, 2, "the resolved row is kept as history");
}

/// Guard: `ss_cancellations_one_requested_idx`. One requested cancellation per business; a client
/// who was won back can ask again.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_one_requested_cancellation_per_business() {
    let t = TestDb::new().await;
    let business = Uuid::new_v4();
    let first = insert_cancellation(&t, business).await.expect("first");
    let err = insert_cancellation(&t, business)
        .await
        .expect_err("a second requested cancellation");
    assert_eq!(code(&err), UNIQUE_VIOLATION, "{err}");
    insert_cancellation(&t, Uuid::new_v4())
        .await
        .expect("another business");

    sqlx::query(
        "UPDATE ss_cancellations SET status = 'won_back', won_back_at = now() WHERE id = $1",
    )
    .bind(first)
    .execute(&t.app)
    .await
    .expect("the app role can mark a cancellation won back");
    insert_cancellation(&t, business)
        .await
        .expect("a won back client may ask again");

    let err = sqlx::query(
        "INSERT INTO ss_cancellations (business_id, option, reason, effective_on) \
         VALUES ($1, 'cancel', 'because', DATE '2026-12-25')",
    )
    .bind(Uuid::new_v4())
    .execute(&t.app)
    .await
    .expect_err("a reason outside the fixed list");
    assert_eq!(code(&err), CHECK_VIOLATION, "{err}");
}

/// Guard: `ss_posts_slot_unique`. A second weekly run cannot add a second post to the same slot of
/// the same week for the same business; another slot, week or business is fine.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_unique_post_slot_per_business_week() {
    let t = TestDb::new().await;
    let business = Uuid::new_v4();
    insert_post(&t, business, 1).await.expect("slot 1");
    let err = insert_post(&t, business, 1)
        .await
        .expect_err("the same slot twice");
    assert_eq!(code(&err), UNIQUE_VIOLATION, "{err}");
    insert_post(&t, business, 2).await.expect("slot 2");
    insert_post(&t, Uuid::new_v4(), 1)
        .await
        .expect("another business, same slot");
    sqlx::query(
        "INSERT INTO ss_posts (business_id, week_start, slot, goes_out_at, visible_from, body, \
                               targets, mode) \
         VALUES ($1, DATE '2026-12-21', 1, now(), now(), 'Hello', ARRAY['instagram'], 'we_post')",
    )
    .bind(business)
    .execute(&t.app)
    .await
    .expect("the next week, same slot");
}

/// Guard: post checks. Targets are a non-empty list of facebook or instagram, a picture names its
/// source, and status, mode and answer are closed lists.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_post_checks() {
    let t = TestDb::new().await;
    let business = Uuid::new_v4();
    for (label, targets, image, status) in [
        ("no targets", "ARRAY[]::text[]", "NULL, NULL", "'made'"),
        ("unknown target", "ARRAY['tiktok']", "NULL, NULL", "'made'"),
        (
            "image without a source",
            "ARRAY['facebook']",
            "gen_random_uuid(), NULL",
            "'made'",
        ),
        (
            "unknown status",
            "ARRAY['facebook']",
            "NULL, NULL",
            "'sent'",
        ),
    ] {
        let sql = format!(
            "INSERT INTO ss_posts (business_id, week_start, slot, goes_out_at, visible_from, body, \
                                   targets, mode, image_media_id, image_source, status) \
             VALUES ($1, DATE '2026-12-14', 9, now(), now(), 'x', {targets}, 'we_post', {image}, {status})"
        );
        let err = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(business)
            .execute(&t.app)
            .await
            .expect_err(label);
        assert_eq!(code(&err), CHECK_VIOLATION, "{label}: {err}");
    }
    sqlx::query(
        "INSERT INTO ss_posts (business_id, week_start, slot, goes_out_at, visible_from, body, \
                               targets, mode, image_media_id, image_source) \
         VALUES ($1, DATE '2026-12-14', 9, now(), now(), 'x', ARRAY['facebook', 'instagram'], \
                 'we_post', gen_random_uuid(), 'client_photo')",
    )
    .bind(business)
    .execute(&t.app)
    .await
    .expect("two targets and a client photo");
}

/// Guard: `ss_addons_one_active_idx`. One active add-on per kind per client; a cancelled one does
/// not block buying it again; kinds are the six in the brief and no others.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_one_active_addon_per_kind() {
    let t = TestDb::new().await;
    let business = Uuid::new_v4();
    let first = insert_addon(&t, business, "posting")
        .await
        .expect("posting");
    let err = insert_addon(&t, business, "posting")
        .await
        .expect_err("a second active posting add-on");
    assert_eq!(code(&err), UNIQUE_VIOLATION, "{err}");
    for kind in [
        "google_care",
        "whatsapp_assistant",
        "menu_orders",
        "person_support",
        "ads",
    ] {
        insert_addon(&t, business, kind)
            .await
            .unwrap_or_else(|e| panic!("{kind}: {e}"));
    }
    let err = insert_addon(&t, business, "we_post")
        .await
        .expect_err("the old name is not a kind");
    assert_eq!(code(&err), CHECK_VIOLATION, "{err}");
    insert_addon(&t, Uuid::new_v4(), "posting")
        .await
        .expect("another client");

    sqlx::query(
        "UPDATE ss_addons SET status = 'cancelled', ended_on = DATE '2026-12-31' WHERE id = $1",
    )
    .bind(first)
    .execute(&t.app)
    .await
    .expect("cancel it");
    insert_addon(&t, business, "posting")
        .await
        .expect("a cancelled add-on does not block buying it again");
}

/// Guard: the part-month charge on an add-on is a real charge (the foreign key added in 1304), a
/// buyout belongs to one cancellation and at most one buyout exists per cancellation, and a
/// request file needs its request.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_links_between_phase_four_tables() {
    let t = TestDb::new().await;
    let business = Uuid::new_v4();

    let err = sqlx::query(
        "INSERT INTO ss_addons (business_id, kind, price_cents, with_party, part_month_charge_id) \
         VALUES ($1, 'google_care', 30000, 'success', gen_random_uuid())",
    )
    .bind(business)
    .execute(&t.app)
    .await
    .expect_err("a charge that does not exist");
    assert_eq!(code(&err), FOREIGN_KEY_VIOLATION, "{err}");
    let charge = insert_charge(&t, business, "addon:b1:2026-12-08", "SS-3001")
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO ss_addons (business_id, kind, price_cents, with_party, part_month_charge_id) \
         VALUES ($1, 'google_care', 30000, 'success', $2)",
    )
    .bind(business)
    .bind(charge)
    .execute(&t.app)
    .await
    .expect("a real charge");

    let cancellation = insert_cancellation(&t, business).await.unwrap();
    let buy = |cancellation: Uuid| {
        let pool = t.app.clone();
        async move {
            sqlx::query(
                "INSERT INTO ss_buyouts (business_id, cancellation_id, price_cents) \
                 VALUES ($1, $2, 500000)",
            )
            .bind(business)
            .bind(cancellation)
            .execute(&pool)
            .await
        }
    };
    buy(cancellation).await.expect("a buyout");
    let err = buy(cancellation).await.expect_err("a second buyout");
    assert_eq!(code(&err), UNIQUE_VIOLATION, "{err}");
    let err = buy(Uuid::new_v4())
        .await
        .expect_err("a cancellation that does not exist");
    assert_eq!(code(&err), FOREIGN_KEY_VIOLATION, "{err}");
    let err = sqlx::query(
        "INSERT INTO ss_buyouts (business_id, cancellation_id, price_cents) VALUES ($1, $2, -1)",
    )
    .bind(business)
    .bind(cancellation)
    .execute(&t.app)
    .await
    .expect_err("a negative price");
    assert!(
        [CHECK_VIOLATION, UNIQUE_VIOLATION].contains(&code(&err).as_str()),
        "{err}"
    );

    let err = sqlx::query("INSERT INTO ss_request_files (request_id, media_id) VALUES ($1, $2)")
        .bind(Uuid::new_v4())
        .bind(Uuid::new_v4())
        .execute(&t.app)
        .await
        .expect_err("a file for a request that does not exist");
    assert_eq!(code(&err), FOREIGN_KEY_VIOLATION, "{err}");
}

/// Guard: short enums on the small tables are closed lists, and the defaults are the ones in the
/// plan (wait-for-my-OK off, notices on, English).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_small_table_checks_and_defaults() {
    let t = TestDb::new().await;
    let business = Uuid::new_v4();
    sqlx::query("INSERT INTO ss_client_prefs (business_id) VALUES ($1)")
        .bind(business)
        .execute(&t.app)
        .await
        .unwrap();
    let row = sqlx::query(
        "SELECT approve_first, notice_messages, notice_posts, notice_payments, notice_changes, \
                language FROM ss_client_prefs WHERE business_id = $1",
    )
    .bind(business)
    .fetch_one(&t.app)
    .await
    .unwrap();
    assert!(!row.get::<bool, _>("approve_first"));
    for column in [
        "notice_messages",
        "notice_posts",
        "notice_payments",
        "notice_changes",
    ] {
        assert!(row.get::<bool, _>(column), "{column}");
    }
    assert_eq!(row.get::<String, _>("language"), "en");
    for (label, sql) in [
        (
            "language",
            "UPDATE ss_client_prefs SET language = 'af' WHERE business_id = $1",
        ),
        (
            "access state",
            "INSERT INTO ss_client_access (business_id, facebook) VALUES ($1, 'maybe')",
        ),
        (
            "golive step",
            "INSERT INTO ss_golive (business_id, step) VALUES ($1, 'nearly')",
        ),
        (
            "golive address mode",
            "INSERT INTO ss_golive (business_id, address_mode) VALUES ($1, 'guess')",
        ),
        (
            "client role",
            "INSERT INTO ss_client_roles (account_id, business_id, role) VALUES (gen_random_uuid(), $1, 'admin')",
        ),
        (
            "serving state",
            "INSERT INTO ss_site_serving (website_id, state) VALUES (gen_random_uuid(), 'gone')",
        ),
        (
            "request kind",
            "INSERT INTO ss_requests (business_id, kind, body, came_in_through, with_party) \
             VALUES ($1, 'wish', 'x', 'portal', 'admin')",
        ),
        (
            "dunning state",
            "INSERT INTO ss_dunning (business_id, state, failed_on, amount_cents) \
             VALUES ($1, 'ignored', DATE '2026-11-25', 100)",
        ),
        (
            "dunning negative amount",
            "INSERT INTO ss_dunning (business_id, state, failed_on, amount_cents) \
             VALUES ($1, 'retrying', DATE '2026-11-25', -100)",
        ),
        (
            "event kind",
            "INSERT INTO ss_subscription_events (business_id, kind) VALUES ($1, 'lost')",
        ),
    ] {
        let err = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(business)
            .execute(&t.app)
            .await
            .expect_err(label);
        assert_eq!(code(&err), CHECK_VIOLATION, "{label}: {err}");
    }
    // The access columns start as missing.
    sqlx::query("INSERT INTO ss_client_access (business_id) VALUES ($1)")
        .bind(business)
        .execute(&t.app)
        .await
        .unwrap();
    let missing: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ss_client_access WHERE facebook = 'missing' AND instagram = 'missing' \
           AND google_profile = 'missing' AND website_address = 'missing'",
    )
    .fetch_one(&t.app)
    .await
    .unwrap();
    assert_eq!(missing, 1);
}

/// Guard: migration 1304, 1305, 1306 and 1309. As the real `ss_app` login, DELETE on a charge, a
/// subscription event, a cancellation and an MRR snapshot is refused by Postgres itself, and so
/// is TRUNCATE on every Phase 4 table. The refusal is real: the row is still there.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_app_delete_is_refused_on_the_history_tables() {
    let t = TestDb::new().await;
    let business = Uuid::new_v4();
    insert_charge(&t, business, "cycle:b1:2026-12-25", "SS-1001")
        .await
        .unwrap();
    insert_cancellation(&t, business).await.unwrap();
    sqlx::query("INSERT INTO ss_subscription_events (business_id, kind) VALUES ($1, 'paid')")
        .bind(business)
        .execute(&t.app)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO ss_mrr_snapshots (day, mrr_cents, clients, plan1_clients, plan2_clients, \
             addon_clients, new_cents, addon_cents, upgraded_cents, cancelled_cents, joined, left_count) \
         VALUES (DATE '2026-12-09', 2530000, 84, 60, 24, 12, 0, 0, 0, 0, 0, 0)",
    )
    .execute(&t.app)
    .await
    .unwrap();

    for table in NO_DELETE {
        let err = sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
            .execute(&t.app)
            .await
            .expect_err(&format!("DELETE FROM {table}"));
        assert_eq!(code(&err), PERMISSION_DENIED, "{table}: {err}");
        let rows: i64 =
            sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
                .fetch_one(&t.owner)
                .await
                .unwrap();
        assert_eq!(rows, 1, "{table} lost its row");
    }
    for table in P4_TABLES {
        let err = sqlx::query(sqlx::AssertSqlSafe(format!("TRUNCATE {table}")))
            .execute(&t.app)
            .await
            .expect_err(&format!("TRUNCATE {table}"));
        assert_eq!(code(&err), PERMISSION_DENIED, "{table}: {err}");
    }
}

/// Guard: the two append-only tables lose UPDATE as well; charges and cancellations keep it (a
/// charge is settled, a cancellation is won back), so their only refusal is DELETE.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_events_and_snapshots_are_append_only_but_charges_and_cancellations_update() {
    let t = TestDb::new().await;
    let business = Uuid::new_v4();
    let charge = insert_charge(&t, business, "cycle:b1:2026-12-25", "SS-1001")
        .await
        .unwrap();
    let cancellation = insert_cancellation(&t, business).await.unwrap();
    sqlx::query("INSERT INTO ss_subscription_events (business_id, kind) VALUES ($1, 'paid')")
        .bind(business)
        .execute(&t.app)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO ss_mrr_snapshots (day, mrr_cents, clients, plan1_clients, plan2_clients, \
             addon_clients, new_cents, addon_cents, upgraded_cents, cancelled_cents, joined, left_count) \
         VALUES (DATE '2026-12-09', 2530000, 84, 60, 24, 12, 0, 0, 0, 0, 0, 0)",
    )
    .execute(&t.app)
    .await
    .unwrap();

    for (table, column) in [
        ("ss_subscription_events", "amount_cents"),
        ("ss_mrr_snapshots", "mrr_cents"),
    ] {
        let err = sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE {table} SET {column} = 1"
        )))
        .execute(&t.app)
        .await
        .expect_err(&format!("UPDATE {table}"));
        assert_eq!(code(&err), PERMISSION_DENIED, "{table}: {err}");
    }
    // A second snapshot for the same day is the primary key's refusal, not an overwrite.
    let err = sqlx::query(
        "INSERT INTO ss_mrr_snapshots (day, mrr_cents, clients, plan1_clients, plan2_clients, \
             addon_clients, new_cents, addon_cents, upgraded_cents, cancelled_cents, joined, left_count) \
         VALUES (DATE '2026-12-09', 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0)",
    )
    .execute(&t.app)
    .await
    .expect_err("one snapshot per day");
    assert_eq!(code(&err), UNIQUE_VIOLATION, "{err}");

    sqlx::query("UPDATE ss_charges SET status = 'paid', attempted_at = now() WHERE id = $1")
        .bind(charge)
        .execute(&t.app)
        .await
        .expect("a charge can be settled");
    sqlx::query("UPDATE ss_cancellations SET status = 'won_back' WHERE id = $1")
        .bind(cancellation)
        .execute(&t.app)
        .await
        .expect("a cancellation can be won back");
    let paid: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_charges WHERE status = 'paid'")
        .fetch_one(&t.owner)
        .await
        .unwrap();
    assert_eq!(paid, 1);
}

/// Guard: migration 1309 as a whole, read from the catalog. For every Phase 4 table the app role
/// can SELECT and INSERT; UPDATE except on the append-only pair; DELETE except on the four named;
/// never TRUNCATE. The events table's identity sequence can be used but not set.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_app_privileges_are_exactly_the_planned_set() {
    let t = TestDb::new().await;
    for table in P4_TABLES {
        for (privilege, expected) in [
            ("SELECT", true),
            ("INSERT", true),
            ("UPDATE", !APPEND_ONLY.contains(&table)),
            ("DELETE", !NO_DELETE.contains(&table)),
            ("TRUNCATE", false),
            ("REFERENCES", false),
            ("TRIGGER", false),
        ] {
            let has: bool = sqlx::query_scalar("SELECT has_table_privilege('ss_app', $1, $2)")
                .bind(table)
                .bind(privilege)
                .fetch_one(&t.owner)
                .await
                .unwrap();
            assert_eq!(has, expected, "ss_app {privilege} on {table}");
        }
    }
    for (privilege, expected) in [("USAGE", true), ("SELECT", true), ("UPDATE", false)] {
        let has: bool = sqlx::query_scalar(
            "SELECT has_sequence_privilege('ss_app', 'ss_subscription_events_id_seq', $1)",
        )
        .bind(privilege)
        .fetch_one(&t.owner)
        .await
        .unwrap();
        assert_eq!(has, expected, "ss_app {privilege} on the events sequence");
    }
    // Behaviour, not only the catalog: the app can draw the next event id.
    sqlx::query("INSERT INTO ss_subscription_events (business_id, kind) VALUES (gen_random_uuid(), 'bought')")
        .execute(&t.app)
        .await
        .expect("the app can append an event");
}

/// Guard: the hot-path indexes the cost shapes in later tasks rely on exist, and the planner uses
/// them for the three bulk reads on a seeded table (the 25th run's key probe, today's posting
/// queue, the ladder tick). Only the plan shape is asserted here, not a time: the measured times
/// at 10x size are in the task report.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p4_schema_hot_path_indexes_exist_and_are_used() {
    let t = TestDb::new().await;
    for index in [
        "ss_posts_goes_out_open_idx",
        "ss_posts_week_idx",
        "ss_post_weeks_open_idx",
        "ss_requests_status_idx",
        "ss_requests_business_idx",
        "ss_addons_one_active_idx",
        "ss_golive_step_idx",
        "ss_charges_idempotency_key_unique",
        "ss_charges_cycle_idx",
        "ss_charges_unsettled_idx",
        "ss_dunning_one_open_idx",
        "ss_dunning_open_idx",
        "ss_cancellations_one_requested_idx",
        "ss_cancellations_due_idx",
    ] {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_indexes WHERE schemaname = 'public' AND indexname = $1)",
        )
        .bind(index)
        .fetch_one(&t.owner)
        .await
        .unwrap();
        assert!(exists, "{index} is missing");
    }

    // Seed enough rows that a sequential scan is clearly worse, then check the plans.
    sqlx::raw_sql(
        "INSERT INTO ss_charges (business_id, kind, cycle_end, amount_cents, reference, \
                                 idempotency_key, due_on, status) \
         SELECT gen_random_uuid(), 'cycle', DATE '2026-11-25', 30000, 'SS-' || g, 'cycle:' || g, \
                DATE '2026-11-25', 'paid' FROM generate_series(1, 20000) g;
         INSERT INTO ss_posts (business_id, week_start, slot, goes_out_at, visible_from, body, \
                               targets, mode, status) \
         SELECT gen_random_uuid(), DATE '2026-12-14', 1, now() + (g || ' minutes')::interval, now(), \
                'x', ARRAY['facebook'], 'we_post', \
                CASE WHEN g % 20 = 0 THEN 'ready' ELSE 'posted' END \
         FROM generate_series(1, 20000) g;
         INSERT INTO ss_dunning (business_id, state, failed_on, amount_cents, next_retry_on, resolved_at) \
         SELECT gen_random_uuid(), 'retrying', DATE '2026-11-25', 30000, DATE '2026-12-10', \
                CASE WHEN g % 50 = 0 THEN NULL ELSE now() END \
         FROM generate_series(1, 20000) g;
         ANALYZE ss_charges, ss_posts, ss_dunning",
    )
    .execute(&t.owner)
    .await
    .expect("seed");

    for (label, sql, wanted) in [
        (
            "25th run probe",
            "SELECT id FROM ss_charges WHERE idempotency_key = 'cycle:777'",
            "ss_charges_idempotency_key_unique",
        ),
        (
            "posting queue",
            "SELECT id FROM ss_posts WHERE status IN ('ready', 'client_ok', 'scheduled') \
             AND goes_out_at >= now() AND goes_out_at < now() + interval '1 day'",
            "ss_posts_goes_out_open_idx",
        ),
        (
            "ladder tick",
            "SELECT id FROM ss_dunning WHERE resolved_at IS NULL AND state = 'retrying' \
             AND next_retry_on <= DATE '2026-12-10'",
            "ss_dunning_open_idx",
        ),
    ] {
        let plan: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!("EXPLAIN {sql}")))
            .fetch_all(&t.app)
            .await
            .unwrap();
        let plan = plan.join("\n");
        assert!(
            plan.contains(wanted),
            "{label} does not use {wanted}:\n{plan}"
        );
    }
}
