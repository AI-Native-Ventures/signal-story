//! Postgres-backed proofs for the Signal Story activity log (migration 1003).
//!
//! Each test names the guard it depends on; removing that guard makes the test fail.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (module name contains `postgres_tests`), and the Rust lane
//! skips them. Run locally with `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`.

use std::collections::HashSet;

use axum::body::{to_bytes, Body};
use axum::http::{Method, Request, StatusCode};
use axum::Extension;
use buzz_audit::{AuditAction, AuditError, AuditService, NewAuditEntry};
use buzz_core::tenant::SS_COMMUNITY_ID;
use buzz_core::CommunityId;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::activity::{self, Actor, ActorRef, Cursor, Entry, Filter, Target};
use super::auth::{AdminSession, Permission};
use super::test_support::TestDb;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const APPEND_ONLY: &str = "activity log is append-only";

/// Guard: migration 1003's triggers and the revoked privileges. The owner is refused by the
/// triggers (with the message), the app role by Postgres privileges (before any trigger runs).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn activity_log_refuses_edits() {
    let t = TestDb::new().await;
    let id = t.record_sample().await;
    for sql in [
        "UPDATE audit_log SET action = 'x' WHERE id = $1",
        "DELETE FROM audit_log WHERE id = $1",
    ] {
        let err = sqlx::query(sql)
            .bind(id)
            .execute(&t.owner)
            .await
            .unwrap_err();
        assert!(err.to_string().contains(APPEND_ONLY), "{sql}: {err}");
    }
    let err = sqlx::query("TRUNCATE audit_log")
        .execute(&t.owner)
        .await
        .unwrap_err();
    assert!(err.to_string().contains(APPEND_ONLY), "{err}");

    // The app role, as the relay runs: refused by privilege, for each kind of change.
    for sql in [
        "UPDATE audit_log SET action = 'x'",
        "UPDATE audit_log SET action = 'x' WHERE id = 1",
        "DELETE FROM audit_log",
        "TRUNCATE audit_log",
    ] {
        let err = sqlx::query(sql).execute(&t.app).await.unwrap_err();
        assert!(
            err.to_string().contains("permission denied"),
            "{sql}: {err}"
        );
    }
    // And the line is still there, unchanged.
    let (action, count): (String, i64) = sqlx::query_as(
        "SELECT (SELECT action FROM audit_log WHERE id = $1), \
                (SELECT count(*) FROM audit_log WHERE actor_kind IS NOT NULL)",
    )
    .bind(id)
    .fetch_one(&t.owner)
    .await
    .unwrap();
    assert_eq!((action.as_str(), count), ("admin.signed_in", 1));
}

/// Guard: the triggers also stop a Colony entry (no activity columns): the whole table is
/// append-only, not only the activity lines.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn colony_audit_entries_are_append_only_too() {
    let t = TestDb::new().await;
    let audit = AuditService::new(t.owner.clone());
    audit
        .log(NewAuditEntry {
            community_id: CommunityId::from_uuid(SS_COMMUNITY_ID),
            action: AuditAction::EventCreated,
            actor_pubkey: Some(vec![1; 32]),
            object_id: Some("abc".into()),
            detail: json!({}),
        })
        .await
        .unwrap();
    let err = sqlx::query("UPDATE audit_log SET object_id = 'x' WHERE actor_kind IS NULL")
        .execute(&t.owner)
        .await
        .unwrap_err();
    assert!(err.to_string().contains(APPEND_ONLY), "{err}");
}

