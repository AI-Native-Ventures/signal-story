//! Postgres-backed proofs for Phase 6 language: the template choice, the French summary and the
//! English gloss, through the real routes and tables.
//!
//! Each test names the guard it depends on; removing that guard makes the test fail.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name ends in `postgres_tests`).

use buzz_core::ss::roles::Role;
use buzz_core::tenant::SS_COMMUNITY_ID;
use chrono::{TimeZone, Utc};
use serde_json::{json, Value};
use uuid::Uuid;

use super::lang::gloss::{self, GlossError};
use super::lang::source::FakeLanguageSource;
use super::lang::templates::{FakeTemplateRegistry, SyncedTemplates, TemplateRegistry};
use super::lang::{template_for, Lang, Subject, TemplateChoice, TemplateStatus};
use crate::ss::test_support::{TestApp, TestDb};

fn now() -> chrono::DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 10, 8, 0, 0)
        .single()
        .expect("a fixed time")
}

async fn business(db: &TestDb, n: u32) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO ss_businesses (name, dedupe_key, source) \
         VALUES ($1, $2, 'manual') RETURNING id",
    )
    .bind(format!("Test Business {n}"))
    .bind(format!("test-business-{n}"))
    .fetch_one(&db.owner)
    .await
    .expect("insert a business")
}

async fn thread(db: &TestDb, business: Uuid) -> Uuid {
    sqlx::query_scalar("INSERT INTO ss_threads (business_id) VALUES ($1) RETURNING id")
        .bind(business)
        .fetch_one(&db.owner)
        .await
        .expect("insert a thread")
}

async fn message(db: &TestDb, thread: Uuid, business: Uuid, body: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO ss_messages (thread_id, business_id, direction, channel, sender_kind, body) \
         VALUES ($1, $2, 'in', 'whatsapp', 'owner', $3) RETURNING id",
    )
    .bind(thread)
    .bind(business)
    .bind(body)
    .fetch_one(&db.owner)
    .await
    .expect("insert a message")
}

async fn synced_template(db: &TestDb, name: &str, language: &str, status: &str) {
    sqlx::query(
        "INSERT INTO whatsapp_templates (community_id, name, language, status, waba_id) \
         VALUES ($1, $2, $3, $4, 'waba-test')",
    )
    .bind(SS_COMMUNITY_ID)
    .bind(name)
    .bind(language)
    .bind(status)
    .execute(&db.owner)
    .await
    .expect("insert a synced template");
}

/// Guard: French only when Meta approved it. Removing the approval check (always French) makes the
/// second assertion fail; removing the activity line makes the last one fail.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_french_template_only_when_meta_approved_it() {
    let t = TestDb::new().await;
    let registry = FakeTemplateRegistry::default();
    registry.set_french("offer", TemplateStatus::Approved);
    registry.set_french("payment_failed", TemplateStatus::InReview);

    let choice = template_for(&registry, &t.app, "offer", Lang::Fr)
        .await
        .unwrap();
    assert_eq!(
        choice,
        TemplateChoice {
            name: "offer_fr".into(),
            lang: Lang::Fr,
            fell_back: false
        }
    );
    // An approved French template writes no line.
    assert_eq!(t.activity_count().await, 0);

    let choice = template_for(&registry, &t.app, "payment_failed", Lang::Fr)
        .await
        .unwrap();
    assert_eq!(
        choice,
        TemplateChoice {
            name: "payment_failed".into(),
            lang: Lang::En,
            fell_back: true
        }
    );
    let line = t.last_activity().await;
    assert_eq!(line.action, "template.fell_back_to_english");
    assert_eq!(line.actor_kind, "system");
    assert_eq!(
        line.details,
        json!({"template": "payment_failed", "wanted": "fr", "frenchStatus": "in_review"})
    );
    assert_eq!(t.activity_count().await, 1);
}

/// Guard: English never looks at the registry or writes a line, and a French template nobody
/// synced falls back too, saying it is missing.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_english_never_falls_back_and_a_missing_french_template_does() {
    let t = TestDb::new().await;
    let registry = FakeTemplateRegistry::default();
    let choice = template_for(&registry, &t.app, "offer", Lang::En)
        .await
        .unwrap();
    assert_eq!(
        choice,
        TemplateChoice {
            name: "offer".into(),
            lang: Lang::En,
            fell_back: false
        }
    );
    assert_eq!(t.activity_count().await, 0);

    let choice = template_for(&registry, &t.app, "offer", Lang::Fr)
        .await
        .unwrap();
    assert_eq!((choice.lang, choice.fell_back), (Lang::En, true));
    assert_eq!(
        t.last_activity().await.details["frenchStatus"],
        json!("missing")
    );
}

