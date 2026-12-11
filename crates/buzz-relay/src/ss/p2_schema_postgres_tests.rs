//! Postgres-backed proofs for the Phase 2 schema (migrations 1100 to 1106) and its seed helpers.
//!
//! Each test names the guard it depends on; removing that guard makes the test fail. Every write
//! that is meant to be refused for the relay is made through the `ss_app` pool, the role the
//! deployed relay uses, so a refusal proves the role's rights and not the owner's.
//!
//! All Postgres tests are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (module name contains `postgres_tests`), and the Rust lane
//! (`rust-ci`) skips them. Run locally with `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`.
//! The tests with no `#[ignore]` read the migration files only and run everywhere.
//!
//! The scale test (`p2_schema_explain_at_ten_times_launch`) runs at a tenth of the full size by
//! default, so every run proves the plans use the indexes; set `SS_P2_FULL_SCALE=1` for the full
//! 10x run (500,000 leads, 3,000,000 messages, 2,000,000 stage events, 1,000,000 jobs and 100,000
//! stop list entries) that the task report quotes, and `--no-capture` to print the plans.

use std::path::Path;
use std::str::FromStr;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;
use uuid::Uuid;

use super::test_support::{SeedStats, TestDb};

/// Every table the Phase 2 migrations create, in the order they are created.
const P2_TABLES: [&str; 15] = [
    "ss_campaigns",
    "ss_campaign_runs",
    "ss_businesses",
    "ss_prospect_scores",
    "ss_stage_events",
    "ss_stop_list",
    "ss_notice_consents",
    "ss_agent_jobs",
    "ss_job_steps",
    "ss_daily_lists",
    "ss_daily_list_items",
    "ss_threads",
    "ss_thread_participants",
    "ss_messages",
    "ss_test_clock",
];

/// The tables ss_app may only read and insert into.
const APPEND_ONLY: [&str; 2] = ["ss_stage_events", "ss_job_steps"];

/// The tables ss_app may not delete from: the stop list keeps every entry (an entry is removed by
/// setting removed_at).
const NO_DELETE: [&str; 1] = ["ss_stop_list"];

const FILES: [&str; 7] = [
    "1100_ss_campaigns.sql",
    "1101_ss_businesses.sql",
    "1102_ss_stop_list.sql",
    "1103_ss_job_queue.sql",
    "1104_ss_daily_lists.sql",
    "1105_ss_threads.sql",
    "1106_ss_test_clock.sql",
];

fn migrations_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations")
}

fn migration_files() -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = std::fs::read_dir(migrations_dir())
        .expect("read the migrations directory")
        .map(|entry| entry.expect("migration entry").path())
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.to_owned();
            let number: u32 = name.get(..4)?.parse().ok()?;
            (1100..=1106).contains(&number).then(|| {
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

/// Guard: the seven files this task made (1100 to 1106) exist, and none of them has an em-dash.
/// Later Phase 2 migrations (1107 and up) are other tasks' and are not checked here.
#[test]
fn p2_schema_files_are_the_named_ones() {
    let files = migration_files();
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, FILES);
    for (name, sql) in &files {
        assert!(!sql.contains('\u{2014}'), "{name} has an em-dash");
    }
}

/// Guard: `P2_TABLES` is the migrations' own list of tables, not a copy that can drift, and each
/// table is registered as Signal Story global in the file that creates it.
#[test]
fn p2_schema_table_list_matches_the_migrations() {
    let mut created: Vec<String> = Vec::new();
    for (name, sql) in migration_files() {
        let mut in_registry = false;
        let mut registered: Vec<String> = Vec::new();
        let mut here: Vec<String> = Vec::new();
        for line in sql.lines() {
            if let Some(rest) = line.strip_prefix("CREATE TABLE ") {
                here.push(
                    rest.split_whitespace()
                        .next()
                        .expect("table name")
                        .to_owned(),
                );
            }
            if line.starts_with("INSERT INTO _operator_global_tables") {
                in_registry = true;
                continue;
            }
            if in_registry {
                let trimmed = line.trim();
                if let Some(rest) = trimmed.strip_prefix("('") {
                    registered.push(rest.split('\'').next().expect("registered name").to_owned());
                }
                if trimmed.ends_with(';') {
                    in_registry = false;
                }
            }
        }
        here.sort();
        registered.sort();
        assert_eq!(
            here, registered,
            "{name}: every table it creates is registered, and nothing else"
        );
        created.extend(here);
    }
    let mut listed: Vec<String> = P2_TABLES.iter().map(|t| (*t).to_owned()).collect();
    created.sort();
    listed.sort();
    assert_eq!(created, listed);
}

// ---- helpers -------------------------------------------------------------------------------

/// The error text of a statement that must be refused.
async fn refused(pool: &PgPool, sql: &str) -> String {
    match sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
        .execute(pool)
        .await
    {
        Err(err) => err.to_string(),
        Ok(_) => panic!("accepted but must be refused: {sql}"),
    }
}

/// The constraint name when `result` is a unique violation, else a panic.
fn unique_violation<T: std::fmt::Debug>(result: Result<T, sqlx::Error>) -> String {
    match result {
        Err(sqlx::Error::Database(err)) => {
            assert_eq!(
                err.code().as_deref(),
                Some("23505"),
                "not a unique violation: {err}"
            );
            err.constraint().expect("a named constraint").to_owned()
        }
        other => panic!("expected a unique violation, got {other:?}"),
    }
}

async fn make_business(pool: &PgPool, wa_id: Option<&str>, place: Option<&str>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO ss_businesses (name, wa_id, google_place_id, dedupe_key, source) \
         VALUES ('Test Business', $1, $2, $3, 'manual') RETURNING id",
    )
    .bind(wa_id)
    .bind(place)
    .bind(Uuid::new_v4().to_string())
    .fetch_one(pool)
    .await
    .expect("insert a business")
}

async fn add_to_stop_list(
    pool: &PgPool,
    wa_id: &str,
) -> Result<sqlx::postgres::PgQueryResult, sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_stop_list (wa_id, said, reason_kind, source, added_by_kind) \
         VALUES ($1, 'Stop', 'stop_word', 'inbound', 'owner')",
    )
    .bind(wa_id)
    .execute(pool)
    .await
}

async fn active_opt_outs(pool: &PgPool, wa_id: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM whatsapp_suppressions \
         WHERE identity_kind = 'phone' AND identity_value = $1 AND scope = 'opt_out' \
           AND undone_at IS NULL",
    )
    .bind(wa_id)
    .fetch_one(pool)
    .await
    .expect("count the active opt-outs")
}

// ---- tables and grants ---------------------------------------------------------------------

/// Guard: migrations 1100 to 1106 create every table, registered as global, and ss_app can read
/// and insert into each (the blanket grant of 1002 plus the revokes of the append-only tables).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_all_tables_exist_with_app_grants() {
    let t = TestDb::new().await;
    for table in P2_TABLES {
        let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
            .bind(format!("public.{table}"))
            .fetch_one(&t.owner)
            .await
            .unwrap();
        assert!(exists, "{table} does not exist");
        let registered: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM _operator_global_tables WHERE table_name = $1)",
        )
        .bind(table)
        .fetch_one(&t.owner)
        .await
        .unwrap();
        assert!(registered, "{table} is not registered as a global table");
        for privilege in ["SELECT", "INSERT"] {
            let allowed: bool = sqlx::query_scalar("SELECT has_table_privilege('ss_app', $1, $2)")
                .bind(format!("public.{table}"))
                .bind(privilege)
                .fetch_one(&t.owner)
                .await
                .unwrap();
            assert!(allowed, "ss_app cannot {privilege} on {table}");
        }
        // Behaviour, not only the catalog: the app role really reads it.
        sqlx::query(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
            .fetch_one(&t.app)
            .await
            .unwrap_or_else(|err| panic!("ss_app cannot read {table}: {err}"));
        let truncate: bool =
            sqlx::query_scalar("SELECT has_table_privilege('ss_app', $1, 'TRUNCATE')")
                .bind(format!("public.{table}"))
                .fetch_one(&t.owner)
                .await
                .unwrap();
        assert!(!truncate, "ss_app can truncate {table}");
        let may_change = !APPEND_ONLY.contains(&table);
        let update: bool = sqlx::query_scalar("SELECT has_table_privilege('ss_app', $1, 'UPDATE')")
            .bind(format!("public.{table}"))
            .fetch_one(&t.owner)
            .await
            .unwrap();
        assert_eq!(update, may_change, "{table}: ss_app UPDATE right");
        let delete: bool = sqlx::query_scalar("SELECT has_table_privilege('ss_app', $1, 'DELETE')")
            .bind(format!("public.{table}"))
            .fetch_one(&t.owner)
            .await
            .unwrap();
        assert_eq!(
            delete,
            may_change && !NO_DELETE.contains(&table),
            "{table}: ss_app DELETE right"
        );
    }
    // The app can draw the next event id but cannot move the sequence.
    for (privilege, expected) in [("USAGE", true), ("UPDATE", false)] {
        let allowed: bool = sqlx::query_scalar(
            "SELECT has_sequence_privilege('ss_app', 'public.ss_stage_events_id_seq', $1)",
        )
        .bind(privilege)
        .fetch_one(&t.owner)
        .await
        .unwrap();
        assert_eq!(
            allowed, expected,
            "ss_app {privilege} on ss_stage_events_id_seq"
        );
    }
}

