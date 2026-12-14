//! Postgres-backed proofs for P6-T23: the failure policy and the agent problem list.
//!
//! Every test is `#[ignore = "requires Postgres"]`; the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name contains `postgres_tests`). Test names start with
//! `failures_` so `cargo nextest run -p buzz-relay -E 'test(/failures_/)'` finds them.

#[allow(clippy::module_inception)]
mod postgres_tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use chrono::{DateTime, Duration, Utc};
    use serde_json::{json, Value};
    use sqlx::PgConnection;
    use uuid::Uuid;

    use buzz_core::ss::roles::Role;

    use crate::ss::p6::budgets::usage::BOARD_ORDER;
    use crate::ss::p6::failures::problems;
    use crate::ss::p6::failures::{
        on_job_failed, AskPort, FailedJob, Failure, JobFailedAsk, NoAsks,
    };
    use crate::ss::test_support::TestApp;

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("test instant")
            .with_timezone(&Utc)
    }

    /// 10:12 in Johannesburg on a Thursday.
    const NOW: &str = "2026-12-10T08:12:00Z";

    fn execution_ms(plan: &str) -> f64 {
        plan.lines()
            .find_map(|line| line.trim().strip_prefix("Execution Time: "))
            .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
            .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
    }

    fn shared_buffers(plan: &str) -> i64 {
        // The first Buffers line is the plan's total. A plan with no Buffers line is a failed
        // proof, never a zero: defaulting to 0 would let the buffer asserts pass vacuously.
        plan.lines()
            .find_map(|l| l.trim().strip_prefix("Buffers: "))
            .map(|rest| {
                rest.split_whitespace()
                    .filter_map(|word| {
                        word.strip_prefix("hit=")
                            .or_else(|| word.strip_prefix("read="))
                    })
                    .filter_map(|n| n.trim_end_matches(',').parse::<i64>().ok())
                    .sum()
            })
            .unwrap_or_else(|| panic!("no Buffers line in plan:\n{plan}"))
    }

    /// Guard for the parser above: a plan without a Buffers line fails loudly instead of
    /// reading as zero buffers.
    #[test]
    #[should_panic(expected = "no Buffers line")]
    fn shared_buffers_refuses_a_plan_without_a_buffers_line() {
        let _ = shared_buffers("Execution Time: 0.010 ms");
    }

    /// A port that records every ask and can be told to fail.
    #[derive(Default)]
    struct RecordingAsks {
        asks: Mutex<Vec<JobFailedAsk>>,
        fail: Mutex<bool>,
    }

    #[async_trait]
    impl AskPort for RecordingAsks {
        async fn raise_job_failed(
            &self,
            _conn: &mut PgConnection,
            ask: &JobFailedAsk,
        ) -> anyhow::Result<()> {
            if *self.fail.lock().unwrap() {
                anyhow::bail!("the thread is down");
            }
            self.asks.lock().unwrap().push(ask.clone());
            Ok(())
        }
    }

    struct T {
        app: TestApp,
        asks: Arc<RecordingAsks>,
    }

    impl T {
        async fn new() -> Self {
            let app = TestApp::new().await;
            let mut conn = app.db.app.acquire().await.expect("acquire");
            for slug in BOARD_ORDER {
                buzz_db::ss_admins::insert_agent(&mut conn, slug, app.owner_admin.id, 100)
                    .await
                    .expect("insert the agent");
            }
            drop(conn);
            app.clock.set(utc(NOW));
            Self {
                app,
                asks: Arc::new(RecordingAsks::default()),
            }
        }

        /// A running job of `agent`, inserted straight into the queue.
        async fn job(&self, agent: &str) -> FailedJob {
            let id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO ss_agent_jobs (id, agent_slug, job_type, status, origin_kind, \
                     origin_ref, dedupe_key, attempts) \
                 VALUES ($1, $2, 'test_job', 'running', 'rule', 'test', $3, 0)",
            )
            .bind(id)
            .bind(agent)
            .bind(format!("failures-{id}"))
            .execute(&self.app.db.owner)
            .await
            .expect("insert the job");
            FailedJob {
                id,
                agent_slug: agent.to_owned(),
                job_type: "test_job".to_owned(),
                business_id: None,
                code: "runner_exit".to_owned(),
            }
        }

        async fn queued_job(&self, agent: &str) {
            let id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO ss_agent_jobs (id, agent_slug, job_type, status, origin_kind, \
                     origin_ref, dedupe_key) \
                 VALUES ($1, $2, 'test_job', 'queued', 'rule', 'test', $3)",
            )
            .bind(id)
            .bind(agent)
            .bind(format!("failures-{id}"))
            .execute(&self.app.db.owner)
            .await
            .expect("insert the queued job");
        }

        /// One failed run, in its own transaction, the way the queue's hook calls it.
        async fn fail(&self, job: &FailedJob, attempt: u32) -> Failure {
            let mut tx = self.app.db.app.begin().await.expect("begin");
            let failure = on_job_failed(&mut tx, &*self.asks, utc(NOW), job, attempt)
                .await
                .expect("the policy applies");
            tx.commit().await.expect("commit");
            failure
        }

        async fn asks_of_kind(&self, kind: &str) -> Vec<JobFailedAsk> {
            assert_eq!(kind, "job_failed", "this task raises one kind of ask");
            self.asks.asks.lock().unwrap().clone()
        }

        /// The open alerts of a kind, with the WhatsApp flag read from the detail.
        async fn alerts(&self, kind: &str) -> Vec<(String, bool)> {
            let rows: Vec<(String, Value)> = sqlx::query_as(
                "SELECT target, detail FROM ss_alerts WHERE kind = $1 AND cleared_at IS NULL \
                 ORDER BY created_at, id",
            )
            .bind(kind)
            .fetch_all(&self.app.db.owner)
            .await
            .expect("alerts");
            rows.into_iter()
                .map(|(target, detail)| {
                    let flag = detail["notifyWhatsapp"].as_bool().unwrap_or(false);
                    (target, flag)
                })
                .collect()
        }

        async fn set_setting(&self, key: &str, value: Value) {
            let res = self
                .app
                .as_admin(&self.app.owner_admin)
                .put(&format!("/api/ss/settings/{key}"), json!({"value": value}))
                .await;
            assert_eq!(res.status(), 200, "{}", res.text());
        }

        async fn activity(&self, action: &str) -> i64 {
            sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
                .bind(action)
                .fetch_one(&self.app.db.owner)
                .await
                .expect("count activity")
        }

        async fn connection_needs_attention(&self, kind: &str) {
            sqlx::query(
                "INSERT INTO ss_alerts (kind, target, detail) \
                 VALUES ('connection_needs_attention', $1, '{}') ON CONFLICT DO NOTHING",
            )
            .bind(kind)
            .execute(&self.app.db.owner)
            .await
            .expect("raise the alert");
        }

        async fn connection_healthy(&self, kind: &str) {
            sqlx::query(
                "UPDATE ss_alerts SET cleared_at = now() \
                 WHERE kind = 'connection_needs_attention' AND target = $1 AND cleared_at IS NULL",
            )
            .bind(kind)
            .execute(&self.app.db.owner)
            .await
            .expect("clear the alert");
        }

        async fn site_health(&self, site: &str, health: &str) {
            sqlx::query("UPDATE ss_browser_sites SET sign_in = $2 WHERE id = $1")
                .bind(site)
                .bind(health)
                .execute(&self.app.db.owner)
                .await
                .expect("set the sign-in");
        }

        async fn sync(&self) -> problems::Synced {
            let mut tx = self.app.db.app.begin().await.expect("begin");
            let synced =
                problems::sync(&mut tx, buzz_core::ss::clock::Clock::now(&*self.app.clock))
                    .await
                    .expect("sync");
            tx.commit().await.expect("commit");
            synced
        }

        /// The visible problems, through the route, as (agent, source).
        async fn problems(&self) -> Vec<(String, String)> {
            self.problem_rows()
                .await
                .into_iter()
                .map(|p| {
                    (
                        p["agent"].as_str().unwrap().to_owned(),
                        p["source"].as_str().unwrap().to_owned(),
                    )
                })
                .collect()
        }

        async fn problem_rows(&self) -> Vec<Value> {
            let res = self
                .app
                .as_admin(&self.app.owner_admin)
                .get("/api/ss/agents/problems")
                .await;
            assert_eq!(res.status(), 200, "{}", res.text());
            res.json()["problems"].as_array().unwrap().clone()
        }

        async fn snooze(&self, id: &str, minutes: i64) -> u16 {
            self.app
                .as_admin(&self.app.owner_admin)
                .post(
                    &format!("/api/ss/agents/problems/{id}/snooze"),
                    json!({"minutes": minutes}),
                )
                .await
                .status()
        }

        fn set_now_plus(&self, minutes: i64) {
            self.app.clock.set(utc(NOW) + Duration::minutes(minutes));
        }
    }

    /// Guard: two retries (60 seconds, then 300), the third failure is final and raises ONE item and
    /// ONE alert with the WhatsApp flag; a repeat of the last failure raises nothing more.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_third_failure_is_final_and_raises_one_item() {
        let t = T::new().await;
        let job = t.job("designer").await;
        assert_eq!(
            t.fail(&job, 1).await,
            Failure::Retry {
                not_before: utc(NOW) + Duration::seconds(60)
            }
        );
        assert_eq!(
            t.fail(&job, 2).await,
            Failure::Retry {
                not_before: utc(NOW) + Duration::seconds(300)
            }
        );
        assert!(t.asks_of_kind("job_failed").await.is_empty());
        assert!(t.alerts("job_failed").await.is_empty());
        assert_eq!(t.fail(&job, 3).await, Failure::Final);
        let asks = t.asks_of_kind("job_failed").await;
        assert_eq!(asks.len(), 1);
        assert_eq!(asks[0].job_id, job.id);
        assert_eq!(asks[0].agent_slug, "designer");
        let alerts = t.alerts("job_failed").await;
        assert_eq!(alerts, [(job.id.to_string(), true)]);
        // A repeat is idempotent.
        assert_eq!(t.fail(&job, 3).await, Failure::Final);
        assert_eq!(t.asks_of_kind("job_failed").await.len(), 1);
        assert_eq!(t.alerts("job_failed").await.len(), 1);
    }

    /// Guard: with the skip setting the failure is final, no item is raised and the skip is logged
    /// once, with the alert still written.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_skip_setting_raises_nothing() {
        let t = T::new().await;
        t.set_setting("failures.then_needs_person", json!(false))
            .await;
        let job = t.job("publisher").await;
        assert_eq!(t.fail(&job, 3).await, Failure::Final);
        assert_eq!(t.fail(&job, 3).await, Failure::Final);
        assert!(t.asks_of_kind("job_failed").await.is_empty());
        assert_eq!(t.activity("job.skipped").await, 1);
        assert_eq!(t.alerts("job_failed").await.len(), 1);
    }

    /// Guard: a repeat of the final failure after its alert was cleared raises no second ask. The
    /// asked marker must survive the clearing, not live only on the open alert row.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_final_repeat_after_the_alert_is_cleared_raises_no_second_ask() {
        let t = T::new().await;
        let job = t.job("designer").await;
        assert_eq!(t.fail(&job, 3).await, Failure::Final);
        assert_eq!(t.asks_of_kind("job_failed").await.len(), 1);
        sqlx::query(
            "UPDATE ss_alerts SET cleared_at = now() \
             WHERE kind = 'job_failed' AND target = $1 AND cleared_at IS NULL",
        )
        .bind(job.id.to_string())
        .execute(&t.app.db.owner)
        .await
        .expect("clear the alert");
        assert!(t.alerts("job_failed").await.is_empty());
        assert_eq!(t.fail(&job, 3).await, Failure::Final);
        assert_eq!(
            t.asks_of_kind("job_failed").await.len(),
            1,
            "the repeat after the clear raised a second ask"
        );
        assert_eq!(t.activity("job.skipped").await, 0);
    }

    /// Guard: if `failures.then_needs_person` flips from skip to ask between the first and the
    /// second final call, the second call records nothing: exactly one outcome (the skip) stands.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_final_flip_from_skip_to_ask_records_only_the_skip() {
        let t = T::new().await;
        t.set_setting("failures.then_needs_person", json!(false))
            .await;
        let job = t.job("publisher").await;
        assert_eq!(t.fail(&job, 3).await, Failure::Final);
        assert_eq!(t.activity("job.skipped").await, 1);
        t.set_setting("failures.then_needs_person", json!(true))
            .await;
        assert_eq!(t.fail(&job, 3).await, Failure::Final);
        assert!(
            t.asks_of_kind("job_failed").await.is_empty(),
            "the flip raised an ask on top of the recorded skip"
        );
        assert_eq!(t.activity("job.skipped").await, 1);
    }

    /// Guard: if `failures.then_needs_person` flips from ask to skip between the first and the
    /// second final call, the second call records nothing: exactly one outcome (the ask) stands.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_final_flip_from_ask_to_skip_records_only_the_ask() {
        let t = T::new().await;
        let job = t.job("scout").await;
        assert_eq!(t.fail(&job, 3).await, Failure::Final);
        assert_eq!(t.asks_of_kind("job_failed").await.len(), 1);
        t.set_setting("failures.then_needs_person", json!(false))
            .await;
        assert_eq!(t.fail(&job, 3).await, Failure::Final);
        assert_eq!(t.asks_of_kind("job_failed").await.len(), 1);
        assert_eq!(
            t.activity("job.skipped").await,
            0,
            "the flip recorded a skip on top of the recorded ask"
        );
    }

    /// Guard: the retries setting moves the line (none: the first failure is final; five: the fifth
    /// is the last retry and waits 300 seconds).
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_retries_setting_moves_the_line() {
        let t = T::new().await;
        t.set_setting("failures.retries", json!(0)).await;
        let job = t.job("scout").await;
        assert_eq!(t.fail(&job, 1).await, Failure::Final);
        t.set_setting("failures.retries", json!(5)).await;
        let other = t.job("scout").await;
        assert_eq!(
            t.fail(&other, 5).await,
            Failure::Retry {
                not_before: utc(NOW) + Duration::seconds(300)
            }
        );
        assert_eq!(t.fail(&other, 6).await, Failure::Final);
    }

    /// Guard: the alert's WhatsApp flag follows `failures.alert_whatsapp`.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_alert_flag_follows_the_setting() {
        let t = T::new().await;
        t.set_setting("failures.alert_whatsapp", json!(false)).await;
        let job = t.job("support").await;
        t.fail(&job, 3).await;
        assert_eq!(t.alerts("job_failed").await, [(job.id.to_string(), false)]);
    }

    /// Guard: when the queue already raised `job_failed` for the job (it does on the third run), the
    /// policy adds its flag to that alert, still raises one item and leaves one open alert.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_an_alert_the_queue_raised_first_is_reused() {
        let t = T::new().await;
        let job = t.job("messenger").await;
        sqlx::query(
            "INSERT INTO ss_alerts (kind, target, detail) VALUES ('job_failed', $1, \
             '{\"agent\":\"messenger\",\"code\":\"runner_exit\"}')",
        )
        .bind(job.id.to_string())
        .execute(&t.app.db.owner)
        .await
        .unwrap();
        t.fail(&job, 3).await;
        t.fail(&job, 3).await;
        assert_eq!(t.alerts("job_failed").await, [(job.id.to_string(), true)]);
        assert_eq!(t.asks_of_kind("job_failed").await.len(), 1);
    }

    /// Guard (rule 1): when the ask cannot be raised the error propagates and nothing is kept, so
    /// the failure happens again and the item is not lost.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_an_ask_that_fails_rolls_the_whole_failure_back() {
        let t = T::new().await;
        let job = t.job("designer").await;
        *t.asks.fail.lock().unwrap() = true;
        let mut tx = t.app.db.app.begin().await.unwrap();
        let err = on_job_failed(&mut tx, &*t.asks, utc(NOW), &job, 3)
            .await
            .expect_err("the ask failed");
        assert!(err.to_string().contains("the thread is down"), "{err}");
        drop(tx);
        assert!(t.alerts("job_failed").await.is_empty());
        // The next try, with the thread back, raises it once.
        *t.asks.fail.lock().unwrap() = false;
        t.fail(&job, 3).await;
        assert_eq!(t.asks_of_kind("job_failed").await.len(), 1);
        assert_eq!(t.alerts("job_failed").await.len(), 1);
    }

    /// Guard: the port nobody bound refuses, so an unbound failure is never silently dropped.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_an_unbound_ask_port_refuses() {
        let t = T::new().await;
        let job = t.job("designer").await;
        let mut tx = t.app.db.app.begin().await.unwrap();
        assert!(on_job_failed(&mut tx, &NoAsks, utc(NOW), &job, 3)
            .await
            .is_err());
    }

    /// Guard: the registrar needs attention, only Designer stops; healthy again, it clears.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_registrar_problem_stops_designer_only_and_clears_when_healthy() {
        let t = T::new().await;
        t.connection_needs_attention("address_registrar").await;
        let synced = t.sync().await;
        assert_eq!(synced.raised.len(), 1);
        assert_eq!(
            t.problems().await,
            [("designer".to_owned(), "address_registrar".to_owned())]
        );
        assert_eq!(t.activity("agent.problem_raised").await, 1);
        t.connection_healthy("address_registrar").await;
        let synced = t.sync().await;
        assert_eq!(synced.cleared.len(), 1);
        assert!(t.problems().await.is_empty());
        assert_eq!(t.activity("agent.problem_cleared").await, 1);
    }

    /// Guard: the map. WhatsApp stops four agents, Google Business Profile and Facebook one each,
    /// and a connection no agent works through (PayFast) stops nobody.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_each_connection_stops_the_agents_that_use_it() {
        let t = T::new().await;
        for kind in [
            "whatsapp_business",
            "google_business_profile",
            "facebook_instagram",
            "payfast",
        ] {
            t.connection_needs_attention(kind).await;
        }
        t.sync().await;
        let mut got = t.problems().await;
        got.sort();
        let mut want: Vec<(String, String)> = [
            ("messenger", "whatsapp_business"),
            ("support", "whatsapp_business"),
            ("success", "whatsapp_business"),
            ("bookkeeper", "whatsapp_business"),
            ("success", "google_business_profile"),
            ("publisher", "facebook_instagram"),
        ]
        .into_iter()
        .map(|(a, s)| (a.to_owned(), s.to_owned()))
        .collect();
        want.sort();
        assert_eq!(got, want);
        let mut conn = t.app.db.app.acquire().await.unwrap();
        assert_eq!(
            problems::stopped_agents(&mut conn).await.unwrap(),
            ["bookkeeper", "messenger", "publisher", "success", "support"]
        );
    }

    /// Guard: a browser site that is signed out stops the agents that use it, and signing back in
    /// clears it.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_a_signed_out_site_stops_its_agents() {
        let t = T::new().await;
        t.site_health("meta", "not_signed_in").await;
        t.site_health("registrar", "needs_attention").await;
        t.sync().await;
        let mut got = t.problems().await;
        got.sort();
        assert_eq!(
            got,
            [
                ("designer".to_owned(), "registrar".to_owned()),
                ("publisher".to_owned(), "meta".to_owned()),
            ]
        );
        t.site_health("meta", "good").await;
        t.sync().await;
        assert_eq!(
            t.problems().await,
            [("designer".to_owned(), "registrar".to_owned())]
        );
    }

    /// Guard: syncing again changes nothing: the row, its `since` and its snooze stay; and the
    /// queued jobs of the stopped agent are counted.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_sync_twice_keeps_the_row_and_counts_waiting_jobs() {
        let t = T::new().await;
        t.queued_job("designer").await;
        t.queued_job("designer").await;
        t.queued_job("scout").await;
        t.connection_needs_attention("address_registrar").await;
        t.sync().await;
        let first = t.problem_rows().await;
        assert_eq!(first.len(), 1);
        assert_eq!(first[0]["waitingCount"], 2);
        assert_eq!(first[0]["since"], "2026-12-10T08:12:00Z");
        let id = first[0]["id"].as_str().unwrap().to_owned();
        assert_eq!(t.snooze(&id, 60).await, 200);
        t.set_now_plus(10);
        let synced = t.sync().await;
        assert!(synced.raised.is_empty() && synced.cleared.is_empty());
        t.queued_job("designer").await;
        t.set_now_plus(70);
        t.sync().await;
        let again = t.problem_rows().await;
        assert_eq!(again.len(), 1);
        assert_eq!(again[0]["id"], first[0]["id"]);
        assert_eq!(again[0]["since"], "2026-12-10T08:12:00Z");
        assert_eq!(again[0]["waitingCount"], 3);
        let open: i64 =
            sqlx::query_scalar("SELECT count(*) FROM ss_agent_problems WHERE cleared_at IS NULL")
                .fetch_one(&t.app.db.owner)
                .await
                .unwrap();
        assert_eq!(open, 1);
    }

    /// Guard: a cause that goes away and comes back is a new problem with a new `since`.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_a_problem_that_returns_is_a_new_row() {
        let t = T::new().await;
        t.connection_needs_attention("address_registrar").await;
        t.sync().await;
        t.connection_healthy("address_registrar").await;
        t.sync().await;
        t.set_now_plus(30);
        t.connection_needs_attention("address_registrar").await;
        t.sync().await;
        let rows = t.problem_rows().await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["since"], "2026-12-10T08:42:00Z");
        let all: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_agent_problems")
            .fetch_one(&t.app.db.owner)
            .await
            .unwrap();
        assert_eq!(all, 2);
    }

    /// Guard: a snooze hides the notice for an hour and then it returns; the agent stays stopped
    /// the whole time.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_snooze_hides_for_an_hour_then_returns() {
        let t = T::new().await;
        t.connection_needs_attention("address_registrar").await;
        t.sync().await;
        let id = t.problem_rows().await[0]["id"].as_str().unwrap().to_owned();
        assert_eq!(t.snooze(&id, 60).await, 200);
        t.set_now_plus(59);
        assert!(t.problems().await.is_empty());
        let mut conn = t.app.db.app.acquire().await.unwrap();
        assert_eq!(
            problems::stopped_agents(&mut conn).await.unwrap(),
            ["designer"],
            "a snooze hides the notice, not the stop"
        );
        drop(conn);
        t.set_now_plus(61);
        assert_eq!(t.problems().await.len(), 1);
        assert_eq!(t.activity("agent.problem_snoozed").await, 1);
    }

    /// Guard: the snooze route refuses a bad length, an unknown or cleared problem, a person who
    /// may not see Home, and a bad body.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_snooze_refuses_what_it_should() {
        let t = T::new().await;
        t.connection_needs_attention("address_registrar").await;
        t.sync().await;
        let id = t.problem_rows().await[0]["id"].as_str().unwrap().to_owned();
        for minutes in [0, -5, 1441] {
            assert_eq!(t.snooze(&id, minutes).await, 422, "{minutes}");
        }
        assert_eq!(t.snooze(&Uuid::new_v4().to_string(), 60).await, 404);
        let money = t.app.admin(Role::SeeMoney).await;
        let res = t
            .app
            .as_admin(&money)
            .post(
                &format!("/api/ss/agents/problems/{id}/snooze"),
                json!({"minutes": 60}),
            )
            .await;
        assert_eq!(res.status(), 403);
        assert_eq!(
            t.app
                .as_admin(&money)
                .get("/api/ss/agents/problems")
                .await
                .status(),
            403
        );
        let res = t
            .app
            .as_admin(&t.app.owner_admin)
            .post(
                &format!("/api/ss/agents/problems/{id}/snooze"),
                json!({"minutes": 60, "extra": 1}),
            )
            .await;
        assert_eq!(res.status(), 400);
        // Run the day may snooze too, not only read: hiding a notice is allowed there.
        let day = t.app.admin(Role::RunTheDay).await;
        let res = t
            .app
            .as_admin(&day)
            .post(
                &format!("/api/ss/agents/problems/{id}/snooze"),
                json!({"minutes": 60}),
            )
            .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        let until: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT snoozed_until FROM ss_agent_problems WHERE id = $1")
                .bind(id.parse::<Uuid>().unwrap())
                .fetch_one(&t.app.db.owner)
                .await
                .unwrap();
        assert_eq!(until, Some(utc(NOW) + Duration::minutes(60)));
        assert_eq!(t.activity("agent.problem_snoozed").await, 1);
        // A cleared problem cannot be snoozed.
        t.connection_healthy("address_registrar").await;
        t.sync().await;
        assert_eq!(t.snooze(&id, 60).await, 404);
        // A run-the-day admin may see and snooze (it hides a notice, nothing more).
        let day = t.app.admin(Role::RunTheDay).await;
        assert_eq!(
            t.app
                .as_admin(&day)
                .get("/api/ss/agents/problems")
                .await
                .status(),
            200
        );
    }

    /// Guard: the problem list is read from the open-problem index whatever the history holds,
    /// and the production sync and waiting-count statements stay bounded at ten times the
    /// expected history (SS_PERF=1; a tenth of that at the small scale). Cost shape at ten
    /// times: 50,000 cleared problems (5,000 expected history), 150 unrelated open alerts (15
    /// expected open alerts) plus all four mapped connection causes open, so the sync's desired
    /// set is the full seven connection problems, and 90,000 jobs with a tenth queued, the
    /// shape a live queue table has (finished jobs are the history, queued jobs the minority the
    /// partial index exists for). The plans are the production statements from
    /// `buzz_db::ss_p6::problems` with the production binds (array parameters for the sync map),
    /// never hand copied ones.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn failures_the_list_and_the_sync_read_only_open_rows() {
        use crate::ss::perf_bar::time_bar_ms;

        let (history, filler_alerts, jobs) = if std::env::var("SS_PERF").as_deref() == Ok("1") {
            (50_000_i64, 150_i64, 90_000_i64)
        } else {
            (5_000_i64, 15_i64, 9_000_i64)
        };
        let t = T::new().await;
        sqlx::query(
            "INSERT INTO ss_agent_problems (agent_slug, reason, source, since, cleared_at) \
             SELECT (ARRAY['scout','messenger','designer','support','success','publisher','bookkeeper'])[1 + g % 7], \
                    'connection', 'whatsapp_business', \
                    timestamptz '2026-01-01' + g * interval '1 hour', \
                    timestamptz '2026-01-01' + g * interval '1 hour' + interval '5 minutes' \
             FROM generate_series(1, $1::int) g",
        )
        .bind(history as i32)
        .execute(&t.app.db.owner)
        .await
        .expect("seed history");
        sqlx::query(
            "INSERT INTO ss_alerts (kind, target, detail) \
             SELECT 'connection_needs_attention', 'filler-' || g, '{}' \
             FROM generate_series(1, $1::int) g ON CONFLICT DO NOTHING",
        )
        .bind(filler_alerts as i32)
        .execute(&t.app.db.owner)
        .await
        .expect("seed alerts");
        // The mapped causes themselves, open: the sync must raise all seven connection
        // problems (whatsapp_business stops four agents).
        for kind in [
            "address_registrar",
            "google_business_profile",
            "facebook_instagram",
            "whatsapp_business",
        ] {
            t.connection_needs_attention(kind).await;
        }
        // The jobs table at ten times: the history the queue table grows into, with a tenth of
        // them queued, as a live queue table looks. (All-queued would make a sequential scan
        // the cheaper correct plan and would prove nothing about the index.)
        sqlx::query(
            "INSERT INTO ss_agent_jobs (id, agent_slug, job_type, status, origin_kind, \
                 origin_ref, dedupe_key, attempts) \
             SELECT md5('queued' || g)::uuid, \
                    (ARRAY['scout','messenger','designer','support','success','publisher','bookkeeper'])[1 + g % 7], \
                    'test_job', CASE WHEN g % 10 = 0 THEN 'queued' ELSE 'done' END, \
                    'rule', 'test', 'seed-queued-' || g, 0 \
             FROM generate_series(1, $1::int) g",
        )
        .bind(jobs as i32)
        .execute(&t.app.db.owner)
        .await
        .expect("seed queued jobs");
        t.sync().await;
        sqlx::raw_sql("ANALYZE ss_agent_problems; ANALYZE ss_alerts; ANALYZE ss_agent_jobs;")
            .execute(&t.app.db.owner)
            .await
            .unwrap();

        // The list: the production `list_visible` statement, `now` bound.
        let plan: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {}",
            buzz_db::ss_p6::problems::list_visible_sql()
        )))
        .bind(utc(NOW))
        .fetch_all(&t.app.db.owner)
        .await
        .unwrap();
        let plan = plan.join("\n");
        eprintln!("PROBLEMS list:\n{plan}");
        assert!(
            plan.contains("ss_agent_problems_one_open") && !plan.contains("Seq Scan"),
            "the list must use the open-problem index:\n{plan}"
        );
        assert!(
            shared_buffers(&plan) < 50,
            "the list touches few pages:\n{plan}"
        );

        // The sync: the exact production statement from `buzz_db::ss_p6::problems::sync`, with
        // the connection-agent map bound as the two array parameters the code binds. It runs
        // inside a transaction that is rolled back, so the proof changes nothing.
        let kinds: Vec<String> = problems::CONNECTION_AGENTS
            .iter()
            .map(|(k, _)| (*k).to_owned())
            .collect();
        let agents: Vec<String> = problems::CONNECTION_AGENTS
            .iter()
            .map(|(_, a)| (*a).to_owned())
            .collect();
        let mut tx = t.app.db.app.begin().await.expect("begin sync proof");
        let sync_sql = format!(
            "EXPLAIN (ANALYZE, BUFFERS) {}",
            buzz_db::ss_p6::problems::SYNC_SQL
        );
        let plan: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sync_sql))
            .bind(utc(NOW))
            .bind(&kinds)
            .bind(&agents)
            .fetch_all(&mut *tx)
            .await
            .expect("explain sync");
        let plan = plan.join("\n");
        eprintln!("PROBLEMS sync:\n{plan}");
        assert!(
            !plan.contains("Seq Scan on ss_agent_problems"),
            "the sync must anti-join on the open-problem index:\n{plan}"
        );
        assert!(
            execution_ms(&plan) < time_bar_ms(1000.0),
            "the sync stays inside a second:\n{plan}"
        );
        assert!(
            shared_buffers(&plan) < 1000,
            "the sync touches few pages:\n{plan}"
        );

        // The waiting-count refresh: the exact production statement, same rolled-back proof.
        let refresh_sql = format!(
            "EXPLAIN (ANALYZE, BUFFERS) {}",
            buzz_db::ss_p6::problems::REFRESH_WAITING_SQL
        );
        let plan: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(refresh_sql))
            .fetch_all(&mut *tx)
            .await
            .expect("explain refresh");
        let plan = plan.join("\n");
        eprintln!("PROBLEMS refresh:\n{plan}");
        assert!(
            !plan.contains("Seq Scan on ss_agent_jobs"),
            "the refresh must read the queued index:\n{plan}"
        );
        assert!(
            execution_ms(&plan) < time_bar_ms(1000.0),
            "the refresh stays inside a second:\n{plan}"
        );
        tx.rollback().await.expect("roll back the proof");
    }
}
