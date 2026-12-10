//! Postgres-backed proofs for P6-T22: budgets, schedule windows and `admit`.
//!
//! Every test is `#[ignore = "requires Postgres"]`; the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name contains `postgres_tests`). Test names start with
//! `budgets_` so `cargo nextest run -p buzz-relay -E 'test(/budgets_/)'` finds them.

#[allow(clippy::module_inception)]
mod postgres_tests {
    use chrono::{DateTime, Utc};
    use futures::future::join_all;
    use serde_json::{json, Value};
    use uuid::Uuid;

    use buzz_core::ss::roles::Role;

    use crate::ss::p6::budgets::admit::{self, Admit, Denied};
    use crate::ss::p6::budgets::usage::BOARD_ORDER;
    use crate::ss::test_support::TestApp;

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("test instant")
            .with_timezone(&Utc)
    }

    /// A Thursday, 12:00 in Johannesburg, inside every window that is open on a weekday.
    const NOON: &str = "2026-12-10T10:00:00Z";

    fn biz(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    struct T {
        app: TestApp,
    }

    impl T {
        /// A database with the seven agents at a cap of 100 and the owner admin.
        async fn new() -> Self {
            let app = TestApp::new().await;
            let mut conn = app.db.app.acquire().await.expect("acquire");
            for slug in BOARD_ORDER {
                buzz_db::ss_admins::insert_agent(&mut conn, slug, app.owner_admin.id, 100)
                    .await
                    .expect("insert the agent");
            }
            drop(conn);
            Self { app }
        }

        async fn set_cap(&self, agent: &str, cap: i32) {
            sqlx::query("UPDATE ss_agents SET daily_job_cap = $2 WHERE slug = $1")
                .bind(agent)
                .bind(cap)
                .execute(&self.app.db.app)
                .await
                .expect("set the cap");
        }

        /// One claim in its own transaction, the way a job claim calls it.
        async fn admit_at(&self, agent: &str, business: Uuid, triggered: bool, now: &str) -> Admit {
            let mut tx = self.app.db.app.begin().await.expect("begin");
            let answer = admit::admit(&mut tx, agent, business, triggered, utc(now))
                .await
                .expect("admit decides");
            tx.commit().await.expect("commit");
            answer
        }

        /// Claim as a triggered job at noon on a weekday.
        async fn admit(&self, agent: &str, business: Uuid) -> Admit {
            self.admit_at(agent, business, true, NOON).await
        }

        async fn open_alerts(&self, kind: &str) -> i64 {
            sqlx::query_scalar(
                "SELECT count(*) FROM ss_alerts WHERE kind = $1 AND cleared_at IS NULL",
            )
            .bind(kind)
            .fetch_one(&self.app.db.owner)
            .await
            .expect("count alerts")
        }

        async fn activity(&self, action: &str) -> i64 {
            sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
                .bind(action)
                .fetch_one(&self.app.db.owner)
                .await
                .expect("count activity")
        }

        async fn jobs(&self, agent: &str) -> i64 {
            sqlx::query_scalar(
                "SELECT coalesce(sum(jobs), 0)::bigint FROM ss_agent_usage_daily WHERE agent = $1",
            )
            .bind(agent)
            .fetch_one(&self.app.db.owner)
            .await
            .expect("sum jobs")
        }

        async fn client_jobs(&self, business: Uuid) -> i64 {
            sqlx::query_scalar(
                "SELECT coalesce(sum(jobs), 0)::bigint FROM ss_agent_usage_client_daily \
                 WHERE business_id = $1",
            )
            .bind(business)
            .fetch_one(&self.app.db.owner)
            .await
            .expect("sum client jobs")
        }

        async fn get_budgets(&self) -> Value {
            let res = self
                .app
                .as_admin(&self.app.owner_admin)
                .get("/api/ss/budgets")
                .await;
            assert_eq!(res.status(), 200, "{}", res.text());
            res.json()
        }
    }

    /// Guard: the atomic upsert is what stops a race. Fifty claims for ten slots admit ten.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "requires Postgres"]
    async fn budgets_fifty_claims_race_for_ten_slots() {
        let t = T::new().await;
        t.set_cap("designer", 10).await;
        let answers = join_all((0..50u128).map(|i| t.admit("designer", biz(i)))).await;
        let admitted = answers.iter().filter(|a| a.is_yes()).count();
        assert_eq!(admitted, 10);
        assert!(answers
            .iter()
            .filter(|a| !a.is_yes())
            .all(|a| a.reason() == Some(Denied::AtCap)));
        assert_eq!(t.jobs("designer").await, 10);
    }

    /// Guard: a refused job waits for the next Johannesburg midnight (cap) or for the window to
    /// open (closed window), and says so.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn budgets_denied_job_waits_until_midnight_or_the_window_opens() {
        let t = T::new().await;
        t.set_cap("designer", 1).await;
        let now = "2026-12-09T10:00:00Z";
        assert!(t.admit_at("designer", biz(1), true, now).await.is_yes());
        let denied = t.admit_at("designer", biz(2), true, now).await;
        assert_eq!(denied.reason(), Some(Denied::AtCap));
        // 00:00 Johannesburg.
        assert_eq!(denied.not_before(), Some(utc("2026-12-09T22:00:00Z")));

        // Saturday: the Scout window is closed until Monday 06:00 SAST.
        let saturday = t
            .admit_at("scout", biz(1), false, "2026-12-12T10:00:00Z")
            .await;
        assert_eq!(saturday.reason(), Some(Denied::OutsideWindow));
        assert_eq!(saturday.not_before(), Some(utc("2026-12-14T04:00:00Z")));
        // An on-trigger agent that was not triggered has no time to wait for.
        let untriggered = t.admit_at("designer", biz(3), false, now).await;
        assert_eq!(untriggered.reason(), Some(Denied::OutsideWindow));
        assert_eq!(untriggered.not_before(), None);
        // A refusal counts nothing: not for the agent, and not for the client either (the cap
        // refusal of biz(2) must give back the client count it took first).
        assert_eq!(t.jobs("scout").await, 0);
        assert_eq!(t.jobs("designer").await, 1);
        assert_eq!(t.client_jobs(biz(2)).await, 0);
        assert_eq!(t.client_jobs(biz(1)).await, 1);
    }

    /// Guard: when the agent and the client are both at their limit, the agent's cap is reported
    /// (the rules crate's order), and nothing is counted.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn budgets_both_limits_hit_reports_the_agent_cap() {
        let t = T::new().await;
        t.set_cap("support", 6).await;
        for _ in 0..6 {
            assert!(t.admit("support", biz(1)).await.is_yes());
        }
        assert_eq!(
            t.admit("support", biz(1)).await.reason(),
            Some(Denied::AtCap)
        );
        assert_eq!(t.jobs("support").await, 6);
        assert_eq!(t.client_jobs(biz(1)).await, 6);
    }

    /// Guard: six jobs a day for one client across all agents; the seventh is refused and the
    /// refusal leaves the agent's count alone (the savepoint rolled it back).
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn budgets_per_client_cap_is_six_a_day() {
        let t = T::new().await;
        for _ in 0..6 {
            assert!(t.admit("support", biz(1)).await.is_yes());
        }
        let seventh = t.admit("support", biz(1)).await;
        assert_eq!(seventh.reason(), Some(Denied::ClientCap));
        assert_eq!(seventh.not_before(), Some(utc("2026-12-10T22:00:00Z")));
        assert_eq!(t.jobs("support").await, 6);
        // Another agent cannot get past the same client limit.
        assert_eq!(
            t.admit("success", biz(1)).await.reason(),
            Some(Denied::ClientCap)
        );
        assert_eq!(t.jobs("success").await, 0);
        // Another client is not affected.
        assert!(t.admit("support", biz(2)).await.is_yes());
        assert_eq!(t.jobs("support").await, 7);
    }

    /// Guard: the warn alert and the cap alert are raised once each, at the right job.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn budgets_warn_once_at_80_percent_then_cap_once() {
        let t = T::new().await;
        t.set_cap("designer", 10).await;
        for i in 0..8 {
            assert!(t.admit("designer", biz(i)).await.is_yes());
        }
        assert_eq!(t.open_alerts("agent_near_cap").await, 1);
        assert_eq!(t.open_alerts("agent_capped").await, 0);
        assert_eq!(t.activity("agent.near_cap").await, 1);
        for i in 8..10 {
            assert!(t.admit("designer", biz(i)).await.is_yes());
        }
        assert!(!t.admit("designer", biz(10)).await.is_yes());
        assert!(!t.admit("designer", biz(11)).await.is_yes());
        assert_eq!(t.open_alerts("agent_near_cap").await, 1);
        assert_eq!(t.open_alerts("agent_capped").await, 1);
        assert_eq!(t.activity("agent.near_cap").await, 1);
        assert_eq!(t.activity("agent.capped").await, 1);
        let capped: Option<DateTime<Utc>> = sqlx::query_scalar(
            "SELECT capped_at FROM ss_agent_usage_daily WHERE agent = 'designer'",
        )
        .fetch_one(&t.app.db.owner)
        .await
        .expect("capped_at");
        assert!(capped.is_some());
        // The next day's first job clears yesterday's alerts.
        assert!(t
            .admit_at("designer", biz(1), true, "2026-12-11T10:00:00Z")
            .await
            .is_yes());
        assert_eq!(t.open_alerts("agent_near_cap").await, 0);
        assert_eq!(t.open_alerts("agent_capped").await, 0);
    }

    /// Guard: with `budgets.pause_at_cap` off the agent keeps going over its cap, and says so once.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn budgets_keeps_going_when_the_setting_says_so() {
        let t = T::new().await;
        t.set_cap("designer", 2).await;
        let res = t
            .app
            .as_admin(&t.app.owner_admin)
            .put(
                "/api/ss/settings/budgets.pause_at_cap",
                json!({"value": false}),
            )
            .await;
        assert_eq!(res.status(), 200);
        for i in 0..5 {
            assert!(t.admit("designer", biz(i)).await.is_yes(), "job {i}");
        }
        assert_eq!(t.jobs("designer").await, 5);
        assert_eq!(t.activity("agent.over_cap").await, 1);
        assert_eq!(t.open_alerts("agent_capped").await, 0);
        // The per-client limit still holds when the agent keeps going.
        for _ in 0..6 {
            assert!(t.admit("support", biz(99)).await.is_yes());
        }
        assert_eq!(
            t.admit_at("support", biz(99), true, NOON).await.reason(),
            Some(Denied::ClientCap)
        );
    }

    /// Guard: the page's four totals, as the board draws them.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn budgets_page_totals() {
        let t = T::new().await;
        let today = ss_p6_rules::budgets::day_key(Utc::now());
        let seeded = [
            ("scout", 60, 100),
            ("messenger", 44, 90),
            ("designer", 5, 10),
            ("support", 23, 60),
            ("success", 8, 20),
            ("publisher", 126, 200),
            ("bookkeeper", 3, 10),
        ];
        for (agent, done, cap) in seeded {
            t.set_cap(agent, cap).await;
            sqlx::query("INSERT INTO ss_agent_usage_daily (day, agent, jobs) VALUES ($1, $2, $3)")
                .bind(today)
                .bind(agent)
                .bind(done)
                .execute(&t.app.db.owner)
                .await
                .expect("seed usage");
        }
        let page = t.get_budgets().await;
        assert_eq!(
            page["totals"],
            json!({"jobsToday": 269, "allowed": 490, "cappedThisMonth": 0, "perClientPerDay": 6})
        );
        let agents = page["agents"].as_array().expect("agents");
        assert_eq!(agents.len(), 7);
        assert_eq!(
            agents
                .iter()
                .map(|a| a["slug"].as_str().unwrap_or(""))
                .collect::<Vec<_>>(),
            BOARD_ORDER
        );
        assert_eq!(agents[0]["works"], "Weekdays, 06:00 to 08:00");
        assert_eq!(agents[0]["jobsToday"], 60);
        assert_eq!(agents[5]["works"], "Sundays, 18:00");
        assert!(page["jobsThisMonth"].as_i64().unwrap_or(0) >= 269);
    }

    /// Guard: the seven windows are seeded as the board draws them.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn budgets_schedules_are_seeded_as_drawn() {
        let t = T::new().await;
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT agent, label FROM ss_agent_schedules ORDER BY agent")
                .fetch_all(&t.app.db.owner)
                .await
                .expect("schedules");
        let want = [
            ("bookkeeper", "Day and night"),
            ("designer", "When an owner says Build it"),
            ("messenger", "Every day, 08:00 to 18:00"),
            ("publisher", "Sundays, 18:00"),
            ("scout", "Weekdays, 06:00 to 08:00"),
            ("success", "Day and night"),
            ("support", "Day and night"),
        ];
        assert_eq!(
            rows.iter()
                .map(|(a, l)| (a.as_str(), l.as_str()))
                .collect::<Vec<_>>(),
            want
        );
    }

    /// Guard: the day rolls over at Johannesburg midnight (22:00 UTC).
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn budgets_day_rolls_over_at_johannesburg_midnight() {
        let t = T::new().await;
        t.set_cap("support", 1).await;
        assert!(t
            .admit_at("support", biz(1), false, "2026-12-09T21:59:59Z")
            .await
            .is_yes());
        assert_eq!(
            t.admit_at("support", biz(2), false, "2026-12-09T21:59:59Z")
                .await
                .reason(),
            Some(Denied::AtCap)
        );
        // One second later it is a new day with a fresh count.
        assert!(t
            .admit_at("support", biz(2), false, "2026-12-09T22:00:00Z")
            .await
            .is_yes());
    }

    /// Guard: an agent that is Off, or has no row, runs nothing and counts nothing.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn budgets_an_agent_that_is_off_runs_nothing() {
        let t = T::new().await;
        let res = t
            .app
            .as_admin(&t.app.owner_admin)
            .put(
                "/api/ss/budgets/support",
                json!({"dailyJobCap": 100, "on": false}),
            )
            .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        let off = t.admit("support", biz(1)).await;
        assert_eq!(off.reason(), Some(Denied::AgentOff));
        assert_eq!(off.not_before(), None);
        assert_eq!(t.jobs("support").await, 0);
        // Not set up: no agent rows at all.
        let bare = TestApp::new().await;
        let mut tx = bare.db.app.begin().await.expect("begin");
        let answer = admit::admit(&mut tx, "scout", biz(1), false, utc(NOON))
            .await
            .expect("admit decides");
        assert_eq!(answer.reason(), Some(Denied::NotSetUp));
    }

    /// Guard: a cap of zero is a full stop, even for the first job of the day.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn budgets_a_cap_of_zero_admits_nothing() {
        let t = T::new().await;
        t.set_cap("support", 0).await;
        assert_eq!(
            t.admit("support", biz(1)).await.reason(),
            Some(Denied::AtCap)
        );
        assert_eq!(t.jobs("support").await, 0);
    }

    /// Guard: a cap lowered below today's count is noticed at the first refusal, once.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn budgets_a_lowered_cap_marks_capped_once() {
        let t = T::new().await;
        for i in 0..5 {
            assert!(t.admit("support", biz(i)).await.is_yes());
        }
        t.set_cap("support", 3).await;
        for i in 10..13 {
            assert_eq!(
                t.admit("support", biz(i)).await.reason(),
                Some(Denied::AtCap)
            );
        }
        assert_eq!(t.activity("agent.capped").await, 1);
        assert_eq!(t.open_alerts("agent_capped").await, 1);
        assert_eq!(t.jobs("support").await, 5);
    }

    /// Guard: PUT changes the cap and switch, logs the change, refuses the wrong role, the wrong
    /// agent and a wild number, and writes nothing when nothing changes.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn budgets_put_changes_and_logs_and_guards() {
        let t = T::new().await;
        let owner = t.app.as_admin(&t.app.owner_admin);

        let res = owner
            .put(
                "/api/ss/budgets/scout",
                json!({"dailyJobCap": 90, "on": true}),
            )
            .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        let line = t.app.db.last_activity().await;
        assert_eq!(line.action, "agent.budget_changed");
        assert_eq!(
            (line.target_kind.as_str(), line.target_id.as_str()),
            ("agent", "scout")
        );
        assert_eq!(
            line.details,
            json!({"from": {"dailyJobCap": 100, "on": true}, "to": {"dailyJobCap": 90, "on": true}})
        );
        // The same again changes nothing and logs nothing.
        let before = t.app.db.activity_count().await;
        let res = owner
            .put(
                "/api/ss/budgets/scout",
                json!({"dailyJobCap": 90, "on": true}),
            )
            .await;
        assert_eq!(res.status(), 200);
        assert_eq!(t.app.db.activity_count().await, before);

        // Run the day may read but not change.
        let thabo = t.app.admin(Role::RunTheDay).await;
        let res = t
            .app
            .as_admin(&thabo)
            .put(
                "/api/ss/budgets/scout",
                json!({"dailyJobCap": 1, "on": true}),
            )
            .await;
        assert_eq!(
            (res.status(), res.json()["error"].clone()),
            (403, json!("not_allowed"))
        );
        assert_eq!(
            t.app.as_admin(&thabo).get("/api/ss/budgets").await.status(),
            200
        );
        // See money only may not even read.
        let money = t.app.admin(Role::SeeMoney).await;
        assert_eq!(
            t.app.as_admin(&money).get("/api/ss/budgets").await.status(),
            403
        );
        assert_eq!(t.app.anonymous().get("/api/ss/budgets").await.status(), 401);

        for (path, body, status) in [
            (
                "/api/ss/budgets/wizard",
                json!({"dailyJobCap": 1, "on": true}),
                404,
            ),
            (
                "/api/ss/budgets/scout",
                json!({"dailyJobCap": -1, "on": true}),
                422,
            ),
            (
                "/api/ss/budgets/scout",
                json!({"dailyJobCap": 10001, "on": true}),
                422,
            ),
            ("/api/ss/budgets/scout", json!({"dailyJobCap": 5}), 400),
            (
                "/api/ss/budgets/scout",
                json!({"dailyJobCap": 5, "on": true, "extra": 1}),
                400,
            ),
        ] {
            let res = owner.put(path, body.clone()).await;
            assert_eq!(res.status(), status, "{path} {body}");
        }
        let cap: i32 =
            sqlx::query_scalar("SELECT daily_job_cap FROM ss_agents WHERE slug = 'scout'")
                .fetch_one(&t.app.db.owner)
                .await
                .expect("cap");
        assert_eq!(cap, 90);
    }

    /// Guard: raising the cap clears the open cap alerts.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn budgets_raising_the_cap_clears_the_alerts() {
        let t = T::new().await;
        t.set_cap("designer", 2).await;
        for i in 0..2 {
            assert!(t.admit("designer", biz(i)).await.is_yes());
        }
        assert_eq!(t.open_alerts("agent_capped").await, 1);
        let res = t
            .app
            .as_admin(&t.app.owner_admin)
            .put(
                "/api/ss/budgets/designer",
                json!({"dailyJobCap": 5, "on": true}),
            )
            .await;
        assert_eq!(res.status(), 200);
        assert_eq!(t.open_alerts("agent_capped").await, 0);
        assert!(t.admit("designer", biz(7)).await.is_yes());
    }

    /// Measurement, not a gate on a loaded machine: 50 concurrent callers, 40 jobs each, over many
    /// clients and a high cap, all on ONE agent row (the worst case: every call queues on one row
    /// lock). Prints p50, p95 and max for `admit()` alone and for begin + admit + commit.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "requires Postgres"]
    async fn budgets_measure_admit_latency_with_50_callers() {
        use sqlx::postgres::PgPoolOptions;
        use std::time::{Duration, Instant};
        let t = T::new().await;
        t.set_cap("support", 1_000_000).await;
        let options = (*t.app.db.app.connect_options()).clone();
        let pool = PgPoolOptions::new()
            .max_connections(50)
            .after_connect(|conn, _| {
                Box::pin(async move {
                    sqlx::raw_sql("SET ROLE ss_app").execute(&mut *conn).await?;
                    Ok(())
                })
            })
            .connect_with(options)
            .await
            .expect("a pool of 50");
        // One caller alone: the cost of the call itself, with nobody queued behind a row lock.
        let mut alone = Vec::new();
        for i in 0..200u128 {
            let mut tx = pool.begin().await.expect("begin");
            let started = Instant::now();
            let answer = admit::admit(&mut tx, "support", biz(900_000 + i), false, utc(NOON))
                .await
                .expect("admit");
            alone.push(started.elapsed());
            tx.commit().await.expect("commit");
            assert!(answer.is_yes());
        }
        alone.sort();
        eprintln!(
            "admit() with one caller over {} calls: p50 {:?}, p95 {:?}, max {:?}",
            alone.len(),
            alone[alone.len() / 2],
            alone[alone.len() * 95 / 100 - 1],
            alone[alone.len() - 1]
        );
        let all_started = Instant::now();
        let per_caller = 40u128;
        let runs = join_all((0..50u128).map(|caller| {
            let pool = pool.clone();
            async move {
                let mut calls = Vec::new();
                let mut whole = Vec::new();
                for i in 0..per_caller {
                    let started = Instant::now();
                    let mut tx = pool.begin().await.expect("begin");
                    let admit_started = Instant::now();
                    let answer =
                        admit::admit(&mut tx, "support", biz(caller * 1000 + i), false, utc(NOON))
                            .await
                            .expect("admit");
                    calls.push(admit_started.elapsed());
                    tx.commit().await.expect("commit");
                    assert!(answer.is_yes());
                    whole.push(started.elapsed());
                }
                (calls, whole)
            }
        }))
        .await;
        let (mut calls, mut whole): (Vec<Duration>, Vec<Duration>) = (Vec::new(), Vec::new());
        for (c, w) in runs {
            calls.extend(c);
            whole.extend(w);
        }
        let elapsed = all_started.elapsed();
        eprintln!(
            "50 callers: {} admitted jobs in {:?}, {:.0} jobs a second",
            whole.len(),
            elapsed,
            whole.len() as f64 / elapsed.as_secs_f64()
        );
        calls.sort();
        whole.sort();
        let at = |v: &[Duration], q: f64| v[((v.len() as f64) * q) as usize - 1];
        eprintln!(
            "admit() alone over {} calls, 50 callers on ONE agent row: p50 {:?}, p95 {:?}, max {:?}",
            calls.len(),
            at(&calls, 0.5),
            at(&calls, 0.95),
            calls[calls.len() - 1]
        );
        eprintln!(
            "begin + admit + commit: p50 {:?}, p95 {:?}, max {:?}",
            at(&whole, 0.5),
            at(&whole, 0.95),
            whole[whole.len() - 1]
        );
        // A loose bound only: the numbers above are the measurement.
        assert!(at(&calls, 0.95) < Duration::from_secs(2));
        assert_eq!(
            t.jobs("support").await,
            200 + 50 * i64::try_from(per_caller).unwrap_or(0)
        );
    }
}