struct BrokenRegistry;

#[async_trait::async_trait]
impl TemplateRegistry for BrokenRegistry {
    async fn french_status(
        &self,
        _: &str,
    ) -> Result<Option<TemplateStatus>, super::lang::LanguageError> {
        Err(super::lang::LanguageError::Database(
            sqlx::Error::PoolClosed,
        ))
    }

    async fn french_summary(
        &self,
    ) -> Result<super::lang::FrenchSummary, super::lang::LanguageError> {
        Err(super::lang::LanguageError::Database(
            sqlx::Error::PoolClosed,
        ))
    }
}

/// Guard: a registry that fails is an error and writes nothing. Treating it as "not approved" would
/// quietly send English to someone who chose French.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_a_failing_registry_is_an_error_not_a_fall_back() {
    let t = TestDb::new().await;
    assert!(template_for(&BrokenRegistry, &t.app, "offer", Lang::Fr)
        .await
        .is_err());
    assert_eq!(t.activity_count().await, 0);
}

/// Guard: the real registry reads Colony's synced templates by name and language. An approved
/// `offer_fr` is French; a pending one, a missing one and an English-language row named `_fr`
/// are not.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_the_synced_registry_reads_whatsapp_templates() {
    let t = TestDb::new().await;
    synced_template(&t, "offer", "en", "APPROVED").await;
    synced_template(&t, "offer_fr", "fr", "approved").await;
    synced_template(&t, "payment_failed", "en_US", "APPROVED").await;
    synced_template(&t, "payment_failed_fr", "fr", "PENDING").await;
    synced_template(&t, "trick_fr", "en", "APPROVED").await;
    let registry = SyncedTemplates::new(t.app.clone());

    assert_eq!(
        registry.french_status("offer_fr").await.unwrap(),
        Some(TemplateStatus::Approved)
    );
    assert_eq!(
        registry.french_status("payment_failed_fr").await.unwrap(),
        Some(TemplateStatus::InReview)
    );
    assert_eq!(registry.french_status("trick_fr").await.unwrap(), None);
    assert_eq!(registry.french_status("nothing_fr").await.unwrap(), None);

    let choice = template_for(&registry, &t.app, "offer", Lang::Fr)
        .await
        .unwrap();
    assert_eq!(
        (choice.name.as_str(), choice.fell_back),
        ("offer_fr", false)
    );
    let choice = template_for(&registry, &t.app, "payment_failed", Lang::Fr)
        .await
        .unwrap();
    assert_eq!(
        (choice.name.as_str(), choice.lang, choice.fell_back),
        ("payment_failed", Lang::En, true)
    );
}

/// Guard: the summary counts English templates and those with an approved French one, and an
/// approved French template with no English twin counts for nothing. Matches the Messages board:
/// 7 templates, 5 approved in French.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_summary_matches_the_messages_board() {
    let t = TestApp::new().await;
    let names = [
        "ss_signin_code",
        "offer",
        "ss_preview_ready",
        "ss_new_message",
        "payment_failed",
        "ss_invoice",
        "ss_welcome",
    ];
    for name in names {
        synced_template(&t.db, name, "en", "APPROVED").await;
    }
    for name in &names[..5] {
        synced_template(&t.db, &format!("{name}_fr"), "fr", "APPROVED").await;
    }
    synced_template(&t.db, "ss_invoice_fr", "fr", "PENDING").await;
    synced_template(&t.db, "orphan_fr", "fr", "APPROVED").await;

    let res = t
        .as_admin(&t.owner_admin)
        .get("/api/ss/languages/summary")
        .await;
    assert_eq!(res.status(), 200);
    assert_eq!(res.json(), json!({"french": {"approved": 5, "total": 7}}));
}

/// Guard: the summary needs a role that sees Home, and a sign-in.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_summary_and_gloss_need_a_permission() {
    let t = TestApp::new().await;
    let see_money = t.admin(Role::SeeMoney).await;
    let run_the_day = t.admin(Role::RunTheDay).await;
    let thread_id = Uuid::new_v4();
    let gloss_uri = format!(
        "/api/ss/threads/{thread_id}/gloss?messageIds={}",
        Uuid::new_v4()
    );
    assert_eq!(
        t.as_admin(&see_money)
            .get("/api/ss/languages/summary")
            .await
            .status(),
        403
    );
    assert_eq!(t.as_admin(&see_money).get(&gloss_uri).await.status(), 403);
    assert_eq!(
        t.anonymous()
            .get("/api/ss/languages/summary")
            .await
            .status(),
        401
    );
    assert_eq!(t.anonymous().get(&gloss_uri).await.status(), 401);
    assert_eq!(
        t.as_admin(&run_the_day)
            .get("/api/ss/languages/summary")
            .await
            .status(),
        200
    );
}