/// Guard: the deletion executor's exception (migration 1003) does not open the log of an active
/// community. Presenting the executor settings for Signal Story's own community, with its real
/// fence generation, still gets the append-only refusal; so does a proof for another community or
/// a malformed generation. (The allowed path, a fenced community purged by the executor, is proven
/// in `buzz-db` by `checkpointed_resume_is_idempotent_and_tombstone_blocks_name_reuse`.)
#[tokio::test]
#[ignore = "requires Postgres"]
async fn executor_settings_do_not_unlock_an_active_community() {
    let t = TestDb::new().await;
    let id = t.record_sample().await;
    let other = uuid::Uuid::new_v4().to_string();
    for (community, generation) in [
        (SS_COMMUNITY_ID.to_string(), "0".to_owned()),
        (SS_COMMUNITY_ID.to_string(), "1".to_owned()),
        (SS_COMMUNITY_ID.to_string(), "x".to_owned()),
        (other.clone(), "0".to_owned()),
    ] {
        let mut tx = t.owner.begin().await.unwrap();
        sqlx::query(
            "SELECT set_config('buzz.deletion_executor_community', $1, true), \
                    set_config('buzz.deletion_fence_generation', $2, true)",
        )
        .bind(&community)
        .bind(&generation)
        .execute(&mut *tx)
        .await
        .unwrap();
        let err = sqlx::query("DELETE FROM audit_log WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
        assert!(
            err.to_string().contains(APPEND_ONLY),
            "{community} {generation}: {err}"
        );
    }
    assert_eq!(t.activity_count().await, 1);
}

/// Forge everything an app session can: fence the real Signal Story community with the executor
/// settings (the tombstone trigger accepts them from anyone), shadow `communities` with a temp
/// table that also says "fenced", then try to delete line `id`. Returns the DELETE's error. The
/// transaction is rolled back.
async fn forge_the_deletion_proof(pool: &sqlx::PgPool, id: i64) -> sqlx::Error {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "SELECT set_config('buzz.deletion_executor_community', $1, true), \
                set_config('buzz.deletion_fence_generation', '1', true)",
    )
    .bind(SS_COMMUNITY_ID.to_string())
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE public.communities SET deletion_state = 'fenced', deletion_fence_generation = 1 \
         WHERE id = $1",
    )
    .bind(SS_COMMUNITY_ID)
    .execute(&mut *tx)
    .await
    .expect("an app session can fence the community with self-set settings");
    sqlx::raw_sql(
        "CREATE TEMP TABLE communities (LIKE public.communities INCLUDING DEFAULTS); \
         INSERT INTO pg_temp.communities (id, host, deletion_state, deletion_fence_generation) \
         SELECT id, host, 'fenced', 1 FROM public.communities",
    )
    .execute(&mut *tx)
    .await
    .expect("an app session can create a temp table named communities");
    let err = sqlx::query("DELETE FROM audit_log WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    tx.rollback().await.unwrap();
    err
}

/// Guard: the trigger's deletion exception cannot be forged by the app role. Even when DELETE is
/// (wrongly) granted to `ss_app`, a session that sets both executor settings, fences the real
/// community, and shadows `communities` with a temp table is still refused by the trigger, both
/// through the app pool (SET ROLE ss_app) and through a real login that inherits `ss_app`.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn app_role_cannot_forge_the_deletion_exception() {
    let t = TestDb::new().await;
    let id = t.record_sample().await;
    // The failure the trigger must survive: a later grant gives the app role DELETE.
    sqlx::raw_sql("GRANT DELETE ON audit_log TO ss_app")
        .execute(&t.owner)
        .await
        .unwrap();

    // The app pool: the role is ss_app, the login is the test's connecting role.
    let err = forge_the_deletion_proof(&t.app, id).await;
    assert!(
        err.to_string().contains(APPEND_ONLY),
        "app pool, must be the trigger and not a privilege error: {err}"
    );

    // A real login role that inherits ss_app (its session_user is not the table owner).
    let login = format!("ss_t7_login_{}", uuid::Uuid::new_v4().simple());
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "CREATE ROLE {login} LOGIN PASSWORD 'probe' IN ROLE ss_app"
    )))
    .execute(&t.owner)
    .await
    .unwrap();
    let probe = t.connect_as(&login, "probe").await;
    let err = forge_the_deletion_proof(&probe, id).await;
    probe.close().await;
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP ROLE {login}")))
        .execute(&t.owner)
        .await
        .ok();
    assert!(
        err.to_string().contains(APPEND_ONLY),
        "login role, must be the trigger and not a privilege error: {err}"
    );

    // Nothing moved: the line is there and the community is active.
    assert_eq!(t.activity_count().await, 1);
    let state: String = sqlx::query_scalar("SELECT deletion_state FROM communities WHERE id = $1")
        .bind(SS_COMMUNITY_ID)
        .fetch_one(&t.owner)
        .await
        .unwrap();
    assert_eq!(state, "active");
}

