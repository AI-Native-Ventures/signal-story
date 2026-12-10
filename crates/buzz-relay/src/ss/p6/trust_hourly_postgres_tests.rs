//! Postgres-backed proofs for the hourly trust summary (P6-T21, ruling R157): the summary is kept in
//! the same transaction as every ledger row, a rebuild gives the same rows, and the Autonomy fold
//! over the summary answers exactly what a fold over the ledger rows answers, at every edge.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name contains `postgres_tests`).

use buzz_db::ss_p6::trust::{self as store, FoldRow, NewLedgerRow};
use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::trust::{record, Outcome, OutcomeKind};
use crate::ss::activity::Actor;
use crate::ss::test_support::TestDb;
use buzz_core::ss::clock::SystemClock;

const KINDS: [&str; 3] = ["daily_list_send", "preview_send", "small_change"];
const OUTCOMES: [&str; 7] = [
    "approved_unchanged",
    "approved_edited",
    "rejected",
    "undone",
    "complaint",
    "auto_approved",
    "spot_checked",
];

fn at(s: &str) -> DateTime<Utc> {
    s.parse().expect("a timestamp")
}

/// A small deterministic generator, so a failure repeats.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % n
    }
}

async fn insert(
    pool: &PgPool,
    kind: &str,
    outcome: &str,
    decided_at: DateTime<Utc>,
    seen_at: Option<DateTime<Utc>>,
    reverses_id: Option<i64>,
) -> i64 {
    let mut conn = pool.acquire().await.unwrap();
    store::insert_ledger(
        &mut conn,
        &NewLedgerRow {
            approval_type: kind,
            approval_id: Some(Uuid::new_v4()),
            outcome,
            actor_kind: "person",
            actor_id: None,
            seen_at,
            decided_at,
            reverses_id,
        },
    )
    .await
    .expect("insert a ledger row")
}

/// Every bucket, in a fixed order, as text (so a missing or extra bucket shows).
async fn buckets(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT format('%s|%s|%s|%s|%s|%s|%s|%s', approval_type, bucket, approvals, auto_approved, \
                changed, undone, complaints, seconds) \
         FROM ss_trust_hourly ORDER BY approval_type, bucket",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

/// A ledger with rows on every edge a fold has, plus a few hundred spread over 45 days.
async fn seed_edges(pool: &PgPool, now: DateTime<Utc>) {
    let mut rng = Lcg(0x5eed);
    let mut instants: Vec<DateTime<Utc>> = Vec::new();
    // Rows exactly on, just before and just after every boundary a fold uses.
    let mut edges = vec![now, now - Duration::days(30), now - Duration::days(7)];
    for base in edges.clone() {
        let hour = at(&base.format("%Y-%m-%dT%H:00:00Z").to_string());
        edges.push(hour);
        edges.push(hour + Duration::hours(1));
    }
    for edge in edges {
        for delta in [
            -3_600_000_000_i64,
            -1_000_000,
            -1,
            0,
            1,
            1_000_000,
            3_600_000_000,
        ] {
            instants.push(edge + Duration::microseconds(delta));
        }
    }
    // Future rows (clock skew) and a spread of ordinary ones.
    instants.push(now + Duration::minutes(5));
    instants.push(now + Duration::days(2));
    for _ in 0..350 {
        let back = rng.next(45 * 86_400) as i64;
        instants
            .push(now - Duration::seconds(back) + Duration::milliseconds(rng.next(1000) as i64));
    }
    let mut last_approval: Option<i64> = None;
    for decided in instants {
        let kind = KINDS[rng.next(3) as usize];
        let outcome = OUTCOMES[rng.next(7) as usize];
        let seen = match rng.next(4) {
            0 => None,
            1 => Some(decided + Duration::seconds(30)), // seen after decided: clamps to 5 seconds
            _ => Some(decided - Duration::seconds(rng.next(900) as i64)),
        };
        let reverses = if outcome == "undone" || outcome == "complaint" {
            last_approval.filter(|_| rng.next(2) == 0)
        } else {
            None
        };
        let id = insert(pool, kind, outcome, decided, seen, reverses).await;
        if reverses.is_none() {
            last_approval = Some(id);
        }
    }
}

fn keys() -> Vec<String> {
    KINDS.iter().map(|k| (*k).to_string()).collect()
}

async fn both(
    pool: &PgPool,
    window_start: DateTime<Utc>,
    week_start: DateTime<Utc>,
    now: DateTime<Utc>,
) -> (Vec<FoldRow>, Vec<FoldRow>) {
    let mut conn = pool.acquire().await.unwrap();
    let mut summary = store::fold(&mut conn, &keys(), window_start, week_start, now)
        .await
        .unwrap();
    let mut direct = store::fold_from_ledger(&mut conn, &keys(), window_start, week_start, now)
        .await
        .unwrap();
    summary.sort_by(|a, b| a.approval_type.cmp(&b.approval_type));
    direct.sort_by(|a, b| a.approval_type.cmp(&b.approval_type));
    (summary, direct)
}

/// Guard: the fold over the summary answers exactly what the fold over the ledger answers, for
/// moments that sit on an hour, between hours and on the edge of the window, for windows of days and
/// windows shorter than an hour, with rows on every edge and in the future.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_summary_fold_equals_the_ledger_fold_at_every_edge() {
    let db = TestDb::new().await;
    let fixed = at("2026-12-10T10:30:15.250Z");
    seed_edges(&db.owner, fixed).await;
    let mut checked = 0;
    let mut nonempty = 0;
    for now in [
        fixed,
        at("2026-12-10T11:00:00Z"),
        at("2026-12-10T10:59:59.999999Z"),
        at("2026-12-10T10:00:00Z"),
        at("2026-12-10T04:17:00Z"),
        fixed - Duration::days(10),
        fixed + Duration::days(3),
    ] {
        for window in [
            Duration::days(30),
            Duration::days(30) + Duration::minutes(7),
            Duration::days(7),
            Duration::days(1),
            Duration::hours(3),
            Duration::minutes(45),
            Duration::minutes(3),
            Duration::zero(),
        ] {
            for week in [
                Duration::days(7),
                Duration::days(7) + Duration::seconds(1),
                Duration::hours(1),
            ] {
                let (summary, direct) = both(&db.owner, now - window, now - week, now).await;
                assert_eq!(summary, direct, "now {now}, window {window}, week {week}");
                checked += 1;
                nonempty += usize::from(!direct.is_empty());
            }
        }
    }
    assert!(
        nonempty > 100,
        "the checks must read real rows ({nonempty} of {checked})"
    );
}

