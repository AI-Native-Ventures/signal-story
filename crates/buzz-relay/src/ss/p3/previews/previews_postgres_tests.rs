//! Postgres proofs for previews, preview links and the website outbox (migration 1200).
//!
//! All `#[ignore = "requires Postgres"]`; the Postgres lane runs them with
//! `--run-ignored ignored-only`. Locally set `BUZZ_TEST_DATABASE_URL` and pass `--run-ignored all`.
//! Every query runs through the restricted `ss_app` pool, the role the relay uses.

mod postgres_tests {
    use std::time::Instant;

    use buzz_db::ss_previews as db;
    use chrono::{DateTime, Duration, TimeZone, Utc};
    use serde_json::json;
    use sqlx::PgPool;
    use uuid::Uuid;

    use crate::ss::activity::Actor;
    use crate::ss::p3::fakes::{FakeClock, Fakes};
    use crate::ss::p3::ports::{ClockPort, P3Job, Ports};
    use crate::ss::p3::previews::state::{HeldReason, PreviewState};
    use crate::ss::p3::previews::token::{self, Resolved, RevokeReason};
    use crate::ss::p3::previews::{self, store, PreviewError};
    use crate::ss::p3::websites::outbox::{self, OutboxKind, OutboxState};
    use crate::ss::test_support::TestDb;

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 10, 10, 0, 0)
            .single()
            .unwrap()
    }

    /// A clock showing `at` for every business.
    fn clock_at(at: DateTime<Utc>) -> FakeClock {
        FakeClock::at(at)
    }

    async fn started(t: &TestDb, fakes: &Fakes, business: Uuid) -> Uuid {
        let ports: Ports = fakes.ports();
        let mut tx = t.app.begin().await.unwrap();
        let id = previews::start(&mut tx, &ports, business, &Actor::system())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id
    }

    /// A website with one version, for the outbox tests.
    async fn website_with_version(pool: &PgPool) -> (Uuid, Uuid) {
        let mut conn = pool.acquire().await.unwrap();
        let site = db::ensure_website(&mut conn, Uuid::new_v4(), t0())
            .await
            .unwrap();
        let (version, created) = db::insert_version(
            &mut conn,
            site.id,
            &[7u8; 32],
            3,
            1_000,
            &json!({}),
            &json!([]),
            1,
            t0(),
        )
        .await
        .unwrap();
        assert!(created);
        (site.id, version.id)
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn start_is_idempotent() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let business = Uuid::new_v4();
        let first = started(&t, &fakes, business).await;
        let second = started(&t, &fakes, business).await;
        assert_eq!(first, second);

        let rows: i64 =
            sqlx::query_scalar("SELECT count(*) FROM ss_previews WHERE business_id = $1")
                .bind(business)
                .fetch_one(&t.app)
                .await
                .unwrap();
        assert_eq!(rows, 1);
        let sites: i64 =
            sqlx::query_scalar("SELECT count(*) FROM ss_websites WHERE business_id = $1")
                .bind(business)
                .fetch_one(&t.app)
                .await
                .unwrap();
        assert_eq!(sites, 1);
        // One queued BuildPreview, for that preview.
        let queued = fakes.jobs.queued();
        assert_eq!(queued.len(), 1);
        assert_eq!(queued[0].job, P3Job::BuildPreview { preview_id: first });
        // Created once: one history line.
        let events = db::events(&mut t.app.acquire().await.unwrap(), first, 10)
            .await
            .unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, "created");
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn start_at_the_same_time_makes_one_preview() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let business = Uuid::new_v4();
        let mut handles = Vec::new();
        for _ in 0..6 {
            let pool = t.app.clone();
            let ports = fakes.ports();
            handles.push(tokio::spawn(async move {
                let mut tx = pool.begin().await.unwrap();
                let id = previews::start(&mut tx, &ports, business, &Actor::system())
                    .await
                    .expect("a concurrent start must succeed, not fail");
                tx.commit().await.unwrap();
                id
            }));
        }
        let mut ids = Vec::new();
        for h in handles {
            ids.push(h.await.unwrap());
        }
        assert_eq!(ids.len(), 6, "all six calls succeed");
        assert!(ids.iter().all(|id| *id == ids[0]));
        let rows: i64 =
            sqlx::query_scalar("SELECT count(*) FROM ss_previews WHERE business_id = $1")
                .bind(business)
                .fetch_one(&t.app)
                .await
                .unwrap();
        assert_eq!(rows, 1);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn a_closed_preview_can_be_followed_by_a_new_one() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let business = Uuid::new_v4();
        let first = started(&t, &fakes, business).await;
        let mut conn = t.app.acquire().await.unwrap();
        store::transition(
            &mut conn,
            &clock_at(t0()),
            first,
            PreviewState::Closed,
            None,
        )
        .await
        .unwrap();
        drop(conn);
        let second = started(&t, &fakes, business).await;
        assert_ne!(first, second);
        let sites: i64 =
            sqlx::query_scalar("SELECT count(*) FROM ss_websites WHERE business_id = $1")
                .bind(business)
                .fetch_one(&t.app)
                .await
                .unwrap();
        assert_eq!(sites, 1, "one website per business, shared by its previews");
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn token_shape_and_storage() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let preview = started(&t, &fakes, Uuid::new_v4()).await;
        let mut conn = t.app.acquire().await.unwrap();

        let tok = token::issue(&mut conn, &clock_at(t0()), preview)
            .await
            .unwrap();
        assert_eq!(tok.len(), 43);
        assert!(tok
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));

        // Exactly one row for the sha256, and it is for this preview.
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM ss_preview_tokens WHERE token_hash = $1")
                .bind(token::hash(&tok).to_vec())
                .fetch_one(&t.app)
                .await
                .unwrap();
        assert_eq!(count, 1);

        // No column of any table holds the token text (text, varchar, json and bytea columns).
        let columns: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT table_name, column_name, data_type FROM information_schema.columns \
             WHERE table_schema = 'public' \
               AND data_type IN ('text', 'character varying', 'jsonb', 'json', 'bytea', 'ARRAY')",
        )
        .fetch_all(&t.owner)
        .await
        .unwrap();
        assert!(columns.len() > 100, "the scan must cover the schema");
        /// How many rows of `table` hold `needle` in `column`. A bytea column is searched for
        /// the needle's UTF-8 bytes (`bytea::text` is hex, which could never match the text).
        async fn rows_holding(
            pool: &PgPool,
            table: &str,
            column: &str,
            data_type: &str,
            needle: &str,
        ) -> i64 {
            let sql = if data_type == "bytea" {
                format!(
                    "SELECT count(*) FROM \"{table}\" \
                     WHERE position(convert_to($1, 'UTF8') in \"{column}\") > 0"
                )
            } else {
                format!(
                    "SELECT count(*) FROM \"{table}\" WHERE position($1 in \"{column}\"::text) > 0"
                )
            };
            sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .bind(needle)
                .fetch_one(pool)
                .await
                .unwrap()
        }
        for (table, column, data_type) in columns {
            let hits = rows_holding(&t.owner, &table, &column, &data_type, &tok).await;
            assert_eq!(hits, 0, "{table}.{column} holds the token");
        }
        // The scan is not blind: the same search finds the token in a text, a json and a bytea
        // column that do hold it (and finds nothing in a bytea that only holds its hash).
        sqlx::raw_sql(
            "CREATE TABLE scan_control (t TEXT, j JSONB, b BYTEA); \
             CREATE TABLE scan_control_clean (b BYTEA)",
        )
        .execute(&t.owner)
        .await
        .unwrap();
        sqlx::query("INSERT INTO scan_control VALUES ($1, jsonb_build_object('k', $1::text), convert_to($1, 'UTF8'))")
            .bind(&tok)
            .execute(&t.owner)
            .await
            .unwrap();
        sqlx::query("INSERT INTO scan_control_clean VALUES ($1)")
            .bind(token::hash(&tok).to_vec())
            .execute(&t.owner)
            .await
            .unwrap();
        for (column, data_type) in [("t", "text"), ("j", "jsonb"), ("b", "bytea")] {
            assert_eq!(
                rows_holding(&t.owner, "scan_control", column, data_type, &tok).await,
                1,
                "the scan must find the token in a {data_type} column"
            );
        }
        assert_eq!(
            rows_holding(&t.owner, "scan_control_clean", "b", "bytea", &tok).await,
            0
        );
        sqlx::raw_sql("DROP TABLE scan_control, scan_control_clean")
            .execute(&t.owner)
            .await
            .unwrap();

        // It resolves while it works.
        match token::resolve(&mut conn, &tok).await.unwrap() {
            Resolved::Active(found) => {
                assert_eq!(found.preview_id, preview);
                assert_eq!(found.state, PreviewState::Building);
            }
            other => panic!("expected an active link, got {other:?}"),
        }
        // A random token is unknown, and so is junk (without a query).
        assert_eq!(
            token::resolve(&mut conn, &token::mint()).await.unwrap(),
            Resolved::Unknown
        );
        assert_eq!(
            token::resolve(&mut conn, "not a token").await.unwrap(),
            Resolved::Unknown
        );
        // Revoke all: the link is Revoked, and a second revoke finds nothing to do.
        assert_eq!(
            token::revoke_all(&mut conn, &clock_at(t0()), preview, RevokeReason::Admin)
                .await
                .unwrap(),
            1
        );
        assert!(matches!(
            token::resolve(&mut conn, &tok).await.unwrap(),
            Resolved::Revoked(found) if found.preview_id == preview
        ));
        assert_eq!(
            token::revoke_all(&mut conn, &clock_at(t0()), preview, RevokeReason::Admin)
                .await
                .unwrap(),
            0
        );
        let reason: Option<String> = sqlx::query_scalar(
            "SELECT revoked_reason FROM ss_preview_tokens WHERE token_hash = $1",
        )
        .bind(token::hash(&tok).to_vec())
        .fetch_one(&t.app)
        .await
        .unwrap();
        assert_eq!(reason.as_deref(), Some("admin"));
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn transitions_are_checked_logged_and_close_revokes_links() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let preview = started(&t, &fakes, Uuid::new_v4()).await;
        let mut conn = t.app.acquire().await.unwrap();
        let tok = token::issue(&mut conn, &clock_at(t0()), preview)
            .await
            .unwrap();

        // A held back preview needs a reason, and nothing else takes one.
        assert!(matches!(
            store::transition(
                &mut conn,
                &clock_at(t0()),
                preview,
                PreviewState::HeldBack,
                None
            )
            .await,
            Err(PreviewError::HeldReason { .. })
        ));
        assert!(matches!(
            store::transition(
                &mut conn,
                &clock_at(t0()),
                preview,
                PreviewState::Ready,
                Some(HeldReason::SpotCheck)
            )
            .await,
            Err(PreviewError::HeldReason { .. })
        ));
        let held = store::transition(
            &mut conn,
            &clock_at(t0()),
            preview,
            PreviewState::HeldBack,
            Some(HeldReason::SpotCheck),
        )
        .await
        .unwrap();
        assert_eq!(held.held_reason, Some(HeldReason::SpotCheck));

        // Not allowed: held_back -> opened.
        assert!(matches!(
            store::transition(
                &mut conn,
                &clock_at(t0()),
                preview,
                PreviewState::Opened,
                None
            )
            .await,
            Err(PreviewError::Illegal(_))
        ));
        let sent = store::transition(
            &mut conn,
            &clock_at(t0() + Duration::hours(1)),
            preview,
            PreviewState::Sent,
            None,
        )
        .await
        .unwrap();
        assert_eq!(sent.held_reason, None);
        assert_eq!(sent.sent_at, Some(t0() + Duration::hours(1)));

        // paid -> building is refused; closed revokes the links and nothing leaves closed.
        store::transition(
            &mut conn,
            &clock_at(t0() + Duration::hours(2)),
            preview,
            PreviewState::Paid,
            None,
        )
        .await
        .unwrap();
        assert!(matches!(
            store::transition(
                &mut conn,
                &clock_at(t0()),
                preview,
                PreviewState::Building,
                None
            )
            .await,
            Err(PreviewError::Illegal(_))
        ));
        store::transition(
            &mut conn,
            &clock_at(t0() + Duration::hours(3)),
            preview,
            PreviewState::Closed,
            None,
        )
        .await
        .unwrap();
        assert!(matches!(
            store::transition(
                &mut conn,
                &clock_at(t0()),
                preview,
                PreviewState::Sent,
                None
            )
            .await,
            Err(PreviewError::Illegal(_))
        ));
        assert!(matches!(
            token::resolve(&mut conn, &tok).await.unwrap(),
            Resolved::Revoked(_)
        ));
        assert!(matches!(
            store::transition(
                &mut conn,
                &clock_at(t0()),
                Uuid::new_v4(),
                PreviewState::Sent,
                None
            )
            .await,
            Err(PreviewError::NotFound)
        ));

        // The history holds each move once, in order.
        let kinds: Vec<String> = db::events(&mut conn, preview, 20)
            .await
            .unwrap()
            .into_iter()
            .rev()
            .map(|e| e.kind)
            .collect();
        assert_eq!(
            kinds,
            vec!["created", "held_back", "sent", "paid", "closed"]
        );
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn open_events() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let preview = started(&t, &fakes, Uuid::new_v4()).await;
        let mut conn = t.app.acquire().await.unwrap();

        // Not sent yet: cannot be opened.
        assert!(matches!(
            store::record_open(&mut conn, &clock_at(t0()), preview).await,
            Err(PreviewError::NotOpenable {
                state: PreviewState::Building
            })
        ));
        store::transition(
            &mut conn,
            &clock_at(t0()),
            preview,
            PreviewState::Ready,
            None,
        )
        .await
        .unwrap();
        store::transition(
            &mut conn,
            &clock_at(t0()),
            preview,
            PreviewState::Sent,
            None,
        )
        .await
        .unwrap();

        let first_at = t0() + Duration::hours(2);
        let first = store::record_open(&mut conn, &clock_at(first_at), preview)
            .await
            .unwrap();
        assert!(first.first_open);
        assert_eq!(first.was, PreviewState::Sent);
        assert_eq!(first.preview.state, PreviewState::Opened);
        assert_eq!(first.preview.open_count, 1);

        let second =
            store::record_open(&mut conn, &clock_at(first_at + Duration::hours(5)), preview)
                .await
                .unwrap();
        assert!(!second.first_open);
        assert_eq!(second.was, PreviewState::Opened);
        assert_eq!(second.preview.open_count, 2);
        assert_eq!(
            second.preview.first_opened_at,
            Some(first_at),
            "never changes"
        );

        let opens = db::events(&mut conn, preview, 20)
            .await
            .unwrap()
            .into_iter()
            .filter(|e| e.kind == "opened")
            .count();
        assert_eq!(opens, 2);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn two_opens_at_once_count_two() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let preview = started(&t, &fakes, Uuid::new_v4()).await;
        {
            let mut conn = t.app.acquire().await.unwrap();
            store::transition(
                &mut conn,
                &clock_at(t0()),
                preview,
                PreviewState::Ready,
                None,
            )
            .await
            .unwrap();
            store::transition(
                &mut conn,
                &clock_at(t0()),
                preview,
                PreviewState::Sent,
                None,
            )
            .await
            .unwrap();
        }
        let mut handles = Vec::new();
        for i in 0..8 {
            let pool = t.app.clone();
            handles.push(tokio::spawn(async move {
                let mut tx = pool.begin().await.unwrap();
                let opened =
                    store::record_open(&mut tx, &clock_at(t0() + Duration::minutes(i)), preview)
                        .await
                        .unwrap();
                tx.commit().await.unwrap();
                opened.first_open
            }));
        }
        let mut firsts = 0;
        for h in handles {
            if h.await.unwrap() {
                firsts += 1;
            }
        }
        assert_eq!(firsts, 1, "exactly one open is the first");
        let mut conn = t.app.acquire().await.unwrap();
        let p = store::get(&mut conn, preview).await.unwrap().unwrap();
        assert_eq!(p.open_count, 8);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn the_app_role_cannot_rewrite_history_or_delete() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let preview = started(&t, &fakes, Uuid::new_v4()).await;
        let denied = |r: Result<sqlx::postgres::PgQueryResult, sqlx::Error>| match r {
            Err(sqlx::Error::Database(e)) => e.message().contains("permission denied"),
            _ => false,
        };
        assert!(denied(
            sqlx::query("UPDATE ss_preview_events SET kind = 'x'")
                .execute(&t.app)
                .await
        ));
        assert!(denied(
            sqlx::query("DELETE FROM ss_preview_events")
                .execute(&t.app)
                .await
        ));
        for table in [
            "ss_websites",
            "ss_website_versions",
            "ss_previews",
            "ss_preview_tokens",
            "ss_preview_change_asks",
            "ss_website_outbox",
            "ss_counters",
        ] {
            assert!(
                denied(
                    sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
                        .execute(&t.app)
                        .await
                ),
                "{table} must not be deletable"
            );
        }
        // It can still read and change a preview.
        let mut conn = t.app.acquire().await.unwrap();
        assert!(store::add_try(&mut conn, &clock_at(t0()), preview)
            .await
            .is_ok());
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn change_asks_and_counters() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let preview = started(&t, &fakes, Uuid::new_v4()).await;
        let mut conn = t.app.acquire().await.unwrap();
        let ask = db::insert_ask(
            &mut conn,
            preview,
            "text",
            "Make the heading bigger",
            &["abc".to_owned(), "def".to_owned()],
            t0(),
        )
        .await
        .unwrap();
        assert_eq!(ask.state, "asked");
        assert_eq!(ask.photo_media_ids.len(), 2);
        assert!(db::set_ask_state(&mut conn, ask.id, "building")
            .await
            .unwrap());
        assert_eq!(
            db::ask(&mut conn, ask.id).await.unwrap().unwrap().state,
            "building"
        );

        assert_eq!(db::counter(&mut conn, "designer.ready").await.unwrap(), 0);
        for want in 1..=12 {
            assert_eq!(
                db::bump_counter(&mut conn, "designer.ready", t0())
                    .await
                    .unwrap(),
                want
            );
        }
        assert_eq!(db::counter(&mut conn, "designer.ready").await.unwrap(), 12);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn versions_are_numbered_and_the_same_zip_is_one_version() {
        let t = TestDb::new().await;
        let mut conn = t.app.acquire().await.unwrap();
        let site = db::ensure_website(&mut conn, Uuid::new_v4(), t0())
            .await
            .unwrap();
        let again = db::ensure_website(&mut conn, site.business_id, t0())
            .await
            .unwrap();
        assert_eq!(site.id, again.id);
        let args = |sha: u8| (vec![sha; 32], json!({}), json!([]));
        let (a, b, c) = (args(1), args(2), args(1));
        let (v1, new1) = db::insert_version(&mut conn, site.id, &a.0, 1, 1, &a.1, &a.2, 1, t0())
            .await
            .unwrap();
        let (v2, new2) = db::insert_version(&mut conn, site.id, &b.0, 1, 1, &b.1, &b.2, 1, t0())
            .await
            .unwrap();
        let (v1b, new1b) = db::insert_version(&mut conn, site.id, &c.0, 1, 1, &c.1, &c.2, 1, t0())
            .await
            .unwrap();
        assert!(new1 && new2 && !new1b);
        assert_eq!((v1.n, v2.n), (1, 2));
        assert_eq!(v1b.id, v1.id);
        assert!(db::set_current_version(&mut conn, site.id, v2.id, t0())
            .await
            .unwrap());
        assert_eq!(
            db::website(&mut conn, site.id)
                .await
                .unwrap()
                .unwrap()
                .current_version_id,
            Some(v2.id)
        );
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn outbox_enqueue_is_idempotent() {
        let t = TestDb::new().await;
        let (site, version) = website_with_version(&t.app).await;
        let mut conn = t.app.acquire().await.unwrap();
        let (first, created) = outbox::enqueue(
            &mut conn,
            &clock_at(t0()),
            site,
            OutboxKind::PublishLive,
            version,
        )
        .await
        .unwrap();
        assert!(created);
        let (second, created_again) = outbox::enqueue(
            &mut conn,
            &clock_at(t0()),
            site,
            OutboxKind::PublishLive,
            version,
        )
        .await
        .unwrap();
        assert!(!created_again);
        assert_eq!(first.id, second.id);
        // Another kind for the same version is other work.
        let (other, created_other) = outbox::enqueue(
            &mut conn,
            &clock_at(t0()),
            site,
            OutboxKind::LiveCheck,
            version,
        )
        .await
        .unwrap();
        assert!(created_other);
        assert_ne!(other.id, first.id);
        let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_website_outbox")
            .fetch_one(&t.app)
            .await
            .unwrap();
        assert_eq!(rows, 2);
    }

    async fn open_alerts(pool: &PgPool) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM ss_alerts WHERE kind = $1 AND cleared_at IS NULL")
            .bind(outbox::ALERT_KIND)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn outbox_backoff() {
        let t = TestDb::new().await;
        let (site, version) = website_with_version(&t.app).await;
        let mut conn = t.app.acquire().await.unwrap();
        let (row, _) = outbox::enqueue(
            &mut conn,
            &clock_at(t0()),
            site,
            OutboxKind::PublishLive,
            version,
        )
        .await
        .unwrap();

        let mut now = t0();
        let expected_minutes = [1, 5, 30, 120, 360, 360];
        for (n, minutes) in expected_minutes.into_iter().enumerate() {
            let claimed = outbox::claim(&mut conn, now, 10).await.unwrap();
            assert_eq!(claimed.len(), 1, "failure {} claim", n + 1);
            assert_eq!(claimed[0].id, row.id);
            let failed = outbox::fail(&mut conn, &clock_at(now), &claimed[0], "cloudflare_503")
                .await
                .unwrap()
                .expect("the row was running");
            assert_eq!(failed.item.attempts, i32::try_from(n + 1).unwrap());
            assert_eq!(failed.item.state, OutboxState::Queued);
            assert_eq!(failed.item.next_at, now + Duration::minutes(minutes));
            assert_eq!(
                failed.item.last_error_code.as_deref(),
                Some("cloudflare_503")
            );
            // The alert comes with the fifth failure and only once.
            assert_eq!(failed.alerted, n + 1 == 5, "alert on failure {}", n + 1);
            assert_eq!(open_alerts(&t.app).await, if n + 1 >= 5 { 1 } else { 0 });
            // Not due before its time.
            assert!(
                outbox::claim(&mut conn, now + Duration::minutes(minutes - 1), 10)
                    .await
                    .unwrap()
                    .is_empty()
            );
            now += Duration::minutes(minutes);
        }
        // After five failures the next try is 6 hours out; one alert, none added by the sixth.
        assert_eq!(open_alerts(&t.app).await, 1);

        // It works at last: done, and the alert is cleared.
        let claimed = outbox::claim(&mut conn, now, 10).await.unwrap();
        assert_eq!(claimed.len(), 1);
        assert!(outbox::complete(&mut conn, &clock_at(now), &claimed[0])
            .await
            .unwrap());
        assert_eq!(open_alerts(&t.app).await, 0);
        assert!(outbox::claim(&mut conn, now + Duration::days(2), 10)
            .await
            .unwrap()
            .is_empty());
        // Finishing again is refused: the row is not running.
        assert!(!outbox::complete(&mut conn, &clock_at(now), &claimed[0])
            .await
            .unwrap());
        assert!(outbox::fail(&mut conn, &clock_at(now), &claimed[0], "x")
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn two_claimers_never_take_the_same_row() {
        let t = TestDb::new().await;
        let (site, version) = website_with_version(&t.app).await;
        let mut conn = t.app.acquire().await.unwrap();
        for kind in [
            OutboxKind::CommitVersion,
            OutboxKind::PublishLive,
            OutboxKind::LiveCheck,
            OutboxKind::PaymentPaid,
        ] {
            outbox::enqueue(&mut conn, &clock_at(t0()), site, kind, version)
                .await
                .unwrap();
        }
        drop(conn);
        let mut handles = Vec::new();
        for _ in 0..4 {
            let pool = t.app.clone();
            handles.push(tokio::spawn(async move {
                let mut tx = pool.begin().await.unwrap();
                let got = outbox::claim(&mut tx, t0(), 2).await.unwrap();
                tx.commit().await.unwrap();
                got.into_iter().map(|i| i.id).collect::<Vec<_>>()
            }));
        }
        let mut all = Vec::new();
        for h in handles {
            all.extend(h.await.unwrap());
        }
        let unique: std::collections::HashSet<_> = all.iter().copied().collect();
        assert_eq!(all.len(), 4, "all four rows are taken");
        assert_eq!(unique.len(), 4, "and none twice");
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn a_lost_claim_counts_as_a_failure_with_backoff_and_reaches_the_alert() {
        let t = TestDb::new().await;
        let (site, version) = website_with_version(&t.app).await;
        let mut conn = t.app.acquire().await.unwrap();
        let (row, _) = outbox::enqueue(
            &mut conn,
            &clock_at(t0()),
            site,
            OutboxKind::CommitVersion,
            version,
        )
        .await
        .unwrap();
        let mut now = t0();
        // The worker takes the row and dies, six times. Each time the lease ends the row is
        // charged one failed attempt and waits out the same backoff as any failure.
        let expected_minutes = [1, 5, 30, 120, 360, 360];
        for (turn, minutes) in expected_minutes.into_iter().enumerate() {
            let claimed = outbox::claim(&mut conn, now, 10).await.unwrap();
            assert_eq!(claimed.len(), 1, "turn {turn}");
            assert_eq!(claimed[0].state, OutboxState::Running);
            assert!(claimed[0].claim_id.is_some());
            // Held: not due until the lease ends.
            let lease_end = now + Duration::seconds(outbox::CLAIM_LEASE_SECS);
            assert!(
                outbox::claim(&mut conn, lease_end - Duration::seconds(1), 10)
                    .await
                    .unwrap()
                    .is_empty()
            );
            // The lease ends: the claim hands out nothing, and the row is queued with backoff.
            assert!(outbox::claim(&mut conn, lease_end, 10)
                .await
                .unwrap()
                .is_empty());
            let lost = db::outbox_row(&mut conn, row.id).await.unwrap().unwrap();
            assert_eq!(lost.state, "queued", "turn {turn}");
            assert_eq!(lost.claim_id, None);
            assert_eq!(lost.attempts, i32::try_from(turn + 1).unwrap());
            assert_eq!(lost.last_error_code.as_deref(), Some("lease_lost"));
            assert_eq!(lost.next_at, lease_end + Duration::minutes(minutes));
            assert_eq!(open_alerts(&t.app).await, if turn + 1 >= 5 { 1 } else { 0 });
            // Not due before the backoff is over, due right after.
            assert!(outbox::claim(
                &mut conn,
                lease_end + Duration::minutes(minutes) - Duration::seconds(1),
                10
            )
            .await
            .unwrap()
            .is_empty());
            now = lease_end + Duration::minutes(minutes);
        }
        // An admin's try again forgets the failures.
        assert!(outbox::requeue(&mut conn, &clock_at(now), row.id)
            .await
            .unwrap());
        let row_now = db::outbox_row(&mut conn, row.id).await.unwrap().unwrap();
        assert_eq!((row_now.attempts, row_now.state.as_str()), (0, "queued"));
    }

    /// Important 1: a worker whose lease ran out cannot finish or fail the row another worker now
    /// holds. The row is claimed, the lease runs out, a second worker claims it, and then the
    /// first worker's `fail` and `complete` are both refused; the second completes it once.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn a_stale_worker_cannot_finish_or_fail_a_row_another_worker_holds() {
        let t = TestDb::new().await;
        let (site, version) = website_with_version(&t.app).await;
        let mut conn = t.app.acquire().await.unwrap();
        let (row, _) = outbox::enqueue(
            &mut conn,
            &clock_at(t0()),
            site,
            OutboxKind::PaymentPaid,
            version,
        )
        .await
        .unwrap();

        // Worker one takes it.
        let one = outbox::claim(&mut conn, t0(), 10).await.unwrap().remove(0);
        // Its lease runs out: the row is queued with backoff (attempt 1, one minute) and worker
        // two takes it when that is over.
        let lease_end = t0() + Duration::seconds(outbox::CLAIM_LEASE_SECS);
        assert!(outbox::claim(&mut conn, lease_end, 10)
            .await
            .unwrap()
            .is_empty());
        let after_backoff = lease_end + Duration::minutes(1);
        let two = outbox::claim(&mut conn, after_backoff, 10)
            .await
            .unwrap()
            .remove(0);
        assert_eq!(two.id, row.id);
        assert_ne!(one.claim_id, two.claim_id, "every claim is a new claim");

        // Worker one finally answers. Both of its answers are refused and change nothing.
        let late = after_backoff + Duration::seconds(30);
        assert!(
            outbox::fail(&mut conn, &clock_at(late), &one, "late_failure")
                .await
                .unwrap()
                .is_none()
        );
        assert!(!outbox::complete(&mut conn, &clock_at(late), &one)
            .await
            .unwrap());
        let held = db::outbox_row(&mut conn, row.id).await.unwrap().unwrap();
        assert_eq!(held.state, "running", "still worker two's");
        assert_eq!(held.claim_id, two.claim_id);
        assert_eq!(held.attempts, 1, "only the lost lease was charged");
        assert_eq!(held.last_error_code.as_deref(), Some("lease_lost"));

        // Worker two completes it, once.
        assert!(outbox::complete(&mut conn, &clock_at(late), &two)
            .await
            .unwrap());
        assert!(!outbox::complete(&mut conn, &clock_at(late), &two)
            .await
            .unwrap());
        // After it is done a stale fail still changes nothing, and nothing runs the work again.
        assert!(
            outbox::fail(&mut conn, &clock_at(late), &one, "later_still")
                .await
                .unwrap()
                .is_none()
        );
        let done = db::outbox_row(&mut conn, row.id).await.unwrap().unwrap();
        assert_eq!(done.state, "done");
        assert_eq!(done.claim_id, None);
        assert!(outbox::claim(&mut conn, late + Duration::days(30), 10)
            .await
            .unwrap()
            .is_empty());
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn an_admin_try_again_leaves_a_running_row_alone() {
        let t = TestDb::new().await;
        let (site, version) = website_with_version(&t.app).await;
        let mut conn = t.app.acquire().await.unwrap();
        let (row, _) = outbox::enqueue(
            &mut conn,
            &clock_at(t0()),
            site,
            OutboxKind::PublishLive,
            version,
        )
        .await
        .unwrap();
        let claimed = outbox::claim(&mut conn, t0(), 10).await.unwrap().remove(0);
        assert!(!outbox::requeue(&mut conn, &clock_at(t0()), row.id)
            .await
            .unwrap());
        let still = db::outbox_row(&mut conn, row.id).await.unwrap().unwrap();
        assert_eq!(still.state, "running");
        assert_eq!(still.claim_id, claimed.claim_id);
        // Once the worker fails it, the admin can put it back.
        outbox::fail(&mut conn, &clock_at(t0()), &claimed, "boom")
            .await
            .unwrap()
            .unwrap();
        assert!(outbox::requeue(&mut conn, &clock_at(t0()), row.id)
            .await
            .unwrap());
        let queued = db::outbox_row(&mut conn, row.id).await.unwrap().unwrap();
        assert_eq!((queued.state.as_str(), queued.attempts), ("queued", 0));
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn the_outbox_refuses_a_version_of_another_website() {
        let t = TestDb::new().await;
        let (site_a, _version_a) = website_with_version(&t.app).await;
        let (_site_b, version_b) = website_with_version(&t.app).await;
        let mut conn = t.app.acquire().await.unwrap();
        let refused = outbox::enqueue(
            &mut conn,
            &clock_at(t0()),
            site_a,
            OutboxKind::PublishLive,
            version_b,
        )
        .await;
        assert!(matches!(
            refused,
            Err(outbox::OutboxError::VersionNotOfWebsite)
        ));
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn the_seed_business_route_makes_a_business() {
        use axum::body::{to_bytes, Body};
        use axum::http::Request;
        use tower::ServiceExt;

        let t = TestDb::new().await;
        // The route writes as the relay's app role.
        let router = crate::ss::p3::test_support::router(t.app.clone());
        let post = |body: &str| {
            Request::post(crate::ss::p3::test_support::SEED_BUSINESS_PATH)
                .header("content-type", "application/json")
                .body(Body::from(body.to_owned()))
                .unwrap()
        };
        let response = router.clone().oneshot(post("{}")).await.unwrap();
        assert_eq!(response.status(), 201);
        let body: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 1 << 16).await.unwrap())
                .unwrap();
        let id: Uuid = body["businessId"].as_str().unwrap().parse().unwrap();
        let stage: String = sqlx::query_scalar("SELECT stage FROM ss_businesses WHERE id = $1")
            .bind(id)
            .fetch_one(&t.app)
            .await
            .unwrap();
        assert_eq!(stage, "said_build_it");

        let response = router
            .clone()
            .oneshot(post(
                r#"{"name":"Edmund's Garage","stage":"preview_sent","cell":"27820000001"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), 201);
        // The same cell twice is refused, as is a bad stage or cell.
        let again = router
            .clone()
            .oneshot(post(r#"{"cell":"27820000001"}"#))
            .await
            .unwrap();
        assert_eq!(again.status(), 409);
        let bad = router
            .clone()
            .oneshot(post(r#"{"stage":"nope"}"#))
            .await
            .unwrap();
        assert_eq!(bad.status(), 400);
        let bad = router
            .clone()
            .oneshot(post(r#"{"cell":"12ab"}"#))
            .await
            .unwrap();
        assert_eq!(bad.status(), 400);
    }

    /// Minor 11: only a unique violation is a 409. Any other database error is a 500.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn the_seed_route_answers_500_for_a_database_error_that_is_not_a_conflict() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt;

        let t = TestDb::new().await;
        let pool = t.app.clone();
        let router = crate::ss::p3::test_support::router(pool.clone());
        // A closed pool is a database error that is not a unique violation.
        pool.close().await;
        let response = router
            .oneshot(
                Request::post(crate::ss::p3::test_support::SEED_BUSINESS_PATH)
                    .header("content-type", "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), 500);
    }

    /// Important 2: the seed route has no sign-in, so the only thing keeping it off is the mount
    /// in `p3::routes()`. With `SS_TEST_ENDPOINTS` off the real mount answers 404 and nothing is
    /// written; with it on (the config allows that only with `SS_ENV=dev`) the route is served.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn the_seed_route_is_mounted_only_when_test_endpoints_is_on() {
        use axum::body::Body;
        use axum::http::Request;
        use tower::ServiceExt;

        async fn seed_through_the_real_mount(t: &TestDb, on: bool) -> u16 {
            let mut state = crate::state::tests::test_state_with_database_pool(t.app.clone()).await;
            {
                let state =
                    std::sync::Arc::get_mut(&mut state).expect("the test state is not shared yet");
                std::sync::Arc::make_mut(&mut state.config)
                    .ss
                    .test_endpoints = on;
            }
            assert_eq!(state.config.ss.test_endpoints, on);
            let auth = crate::ss::session::SsAuth::from_state(&state);
            let router = crate::ss::p3::routes(&state, auth);
            router
                .oneshot(
                    Request::post(crate::ss::p3::test_support::SEED_BUSINESS_PATH)
                        .header("content-type", "application/json")
                        .body(Body::from("{}"))
                        .unwrap(),
                )
                .await
                .unwrap()
                .status()
                .as_u16()
        }
        async fn businesses(t: &TestDb) -> i64 {
            sqlx::query_scalar("SELECT count(*) FROM ss_businesses")
                .fetch_one(&t.app)
                .await
                .unwrap()
        }

        let t = TestDb::new().await;
        let before = businesses(&t).await;
        assert_eq!(seed_through_the_real_mount(&t, false).await, 404);
        assert_eq!(businesses(&t).await, before, "nothing was written");
        assert_eq!(seed_through_the_real_mount(&t, true).await, 201);
        assert_eq!(businesses(&t).await, before + 1);
    }

    /// R140: every business-keyed time (the website, preview and version rows, the history, a
    /// link's creation, `sent_at`, the first open, the revoke, the outbox enqueue, retry and
    /// finish) comes from `ClockPort::now_for` the business. One business runs 72 hours ahead;
    /// the other keeps the plain time. Nothing is stamped with the database's own `now()`.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn every_business_time_comes_from_the_clock_for_that_business() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let ahead = Duration::hours(72);
        fakes.clock.set_business_offset(a, ahead);
        let base = fakes.clock.now_utc();
        let clock: &dyn ClockPort = &*fakes.clock;
        let mut conn = t.app.acquire().await.unwrap();

        // start: the website, the preview and its first history line.
        let pa = started(&t, &fakes, a).await;
        let pb = started(&t, &fakes, b).await;
        for (business, preview, want) in [(a, pa, base + ahead), (b, pb, base)] {
            let site = db::website_for_business(&mut conn, business)
                .await
                .unwrap()
                .unwrap();
            assert_eq!((site.created_at, site.updated_at), (want, want));
            let p = store::get(&mut conn, preview).await.unwrap().unwrap();
            assert_eq!((p.created_at, p.updated_at), (want, want));
            let events = db::events(&mut conn, preview, 10).await.unwrap();
            assert_eq!(events[0].at, want);
        }

        // A link, the moves, the first open and the close, an hour later.
        fakes.clock.advance(Duration::hours(1));
        let now_a = base + Duration::hours(1) + ahead;
        let now_b = base + Duration::hours(1);
        let mut tokens = Vec::new();
        for (preview, want) in [(pa, now_a), (pb, now_b)] {
            let tok = token::issue(&mut conn, clock, preview).await.unwrap();
            let made: DateTime<Utc> = sqlx::query_scalar(
                "SELECT created_at FROM ss_preview_tokens WHERE token_hash = $1",
            )
            .bind(token::hash(&tok).to_vec())
            .fetch_one(&t.app)
            .await
            .unwrap();
            assert_eq!(made, want, "link created_at");
            tokens.push(tok);
            store::transition(&mut conn, clock, preview, PreviewState::Ready, None)
                .await
                .unwrap();
            let sent = store::transition(&mut conn, clock, preview, PreviewState::Sent, None)
                .await
                .unwrap();
            assert_eq!(sent.sent_at, Some(want), "sent_at");
            let opened = store::record_open(&mut conn, clock, preview).await.unwrap();
            assert_eq!(
                opened.preview.first_opened_at,
                Some(want),
                "first_opened_at"
            );
            assert_eq!(store::add_try(&mut conn, clock, preview).await.unwrap(), 1);
            let p = store::get(&mut conn, preview).await.unwrap().unwrap();
            assert_eq!(p.updated_at, want, "add_try stamps updated_at");
            store::transition(&mut conn, clock, preview, PreviewState::Closed, None)
                .await
                .unwrap();
            let revoked: DateTime<Utc> = sqlx::query_scalar(
                "SELECT revoked_at FROM ss_preview_tokens WHERE preview_id = $1",
            )
            .bind(preview)
            .fetch_one(&t.app)
            .await
            .unwrap();
            assert_eq!(revoked, want, "the close revokes at the business's time");
            let events = db::events(&mut conn, preview, 10).await.unwrap();
            assert_eq!(events[0].at, want, "the newest history line");
        }

        // The outbox of business A: enqueue, a claim on A's clock, a failure and its retry.
        let site = db::website_for_business(&mut conn, a)
            .await
            .unwrap()
            .unwrap();
        let (version, _) = db::insert_version(
            &mut conn,
            site.id,
            &[9u8; 32],
            1,
            1,
            &json!({}),
            &json!([]),
            1,
            now_a,
        )
        .await
        .unwrap();
        assert_eq!(version.created_at, now_a, "version created_at");
        let (row, _) = outbox::enqueue(
            &mut conn,
            clock,
            site.id,
            OutboxKind::PublishLive,
            version.id,
        )
        .await
        .unwrap();
        let stored = db::outbox_row(&mut conn, row.id).await.unwrap().unwrap();
        assert_eq!((stored.created_at, stored.next_at), (now_a, now_a));
        // On the plain clock the row is 72 hours away; on its own business's clock it is due.
        assert!(outbox::claim(&mut conn, fakes.clock.now_utc(), 10)
            .await
            .unwrap()
            .is_empty());
        assert!(outbox::claim_for_business(&mut conn, clock, b, 10)
            .await
            .unwrap()
            .is_empty());
        let claimed = outbox::claim_for_business(&mut conn, clock, a, 10)
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        let failed = outbox::fail(&mut conn, clock, &claimed[0], "boom")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            failed.item.next_at,
            now_a + Duration::minutes(1),
            "retry time"
        );
        fakes.clock.advance(Duration::minutes(1));
        let claimed = outbox::claim_for_business(&mut conn, clock, a, 10)
            .await
            .unwrap();
        assert_eq!(claimed.len(), 1);
        assert!(outbox::complete(&mut conn, clock, &claimed[0])
            .await
            .unwrap());
        let finished: DateTime<Utc> =
            sqlx::query_scalar("SELECT updated_at FROM ss_website_outbox WHERE id = $1")
                .bind(row.id)
                .fetch_one(&t.app)
                .await
                .unwrap();
        assert_eq!(finished, now_a + Duration::minutes(1), "finish time");
    }

    /// Minor 8: a closed preview takes no new link, and a link of a closed preview never works.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn a_closed_preview_takes_no_link_and_no_link_of_it_works() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let preview = started(&t, &fakes, Uuid::new_v4()).await;
        let mut conn = t.app.acquire().await.unwrap();
        let clock: &dyn ClockPort = &*fakes.clock;
        let before = token::issue(&mut conn, clock, preview).await.unwrap();
        store::transition(&mut conn, clock, preview, PreviewState::Closed, None)
            .await
            .unwrap();
        assert!(matches!(
            token::issue(&mut conn, clock, preview).await,
            Err(PreviewError::Closed)
        ));
        assert!(matches!(
            token::issue(&mut conn, clock, Uuid::new_v4()).await,
            Err(PreviewError::NotFound)
        ));
        // A link that reached the table some other way after the close still does not work.
        let sneaky = token::mint();
        db::insert_token(&mut conn, &token::hash(&sneaky), preview, t0())
            .await
            .unwrap();
        for tok in [&before, &sneaky] {
            assert!(
                matches!(
                    token::resolve(&mut conn, tok).await.unwrap(),
                    Resolved::Revoked(found) if found.state == PreviewState::Closed
                ),
                "a link of a closed preview must not resolve as active"
            );
        }
    }

    /// Cost shapes at 10 times launch size, measured with EXPLAIN (ANALYZE, BUFFERS): 50,000
    /// websites and previews, 500,000 events, 100,000 outbox rows. Explains the REAL statements
    /// (the SQL the functions run, shared from the SQL layer), prints each plan and time, and
    /// fails when a plan has a Seq Scan or a user-triggered statement runs over 1 second inside
    /// the database. The speed gate is the in-database time (R139): a wall-clock bound on a
    /// shared CI runner measures the runner, so the only wall-clock check is a 1 second smoke
    /// bound on the whole claim call.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn cost_shapes_at_ten_times_launch_size() {
        let t = TestDb::new().await;
        let sites = t.seed_websites(50_000).await;
        let previews_seeded = t.seed_previews(50_000).await;
        let outbox_seeded = t.seed_outbox(100_000).await;
        println!(
            "seeded: websites {} in {:?}, previews {} in {:?}, outbox {} in {:?}",
            sites.rows,
            sites.elapsed,
            previews_seeded.rows,
            previews_seeded.elapsed,
            outbox_seeded.rows,
            outbox_seeded.elapsed
        );
        assert_eq!(outbox_seeded.rows, 100_000);

        let (preview_id, business_id, token_text): (Uuid, Uuid, String) = sqlx::query_as(
            "SELECT p.id, p.business_id, p.id::text FROM ss_previews p \
             WHERE p.state = 'sent' LIMIT 1",
        )
        .fetch_one(&t.owner)
        .await
        .unwrap();
        // The seeded token of that preview is sha256(preview id text).
        let hash = token::hash(&token_text).to_vec();

        enum Bind {
            Uuid(Uuid),
            Bytes(Vec<u8>),
            Text(&'static str),
            Time(DateTime<Utc>),
            Int(i64),
            Float(f64),
            Ints(Vec<i64>),
        }

        /// Explain one statement with its binds in a transaction that is rolled back (so an
        /// UPDATE leaves the data as it was). Returns the execution time in ms and the plan.
        async fn explain(db: &TestDb, name: &str, sql: &str, binds: Vec<Bind>) -> (f64, String) {
            let mut conn = db.owner.acquire().await.unwrap();
            let mut tx = sqlx::Acquire::begin(&mut *conn).await.unwrap();
            let mut q = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
                "EXPLAIN (ANALYZE, BUFFERS, FORMAT TEXT) {sql}"
            )));
            for b in binds {
                q = match b {
                    Bind::Uuid(v) => q.bind(v),
                    Bind::Bytes(v) => q.bind(v),
                    Bind::Text(v) => q.bind(v),
                    Bind::Time(v) => q.bind(v),
                    Bind::Int(v) => q.bind(v),
                    Bind::Float(v) => q.bind(v),
                    Bind::Ints(v) => q.bind(v),
                };
            }
            let lines: Vec<String> = q.fetch_all(&mut *tx).await.unwrap();
            tx.rollback().await.unwrap();
            let total = lines
                .iter()
                .find_map(|l| l.strip_prefix("Execution Time: "))
                .and_then(|l| l.strip_suffix(" ms"))
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(f64::MAX);
            let plan = lines.join("\n");
            println!("--- {name}: {total} ms\n{plan}");
            (total, plan)
        }

        let now = Utc::now();
        let mut worst_user_ms: f64 = 0.0;
        let user_statements = [
            (
                "resolve token (token row + preview by primary key)",
                db::LOOKUP_TOKEN_SQL.to_owned(),
                vec![Bind::Bytes(hash)],
            ),
            (
                "active preview of a business",
                db::active_preview_sql(),
                vec![Bind::Uuid(business_id)],
            ),
            (
                "count an open",
                db::count_open_sql(),
                vec![Bind::Uuid(preview_id), Bind::Time(now)],
            ),
            (
                "events of a preview",
                db::EVENTS_SQL.to_owned(),
                vec![Bind::Uuid(preview_id), Bind::Int(50)],
            ),
            (
                "revoke all links of a preview",
                db::REVOKE_TOKENS_SQL.to_owned(),
                vec![Bind::Uuid(preview_id), Bind::Text("admin"), Bind::Time(now)],
            ),
        ];
        for (name, sql, binds) in user_statements {
            let (ms, plan) = explain(&t, name, &sql, binds).await;
            assert!(!plan.contains("Seq Scan"), "{name} scans a table:\n{plan}");
            worst_user_ms = worst_user_ms.max(ms);
        }
        let time_bar = crate::ss::perf_bar::time_bar_ms(1_000.0);
        assert!(
            worst_user_ms < time_bar,
            "a user call took {worst_user_ms} ms (bar {time_bar} ms)"
        );

        // The outbox claim on 100,000 rows, 1% of them due: the real statements.
        let claim_binds = || {
            vec![
                Bind::Time(now),
                Bind::Int(10),
                Bind::Float(outbox::CLAIM_LEASE_SECS as f64),
                Bind::Ints(outbox::BACKOFF_SECS.to_vec()),
            ]
        };
        let (claim_ms, plan) = explain(
            &t,
            "outbox claim (FOR UPDATE SKIP LOCKED, limit 10)",
            &db::claim_outbox_sql(false),
            claim_binds(),
        )
        .await;
        assert!(
            !plan.contains("Seq Scan"),
            "the claim scans a table:\n{plan}"
        );
        let time_bar = crate::ss::perf_bar::time_bar_ms(20.0);
        assert!(
            claim_ms < time_bar,
            "the outbox claim took {claim_ms} ms (bar {time_bar} ms)"
        );
        let (scoped_ms, plan) = explain(
            &t,
            "outbox claim of one website",
            &db::claim_outbox_sql(true),
            {
                let mut binds = claim_binds();
                binds.push(Bind::Uuid(
                    sqlx::query_scalar("SELECT website_id FROM ss_website_outbox LIMIT 1")
                        .fetch_one(&t.owner)
                        .await
                        .unwrap(),
                ));
                binds
            },
        )
        .await;
        assert!(
            !plan.contains("Seq Scan"),
            "the scoped claim scans a table:\n{plan}"
        );
        let time_bar = crate::ss::perf_bar::time_bar_ms(1_000.0);
        assert!(
            scoped_ms < time_bar,
            "the scoped outbox claim took {scoped_ms} ms (bar {time_bar} ms)"
        );
        let (fail_ms, plan) = {
            // The row the fail statement acts on: claim one for real, in a transaction that is
            // rolled back after the explain.
            let mut conn = t.owner.acquire().await.unwrap();
            let mut tx = sqlx::Acquire::begin(&mut *conn).await.unwrap();
            let claimed = outbox::claim(&mut tx, now, 1).await.unwrap().remove(0);
            let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "EXPLAIN (ANALYZE, BUFFERS, FORMAT TEXT) {}",
                db::FAIL_OUTBOX_SQL
            )))
            .bind(claimed.id)
            .bind(claimed.claim_id.unwrap())
            .bind("boom")
            .bind(outbox::BACKOFF_SECS.to_vec())
            .bind(now)
            .fetch_all(&mut *tx)
            .await
            .unwrap();
            tx.rollback().await.unwrap();
            let total = lines
                .iter()
                .find_map(|l| l.strip_prefix("Execution Time: "))
                .and_then(|l| l.strip_suffix(" ms"))
                .and_then(|v| v.parse::<f64>().ok())
                .unwrap_or(f64::MAX);
            let plan = lines.join("\n");
            println!("--- outbox fail: {total} ms\n{plan}");
            (total, plan)
        };
        assert!(!plan.contains("Seq Scan"), "fail scans a table:\n{plan}");
        let time_bar = crate::ss::perf_bar::time_bar_ms(1_000.0);
        assert!(
            fail_ms < time_bar,
            "the outbox fail took {fail_ms} ms (bar {time_bar} ms)"
        );

        // And the real function, timed from the outside, on the app role. Only a smoke bound:
        // the speed gate is the in-database time above.
        let mut conn = t.app.acquire().await.unwrap();
        let started = Instant::now();
        let claimed = outbox::claim(&mut conn, now, 10).await.unwrap();
        let wall = started.elapsed();
        println!(
            "outbox::claim wall time {wall:?} for {} rows",
            claimed.len()
        );
        assert_eq!(claimed.len(), 10);
        let time_bar = crate::ss::perf_bar::time_bar_ms(1000.0);
        assert!(
            wall.as_secs_f64() * 1000.0 < time_bar,
            "outbox::claim took {wall:?} (bar {time_bar} ms)"
        );
    }
}