/// The exception for the table owner: allowed only for a fenced community with the exact
/// generation. 'quiescing', a wrong generation, a temp table posing as `communities`, and an
/// active community are all refused; the fenced case really deletes (rolled back here).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn owner_may_delete_only_from_a_fenced_community_with_the_exact_generation() {
    let t = TestDb::new().await;
    let id = t.record_sample().await;
    let attempt = |state: &'static str, generation: &'static str, temp_table: bool| {
        let pool = t.owner.clone();
        async move {
            let mut tx = pool.begin().await.unwrap();
            // The settings that let the state change below through the tombstone trigger.
            sqlx::query(
                "SELECT set_config('buzz.deletion_executor_community', $1, true), \
                        set_config('buzz.deletion_fence_generation', '1', true)",
            )
            .bind(SS_COMMUNITY_ID.to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
            if state != "active" {
                sqlx::query(
                    "UPDATE communities SET deletion_state = $2, deletion_fence_generation = 1 \
                     WHERE id = $1",
                )
                .bind(SS_COMMUNITY_ID)
                .bind(state)
                .execute(&mut *tx)
                .await
                .unwrap_or_else(|e| panic!("set the state {state}: {e}"));
            }
            // The generation the DELETE presents (which may not be the community's).
            sqlx::query("SELECT set_config('buzz.deletion_fence_generation', $1, true)")
                .bind(generation)
                .execute(&mut *tx)
                .await
                .unwrap();
            if temp_table {
                sqlx::raw_sql(
                    "CREATE TEMP TABLE communities (LIKE public.communities INCLUDING DEFAULTS); \
                     INSERT INTO pg_temp.communities (id, host, deletion_state, \
                         deletion_fence_generation) \
                     SELECT id, host, 'fenced', 0 FROM public.communities",
                )
                .execute(&mut *tx)
                .await
                .unwrap();
            }
            let result = sqlx::query("DELETE FROM audit_log WHERE id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await;
            tx.rollback().await.unwrap();
            result
        }
    };

    let deleted = attempt("fenced", "1", false)
        .await
        .expect("fenced and exact");
    assert_eq!(deleted.rows_affected(), 1);
    for (state, generation, temp_table, why) in [
        ("quiescing", "1", false, "quiescing is not a purge state"),
        ("active", "0", false, "an active community"),
        ("active", "0", true, "a temp table posing as communities"),
        ("fenced", "2", false, "the wrong generation"),
        (
            "fenced",
            "99999999999999999999",
            false,
            "an out of range generation",
        ),
    ] {
        let err = attempt(state, generation, temp_table).await.expect_err(why);
        assert!(err.to_string().contains(APPEND_ONLY), "{why}: {err}");
    }
    assert_eq!(t.activity_count().await, 1);
}

/// Guard: the hash covers Colony entries (no activity columns) too. A Colony entry edited behind
/// the triggers' back is caught by `verify_chain`.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn editing_a_colony_entry_breaks_the_chain() {
    let t = TestDb::new().await;
    let audit = AuditService::new(t.app.clone());
    audit
        .log(NewAuditEntry {
            community_id: CommunityId::from_uuid(SS_COMMUNITY_ID),
            action: AuditAction::MediaUploaded,
            actor_pubkey: Some(vec![5; 32]),
            object_id: Some("blob".into()),
            detail: json!({"size": 1}),
        })
        .await
        .unwrap();
    t.record_n(2).await;
    assert_eq!(
        buzz_audit::verify_chain(&t.app, SS_COMMUNITY_ID)
            .await
            .unwrap(),
        3
    );
    let mut tx = t.owner.begin().await.unwrap();
    sqlx::raw_sql("ALTER TABLE audit_log DISABLE TRIGGER audit_log_append_only_rows")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE audit_log SET object_id = 'other' WHERE seq = 1")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let verified = buzz_audit::verify_chain(&t.app, SS_COMMUNITY_ID).await;
    assert!(
        matches!(verified, Err(AuditError::HashMismatch { seq: 1 })),
        "{verified:?}"
    );
}

/// Guard: `id` is unique within the community (the keyset tie-break). The app role cannot repeat
/// one with OVERRIDING SYSTEM VALUE.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn line_ids_cannot_repeat() {
    let t = TestDb::new().await;
    let id = t.record_sample().await;
    let err = sqlx::query(
        "INSERT INTO audit_log (community_id, id, seq, hash, action, created_at, \
             actor_kind, actor_id, target_kind, target_id) \
         OVERRIDING SYSTEM VALUE \
         VALUES ($1, $2, 2, sha256('x'::bytea), 'admin.signed_in', now(), 'person', 'a', 'admin', 'a')",
    )
    .bind(SS_COMMUNITY_ID)
    .bind(id)
    .execute(&t.app)
    .await
    .unwrap_err();
    assert!(
        err.to_string().contains("idx_audit_log_community_id"),
        "{err}"
    );
}

/// Guard: a line's time comes from the database clock and never runs backwards along the chain.
/// The head is stamped an hour ahead; a plain `now()` would put the next lines before it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn line_times_never_run_backwards() {
    let t = TestDb::new().await;
    t.record_n(3).await;
    // The chain head is stamped an hour ahead (a relay clock that ran fast, or a database clock
    // stepped back afterwards). As the owner, because the app role cannot write such a line.
    let future: String = sqlx::query_scalar("SELECT (clock_timestamp() + interval '1 hour')::text")
        .fetch_one(&t.owner)
        .await
        .unwrap();
    t.insert_lines_at(1, &future, "admin.signed_in", "person")
        .await;
    let head: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT created_at FROM audit_log ORDER BY seq DESC LIMIT 1")
            .fetch_one(&t.owner)
            .await
            .unwrap();
    assert!(head > chrono::Utc::now() + chrono::Duration::minutes(50));

    // A plain now() would stamp this line before the head; the guard keeps it at or after.
    t.record_n(2).await;
    let times: Vec<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT created_at FROM audit_log ORDER BY seq")
            .fetch_all(&t.owner)
            .await
            .unwrap();
    assert_eq!(times.len(), 6);
    assert!(
        times[4..].iter().all(|at| *at >= head),
        "a new line is stamped before the head: head {head}, got {:?}",
        &times[4..]
    );
    assert!(times.windows(2).all(|w| w[0] <= w[1]), "{times:?}");
}