/// Guard: ss_stage_events and ss_job_steps are history. Owner: the row and statement triggers say
/// so. ss_app: the privilege is gone first ("permission denied"). Insert and read still work.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_stage_events_are_append_only() {
    let t = TestDb::new().await;
    let business = make_business(&t.owner, None, None).await;
    sqlx::query(
        "INSERT INTO ss_stage_events (business_id, from_stage, to_stage, actor_kind, evidence_kind) \
         VALUES ($1, NULL, 'not_contacted', 'system', 'system')",
    )
    .bind(business)
    .execute(&t.app)
    .await
    .expect("ss_app can add a stage event");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_stage_events")
        .fetch_one(&t.app)
        .await
        .unwrap();
    assert_eq!(count, 1);

    for statement in [
        "UPDATE ss_stage_events SET to_stage = 'lost'",
        "DELETE FROM ss_stage_events",
        "TRUNCATE ss_stage_events",
    ] {
        let as_owner = refused(&t.owner, statement).await;
        assert!(
            as_owner.contains("stage history is append-only"),
            "{statement} as owner: {as_owner}"
        );
        let as_app = refused(&t.app, statement).await;
        assert!(
            as_app.contains("permission denied"),
            "{statement} as ss_app: {as_app}"
        );
    }
    let still: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_stage_events")
        .fetch_one(&t.owner)
        .await
        .unwrap();
    assert_eq!(still, 1, "nothing was changed");

    // A stage event must be a move.
    let err = refused(
        &t.owner,
        &format!(
            "INSERT INTO ss_stage_events (business_id, from_stage, to_stage, actor_kind, evidence_kind) \
             VALUES ('{business}', 'lost', 'lost', 'system', 'system')"
        ),
    )
    .await;
    assert!(err.contains("ss_stage_events_moves"), "{err}");
}

/// Guard: the job steps are append-only in the same way, with their own message.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_job_steps_are_append_only() {
    let t = TestDb::new().await;
    let job: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_agent_jobs (agent_slug, job_type, origin_kind, origin_ref, dedupe_key) \
         VALUES ('scout', 'scout_find_prospects', 'rule', 'test', 'job-steps-test') RETURNING id",
    )
    .fetch_one(&t.app)
    .await
    .unwrap();
    sqlx::query("INSERT INTO ss_job_steps (job_id, seq, label) VALUES ($1, 1, 'Asked for page 1')")
        .bind(job)
        .execute(&t.app)
        .await
        .expect("ss_app can add a step");
    for statement in [
        "UPDATE ss_job_steps SET label = 'changed'",
        "DELETE FROM ss_job_steps",
        "TRUNCATE ss_job_steps",
    ] {
        let as_owner = refused(&t.owner, statement).await;
        assert!(
            as_owner.contains("job steps are append-only"),
            "{statement} as owner: {as_owner}"
        );
        let as_app = refused(&t.app, statement).await;
        assert!(
            as_app.contains("permission denied"),
            "{statement} as ss_app: {as_app}"
        );
    }
}

// ---- the stop list -------------------------------------------------------------------------

/// Guard: a plain SQL insert into ss_stop_list makes whatsapp_suppressions hold one active opt_out
/// for the number (the sender's final claim reads that table); setting removed_at ends it; two
/// active entries for one number are refused.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_stop_list_write_through() {
    let t = TestDb::new().await;
    let number = "27821234567";
    assert_eq!(active_opt_outs(&t.owner, number).await, 0);

    add_to_stop_list(&t.owner, number)
        .await
        .expect("add the number");
    assert_eq!(
        active_opt_outs(&t.owner, number).await,
        1,
        "one active opt_out"
    );
    let (kind, scope, source): (String, String, String) = sqlx::query_as(
        "SELECT identity_kind, scope, source FROM whatsapp_suppressions WHERE identity_value = $1",
    )
    .bind(number)
    .fetch_one(&t.owner)
    .await
    .unwrap();
    assert_eq!(
        (kind.as_str(), scope.as_str(), source.as_str()),
        ("phone", "opt_out", "inbound")
    );

    // Two active entries for one number: the unique index refuses the second.
    let violated = unique_violation(add_to_stop_list(&t.owner, number).await);
    assert_eq!(violated, "ss_stop_list_active_wa_id_idx");
    assert_eq!(active_opt_outs(&t.owner, number).await, 1);

    // Removing sets undone_at on the Colony row, with who and why.
    let removed_by = Uuid::new_v4();
    sqlx::query(
        "UPDATE ss_stop_list SET removed_at = '2026-12-10T06:00:00Z', removed_by = $1, \
                remove_reason = 'Asked us to start again' WHERE wa_id = $2 AND removed_at IS NULL",
    )
    .bind(removed_by)
    .bind(number)
    .execute(&t.owner)
    .await
    .expect("remove the entry");
    assert_eq!(
        active_opt_outs(&t.owner, number).await,
        0,
        "no active opt_out after removal"
    );
    let (undone_at, undone_by_len, undo_reason): (
        Option<chrono::DateTime<chrono::Utc>>,
        Option<i32>,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT undone_at, octet_length(undone_by), undo_reason FROM whatsapp_suppressions \
             WHERE identity_value = $1",
    )
    .bind(number)
    .fetch_one(&t.owner)
    .await
    .unwrap();
    assert_eq!(
        undone_at.expect("undone_at is set").to_rfc3339(),
        "2026-12-10T06:00:00+00:00"
    );
    assert_eq!(undone_by_len, Some(32));
    assert_eq!(
        undo_reason.as_deref(),
        Some("stop list: removed: Asked us to start again")
    );

    // The number can be added again: a new active entry and a new active opt_out.
    add_to_stop_list(&t.owner, number)
        .await
        .expect("add the number again");
    assert_eq!(active_opt_outs(&t.owner, number).await, 1);
    let history: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_stop_list WHERE wa_id = $1")
        .bind(number)
        .fetch_one(&t.owner)
        .await
        .unwrap();
    assert_eq!(history, 2, "the removed entry is kept as history");
}

/// Guard: the same write-through, made as the relay role (ss_app), the way the API will.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_stop_list_write_through_as_the_app_role() {
    let t = TestDb::new().await;
    let number = "27829990001";
    add_to_stop_list(&t.app, number)
        .await
        .expect("ss_app adds the number");
    assert_eq!(active_opt_outs(&t.app, number).await, 1);
    sqlx::query("UPDATE ss_stop_list SET removed_at = now() WHERE wa_id = $1")
        .bind(number)
        .execute(&t.app)
        .await
        .expect("ss_app removes the entry");
    assert_eq!(active_opt_outs(&t.app, number).await, 0);
    // The relay role cannot delete a row either.
    let err = refused(&t.app, "DELETE FROM ss_stop_list").await;
    assert!(err.contains("permission denied"), "{err}");
}

