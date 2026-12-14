//! Speed proofs for the stop list (P2-T23, fix round 1): every query the screen and the sender use,
//! with `EXPLAIN (ANALYZE, BUFFERS)` plans on seeded data.
//!
//! `SS_SCALE=full` seeds the phase's ten-times size: 100,000 stop list entries, 500,000 clients
//! and 500,000 list items with a tenth of them held by the stop list. Without it a small list is
//! seeded (enough for the planner to prefer the indexes) so the lane stays fast. Run locally with
//! `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all --no-capture` to read the plans.

use futures_util::StreamExt;
use sqlx::PgPool;
use uuid::Uuid;

use super::activity::Actor;
use super::stop_list::{self, contains_any, AddStop, ReasonKind, Source, EXPORT_CHUNK_ROWS};
use super::test_support::TestDb;

fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

/// What a plan must (not) contain.
struct Shape<'a> {
    /// Text the plan has to hold ("Index Only Scan").
    must: &'a [&'a str],
    /// Text the plan must not hold ("Seq Scan on ss_stop_list").
    never: &'a [&'a str],
}

/// Run `EXPLAIN (ANALYZE, BUFFERS)` three times (the first warms the cache), print the last plan,
/// check its shape and its time.
async fn explain(
    pool: &PgPool,
    name: &str,
    statement: &str,
    limit_ms: f64,
    shape: Shape<'_>,
) -> f64 {
    explain_with(pool, name, statement, limit_ms, shape, &[]).await
}

/// [`explain`] after running `prelude` (SET statements) on the same connection.
async fn explain_with(
    pool: &PgPool,
    name: &str,
    statement: &str,
    limit_ms: f64,
    shape: Shape<'_>,
    prelude: &[&str],
) -> f64 {
    let mut conn = pool.acquire().await.expect("connection");
    for set in prelude {
        sqlx::query(sqlx::AssertSqlSafe((*set).to_owned()))
            .execute(&mut *conn)
            .await
            .expect("set");
    }
    let mut plan = String::new();
    for _ in 0..3 {
        let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {statement}"
        )))
        .fetch_all(&mut *conn)
        .await
        .expect("explain");
        plan = lines.join("\n");
    }
    eprintln!("---- {name}\n{plan}\n");
    // A planner reads a few thousand rows with a sequential scan, rightly. The plan shapes are
    // the ten-times proof, so they are checked at that size; the times are checked at both.
    if full_size() {
        for want in shape.must {
            assert!(plan.contains(want), "{name} has no {want}:\n{plan}");
        }
        for bad in shape.never {
            assert!(!plan.contains(bad), "{name} has a {bad}:\n{plan}");
        }
    }
    let ms = execution_ms(&plan);
    let limit_ms = crate::ss::perf_bar::time_bar_ms(limit_ms);
    assert!(
        ms < limit_ms,
        "{name} took {ms} ms (effective bar {limit_ms} ms):\n{plan}"
    );
    ms
}

/// True at the phase's ten-times size (`SS_SCALE=full`).
fn full_size() -> bool {
    std::env::var("SS_SCALE").as_deref() == Ok("full")
}

/// Sizes: (stop list entries, clients, list items).
fn sizes() -> (i64, i64, i64) {
    if full_size() {
        (100_000, 500_000, 500_000)
    } else {
        (3_000, 500, 5_000)
    }
}