/// Guard: the trigger function pins its search_path with pg_temp last. pgschema strips the
/// `public.` prefix from the body of the schema.sql copy, so this pin is what stops a temporary
/// table named `communities` from standing in for the real one.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn trigger_function_pins_search_path_with_temp_last() {
    let t = TestDb::new().await;
    let config: Vec<String> = sqlx::query_scalar(
        "SELECT unnest(proconfig) FROM pg_proc WHERE proname = 'audit_log_refuse_change'",
    )
    .fetch_all(&t.owner)
    .await
    .unwrap();
    assert_eq!(config, ["search_path=pg_catalog, public, pg_temp"]);
}

/// Guard: the app role holds exactly SELECT and INSERT on the log (catalog view of the same
/// refusal, so a changed grant shows up even if no statement happens to be tried).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn app_role_privileges_on_the_log_are_select_and_insert_only() {
    let t = TestDb::new().await;
    for (privilege, expected) in [
        ("SELECT", true),
        ("INSERT", true),
        ("UPDATE", false),
        ("DELETE", false),
        ("TRUNCATE", false),
    ] {
        let has: bool = sqlx::query_scalar("SELECT has_table_privilege('ss_app', 'audit_log', $1)")
            .bind(privilege)
            .fetch_one(&t.owner)
            .await
            .unwrap();
        assert_eq!(has, expected, "{privilege}");
    }
}

/// Guard: `ORDER BY created_at DESC, id DESC` with a (created_at, id) cursor. Five lines at one
/// instant, read two at a time: every id exactly once, newest id first.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn keyset_pages_never_repeat_or_skip() -> TestResult {
    let t = TestDb::new().await;
    t.record_n_at_same_instant(5).await;
    let p1 = activity::page(&t.app, Filter::default(), None, 2).await?;
    assert!(p1.next.is_some());
    let p2 = activity::page(&t.app, Filter::default(), p1.next, 2).await?;
    assert!(p2.next.is_some());
    let p3 = activity::page(&t.app, Filter::default(), p2.next, 2).await?;
    assert_eq!((p1.rows.len(), p2.rows.len(), p3.rows.len()), (2, 2, 1));
    let all: Vec<_> = [p1.rows, p2.rows, p3.rows].concat();
    let ids: HashSet<_> = all.iter().map(|r| r.id).collect();
    assert_eq!(ids.len(), 5);
    assert!(
        all.windows(2).all(|w| w[0].id > w[1].id),
        "ids must fall: {:?}",
        all.iter().map(|r| r.id).collect::<Vec<_>>()
    );
    assert!(p3.next.is_none());
    Ok(())
}

/// A page that ends exactly on the last line has no `next` (the extra row decides, not the count),
/// and an empty log is an empty page.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn last_page_has_no_next_and_empty_log_is_empty() -> TestResult {
    let t = TestDb::new().await;
    let empty = activity::page(&t.app, Filter::default(), None, 50).await?;
    assert!(empty.rows.is_empty() && empty.next.is_none());

    t.record_n_at_same_instant(4).await;
    let exact = activity::page(&t.app, Filter::default(), None, 4).await?;
    assert_eq!(exact.rows.len(), 4);
    assert!(
        exact.next.is_none(),
        "exactly one full page is the last page"
    );
    let one_short = activity::page(&t.app, Filter::default(), None, 3).await?;
    let rest = activity::page(&t.app, Filter::default(), one_short.next, 3).await?;
    assert_eq!(rest.rows.len(), 1);
    assert!(rest.next.is_none());
    Ok(())
}

/// Lines recorded between two page reads never disturb the pages already being read: a new line
/// is newer than every cursor, so it belongs to a fresh first page.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn new_lines_do_not_shift_a_page_being_read() -> TestResult {
    let t = TestDb::new().await;
    t.insert_lines_at(4, "2026-12-01T10:00:00Z", "admin.signed_in", "person")
        .await;
    let first = activity::page(&t.app, Filter::default(), None, 2).await?;
    t.record_n(3).await;
    let second = activity::page(&t.app, Filter::default(), first.next, 2).await?;
    let seen: HashSet<_> = first
        .rows
        .iter()
        .chain(&second.rows)
        .map(|r| r.id)
        .collect();
    assert_eq!(seen.len(), 4, "the four old lines, each once");
    assert!(second.next.is_none());
    Ok(())
}