/// Guard: a rebuild gives the same rows the trigger built, and running it again changes nothing.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_rebuild_equals_the_incremental_summary() {
    let db = TestDb::new().await;
    seed_edges(&db.owner, at("2026-12-10T10:30:15Z")).await;
    let incremental = buckets(&db.owner).await;
    assert!(incremental.len() > 100, "{} buckets", incremental.len());

    // The rebuild is an operator repair: it runs as the table owner, not the app role.
    let mut conn = db.owner.acquire().await.unwrap();
    let n = store::rebuild_hourly(&mut conn).await.unwrap();
    assert_eq!(n as usize, incremental.len());
    assert_eq!(
        buckets(&db.owner).await,
        incremental,
        "rebuild equals incremental"
    );
    store::rebuild_hourly(&mut conn).await.unwrap();
    assert_eq!(
        buckets(&db.owner).await,
        incremental,
        "a second rebuild changes nothing"
    );

    // It repairs a summary that drifted (rows lost, rows invented).
    sqlx::query("DELETE FROM ss_trust_hourly WHERE approval_type = 'preview_send'")
        .execute(&db.owner)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO ss_trust_hourly (approval_type, bucket, approvals) VALUES ('small_change', '2001-01-01', 9) \
         ON CONFLICT (approval_type, bucket) DO UPDATE SET approvals = 9",
    )
    .execute(&db.owner)
    .await
    .unwrap();
    store::rebuild_hourly(&mut conn).await.unwrap();
    assert_eq!(buckets(&db.owner).await, incremental);
}

