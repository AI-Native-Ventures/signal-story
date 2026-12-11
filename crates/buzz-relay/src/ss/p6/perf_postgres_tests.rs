//! Size checks for the Phase 6 trust page and the stand-in statements (P6-T21, P6-T24).
//!
//! These seed a lot of rows, so they only run when `SS_PERF=1` is set (they return at once
//! otherwise) and, like every test here, only with `--run-ignored`. They print the measured times
//! with `--no-capture` and fail only when a user call passes one second or a bulk call two seconds
//! (the rule for live size). Live numbers expected: about 12,000 ledger rows a month, so 1,500,000
//! rows all inside the 30 day window is 12 times the "ten times" figure.

use std::sync::{Arc, Mutex};
use std::time::{Duration as StdDuration, Instant};

use async_trait::async_trait;
use buzz_core::ss::clock::SystemClock;
use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use super::standin::{
    ApproveOutcome, ApproveRequest, ListSnapshot, OpenApproval, PostsSnapshot, StandInPort,
};
use super::trust::{decide, record, Outcome, OutcomeKind};
use super::Wiring;
use crate::ss::activity::Actor;
use crate::ss::test_support::TestApp;

const LEDGER_ROWS: i64 = 1_500_000;

fn enabled() -> bool {
    std::env::var("SS_PERF").as_deref() == Ok("1")
}

/// Median of several runs, in milliseconds.
async fn median<F, Fut>(label: &str, runs: usize, f: F) -> f64
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    timed(label, runs, f).await.0
}

/// Median and slowest of several runs, in milliseconds.
async fn timed<F, Fut>(label: &str, runs: usize, mut f: F) -> (f64, f64)
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    let mut times = Vec::new();
    for _ in 0..runs {
        let start = Instant::now();
        f().await;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mid = times[times.len() / 2];
    eprintln!(
        "PERF {label}: median {mid:.1} ms of {runs} (min {:.1}, max {:.1})",
        times[0],
        times[times.len() - 1]
    );
    (mid, times[times.len() - 1])
}

/// A port that knows every id it was asked about is open.
struct AllOpen(Mutex<Vec<OpenApproval>>);

#[async_trait]
impl StandInPort for AllOpen {
    async fn open_approvals(
        &self,
        _conn: &mut PgConnection,
        _opened_before: DateTime<Utc>,
    ) -> anyhow::Result<Vec<OpenApproval>> {
        Ok(self.0.lock().unwrap().clone())
    }

    async fn still_open(
        &self,
        _conn: &mut PgConnection,
        approval_ids: &[Uuid],
    ) -> anyhow::Result<Vec<Uuid>> {
        Ok(approval_ids.to_vec())
    }

    async fn list_state(
        &self,
        _conn: &mut PgConnection,
        _date: chrono::NaiveDate,
    ) -> anyhow::Result<Option<ListSnapshot>> {
        Ok(None)
    }

    async fn posts_state(
        &self,
        _conn: &mut PgConnection,
        _due_on: chrono::NaiveDate,
    ) -> anyhow::Result<Option<PostsSnapshot>> {
        Ok(None)
    }

    async fn approve_as_system(
        &self,
        _conn: &mut PgConnection,
        _request: ApproveRequest,
    ) -> anyhow::Result<ApproveOutcome> {
        Ok(ApproveOutcome::AlreadyDecided)
    }
}