/// Colony's own audit entries (no actor kind) are not activity lines and never appear.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn colony_audit_entries_are_not_in_the_activity_pages() -> TestResult {
    let t = TestDb::new().await;
    let audit = AuditService::new(t.app.clone());
    for _ in 0..3 {
        audit
            .log(NewAuditEntry {
                community_id: CommunityId::from_uuid(SS_COMMUNITY_ID),
                action: AuditAction::EventCreated,
                actor_pubkey: None,
                object_id: None,
                detail: json!({}),
            })
            .await?;
    }
    t.record_sample().await;
    let page = activity::page(&t.app, Filter::default(), None, 50).await?;
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].action, "admin.signed_in");
    Ok(())
}

/// Filters by who, what and period, alone and together, and a filter that matches nothing.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn filters_by_who_what_and_period() -> TestResult {
    let t = TestDb::new().await;
    t.insert_lines_at(2, "2026-12-01T08:00:00Z", "admin.signed_in", "person")
        .await;
    t.insert_lines_at(3, "2026-12-02T08:00:00Z", "agents.home_set", "agent")
        .await;
    t.insert_lines_at(4, "2026-12-03T08:00:00Z", "connection.healthy", "system")
        .await;
    t.insert_lines_at(1, "2026-12-04T08:00:00Z", "admin.signed_in", "person")
        .await;
    let at = |text: &str| Some(text.parse::<chrono::DateTime<chrono::Utc>>().unwrap());
    let count = |filter: Filter| {
        let pool = t.app.clone();
        async move {
            activity::page(&pool, filter, None, 200)
                .await
                .unwrap()
                .rows
                .len()
        }
    };

    assert_eq!(count(Filter::default()).await, 10);
    assert_eq!(
        count(Filter {
            who: Some(ActorRef::Person(t.owner_admin)),
            ..Filter::default()
        })
        .await,
        3
    );
    assert_eq!(
        count(Filter {
            who: Some(ActorRef::Agent("scout".into())),
            ..Filter::default()
        })
        .await,
        3
    );
    assert_eq!(
        count(Filter {
            who: Some(ActorRef::System),
            ..Filter::default()
        })
        .await,
        4
    );
    assert_eq!(
        count(Filter {
            what: Some("admin.signed_in".into()),
            ..Filter::default()
        })
        .await,
        3
    );
    // `from` is inclusive, `to` is exclusive.
    assert_eq!(
        count(Filter {
            from: at("2026-12-02T08:00:00Z"),
            to: at("2026-12-04T08:00:00Z"),
            ..Filter::default()
        })
        .await,
        7
    );
    // Who plus period, and what plus who.
    assert_eq!(
        count(Filter {
            who: Some(ActorRef::Person(t.owner_admin)),
            from: at("2026-12-03T00:00:00Z"),
            ..Filter::default()
        })
        .await,
        1
    );
    assert_eq!(
        count(Filter {
            who: Some(ActorRef::System),
            what: Some("admin.signed_in".into()),
            ..Filter::default()
        })
        .await,
        0
    );
    // Someone else's id matches nothing.
    assert_eq!(
        count(Filter {
            who: Some(ActorRef::Person(uuid::Uuid::new_v4())),
            ..Filter::default()
        })
        .await,
        0
    );
    Ok(())
}

/// A filtered query pages with the same cursor rules (here: who, two per page, ties at one instant).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn filtered_pages_never_repeat_or_skip() -> TestResult {
    let t = TestDb::new().await;
    t.insert_lines_at(3, "2026-12-01T08:00:00Z", "admin.signed_in", "person")
        .await;
    t.insert_lines_at(3, "2026-12-01T08:00:00Z", "agents.home_set", "agent")
        .await;
    t.insert_lines_at(2, "2026-12-01T08:00:00Z", "admin.signed_in", "person")
        .await;
    let filter = Filter {
        who: Some(ActorRef::Person(t.owner_admin)),
        ..Filter::default()
    };
    let mut seen = Vec::new();
    let mut cursor: Option<Cursor> = None;
    loop {
        let page = activity::page(&t.app, filter.clone(), cursor, 2).await?;
        seen.extend(page.rows.iter().map(|r| r.id));
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen.len(), 5);
    assert_eq!(seen.iter().collect::<HashSet<_>>().len(), 5);
    assert!(seen.windows(2).all(|w| w[0] > w[1]));
    Ok(())
}