/// Guard: the summary is written in the same transaction as the ledger row, through the same
/// functions `record` uses. A rolled-back outcome leaves neither, a committed one leaves both.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_summary_moves_with_the_ledger_row_in_one_transaction() {
    let db = TestDb::new().await;
    let ada = Actor::system();
    assert!(buckets(&db.owner).await.is_empty());

    let mut tx = db.app.begin().await.unwrap();
    record(
        &mut tx,
        Outcome::new(
            "review_reply",
            Some(Uuid::new_v4()),
            OutcomeKind::Approved,
            ada.clone(),
            &SystemClock,
        ),
    )
    .await
    .unwrap();
    let inside: i64 =
        sqlx::query_scalar("SELECT coalesce(sum(approvals), 0)::bigint FROM ss_trust_hourly")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    assert_eq!(inside, 1, "the caller's own transaction sees the bucket");
    tx.rollback().await.unwrap();
    assert!(
        buckets(&db.owner).await.is_empty(),
        "a rolled back outcome leaves no bucket"
    );

    record(
        &db.app,
        Outcome::new(
            "review_reply",
            Some(Uuid::new_v4()),
            OutcomeKind::Approved,
            ada,
            &SystemClock,
        ),
    )
    .await
    .unwrap();
    let after = buckets(&db.owner).await;
    assert_eq!(after.len(), 1);
    assert!(after[0].starts_with("review_reply|"), "{after:?}");
}

/// The SQLSTATE of a failed statement, or an empty string when it worked.
fn state(result: Result<sqlx::postgres::PgQueryResult, sqlx::Error>) -> String {
    match result {
        Ok(_) => String::new(),
        Err(sqlx::Error::Database(e)) => e.code().map(|c| c.to_string()).unwrap_or_default(),
        Err(other) => format!("{other}"),
    }
}

/// Guard (R166): the app role cannot write the summary, so it cannot drift from the ledger. It can
/// read it, it cannot call the rebuild, and a ledger row it inserts still moves the summary because
/// the trigger function runs as the table owner. Both functions are SECURITY DEFINER with a pinned
/// search_path.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_app_role_cannot_write_the_summary_but_the_ledger_still_moves_it() {
    let db = TestDb::new().await;
    insert(
        &db.owner,
        "review_reply",
        "approved_unchanged",
        at("2026-12-10T10:30:00Z"),
        None,
        None,
    )
    .await;
    let before = buckets(&db.owner).await;
    assert_eq!(before.len(), 1);
    let permission_denied = "42501";

    // As the app role, every direct write is refused and nothing changes.
    for statement in [
        "INSERT INTO ss_trust_hourly (approval_type, bucket, approvals) VALUES ('review_reply', '2001-01-01', 9)",
        "UPDATE ss_trust_hourly SET approvals = approvals + 100",
        "DELETE FROM ss_trust_hourly",
        "TRUNCATE ss_trust_hourly",
    ] {
        assert_eq!(
            state(sqlx::query(statement).execute(&db.app).await),
            permission_denied,
            "{statement}"
        );
    }
    assert_eq!(
        state(
            sqlx::query("SELECT ss_trust_hourly_rebuild()")
                .execute(&db.app)
                .await
        ),
        permission_denied,
        "the app role cannot run the rebuild"
    );
    assert_eq!(
        state(
            sqlx::query("SELECT ss_trust_hourly_add()")
                .execute(&db.app)
                .await
        ),
        permission_denied,
        "the app role cannot call the trigger function"
    );
    assert_eq!(buckets(&db.owner).await, before, "nothing changed");

    // It can read the summary.
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_trust_hourly")
        .fetch_one(&db.app)
        .await
        .unwrap();
    assert_eq!(rows, 1);

    // A ledger row inserted as the app role still moves the summary (the trigger runs as the owner).
    let mut conn = db.app.acquire().await.unwrap();
    store::insert_ledger(
        &mut conn,
        &NewLedgerRow {
            approval_type: "review_reply",
            approval_id: Some(Uuid::new_v4()),
            outcome: "approved_edited",
            actor_kind: "person",
            actor_id: None,
            seen_at: None,
            decided_at: at("2026-12-10T10:45:00Z"),
            reverses_id: None,
        },
    )
    .await
    .expect("the app role may append to the ledger");
    let after: (i64, i64) =
        sqlx::query_as("SELECT sum(approvals)::bigint, sum(changed)::bigint FROM ss_trust_hourly")
            .fetch_one(&db.owner)
            .await
            .unwrap();
    assert_eq!(after, (2, 1));

    // Both functions are SECURITY DEFINER with the search path pinned.
    let pinned: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_proc p \
         WHERE p.proname IN ('ss_trust_hourly_add', 'ss_trust_hourly_rebuild') AND p.prosecdef \
           AND p.proconfig = ARRAY['search_path=pg_catalog, public, pg_temp']",
    )
    .fetch_one(&db.owner)
    .await
    .unwrap();
    assert_eq!(pinned, 2);
}