/// Guard: a number Colony already stopped (an inbound STOP it caught first) does not break the
/// insert and is not doubled; and removing the entry leaves a never_contact row the Colony owner
/// made by hand alone.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_stop_list_meets_colonys_own_rows() {
    let t = TestDb::new().await;
    let community = buzz_core::tenant::SS_COMMUNITY_ID;
    let (stopped, kept) = ("27820000011", "27820000012");
    for (number, scope) in [(stopped, "opt_out"), (kept, "never_contact")] {
        sqlx::query(
            "INSERT INTO whatsapp_suppressions \
                 (community_id, id, identity_kind, identity_value, scope, reason, source) \
             VALUES ($1, gen_random_uuid(), 'phone', $2, $3, 'by hand', 'owner')",
        )
        .bind(community)
        .bind(number)
        .bind(scope)
        .execute(&t.owner)
        .await
        .unwrap();
    }
    add_to_stop_list(&t.owner, stopped)
        .await
        .expect("add a number Colony already stopped");
    assert_eq!(active_opt_outs(&t.owner, stopped).await, 1, "not doubled");

    add_to_stop_list(&t.owner, kept)
        .await
        .expect("add a never_contact number");
    assert_eq!(
        active_opt_outs(&t.owner, kept).await,
        1,
        "an opt_out is added next to it"
    );
    sqlx::query("UPDATE ss_stop_list SET removed_at = now() WHERE wa_id = $1")
        .bind(kept)
        .execute(&t.owner)
        .await
        .unwrap();
    assert_eq!(active_opt_outs(&t.owner, kept).await, 0);
    let never_contact: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM whatsapp_suppressions \
         WHERE identity_value = $1 AND scope = 'never_contact' AND undone_at IS NULL",
    )
    .bind(kept)
    .fetch_one(&t.owner)
    .await
    .unwrap();
    assert_eq!(
        never_contact, 1,
        "the hand-made never_contact entry is left alone"
    );
}

// ---- the stop list mirrors Colony's opt-out state ------------------------------------------

