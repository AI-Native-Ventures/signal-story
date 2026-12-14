//! Speed proofs for the Sending numbers and Messages settings routes (P2-T30, fix round 1).
//!
//! `SS_SCALE=full` seeds the phase's ten-times size: 3,000,000 rows in `whatsapp_messages` (the
//! "sent today" count reads this table), 20 sending numbers and 500 templates. Without it a small
//! database is seeded so the lane stays fast. Run locally with `BUZZ_TEST_DATABASE_URL` set and
//! `--run-ignored all --no-capture` to read the plans.

use std::time::{Duration, Instant};

use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::settings_messaging_postgres_tests::{connection, Harness};

/// True at the phase's ten-times size (`SS_SCALE=full`).
fn full_size() -> bool {
    std::env::var("SS_SCALE").as_deref() == Ok("full")
}

/// Shared buffers the count may touch at the default small scale (30,000 messages, 3 numbers);
/// not applied at live size, where the count legitimately reads a thousand pages.
/// Measured: 16 buffers with the per-number index on this Mac, 8 with the other day index on CI.
/// The ceiling is 64, four times the larger figure: it passes whichever equivalent index the
/// planner picks, and fails a plan that reads the table (30,000 rows are about 300 pages).
const SMALL_SCALE_BUFFER_CEILING: u64 = 64;

/// True when the plan reads `whatsapp_messages` through an index: an Index Scan or Index Only Scan
/// on it, or a Bitmap Heap Scan on it fed by a Bitmap Index Scan.
fn reads_table_by_index(plan: &str) -> bool {
    plan.lines().any(|line| {
        (line.contains("Index Scan using ") || line.contains("Index Only Scan using "))
            && line.contains(" on whatsapp_messages")
    }) || (plan.contains("Bitmap Heap Scan on whatsapp_messages")
        && plan.contains("Bitmap Index Scan on "))
}

/// Shared buffers (hit plus read) of the whole plan: the first `Buffers:` line is the top node's.
fn plan_buffers(plan: &str) -> u64 {
    let line = plan
        .lines()
        .find_map(|l| l.trim().strip_prefix("Buffers: shared "))
        .unwrap_or_else(|| panic!("no Buffers line in plan:\n{plan}"));
    line.split(' ')
        .filter_map(|part| part.split_once('='))
        .filter(|(kind, _)| matches!(*kind, "hit" | "read"))
        .filter_map(|(_, n)| n.parse::<u64>().ok())
        .sum()
}

/// (messages, numbers, templates).
fn sizes() -> (i64, u32, i64) {
    if full_size() {
        (3_000_000, 20, 500)
    } else {
        (30_000, 3, 50)
    }
}

/// The wall time of the slowest of `runs` calls of `call`.
macro_rules! slowest_of {
    ($runs:expr, $call:expr) => {{
        let mut slowest = Duration::ZERO;
        for _ in 0..$runs {
            let started = Instant::now();
            let response = $call.await;
            slowest = slowest.max(started.elapsed());
            assert!(
                response.status() < 300,
                "{} answered {}: {}",
                stringify!($call),
                response.status(),
                response.text()
            );
        }
        slowest
    }};
}