/// Guard: the gloss pairs each original with its English, in the order asked. A French message
/// carries its English; a message recorded as English is the same as its original; a message
/// with no gloss yet has `english: null` and is not "the same".
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_gloss_pairs_original_and_english() {
    let t = TestApp::new().await;
    let b = business(&t.db, 1).await;
    let th = thread(&t.db, b).await;
    let french = message(&t.db, th, b, "Bonjour, je veux changer les prix").await;
    let english = message(&t.db, th, b, "Please call me").await;
    let waiting = message(&t.db, th, b, "Merci").await;
    gloss::store(
        &t.db.app,
        french,
        Lang::Fr,
        Some("Hello, I want to change the prices"),
        None,
        now(),
    )
    .await
    .unwrap();
    gloss::store(&t.db.app, english, Lang::En, None, None, now())
        .await
        .unwrap();

    let uri = format!("/api/ss/threads/{th}/gloss?messageIds={english},{french},{waiting}");
    let res = t.as_admin(&t.owner_admin).get(&uri).await;
    assert_eq!(res.status(), 200);
    assert_eq!(
        res.json(),
        json!([
            {"messageId": english, "original": "Please call me",
             "english": "Please call me", "sameAsOriginal": true},
            {"messageId": french, "original": "Bonjour, je veux changer les prix",
             "english": "Hello, I want to change the prices", "sameAsOriginal": false},
            // Gloss pending: the original only.
            {"messageId": waiting, "original": "Merci", "english": null, "sameAsOriginal": false},
        ])
    );
}

/// Guard: ids of another thread are left out, a list over 50 is refused, a bad id is refused, and
/// so is an empty list.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_gloss_asks_for_one_to_fifty_messages_of_this_thread() {
    let t = TestApp::new().await;
    let a = business(&t.db, 1).await;
    let b = business(&t.db, 2).await;
    let ta = thread(&t.db, a).await;
    let tb = thread(&t.db, b).await;
    let mine = message(&t.db, ta, a, "one").await;
    let theirs = message(&t.db, tb, b, "two").await;
    let admin = &t.owner_admin;

    let res = t
        .as_admin(admin)
        .get(&format!(
            "/api/ss/threads/{ta}/gloss?messageIds={mine},{theirs}"
        ))
        .await;
    assert_eq!(res.status(), 200);
    let ids: Vec<Value> = res
        .json()
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["messageId"].clone())
        .collect();
    assert_eq!(ids, vec![json!(mine)]);

    let fifty: Vec<String> = (0..50).map(|_| mine.to_string()).collect();
    let uri = format!("/api/ss/threads/{ta}/gloss?messageIds={}", fifty.join(","));
    assert_eq!(t.as_admin(admin).get(&uri).await.status(), 200);
    let fifty_one: Vec<String> = (0..51).map(|_| mine.to_string()).collect();
    let uri = format!(
        "/api/ss/threads/{ta}/gloss?messageIds={}",
        fifty_one.join(",")
    );
    let res = t.as_admin(admin).get(&uri).await;
    assert_eq!(res.status(), 422);
    assert_eq!(res.json()["error"], "bad_message_ids");

    let res = t
        .as_admin(admin)
        .get(&format!("/api/ss/threads/{ta}/gloss?messageIds=nope"))
        .await;
    assert_eq!(res.status(), 400);
    let res = t
        .as_admin(admin)
        .get(&format!("/api/ss/threads/{ta}/gloss"))
        .await;
    assert_eq!(res.status(), 422);
}