/// A Colony contact row for a number (what any inbound message creates).
async fn colony_contact(pool: &PgPool, wa_id: &str) {
    sqlx::query(
        "INSERT INTO whatsapp_contacts (community_id, wa_id) VALUES ($1, $2) \
         ON CONFLICT DO NOTHING",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(wa_id)
    .execute(pool)
    .await
    .expect("insert the contact");
}

/// What Colony's own inbound STOP leaves behind: the contact opted out AND an active opt_out
/// suppression (`whatsapp_inbound_safety` in buzz-db store/whatsapp.rs). The sender's claim blocks
/// on either of the two.
async fn colony_inbound_stop(pool: &PgPool, wa_id: &str) {
    colony_contact(pool, wa_id).await;
    sqlx::query(
        "UPDATE whatsapp_contacts SET opted_out_at = '2026-12-01T08:00:00Z', \
             opt_out_reason = 'stop' WHERE community_id = $1 AND wa_id = $2",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(wa_id)
    .execute(pool)
    .await
    .expect("opt the contact out");
    sqlx::query(
        "INSERT INTO whatsapp_suppressions \
             (community_id, id, identity_kind, identity_value, scope, reason, source) \
         VALUES ($1, gen_random_uuid(), 'phone', $2, 'opt_out', 'stop', 'inbound')",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(wa_id)
    .execute(pool)
    .await
    .expect("insert the suppression");
}

/// One connected Colony number (the claim wants a live, unpaused connection).
async fn colony_connection(pool: &PgPool) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO whatsapp_connections \
             (community_id, id, phone_number_id, waba_id, kek_id, sealed_token, token_nonce, \
              sealed_app_secret, app_secret_nonce, verify_token_hash, created_by) \
         VALUES ($1, $2, 'pn-1', 'waba-1', 'kek', '\\x00', decode(repeat('00', 12), 'hex'), \
                 '\\x00', decode(repeat('00', 12), 'hex'), decode(repeat('00', 32), 'hex'), \
                 decode(repeat('00', 32), 'hex'))",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(id)
    .execute(pool)
    .await
    .expect("insert the connection");
    id
}

async fn colony_outbound(pool: &PgPool, wa_id: &str, state: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO whatsapp_messages (community_id, id, wa_id, direction, kind, state) \
         VALUES ($1, $2, $3, 'out', 'text', $4)",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(id)
    .bind(wa_id)
    .bind(state)
    .execute(pool)
    .await
    .expect("insert the message");
    id
}

/// The sender's own final claim (`whatsapp_claim_message`, run as the restricted role the sender
/// runs as). `true` means the row was leased and would be sent.
async fn sender_claims(pool: &PgPool, message: Uuid, connection: Uuid) -> bool {
    let db = buzz_db::Db::from_pool(pool.clone());
    let now = chrono::Utc::now();
    db.whatsapp_claim_message(
        buzz_core::tenant::CommunityId::from_uuid(buzz_core::tenant::SS_COMMUNITY_ID),
        message,
        connection,
        Uuid::new_v4(),
        now + chrono::Duration::minutes(2),
        now,
    )
    .await
    .expect("the claim query runs")
}

async fn contact_opt_out(
    pool: &PgPool,
    wa_id: &str,
) -> (Option<chrono::DateTime<chrono::Utc>>, Option<String>) {
    sqlx::query_as(
        "SELECT opted_out_at, opt_out_reason FROM whatsapp_contacts \
         WHERE community_id = $1 AND wa_id = $2",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(wa_id)
    .fetch_one(pool)
    .await
    .expect("read the contact")
}

/// Guard (ruling R115, removal): an owner who replied Stop through Colony (the contact opted out
/// AND an active suppression), then was put on the stop list and taken off it by an admin, can be
/// sent to again. The removal does what Colony's `whatsapp_undo_suppression` does and clears both
/// halves; ending only the suppression would leave `opted_out_at` blocking the sender's claim for
/// good. Run through the `ss_app` pool and the sender's real claim query.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_stop_list_removal_unblocks_what_colonys_stop_blocked() {
    let t = TestDb::new().await;
    let number = "27820000031";
    let connection = colony_connection(&t.owner).await;
    // Control: the claim does work for a number nobody stopped, so a refusal below is the stop.
    colony_contact(&t.owner, "27820000030").await;
    let control = colony_outbound(&t.owner, "27820000030", "ready").await;
    assert!(
        sender_claims(&t.app, control, connection).await,
        "control: the claim takes a row for a number that is not stopped"
    );
    colony_inbound_stop(&t.owner, number).await;
    let waiting = colony_outbound(&t.owner, number, "ready").await;
    assert!(
        !sender_claims(&t.app, waiting, connection).await,
        "a Colony STOP blocks the claim"
    );

    // Adding the entry changes nothing that Colony already decided: the first opt-out time stays.
    add_to_stop_list(&t.app, number)
        .await
        .expect("add the number");
    assert_eq!(active_opt_outs(&t.owner, number).await, 1, "not doubled");
    let (at, reason) = contact_opt_out(&t.owner, number).await;
    assert_eq!(
        at.expect("still opted out").to_rfc3339(),
        "2026-12-01T08:00:00+00:00"
    );
    assert_eq!(reason.as_deref(), Some("stop"));
    assert!(!sender_claims(&t.app, waiting, connection).await);

    sqlx::query(
        "UPDATE ss_stop_list SET removed_at = now(), removed_by = $1, remove_reason = 'asked' \
         WHERE wa_id = $2 AND removed_at IS NULL",
    )
    .bind(t.owner_admin)
    .bind(number)
    .execute(&t.app)
    .await
    .expect("remove the entry");
    assert_eq!(active_opt_outs(&t.owner, number).await, 0);
    assert_eq!(
        contact_opt_out(&t.owner, number).await,
        (None, None),
        "the removal clears opted_out_at and the reason, as Colony's undo does"
    );
    // The offer that was waiting when the entry went in was skipped (and stays skipped: a removal
    // never revives it), but a new offer for the number is claimed again.
    assert!(!sender_claims(&t.app, waiting, connection).await);
    let again = colony_outbound(&t.owner, number, "ready").await;
    assert!(
        sender_claims(&t.app, again, connection).await,
        "after the removal the sender's claim can take a row for the number again"
    );
}

/// Guard (ruling R115, insert): putting a number on the stop list leaves Colony as its own opt-out
/// does: the contact is opted out (when there is a contact row), and the number's queued and ready
/// outbound messages are skipped, not left waiting to be sent after a later removal. Sent
/// messages, inbound messages and other numbers' messages are not touched.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_stop_list_insert_opts_the_contact_out_and_skips_queued_sends() {
    let t = TestDb::new().await;
    let (number, other, unknown) = ("27820000041", "27820000042", "27820000043");
    let connection = colony_connection(&t.owner).await;
    colony_contact(&t.owner, number).await;
    colony_contact(&t.owner, other).await;
    let queued = colony_outbound(&t.owner, number, "queued").await;
    let ready = colony_outbound(&t.owner, number, "ready").await;
    let sent = colony_outbound(&t.owner, number, "sent").await;
    let theirs = colony_outbound(&t.owner, other, "queued").await;
    sqlx::query(
        "INSERT INTO whatsapp_messages (community_id, id, wa_id, direction, kind, state) \
         VALUES ($1, gen_random_uuid(), $2, 'in', 'text', 'received')",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(number)
    .execute(&t.owner)
    .await
    .unwrap();

    add_to_stop_list(&t.app, number)
        .await
        .expect("add the number");

    let (at, reason) = contact_opt_out(&t.owner, number).await;
    assert!(at.is_some(), "the contact is opted out");
    assert_eq!(reason.as_deref(), Some("stop list: stop_word"));
    assert_eq!(
        contact_opt_out(&t.owner, other).await,
        (None, None),
        "another number is untouched"
    );

    let state_of = |id: Uuid| {
        let pool = t.owner.clone();
        async move {
            sqlx::query_as::<_, (String, Option<String>)>(
                "SELECT state, skip_reason FROM whatsapp_messages WHERE id = $1",
            )
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    for id in [queued, ready] {
        assert_eq!(
            state_of(id).await,
            ("skipped".to_owned(), Some("contact opted out".to_owned())),
            "a waiting send for the number is skipped"
        );
        assert!(
            !sender_claims(&t.app, id, connection).await,
            "and never claimed"
        );
    }
    assert_eq!(state_of(sent).await.0, "sent", "a sent message stays sent");
    assert_eq!(
        state_of(theirs).await.0,
        "queued",
        "another number's message stays queued"
    );
    let inbound: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM whatsapp_messages WHERE wa_id = $1 AND direction = 'in' \
         AND state = 'received'",
    )
    .bind(number)
    .fetch_one(&t.owner)
    .await
    .unwrap();
    assert_eq!(inbound, 1, "an inbound message is not touched");

    // Removing the entry later does not bring the skipped sends back.
    sqlx::query("UPDATE ss_stop_list SET removed_at = now() WHERE wa_id = $1")
        .bind(number)
        .execute(&t.app)
        .await
        .unwrap();
    assert_eq!(
        state_of(queued).await.0,
        "skipped",
        "a removal never revives an old offer"
    );

    // A number Colony has no contact row for: the suppression is still written, and no contact
    // row is made up.
    add_to_stop_list(&t.app, unknown)
        .await
        .expect("add an unknown number");
    assert_eq!(active_opt_outs(&t.owner, unknown).await, 1);
    let contacts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM whatsapp_contacts WHERE wa_id = $1")
            .bind(unknown)
            .fetch_one(&t.owner)
            .await
            .unwrap();
    assert_eq!(contacts, 0, "no contact row is created");
}

/// Guard: `removed_at` is never in the future, on insert or on update, through `ss_app`. A future
/// time would end the Colony suppression at once (the sender reads `undone_at IS NULL`).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_stop_list_removed_at_is_never_in_the_future() {
    let t = TestDb::new().await;
    let number = "27820000051";
    add_to_stop_list(&t.app, number).await.unwrap();

    let err = refused(
        &t.app,
        "UPDATE ss_stop_list SET removed_at = now() + interval '1 hour' WHERE wa_id = '27820000051'",
    )
    .await;
    assert!(err.contains("removed_at cannot be in the future"), "{err}");
    assert_eq!(
        active_opt_outs(&t.owner, number).await,
        1,
        "the refused removal left the suppression active"
    );
    let err = refused(
        &t.app,
        "INSERT INTO ss_stop_list (wa_id, reason_kind, source, added_by_kind, removed_at) \
         VALUES ('27820000052', 'manual', 'owner', 'admin', now() + interval '1 day')",
    )
    .await;
    assert!(err.contains("removed_at cannot be in the future"), "{err}");

    // now() and the past are fine.
    sqlx::query("UPDATE ss_stop_list SET removed_at = now() WHERE wa_id = $1")
        .bind(number)
        .execute(&t.app)
        .await
        .expect("a removal at now() is accepted");
    sqlx::query(
        "INSERT INTO ss_stop_list (wa_id, reason_kind, source, added_by_kind, removed_at) \
         VALUES ('27820000053', 'manual', 'owner', 'admin', now() - interval '1 day')",
    )
    .execute(&t.app)
    .await
    .expect("an entry added already removed in the past is accepted");
}

/// Guard: no UPDATE or DELETE can walk around the write-through: a number never changes on an
/// entry, a removed entry never changes again, and nothing is deleted or truncated, by any role.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_stop_list_entries_cannot_be_renumbered_or_deleted() {
    let t = TestDb::new().await;
    add_to_stop_list(&t.owner, "27820000021").await.unwrap();

    let err = refused(&t.owner, "UPDATE ss_stop_list SET wa_id = '27820000022'").await;
    assert!(err.contains("keeps its number"), "{err}");
    for statement in ["DELETE FROM ss_stop_list", "TRUNCATE ss_stop_list"] {
        let err = refused(&t.owner, statement).await;
        assert!(err.contains("never deleted from"), "{statement}: {err}");
    }
    assert_eq!(active_opt_outs(&t.owner, "27820000021").await, 1);

    sqlx::query("UPDATE ss_stop_list SET removed_at = now()")
        .execute(&t.owner)
        .await
        .unwrap();
    // A removed entry cannot be brought back or edited: the number is added again as a new entry.
    let err = refused(&t.owner, "UPDATE ss_stop_list SET removed_at = NULL").await;
    assert!(
        err.contains("removed stop list entry cannot be changed"),
        "{err}"
    );
    let err = refused(&t.owner, "UPDATE ss_stop_list SET said = 'changed'").await;
    assert!(
        err.contains("removed stop list entry cannot be changed"),
        "{err}"
    );
    assert_eq!(active_opt_outs(&t.owner, "27820000021").await, 0);

    // The shape of an entry: the number is digits, and removal details need a removal.
    let err = refused(
        &t.owner,
        "INSERT INTO ss_stop_list (wa_id, reason_kind, source, added_by_kind) \
         VALUES ('+27 82 000 0023', 'manual', 'owner', 'admin')",
    )
    .await;
    assert!(err.contains("ss_stop_list_wa_id_check"), "{err}");
    let err = refused(
        &t.owner,
        "INSERT INTO ss_stop_list (wa_id, reason_kind, source, added_by_kind, remove_reason) \
         VALUES ('27820000024', 'manual', 'owner', 'admin', 'no removal')",
    )
    .await;
    assert!(err.contains("ss_stop_list_removal_needs_time"), "{err}");
}

// ---- unique indexes ------------------------------------------------------------------------

/// Guard: the unique indexes on a business: number and Google place when set, the dedupe key
/// always. A business with no number or place can be many.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_businesses_wa_id_and_google_place_id_unique_when_set() {
    let t = TestDb::new().await;
    make_business(&t.app, Some("27821110001"), Some("place-1")).await;

    let again = sqlx::query(
        "INSERT INTO ss_businesses (name, wa_id, dedupe_key, source) VALUES ('B', '27821110001', 'k-wa', 'manual')",
    )
    .execute(&t.app)
    .await;
    assert_eq!(unique_violation(again), "ss_businesses_wa_id_idx");

    let again = sqlx::query(
        "INSERT INTO ss_businesses (name, google_place_id, dedupe_key, source) VALUES ('B', 'place-1', 'k-place', 'manual')",
    )
    .execute(&t.app)
    .await;
    assert_eq!(unique_violation(again), "ss_businesses_google_place_id_idx");

    let again = sqlx::query(
        "INSERT INTO ss_businesses (name, dedupe_key, source) \
         SELECT 'B', dedupe_key, 'manual' FROM ss_businesses LIMIT 1",
    )
    .execute(&t.app)
    .await;
    assert_eq!(unique_violation(again), "ss_businesses_dedupe_key_idx");

    // Unset means unconstrained: many businesses with no number and no place.
    for _ in 0..3 {
        make_business(&t.app, None, None).await;
    }
    let none: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_businesses WHERE wa_id IS NULL")
        .fetch_one(&t.app)
        .await
        .unwrap();
    assert_eq!(none, 3);

    // The shapes: a number is 6 to 15 digits, a place is not empty, a stage is one of the seven.
    for (statement, constraint) in [
        ("INSERT INTO ss_businesses (name, wa_id, dedupe_key, source) VALUES ('B', '+27821110002', 'x1', 'manual')", "ss_businesses_wa_id_check"),
        ("INSERT INTO ss_businesses (name, google_place_id, dedupe_key, source) VALUES ('B', '', 'x2', 'manual')", "ss_businesses_google_place_id_check"),
        ("INSERT INTO ss_businesses (name, dedupe_key, source, stage) VALUES ('B', 'x3', 'manual', 'maybe')", "ss_businesses_stage_check"),
        ("INSERT INTO ss_businesses (name, dedupe_key, source) VALUES ('B', 'x4', 'guess')", "ss_businesses_source_check"),
    ] {
        let err = refused(&t.app, statement).await;
        assert!(err.contains(constraint), "{statement}: {err}");
    }
}

