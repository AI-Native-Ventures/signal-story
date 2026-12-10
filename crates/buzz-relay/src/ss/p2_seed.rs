//! Seeders for the Phase 2 tables, on [`TestDb`]. Every seeder is one set-based `INSERT ... SELECT`
//! over `generate_series` (no row-at-a-time loop), runs as the owner role, and vacuums and analyses the tables
//! it filled so the planner sees the size a real database would have.
//!
//! Each seeder can be called again: it carries on after the rows it made before (the keys that must
//! be unique come from a counter of the seeded rows). Seeded rows are recognisable (names start
//! with `Seed`, keys with `seed-`, numbers are 11 digits starting 27 for leads and 28 for the stop
//! list) so a test can tell them from rows it made itself.
//!
//! The seeders that hang rows on businesses (`seed_stage_events`, `seed_messages`,
//! `seed_list_items`) need `seed_leads` to have run first and say so when it has not.

use std::time::{Duration, Instant};

use super::test_support::TestDb;

/// What one seeder did.
#[derive(Debug, Clone, Copy)]
pub struct SeedStats {
    /// Rows inserted into the main table the seeder is named after.
    pub rows: u64,
    /// How long it took, including the final VACUUM (ANALYZE).
    pub elapsed: Duration,
}

/// How many items `seed_list_items` puts on one list (the day's list is 30 to 100 offers).
const ITEMS_PER_LIST: i64 = 100;

impl TestDb {
    /// Insert `n` businesses (prospects and leads). 90% are accepted; stages are spread like a
    /// working pipeline (40% not contacted, 20% offer sent, 10% said Build it, 10% preview sent,
    /// 8% opened not paying, 7% paying, 5% lost). Every business has a unique number, Google place
    /// and dedupe key. They belong to one seeded campaign.
    pub async fn seed_leads(&self, n: i64) -> SeedStats {
        let started = Instant::now();
        sqlx::query(
            "INSERT INTO ss_campaigns (name, location, target, budget_cents, created_by) \
             SELECT 'Seed campaign', 'Seedville', 1000000, 0, $1 \
             WHERE NOT EXISTS (SELECT 1 FROM ss_campaigns WHERE name = 'Seed campaign')",
        )
        .bind(self.owner_admin)
        .execute(&self.owner)
        .await
        .expect("seed the campaign");
        let campaign: uuid::Uuid =
            sqlx::query_scalar("SELECT id FROM ss_campaigns WHERE name = 'Seed campaign'")
                .fetch_one(&self.owner)
                .await
                .expect("find the seeded campaign");
        let done: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ss_businesses WHERE dedupe_key LIKE 'seed-lead-%'",
        )
        .fetch_one(&self.owner)
        .await
        .expect("count the seeded leads");