/// A person's, an agent's and the system's lines keep their own columns (and the agent its owner).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn actor_columns_are_stored_per_kind() -> TestResult {
    let t = TestDb::new().await;
    t.record_n(3).await;
    let rows = activity::page(&t.app, Filter::default(), None, 10)
        .await?
        .rows;
    let by_kind = |kind: &str| rows.iter().find(|r| r.actor.kind == kind).unwrap().clone();
    let person = by_kind("person");
    assert_eq!(person.actor.id, Some(t.owner_admin.to_string()));
    assert_eq!(person.actor.owner_admin_id, None);
    let agent = by_kind("agent");
    assert_eq!(agent.actor.id.as_deref(), Some("scout"));
    assert_eq!(agent.actor.owner_admin_id, Some(t.owner_admin));
    let system = by_kind("system");
    assert_eq!((system.actor.id, system.actor.owner_admin_id), (None, None));
    assert_eq!(person.target, Target::new("admin", t.owner_admin));
    assert_eq!(person.details, json!({"note": "sample"}));
    Ok(())
}

/// Guard: the CHECK constraint. A line must carry the columns its actor kind needs, and a
/// Colony entry carries none.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn activity_columns_are_all_or_nothing() {
    let t = TestDb::new().await;
    let insert = |kind: Option<&'static str>,
                  actor_id: Option<&'static str>,
                  owner: Option<uuid::Uuid>,
                  target: Option<&'static str>| {
        let pool = t.owner.clone();
        async move {
            sqlx::query(
                "INSERT INTO audit_log (community_id, seq, hash, action, created_at, \
                     actor_kind, actor_id, owner_admin_id, target_kind, target_id) \
                 SELECT $1, coalesce(max(seq), 0) + 1, sha256(convert_to(gen_random_uuid()::text, 'UTF8')), \
                        'x', now(), $2, $3, $4, $5, $5 FROM audit_log WHERE community_id = $1",
            )
            .bind(SS_COMMUNITY_ID)
            .bind(kind)
            .bind(actor_id)
            .bind(owner)
            .bind(target)
            .execute(&pool)
            .await
        }
    };
    let owner = Some(uuid::Uuid::new_v4());
    // Good shapes.
    insert(Some("person"), Some("a"), None, Some("t"))
        .await
        .unwrap();
    insert(Some("agent"), Some("scout"), owner, Some("t"))
        .await
        .unwrap();
    insert(Some("system"), None, None, Some("t")).await.unwrap();
    insert(None, None, None, None).await.unwrap();
    // Bad shapes.
    for (name, result) in [
        (
            "agent without an owner",
            insert(Some("agent"), Some("scout"), None, Some("t")).await,
        ),
        (
            "person with an owner",
            insert(Some("person"), Some("a"), owner, Some("t")).await,
        ),
        (
            "person without an id",
            insert(Some("person"), None, None, Some("t")).await,
        ),
        (
            "system with an id",
            insert(Some("system"), Some("a"), None, Some("t")).await,
        ),
        (
            "unknown kind",
            insert(Some("robot"), Some("a"), None, Some("t")).await,
        ),
        (
            "line without a target",
            insert(Some("person"), Some("a"), None, None).await,
        ),
        (
            "target without an actor",
            insert(None, None, None, Some("t")).await,
        ),
    ] {
        let err = result.expect_err(name);
        assert!(
            err.to_string().contains("audit_log_activity_columns"),
            "{name}: {err}"
        );
    }
}

/// Guard: `record` accepts only the listed actions, and a refused line writes nothing.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn record_refuses_an_unknown_action() {
    let t = TestDb::new().await;
    let mut tx = t.app.begin().await.unwrap();
    let err = activity::record(
        &mut tx,
        Entry {
            actor: Actor::system(),
            action: "admin.signed_inn",
            target: Target::new("admin", "x"),
            details: json!({}),
        },
    )
    .await
    .unwrap_err();
    assert!(
        matches!(err, activity::ActivityError::UnknownAction(_)),
        "{err}"
    );
    tx.commit().await.unwrap();
    assert_eq!(t.activity_count().await, 0);
}

/// Every Phase 1 action can be recorded (so a list entry cannot be a typo that the column rejects).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn every_phase_one_action_records() {
    let t = TestDb::new().await;
    let mut tx = t.app.begin().await.unwrap();
    for action in activity::ACTIONS {
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(t.owner_admin),
                action,
                target: Target::new("admin", t.owner_admin),
                details: json!({}),
            },
        )
        .await
        .unwrap_or_else(|e| panic!("{action}: {e}"));
    }
    tx.commit().await.unwrap();
    assert_eq!(t.activity_count().await, activity::ACTIONS.len() as i64);
}