async fn seed_messages(pool: &PgPool, connections: &[Uuid], n: i64) -> Duration {
    let started = Instant::now();
    sqlx::query(
        "INSERT INTO whatsapp_contacts (community_id, wa_id) VALUES ($1, '27820000003') \
         ON CONFLICT DO NOTHING",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .execute(pool)
    .await
    .expect("insert the contact");
    // Two in five are new chats, spread over a year and over the day, so a few thousand fall on
    // today: far more than a number's daily cap allows, which is the worst case for the count.
    sqlx::query(
        "INSERT INTO whatsapp_messages \
             (community_id, id, wa_id, direction, kind, state, new_chat, sent_at, connection_id) \
         SELECT $1, gen_random_uuid(), '27820000003', 'out', 'template', \
                CASE WHEN g % 50 = 0 THEN 'failed' ELSE 'sent' END, \
                g % 5 < 2, \
                now() - (g % 365) * interval '1 day' - (g % 86400) * interval '1 second', \
                ($2::uuid[])[1 + (g % cardinality($2::uuid[]))::int] \
         FROM generate_series(1, $3::bigint) g",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(connections)
    .bind(n)
    .execute(pool)
    .await
    .expect("seed the messages");
    sqlx::query("VACUUM (ANALYZE) whatsapp_messages")
        .execute(pool)
        .await
        .expect("analyze the messages");
    started.elapsed()
}

async fn seed_templates(pool: &PgPool, n: i64) {
    sqlx::query(
        "INSERT INTO whatsapp_templates (community_id, name, language, category, status, waba_id) \
         SELECT $1, 'seed_template_' || g, CASE WHEN g % 3 = 0 THEN 'fr' ELSE 'en' END, \
                CASE g % 3 WHEN 0 THEN 'MARKETING' WHEN 1 THEN 'UTILITY' ELSE 'AUTHENTICATION' END, \
                CASE WHEN g % 7 = 0 THEN 'PENDING' ELSE 'APPROVED' END, 'waba-1' \
         FROM generate_series(1, $2::bigint) g",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(n)
    .execute(pool)
    .await
    .expect("seed the templates");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn sending_routes_at_scale() {
    let (messages, numbers, templates) = sizes();
    let t = Harness::new().await;
    let owner = &t.app.db.owner;
    let mut ids = Vec::new();
    for n in 1..=numbers {
        ids.push(connection(owner, n, "Seed brand", "GREEN", 1000).await);
    }
    seed_templates(owner, templates).await;
    let seeded = seed_messages(owner, &ids, messages).await;
    let today: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM whatsapp_messages WHERE new_chat AND sent_at >= now() - interval '1 day'",
    )
    .fetch_one(owner)
    .await
    .unwrap();
    eprintln!(
        "seeded {messages} messages in {seeded:?} ({today} new chats in the last day), \
         {numbers} numbers, {templates} templates"
    );

    // The count behind "sent today", exactly as Colony's function runs it, with its plan.
    let statement = "SELECT connection_id, count(*) AS sent FROM whatsapp_messages \
         WHERE community_id = '5195e000-0000-4000-8000-000000000001' AND new_chat \
           AND sent_at >= date_trunc('day', now() AT TIME ZONE 'Africa/Johannesburg') AT TIME ZONE 'Africa/Johannesburg' \
           AND state <> 'failed' AND connection_id IS NOT NULL \
         GROUP BY connection_id";
    let mut plan = String::new();
    for _ in 0..3 {
        let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {statement}"
        )))
        .fetch_all(&t.app.db.app)
        .await
        .expect("explain");
        plan = lines.join("\n");
    }
    eprintln!("---- sent today, grouped by number\n{plan}\n");
    let plan_ms = plan
        .lines()
        .find_map(|l| l.trim().strip_prefix("Execution Time: "))
        .and_then(|r| r.trim_end_matches(" ms").parse::<f64>().ok())
        .expect("a plan time");
    // Ruling R192: Colony has two day indexes that answer this count equally well
    // (whatsapp_messages_new_chat_day and whatsapp_messages_connection_new_chat_day), and on a few
    // thousand rows the planner's pick between them flips with table statistics. So at the default
    // small scale the check is the access kind (an index scan of the table, never a Seq Scan) and
    // a buffer ceiling. At the live-size seed (SS_SCALE=full) the plan must name one of the two
    // indexes; even there the pick moves with how many rows fall on today.
    assert!(
        !plan.contains("Seq Scan on whatsapp_messages"),
        "the count scans the table:\n{plan}"
    );
    assert!(
        reads_table_by_index(&plan),
        "the count must read whatsapp_messages through an index:\n{plan}"
    );
    if full_size() {
        // Live size: still one of Colony's two day indexes, never the table. Which of the two
        // depends on how many rows fall on today (1,230 early in the Johannesburg day, 5,157
        // later), so both names are accepted; the time bar below is the real limit.
        assert!(
            plan.contains("whatsapp_messages_connection_new_chat_day")
                || plan.contains("whatsapp_messages_new_chat_day"),
            "at live size the count must use a Colony day index:\n{plan}"
        );
    } else {
        let buffers = plan_buffers(&plan);
        // The seed spreads messages over time, so how many fall on today's Johannesburg day moves
        // with the hour the test runs (74 rows at 11:40 on CI). An index scan reads about one heap
        // page per matching row, so the ceiling is the base plus two buffers for each row counted.
        // A plan that reads the table (about 300 pages) still fails: the Seq Scan check above
        // catches it at any hour, and the ceiling stays far under 300 until about 120 rows.
        let counted: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT coalesce(sum(sent), 0)::bigint FROM ({statement}) c"
        )))
        .fetch_one(&t.app.db.app)
        .await
        .expect("rows counted today");
        let ceiling = SMALL_SCALE_BUFFER_CEILING + 2 * counted.max(0) as u64;
        assert!(
            buffers <= ceiling,
            "the count touched {buffers} buffers (ceiling {ceiling} for {counted} rows today):\n{plan}"
        );
    }
    let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
    assert!(
        plan_ms < time_bar,
        "the count took {plan_ms} ms (bar {time_bar} ms):\n{plan}"
    );

    // Every route, end to end (the router, the permission check, Colony's reads, the writes).
    let url = format!("/api/ss/sending/numbers/{}", ids[0]);
    let mut toggle = 0;
    let get_sending = slowest_of!(5, t.admin.get("/api/ss/sending"));
    let put_number = slowest_of!(5, {
        toggle += 1;
        t.admin.put(&url, json!({"cap": 900 + toggle}))
    });
    let mut window = 0;
    let put_sending = slowest_of!(5, {
        window += 1;
        t.admin.put(
            "/api/ss/sending",
            json!({"windowStart": format!("0{}:00", 8 + window % 2)}),
        )
    });
    let get_messages = slowest_of!(5, t.admin.get("/api/ss/messages/settings"));
    let mut round = 0;
    let put_words = slowest_of!(5, {
        round += 1;
        t.admin.put(
            "/api/ss/messages/settings/stop-words",
            json!({"stopWords": [format!("Unsubscribe {}", "x".repeat(round))]}),
        )
    });
    eprintln!(
        "TIMES at {messages} messages, {numbers} numbers, {templates} templates (slowest of 5): \
         GET sending {get_sending:?}, PUT number {put_number:?}, PUT sending {put_sending:?}, \
         GET messages settings {get_messages:?}, PUT stop words {put_words:?}, count plan {plan_ms:.2} ms"
    );
    for (what, took) in [
        ("GET sending", get_sending),
        ("PUT number", put_number),
        ("PUT sending", put_sending),
        ("GET messages settings", get_messages),
        ("PUT stop words", put_words),
    ] {
        let time_bar = crate::ss::perf_bar::time_bar_ms(1000.0);
        assert!(
            took.as_secs_f64() * 1000.0 < time_bar,
            "{what} took {took:?}, over the one second rule (bar {time_bar} ms)"
        );
    }
}