fn add_of(number: String, admin: Uuid) -> AddStop {
    AddStop {
        wa_id: number,
        said: "Stop".into(),
        kind: ReasonKind::StopWord,
        source: Source::Inbound,
        business_id: None,
        campaign_id: None,
        actor: Actor::admin(admin),
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn stop_list_explain_at_scale() {
    let db = TestDb::new().await;
    let (entries, leads, items) = sizes();
    let full = entries >= 100_000;
    let stats = db.seed_stop_list(entries).await;
    eprintln!(
        "seeded {} stop list rows in {:?}",
        stats.rows, stats.elapsed
    );
    let seeded = db.seed_leads(leads).await;
    let list_items = db.seed_list_items(items).await;
    eprintln!(
        "seeded {} clients in {:?} and {} list items in {:?}",
        seeded.rows, seeded.elapsed, list_items.rows, list_items.elapsed
    );
    // A live table has been through autovacuum: the statistics are fresh and the visibility map is
    // set, which is what lets a count read the index alone (FREEZE makes the vacuum visit every page at once,
    // as a few autovacuum rounds do on a live table).
    for table in ["ss_stop_list", "ss_daily_list_items", "ss_businesses"] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "VACUUM (FREEZE, ANALYZE) {table}"
        )))
        .execute(&db.owner)
        .await
        .expect("vacuum");
    }
    let held_rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_daily_list_items WHERE state = 'held_by_stop'")
            .fetch_one(&db.owner)
            .await
            .unwrap();
    eprintln!(
        "{held_rows} of {} list items are held by the stop list",
        list_items.rows
    );
    let item_rows = i64::try_from(list_items.rows).unwrap();
    assert!(
        held_rows * 11 >= item_rows && held_rows * 9 <= item_rows,
        "a tenth of the items are held, got {held_rows}"
    );
    let thirty: Vec<String> = (1..=30)
        .map(|k| format!("'28{:09}'", k * (entries / 31).max(1)))
        .collect();

    let contains = explain(
        &db.app,
        "contains_any: 30 numbers",
        &format!(
            "SELECT wa_id FROM ss_stop_list WHERE wa_id = ANY(ARRAY[{}]::text[]) AND removed_at IS NULL",
            thirty.join(", ")
        ),
        5.0,
        Shape {
            must: &["ss_stop_list_active_wa_id_idx"],
            never: &["Seq Scan on ss_stop_list"],
        },
    )
    .await;
    let page = explain(
        &db.app,
        "one page of the list",
        "SELECT s.id, right(s.wa_id, 4), s.said, s.created_at, b.name, c.name \
         FROM ss_stop_list s \
         LEFT JOIN ss_businesses b ON b.id = s.business_id \
         LEFT JOIN ss_campaigns c ON c.id = s.campaign_id \
         WHERE s.removed_at IS NULL \
           AND (s.created_at, s.id) < (now() - interval '1 day', '00000000-0000-0000-0000-000000000000') \
         ORDER BY s.created_at DESC, s.id DESC LIMIT 51",
        50.0,
        Shape {
            must: &["ss_stop_list_active_recent_idx"],
            never: &["Seq Scan on ss_stop_list"],
        },
    )
    .await;
    // T18 promises "the count is index only". A stock Postgres (random_page_cost 4, spinning disk
    // costs) still reads this narrow table sequentially at 100,000 rows, in about 20 ms: the time
    // limit holds either way. With the page costs of an SSD, which managed Postgres ships with
    // (random_page_cost 1.1), the planner reads the partial index alone, which is the promise.
    let counts_default = explain(
        &db.app,
        "the on-list and this-week counts (stock page costs)",
        "SELECT count(*), count(*) FILTER (WHERE created_at >= now() - interval '3 days') \
         FROM ss_stop_list WHERE removed_at IS NULL",
        100.0,
        Shape {
            must: &[],
            never: &[],
        },
    )
    .await;
    let counts = explain_with(
        &db.app,
        "the on-list and this-week counts (SSD page costs)",
        "SELECT count(*), count(*) FILTER (WHERE created_at >= now() - interval '3 days') \
         FROM ss_stop_list WHERE removed_at IS NULL",
        100.0,
        Shape {
            must: &["Index Only Scan using ss_stop_list_active_recent_idx"],
            never: &["Seq Scan on ss_stop_list"],
        },
        &["SET random_page_cost = 1.1"],
    )
    .await;
    eprintln!(
        "counts: {counts_default:.2} ms at stock page costs, {counts:.2} ms with SSD page costs"
    );
    let held = explain(
        &db.app,
        "the held-back count",
        "SELECT count(*) FROM ss_daily_list_items WHERE state = 'held_by_stop'",
        50.0,
        Shape {
            must: &["ss_daily_list_items_held_idx"],
            never: &["Seq Scan on ss_daily_list_items"],
        },
    )
    .await;
    // What the count costs without the index of migration 1132 (every index path switched off),
    // printed so the PR can say why the index is there.
    let without = explain_with(
        &db.app,
        "the held-back count without the index (for the record)",
        "SELECT count(*) FROM ss_daily_list_items WHERE state = 'held_by_stop'",
        5_000.0,
        Shape {
            must: &[],
            never: &[],
        },
        &[
            "SET enable_indexscan = off",
            "SET enable_indexonlyscan = off",
            "SET enable_bitmapscan = off",
            "SET max_parallel_workers_per_gather = 0",
        ],
    )
    .await;
    eprintln!("held-back count: {held:.2} ms with the index, {without:.2} ms without it");
    // One keyset chunk of the export, deep in the list.
    let middle: (chrono::DateTime<chrono::Utc>, Uuid) = sqlx::query_as(
        "SELECT created_at, id FROM ss_stop_list WHERE removed_at IS NULL \
         ORDER BY created_at DESC, id DESC OFFSET $1 LIMIT 1",
    )
    .bind(entries / 2)
    .fetch_one(&db.owner)
    .await
    .unwrap();
    let chunk = explain(
        &db.app,
        "one export chunk, half way down the list",
        &format!(
            "SELECT s.id, s.wa_id, s.created_at, s.reason_kind, s.source, s.said, b.name, c.name \
             FROM ss_stop_list s \
             LEFT JOIN ss_businesses b ON b.id = s.business_id \
             LEFT JOIN ss_campaigns c ON c.id = s.campaign_id \
             WHERE s.removed_at IS NULL AND (s.created_at, s.id) < ('{}'::timestamptz, '{}'::uuid) \
             ORDER BY s.created_at DESC, s.id DESC LIMIT {EXPORT_CHUNK_ROWS}",
            middle.0.to_rfc3339(),
            middle.1
        ),
        100.0,
        Shape {
            must: &["ss_stop_list_active_recent_idx"],
            never: &["Seq Scan on ss_stop_list"],
        },
    )
    .await;

    // The business lookup an add does when the caller does not know the business.
    let lookup = explain(
        &db.app,
        "add: find the business by number",
        "SELECT id, campaign_id FROM ss_businesses WHERE wa_id = '27000000777'",
        5.0,
        Shape {
            must: &["ss_businesses_wa_id_idx"],
            never: &["Seq Scan on ss_businesses"],
        },
    )
    .await;
    // The whole add as the relay runs it, 20 times; each is one transaction (insert, trigger
    // write-through to Colony, thread flag, activity line).
    let admin = db.owner_admin;
    let mut slowest = std::time::Duration::ZERO;
    let mut total = std::time::Duration::ZERO;
    for k in 0..20 {
        let started = std::time::Instant::now();
        let mut tx = db.app.begin().await.unwrap();
        stop_list::add_in_tx(
            &mut tx,
            add_of(format!("+27 (0)83 {:03} {:04}", k, 4000 + k), admin),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        let took = started.elapsed();
        eprintln!("add {k}: {took:?}");
        slowest = slowest.max(took);
        total += took;
    }
    eprintln!(
        "add as called (20 adds): mean {:?}, slowest {:?}",
        total / 20,
        slowest
    );
    let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
    assert!(
        slowest.as_secs_f64() * 1000.0 < time_bar,
        "an add took {slowest:?} (bar {time_bar} ms)"
    );

    // The export, streamed: bounded chunks, every active entry, under the bulk budget.
    let active: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_stop_list WHERE removed_at IS NULL")
            .fetch_one(&db.owner)
            .await
            .unwrap();
    let started = std::time::Instant::now();
    let mut stream = Box::pin(stop_list::export_stream(db.app.clone()));
    let (mut chunks, mut bytes, mut lines, mut biggest) = (0_i64, 0_usize, 0_i64, 0_i64);
    while let Some(next) = stream.next().await {
        let part = next.expect("a chunk");
        chunks += 1;
        bytes += part.len();
        let n = part.iter().filter(|b| **b == b'\n').count() as i64;
        lines += n;
        if chunks > 1 {
            biggest = biggest.max(n);
        }
    }
    let export_took = started.elapsed();
    eprintln!(
        "export streamed: {active} entries in {chunks} chunks (largest {biggest} lines), {bytes} bytes, {export_took:?}"
    );
    assert_eq!(
        lines,
        active + 1,
        "the header plus one line per active entry"
    );
    assert!(
        biggest <= EXPORT_CHUNK_ROWS,
        "no chunk holds more than {EXPORT_CHUNK_ROWS} rows, got {biggest}"
    );
    assert_eq!(
        chunks,
        1 + (active + EXPORT_CHUNK_ROWS - 1) / EXPORT_CHUNK_ROWS
    );
    let time_bar = crate::ss::perf_bar::time_bar_ms(if full { 2_000.0 } else { 1_000.0 });
    assert!(
        export_took.as_secs_f64() * 1000.0 < time_bar,
        "the export took {export_took:?} (bar {time_bar} ms)"
    );

    eprintln!(
        "TIMES at {entries} entries / {} clients / {} items: contains_any {contains:.2} ms, page {page:.2} ms, \
         counts {counts:.2} ms, held {held:.2} ms, export chunk {chunk:.2} ms, business lookup {lookup:.2} ms, \
         add mean {:?} slowest {slowest:?}, export {export_took:?}",
        seeded.rows,
        list_items.rows,
        total / 20,
    );

    // The sender's side: contains_any as called, 30 numbers.
    let mut conn = db.app.acquire().await.unwrap();
    let wanted: Vec<String> = (1..=30)
        .map(|k| format!("28{:09}", k * (entries / 31).max(1)))
        .collect();
    let started = std::time::Instant::now();
    let found = contains_any(&mut conn, &wanted).await.unwrap();
    let called = started.elapsed();
    eprintln!(
        "contains_any as called: {called:?} for {} hits",
        found.len()
    );
    assert_eq!(found.len(), 30);
    let time_bar = crate::ss::perf_bar::time_bar_ms(50.0);
    assert!(
        called.as_secs_f64() * 1000.0 < time_bar,
        "contains_any took {called:?} (bar {time_bar} ms)"
    );
}