/// Guard: the line is written in the caller's transaction. Rolling the caller back removes it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_rolled_back_change_leaves_no_line() {
    let t = TestDb::new().await;
    let mut tx = t.app.begin().await.unwrap();
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(t.owner_admin),
            action: "admin.signed_in",
            target: Target::new("admin", t.owner_admin),
            details: json!({}),
        },
    )
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(t.activity_count().await, 0);
    // And the chain is still a chain: the next line is entry 1 again.
    t.record_sample().await;
    assert_eq!(
        buzz_audit::verify_chain(&t.app, SS_COMMUNITY_ID)
            .await
            .unwrap(),
        1
    );
}

/// Guard: the hash chain keeps verifying after twenty lines through the real write path.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn hash_chain_still_verifies() {
    let t = TestDb::new().await;
    t.record_n(20).await;
    let verified = buzz_audit::verify_chain(&t.app, SS_COMMUNITY_ID).await;
    assert!(verified.is_ok(), "{verified:?}");
    assert_eq!(verified.unwrap(), 20);
}

/// Colony entries and activity lines share one chain, one lock and one verifier.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn colony_entries_and_activity_lines_share_one_chain() {
    let t = TestDb::new().await;
    let audit = AuditService::new(t.app.clone());
    let colony = || NewAuditEntry {
        community_id: CommunityId::from_uuid(SS_COMMUNITY_ID),
        action: AuditAction::MediaUploaded,
        actor_pubkey: Some(vec![7; 32]),
        object_id: Some("blob".into()),
        detail: json!({"size": 3}),
    };
    audit.log(colony()).await.unwrap();
    t.record_n(2).await;
    audit.log(colony()).await.unwrap();
    t.record_n(1).await;
    assert_eq!(
        buzz_audit::verify_chain(&t.app, SS_COMMUNITY_ID)
            .await
            .unwrap(),
        5
    );
    // The service reads activity rows back too (it parses their dotted action names).
    let entries = audit
        .get_entries(CommunityId::from_uuid(SS_COMMUNITY_ID), 1, 10)
        .await
        .unwrap();
    assert_eq!(entries.len(), 5);
    assert_eq!(entries[1].action.as_str(), "admin.signed_in");
    assert!(entries[0].activity.is_none() && entries[1].activity.is_some());
}

/// Guard: the chain lock. Sixteen lines recorded at once get sixteen distinct, gap-free sequence
/// numbers and a chain that verifies; without the lock two would claim the same seq.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn concurrent_lines_keep_the_chain() {
    let t = TestDb::new().await;
    let mut tasks = Vec::new();
    for _ in 0..16 {
        let pool = t.app.clone();
        let admin = t.owner_admin;
        tasks.push(tokio::spawn(async move {
            let mut tx = pool.begin().await.unwrap();
            activity::record(
                &mut tx,
                Entry {
                    actor: Actor::admin(admin),
                    action: "admin.signed_in",
                    target: Target::new("admin", admin),
                    details: json!({}),
                },
            )
            .await
            .unwrap();
            tx.commit().await.unwrap();
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
    let seqs: Vec<i64> = sqlx::query_scalar("SELECT seq FROM audit_log ORDER BY seq")
        .fetch_all(&t.owner)
        .await
        .unwrap();
    assert_eq!(seqs, (1..=16).collect::<Vec<_>>());
    assert_eq!(
        buzz_audit::verify_chain(&t.app, SS_COMMUNITY_ID)
            .await
            .unwrap(),
        16
    );
}

/// Guard: the activity columns are in the hash. A line edited behind the triggers' back (a
/// superuser turning them off) is caught by `verify_chain`, whichever column was changed.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn editing_an_activity_column_breaks_the_chain() {
    for (column, value) in [
        ("actor_kind", "'system'"),
        ("actor_id", "'someone-else'"),
        ("owner_admin_id", "gen_random_uuid()"),
        ("target_kind", "'computer'"),
        ("target_id", "'other'"),
        ("action", "'admin.signed_out'"),
        ("detail", "'{\"forged\": true}'::jsonb"),
    ] {
        let t = TestDb::new().await;
        t.record_n(5).await;
        // Row 2 is an agent line, so every column above is a real change (and the CHECK holds).
        let mut tx = t.owner.begin().await.unwrap();
        sqlx::raw_sql("ALTER TABLE audit_log DISABLE TRIGGER audit_log_append_only_rows")
            .execute(&mut *tx)
            .await
            .unwrap();
        let changed = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "UPDATE audit_log SET {column} = {value} WHERE seq = 2"
        )))
        .execute(&mut *tx)
        .await;
        match changed {
            Ok(_) => {}
            // `actor_kind = 'system'` on an agent row trips the CHECK: that is also a refusal.
            Err(e) if column == "actor_kind" => {
                assert!(e.to_string().contains("audit_log_activity_columns"), "{e}");
                continue;
            }
            Err(e) => panic!("{column}: {e}"),
        }
        tx.commit().await.unwrap();
        let verified = buzz_audit::verify_chain(&t.app, SS_COMMUNITY_ID).await;
        assert!(
            matches!(verified, Err(AuditError::HashMismatch { seq: 2 })),
            "{column}: {verified:?}"
        );
    }
}