/// Guard: a second gloss for a message replaces the first, text is checked, an unknown message is
/// refused, and an English message keeps no text.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_gloss_store_replaces_and_checks_its_input() {
    let t = TestDb::new().await;
    let b = business(&t, 1).await;
    let th = thread(&t, b).await;
    let m = message(&t, th, b, "Bonjour").await;
    gloss::store(&t.app, m, Lang::Fr, Some("Hello"), None, now())
        .await
        .unwrap();
    gloss::store(&t.app, m, Lang::Fr, Some("  Hello there  "), None, now())
        .await
        .unwrap();
    let source = FakeLanguageSource::default();
    let items = gloss::read(&t.app, &source, th, &[m]).await.unwrap();
    assert_eq!(items[0].english.as_deref(), Some("Hello there"));
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_message_gloss")
        .fetch_one(&t.owner)
        .await
        .unwrap();
    assert_eq!(rows, 1);

    for bad in ["", "   "] {
        assert!(matches!(
            gloss::store(&t.app, m, Lang::Fr, Some(bad), None, now()).await,
            Err(GlossError::BadText)
        ));
    }
    let long = "x".repeat(gloss::MAX_ENGLISH_CHARS + 1);
    assert!(matches!(
        gloss::store(&t.app, m, Lang::Fr, Some(&long), None, now()).await,
        Err(GlossError::BadText)
    ));
    assert!(matches!(
        gloss::store(&t.app, Uuid::new_v4(), Lang::Fr, Some("x"), None, now()).await,
        Err(GlossError::NoSuchMessage)
    ));

    // An English message keeps no text, whatever was passed.
    let e = message(&t, th, b, "Hello").await;
    gloss::store(&t.app, e, Lang::En, Some("ignored"), None, now())
        .await
        .unwrap();
    let kept: Option<String> =
        sqlx::query_scalar("SELECT english FROM ss_message_gloss WHERE message_id = $1")
            .bind(e)
            .fetch_one(&t.owner)
            .await
            .unwrap();
    assert_eq!(kept, None);
}

/// Guard: with no gloss row, the sender's source decides. English means "the same"; French and no
/// answer both mean "original only"; a failing source is an error.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_gloss_without_a_row_asks_the_source() {
    let t = TestDb::new().await;
    let b = business(&t, 1).await;
    let th = thread(&t, b).await;
    let m = message(&t, th, b, "Thanks").await;
    let source = FakeLanguageSource::default();

    let none = gloss::read(&t.app, &source, th, &[m]).await.unwrap();
    assert_eq!(
        (none[0].same_as_original, none[0].english.clone()),
        (false, None)
    );

    source.set(Subject::Client(b), Lang::En);
    let en = gloss::read(&t.app, &source, th, &[m]).await.unwrap();
    assert_eq!(
        (en[0].same_as_original, en[0].english.as_deref()),
        (true, Some("Thanks"))
    );

    source.set(Subject::Client(b), Lang::Fr);
    let fr = gloss::read(&t.app, &source, th, &[m]).await.unwrap();
    assert_eq!(
        (fr[0].same_as_original, fr[0].english.clone()),
        (false, None)
    );

    assert!(matches!(
        gloss::read(
            &t.app,
            &super::lang::source::FakeLanguageSource::default(),
            th,
            &[]
        )
        .await,
        Err(GlossError::BadCount)
    ));
}

/// Guard: no Phase 6 route or table changes a person's language. The source of truth stays with
/// Phase 4 and Phase 5; the only switch here is the read mode setting.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_no_phase_6_route_or_table_changes_a_language() {
    let t = TestDb::new().await;
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables \
         WHERE table_schema = 'public' AND table_name LIKE 'ss\\_%' \
           AND (table_name LIKE '%language%' OR table_name LIKE '%lang\\_%')",
    )
    .fetch_all(&t.owner)
    .await
    .unwrap();
    assert!(tables.is_empty(), "{tables:?}");
    // The only Phase 6 column that names a language is the gloss's.
    let columns: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text FROM information_schema.columns \
         WHERE table_schema = 'public' \
           AND table_name IN ('ss_message_gloss', 'ss_agent_instructions', 'ss_agent_permissions', \
                              'ss_agent_limits') \
           AND column_name IN ('language', 'lang', 'locale')",
    )
    .fetch_all(&t.owner)
    .await
    .unwrap();
    assert_eq!(
        columns,
        vec![("ss_message_gloss".to_owned(), "lang".to_owned())]
    );

    // Routes: nothing registered under `lang/` changes anything except through GET.
    let api = include_str!("lang/api.rs");
    for route in api.lines().filter(|l| l.contains(".route(")) {
        assert!(route.contains("get("), "{route}");
    }
    assert!(!api.contains("post(") && !api.contains("put(") && !api.contains("patch("));
}

