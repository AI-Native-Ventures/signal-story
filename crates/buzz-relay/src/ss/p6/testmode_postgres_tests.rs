//! Postgres-backed proofs for P6-T28: the effect guard, the job stamp and the full controls.
//!
//! Every test is `#[ignore = "requires Postgres"]`; the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name contains `postgres_tests`). Test names start with
//! `testmode_` so `cargo nextest run -p buzz-relay -E 'test(/testmode_/)'` finds them.

#[allow(clippy::module_inception)]
mod postgres_tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;
    use chrono::{DateTime, Utc};
    use serde_json::{json, Value};
    use uuid::Uuid;

    use buzz_core::ss::jobs::AgentSlug;
    use buzz_core::ss::roles::Role;

    use crate::ss::connections::{CheckResult, Checks, ConnectionKind, HealthCheck};
    use crate::ss::p6::budgets::usage::BOARD_ORDER;
    use crate::ss::p6::testmode::{
        guard, guard_for_job, stamp_claim, Access, EffectCtx, EffectKind, Guard, GuardError,
    };
    use crate::ss::test_support::TestApp;

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("test instant")
            .with_timezone(&Utc)
    }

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

    struct T {
        app: TestApp,
    }

    impl T {
        async fn with_app(app: TestApp) -> Self {
            let mut conn = app.db.app.acquire().await.expect("acquire");
            for slug in BOARD_ORDER {
                buzz_db::ss_admins::insert_agent(&mut conn, slug, app.owner_admin.id, 100)
                    .await
                    .expect("insert the agent");
            }
            drop(conn);
            app.clock.set(utc(NOW));
            Self { app }
        }

        async fn new() -> Self {
            Self::with_app(TestApp::new().await).await
        }

        fn ctx(&self, agent: &str) -> EffectCtx<'static> {
            EffectCtx {
                agent: AgentSlug::parse(agent).expect("an agent"),
                job_id: None,
                now: utc(NOW),
                summary: "Would have done the thing",
                details: json!({"business": "b1"}),
            }
        }

        async fn put(&self, body: Value) -> u16 {
            self.app
                .as_admin(&self.app.owner_admin)
                .put("/api/ss/test-mode", body)
                .await
                .status()
        }

        async fn set_global(&self, on: bool) {
            assert_eq!(self.put(json!({"global": on})).await, 200);
        }

        async fn set_agent(&self, agent: &str, on: bool) {
            assert_eq!(self.put(json!({"agents": {agent: on}})).await, 200);
        }

        /// One guard call in its own transaction.
        async fn guard(&self, kind: EffectKind, agent: &str) -> Guard {
            let mut tx = self.app.db.app.begin().await.expect("begin");
            let answer = guard(&mut tx, kind, self.ctx(agent))
                .await
                .expect("the guard answers");
            tx.commit().await.expect("commit");
            answer
        }

        async fn guard_for_job(&self, job: Uuid, kind: EffectKind, agent: &str) -> Guard {
            let mut tx = self.app.db.app.begin().await.expect("begin");
            let answer = guard_for_job(&mut tx, job, kind, self.ctx(agent))
                .await
                .expect("the guard answers");
            tx.commit().await.expect("commit");
            answer
        }

        async fn is_suppressed(&self, kind: EffectKind, agent: &str) -> bool {
            self.guard(kind, agent).await.is_suppressed()
        }

        /// A job of `agent` as the claim leaves it, stamped the way the claim stamps it.
        async fn claim(&self, agent: &str) -> Uuid {
            let id = Uuid::new_v4();
            sqlx::query(
                "INSERT INTO ss_agent_jobs (id, agent_slug, job_type, status, origin_kind, \
                     origin_ref, dedupe_key, attempts) \
                 VALUES ($1, $2, 'test_job', 'claimed', 'rule', 'test', $3, 0)",
            )
            .bind(id)
            .bind(agent)
            .bind(format!("testmode-{id}"))
            .execute(&self.app.db.owner)
            .await
            .expect("insert the job");
            let mut tx = self.app.db.app.begin().await.expect("begin");
            stamp_claim(&mut tx, id, AgentSlug::parse(agent).unwrap())
                .await
                .expect("stamp");
            tx.commit().await.expect("commit");
            id
        }

        async fn effect_rows(&self) -> i64 {
            sqlx::query_scalar("SELECT count(*) FROM ss_test_effects")
                .fetch_one(&self.app.db.owner)
                .await
                .expect("count effects")
        }

        async fn activity_count(&self, action: &str) -> i64 {
            sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
                .bind(action)
                .fetch_one(&self.app.db.owner)
                .await
                .expect("count activity")
        }
    }

    /// Guard (with its positive control): with the global switch on all twelve kinds are suppressed
    /// and leave twelve rows and twelve activity lines; with it off the same twelve proceed and leave
    /// nothing, so the empty result above is not an empty guard.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn testmode_every_effect_kind_is_suppressed_in_test_mode() {
        let t = T::new().await;
        // Control first: switch off, every kind goes ahead and nothing is recorded.
        for kind in EffectKind::ALL {
            assert_eq!(t.guard(kind, "designer").await, Guard::Proceed, "{kind:?}");
        }
        assert_eq!(t.effect_rows().await, 0);
        assert_eq!(t.activity_count("test.suppressed").await, 0);

        t.set_global(true).await;
        for kind in EffectKind::ALL {
            let g = t.guard(kind, "designer").await;
            assert!(matches!(g, Guard::Suppressed { .. }), "{kind:?}");
        }
        assert_eq!(t.effect_rows().await, 12);
        assert_eq!(t.activity_count("test.suppressed").await, 12);
        let kinds: Vec<String> = sqlx::query_scalar("SELECT kind FROM ss_test_effects ORDER BY id")
            .fetch_all(&t.app.db.owner)
            .await
            .unwrap();
        let want: Vec<&str> = EffectKind::ALL.iter().map(|k| k.as_str()).collect();
        assert_eq!(kinds, want);
        // What the row and the line say.
        let (agent, summary, details, at): (String, String, Value, DateTime<Utc>) = sqlx::query_as(
            "SELECT agent_slug, summary, details, at FROM ss_test_effects ORDER BY id LIMIT 1",
        )
        .fetch_one(&t.app.db.owner)
        .await
        .unwrap();
        assert_eq!(agent, "designer");
        assert_eq!(summary, "Would have done the thing");
        assert_eq!(details, json!({"business": "b1"}));
        assert_eq!(at, utc(NOW));
        let line = t.app.db.last_activity().await;
        assert_eq!(line.target_kind, "agent");
        assert_eq!(line.target_id, "designer");
        assert_eq!(line.actor_kind, "agent");
        assert_eq!(line.details["effect"], "github_or_cloudflare_write");
    }

    /// Guard: the per-agent switch touches only that agent.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn testmode_per_agent_flag_only_touches_that_agent() {
        let t = T::new().await;
        t.set_agent("publisher", true).await;
        assert!(t.is_suppressed(EffectKind::PostSchedule, "publisher").await);
        assert!(!t.is_suppressed(EffectKind::EmailSend, "bookkeeper").await);
        assert_eq!(t.effect_rows().await, 1);
        // And off again.
        t.set_agent("publisher", false).await;
        assert!(!t.is_suppressed(EffectKind::PostSchedule, "publisher").await);
    }

    /// Guard: a job claimed in test mode stays in test mode after the switch goes off, and a job
    /// claimed live is not stamped.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn testmode_a_job_claimed_in_test_mode_stays_in_test_mode_after_the_switch_goes_off() {
        let t = T::new().await;
        t.set_global(true).await;
        let job = t.claim("designer").await;
        t.set_global(false).await;
        let g = t
            .guard_for_job(job, EffectKind::WebsiteLive, "designer")
            .await;
        assert!(matches!(g, Guard::Suppressed { .. }));
        // The row names the job, and the line says it was the stamp.
        let row_job: Option<Uuid> = sqlx::query_scalar("SELECT job_id FROM ss_test_effects")
            .fetch_one(&t.app.db.owner)
            .await
            .unwrap();
        assert_eq!(row_job, Some(job));
        assert_eq!(t.app.db.last_activity().await.details["byStamp"], true);
        // Control: the same effect with no job is live now that the switch is off.
        assert_eq!(
            t.guard(EffectKind::WebsiteLive, "designer").await,
            Guard::Proceed
        );
        // A job claimed after the switch went off is live, and a second claim of the stamped job in
        // a live moment does not take its stamp off.
        let live = t.claim("designer").await;
        assert_eq!(
            t.guard_for_job(live, EffectKind::WebsiteLive, "designer")
                .await,
            Guard::Proceed
        );
        let mut tx = t.app.db.app.begin().await.unwrap();
        assert!(!stamp_claim(&mut tx, live, AgentSlug::Designer)
            .await
            .unwrap());
        assert!(stamp_claim(&mut tx, job, AgentSlug::Designer)
            .await
            .unwrap());
        tx.commit().await.unwrap();
        assert!(t.is_stamped(job).await);
    }

    impl T {
        async fn is_stamped(&self, job: Uuid) -> bool {
            sqlx::query_scalar("SELECT test_mode_at_claim FROM ss_agent_jobs WHERE id = $1")
                .bind(job)
                .fetch_one(&self.app.db.owner)
                .await
                .unwrap()
        }
    }

    /// Guard: stamping a claim refuses a job that does not exist and a job of another agent,
    /// instead of silently reporting "not stamped" for both.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn testmode_stamp_claim_refuses_a_missing_job_and_another_agents_job() {
        let t = T::new().await;
        t.set_global(true).await;
        let mut tx = t.app.db.app.begin().await.unwrap();
        let err = stamp_claim(&mut tx, Uuid::new_v4(), AgentSlug::Designer)
            .await
            .expect_err("no such job");
        assert!(matches!(err, GuardError::NoSuchJob), "{err}");
        drop(tx);
        let job = t.claim("scout").await;
        let mut tx = t.app.db.app.begin().await.unwrap();
        let err = stamp_claim(&mut tx, job, AgentSlug::Designer)
            .await
            .expect_err("another agent's job");
        assert!(matches!(err, GuardError::WrongAgent), "{err}");
        drop(tx);
        // The right agent still stamps.
        let mut tx = t.app.db.app.begin().await.unwrap();
        assert!(stamp_claim(&mut tx, job, AgentSlug::Scout).await.unwrap());
        tx.commit().await.unwrap();
        assert!(t.is_stamped(job).await);
    }

    /// Guard: switching test mode ON in the middle of a job blocks its next effect.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn testmode_turning_it_on_mid_job_blocks_the_next_effect() {
        let t = T::new().await;
        let job = t.claim("publisher").await;
        assert!(!t.is_stamped(job).await);
        assert_eq!(
            t.guard_for_job(job, EffectKind::PostSchedule, "publisher")
                .await,
            Guard::Proceed
        );
        t.set_global(true).await;
        assert!(matches!(
            t.guard_for_job(job, EffectKind::PostSchedule, "publisher")
                .await,
            Guard::Suppressed { .. }
        ));
        // The agent's own switch does the same.
        t.set_global(false).await;
        t.set_agent("publisher", true).await;
        assert!(t
            .guard_for_job(job, EffectKind::ReviewReplyPost, "publisher")
            .await
            .is_suppressed());
    }

    /// A health check that counts its calls.
    struct CountingCheck(Arc<AtomicUsize>);

    #[async_trait]
    impl HealthCheck for CountingCheck {
        fn kind(&self) -> ConnectionKind {
            ConnectionKind::parse("github").expect("a real kind")
        }

        async fn check(&self, _secret: Option<&str>, _config: &Value) -> CheckResult {
            self.0.fetch_add(1, Ordering::SeqCst);
            CheckResult::Ok { detail: json!({}) }
        }
    }

    /// A mailer that records instead of sending (the access sends below).
    #[derive(Clone, Default)]
    struct RecordingMailer {
        sent: Arc<Mutex<Vec<(String, String, String)>>>,
    }

    #[async_trait]
    impl crate::ss::email::EmailSender for RecordingMailer {
        async fn send(
            &self,
            to: &str,
            _subject: &str,
            html: &str,
            text: &str,
        ) -> Result<String, crate::ss::email::MailError> {
            self.sent.lock().expect("mailer lock").push((
                to.to_owned(),
                html.to_owned(),
                text.to_owned(),
            ));
            Ok("mail_test".to_owned())
        }
    }

    /// A socket closer that does nothing (no device route is exercised here).
    struct QuietCloser;

    #[async_trait]
    impl crate::ss::session::SocketCloser for QuietCloser {
        async fn close_device(&self, _pubkey_hex: &str) -> crate::ss::session::CloseOutcome {
            crate::ss::session::CloseOutcome {
                closed: 0,
                others_told: true,
            }
        }
    }

    /// Every `.rs` file under `dir`, recursively.
    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("read a source directory") {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// Test code may name the guard: files named `*_tests.rs` and `tests.rs`, and anything under
    /// a `tests` directory (the same rule the jobs allowlist scan uses).
    fn is_test_file(path: &std::path::Path) -> bool {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        name == "tests.rs"
            || name.ends_with("_tests.rs")
            || path.components().any(|c| c.as_os_str() == "tests")
    }

    /// The source with every `//` comment removed (a comment that names the guard is not a
    /// call).
    fn without_comments(source: &str) -> String {
        source
            .lines()
            .map(|line| line.split("//").next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Does this production source name the test-mode guard? The distinctive identifiers
    /// (`EffectKind`, `guard_for_job`, `stamp_claim`) anywhere, or a `testmode::` path to the
    /// guard, its kinds, a brace list holding them, or a glob.
    fn names_the_guard(source: &str) -> bool {
        if source.contains("EffectKind")
            || source.contains("guard_for_job")
            || source.contains("stamp_claim")
        {
            return true;
        }
        let needle = "testmode::";
        source.match_indices(needle).any(|(at, _)| {
            let rest = &source[at + needle.len()..];
            rest.starts_with("guard")
                || rest.starts_with("EffectKind")
                || rest.starts_with('*')
                || (rest.starts_with('{')
                    && rest.find('}').is_some_and(|end| {
                        let list = &rest[..end];
                        list.contains("guard")
                            || list.contains("EffectKind")
                            || list.contains("stamp_claim")
                            || list.contains('*')
                    }))
        })
    }

    /// The production part of a source: everything before its `#[cfg(test)]` section (the
    /// convention here is tests at the end of the file), comments removed.
    fn production_part(source: &str) -> String {
        let cut = source
            .lines()
            .position(|l| l.trim() == "#[cfg(test)]")
            .map(|line| source.lines().take(line).map(str::len).sum::<usize>() + line)
            .unwrap_or(source.len());
        without_comments(&source[..cut.min(source.len())])
    }

    /// The offenders among `(name, source)` pairs: the ones whose production part names the
    /// guard.
    fn guard_offenders(sources: &[(String, String)]) -> Vec<String> {
        sources
            .iter()
            .filter(|(_, text)| names_the_guard(&production_part(text)))
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Guard: test mode stops agent work, not access. With it fully on, a health check runs
    /// (through the real route) and the three access sends really send through their real routes
    /// (a sign-in link, an admin invite, a WhatsApp code), leaving no effect rows; and a
    /// whole-tree scan proves no non-test file outside the test-mode area names the guard, with
    /// positive controls taken from the real guard source.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn testmode_access_is_never_blocked() {
        let calls = Arc::new(AtomicUsize::new(0));
        let app =
            TestApp::with_checks(Checks::new().with(Arc::new(CountingCheck(calls.clone())))).await;
        let t = T::with_app(app).await;
        t.set_global(true).await;
        for agent in BOARD_ORDER {
            t.set_agent(agent, true).await;
        }
        let res = t
            .app
            .as_admin(&t.app.owner_admin)
            .post(
                "/api/ss/connections/github",
                json!({"secret": "ghp_0123456789abcdef", "config": {"org": "example-org"}}),
            )
            .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        assert_eq!(res.json()["status"], "healthy");
        assert_eq!(calls.load(Ordering::SeqCst), 1, "the health check ran");
        let res = t
            .app
            .as_admin(&t.app.owner_admin)
            .post("/api/ss/connections/github/check", json!({}))
            .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        // A manual check inside a minute of the last one is coalesced, not re-run.
        assert_eq!(res.json()["skipped"], true);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        // The claim reads the database clock, so backdate the last check by 61 seconds.
        sqlx::query(
            "UPDATE ss_connections SET last_checked_at = now() - interval '61 seconds' \
             WHERE kind = 'github'",
        )
        .execute(&t.app.db.owner)
        .await
        .expect("backdate the last check");
        let res = t
            .app
            .as_admin(&t.app.owner_admin)
            .post("/api/ss/connections/github/check", json!({}))
            .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        assert_eq!(res.json()["skipped"], false);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert_eq!(
            t.effect_rows().await,
            0,
            "no access was recorded as an effect"
        );

        // None of the 12 guarded kinds is an access kind, and the four access kinds are not guarded.
        assert_eq!(Access::ALL.len(), 4);
        for kind in EffectKind::ALL {
            let name = kind.as_str();
            assert!(
                !name.contains("sign_in") && !name.contains("invite") && !name.contains("health"),
                "{name}"
            );
        }

        // The three access sends through their real routes, test mode fully on: a sign-in
        // link (`POST /api/ss/auth/link`), an admin invite (`POST /api/ss/admins/invites`)
        // and a WhatsApp sign-in code (`POST /api/ss/team/auth/code`). Each must really send.
        let redis_url = std::env::var("BUZZ_TEST_REDIS_URL")
            .unwrap_or_else(|_| "redis://127.0.0.1:6379".to_owned());
        let redis = deadpool_redis::Config::from_url(&redis_url)
            .create_pool(Some(deadpool_redis::Runtime::Tokio1))
            .expect("redis pool");
        let mailer = RecordingMailer::default();
        let auth = Arc::new(crate::ss::session::SsAuth {
            pool: t.app.db.app.clone(),
            redis: redis.clone(),
            limiter: Arc::new(buzz_pubsub::rate_limiter::RedisRateLimiter::new(
                redis.clone(),
            )),
            replay: Arc::new(buzz_pubsub::RedisNip98ReplayGuard::new(redis.clone())),
            mailer: Arc::new(mailer.clone()),
            closer: Arc::new(QuietCloser),
            origin: Some("https://api.example.test".to_owned()),
            hash_key: Some(rand::random::<[u8; 32]>()),
            link_ttl: std::time::Duration::from_secs(15 * 60),
            delivery: crate::ss::session::Delivery::Inline,
            connections: crate::ss::connections::ConnectionsState::new(
                t.app.db.app.clone(),
                None,
                Arc::new(crate::ss::connections::Checks::new()),
            ),
            clock: Arc::new(crate::ss::invites::SystemClock),
        });
        let access_routes = crate::ss::auth_link::router(Arc::clone(&auth))
            .merge(crate::ss::invites::admin_router(auth));
        let client = t.app.client_for(access_routes, &t.app.owner_admin);
        let res = client
            .post("/api/ss/auth/link", json!({"email": "ada@example.test"}))
            .await;
        assert_eq!(res.status(), 202, "{}", res.text());
        {
            let sent = mailer.sent.lock().expect("mailer lock");
            assert_eq!(sent.len(), 1, "the sign-in link mail was sent");
            assert_eq!(sent[0].0, "ada@example.test");
            assert!(
                sent[0].2.contains("/auth/link?t="),
                "the mail carries the link: {}",
                sent[0].2
            );
        }
        let res = client
            .post(
                "/api/ss/admins/invites",
                json!({"email": "invitee@example.test", "role": "run_the_day", "name": "Invited Person"}),
            )
            .await;
        assert_eq!(res.status(), 201, "{}", res.text());
        {
            let sent = mailer.sent.lock().expect("mailer lock");
            assert_eq!(sent.len(), 2, "the invite mail was sent");
            assert_eq!(sent[1].0, "invitee@example.test");
            assert!(
                sent[1].2.contains("/auth/invite?t="),
                "the mail carries the invite link: {}",
                sent[1].2
            );
        }
        // The WhatsApp code through the real team auth router over the same database, with a
        // recording notices port (the same mounting the entrepreneur auth tests use).
        {
            use tower::ServiceExt;

            use crate::ss::entrepreneurs::ports::NoticesCall;
            let (ports, fakes) = crate::ss::entrepreneurs::ports::Ports::fakes();
            let team = Arc::new(
                crate::ss::entrepreneurs::auth::TeamAuth::new(
                    redis.clone(),
                    rand::random::<[u8; 32]>(),
                    "team.example.test",
                    false,
                )
                .with_delivery(crate::ss::session::Delivery::Inline),
            );
            let clock: Arc<dyn buzz_core::ss::clock::Clock> = t.app.clock.clone();
            let state = crate::ss::entrepreneurs::EntrepreneurState::new(
                t.app.db.app.clone(),
                ports,
                clock,
            );
            let team_router = crate::ss::entrepreneurs::auth::with_team(
                crate::ss::entrepreneurs::auth::routes(),
                team,
            )
            .with_state(state);
            sqlx::query(
                "INSERT INTO ss_entrepreneurs (name, cell, status) \
                 VALUES ('Test Person', '+27735550118', 'active')",
            )
            .execute(&t.app.db.owner)
            .await
            .expect("insert the entrepreneur");
            let request = axum::http::Request::builder()
                .method(axum::http::Method::POST)
                .uri("/api/ss/team/auth/code")
                .header("content-type", "application/json")
                .header("origin", "https://team.example.test")
                .header("fly-client-ip", "10.9.8.7")
                .body(axum::body::Body::from(
                    json!({"cell": "+27735550118"}).to_string(),
                ))
                .expect("build the request");
            let response = team_router
                .oneshot(request)
                .await
                .expect("the router answers");
            assert_eq!(response.status().as_u16(), 202);
            let codes: Vec<(String, String)> = fakes
                .notices
                .calls
                .calls()
                .into_iter()
                .filter_map(|call| match call {
                    NoticesCall::Code { cell, code, .. } => Some((cell, code)),
                    _ => None,
                })
                .collect();
            assert_eq!(codes.len(), 1, "the WhatsApp code was sent");
            assert_eq!(codes[0].0, "+27735550118");
            assert_eq!(codes[0].1.len(), 6);
        }
        assert_eq!(
            t.effect_rows().await,
            0,
            "no access send was recorded as an effect"
        );

        // The whole-tree scan: every non-test file under `src/ss` outside the test-mode area
        // itself must not name the guard, so a guard call added to a new or moved access
        // sender (or anywhere else) fails here. There is no fixed filename list any more.
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ss");
        let mut paths = Vec::new();
        rust_files(&root, &mut paths);
        assert!(
            paths.len() > 100,
            "the scan found the ss tree ({})",
            paths.len()
        );
        let sources: Vec<(String, String)> = paths
            .iter()
            .filter(|path| !is_test_file(path))
            .filter(|path| {
                // The test-mode area itself (its api, effects, guard and mod files) is the
                // one place that may name the guard.
                !path
                    .strip_prefix(&root)
                    .unwrap_or(path)
                    .starts_with("p6/testmode/")
            })
            .map(|path| {
                (
                    path.strip_prefix(&root)
                        .unwrap_or(path)
                        .display()
                        .to_string(),
                    std::fs::read_to_string(path).expect("read a source"),
                )
            })
            .collect();
        assert!(
            sources.iter().any(|(name, _)| name == "auth_link.rs"),
            "the scan covers the sign-in link sender"
        );
        assert!(
            sources.iter().any(|(name, _)| name == "invites.rs"),
            "the scan covers the invite sender"
        );
        assert!(
            sources
                .iter()
                .any(|(name, _)| name == "entrepreneurs/auth.rs"),
            "the scan covers the WhatsApp code sender"
        );
        let offenders = guard_offenders(&sources);
        assert!(
            offenders.is_empty(),
            "these non-test files name the test-mode guard: {offenders:?}"
        );
        // Positive controls from real code: the guard's own source, presented as a sender,
        // is caught, and so is the real sign-in link sender with one real guard line from
        // `guard.rs` added to it.
        let guard_source =
            std::fs::read_to_string(root.join("p6/testmode/guard.rs")).expect("read guard.rs");
        assert_eq!(
            guard_offenders(&[("auth_link.rs".to_owned(), guard_source.clone())]),
            ["auth_link.rs"]
        );
        let real_line = guard_source
            .lines()
            .find(|l| l.contains("EffectKind"))
            .expect("a real guard line")
            .trim()
            .to_owned();
        let auth_link =
            std::fs::read_to_string(root.join("auth_link.rs")).expect("read auth_link.rs");
        let mutated = format!(
            "{}\nfn sender() {{ let _kind = {real_line} }}\n",
            production_part(&auth_link)
        );
        assert_eq!(
            guard_offenders(&[("auth_link.rs".to_owned(), mutated)]),
            ["auth_link.rs"]
        );
    }

    /// Guard: only Everything switches it, every real change is logged, and a bad request changes
    /// nothing.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn testmode_only_everything_can_switch_it_and_it_is_logged() {
        let t = T::new().await;
        let day = t.app.admin(Role::RunTheDay).await;
        let money = t.app.admin(Role::SeeMoney).await;
        let res = t
            .app
            .as_admin(&day)
            .put("/api/ss/test-mode", json!({"global": true}))
            .await;
        assert_eq!(res.status(), 403);
        assert_eq!(
            t.app
                .as_admin(&money)
                .put("/api/ss/test-mode", json!({"global": true}))
                .await
                .status(),
            403
        );
        assert_eq!(t.activity_count("test_mode.changed").await, 0);
        assert!(!t.is_suppressed(EffectKind::EmailSend, "scout").await);

        // Everyone who sees Home reads it; Run the day can.
        let res = t.app.as_admin(&day).get("/api/ss/test-mode").await;
        assert_eq!(res.status(), 200);
        assert_eq!(res.json()["global"], false);
        assert_eq!(res.json()["agents"]["publisher"], false);
        assert_eq!(
            t.app
                .as_admin(&money)
                .get("/api/ss/test-mode")
                .await
                .status(),
            403
        );

        // Everything switches it and it is logged with the scope and the new value.
        let res = t
            .app
            .as_admin(&t.app.owner_admin)
            .put("/api/ss/test-mode", json!({"global": true}))
            .await;
        assert_eq!(res.status(), 200);
        assert_eq!(res.json()["global"], true);
        let line = t.app.db.last_activity().await;
        assert_eq!(line.details["scope"], "global");
        assert_eq!(line.details["from"], false);
        assert_eq!(line.details["to"], true);
        assert_eq!(line.actor_kind, "person");
        assert_eq!(t.activity_count("test_mode.changed").await, 1);
        // The same value again writes nothing.
        t.set_global(true).await;
        assert_eq!(t.activity_count("test_mode.changed").await, 1);
        // An agent switch is logged with the agent.
        t.set_agent("scout", true).await;
        let line = t.app.db.last_activity().await;
        assert_eq!(line.details["scope"], "agent");
        assert_eq!(line.details["agent"], "scout");
        assert_eq!(line.details["to"], true);

        // A bad request changes nothing, including the good part of it (one action, one write).
        for body in [
            json!({}),
            json!({"agents": {}}),
            json!({"global": "yes"}),
            json!({"extra": 1}),
        ] {
            assert_eq!(t.put(body.clone()).await, 400, "{body}");
        }
        t.set_global(false).await;
        assert_eq!(
            t.put(json!({"global": true, "agents": {"nobody": true}}))
                .await,
            422
        );
        let res = t
            .app
            .as_admin(&t.app.owner_admin)
            .get("/api/ss/test-mode")
            .await;
        assert_eq!(
            res.json()["global"],
            false,
            "the refused save changed nothing"
        );
    }

    /// Guard: the minimal Phase 2 routes and the full controls are the same two switches.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn testmode_the_phase_two_switches_are_the_same_switches() {
        use buzz_core::ss::p2_runtime::TESTMODE_GLOBAL_KEY;

        use crate::ss::activity::Actor;
        let t = T::new().await;
        // Flip the switch through the settings seam the Phase 2 route uses (`set_switch` calls
        // `settings::change_conn`); TestApp does not mount the Phase 2 router.
        let mut tx = t.app.db.app.begin().await.expect("begin");
        crate::ss::settings::change_conn(
            &mut tx,
            TESTMODE_GLOBAL_KEY,
            json!(true),
            Actor::admin(t.app.owner_admin.id),
        )
        .await
        .expect("flip the Phase 2 switch");
        tx.commit().await.expect("commit");
        assert!(
            t.is_suppressed(EffectKind::PayfastCharge, "bookkeeper")
                .await
        );
        let res = t
            .app
            .as_admin(&t.app.owner_admin)
            .get("/api/ss/test-mode")
            .await;
        assert_eq!(res.json()["global"], true);
    }

    /// Guard (rule 5): a suppression is written in the caller's transaction: rolled back with it.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn testmode_a_suppression_is_in_the_callers_transaction() {
        let t = T::new().await;
        t.set_global(true).await;
        let mut tx = t.app.db.app.begin().await.unwrap();
        let g = guard(&mut tx, EffectKind::DomainBuy, t.ctx("designer"))
            .await
            .unwrap();
        assert!(g.is_suppressed());
        tx.rollback().await.unwrap();
        assert_eq!(t.effect_rows().await, 0);
        assert_eq!(t.activity_count("test.suppressed").await, 0);
    }

    /// Guard: a job effect needs the job to exist and to be the agent's own; the summary is cut and
    /// a details value that is not an object is stored as an empty one.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn testmode_the_guard_refuses_a_wrong_job_and_bounds_what_it_records() {
        let t = T::new().await;
        t.set_global(true).await;
        let mut tx = t.app.db.app.begin().await.unwrap();
        let err = guard_for_job(
            &mut tx,
            Uuid::new_v4(),
            EffectKind::EmailSend,
            t.ctx("scout"),
        )
        .await
        .expect_err("no such job");
        assert!(matches!(err, GuardError::NoSuchJob), "{err}");
        drop(tx);
        let job = t.claim("scout").await;
        let mut tx = t.app.db.app.begin().await.unwrap();
        let err = guard_for_job(&mut tx, job, EffectKind::EmailSend, t.ctx("designer"))
            .await
            .expect_err("another agent's job");
        assert!(matches!(err, GuardError::WrongAgent), "{err}");
        drop(tx);
        assert_eq!(t.effect_rows().await, 0, "a refusal records nothing");

        let long = "x".repeat(500);
        let mut ctx = t.ctx("scout");
        ctx.summary = &long;
        ctx.details = json!("not an object");
        let mut tx = t.app.db.app.begin().await.unwrap();
        guard(&mut tx, EffectKind::EmailSend, ctx).await.unwrap();
        let mut blank = t.ctx("scout");
        blank.summary = "   ";
        guard(&mut tx, EffectKind::PreviewLinkSend, blank)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let rows: Vec<(String, Value)> =
            sqlx::query_as("SELECT summary, details FROM ss_test_effects ORDER BY id")
                .fetch_all(&t.app.db.owner)
                .await
                .unwrap();
        assert_eq!(rows[0].0.chars().count(), 200);
        assert_eq!(rows[0].1, json!({}));
        assert_eq!(rows[1].0, "preview link send");
    }

    /// Cost shape at size: the guard's reads are the production statements, bound as the code
    /// binds them. The settings table holds one row per change of a handful of keys (hundreds of
    /// rows expected): at ten times (SS_PERF=1: 9,000 versions of each of the 8 test-mode keys
    /// today, global plus the seven board-order agents, so 72,000 setting rows, and 90,000 jobs;
    /// small scale one tenth of that) the switch probes and the job stamp must still be primary
    /// key probes reading few pages.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn testmode_switch_and_job_stamp_reads_stay_fast_at_size() {
        use crate::ss::perf_bar::time_bar_ms;

        let versions: i64 = if std::env::var("SS_PERF").as_deref() == Ok("1") {
            9_000
        } else {
            900
        };
        let jobs: i64 = if std::env::var("SS_PERF").as_deref() == Ok("1") {
            90_000
        } else {
            9_000
        };
        let t = T::new().await;
        let pool = &t.app.db.owner;
        // Eight keys today (global plus the seven board-order agents); the versions of each
        // key carry the size. One row per (key, version).
        let mut keys: Vec<String> = vec!["testmode.global".to_owned()];
        for slug in BOARD_ORDER {
            keys.push(format!("testmode.agent.{slug}"));
        }
        sqlx::query(
            "INSERT INTO ss_settings (key, version, value) \
             SELECT k.key, g, 'false'::jsonb FROM unnest($1::text[]) AS k(key) \
             CROSS JOIN generate_series(1, $2::int) g",
        )
        .bind(&keys)
        .bind(versions as i32)
        .execute(pool)
        .await
        .expect("seed settings");
        sqlx::query(
            "INSERT INTO ss_agent_jobs (id, agent_slug, job_type, status, origin_kind, \
                 origin_ref, dedupe_key, attempts) \
             SELECT md5('stamp-read' || g)::uuid, \
                    (ARRAY['scout','messenger','designer','support','success','publisher','bookkeeper'])[1 + g % 7], \
                    'test_job', 'queued', 'rule', 'test', 'stamp-read-' || g, 0 \
             FROM generate_series(1, $1::int) g",
        )
        .bind(jobs as i32)
        .execute(pool)
        .await
        .expect("seed jobs");
        sqlx::raw_sql("ANALYZE ss_settings; ANALYZE ss_agent_jobs;")
            .execute(pool)
            .await
            .expect("analyze");

        // The switch probe the guard makes for every effect (`ss_settings::latest`, key bound):
        // the production statement itself, never a hand copied one.
        let latest_sql = format!(
            "EXPLAIN (ANALYZE, BUFFERS) {}",
            buzz_db::ss_settings::LATEST_SQL
        );
        for _ in 0..2 {
            sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(latest_sql.clone()))
                .bind("testmode.agent.publisher")
                .fetch_all(pool)
                .await
                .expect("explain latest");
        }
        let plan = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(latest_sql))
            .bind("testmode.agent.publisher")
            .fetch_all(pool)
            .await
            .expect("explain latest")
            .join("\n");
        eprintln!("TESTMODE switch probe:\n{plan}");
        assert!(plan.contains("ss_settings_pkey"), "{plan}");
        assert!(!plan.contains("Seq Scan"), "{plan}");
        assert!(shared_buffers(&plan) < 40, "few pages: {plan}");
        assert!(execution_ms(&plan) < time_bar_ms(5.0), "{plan}");

        // The grouped read behind GET /api/ss/test-mode (`latest_many`, the key array bound):
        // the production statement itself.
        let many_sql = format!(
            "EXPLAIN (ANALYZE, BUFFERS) {}",
            buzz_db::ss_p6::rules_settings::LATEST_MANY_SQL
        );
        let plan = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(many_sql))
            .bind(&keys)
            .fetch_all(pool)
            .await
            .expect("explain latest many")
            .join("\n");
        eprintln!("TESTMODE grouped read:\n{plan}");
        assert!(!plan.contains("Seq Scan on ss_settings"), "{plan}");
        assert!(shared_buffers(&plan) < 400, "few pages: {plan}");
        assert!(execution_ms(&plan) < time_bar_ms(5.0), "{plan}");

        // The job stamp read (`job_stamp`, job id bound).
        let job: Uuid = sqlx::query_scalar("SELECT id FROM ss_agent_jobs LIMIT 1")
            .fetch_one(pool)
            .await
            .expect("a seeded job");
        let stamp_sql = format!(
            "EXPLAIN (ANALYZE, BUFFERS) {}",
            buzz_db::ss_p6::test_effects::JOB_STAMP_SQL
        );
        let plan = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(stamp_sql))
            .bind(job)
            .fetch_all(pool)
            .await
            .expect("explain job stamp")
            .join("\n");
        eprintln!("TESTMODE job stamp:\n{plan}");
        assert!(plan.contains("ss_agent_jobs_pkey"), "{plan}");
        assert!(!plan.contains("Seq Scan"), "{plan}");
        assert!(shared_buffers(&plan) < 40, "few pages: {plan}");
        assert!(execution_ms(&plan) < time_bar_ms(5.0), "{plan}");
    }

    /// Guard: the record is append only for the relay's role.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn testmode_the_record_is_append_only() {
        let t = T::new().await;
        t.set_global(true).await;
        t.guard(EffectKind::EmailSend, "scout").await;
        for sql in [
            "UPDATE ss_test_effects SET summary = 'changed'",
            "DELETE FROM ss_test_effects",
            "TRUNCATE ss_test_effects",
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
        assert_eq!(t.effect_rows().await, 1);
    }
}
