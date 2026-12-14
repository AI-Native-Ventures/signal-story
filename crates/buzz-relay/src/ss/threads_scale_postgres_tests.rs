//! Speed proofs for threads, the messages index and the Messages API (P2-T25), with
//! `EXPLAIN (ANALYZE, BUFFERS)` plans on seeded data.
//!
//! `SS_SCALE=full` seeds the phase's ten-times size: 300,000 threads and 3,000,000 messages. Without
//! it a small database is seeded so the lane stays fast. Run locally with `BUZZ_TEST_DATABASE_URL`
//! set and `--run-ignored all --no-capture` to read the plans.

use sqlx::PgPool;
use uuid::Uuid;

use super::test_support::TestDb;
use super::threads::{self, ThreadKey, Viewer};

fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

/// EXPLAIN (ANALYZE, BUFFERS) a statement three times (cache warm), print the last plan and return
/// its time. The plan must hold every text in `must` and none in `never`.
async fn explain(
    pool: &PgPool,
    name: &str,
    statement: &str,
    limit_ms: f64,
    must: &[&str],
    never: &[&str],
) -> f64 {
    let mut plan = String::new();
    for _ in 0..3 {
        let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {statement}"
        )))
        .fetch_all(pool)
        .await
        .expect("explain");
        plan = lines.join("\n");
    }
    eprintln!("---- {name}\n{plan}\n");
    // A planner reads a few thousand rows with a sequential scan, rightly. The plan shapes are
    // the ten-times proof, so they are checked at that size; the times are checked at both.
    if scale().0 >= 300_000 {
        for want in must {
            assert!(plan.contains(want), "{name} has no {want}:\n{plan}");
        }
        for bad in never {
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

/// Best of three wall-clock timings of an async call, in milliseconds.
macro_rules! best_of_three_ms {
    ($call:expr) => {{
        let mut best = f64::MAX;
        for _ in 0..3 {
            let started = std::time::Instant::now();
            let _ = $call.await;
            best = best.min(started.elapsed().as_secs_f64() * 1000.0);
        }
        best
    }};
}

/// (threads, messages): ten times launch with `SS_SCALE=full`, a small database otherwise.
fn scale() -> (i64, i64) {
    if std::env::var("SS_SCALE").as_deref() == Ok("full") {
        (300_000, 3_000_000)
    } else {
        (3_000, 30_000)
    }
}

/// One keyset page of one tab as the route asks for it, with an optional campaign.
fn tab_sql(tab: threads::Tab, campaign: Option<Uuid>) -> String {
    let tab_filter = match tab {
        threads::Tab::NeedsYou => "t.needs_you".to_owned(),
        threads::Tab::Entrepreneurs => "t.with_entrepreneur AND NOT t.needs_you".to_owned(),
        threads::Tab::Quiet => {
            "NOT t.needs_you AND NOT t.with_entrepreneur AND t.last_heard_at <= now() - interval '72 hours'"
                .to_owned()
        }
        threads::Tab::Agents => {
            "NOT t.needs_you AND NOT t.with_entrepreneur AND t.last_heard_at > now() - interval '72 hours'"
                .to_owned()
        }
    };
    let campaign_filter =
        campaign.map_or_else(String::new, |id| format!(" AND b.campaign_id = '{id}'"));
    format!(
        "SELECT t.id, b.name, m.body FROM ss_threads t JOIN ss_businesses b ON b.id = t.business_id \
         LEFT JOIN LATERAL (SELECT body FROM ss_messages WHERE thread_id = t.id \
                            ORDER BY created_at DESC, id DESC LIMIT 1) m ON true \
         WHERE {tab_filter}{campaign_filter} ORDER BY t.last_message_at DESC, t.id DESC LIMIT 51"
    )
}

async fn businesses_in(db: &TestDb, campaign: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM ss_businesses WHERE campaign_id = $1")
        .bind(campaign)
        .fetch_one(&db.owner)
        .await
        .unwrap()
}

/// A campaign holding the businesses whose id hashes to `bucket` modulo `modulo`.
async fn campaign_of(db: &TestDb, name: &str, modulo: i64, bucket: i64) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_campaigns (name, location, target, budget_cents, created_by) \
         VALUES ($1, 'Seedville', 1000, 0, $2) RETURNING id",
    )
    .bind(name)
    .bind(db.owner_admin)
    .fetch_one(&db.owner)
    .await
    .expect("make a campaign");
    sqlx::query(
        "UPDATE ss_businesses SET campaign_id = $1 WHERE abs(hashtext(id::text)) % $2 = $3",
    )
    .bind(id)
    .bind(modulo)
    .bind(bucket)
    .execute(&db.owner)
    .await
    .expect("fill the campaign");
    id
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn threads_explain_at_scale() {
    let db = TestDb::new().await;
    let (n_threads, n_messages) = scale();
    let leads = db.seed_leads(n_threads).await;
    let seeded = db.seed_messages(n_threads, n_messages).await;
    eprintln!(
        "seeded {} businesses in {:?}, {} messages in {:?}",
        leads.rows, leads.elapsed, seeded.rows, seeded.elapsed
    );
    // The seeder leaves every thread "heard now" and none with an entrepreneur: spread them like
    // a working inbox (about half quiet, 2% with an entrepreneur).
    sqlx::query(
        "UPDATE ss_threads SET \
             last_heard_at = last_message_at - (abs(hashtext(id::text)) % 200) * interval '1 hour', \
             with_entrepreneur = abs(hashtext(id::text)) % 50 = 1",
    )
    .execute(&db.owner)
    .await
    .unwrap();
    sqlx::query("ANALYZE ss_threads")
        .execute(&db.owner)
        .await
        .unwrap();

    let cutoff = chrono::Utc::now() - chrono::Duration::hours(72);
    let pool = &db.app;
    let mut list_ms = Vec::new();
    for tab in threads::Tab::ALL {
        let ms = best_of_three_ms!(threads::list_tab(pool, tab, cutoff, None, None, 50));
        eprintln!("list first page, tab {}: {ms:.2} ms", tab.as_str());
        list_ms.push(ms);
    }
    let counts_ms = best_of_three_ms!(threads::tab_counts(pool, cutoff, None));
    let counts = threads::tab_counts(pool, cutoff, None).await.unwrap();
    eprintln!("tab counts {counts:?}: {counts_ms:.2} ms");
    assert_eq!(
        counts.iter().sum::<i64>(),
        n_threads,
        "the tabs partition the threads"
    );

    // A deep page: the cursor of the 50th row.
    let (_, next) = threads::list_tab(pool, threads::Tab::Agents, cutoff, None, None, 50)
        .await
        .unwrap();
    let deep_ms = best_of_three_ms!(threads::list_tab(
        pool,
        threads::Tab::Agents,
        cutoff,
        None,
        next,
        50
    ));
    eprintln!("list second page: {deep_ms:.2} ms");

    // One thread, newest page, as an admin reads it.
    let thread_id: Uuid =
        sqlx::query_scalar("SELECT id FROM ss_threads ORDER BY last_message_at DESC LIMIT 1")
            .fetch_one(&db.owner)
            .await
            .unwrap();
    let page_ms = best_of_three_ms!(threads::view_thread(
        pool,
        &Viewer::Admin,
        ThreadKey::Id(thread_id),
        None,
        None
    ));
    eprintln!("thread page (admin): {page_ms:.2} ms");
    explain(
        pool,
        "thread header",
        &format!(
            "SELECT t.id, b.name, c.name FROM ss_threads t JOIN ss_businesses b ON b.id = t.business_id \
             LEFT JOIN ss_campaigns c ON c.id = b.campaign_id WHERE t.id = '{thread_id}'"
        ),
        30.0,
        &[],
        &["Seq Scan on ss_threads"],
    )
    .await;
    explain(
        pool,
        "thread participants",
        &format!("SELECT participant_kind, participant_id FROM ss_thread_participants WHERE thread_id = '{thread_id}'"),
        30.0,
        &[],
        &["Seq Scan on ss_thread_participants"],
    )
    .await;
    explain(
        pool,
        "thread page messages",
        &format!(
            "SELECT id, direction, body, created_at FROM ss_messages WHERE thread_id = '{thread_id}' \
             ORDER BY created_at DESC, id DESC LIMIT 31"
        ),
        30.0,
        &["ss_messages_thread_idx"],
        &["Seq Scan on ss_messages"],
    )
    .await;

    // The plans of every tab's first page and of the second page of Agents.
    for tab in threads::Tab::ALL {
        explain(
            pool,
            &format!("list first page, {}", tab.as_str()),
            &tab_sql(tab, None),
            100.0,
            &[],
            &["Seq Scan on ss_threads", "Seq Scan on ss_messages"],
        )
        .await;
    }
    explain(
        pool,
        "list second page, Agents",
        "SELECT t.id, b.name, m.body FROM ss_threads t JOIN ss_businesses b ON b.id = t.business_id \
         LEFT JOIN LATERAL (SELECT body FROM ss_messages WHERE thread_id = t.id \
                            ORDER BY created_at DESC, id DESC LIMIT 1) m ON true \
         WHERE NOT t.needs_you AND NOT t.with_entrepreneur \
           AND t.last_heard_at > now() - interval '72 hours' \
           AND (t.last_message_at, t.id) < (now() - interval '2 days', '00000000-0000-0000-0000-000000000000') \
         ORDER BY t.last_message_at DESC, t.id DESC LIMIT 51",
        100.0,
        &[],
        &["Seq Scan on ss_threads"],
    )
    .await;
    // The four counts are one pass; the target is 100 ms at ten times launch.
    let counts_plan_ms = explain(
        pool,
        "tab counts, one grouped query",
        "SELECT count(*) FILTER (WHERE needs_you), \
                count(*) FILTER (WHERE NOT needs_you AND with_entrepreneur), \
                count(*) FILTER (WHERE NOT needs_you AND NOT with_entrepreneur \
                                 AND last_heard_at <= now() - interval '72 hours'), \
                count(*) FILTER (WHERE NOT needs_you AND NOT with_entrepreneur \
                                 AND last_heard_at > now() - interval '72 hours') \
         FROM ss_threads",
        100.0,
        &[],
        &[],
    )
    .await;

    // ---- the campaign filter ----------------------------------------------------------------
    // Three campaigns: 0.1% of the businesses, 10% and the rest (the seeded campaign). With a
    // small campaign a page must not walk a tab's index to its end with a business probe per row.
    let small = campaign_of(&db, "Small", 1000, 0).await;
    let medium = campaign_of(&db, "Medium", 10, 1).await;
    sqlx::query("ANALYZE ss_businesses")
        .execute(&db.owner)
        .await
        .unwrap();
    let (n_small, n_medium) = (
        businesses_in(&db, small).await,
        businesses_in(&db, medium).await,
    );
    eprintln!("campaigns: small {n_small} businesses, medium {n_medium}");
    let mut campaign_ms: Vec<(String, f64)> = Vec::new();
    for (name, campaign) in [("small", small), ("medium", medium)] {
        for tab in threads::Tab::ALL {
            let ms = best_of_three_ms!(threads::list_tab(
                pool,
                tab,
                cutoff,
                Some(campaign),
                None,
                50
            ));
            eprintln!(
                "list first page, tab {}, campaign {name}: {ms:.2} ms",
                tab.as_str()
            );
            campaign_ms.push((format!("{} / {name}", tab.as_str()), ms));
            explain(
                pool,
                &format!("list first page, {}, campaign {name}", tab.as_str()),
                &tab_sql(tab, Some(campaign)),
                100.0,
                &[],
                &["Seq Scan on ss_threads", "Seq Scan on ss_messages"],
            )
            .await;
        }
        let ms = best_of_three_ms!(threads::tab_counts(pool, cutoff, Some(campaign)));
        eprintln!("tab counts, campaign {name}: {ms:.2} ms");
        campaign_ms.push((format!("counts / {name}"), ms));
    }

    // ---- a rare Quiet tab: the worst case for the index Quiet and Agents share ----------------
    // Almost every owner was heard from an hour ago; one in 500 has been silent for 200 hours.
    sqlx::query(
        "UPDATE ss_threads SET last_heard_at = \
             now() - CASE WHEN abs(hashtext(id::text)) % 500 = 0 THEN 200 ELSE 1 END * interval '1 hour'",
    )
    .execute(&db.owner)
    .await
    .unwrap();
    sqlx::query("VACUUM (ANALYZE) ss_threads")
        .execute(&db.owner)
        .await
        .unwrap();
    let rare_quiet_ms = best_of_three_ms!(threads::list_tab(
        pool,
        threads::Tab::Quiet,
        cutoff,
        None,
        None,
        50
    ));
    eprintln!("list first page, rare Quiet tab: {rare_quiet_ms:.2} ms");
    explain(
        pool,
        "list first page, rare Quiet tab",
        &tab_sql(threads::Tab::Quiet, None),
        100.0,
        &[],
        &["Seq Scan on ss_threads", "Seq Scan on ss_messages"],
    )
    .await;
    let rare_quiet_campaign_ms = best_of_three_ms!(threads::list_tab(
        pool,
        threads::Tab::Quiet,
        cutoff,
        Some(small),
        None,
        50
    ));
    eprintln!("list first page, rare Quiet tab, small campaign: {rare_quiet_campaign_ms:.2} ms");
    explain(
        pool,
        "list first page, rare Quiet tab, small campaign",
        &tab_sql(threads::Tab::Quiet, Some(small)),
        100.0,
        &[],
        &["Seq Scan on ss_threads", "Seq Scan on ss_messages"],
    )
    .await;

    eprintln!(
        "TIMES at {n_threads} threads / {n_messages} messages: list {list_ms:.1?} ms, \
         second page {deep_ms:.2} ms, counts {counts_ms:.2} ms (plan {counts_plan_ms:.2} ms), \
         thread page {page_ms:.2} ms, campaign pages {campaign_ms:.1?}, rare Quiet {rare_quiet_ms:.2} ms, \
         rare Quiet in the small campaign {rare_quiet_campaign_ms:.2} ms"
    );
    for ms in &list_ms {
        let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
        assert!(
            *ms < time_bar,
            "a list page took {ms} ms (bar {time_bar} ms)"
        );
    }
    for (what, ms) in &campaign_ms {
        // The counts are one pass (the 100 ms target); a campaign page is a keyset page.
        let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
        assert!(*ms < time_bar, "{what} took {ms} ms (bar {time_bar} ms)");
    }
    let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
    assert!(
        rare_quiet_ms < time_bar,
        "the rare Quiet tab took {rare_quiet_ms} ms (bar {time_bar} ms)"
    );
    assert!(
        rare_quiet_campaign_ms < time_bar,
        "the rare Quiet tab in a small campaign took {rare_quiet_campaign_ms} ms (bar {time_bar} ms)"
    );
    let time_bar = crate::ss::perf_bar::time_bar_ms(30.0);
    assert!(
        page_ms < time_bar,
        "the thread page took {page_ms} ms (bar {time_bar} ms)"
    );
    // The thread counts: the report's own target of 100 ms.
    let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
    assert!(
        counts_ms < time_bar,
        "the counts took {counts_ms} ms (bar {time_bar} ms)"
    );
    assert!(
        counts_plan_ms < time_bar,
        "the counts plan took {counts_plan_ms} ms (bar {time_bar} ms)"
    );
}