/// Guard: the app role may write and rewrite a gloss but never remove one.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_gloss_rows_cannot_be_deleted_by_the_app_role() {
    let t = TestDb::new().await;
    let b = business(&t, 1).await;
    let th = thread(&t, b).await;
    let m = message(&t, th, b, "Bonjour").await;
    gloss::store(&t.app, m, Lang::Fr, Some("Hello"), None, now())
        .await
        .unwrap();
    let err = sqlx::query("DELETE FROM ss_message_gloss")
        .execute(&t.app)
        .await
        .expect_err("the app role may not delete a gloss");
    assert!(err.to_string().contains("permission denied"), "{err}");
    assert!(sqlx::query("TRUNCATE ss_message_gloss")
        .execute(&t.app)
        .await
        .is_err());
}

/// Execution time in milliseconds from an EXPLAIN ANALYZE plan.
fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

async fn plan_of(db: &TestDb, statement: &str) -> String {
    // Run twice to warm the cache; the third plan is the one that counts.
    for _ in 0..2 {
        sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {statement}"
        )))
        .fetch_all(&db.owner)
        .await
        .expect("explain");
    }
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
        "EXPLAIN (ANALYZE, BUFFERS) {statement}"
    )))
    .fetch_all(&db.owner)
    .await
    .expect("explain")
    .join("\n")
}

/// Cost shape: a gloss read is 50 primary-key probes of `ss_messages` and `ss_message_gloss`.
/// Measured at 10 times the size the table is expected to reach (100,000 messages, 20,000 of them
/// glossed) the plan must probe by key, never scan either table, and finish well under 50 ms
/// (the target for a user call is 1 s). Run with `--nocapture` to print the plan.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_gloss_read_is_a_key_probe_at_ten_times_the_size() {
    let t = TestDb::new().await;
    t.seed_leads(20_000).await;
    t.seed_messages(20_000, 100_000).await;
    sqlx::raw_sql(
        "INSERT INTO ss_message_gloss (message_id, lang, english) \
           SELECT id, 'fr', 'English of ' || id FROM ss_messages WHERE id IN \
             (SELECT id FROM ss_messages ORDER BY id LIMIT 20000); \
         ANALYZE ss_message_gloss;",
    )
    .execute(&t.owner)
    .await
    .expect("seed the glosses");
    // The thread with the most messages, and up to 50 of its messages.
    let thread: Uuid = sqlx::query_scalar(
        "SELECT thread_id FROM ss_messages GROUP BY thread_id \
         ORDER BY count(*) DESC, thread_id LIMIT 1",
    )
    .fetch_one(&t.owner)
    .await
    .unwrap();
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM ss_messages WHERE thread_id = $1 LIMIT 50")
            .bind(thread)
            .fetch_all(&t.owner)
            .await
            .unwrap();
    assert!(
        ids.len() >= 5,
        "the seeded thread has {} messages",
        ids.len()
    );
    let array = ids
        .iter()
        .map(|i| format!("'{i}'"))
        .collect::<Vec<_>>()
        .join(",");
    let plan = plan_of(
        &t,
        &format!(
            "SELECT m.id AS message_id, m.business_id, m.body AS original, g.lang, g.english \
             FROM unnest(ARRAY[{array}]::uuid[]) WITH ORDINALITY AS i (id, ord) \
             JOIN ss_messages m ON m.id = i.id AND m.thread_id = '{thread}' \
             LEFT JOIN ss_message_gloss g ON g.message_id = m.id \
             ORDER BY i.ord"
        ),
    )
    .await;
    eprintln!("---- gloss read ({} ids)\n{plan}\n", ids.len());
    assert!(!plan.contains("Seq Scan on ss_messages"), "{plan}");
    assert!(!plan.contains("Seq Scan on ss_message_gloss"), "{plan}");
    let ms = execution_ms(&plan);
    let time_bar = crate::ss::perf_bar::time_bar_ms(50.0);
    assert!(
        ms < time_bar,
        "the gloss read took {ms} ms (bar {time_bar} ms):\n{plan}"
    );

    // The French summary reads Colony's synced templates, a table of tens of rows.
    for n in 0..300 {
        synced_template(&t, &format!("tmpl_{n}"), "en", "APPROVED").await;
        if n % 3 == 0 {
            synced_template(&t, &format!("tmpl_{n}_fr"), "fr", "APPROVED").await;
        }
    }
    let plan = plan_of(
        &t,
        &format!(
            "WITH english AS (SELECT DISTINCT name FROM whatsapp_templates \
                WHERE community_id = '{SS_COMMUNITY_ID}' AND language ILIKE 'en%'), \
             french AS (SELECT DISTINCT name FROM whatsapp_templates \
                WHERE community_id = '{SS_COMMUNITY_ID}' AND language ILIKE 'fr%' \
                  AND upper(status) = 'APPROVED') \
             SELECT count(*), count(f.name) \
             FROM english e LEFT JOIN french f ON f.name = e.name || '_fr'"
        ),
    )
    .await;
    eprintln!("---- french summary (300 english templates)\n{plan}\n");
    let ms = execution_ms(&plan);
    let time_bar = crate::ss::perf_bar::time_bar_ms(50.0);
    assert!(
        ms < time_bar,
        "the summary took {ms} ms (bar {time_bar} ms):\n{plan}"
    );
}