/// Guard: one thread per business.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_one_thread_per_business() {
    let t = TestDb::new().await;
    let business = make_business(&t.app, None, None).await;
    sqlx::query("INSERT INTO ss_threads (business_id) VALUES ($1)")
        .bind(business)
        .execute(&t.app)
        .await
        .unwrap();
    let again = sqlx::query("INSERT INTO ss_threads (business_id) VALUES ($1)")
        .bind(business)
        .execute(&t.app)
        .await;
    assert_eq!(unique_violation(again), "ss_threads_business_unique");
}

/// Guard: one list per send date and sending number; the same date on another number is fine.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_one_list_per_date_and_number() {
    let t = TestDb::new().await;
    let (number_a, number_b) = (Uuid::new_v4(), Uuid::new_v4());
    let insert = "INSERT INTO ss_daily_lists (send_date, whatsapp_connection_id, template_name) \
                  VALUES ('2026-12-11', $1, 'offer')";
    sqlx::query(insert)
        .bind(number_a)
        .execute(&t.app)
        .await
        .unwrap();
    let again = sqlx::query(insert).bind(number_a).execute(&t.app).await;
    assert_eq!(unique_violation(again), "ss_daily_lists_date_number_unique");
    sqlx::query(insert)
        .bind(number_b)
        .execute(&t.app)
        .await
        .expect("another number can have a list for the same date");
}

/// Guard: the other keys that stop a double: a job's dedupe key, one campaign page once, one live
/// consent per business and source.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_other_unique_keys_refuse_the_second_row() {
    let t = TestDb::new().await;
    let job =
        "INSERT INTO ss_agent_jobs (agent_slug, job_type, origin_kind, origin_ref, dedupe_key) \
               VALUES ('scout', 'scout_find_prospects', 'rule', 'test', 'same-work')";
    sqlx::query(job).execute(&t.app).await.unwrap();
    assert_eq!(
        unique_violation(sqlx::query(job).execute(&t.app).await),
        "ss_agent_jobs_dedupe_key_idx"
    );

    let campaign: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_campaigns (name, location, target, budget_cents, created_by) \
         VALUES ('Test', 'Cape Town', 100, 5000, $1) RETURNING id",
    )
    .bind(t.owner_admin)
    .fetch_one(&t.app)
    .await
    .unwrap();
    let page = "INSERT INTO ss_campaign_runs (campaign_id, page_no, status) VALUES ($1, 1, 'ok')";
    sqlx::query(page)
        .bind(campaign)
        .execute(&t.app)
        .await
        .unwrap();
    assert_eq!(
        unique_violation(sqlx::query(page).bind(campaign).execute(&t.app).await),
        "ss_campaign_runs_page_unique"
    );

    let business = make_business(&t.app, Some("27821110003"), None).await;
    let consent = "INSERT INTO ss_notice_consents (business_id, wa_id, source) \
                   VALUES ($1, '27821110003', 'build_it_reply')";
    sqlx::query(consent)
        .bind(business)
        .execute(&t.app)
        .await
        .unwrap();
    assert_eq!(
        unique_violation(sqlx::query(consent).bind(business).execute(&t.app).await),
        "ss_notice_consents_active_idx"
    );
    // A different source, or the same one after the first was revoked, is allowed.
    sqlx::query(
        "INSERT INTO ss_notice_consents (business_id, wa_id, source) \
         VALUES ($1, '27821110003', 'pay_screen_tick')",
    )
    .bind(business)
    .execute(&t.app)
    .await
    .unwrap();
    sqlx::query("UPDATE ss_notice_consents SET revoked_at = now() WHERE source = 'build_it_reply'")
        .execute(&t.app)
        .await
        .unwrap();
    sqlx::query(consent)
        .bind(business)
        .execute(&t.app)
        .await
        .unwrap();

    // The campaign run's job is a real job, and a campaign page cannot point at a missing one.
    let err = refused(
        &t.app,
        &format!(
            "INSERT INTO ss_campaign_runs (campaign_id, page_no, status, job_id) \
             VALUES ('{campaign}', 2, 'ok', '{}')",
            Uuid::new_v4()
        ),
    )
    .await;
    assert!(err.contains("ss_campaign_runs_job_fk"), "{err}");
}

// ---- migrations on a Phase 1 database ------------------------------------------------------

/// A database made for one test and dropped afterwards.
struct ScratchDb {
    pool: PgPool,
    admin_url: String,
    name: String,
}

impl ScratchDb {
    async fn new(admin_url: &str) -> Self {
        let admin = PgPoolOptions::new()
            .max_connections(1)
            .connect(admin_url)
            .await
            .expect("connect to the test Postgres server");
        let name = format!("ss_p2_t18_{}", Uuid::new_v4().simple());
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&admin)
            .await
            .expect("create the scratch database");
        admin.close().await;
        let options = PgConnectOptions::from_str(admin_url)
            .expect("parse the test database url")
            .database(&name);
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .expect("connect to the scratch database");
        Self {
            pool,
            admin_url: admin_url.to_owned(),
            name,
        }
    }
}

impl Drop for ScratchDb {
    fn drop(&mut self) {
        let admin_url = self.admin_url.clone();
        let name = self.name.clone();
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

/// Everything about the `public` schema that a `\d` of every table would show, plus functions,
/// triggers, grants and the global table registry, as sorted lines of text.
async fn describe_catalog(pool: &PgPool) -> Vec<String> {
    let queries: [(&str, &str); 7] = [
        (
            "column",
            "SELECT format('%s.%s #%s %s null=%s default=%s identity=%s', table_name, column_name, \
                    ordinal_position, udt_name, is_nullable, coalesce(column_default, '-'), is_identity) \
             FROM information_schema.columns WHERE table_schema = 'public'",
        ),
        ("index", "SELECT indexdef FROM pg_indexes WHERE schemaname = 'public'"),
        (
            "constraint",
            "SELECT format('%s %s %s', conrelid::regclass, conname, pg_get_constraintdef(oid)) \
             FROM pg_constraint WHERE connamespace = 'public'::regnamespace",
        ),
        (
            "trigger",
            "SELECT format('%s %s', tgenabled, pg_get_triggerdef(oid)) FROM pg_trigger WHERE NOT tgisinternal",
        ),
        (
            "function",
            "SELECT pg_get_functiondef(oid) FROM pg_proc \
             WHERE pronamespace = 'public'::regnamespace AND prokind = 'f'",
        ),
        (
            "grant",
            "SELECT format('%s %s', oid::regclass, coalesce(relacl::text, '-')) FROM pg_class \
             WHERE relnamespace = 'public'::regnamespace AND relkind IN ('r', 'p', 'S')",
        ),
        ("registered", "SELECT table_name FROM _operator_global_tables"),
    ];
    let mut lines = Vec::new();
    for (kind, query) in queries {
        let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(query.to_owned()))
            .fetch_all(pool)
            .await
            .unwrap_or_else(|err| panic!("describe the {kind}s: {err}"));
        lines.extend(rows.into_iter().map(|row| format!("{kind}: {row}")));
    }
    lines.sort();
    lines
}

/// Guard: migrations 1100 to 1106 apply on top of a database that is already at the end of
/// Phase 1 (migrations up to 1005, with rows in it) and give exactly the catalog a fresh database
/// gets from one run: every table, index, constraint, trigger, function, grant and registry row.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_migrations_apply_on_a_phase1_database() {
    // TestDb::new makes sure the ss_app role exists on the server.
    let _role = TestDb::new().await;
    let admin_url = crate::test_support::database_url();