/// Removing a line behind the triggers' back leaves a gap in `seq`, which `verify_chain` reports.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn removing_a_line_breaks_the_chain() {
    let t = TestDb::new().await;
    t.record_n(5).await;
    let mut tx = t.owner.begin().await.unwrap();
    sqlx::raw_sql("ALTER TABLE audit_log DISABLE TRIGGER audit_log_append_only_rows")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("DELETE FROM audit_log WHERE seq = 3")
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let verified = buzz_audit::verify_chain(&t.app, SS_COMMUNITY_ID).await;
    assert!(
        matches!(verified, Err(AuditError::ChainViolation { seq: 4 })),
        "{verified:?}"
    );
}

// ---- HTTP ---------------------------------------------------------------------------------

async fn get(t: &TestDb, permissions: Option<&[Permission]>, uri: &str) -> (StatusCode, Value) {
    let mut app = activity::router(t.app.clone());
    if let Some(permissions) = permissions {
        app = app.layer(Extension(AdminSession::new(
            Actor::admin(t.owner_admin),
            permissions.to_vec(),
        )));
    }
    let request = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// Guard: the route answers 401 with no session and 403 without `ViewActivity`, and never
/// touches the log in either case.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn http_needs_a_session_and_the_permission() {
    let t = TestDb::new().await;
    t.record_sample().await;
    let (status, body) = get(&t, None, "/api/ss/activity").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    let (status, body) = get(&t, Some(&[][..]), "/api/ss/activity").await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["code"], "forbidden");
    let (status, _) = get(
        &t,
        Some(&[Permission::ChangeAgentInstructions][..]),
        "/api/ss/activity",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, body) = get(
        &t,
        Some(&[Permission::ViewActivity][..]),
        "/api/ss/activity",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["rows"].as_array().unwrap().len(), 1);
    assert_eq!(body["next"], Value::Null);
}

/// The route pages with `cursor`, filters with `who`, `what`, `from`, `to`, treats empty
/// parameters as absent (a filter form sends them all), and refuses malformed ones with 400.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn http_pages_filters_and_refuses_bad_input() {
    let t = TestDb::new().await;
    let view: &[Permission] = &[Permission::ViewActivity];
    t.insert_lines_at(60, "2026-12-01T08:00:00Z", "admin.signed_in", "person")
        .await;
    t.insert_lines_at(5, "2026-12-02T08:00:00Z", "agents.home_set", "agent")
        .await;

    let (status, first) = get(
        &t,
        Some(view),
        "/api/ss/activity?who=&what=&from=&to=&cursor=",
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(first["rows"].as_array().unwrap().len(), 50);
    let cursor = first["next"].as_str().expect("a next cursor").to_owned();
    let (status, second) = get(&t, Some(view), &format!("/api/ss/activity?cursor={cursor}")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second["rows"].as_array().unwrap().len(), 15);
    assert_eq!(second["next"], Value::Null);

    let (_, by_agent) = get(&t, Some(view), "/api/ss/activity?who=agent:scout").await;
    assert_eq!(by_agent["rows"].as_array().unwrap().len(), 5);
    let row = &by_agent["rows"][0];
    assert_eq!(row["action"], "agents.home_set");
    assert_eq!(row["actor"]["kind"], "agent");
    assert_eq!(row["actor"]["owner_admin_id"], t.owner_admin.to_string());
    assert_eq!(row["target"]["kind"], "admin");
    assert!(row["at"]
        .as_str()
        .unwrap()
        .starts_with("2026-12-02T08:00:00"));

    let (_, by_what) = get(
        &t,
        Some(view),
        "/api/ss/activity?what=admin.signed_in&to=2026-12-02T00:00:00Z",
    )
    .await;
    assert_eq!(by_what["rows"].as_array().unwrap().len(), 50);
    let person = format!(
        "/api/ss/activity?who=person:{}&from=2026-12-02T00:00:00Z",
        t.owner_admin
    );
    let (_, none) = get(&t, Some(view), &person).await;
    assert_eq!(none["rows"].as_array().unwrap().len(), 0);

    for (uri, code) in [
        ("/api/ss/activity?who=robot:x", "bad_who"),
        ("/api/ss/activity?who=person:nope", "bad_who"),
        ("/api/ss/activity?from=yesterday", "bad_time"),
        ("/api/ss/activity?to=2026-13-45", "bad_time"),
        ("/api/ss/activity?cursor=abc", "bad_cursor"),
    ] {
        let (status, body) = get(&t, Some(view), uri).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(body["code"], code, "{uri}");
    }
}