        let rows = sqlx::query(
            "INSERT INTO ss_businesses \
                 (name, contact_name, wa_id, email, website, industry_id, business_type_id, \
                  location, area_key, google_place_id, dedupe_key, rating_hundredths, review_count, \
                  source, campaign_id, fit_score, fit_signals, accepted_at, accepted_by, stage, \
                  stage_changed_at, last_activity_at) \
             SELECT 'Seed Business ' || k, 'Seed Owner ' || k, '27' || lpad(k::text, 9, '0'), \
                    'seed' || k || '@example.test', \
                    CASE WHEN k % 3 = 0 THEN NULL ELSE 'https://seed' || k || '.example.test' END, \
                    'industry-' || (k % 24), 'type-' || (k % 12), 'Seedville', 'area-' || (k % 50), \
                    'seed-place-' || k, 'seed-lead-' || k, (200 + k % 301)::int, (k % 900)::int, \
                    'scout', $2::uuid, \
                    CASE WHEN k % 13 = 0 THEN NULL ELSE ((k * 7919) % 101)::smallint END, \
                    '[\"NO_WEBSITE\"]'::jsonb, \
                    CASE WHEN k % 10 = 0 THEN NULL ELSE now() - (k % 100000) * interval '1 minute' END, \
                    CASE WHEN k % 10 = 0 THEN NULL ELSE $3::uuid END, \
                    CASE WHEN k % 10 = 0 THEN 'not_contacted' \
                         WHEN k % 100 < 40 THEN 'not_contacted' \
                         WHEN k % 100 < 60 THEN 'offer_sent' \
                         WHEN k % 100 < 70 THEN 'said_build_it' \
                         WHEN k % 100 < 80 THEN 'preview_sent' \
                         WHEN k % 100 < 88 THEN 'opened_not_paying' \
                         WHEN k % 100 < 95 THEN 'paying' \
                         ELSE 'lost' END, \
                    now() - (k % 200000) * interval '1 minute', \
                    now() - ((k * 7) % 200000) * interval '1 minute' \
             FROM (SELECT $1 + g AS k FROM generate_series(1, $4::bigint) g) s",
        )
        .bind(done)
        .bind(campaign)
        .bind(self.owner_admin)
        .bind(n)
        .execute(&self.owner)
        .await
        .expect("seed the leads")
        .rows_affected();
        self.analyze(&["ss_businesses", "ss_campaigns"]).await;
        SeedStats {
            rows,
            elapsed: started.elapsed(),
        }
    }

    /// Insert `n` stage events, spread over the seeded businesses (the six forward moves, in turn).
    pub async fn seed_stage_events(&self, n: i64) -> SeedStats {
        let started = Instant::now();
        self.require_businesses("seed_stage_events").await;
        let rows = sqlx::query(
            "WITH b AS (SELECT id, row_number() OVER (ORDER BY id) AS rn FROM ss_businesses), \
                  c AS (SELECT count(*) AS n FROM b) \
             INSERT INTO ss_stage_events \
                 (business_id, from_stage, to_stage, at, actor_kind, evidence_kind) \
             SELECT b.id, m.from_stage, m.to_stage, \
                    now() - (g % 2000000) * interval '30 seconds', 'system', 'system' \
             FROM generate_series(1, $1::bigint) g \
             CROSS JOIN c \
             JOIN b ON b.rn = ((g - 1) % c.n) + 1 \
             JOIN (VALUES (0, NULL::text, 'not_contacted'), (1, 'not_contacted', 'offer_sent'), \
                          (2, 'offer_sent', 'said_build_it'), (3, 'said_build_it', 'preview_sent'), \
                          (4, 'preview_sent', 'opened_not_paying'), \
                          (5, 'opened_not_paying', 'paying')) \
                  AS m (k, from_stage, to_stage) ON m.k = g % 6",
        )
        .bind(n)
        .execute(&self.owner)
        .await
        .expect("seed the stage events")
        .rows_affected();
        self.analyze(&["ss_stage_events"]).await;
        SeedStats {
            rows,
            elapsed: started.elapsed(),
        }
    }

    /// Make `threads` threads (one per business that has none yet) and insert `n` messages spread
    /// over every thread that exists, half going out and half coming in. Returns the messages.
    pub async fn seed_messages(&self, threads: i64, n: i64) -> SeedStats {
        let started = Instant::now();
        self.require_businesses("seed_messages").await;
        sqlx::query(
            "INSERT INTO ss_threads (business_id, last_message_at, unanswered, needs_you) \
             SELECT x.id, now() - (x.rn % 100000) * interval '1 minute', x.rn % 20 = 0, x.rn % 50 = 0 \
             FROM (SELECT b.id, row_number() OVER (ORDER BY b.id) AS rn \
                   FROM ss_businesses b \
                   WHERE NOT EXISTS (SELECT 1 FROM ss_threads t WHERE t.business_id = b.id)) x \
             WHERE x.rn <= $1",
        )
        .bind(threads)
        .execute(&self.owner)
        .await
        .expect("seed the threads");
        let rows = sqlx::query(
            "WITH t AS (SELECT id, business_id, row_number() OVER (ORDER BY id) AS rn FROM ss_threads), \
                  c AS (SELECT count(*) AS n FROM t) \
             INSERT INTO ss_messages \
                 (thread_id, business_id, direction, channel, sender_kind, body, created_at) \
             SELECT t.id, t.business_id, \
                    CASE WHEN g % 2 = 0 THEN 'out' ELSE 'in' END, 'whatsapp', \
                    CASE WHEN g % 2 = 0 THEN 'agent' ELSE 'owner' END, \
                    'Seed message ' || g, now() - (g % 3000000) * interval '10 seconds' \
             FROM generate_series(1, $1::bigint) g \
             CROSS JOIN c \
             JOIN t ON t.rn = ((g - 1) % c.n) + 1",
        )
        .bind(n)
        .execute(&self.owner)
        .await
        .expect("seed the messages")
        .rows_affected();
        self.analyze(&["ss_threads", "ss_messages"]).await;
        SeedStats {
            rows,
            elapsed: started.elapsed(),
        }
    }

    /// Insert `n` jobs over the seven agents: 1 in 1,000 queued, 1 in 1,000 running, the rest done.
    pub async fn seed_jobs(&self, n: i64) -> SeedStats {
        let started = Instant::now();
        let done: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ss_agent_jobs WHERE dedupe_key LIKE 'seed-job-%'",
        )
        .fetch_one(&self.owner)
        .await
        .expect("count the seeded jobs");
        let rows = sqlx::query(
            "INSERT INTO ss_agent_jobs \
                 (agent_slug, job_type, status, origin_kind, origin_ref, dedupe_key, attempts, \
                  run_after, claimed_by_computer_id, claim_token_hash, lease_expires_at, \
                  started_at, finished_at, created_at) \
             SELECT (ARRAY['scout', 'messenger', 'designer', 'support', 'success', 'publisher', \
                           'bookkeeper'])[1 + (k % 7)::int], \
                    'seed_job', \
                    CASE k % 1000 WHEN 0 THEN 'queued' WHEN 1 THEN 'running' ELSE 'done' END, \
                    'rule', 'seed', 'seed-job-' || k, \
                    CASE k % 1000 WHEN 0 THEN 0 ELSE 1 END, \
                    now() - (k % 1000000) * interval '1 second', \
                    CASE k % 1000 WHEN 1 THEN gen_random_uuid() END, \
                    CASE k % 1000 WHEN 1 THEN sha256(convert_to(k::text, 'UTF8')) END, \
                    CASE k % 1000 WHEN 1 THEN now() + interval '10 minutes' END, \
                    CASE WHEN k % 1000 = 0 THEN NULL \
                         ELSE now() - (k % 1000000) * interval '1 second' END, \
                    CASE WHEN k % 1000 IN (0, 1) THEN NULL \
                         ELSE now() - (k % 1000000) * interval '1 second' + interval '3 seconds' END, \
                    now() - (k % 1000000) * interval '1 second' \
             FROM (SELECT $1 + g AS k FROM generate_series(1, $2::bigint) g) s",
        )
        .bind(done)
        .bind(n)
        .execute(&self.owner)
        .await
        .expect("seed the jobs")
        .rows_affected();
        self.analyze(&["ss_agent_jobs"]).await;
        SeedStats {
            rows,
            elapsed: started.elapsed(),
        }
    }

    /// Insert `n` active stop list entries (numbers `28` and 9 digits). Each one fires the
    /// write-through trigger, so `whatsapp_suppressions` holds `n` active opt-outs more.
    pub async fn seed_stop_list(&self, n: i64) -> SeedStats {
        let started = Instant::now();
        let done: i64 =
            sqlx::query_scalar("SELECT count(*) FROM ss_stop_list WHERE wa_id LIKE '28%'")
                .fetch_one(&self.owner)
                .await
                .expect("count the seeded stop list entries");
        let rows = sqlx::query(
            "INSERT INTO ss_stop_list \
                 (wa_id, said, reason_kind, source, added_by_kind, created_at) \
             SELECT '28' || lpad(k::text, 9, '0'), 'Stop', 'stop_word', 'inbound', 'owner', \
                    now() - (k % 500000) * interval '1 minute' \
             FROM (SELECT $1 + g AS k FROM generate_series(1, $2::bigint) g) s",
        )
        .bind(done)
        .bind(n)
        .execute(&self.owner)
        .await
        .expect("seed the stop list")
        .rows_affected();
        self.analyze(&["ss_stop_list", "whatsapp_suppressions"])
            .await;
        SeedStats {
            rows,
            elapsed: started.elapsed(),
        }
    }

    /// Insert `n` list items, [`ITEMS_PER_LIST`] to a list (fewer when there are fewer
    /// businesses), on new lists dated from 2027-01-01 for one seeded sending number. Returns the
    /// items.
    pub async fn seed_list_items(&self, n: i64) -> SeedStats {
        let started = Instant::now();
        let businesses = self.require_businesses("seed_list_items").await;
        let per_list = ITEMS_PER_LIST.min(businesses);
        let lists_made: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ss_daily_lists WHERE template_name = 'seed_offer'",
        )
        .fetch_one(&self.owner)
        .await
        .expect("count the seeded lists");
        let new_lists = (n + per_list - 1) / per_list;
        sqlx::query(
            "INSERT INTO ss_daily_lists \
                 (send_date, whatsapp_connection_id, template_name, status) \
             SELECT DATE '2027-01-01' + ($1 + g)::int, '00000000-0000-4000-8000-0000000000a1', \
                    'seed_offer', 'done' \
             FROM generate_series(1, $2::bigint) g",
        )
        .bind(lists_made)
        .bind(new_lists)
        .execute(&self.owner)
        .await
        .expect("seed the lists");
        let rows = sqlx::query(
            "WITH l AS (SELECT id, row_number() OVER (ORDER BY send_date) AS rn \
                        FROM ss_daily_lists WHERE template_name = 'seed_offer'), \
                  b AS (SELECT id, name, row_number() OVER (ORDER BY id) AS rn FROM ss_businesses), \
                  c AS (SELECT count(*) AS n FROM b) \
             INSERT INTO ss_daily_list_items \
                 (list_id, business_id, position, fit_at_prep, why, display_name, state) \
             SELECT l.id, b.id, ((g - 1) % $2)::int + 1, (g % 101)::smallint, 'Seed reason', \
                    b.name, \
                    CASE g % 10 WHEN 0 THEN 'removed' WHEN 1 THEN 'held_by_stop' \
                                WHEN 2 THEN 'queued' WHEN 3 THEN 'queued' ELSE 'sent' END \
             FROM generate_series(1, $1::bigint) g \
             CROSS JOIN c \
             JOIN l ON l.rn = $3 + (g - 1) / $2 + 1 \
             JOIN b ON b.rn = ((g - 1) + $3 * $2) % c.n + 1",
        )
        .bind(n)
        .bind(per_list)
        .bind(lists_made)
        .execute(&self.owner)
        .await
        .expect("seed the list items")
        .rows_affected();
        sqlx::query(
            "UPDATE ss_daily_lists l SET item_count = c.n \
             FROM (SELECT list_id, count(*)::int AS n FROM ss_daily_list_items GROUP BY list_id) c \
             WHERE c.list_id = l.id AND l.template_name = 'seed_offer' AND l.item_count <> c.n",
        )
        .execute(&self.owner)
        .await
        .expect("count the items on each list");
        self.analyze(&["ss_daily_lists", "ss_daily_list_items"])
            .await;
        SeedStats {
            rows,
            elapsed: started.elapsed(),
        }
    }

    /// How many businesses exist; stops the test with a clear message when there are none.
    async fn require_businesses(&self, seeder: &str) -> i64 {
        let count: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_businesses")
            .fetch_one(&self.owner)
            .await
            .expect("count the businesses");
        assert!(
            count > 0,
            "{seeder} needs businesses: call seed_leads first"
        );
        count
    }

    async fn analyze(&self, tables: &[&str]) {
        for table in tables {
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!("VACUUM (ANALYZE) {table}")))
                .execute(&self.owner)
                .await
                .expect("analyze a seeded table");
        }
    }
}