    // A: a fresh database, every migration in one run.
    let fresh = ScratchDb::new(&admin_url).await;
    buzz_db::migration::run_migrations(&fresh.pool)
        .await
        .expect("migrate a fresh database");

    // B: migrations up to 1005 (what Phase 1 left), some rows in it, then the rest.
    let upgraded = ScratchDb::new(&admin_url).await;
    let mut phase1 = sqlx::migrate::Migrator::new(migrations_dir().as_path())
        .await
        .expect("read the migrations directory");
    phase1.migrations = phase1
        .migrations
        .iter()
        .filter(|m| m.version <= 1005)
        .cloned()
        .collect::<Vec<_>>()
        .into();
    assert!(phase1.version_exists(1005) && !phase1.version_exists(1100));
    phase1
        .run(&upgraded.pool)
        .await
        .expect("migrate to the end of Phase 1");
    let has_p2: bool = sqlx::query_scalar("SELECT to_regclass('public.ss_businesses') IS NOT NULL")
        .fetch_one(&upgraded.pool)
        .await
        .unwrap();
    assert!(!has_p2, "the Phase 1 database has no Phase 2 table yet");
    sqlx::query("INSERT INTO ss_admins (email, name, role) VALUES ('ada@example.test', 'Ada', 'everything')")
        .execute(&upgraded.pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO whatsapp_suppressions \
             (community_id, id, identity_kind, identity_value, scope, reason, source) \
         VALUES ($1, gen_random_uuid(), 'phone', '27820000001', 'opt_out', 'before Phase 2', 'inbound')",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .execute(&upgraded.pool)
    .await
    .unwrap();
    buzz_db::migration::run_migrations(&upgraded.pool)
        .await
        .expect("apply the rest on the Phase 1 database");

    // The Phase 1 rows are untouched, and every Phase 2 table is there.
    let admins: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_admins")
        .fetch_one(&upgraded.pool)
        .await
        .unwrap();
    assert_eq!(admins, 1);
    assert_eq!(active_opt_outs(&upgraded.pool, "27820000001").await, 1);
    for table in P2_TABLES {
        let exists: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
            .bind(format!("public.{table}"))
            .fetch_one(&upgraded.pool)
            .await
            .unwrap();
        assert!(exists, "{table} is missing after the upgrade");
    }
    // The stop list meets the row that was already there.
    add_to_stop_list(&upgraded.pool, "27820000001")
        .await
        .expect("add the number Colony stopped");
    assert_eq!(active_opt_outs(&upgraded.pool, "27820000001").await, 1);

    let (a, b) = (
        describe_catalog(&fresh.pool).await,
        describe_catalog(&upgraded.pool).await,
    );
    assert!(a
        .iter()
        .any(|line| line.starts_with("index: CREATE UNIQUE INDEX ss_stop_list_active_wa_id_idx")));
    let only_fresh: Vec<&String> = a.iter().filter(|line| !b.contains(line)).collect();
    let only_upgraded: Vec<&String> = b.iter().filter(|line| !a.contains(line)).collect();
    assert!(
        only_fresh.is_empty() && only_upgraded.is_empty(),
        "the two databases differ.\nonly in the fresh one:\n{}\nonly in the upgraded one:\n{}",
        only_fresh
            .iter()
            .take(20)
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        only_upgraded
            .iter()
            .take(20)
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    );
}

// ---- seed helpers --------------------------------------------------------------------------

async fn count(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
        .fetch_one(pool)
        .await
        .unwrap_or_else(|err| panic!("{sql}: {err}"))
}

/// Guard: every seeder fills its tables, obeys the constraints, and can be called again.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_seeders_fill_every_table_and_can_be_repeated() {
    let t = TestDb::new().await;
    assert_eq!(t.seed_leads(1_000).await.rows, 1_000);
    assert_eq!(
        t.seed_leads(500).await.rows,
        500,
        "a second call carries on"
    );
    assert_eq!(
        count(&t.owner, "SELECT count(*) FROM ss_businesses").await,
        1_500
    );
    assert_eq!(
        count(&t.owner, "SELECT count(DISTINCT wa_id) FROM ss_businesses").await,
        1_500
    );
    assert_eq!(
        count(
            &t.owner,
            "SELECT count(*) FROM ss_businesses WHERE accepted_at IS NOT NULL"
        )
        .await,
        1_350
    );
    assert_eq!(
        count(&t.owner, "SELECT count(*) FROM ss_businesses WHERE accepted_at IS NULL AND stage <> 'not_contacted'").await,
        0,
        "an unaccepted prospect is not in the pipeline"
    );
    assert_eq!(
        count(&t.owner, "SELECT count(DISTINCT stage) FROM ss_businesses").await,
        7
    );

    assert_eq!(t.seed_stage_events(3_000).await.rows, 3_000);
    assert_eq!(
        count(&t.owner, "SELECT count(*) FROM ss_stage_events").await,
        3_000
    );
    assert_eq!(
        count(
            &t.owner,
            "SELECT count(*) FROM ss_stage_events WHERE from_stage IS NULL"
        )
        .await,
        500
    );

    assert_eq!(t.seed_messages(200, 2_000).await.rows, 2_000);
    assert_eq!(
        count(&t.owner, "SELECT count(*) FROM ss_threads").await,
        200
    );
    assert_eq!(
        count(&t.owner, "SELECT count(*) FROM ss_messages").await,
        2_000
    );
    assert_eq!(t.seed_messages(50, 100).await.rows, 100);
    assert_eq!(
        count(&t.owner, "SELECT count(*) FROM ss_threads").await,
        250,
        "50 more threads"
    );

    assert_eq!(t.seed_jobs(3_000).await.rows, 3_000);
    assert_eq!(t.seed_jobs(1_000).await.rows, 1_000);
    assert_eq!(
        count(
            &t.owner,
            "SELECT count(*) FROM ss_agent_jobs WHERE status = 'queued'"
        )
        .await,
        4
    );
    assert_eq!(
        count(
            &t.owner,
            "SELECT count(DISTINCT agent_slug) FROM ss_agent_jobs"
        )
        .await,
        7
    );

    assert_eq!(t.seed_stop_list(500).await.rows, 500);
    assert_eq!(t.seed_stop_list(100).await.rows, 100);
    assert_eq!(
        count(&t.owner, "SELECT count(*) FROM ss_stop_list").await,
        600
    );
    assert_eq!(
        count(&t.owner, "SELECT count(*) FROM whatsapp_suppressions WHERE identity_value LIKE '28%' AND undone_at IS NULL").await,
        600,
        "every seeded entry reached the sender's table"
    );

    assert_eq!(t.seed_list_items(450).await.rows, 450);
    assert_eq!(
        count(&t.owner, "SELECT count(*) FROM ss_daily_lists").await,
        5
    );
    assert_eq!(
        count(
            &t.owner,
            "SELECT count(*) FROM ss_daily_lists WHERE item_count = 100"
        )
        .await,
        4
    );
    assert_eq!(
        count(
            &t.owner,
            "SELECT count(*) FROM ss_daily_lists WHERE item_count = 50"
        )
        .await,
        1
    );
    assert_eq!(t.seed_list_items(100).await.rows, 100);
    assert_eq!(
        count(&t.owner, "SELECT count(*) FROM ss_daily_list_items").await,
        550
    );
}

/// Guard: the seeders that hang rows on businesses say so when there are none.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_seeders_that_need_businesses_say_so() {
    let t = TestDb::new().await;
    let outcome = std::panic::AssertUnwindSafe(t.seed_stage_events(10));
    let result = futures_util::FutureExt::catch_unwind(outcome).await;
    let message = result.expect_err("no businesses, no stage events");
    let text = message
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| message.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default();
    assert!(text.contains("call seed_leads first"), "{text}");
}

