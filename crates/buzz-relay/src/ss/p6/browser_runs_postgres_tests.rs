//! Postgres-backed proofs for P6-T26: browser runs, steps, the pace the server enforces, the proof
//! purge and the history.
//!
//! Every test is `#[ignore = "requires Postgres"]`; the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name contains `postgres_tests`). Test names start with
//! `browser_runs_` so `cargo nextest run -p buzz-relay -E 'test(/browser_runs/)'` finds them.

#[allow(clippy::module_inception)]
mod postgres_tests {
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use chrono::{DateTime, Duration, Utc};
    use serde_json::{json, Value};
    use ss_p6_rules::browser::gap_for;
    use uuid::Uuid;

    use buzz_core::ss::roles::Role;

    use crate::ss::p6::browser::purge::{self, ProofMedia, PurgeError};
    use crate::ss::perf_bar::time_bar_ms;
    use crate::ss::test_support::{TestApp, TestResponse};

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("test instant")
            .with_timezone(&Utc)
    }

    /// A Thursday, 10:00 in Johannesburg: inside the 08:00 to 18:00 work hours.
    const BASE: &str = "2026-12-10T08:00:00Z";

    fn agent_of(site: &str) -> &'static str {
        match site {
            "meta" => "publisher",
            "registrar" => "designer",
            "google-business" => "success",
            "maps" => "scout",
            other => panic!("no test agent for {other}"),
        }
    }

    /// The media store, in memory.
    #[derive(Default)]
    struct FakeMedia {
        alive: Mutex<HashSet<Uuid>>,
        failing: Mutex<HashSet<Uuid>>,
    }

    impl FakeMedia {
        fn add(&self, id: Uuid) {
            self.alive.lock().unwrap().insert(id);
        }

        fn exists(&self, id: Uuid) -> bool {
            self.alive.lock().unwrap().contains(&id)
        }
    }

    #[async_trait]
    impl ProofMedia for FakeMedia {
        async fn delete(&self, media_id: Uuid) -> anyhow::Result<()> {
            if self.failing.lock().unwrap().contains(&media_id) {
                anyhow::bail!("the media store is down");
            }
            self.alive.lock().unwrap().remove(&media_id);
            Ok(())
        }
    }

    struct T {
        app: TestApp,
        media: Arc<FakeMedia>,
    }

    impl T {
        async fn new() -> Self {
            let app = TestApp::new().await;
            app.clock.set(utc(BASE));
            Self {
                app,
                media: Arc::new(FakeMedia::default()),
            }
        }

        fn at(&self, text: &str) {
            self.app.clock.set(utc(text));
        }

        fn move_to(&self, when: DateTime<Utc>) {
            self.app.clock.set(when);
        }

        fn now(&self) -> DateTime<Utc> {
            buzz_core::ss::clock::Clock::now(&*self.app.clock)
        }

        async fn start_run(&self, site: &str) -> TestResponse {
            self.app
                .as_admin(&self.app.owner_admin)
                .post(
                    "/api/ss/browser/runs",
                    json!({"agent": agent_of(site), "siteId": site, "summary": "Scheduling 3 posts"}),
                )
                .await
        }

        async fn run_id(&self, site: &str) -> Uuid {
            let res = self.start_run(site).await;
            assert_eq!(res.status(), 201, "{}", res.text());
            res.json()["id"].as_str().unwrap().parse().unwrap()
        }

        async fn finish(&self, run: Uuid) -> TestResponse {
            self.app
                .as_admin(&self.app.owner_admin)
                .post(
                    &format!("/api/ss/browser/runs/{run}/finish"),
                    json!({"state": "done"}),
                )
                .await
        }

        async fn step_full(&self, run: Uuid, body: Value) -> TestResponse {
            self.app
                .as_admin(&self.app.owner_admin)
                .post(&format!("/api/ss/browser/runs/{run}/steps"), body)
                .await
        }

        /// A step at the instant `at` (the server's clock is moved there first).
        async fn step(&self, run: Uuid, kind: &str, at: &str) -> TestResponse {
            self.at(at);
            self.step_now(run, kind).await
        }

        async fn step_now(&self, run: Uuid, kind: &str) -> TestResponse {
            self.step_full(run, json!({"label": "A step", "kind": kind}))
                .await
        }

        async fn set_site_limit(&self, site: &str, limit: Option<i32>) {
            sqlx::query("UPDATE ss_browser_sites SET hourly_limit = $2 WHERE id = $1")
                .bind(site)
                .bind(limit)
                .execute(&self.app.db.owner)
                .await
                .expect("set the limit");
        }

        async fn set_setting(&self, key: &str, value: Value) {
            // The browser rules change on their own page (`/api/ss/browser/rules`); the generic
            // settings route refuses those keys with 409 use_dedicated_route.
            let clock = |minutes: &Value| {
                let m = minutes.as_i64().expect("minutes");
                json!(format!("{:02}:{:02}", m / 60, m % 60))
            };
            let body = match key {
                "browser.gap_min_minutes" => json!({"gapMin": value}),
                "browser.gap_max_minutes" => json!({"gapMax": value}),
                "browser.work_from_minute" => json!({"workFrom": clock(&value)}),
                "browser.work_to_minute" => json!({"workTo": clock(&value)}),
                "browser.keep_proof" => json!({"keepProof": value}),
                "browser.proof_days" => json!({"proofDays": value}),
                other => panic!("no rules-route mapping for {other}"),
            };
            let res = self
                .app
                .as_admin(&self.app.owner_admin)
                .put("/api/ss/browser/rules", body)
                .await;
            assert_eq!(res.status(), 200, "{}", res.text());
        }

        async fn step_rows(&self, run: Uuid) -> i64 {
            sqlx::query_scalar("SELECT count(*) FROM ss_browser_steps WHERE run_id = $1")
                .bind(run)
                .fetch_one(&self.app.db.owner)
                .await
                .expect("count steps")
        }

        async fn activity(&self, action: &str) -> i64 {
            sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
                .bind(action)
                .fetch_one(&self.app.db.owner)
                .await
                .expect("count activity")
        }

        async fn purge(&self) -> Result<purge::PurgeReport, PurgeError> {
            purge::run(&self.app.db.app, self.now(), &*self.media).await
        }
    }

    fn secs(text: &str, plus: u64) -> String {
        (utc(text) + Duration::seconds(i64::try_from(plus).unwrap()))
            .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
    }

    /// Guard: one job on a site at a time, whatever site it is, until the first finishes.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_one_job_per_site_at_a_time() {
        let t = T::new().await;
        let r1 = t.start_run("meta").await;
        assert_eq!(r1.status(), 201, "{}", r1.text());
        let r2 = t.start_run("meta").await;
        assert_eq!(
            (r2.status(), r2.json()["error"].as_str().map(str::to_owned)),
            (409, Some("site_busy".to_owned()))
        );
        // Another site is free.
        assert_eq!(t.start_run("registrar").await.status(), 201);
        let first: Uuid = r1.json()["id"].as_str().unwrap().parse().unwrap();
        assert_eq!(t.finish(first).await.status(), 200);
        assert_eq!(t.start_run("meta").await.status(), 201);
    }

    /// Guard: ten Macs asking for the same site at once get one run (the index decides).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore = "requires Postgres"]
    async fn browser_runs_a_race_for_one_site_gives_one_run() {
        let t = T::new().await;
        let answers = futures::future::join_all((0..8).map(|_| t.start_run("meta"))).await;
        let created = answers.iter().filter(|r| r.status() == 201).count();
        let busy = answers.iter().filter(|r| r.status() == 409).count();
        assert_eq!((created, busy), (1, 7));
    }

    /// Guard: the gap between posts is enforced by the server, to the second.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_gap_between_posts_is_enforced_by_the_server() {
        let t = T::new().await;
        let run = t.run_id("meta").await;
        let gap = gap_for(run, 2, 5).as_secs();
        assert!((120..=300).contains(&gap));
        assert_eq!(t.step(run, "post", BASE).await.status(), 200);
        let early = t.step(run, "post", &secs(BASE, gap - 1)).await;
        assert_eq!(
            (
                early.status(),
                early.json()["error"].as_str().map(str::to_owned),
                early.json()["retryAfterSeconds"].as_u64()
            ),
            (429, Some("pace_wait".to_owned()), Some(1))
        );
        assert_eq!(t.step(run, "post", &secs(BASE, gap)).await.status(), 200);
        // A refused step wrote nothing, and the numbering carries on.
        assert_eq!(t.step_rows(run).await, 2);
        let seqs: Vec<i32> =
            sqlx::query_scalar("SELECT seq FROM ss_browser_steps WHERE run_id = $1 ORDER BY seq")
                .bind(run)
                .fetch_all(&t.app.db.owner)
                .await
                .unwrap();
        assert_eq!(seqs, [1, 2]);
        // A read is not paced: it goes straight after a post.
        assert_eq!(t.step_now(run, "read").await.status(), 200);
    }

    /// Guard: the Mac cannot move its own pace: a `reported at` an hour late does not buy a post.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_the_mac_cannot_move_its_own_pace() {
        let t = T::new().await;
        let run = t.run_id("meta").await;
        assert_eq!(t.step(run, "post", BASE).await.status(), 200);
        let later = secs(BASE, 3600);
        let res = t
            .step_full(run, json!({"label": "A post", "kind": "post", "at": later}))
            .await;
        assert_eq!(res.status(), 429, "{}", res.text());
        // The reported time is kept, the server's time governs.
        let gap = gap_for(run, 2, 5).as_secs();
        t.at(&secs(BASE, gap));
        let res = t
            .step_full(
                run,
                json!({"label": "A post", "kind": "post", "at": "2020-01-01T00:00:00Z"}),
            )
            .await;
        assert_eq!(res.status(), 200);
        let (at, reported): (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
            "SELECT at, reported_at FROM ss_browser_steps WHERE run_id = $1 AND seq = 2",
        )
        .bind(run)
        .fetch_one(&t.app.db.owner)
        .await
        .unwrap();
        assert_eq!(
            at,
            utc(BASE) + Duration::seconds(i64::try_from(gap).unwrap())
        );
        assert_eq!(reported, utc("2020-01-01T00:00:00Z"));
    }

    /// Guard: the hourly limit and the working hours (07:59 is outside, 08:00 inside).
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_hourly_limit_and_working_hours() {
        let t = T::new().await;
        t.set_site_limit("registrar", Some(5)).await;
        let run = t.run_id("registrar").await;
        // A post every 301 seconds clears the largest gap (300) and stays inside one hour.
        for i in 0..5_u64 {
            let res = t.step(run, "post", &secs(BASE, i * 301)).await;
            assert_eq!(res.status(), 200, "post {i}: {}", res.text());
        }
        let sixth = t.step(run, "post", &secs(BASE, 5 * 301)).await;
        assert_eq!(
            (
                sixth.status(),
                sixth.json()["error"].as_str().map(str::to_owned)
            ),
            (429, Some("hourly_limit".to_owned()))
        );
        // 61 minutes after the last post the hour has moved on.
        t.move_to(utc(BASE) + Duration::seconds(4 * 301) + Duration::minutes(61));
        assert_eq!(t.step_now(run, "post").await.status(), 200);

        // Working hours: 05:59Z is 07:59 in Johannesburg.
        let meta = t.run_id("meta").await;
        let early = t.step(meta, "post", "2026-12-10T05:59:00Z").await;
        assert_eq!(
            (
                early.status(),
                early.json()["error"].as_str().map(str::to_owned)
            ),
            (403, Some("outside_hours".to_owned()))
        );
        assert_eq!(
            t.step(meta, "post", "2026-12-10T06:00:00Z").await.status(),
            200
        );
        // 18:00 is the first minute with no work (16:00Z).
        let late = t.step(meta, "post", "2026-12-10T16:00:00Z").await;
        assert_eq!(late.status(), 403);
        // A read is not an action: it is recorded outside the hours too.
        assert_eq!(t.step_now(meta, "read").await.status(), 200);
    }

    /// Guard (R209): a handed-over flag only changes who acts, never the pace. Every action kind
    /// with `handedOver: true` still passes the gap, the hourly limit and the working hours.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_handed_over_actions_still_pass_the_pace_checks() {
        let t = T::new().await;
        let run = t.run_id("meta").await;
        let gap = gap_for(run, 2, 5).as_secs();
        assert_eq!(t.step(run, "post", BASE).await.status(), 200);
        // One second before the gap is over, every action kind handed over is refused.
        t.at(&secs(BASE, gap - 1));
        for kind in ["post", "change", "delete", "buy"] {
            let res = t
                .step_full(
                    run,
                    json!({"label": "Handed over action", "kind": kind, "handedOver": true}),
                )
                .await;
            assert_eq!(
                (
                    res.status(),
                    res.json()["error"].as_str().map(str::to_owned),
                    res.json()["retryAfterSeconds"].as_u64()
                ),
                (429, Some("pace_wait".to_owned()), Some(1)),
                "{kind} handed over inside the gap: {}",
                res.text()
            );
        }
        assert_eq!(
            t.step_rows(run).await,
            1,
            "a refused hand-over writes nothing"
        );
        // At the gap, a handed-over action goes through and the run hands over.
        t.at(&secs(BASE, gap));
        let ok = t
            .step_full(
                run,
                json!({"label": "Handed over post", "kind": "post", "handedOver": true}),
            )
            .await;
        assert_eq!(ok.status(), 200, "{}", ok.text());
        assert_eq!(ok.json()["runState"], "handed_over");

        // The hourly limit applies to a handed-over action too.
        t.set_site_limit("registrar", Some(1)).await;
        let reg = t.run_id("registrar").await;
        assert_eq!(t.step(reg, "post", BASE).await.status(), 200);
        t.at(&secs(BASE, 301));
        let res = t
            .step_full(
                reg,
                json!({"label": "Handed over buy", "kind": "buy", "handedOver": true}),
            )
            .await;
        assert_eq!(
            (
                res.status(),
                res.json()["error"].as_str().map(str::to_owned)
            ),
            (429, Some("hourly_limit".to_owned())),
            "{}",
            res.text()
        );

        // Working hours apply to a handed-over action too: 07:59 in Johannesburg is outside.
        let gb = t.run_id("google-business").await;
        t.at("2026-12-10T05:59:00Z");
        let res = t
            .step_full(
                gb,
                json!({"label": "Handed over delete", "kind": "delete", "handedOver": true}),
            )
            .await;
        assert_eq!(
            (
                res.status(),
                res.json()["error"].as_str().map(str::to_owned)
            ),
            (403, Some("outside_hours".to_owned())),
            "{}",
            res.text()
        );
        assert_eq!(t.step_rows(gb).await, 0);
        t.at("2026-12-10T06:00:00Z");
        let ok = t
            .step_full(
                gb,
                json!({"label": "Handed over delete", "kind": "delete", "handedOver": true}),
            )
            .await;
        assert_eq!(ok.status(), 200, "{}", ok.text());
    }

    /// Guard: with no hourly limit (own sites) only the gap and the hours apply; the limit and the
    /// hours come from the settings, not from constants.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_pace_follows_the_settings() {
        let t = T::new().await;
        t.set_setting("browser.gap_min_minutes", json!(0)).await;
        t.set_setting("browser.gap_max_minutes", json!(0)).await;
        t.set_setting("browser.work_from_minute", json!(0)).await;
        t.set_setting("browser.work_to_minute", json!(1440)).await;
        let run = t.run_id("meta").await;
        // No gap, all day: a post at 03:00 and another a second later both go.
        assert_eq!(
            t.step(run, "post", "2026-12-10T01:00:00Z").await.status(),
            200
        );
        assert_eq!(
            t.step(run, "post", "2026-12-10T01:00:01Z").await.status(),
            200
        );
    }

    /// Guard: a step that hands the tab over keeps no picture, and the run goes to `handed_over`.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_hand_over_steps_keep_no_picture() {
        let t = T::new().await;
        let run = t.run_id("meta").await;
        let media = Uuid::new_v4();
        let res = t
            .step_full(
                run,
                json!({"label": "Google asked for a code", "handedOver": true, "proofMediaId": media}),
            )
            .await;
        assert_eq!(
            (
                res.status(),
                res.json()["error"].as_str().map(str::to_owned)
            ),
            (422, Some("no_proof_on_handover".to_owned()))
        );
        // The same by kind alone.
        let res = t
            .step_full(
                run,
                json!({"label": "A code", "kind": "hand_over", "proofMediaId": media}),
            )
            .await;
        assert_eq!(res.status(), 422);
        assert_eq!(t.step_rows(run).await, 0, "a refusal writes nothing");
        let ok = t
            .step_full(
                run,
                json!({"label": "Google asked for a code", "handedOver": true}),
            )
            .await;
        assert_eq!(ok.status(), 200, "{}", ok.text());
        assert_eq!(ok.json()["proofExpiresAt"], Value::Null);
        assert_eq!(ok.json()["proofKept"], false);
        assert_eq!(ok.json()["handedOver"], true);
        assert_eq!(ok.json()["runState"], "handed_over");
        let state: String = sqlx::query_scalar("SELECT state FROM ss_browser_runs WHERE id = $1")
            .bind(run)
            .fetch_one(&t.app.db.owner)
            .await
            .unwrap();
        assert_eq!(state, "handed_over");
        // The database refuses it too, whatever the API does.
        let err = sqlx::query(
            "INSERT INTO ss_browser_steps (run_id, seq, site_id, at, reported_at, label, kind, \
                 handed_over, proof_media_id, proof_expires_at) \
             VALUES ($1, 9, 'meta', now(), now(), 'x', 'other', true, $2, now())",
        )
        .bind(run)
        .bind(media)
        .execute(&t.app.db.owner)
        .await
        .expect_err("the constraint refuses a picture on a hand-over");
        assert!(
            err.to_string()
                .contains("ss_browser_steps_hand_over_keeps_no_picture"),
            "{err}"
        );
    }

    /// Guard: pictures go after 90 days, the steps and the link stay.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_proof_is_purged_after_90_days_but_the_link_stays() {
        let t = T::new().await;
        let run = t.run_id("meta").await;
        let (m1, m2) = (Uuid::new_v4(), Uuid::new_v4());
        t.media.add(m1);
        t.media.add(m2);
        let first = t
            .step_full(
                run,
                json!({"label": "Opened the planner", "kind": "fill", "proofMediaId": m1}),
            )
            .await;
        assert_eq!(first.status(), 200, "{}", first.text());
        assert_eq!(first.json()["proofExpiresAt"], "2027-03-10T08:00:00Z");
        assert_eq!(first.json()["proofKept"], true);
        assert_eq!(t.step_now(run, "post").await.status(), 200);
        assert_eq!(
            t.step_full(
                run,
                json!({"label": "Google asked for a code", "handedOver": true})
            )
            .await
            .status(),
            200
        );
        assert_eq!(
            t.step_full(
                run,
                json!({"label": "Scheduled", "kind": "other", "proofMediaId": m2})
            )
            .await
            .status(),
            200
        );
        let done = t
            .app
            .as_admin(&t.app.owner_admin)
            .post(
                &format!("/api/ss/browser/runs/{run}/finish"),
                json!({"state": "done", "resultUrl": "https://facebook.com/p/1"}),
            )
            .await;
        assert_eq!(done.status(), 200, "{}", done.text());

        t.move_to(utc(BASE) + Duration::days(89));
        assert_eq!(t.purge().await.expect("purge").purged, 0);
        assert!(t.media.exists(m1) && t.media.exists(m2));
        t.move_to(utc(BASE) + Duration::days(91));
        assert_eq!(t.purge().await.expect("purge").purged, 2);
        assert!(!t.media.exists(m1) && !t.media.exists(m2));
        let (url, state): (Option<String>, String) =
            sqlx::query_as("SELECT result_url, state FROM ss_browser_runs WHERE id = $1")
                .bind(run)
                .fetch_one(&t.app.db.owner)
                .await
                .unwrap();
        assert_eq!(url.as_deref(), Some("https://facebook.com/p/1"));
        assert_eq!(state, "done");
        assert_eq!(t.step_rows(run).await, 4);
        let kept: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ss_browser_steps WHERE run_id = $1 AND proof_media_id IS NOT NULL",
        )
        .bind(run)
        .fetch_one(&t.app.db.owner)
        .await
        .unwrap();
        assert_eq!(kept, 0);
        // The run still reads, with its steps, and says no picture is kept.
        let shown = t
            .app
            .as_admin(&t.app.owner_admin)
            .get(&format!("/api/ss/browser/runs/{run}"))
            .await;
        assert_eq!(shown.status(), 200);
        let json = shown.json();
        assert_eq!(json["steps"].as_array().unwrap().len(), 4);
        assert_eq!(json["steps"][0]["proofKept"], false);
        assert_eq!(json["resultUrl"], "https://facebook.com/p/1");
        // A second purge has nothing to do.
        assert_eq!(t.purge().await.expect("purge").purged, 0);
    }

    /// Guard (rule 1): a picture that cannot be deleted keeps its id and is tried again; the rest of
    /// the batch is still purged, and the run says it did not finish.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_a_picture_that_cannot_be_deleted_is_kept_for_the_next_run() {
        let t = T::new().await;
        let run = t.run_id("meta").await;
        let (good, bad) = (Uuid::new_v4(), Uuid::new_v4());
        t.media.add(good);
        t.media.add(bad);
        t.media.failing.lock().unwrap().insert(bad);
        for media in [good, bad] {
            let res = t
                .step_full(
                    run,
                    json!({"label": "A picture", "kind": "fill", "proofMediaId": media}),
                )
                .await;
            assert_eq!(res.status(), 200);
        }
        t.move_to(utc(BASE) + Duration::days(91));
        let err = t.purge().await.expect_err("one could not be deleted");
        match err {
            PurgeError::Media { failed, purged, .. } => assert_eq!((failed, purged), (1, 1)),
            other => panic!("{other}"),
        }
        assert!(!t.media.exists(good));
        assert!(t.media.exists(bad));
        let kept: Vec<Uuid> = sqlx::query_scalar(
            "SELECT proof_media_id FROM ss_browser_steps WHERE proof_media_id IS NOT NULL",
        )
        .fetch_all(&t.app.db.owner)
        .await
        .unwrap();
        assert_eq!(kept, [bad], "the failed picture keeps its id for the retry");
        t.media.failing.lock().unwrap().clear();
        assert_eq!(t.purge().await.expect("the retry works").purged, 1);
        assert!(!t.media.exists(bad));
    }

    /// Guard: two machines purging at once: the one that finds the lock taken does nothing.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_a_purge_that_finds_the_lock_taken_does_nothing() {
        let t = T::new().await;
        let run = t.run_id("meta").await;
        let m = Uuid::new_v4();
        t.media.add(m);
        t.step_full(
            run,
            json!({"label": "A picture", "kind": "fill", "proofMediaId": m}),
        )
        .await;
        t.move_to(utc(BASE) + Duration::days(91));
        // Another machine holds the purge lock (a session lock on its own connection).
        let mut other = t.app.db.owner.acquire().await.unwrap();
        sqlx::query("SELECT pg_advisory_lock(hashtextextended('ss_browser_proof_purge', 0))")
            .execute(&mut *other)
            .await
            .unwrap();
        let report = t.purge().await.expect("a skipped purge is not an error");
        assert!(report.skipped);
        assert_eq!(report.purged, 0);
        assert!(t.media.exists(m));
        sqlx::query("SELECT pg_advisory_unlock(hashtextextended('ss_browser_proof_purge', 0))")
            .execute(&mut *other)
            .await
            .unwrap();
        drop(other);
        assert_eq!(t.purge().await.unwrap().purged, 1);
    }

    /// Guard: the proof settings are read when the step is written.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_proof_days_and_keep_proof_are_settings() {
        let t = T::new().await;
        let run = t.run_id("meta").await;
        t.set_setting("browser.proof_days", json!(7)).await;
        let m1 = Uuid::new_v4();
        let res = t
            .step_full(
                run,
                json!({"label": "A picture", "kind": "fill", "proofMediaId": m1}),
            )
            .await;
        assert_eq!(res.json()["proofExpiresAt"], "2026-12-17T08:00:00Z");
        // Keeping proof off: the picture expires at once and the next purge removes it.
        t.set_setting("browser.keep_proof", json!(false)).await;
        let m2 = Uuid::new_v4();
        t.media.add(m2);
        let res = t
            .step_full(
                run,
                json!({"label": "Another", "kind": "fill", "proofMediaId": m2}),
            )
            .await;
        assert_eq!(res.json()["proofExpiresAt"], BASE);
        assert_eq!(t.purge().await.unwrap().purged, 1);
        assert!(!t.media.exists(m2));
    }

    /// Guard: the day list pages by keyset: five runs at one instant, pages of two, no repeat and no
    /// skip; yesterday and tomorrow are not in the day.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_history_pages_by_keyset() {
        let t = T::new().await;
        let mut want = Vec::new();
        for i in 0..5_u32 {
            let id = Uuid::from_u128(u128::from(i) + 1);
            want.push(id.to_string());
            sqlx::query(
                "INSERT INTO ss_browser_runs (id, agent_slug, site_id, summary, state, started_at, \
                     ended_at, took_seconds) VALUES ($1, 'publisher', 'meta', 'Scheduled posts', \
                     'done', $2, $2, 0)",
            )
            .bind(id)
            .bind(utc(BASE))
            .execute(&t.app.db.owner)
            .await
            .unwrap();
        }
        // 23:59:59 SAST the day before, and 00:00 SAST the day after.
        for (n, at) in [(100, "2026-12-09T21:59:59Z"), (101, "2026-12-10T22:00:00Z")] {
            sqlx::query(
                "INSERT INTO ss_browser_runs (id, agent_slug, site_id, summary, state, started_at, \
                     ended_at, took_seconds) VALUES ($1, 'publisher', 'meta', 'Other day', \
                     'done', $2, $2, 0)",
            )
            .bind(Uuid::from_u128(n))
            .bind(utc(at))
            .execute(&t.app.db.owner)
            .await
            .unwrap();
        }
        let client = t.app.as_admin(&t.app.owner_admin);
        let mut got = Vec::new();
        let mut cursor: Option<String> = None;
        let mut pages = 0;
        loop {
            let uri = match &cursor {
                None => "/api/ss/browser/runs?day=2026-12-10&limit=2".to_owned(),
                Some(c) => format!("/api/ss/browser/runs?day=2026-12-10&limit=2&cursor={c}"),
            };
            let res = client.get(&uri).await;
            assert_eq!(res.status(), 200, "{}", res.text());
            let json = res.json();
            assert_eq!(json["dayStart"], "2026-12-09T22:00:00Z");
            for run in json["runs"].as_array().unwrap() {
                got.push(run["id"].as_str().unwrap().to_owned());
                assert_eq!(run["site"]["label"], "Meta Business Suite");
            }
            pages += 1;
            match json["nextCursor"].as_str() {
                Some(next) => cursor = Some(next.to_owned()),
                None => break,
            }
            assert!(pages < 10, "the pages never end");
        }
        assert_eq!(pages, 3);
        want.reverse();
        assert_eq!(
            got, want,
            "newest first by (started, id), none twice, none missed"
        );
        // Today is the default day.
        let res = client.get("/api/ss/browser/runs").await;
        assert_eq!(res.json()["runs"].as_array().unwrap().len(), 5);
        // Bad input.
        for uri in [
            "/api/ss/browser/runs?day=tomorrow",
            "/api/ss/browser/runs?day=2026-12-10&cursor=nope",
        ] {
            assert_eq!(client.get(uri).await.status(), 400, "{uri}");
        }
    }

    /// Guard: now lists the open runs with their latest steps; a finished run leaves it.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_now_lists_open_runs_with_their_last_steps() {
        let t = T::new().await;
        let meta = t.run_id("meta").await;
        let reg = t.run_id("registrar").await;
        for i in 0..12 {
            let res = t
                .step_full(meta, json!({"label": format!("Step {i}"), "kind": "read"}))
                .await;
            assert_eq!(res.status(), 200);
        }
        let res = t
            .app
            .as_admin(&t.app.owner_admin)
            .get("/api/ss/browser/now")
            .await;
        assert_eq!(res.status(), 200);
        let runs = res.json()["runs"].as_array().unwrap().clone();
        assert_eq!(runs.len(), 2);
        let m = runs.iter().find(|r| r["id"] == json!(meta)).unwrap();
        let steps = m["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 10);
        assert_eq!(steps[0]["seq"], 3);
        assert_eq!(steps[9]["seq"], 12);
        t.finish(reg).await;
        let res = t
            .app
            .as_admin(&t.app.owner_admin)
            .get("/api/ss/browser/now")
            .await;
        assert_eq!(res.json()["runs"].as_array().unwrap().len(), 1);
    }

    /// Guard: pause and take-over need Everything, are logged, and stop the agent's steps.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_take_over_and_pause_need_everything_and_are_logged() {
        let t = T::new().await;
        let day = t.app.admin(Role::RunTheDay).await;
        let run = t.run_id("meta").await;
        for path in ["take-over", "pause"] {
            let res = t
                .app
                .as_admin(&day)
                .post(&format!("/api/ss/browser/runs/{run}/{path}"), json!({}))
                .await;
            assert_eq!(res.status(), 403, "{path}");
        }
        assert_eq!(t.activity("browser.run_paused").await, 0);
        // Run the day may read.
        assert_eq!(
            t.app
                .as_admin(&day)
                .get(&format!("/api/ss/browser/runs/{run}"))
                .await
                .status(),
            200
        );
        let owner = t.app.as_admin(&t.app.owner_admin);
        // Pause.
        let res = owner
            .post(&format!("/api/ss/browser/runs/{run}/pause"), json!({}))
            .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        assert_eq!(res.json()["paused"], true);
        let step = t.step_now(run, "read").await;
        assert_eq!(
            (
                step.status(),
                step.json()["error"].as_str().map(str::to_owned)
            ),
            (409, Some("run_paused".to_owned()))
        );
        // The site stays held while paused.
        assert_eq!(t.start_run("meta").await.status(), 409);
        let res = owner
            .post(
                &format!("/api/ss/browser/runs/{run}/pause"),
                json!({"paused": false}),
            )
            .await;
        assert_eq!(res.json()["paused"], false);
        assert_eq!(t.step_now(run, "read").await.status(), 200);
        assert_eq!(t.activity("browser.run_paused").await, 1);
        assert_eq!(t.activity("browser.run_resumed").await, 1);
        // Pausing a paused run again writes nothing more.
        owner
            .post(&format!("/api/ss/browser/runs/{run}/pause"), json!({}))
            .await;
        owner
            .post(&format!("/api/ss/browser/runs/{run}/pause"), json!({}))
            .await;
        assert_eq!(t.activity("browser.run_paused").await, 2);

        // Take over.
        let res = owner
            .post(&format!("/api/ss/browser/runs/{run}/take-over"), json!({}))
            .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        assert_eq!(res.json()["state"], "handed_over");
        assert_eq!(res.json()["takenOver"], true);
        let step = t.step_now(run, "read").await;
        assert_eq!(
            step.json()["error"].as_str().map(str::to_owned),
            Some("run_taken_over".to_owned())
        );
        let again = owner
            .post(&format!("/api/ss/browser/runs/{run}/take-over"), json!({}))
            .await;
        assert_eq!(again.status(), 409);
        assert_eq!(t.activity("browser.run_taken_over").await, 1);
        assert_eq!(t.app.db.last_activity().await.actor_kind, "person");

        // Finished runs take neither, and unknown ones are 404.
        t.finish(run).await;
        for path in ["take-over", "pause"] {
            let res = owner
                .post(&format!("/api/ss/browser/runs/{run}/{path}"), json!({}))
                .await;
            assert_eq!(res.status(), 409, "{path}");
            let res = owner
                .post(
                    &format!("/api/ss/browser/runs/{}/{path}", Uuid::new_v4()),
                    json!({}),
                )
                .await;
            assert_eq!(res.status(), 404, "{path}");
        }
    }

    /// Guard: what the Mac may send, and what is refused with a reason.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_refuse_what_they_should() {
        let t = T::new().await;
        let owner = t.app.as_admin(&t.app.owner_admin);
        let start = |body: Value| {
            let owner = &owner;
            async move { owner.post("/api/ss/browser/runs", body).await }
        };
        let err = |res: &TestResponse| res.json()["error"].as_str().map(str::to_owned);
        // A site that does not exist, and an agent that does not use the site.
        let res = start(json!({"agent": "publisher", "siteId": "nowhere", "summary": "x"})).await;
        assert_eq!(
            (res.status(), err(&res)),
            (422, Some("unknown_site".to_owned()))
        );
        let res = start(json!({"agent": "designer", "siteId": "meta", "summary": "x"})).await;
        assert_eq!(
            (res.status(), err(&res)),
            (422, Some("agent_not_for_site".to_owned()))
        );
        for body in [
            json!({"agent": "publisher", "siteId": "meta", "summary": "  "}),
            json!({"agent": "publisher", "siteId": "meta", "summary": "x".repeat(201)}),
            json!({"agent": "publisher", "siteId": "meta", "summary": "x", "plan": [1]}),
        ] {
            assert_eq!(start(body.clone()).await.status(), 422, "{body}");
        }
        assert_eq!(
            start(json!({"agent": "publisher", "siteId": "meta", "summary": "x", "extra": 1}))
                .await
                .status(),
            400
        );
        // Run the day and See money: the Mac signs in as Everything or Run the day; money may not.
        let money = t.app.admin(Role::SeeMoney).await;
        let res = t
            .app
            .as_admin(&money)
            .post(
                "/api/ss/browser/runs",
                json!({"agent": "publisher", "siteId": "meta", "summary": "x"}),
            )
            .await;
        assert_eq!(res.status(), 403);
        let res = start(
            json!({"agent": "publisher", "siteId": "meta", "summary": "Scheduling",
            "plan": {"posts": 3}, "businessId": Uuid::new_v4()}),
        )
        .await;
        assert_eq!(res.status(), 201, "{}", res.text());
        let run: Uuid = res.json()["id"].as_str().unwrap().parse().unwrap();

        // Steps.
        for (body, status, code) in [
            (json!({"label": ""}), 422, "bad_label"),
            (json!({"label": "x".repeat(201)}), 422, "bad_label"),
            (json!({"label": "x", "kind": "explode"}), 422, "bad_kind"),
        ] {
            let res = t.step_full(run, body.clone()).await;
            assert_eq!(
                (res.status(), err(&res)),
                (status, Some(code.to_owned())),
                "{body}"
            );
        }
        assert_eq!(
            t.step_full(run, json!({"label": "x", "surprise": true}))
                .await
                .status(),
            400
        );
        let res = t.step_full(Uuid::new_v4(), json!({"label": "x"})).await;
        assert_eq!(res.status(), 404);

        // Finish.
        let finish = |body: Value| {
            let owner = &owner;
            async move {
                owner
                    .post(&format!("/api/ss/browser/runs/{run}/finish"), body)
                    .await
            }
        };
        for body in [
            json!({"state": "running"}),
            json!({"state": "done", "resultUrl": "http://facebook.com/p/1"}),
            json!({"state": "done", "resultUrl": "https://face book.com"}),
            json!({"state": "done", "outcome": "x".repeat(101)}),
        ] {
            assert_eq!(finish(body.clone()).await.status(), 422, "{body}");
        }
        let res = finish(
            json!({"state": "done", "resultUrl": "https://facebook.com/p/1",
            "outcome": "Approved"}),
        )
        .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        assert_eq!(res.json()["state"], "done");
        assert_eq!(res.json()["outcome"], "Approved");
        // A retry of the same finish is the same answer; another answer is a conflict.
        let res = finish(
            json!({"state": "done", "resultUrl": "https://facebook.com/p/1",
            "outcome": "Approved"}),
        )
        .await;
        assert_eq!(res.status(), 200);
        // Same state and link but a changed outcome is another answer, not a retry.
        let res = finish(
            json!({"state": "done", "resultUrl": "https://facebook.com/p/1",
            "outcome": "Changed"}),
        )
        .await;
        assert_eq!(
            (res.status(), err(&res)),
            (409, Some("already_finished".to_owned()))
        );
        let res = finish(json!({"state": "stopped"})).await;
        assert_eq!(
            (res.status(), err(&res)),
            (409, Some("already_finished".to_owned()))
        );
        let res = t.step_now(run, "read").await;
        assert_eq!(
            (res.status(), err(&res)),
            (409, Some("run_finished".to_owned()))
        );
        let res = owner
            .post(
                &format!("/api/ss/browser/runs/{}/finish", Uuid::new_v4()),
                json!({"state": "done"}),
            )
            .await;
        assert_eq!(res.status(), 404);
    }

    /// Guard: every browser route that needs `SeeHomePipelineNeeds` refuses an admin without it.
    /// One assertion per route, so removing any one `require` fails this test at that route:
    /// GET now, GET the day list, GET one run, POST a step and POST finish.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_routes_refuse_an_admin_without_the_permission() {
        let t = T::new().await;
        let run = t.run_id("meta").await;
        let money = t.app.admin(Role::SeeMoney).await;
        let denied = t.app.as_admin(&money);
        let cases: Vec<(&str, TestResponse)> = vec![
            ("GET now", denied.get("/api/ss/browser/now").await),
            ("GET day list", denied.get("/api/ss/browser/runs").await),
            (
                "GET one run",
                denied.get(&format!("/api/ss/browser/runs/{run}")).await,
            ),
            (
                "POST step",
                denied
                    .post(
                        &format!("/api/ss/browser/runs/{run}/steps"),
                        json!({"label": "A step", "kind": "read"}),
                    )
                    .await,
            ),
            (
                "POST finish",
                denied
                    .post(
                        &format!("/api/ss/browser/runs/{run}/finish"),
                        json!({"state": "done"}),
                    )
                    .await,
            ),
        ];
        for (route, res) in &cases {
            assert_eq!(res.status(), 403, "{route}: {}", res.text());
        }
        // The refusals changed nothing: no step was written and the run is still open.
        assert_eq!(t.step_rows(run).await, 0);
        assert_eq!(t.step_now(run, "read").await.status(), 200);
        // Positive controls: the owner (Everything) may use every one of these routes.
        let owner = t.app.as_admin(&t.app.owner_admin);
        assert_eq!(owner.get("/api/ss/browser/now").await.status(), 200);
        assert_eq!(owner.get("/api/ss/browser/runs").await.status(), 200);
        assert_eq!(
            owner
                .get(&format!("/api/ss/browser/runs/{run}"))
                .await
                .status(),
            200
        );
    }

    /// Guard (rule 5 and the owner's rule): no table of the browser holds a secret column, and the
    /// two new ones are append-only in the sense that the relay's role cannot delete from them.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_tables_hold_no_secret_and_cannot_be_deleted_from() {
        let t = T::new().await;
        let columns: Vec<(String, String)> = sqlx::query_as(
            "SELECT table_name::text, column_name::text FROM information_schema.columns \
             WHERE table_schema = current_schema() AND table_name LIKE 'ss\\_browser\\_%'",
        )
        .fetch_all(&t.app.db.owner)
        .await
        .unwrap();
        assert!(columns.iter().any(|(t, _)| t == "ss_browser_runs"));
        assert!(columns.iter().any(|(t, _)| t == "ss_browser_steps"));
        for (table, column) in &columns {
            let lower = column.to_lowercase();
            for word in [
                "password",
                "secret",
                "token",
                "cookie",
                "api_key",
                "apikey",
                "credential",
                "private_key",
            ] {
                assert!(!lower.contains(word), "{table}.{column}");
            }
        }
        let run = t.run_id("meta").await;
        t.step_now(run, "read").await;
        for sql in [
            "DELETE FROM ss_browser_steps",
            "DELETE FROM ss_browser_runs",
        ] {
            let err = sqlx::query(sql)
                .execute(&t.app.db.app)
                .await
                .expect_err(sql);
            assert!(
                err.to_string().contains("permission denied"),
                "{sql}: {err}"
            );
        }
    }

    /// Seed `runs` finished runs over the 90 days before `BASE` (`per_day` a day, 10 steps each: one
    /// post, nine other steps, two of them with a picture).
    async fn seed(t: &T, runs: i64, per_day: i64) {
        sqlx::query(
            "INSERT INTO ss_browser_runs (id, agent_slug, site_id, summary, state, started_at, \
                 ended_at, took_seconds, result_url) \
             SELECT md5('run' || g)::uuid, 'publisher', \
                    (ARRAY['meta','google-business','registrar','lead-pages','maps','own-sites'])[1 + g % 6], \
                    'Scheduled posts', 'done', \
                    $1::timestamptz - (g * 86400.0 / $3) * interval '1 second', \
                    $1::timestamptz - (g * 86400.0 / $3) * interval '1 second' + interval '300 seconds', \
                    300, 'https://facebook.com/p/' || g \
             FROM generate_series(1, $2::int) g",
        )
        .bind(utc(BASE))
        .bind(runs)
        .bind(per_day as f64)
        .execute(&t.app.db.owner)
        .await
        .expect("seed runs");
        sqlx::query(
            "INSERT INTO ss_browser_steps (run_id, seq, site_id, at, reported_at, label, kind, \
                 handed_over, proof_media_id, proof_expires_at) \
             SELECT r.id, s, r.site_id, r.started_at + s * interval '30 seconds', \
                    r.started_at + s * interval '30 seconds', 'A step', \
                    CASE WHEN s = 5 THEN 'post' ELSE 'read' END, false, \
                    CASE WHEN s IN (3, 5) THEN md5(r.id::text || s)::uuid END, \
                    CASE WHEN s IN (3, 5) THEN r.started_at + s * interval '30 seconds' + interval '90 days' END \
             FROM ss_browser_runs r CROSS JOIN generate_series(1, 10) s",
        )
        .execute(&t.app.db.owner)
        .await
        .expect("seed steps");
        sqlx::raw_sql("ANALYZE ss_browser_runs; ANALYZE ss_browser_steps;")
            .execute(&t.app.db.owner)
            .await
            .expect("analyze");
    }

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

    /// Cost shape at size: 100 runs a day for 90 days with 10 steps each is 90,000 steps (SS_PERF=1:
    /// ten times that, 900,000). The pace check must read the action index (no sequential scan), the
    /// history day page the started-at index, the purge batch the proof index, and the browser now
    /// path (`list_open` plus `steps_of_runs` over one open run per site) an index each, all
    /// reading few pages and finishing inside their bars. Every statement EXPLAINed here is the
    /// production statement from `buzz_db::ss_p6::browser_runs`, never a hand copied one. Run
    /// with `--no-capture` to print the plans.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_runs_pace_history_and_purge_stay_fast_at_size() {
        let (runs, per_day) = if std::env::var("SS_PERF").as_deref() == Ok("1") {
            (90_000, 1_000)
        } else {
            (9_000, 100)
        };
        let t = T::new().await;
        seed(&t, runs, per_day).await;
        let pool = &t.app.db.owner;

        // The pace check: the production statements themselves (`action_pace_last_sql` and
        // `action_pace_count_sql`, the functions `store::action_pace` runs), bound the way the
        // code binds them (site, now, hour ago). The kinds are a literal list in the statement,
        // matching the partial index predicate: a bound `kind = ANY($n)` array cannot prove
        // that predicate, so this also pins the literal shape. Warm twice, then the third plan
        // counts.
        let pace_now = utc("2026-12-10T08:00:00Z");
        let last_prod = buzz_db::ss_p6::browser_runs::action_pace_last_sql();
        let count_prod = buzz_db::ss_p6::browser_runs::action_pace_count_sql();
        for prod in [&last_prod, &count_prod] {
            assert!(
                prod.contains("kind IN ('post', 'change', 'delete', 'buy')"),
                "the pace statement must carry the literal kind list the index is predicated on: {prod}"
            );
            assert!(!prod.contains("ANY"), "no bound array: {prod}");
        }
        let last_sql = format!("EXPLAIN (ANALYZE, BUFFERS) {last_prod}");
        let count_sql = format!("EXPLAIN (ANALYZE, BUFFERS) {count_prod}");
        for _ in 0..2 {
            sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(last_sql.clone()))
                .bind("meta")
                .bind(pace_now)
                .fetch_all(pool)
                .await
                .expect("explain pace last");
            sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(count_sql.clone()))
                .bind("meta")
                .bind(pace_now)
                .bind(pace_now - Duration::hours(1))
                .fetch_all(pool)
                .await
                .expect("explain pace count");
        }
        let last = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(last_sql.clone()))
            .bind("meta")
            .bind(pace_now)
            .fetch_all(pool)
            .await
            .expect("explain pace last")
            .join("\n");
        let count = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(count_sql.clone()))
            .bind("meta")
            .bind(pace_now)
            .bind(pace_now - Duration::hours(1))
            .fetch_all(pool)
            .await
            .expect("explain pace count")
            .join("\n");
        eprintln!("PACE last action:\n{last}\nPACE hour count:\n{count}");
        for plan in [&last, &count] {
            assert!(plan.contains("ss_browser_steps_action_idx"), "{plan}");
            assert!(!plan.contains("Seq Scan"), "{plan}");
            assert!(shared_buffers(plan) < 40, "few pages: {plan}");
        }
        let pace_ms = execution_ms(&last) + execution_ms(&count);
        assert!(pace_ms < time_bar_ms(5.0), "pace check {pace_ms} ms");

        // History: one Johannesburg day (the 100 or 1,000 runs of the day before BASE), first
        // page, as the exact production `list_day` statement with its bound parameters.
        let day_sql = format!(
            "EXPLAIN (ANALYZE, BUFFERS) {}",
            buzz_db::ss_p6::browser_runs::list_day_sql()
        );
        let day_from = utc("2026-12-08T22:00:00Z");
        let day_to = utc("2026-12-09T22:00:00Z");
        for _ in 0..2 {
            sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(day_sql.clone()))
                .bind(day_from)
                .bind(day_to)
                .bind(Option::<DateTime<Utc>>::None)
                .bind(Option::<Uuid>::None)
                .bind(51_i64)
                .fetch_all(pool)
                .await
                .expect("explain day page");
        }
        let day = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(day_sql.clone()))
            .bind(day_from)
            .bind(day_to)
            .bind(Option::<DateTime<Utc>>::None)
            .bind(Option::<Uuid>::None)
            .bind(51_i64)
            .fetch_all(pool)
            .await
            .expect("explain day page")
            .join("\n");
        eprintln!("HISTORY day page:\n{day}");
        assert!(day.contains("ss_browser_runs_started_idx"), "{day}");
        assert!(!day.contains("Seq Scan on ss_browser_runs"), "{day}");
        assert!(
            !day.contains("Sort"),
            "keyset order comes from the index: {day}"
        );
        assert!(execution_ms(&day) < time_bar_ms(50.0), "history {day}");
        // A later page of the same day, by keyset (same statement, cursor bound).
        let page2 = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(day_sql.clone()))
            .bind(day_from)
            .bind(day_to)
            .bind(Some(utc("2026-12-09T12:00:00Z")))
            .bind(Some(
                Uuid::parse_str("ffffffff-ffff-ffff-ffff-ffffffffffff").unwrap(),
            ))
            .bind(51_i64)
            .fetch_all(pool)
            .await
            .expect("explain day page 2")
            .join("\n");
        assert!(page2.contains("ss_browser_runs_started_idx"), "{page2}");
        assert!(!page2.contains("Sort"), "{page2}");

        // Purge: a batch of 500 expired pictures, oldest first, as the exact production
        // `expired_proofs` statement with its bound parameters.
        let expired_sql = format!(
            "EXPLAIN (ANALYZE, BUFFERS) {}",
            buzz_db::ss_p6::browser_runs::EXPIRED_PROOFS_SQL
        );
        let purge_now = utc("2027-01-20T08:00:00Z");
        for _ in 0..2 {
            sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(expired_sql.clone()))
                .bind(purge_now)
                .bind(Option::<DateTime<Utc>>::None)
                .bind(Option::<Uuid>::None)
                .bind(Option::<i32>::None)
                .bind(500_i64)
                .fetch_all(pool)
                .await
                .expect("explain purge batch");
        }
        let expired = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(expired_sql.clone()))
            .bind(purge_now)
            .bind(Option::<DateTime<Utc>>::None)
            .bind(Option::<Uuid>::None)
            .bind(Option::<i32>::None)
            .bind(500_i64)
            .fetch_all(pool)
            .await
            .expect("explain purge batch")
            .join("\n");
        eprintln!("PURGE batch:\n{expired}");
        assert!(expired.contains("ss_browser_steps_proof_idx"), "{expired}");
        assert!(!expired.contains("Seq Scan"), "{expired}");
        assert!(!expired.contains("Sort"), "{expired}");
        assert!(execution_ms(&expired) < time_bar_ms(200.0), "{expired}");

        // The browser now path (`GET /api/ss/browser/now`): the production `list_open` and
        // `steps_of_runs` statements over the seeded history plus one open run per site (the
        // most `list_open` can ever return), each with 12 steps.
        sqlx::query(
            "INSERT INTO ss_browser_runs (id, agent_slug, site_id, summary, state, started_at) \
             SELECT md5('open-run' || g)::uuid, 'publisher', \
                    (ARRAY['meta','google-business','registrar','lead-pages','maps','own-sites'])[g], \
                    'Open run', 'preparing', $1::timestamptz - g * interval '1 minute' \
             FROM generate_series(1, 6) g",
        )
        .bind(utc(BASE))
        .execute(pool)
        .await
        .expect("seed open runs");
        sqlx::query(
            "INSERT INTO ss_browser_steps (run_id, seq, site_id, at, reported_at, label, kind, \
                 handed_over) \
             SELECT r.id, s, r.site_id, r.started_at + s * interval '30 seconds', \
                    r.started_at + s * interval '30 seconds', 'A step', \
                    CASE WHEN s = 5 THEN 'post' ELSE 'read' END, false \
             FROM ss_browser_runs r CROSS JOIN generate_series(1, 12) s \
             WHERE r.id IN (SELECT md5('open-run' || g)::uuid FROM generate_series(1, 6) g)",
        )
        .execute(pool)
        .await
        .expect("seed open steps");
        sqlx::raw_sql("ANALYZE ss_browser_runs; ANALYZE ss_browser_steps;")
            .execute(pool)
            .await
            .expect("analyze now path");
        let open_now_sql = format!(
            "EXPLAIN (ANALYZE, BUFFERS) {}",
            buzz_db::ss_p6::browser_runs::list_open_sql()
        );
        for _ in 0..2 {
            sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(open_now_sql.clone()))
                .fetch_all(pool)
                .await
                .expect("explain list_open");
        }
        let now_list = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(open_now_sql))
            .fetch_all(pool)
            .await
            .expect("explain list_open")
            .join("\n");
        eprintln!("NOW list_open:\n{now_list}");
        assert!(
            now_list.contains("ss_browser_runs_one_open_per_site")
                || now_list.contains("ss_browser_runs_started_idx"),
            "the now list must read an index, not the runs table:\n{now_list}"
        );
        assert!(
            !now_list.contains("Seq Scan on ss_browser_runs"),
            "{now_list}"
        );
        assert!(shared_buffers(&now_list) < 100, "few pages: {now_list}");
        assert!(
            execution_ms(&now_list) < time_bar_ms(50.0),
            "now list {} ms",
            execution_ms(&now_list)
        );
        let open_ids: Vec<Uuid> = sqlx::query_scalar(
            "SELECT id FROM ss_browser_runs WHERE ended_at IS NULL ORDER BY started_at",
        )
        .fetch_all(pool)
        .await
        .expect("open run ids");
        assert_eq!(open_ids.len(), 6);
        let steps_sql = format!(
            "EXPLAIN (ANALYZE, BUFFERS) {}",
            buzz_db::ss_p6::browser_runs::steps_of_runs_sql()
        );
        for _ in 0..2 {
            sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(steps_sql.clone()))
                .bind(&open_ids)
                .bind(10_i64)
                .fetch_all(pool)
                .await
                .expect("explain steps_of_runs");
        }
        let now_steps = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(steps_sql))
            .bind(&open_ids)
            .bind(10_i64)
            .fetch_all(pool)
            .await
            .expect("explain steps_of_runs")
            .join("\n");
        eprintln!("NOW steps_of_runs:\n{now_steps}");
        assert!(
            !now_steps.contains("Seq Scan on ss_browser_steps"),
            "the now steps must read the steps primary key, not the table:\n{now_steps}"
        );
        assert!(shared_buffers(&now_steps) < 200, "few pages: {now_steps}");
        assert!(
            execution_ms(&now_steps) < time_bar_ms(50.0),
            "now steps {} ms",
            execution_ms(&now_steps)
        );

        // The real purge, end to end, over the seeded rows: a batch is 500 pictures.
        t.move_to(utc("2027-01-20T08:00:00Z"));
        let started = std::time::Instant::now();
        let report = t.purge().await.expect("purge");
        let took = started.elapsed().as_secs_f64() * 1000.0;
        eprintln!(
            "PURGE end to end: {} pictures in {took:.1} ms ({} batches of at most 500)",
            report.purged,
            purge::MAX_BATCHES
        );
        assert!(report.purged > 0 && report.purged <= 500 * u64::from(purge::MAX_BATCHES));
    }
}