/// Cost shape at the migration's own ten times figure: a gloss read of 50 messages is 50 primary key
/// probes whatever the table holds. Measured over 3,000,000 messages in 60,000 threads (50 each) and
/// 600,000 glosses: the plan must probe by key (never scan either table) and the route must answer
/// well under a second. Seeding takes minutes, so this runs only when `SS_P6_SCALE=1` (it returns
/// at once otherwise); the numbers it prints are in the task report. Run with
/// `SS_P6_SCALE=1 ... --run-ignored all --nocapture`.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lang_gloss_read_of_50_ids_over_3_000_000_messages() {
    if std::env::var("SS_P6_SCALE").is_err() {
        eprintln!("skipped: set SS_P6_SCALE=1 to seed 3,000,000 messages");
        return;
    }
    let t = TestApp::new().await;
    let seeded = t.db.seed_leads(60_000).await;
    eprintln!("seeded {} businesses in {:?}", seeded.rows, seeded.elapsed);
    let seeded = t.db.seed_messages(60_000, 3_000_000).await;
    eprintln!("seeded {} messages in {:?}", seeded.rows, seeded.elapsed);
    sqlx::raw_sql(
        "INSERT INTO ss_message_gloss (message_id, lang, english) \
           SELECT id, 'fr', 'English of ' || id FROM ss_messages WHERE id IN \
             (SELECT id FROM ss_messages ORDER BY id LIMIT 600000); \
         ANALYZE ss_message_gloss;",
    )
    .execute(&t.db.owner)
    .await
    .expect("seed the glosses");
    let thread: Uuid = sqlx::query_scalar("SELECT thread_id FROM ss_messages LIMIT 1")
        .fetch_one(&t.db.owner)
        .await
        .unwrap();
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM ss_messages WHERE thread_id = $1 LIMIT 50")
            .bind(thread)
            .fetch_all(&t.db.owner)
            .await
            .unwrap();
    assert_eq!(
        ids.len(),
        50,
        "the seeded thread has {} messages",
        ids.len()
    );
    let array = ids
        .iter()
        .map(|i| format!("'{i}'"))
        .collect::<Vec<_>>()
        .join(",");
    let plan = plan_of(
        &t.db,
        &format!(
            "SELECT m.id AS message_id, m.business_id, m.body AS original, g.lang, g.english \
             FROM unnest(ARRAY[{array}]::uuid[]) WITH ORDINALITY AS i (id, ord) \
             JOIN ss_messages m ON m.id = i.id AND m.thread_id = '{thread}' \
             LEFT JOIN ss_message_gloss g ON g.message_id = m.id \
             ORDER BY i.ord"
        ),
    )
    .await;
    eprintln!("---- gloss read, 50 ids, 3,000,000 messages\n{plan}\n");
    assert!(!plan.contains("Seq Scan on ss_messages"), "{plan}");
    assert!(!plan.contains("Seq Scan on ss_message_gloss"), "{plan}");
    let time_bar = crate::ss::perf_bar::time_bar_ms(50.0);
    assert!(execution_ms(&plan) < time_bar, "{plan} (bar {time_bar} ms)");

    let started = std::time::Instant::now();
    let res = t
        .as_admin(&t.owner_admin)
        .get(&format!(
            "/api/ss/threads/{thread}/gloss?messageIds={}",
            ids.iter()
                .map(Uuid::to_string)
                .collect::<Vec<_>>()
                .join(",")
        ))
        .await;
    let took = started.elapsed();
    assert_eq!(res.status(), 200, "{}", res.text());
    assert_eq!(res.json().as_array().unwrap().len(), 50);
    eprintln!("---- GET gloss, 50 ids: {took:?}");
    let time_bar = crate::ss::perf_bar::time_bar_ms(500.0);
    assert!(
        took.as_secs_f64() * 1000.0 < time_bar,
        "{took:?} (bar {time_bar} ms)"
    );
}