/// Guard: seed_leads(500_000) finishes in under 60 seconds, and what it makes is the size the
/// scale test needs (unique numbers and places, 90% accepted).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_seed_leads_500k_in_under_60_seconds() {
    let t = TestDb::new().await;
    let stats = t.seed_leads(500_000).await;
    eprintln!("seed_leads(500000): {:?}", stats.elapsed);
    assert_eq!(stats.rows, 500_000);
    let bar_ms = crate::ss::perf_bar::time_bar_ms(60_000.0);
    eprintln!("seed_leads(500000): effective bar {:.0} s", bar_ms / 1000.0);
    assert!(
        stats.elapsed.as_secs_f64() * 1000.0 < bar_ms,
        "seeding 500,000 leads took {:?}, bar {:.0} s",
        stats.elapsed,
        bar_ms / 1000.0
    );
    assert_eq!(
        count(&t.owner, "SELECT count(*) FROM ss_businesses").await,
        500_000
    );
    assert_eq!(
        count(
            &t.owner,
            "SELECT count(*) FROM ss_businesses WHERE accepted_at IS NOT NULL"
        )
        .await,
        450_000
    );
}

// ---- speed at ten times launch -------------------------------------------------------------

/// Execution time in milliseconds from an EXPLAIN ANALYZE plan.
fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

/// Run `EXPLAIN (ANALYZE, BUFFERS)` for a statement (writes inside a transaction the caller rolls
/// back), print the plan, and check the plan names the index it was designed for, scans no big
/// table and finishes in `budget_ms`. The second run is the one that counts (the first warms the
/// cache, as a live database already is).
async fn explain(
    conn: &mut sqlx::PgConnection,
    name: &str,
    statement: &str,
    index: &str,
    budget_ms: f64,
) -> f64 {
    explain_plan(conn, name, statement, index, budget_ms)
        .await
        .0
}

/// Like [`explain`], and the plan has no Sort node: the index itself returns the rows in the
/// query's order. This pins the column order and the NULLS LAST of an index built for an ORDER BY
/// (a `(fit_score DESC, id DESC)` index, which is what pgschema makes of it, plans a Sort).
async fn explain_in_index_order(
    conn: &mut sqlx::PgConnection,
    name: &str,
    statement: &str,
    index: &str,
    budget_ms: f64,
) -> f64 {
    let (ms, plan) = explain_plan(conn, name, statement, index, budget_ms).await;
    assert!(
        !plan.contains("Sort"),
        "{name} sorts instead of reading {index} in order:\n{plan}"
    );
    ms
}

async fn explain_plan(
    conn: &mut sqlx::PgConnection,
    name: &str,
    statement: &str,
    index: &str,
    budget_ms: f64,
) -> (f64, String) {
    let mut plan = String::new();
    for _ in 0..2 {
        let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {statement}"
        )))
        .fetch_all(&mut *conn)
        .await
        .unwrap_or_else(|err| panic!("{name}: {err}\n{statement}"));
        plan = lines.join("\n");
    }
    let ms = execution_ms(&plan);
    eprintln!("---- {name}: {ms:.2} ms\n{statement}\n{plan}\n");
    // An empty index name means the query is allowed to read most of the table (a count over 90%
    // of the rows may be planned as a scan); only the time budget applies.
    if !index.is_empty() {
        assert!(plan.contains(index), "{name} does not use {index}:\n{plan}");
        assert!(!plan.contains("Seq Scan"), "{name} scans a table:\n{plan}");
    }
    let budget_ms = crate::ss::perf_bar::time_bar_ms(budget_ms);
    assert!(
        ms < budget_ms,
        "{name} took {ms} ms (effective bar {budget_ms} ms):\n{plan}"
    );
    (ms, plan)
}