#[tokio::test]
#[ignore = "requires Postgres; set SS_PERF=1 to run"]
async fn trust_and_stand_in_at_ten_times_the_size() {
    if !enabled() {
        return;
    }
    let ports = Arc::new(AllOpen(Mutex::new(Vec::new())));
    let t = TestApp::with_wiring(Wiring::system().with_standin_port(ports.clone())).await;
    let owner = &t.db.owner;

    // 1,500,000 ledger rows over the last 30 days, appended in time order, 13 kinds. The summary
    // trigger is off while they go in (1,500,000 upserts would only slow the seeding), then the
    // rebuild builds the summary, which is timed.
    sqlx::raw_sql("ALTER TABLE ss_trust_ledger DISABLE TRIGGER ss_trust_ledger_hourly")
        .execute(owner)
        .await
        .expect("pause the summary trigger");
    sqlx::query(
        "INSERT INTO ss_trust_ledger (approval_type, approval_id, outcome, actor_kind, seen_at, decided_at) \
         SELECT k.key, gen_random_uuid(), \
                CASE WHEN s.r < 0.70 THEN 'approved_unchanged' WHEN s.r < 0.80 THEN 'approved_edited' \
                     WHEN s.r < 0.92 THEN 'auto_approved' ELSE 'rejected' END, \
                CASE WHEN s.r >= 0.80 AND s.r < 0.92 THEN 'system' ELSE 'person' END, \
                CASE WHEN s.r < 0.60 THEN s.d - make_interval(secs => 5 + s.r * 400) END, \
                s.d \
         FROM (SELECT g, random() AS r, \
                      now() - make_interval(secs => ($1 - g) * (30 * 86400.0 / $1)) AS d, \
                      (g % 13) AS k FROM generate_series(1, $1) g) s \
         JOIN (SELECT key, row_number() OVER (ORDER BY position) - 1 AS k FROM ss_approval_types) k \
           ON k.k = s.k \
         ORDER BY s.g",
    )
    .bind(LEDGER_ROWS)
    .execute(owner)
    .await
    .expect("seed the ledger");
    sqlx::raw_sql("ALTER TABLE ss_trust_ledger ENABLE TRIGGER ss_trust_ledger_hourly")
        .execute(owner)
        .await
        .expect("resume the summary trigger");
    let started = Instant::now();
    let buckets: i64 = sqlx::query_scalar("SELECT ss_trust_hourly_rebuild()")
        .fetch_one(owner)
        .await
        .expect("rebuild the summary");
    eprintln!(
        "PERF ss_trust_hourly_rebuild(): {buckets} buckets from 1,500,000 rows in {:.0} ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    sqlx::raw_sql("VACUUM (ANALYZE) ss_trust_ledger, ss_trust_hourly")
        .execute(owner)
        .await
        .expect("vacuum");
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_trust_ledger")
        .fetch_one(owner)
        .await
        .unwrap();
    eprintln!("PERF seeded {rows} ledger rows, all inside the window");

    // The fold alone: its plan, its answer against the ledger's, and its time.
    let keys: Vec<String> =
        sqlx::query_scalar("SELECT key FROM ss_approval_types WHERE NOT always_admin")
            .fetch_all(owner)
            .await
            .unwrap();
    let now = Utc::now();
    let window_start = now - chrono::Duration::days(30);
    let week_start = now - chrono::Duration::days(7);
    {
        let mut conn = t.db.app.acquire().await.unwrap();
        let mut summary =
            buzz_db::ss_p6::trust::fold(&mut conn, &keys, window_start, week_start, now)
                .await
                .unwrap();
        let mut direct = buzz_db::ss_p6::trust::fold_from_ledger(
            &mut conn,
            &keys,
            window_start,
            week_start,
            now,
        )
        .await
        .unwrap();
        summary.sort_by(|a, b| a.approval_type.cmp(&b.approval_type));
        direct.sort_by(|a, b| a.approval_type.cmp(&b.approval_type));
        assert_eq!(
            summary, direct,
            "at 1,500,000 rows the summary fold must equal the ledger fold"
        );
        let _ =
            buzz_db::ss_p6::trust::explain_fold(&mut conn, &keys, window_start, week_start, now)
                .await
                .unwrap();
        let plan =
            buzz_db::ss_p6::trust::explain_fold(&mut conn, &keys, window_start, week_start, now)
                .await
                .unwrap();
        eprintln!(
            "PERF EXPLAIN (ANALYZE, BUFFERS) of the fold:\n{}",
            plan.join("\n")
        );
    }
    let fold_only = median(
        "fold alone (8 kinds, 1,500,000 rows in the window)",
        15,
        || {
            let (app, keys) = (t.db.app.clone(), keys.clone());
            async move {
                let mut c = app.acquire().await.unwrap();
                let rows =
                    buzz_db::ss_p6::trust::fold(&mut c, &keys, window_start, week_start, now)
                        .await
                        .unwrap();
                assert_eq!(rows.len(), 8);
            }
        },
    )
    .await;
    let time_bar = crate::ss::perf_bar::time_bar_ms(50.0);
    assert!(
        fold_only < time_bar,
        "the fold took {fold_only} ms (bar {time_bar} ms)"
    );

    // The whole Autonomy page, through the router and the sign-in layer. The brief's budget is
    // 100 ms for the whole handler, with every row inside the window.
    let _ = t.as_admin(&t.owner_admin).get("/api/ss/trust").await;
    let (page, slowest) = timed("GET /api/ss/trust (whole handler)", 15, || async {
        let res = t.as_admin(&t.owner_admin).get("/api/ss/trust").await;
        assert_eq!(res.status(), 200);
    })
    .await;
    let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
    assert!(
        page < time_bar && slowest < time_bar,
        "the page took {page} ms (slowest {slowest}), over the {time_bar} ms budget"
    );

    // record(): an approval, and an edit that withdraws trust.
    t.db.app.acquire().await.unwrap();
    let ada = Actor::admin(t.owner_admin.id);
    let approved = median("record(approved)", 9, || async {
        record(
            &t.db.app,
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
    })
    .await;
    let edited = median("record(edited, withdraws trust)", 9, || async {
        record(
            &t.db.app,
            Outcome::new(
                "address_buy",
                Some(Uuid::new_v4()),
                OutcomeKind::Edited,
                ada.clone(),
                &SystemClock,
            ),
        )
        .await
        .unwrap();
    })
    .await;
    let decided = median("decide(trusted, writes the auto row)", 9, || async {
        decide(&t.db.app, &SystemClock, "address_buy", Uuid::new_v4())
            .await
            .unwrap();
    })
    .await;
    let time_bar = crate::ss::perf_bar::time_bar_ms(1000.0);
    assert!(
        approved < time_bar && edited < time_bar && decided < time_bar,
        "approved {approved} ms, edited {edited} ms, decided {decided} ms (bar {time_bar} ms)"
    );

    // Stand-in tables at ten times a year: 7,300 runs, 50,000 closed hand-overs, 5,000 open.
    let admin = t.owner_admin.id;
    sqlx::query(
        "INSERT INTO ss_stand_in_runs (kind, due_on, outcome, at) \
         SELECT CASE WHEN g % 2 = 0 THEN 'daily_list' ELSE 'posts' END, \
                date '2000-01-01' + (g / 2), 'auto_approved', now() \
         FROM generate_series(0, 7299) g",
    )
    .execute(owner)
    .await
    .expect("seed the runs");
    sqlx::query(
        "INSERT INTO ss_approval_stand_in (approval_id, stand_in_admin_id, handed_at, closed_at) \
         SELECT gen_random_uuid(), $1, now() - make_interval(mins => g), \
                CASE WHEN g > 5000 THEN now() END \
         FROM generate_series(1, 55000) g",
    )
    .bind(admin)
    .execute(owner)
    .await
    .expect("seed the hand-overs");
    sqlx::raw_sql("VACUUM (ANALYZE) ss_approval_stand_in, ss_stand_in_runs")
        .execute(owner)
        .await
        .unwrap();

    let mut conn = t.db.app.acquire().await.unwrap();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
    let app = t.db.app.clone();
    let claim = median("run_for + recent_runs (7,300 runs)", 9, || {
        let app = app.clone();
        async move {
            let mut c = app.acquire().await.unwrap();
            let _ = buzz_db::ss_p6::standin::run_for(&mut c, "daily_list", day)
                .await
                .unwrap();
            let _ = buzz_db::ss_p6::standin::recent_runs(&mut c, 10)
                .await
                .unwrap();
        }
    })
    .await;
    let open_ids = median("open_handoff_ids(1000) (5,000 open of 55,000)", 9, || {
        let app = app.clone();
        async move {
            let mut c = app.acquire().await.unwrap();
            let ids = buzz_db::ss_p6::standin::open_handoff_ids(&mut c, 1000)
                .await
                .unwrap();
            assert_eq!(ids.len(), 1000);
        }
    })
    .await;
    let ids = buzz_db::ss_p6::standin::open_handoff_ids(&mut conn, 1000)
        .await
        .unwrap();
    let close = median("close_handoffs(1000 ids) (rolled back)", 5, || {
        let (app, ids) = (app.clone(), ids.clone());
        async move {
            let mut c = app.begin().await.unwrap();
            buzz_db::ss_p6::standin::close_handoffs(&mut c, &ids, Utc::now())
                .await
                .unwrap();
            c.rollback().await.unwrap();
        }
    })
    .await;
    // A hand-over of 5,000 approvals at once (the bulk case).
    let fresh: Vec<Uuid> = (0..5000).map(|_| Uuid::new_v4()).collect();
    let hand = median("hand_off(5,000 ids) (rolled back)", 5, || {
        let (app, fresh) = (app.clone(), fresh.clone());
        async move {
            let mut c = app.begin().await.unwrap();
            let done = buzz_db::ss_p6::standin::hand_off(&mut c, &fresh, admin, Utc::now())
                .await
                .unwrap();
            assert_eq!(done.len(), 5000);
            c.rollback().await.unwrap();
        }
    })
    .await;
    let status = median("GET /api/ss/standin (whole handler)", 7, || async {
        let res = t.as_admin(&t.owner_admin).get("/api/ss/standin").await;
        assert_eq!(res.status(), 200);
        assert_eq!(res.json()["handedOver"]["open"], json!(1000));
    })
    .await;
    let time_bar = crate::ss::perf_bar::time_bar_ms(1000.0);
    assert!(
        claim < time_bar && open_ids < time_bar && status < time_bar,
        "claim {claim} ms, open ids {open_ids} ms, status {status} ms (bar {time_bar} ms)"
    );
    let time_bar = crate::ss::perf_bar::time_bar_ms(2000.0);
    assert!(
        close < time_bar && hand < time_bar,
        "close {close} ms, hand {hand} ms (bar {time_bar} ms)"
    );
    let _ = StdDuration::from_secs(0);
}