/// Guard: the queries the Phase 2 tasks will run are index lookups at ten times launch size, and
/// finish under a second (a bulk step under two). Tenth scale by default, full 10x with
/// `SS_P2_FULL_SCALE=1`. `--no-capture` prints every plan.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn p2_schema_explain_at_ten_times_launch() {
    let full = std::env::var("SS_P2_FULL_SCALE").is_ok_and(|v| v == "1");
    let scale: i64 = if full { 1 } else { 10 };
    let (leads, events, messages, threads, jobs, stops) = (
        500_000 / scale,
        2_000_000 / scale,
        3_000_000 / scale,
        100_000 / scale,
        1_000_000 / scale,
        100_000 / scale,
    );
    let t = TestDb::new().await;
    let mut seeded: Vec<(&str, SeedStats)> = Vec::new();
    seeded.push(("seed_leads", t.seed_leads(leads).await));
    seeded.push(("seed_stage_events", t.seed_stage_events(events).await));
    seeded.push(("seed_messages", t.seed_messages(threads, messages).await));
    seeded.push(("seed_jobs", t.seed_jobs(jobs).await));
    seeded.push(("seed_stop_list", t.seed_stop_list(stops).await));
    seeded.push(("seed_list_items", t.seed_list_items(10_000).await));
    for (name, stats) in &seeded {
        eprintln!("{name}: {} rows in {:?}", stats.rows, stats.elapsed);
    }

    let mut conn = t.owner.acquire().await.unwrap();
    let conn: &mut sqlx::PgConnection = &mut conn;
    let big_scan = 1000.0;

    // Pipeline and Leads lists: first page, then the page after a cursor.
    let (activity, id): (chrono::DateTime<chrono::Utc>, Uuid) = sqlx::query_as(
        "SELECT last_activity_at, id FROM ss_businesses WHERE stage = 'offer_sent' \
         ORDER BY last_activity_at DESC, id DESC OFFSET 30 LIMIT 1",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    explain(conn, "pipeline list, first page", "SELECT id, name, stage, last_activity_at FROM ss_businesses WHERE stage = 'offer_sent' ORDER BY last_activity_at DESC, id DESC LIMIT 51", "ss_businesses_stage_activity_idx", 50.0).await;
    explain(conn, "pipeline list, page after a cursor", &format!("SELECT id, name FROM ss_businesses WHERE stage = 'offer_sent' AND (last_activity_at, id) < ('{}', '{id}') ORDER BY last_activity_at DESC, id DESC LIMIT 51", activity.to_rfc3339()), "ss_businesses_stage_activity_idx", 50.0).await;
    explain(conn, "pipeline list by time in stage", "SELECT id, name FROM ss_businesses WHERE stage = 'said_build_it' ORDER BY stage_changed_at DESC, id DESC LIMIT 51", "ss_businesses_stage_changed_idx", 50.0).await;
    explain(
        conn,
        "stage tab counts, one grouped query",
        "SELECT stage, count(*) FROM ss_businesses WHERE accepted_at IS NOT NULL GROUP BY stage",
        "",
        big_scan,
    )
    .await;
    explain_in_index_order(conn, "who to offer next, best fit first", "SELECT id, name, fit_score FROM ss_businesses WHERE stage = 'not_contacted' AND accepted_at IS NOT NULL ORDER BY fit_score DESC NULLS LAST, id DESC LIMIT 100", "ss_businesses_next_to_offer_idx", 50.0).await;
    // A second campaign with a few businesses: what a campaign found is one index range.
    let small: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_campaigns (name, location, target, budget_cents, created_by) \
         VALUES ('Small', 'Seedville', 10, 0, $1) RETURNING id",
    )
    .bind(t.owner_admin)
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE ss_businesses SET campaign_id = $1 \
         WHERE id IN (SELECT id FROM ss_businesses LIMIT 25)",
    )
    .bind(small)
    .execute(&mut *conn)
    .await
    .unwrap();
    sqlx::raw_sql("ANALYZE ss_businesses")
        .execute(&mut *conn)
        .await
        .unwrap();
    explain(
        conn,
        "what a campaign found",
        &format!("SELECT id FROM ss_businesses WHERE campaign_id = '{small}' ORDER BY id LIMIT 51"),
        "ss_businesses_campaign_idx",
        100.0,
    )
    .await;

    // Duplicate check of 500 found prospects: three keys each, one probe each.
    let keys: Vec<String> = (1..=500)
        .map(|i| format!("seed-lead-{}", i * 997 % leads + 1))
        .collect();
    let numbers: Vec<String> = (1..=500)
        .map(|i| format!("27{:09}", i * 991 % leads + 1))
        .collect();
    let places: Vec<String> = (1..=500)
        .map(|i| format!("seed-place-{}", i * 983 % leads + 1))
        .collect();
    let list = |values: &[String]| {
        values
            .iter()
            .map(|v| format!("'{v}'"))
            .collect::<Vec<_>>()
            .join(",")
    };
    explain(conn, "duplicate check of 500 by dedupe key", &format!("SELECT k FROM unnest(ARRAY[{}]) k WHERE EXISTS (SELECT 1 FROM ss_businesses b WHERE b.dedupe_key = k)", list(&keys)), "ss_businesses_dedupe_key_idx", 2000.0).await;
    explain(conn, "duplicate check of 500 by number", &format!("SELECT n FROM unnest(ARRAY[{}]) n WHERE EXISTS (SELECT 1 FROM ss_businesses b WHERE b.wa_id = n)", list(&numbers)), "ss_businesses_wa_id_idx", 2000.0).await;
    explain(conn, "duplicate check of 500 by Google place", &format!("SELECT p FROM unnest(ARRAY[{}]) p WHERE EXISTS (SELECT 1 FROM ss_businesses b WHERE b.google_place_id = p)", list(&places)), "ss_businesses_google_place_id_idx", 2000.0).await;

    // Bulk accept of 500 prospects (rolled back).
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM ss_businesses WHERE accepted_at IS NULL LIMIT 500")
            .fetch_all(&mut *conn)
            .await
            .unwrap();
    let id_list = ids
        .iter()
        .map(|i| format!("'{i}'"))
        .collect::<Vec<_>>()
        .join(",");
    sqlx::raw_sql("BEGIN").execute(&mut *conn).await.unwrap();
    explain(conn, "bulk accept of 500 prospects", &format!("UPDATE ss_businesses SET accepted_at = now(), accepted_by = gen_random_uuid() WHERE id = ANY(ARRAY[{id_list}]::uuid[])"), "ss_businesses_pkey", 2000.0).await;
    sqlx::raw_sql("ROLLBACK").execute(&mut *conn).await.unwrap();

    // A card's history and "entered stage X".
    let some_business: Uuid = sqlx::query_scalar("SELECT business_id FROM ss_stage_events LIMIT 1")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    explain(
        conn,
        "a card's stage history",
        &format!("SELECT * FROM ss_stage_events WHERE business_id = '{some_business}' ORDER BY at"),
        "ss_stage_events_business_idx",
        50.0,
    )
    .await;
    explain(conn, "entered a stage in the last day", "SELECT count(*) FROM ss_stage_events WHERE to_stage = 'paying' AND at >= now() - interval '1 day'", "ss_stage_events_stage_idx", 200.0).await;

    // The stop list: the final-claim lookup, a page, the count, and one add with its write-through.
    explain(
        conn,
        "stop list, is this number stopped",
        "SELECT 1 FROM ss_stop_list WHERE wa_id = '28000000777' AND removed_at IS NULL",
        "ss_stop_list_active_wa_id_idx",
        20.0,
    )
    .await;
    explain(conn, "stop list, first page", "SELECT id, wa_id, created_at FROM ss_stop_list WHERE removed_at IS NULL ORDER BY created_at DESC, id DESC LIMIT 51", "ss_stop_list_active_recent_idx", 50.0).await;
    explain(
        conn,
        "stop list, active count",
        "SELECT count(*) FROM ss_stop_list WHERE removed_at IS NULL",
        "",
        big_scan,
    )
    .await;
    explain(conn, "sender final check against Colony's table", "SELECT 1 FROM whatsapp_suppressions s WHERE s.community_id = '5195e000-0000-4000-8000-000000000001' AND s.identity_kind = 'phone' AND s.identity_value = '28000000777' AND s.undone_at IS NULL", "whatsapp_suppressions_active_lookup", 20.0).await;
    sqlx::raw_sql("BEGIN").execute(&mut *conn).await.unwrap();
    let add_ms = explain_insert_stop(conn).await;
    sqlx::raw_sql("ROLLBACK").execute(&mut *conn).await.unwrap();
    let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
    assert!(
        add_ms < time_bar,
        "adding to the stop list took {add_ms} ms (bar {time_bar} ms)"
    );

    // The job queue: claim, lease sweep, enqueue probe, history, a business's jobs.
    explain(conn, "job claim, next queued job for an agent", "SELECT id FROM ss_agent_jobs WHERE agent_slug = 'scout' AND status = 'queued' AND run_after <= now() ORDER BY run_after LIMIT 1 FOR UPDATE SKIP LOCKED", "ss_agent_jobs_queued_idx", 20.0).await;
    explain(conn, "job lease sweep", "SELECT id FROM ss_agent_jobs WHERE status IN ('claimed', 'running') AND lease_expires_at < now() + interval '1 hour'", "ss_agent_jobs_lease_idx", 50.0).await;
    explain(
        conn,
        "enqueue, dedupe probe",
        "SELECT 1 FROM ss_agent_jobs WHERE dedupe_key = 'seed-job-4242'",
        "ss_agent_jobs_dedupe_key_idx",
        20.0,
    )
    .await;
    explain(conn, "agent job history page", "SELECT id, status, created_at FROM ss_agent_jobs WHERE agent_slug = 'messenger' ORDER BY created_at DESC, id DESC LIMIT 51", "ss_agent_jobs_history_idx", 50.0).await;
    explain(conn, "queued jobs per agent, grouped", "SELECT agent_slug, count(*) FROM ss_agent_jobs WHERE status = 'queued' GROUP BY agent_slug", "ss_agent_jobs_queued_idx", 100.0).await;

    // Conversations: the inbox, its tabs and counts, one thread page.
    explain(conn, "inbox, first page", "SELECT id, business_id, last_message_at FROM ss_threads ORDER BY last_message_at DESC, id DESC LIMIT 51", "ss_threads_recent_idx", 50.0).await;
    explain(
        conn,
        "inbox, needs you",
        "SELECT id FROM ss_threads WHERE needs_you ORDER BY last_message_at DESC, id DESC LIMIT 51",
        "ss_threads_needs_you_idx",
        50.0,
    )
    .await;
    explain(conn, "inbox, waiting for an answer", "SELECT id FROM ss_threads WHERE unanswered ORDER BY last_message_at DESC, id DESC LIMIT 51", "ss_threads_unanswered_idx", 50.0).await;
    explain(conn, "inbox, tab counts in one query", "SELECT count(*) FILTER (WHERE needs_you), count(*) FILTER (WHERE unanswered), count(*) FILTER (WHERE flagged_by_stop) FROM ss_threads WHERE needs_you OR unanswered OR flagged_by_stop", "", big_scan).await;
    let thread: Uuid = sqlx::query_scalar("SELECT thread_id FROM ss_messages LIMIT 1")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    explain(conn, "one thread page", &format!("SELECT id, direction, body, created_at FROM ss_messages WHERE thread_id = '{thread}' ORDER BY created_at DESC, id DESC LIMIT 51"), "ss_messages_thread_idx", 50.0).await;

    // The daily list: its items, and the sender's next queued item.
    let list: Uuid = sqlx::query_scalar("SELECT id FROM ss_daily_lists LIMIT 1")
        .fetch_one(&mut *conn)
        .await
        .unwrap();
    explain(
        conn,
        "a list's items",
        &format!("SELECT * FROM ss_daily_list_items WHERE list_id = '{list}' ORDER BY position"),
        "ss_daily_list_items_pkey",
        50.0,
    )
    .await;
    explain(conn, "sender's next queued item", &format!("SELECT business_id FROM ss_daily_list_items WHERE list_id = '{list}' AND state = 'queued' ORDER BY position LIMIT 1"), "ss_daily_list_items_queued_idx", 20.0).await;
}

/// An insert into the stop list for a number that is not on it, explained: the trigger's insert
/// into whatsapp_suppressions is part of the measured time (EXPLAIN reports it as Trigger lines).
async fn explain_insert_stop(conn: &mut sqlx::PgConnection) -> f64 {
    let statement = "INSERT INTO ss_stop_list (wa_id, said, reason_kind, source, added_by_kind) \
                     VALUES ('29000000001', 'Stop', 'stop_word', 'inbound', 'owner')";
    let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "EXPLAIN (ANALYZE, BUFFERS) {statement}"
    )))
    .fetch_all(&mut *conn)
    .await
    .expect("explain the stop list insert");
    let plan = lines.join("\n");
    eprintln!("---- stop list add with write-through\n{statement}\n{plan}\n");
    execution_ms(&plan)
}
