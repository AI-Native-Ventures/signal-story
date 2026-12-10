//! Postgres-backed proofs for the notices ledger: the quiet-hours deferral, the stale-notice skip,
//! the open mark, one send per notice across machines, the statement count of a tick, and the
//! visible skip.
//!
//! The outside parts (consent and the stop list, the WhatsApp sender, the Messages thread) are
//! fakes; no real service is called. Time is a settable clock, so "19:00" and "08:00" are states of
//! the test, not waits.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name ends with `postgres_tests`). Run locally with
//! `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Debug;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use buzz_core::ss::clock::Clock;
use chrono::{DateTime, Utc};
use serde_json::json;
use ss_notices::NoticeKind;
use tower::ServiceExt;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::Layer;
use uuid::Uuid;

use super::open::{self, OpenState, Opened};
use super::scheduler::{self, Scheduler, TickReport};
use super::{
    enqueue, lines_for_business, Facts, FactsProbe, IndexedNotice, NewNotice, NoticeDeps,
    NoticeFacts, NoticeId, NoticeIndex, NoticeSender, PortError, SendOutcome, SendRequest,
};
use crate::ss::activity::Actor;
use crate::ss::settings;
use crate::ss::test_support::TestDb;

const PORTAL: &str = "my.canary.test";
const PREVIEW: &str = "preview.canary.test";
const THABO: &str = "27825550142";

fn at(s: &str) -> DateTime<Utc> {
    s.parse().expect("test instant")
}

// ---- fakes ------------------------------------------------------------------------------------

/// A clock the test moves. A notice about a business reads the same time as everything else.
#[derive(Clone)]
struct FakeClock(Arc<Mutex<DateTime<Utc>>>);

impl FakeClock {
    fn new(now: &str) -> Self {
        Self(Arc::new(Mutex::new(at(now))))
    }
    fn set(&self, now: &str) {
        *self.0.lock().unwrap() = at(now);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}

/// Consent, the stop list and the rest, set by the test. It counts its calls.
#[derive(Default)]
struct FakeFacts {
    stopped: Mutex<HashSet<String>>,
    /// `(person, supersede_key)` the owner already saw in the app.
    seen: Mutex<HashSet<(String, String)>>,
    without_consent: Mutex<HashSet<String>>,
    test_mode: AtomicBool,
    fail: AtomicBool,
    batches: Mutex<Vec<usize>>,
}

#[async_trait]
impl NoticeFacts for FakeFacts {
    async fn facts(&self, probes: &[FactsProbe]) -> Result<HashMap<NoticeId, Facts>, PortError> {
        self.batches.lock().unwrap().push(probes.len());
        if self.fail.load(Ordering::SeqCst) {
            return Err("the facts source is down".into());
        }
        let stopped = self.stopped.lock().unwrap();
        let seen = self.seen.lock().unwrap();
        let without = self.without_consent.lock().unwrap();
        Ok(probes
            .iter()
            .map(|p| {
                (
                    p.notice,
                    Facts {
                        consent: !without.contains(&p.person_key),
                        on_stop_list: stopped.contains(&p.person_key),
                        test_mode: self.test_mode.load(Ordering::SeqCst),
                        template_approved: true,
                        already_seen: seen
                            .contains(&(p.person_key.clone(), p.supersede_key.clone())),
                    },
                )
            })
            .collect())
    }
}

/// The WhatsApp sender: records what it was given and answers from a script (default: sent).
#[derive(Default)]
struct FakeSender {
    requests: Mutex<Vec<SendRequest>>,
    script: Mutex<VecDeque<SendOutcome>>,
    delay: Mutex<Duration>,
    panic_next: AtomicBool,
}

impl FakeSender {
    fn calls(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
    fn last(&self) -> SendRequest {
        self.requests
            .lock()
            .unwrap()
            .last()
            .cloned()
            .expect("the sender was called")
    }
}

#[async_trait]
impl NoticeSender for FakeSender {
    async fn send(&self, request: &SendRequest) -> SendOutcome {
        self.requests.lock().unwrap().push(request.clone());
        if self.panic_next.swap(false, Ordering::SeqCst) {
            panic!("the fake sender was told to panic");
        }
        let delay = *self.delay.lock().unwrap();
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        self.script
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| SendOutcome::Sent {
                provider_ref: Some(format!("wamid.{}", request.notice.simple())),
            })
    }
}

/// The Messages thread: records what it was told, and can be made to fail.
#[derive(Default)]
struct FakeIndex {
    told: Mutex<Vec<IndexedNotice>>,
    fail: AtomicBool,
}

#[async_trait]
impl NoticeIndex for FakeIndex {
    async fn index_notice(&self, notice: &IndexedNotice) -> Result<(), PortError> {
        if self.fail.load(Ordering::SeqCst) {
            return Err("the thread is not reachable".into());
        }
        self.told.lock().unwrap().push(notice.clone());
        Ok(())
    }
}

// ---- the harness ------------------------------------------------------------------------------

#[derive(Debug, sqlx::FromRow)]
struct Row {
    state: String,
    send_after: DateTime<Utc>,
    attempts: i32,
    sent_at: Option<DateTime<Utc>>,
    opened_at: Option<DateTime<Utc>>,
    skip_reason: Option<String>,
    defer_reason: Option<String>,
    last_error: Option<String>,
    indexed_at: Option<DateTime<Utc>>,
    provider_ref: Option<String>,
}

struct Env {
    db: TestDb,
    clock: FakeClock,
    facts: Arc<FakeFacts>,
    sender: Arc<FakeSender>,
    index: Arc<FakeIndex>,
    deps: Arc<NoticeDeps>,
    scheduler: Scheduler,
}

impl Env {
    /// A migrated database and a clock at `now`.
    async fn new(now: &str) -> Self {
        let db = TestDb::new().await;
        let clock = FakeClock::new(now);
        let facts = Arc::new(FakeFacts::default());
        let sender = Arc::new(FakeSender::default());
        let index = Arc::new(FakeIndex::default());
        let deps = Arc::new(NoticeDeps {
            clock: Arc::new(clock.clone()),
            facts: Arc::clone(&facts) as Arc<dyn NoticeFacts>,
            sender: Arc::clone(&sender) as Arc<dyn NoticeSender>,
            index: Arc::clone(&index) as Arc<dyn NoticeIndex>,
            portal_host: PORTAL.to_owned(),
        });
        let scheduler = Scheduler::new(db.app.clone(), Arc::clone(&deps));
        Self {
            db,
            clock,
            facts,
            sender,
            index,
            deps,
            scheduler,
        }
    }

    fn vars(kind: NoticeKind) -> Vec<String> {
        match kind {
            NoticeKind::PreviewReady => vec!["Thabo".into(), "Kasi Coals".into()],
            NoticeKind::NewMessage => vec!["Lerato".into(), "Kasi Coals".into()],
            NoticeKind::Receipt => vec!["Thabo".into(), "Kasi Coals".into()],
            NoticeKind::WebsiteLive => vec!["Kasi Coals".into()],
            NoticeKind::SignInCode => panic!("a code is never a notice"),
        }
    }

    fn new_notice(kind: NoticeKind, person: &str, key: &str) -> NewNotice {
        NewNotice {
            person: person.to_owned(),
            business: None,
            kind,
            vars: Self::vars(kind),
            supersede_key: key.to_owned(),
        }
    }

    async fn enqueue(&self, kind: NoticeKind, person: &str, key: &str) -> NoticeId {
        self.enqueue_new(Self::new_notice(kind, person, key)).await
    }

    async fn enqueue_new(&self, new: NewNotice) -> NoticeId {
        let mut tx = self.db.app.begin().await.expect("begin");
        let id = enqueue(&mut tx, &self.clock, new).await.expect("enqueue");
        tx.commit().await.expect("commit");
        id
    }

    async fn row(&self, id: NoticeId) -> Row {
        sqlx::query_as(
            "SELECT state, send_after, attempts, sent_at, opened_at, skip_reason, defer_reason, \
                    last_error, indexed_at, provider_ref FROM ss_notices WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&self.db.owner)
        .await
        .expect("the notice row")
    }

    async fn tick(&self) -> TickReport {
        self.scheduler.tick().await.expect("the tick runs")
    }

    async fn count(&self, sql: &'static str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&self.db.owner)
            .await
            .expect("count")
    }
}

// ---- counting the statements a tick runs --------------------------------------------------------

/// Counts the statements sqlx logs that mention `ss_notices`.
struct StatementCounter {
    count: Arc<AtomicUsize>,
}

struct TextVisitor(String);

impl tracing::field::Visit for TextVisitor {
    fn record_debug(&mut self, _field: &tracing::field::Field, value: &dyn Debug) {
        self.0.push_str(&format!("{value:?} "));
    }
    fn record_str(&mut self, _field: &tracing::field::Field, value: &str) {
        self.0.push_str(value);
        self.0.push(' ');
    }
}

impl<S: tracing::Subscriber> Layer<S> for StatementCounter {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
        if event.metadata().target() != "sqlx::query" {
            return;
        }
        let mut text = TextVisitor(String::new());
        event.record(&mut text);
        // The leader lock names the table in its key; it is not a statement on the ledger.
        if text.0.contains("ss_notices") && !text.0.contains("advisory") {
            self.count.fetch_add(1, Ordering::SeqCst);
        }
    }
}

/// Run `work` and return how many statements on `ss_notices` it ran (on this thread: the tests
/// that use it run on the current-thread runtime).
async fn notices_statements<F: std::future::Future>(work: F) -> (F::Output, usize) {
    let count = Arc::new(AtomicUsize::new(0));
    let subscriber = tracing_subscriber::registry().with(StatementCounter {
        count: Arc::clone(&count),
    });
    let guard = tracing::subscriber::set_default(subscriber);
    let out = work.await;
    drop(guard);
    (out, count.load(Ordering::SeqCst))
}

// ---- the portal host in front of the notice routes ----------------------------------------------

fn portal_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("index.html"),
        "<!doctype html><title>Signal Story</title><div id=root></div>",
    )
    .unwrap();
    dir
}

fn notice_app(env: &Env, dir: &tempfile::TempDir) -> Router {
    let ss = crate::config::SsConfig::from_lookup(|key| match key {
        "SS_PORTAL_HOST" => Some(PORTAL.to_owned()),
        "SS_PREVIEW_HOST" => Some(PREVIEW.to_owned()),
        "SS_PORTAL_DIR" => Some(dir.path().display().to_string()),
        _ => None,
    })
    .expect("a valid portal configuration");
    let router = open::router(OpenState::new(
        env.db.app.clone(),
        Arc::clone(&env.deps.clock),
        dir.path().to_path_buf(),
        PORTAL.to_owned(),
    ));
    crate::ss::p3::portal::host::guard(router, &ss)
}

async fn call(app: &Router, method: Method, host: &str, uri: &str) -> (StatusCode, String) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header(header::HOST, host)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("the router answers");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("body");
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

// ---- the proofs named in the brief ---------------------------------------------------------------

/// 19:00 in Johannesburg is quiet: the notice is stored deferred until 08:00 next day, nothing goes
/// out before, and with the clock at 08:00 the scheduler sends it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn quiet_hours_defer() {
    // 17:00 UTC is 19:00 in Johannesburg.
    let env = Env::new("2026-12-10T17:00:00Z").await;
    let id = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;

    let row = env.row(id).await;
    assert_eq!(row.state, "deferred");
    assert_eq!(row.send_after, at("2026-12-11T06:00:00Z"), "08:00 next day");
    assert_eq!(row.defer_reason.as_deref(), Some("quiet_hours"));

    // The scheduler at 19:00 and at 07:59 sends nothing.
    assert_eq!(env.tick().await.claimed, 0);
    env.clock.set("2026-12-11T05:59:00Z");
    assert_eq!(env.tick().await.claimed, 0);
    assert_eq!(env.sender.calls(), 0);

    // At 08:00 it goes, once.
    env.clock.set("2026-12-11T06:00:00Z");
    let report = env.tick().await;
    assert_eq!((report.claimed, report.sent), (1, 1));
    let row = env.row(id).await;
    assert_eq!(row.state, "sent");
    assert_eq!(row.sent_at, Some(at("2026-12-11T06:00:00Z")));
    assert_eq!(env.sender.calls(), 1);
    assert_eq!(env.tick().await.claimed, 0);
    assert_eq!(env.sender.calls(), 1, "a sent notice is never sent again");
}

/// A NewMessage notice deferred overnight is skipped with `already_seen` when the owner read the
/// message at 07:00.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn supersede_skips_stale() {
    let env = Env::new("2026-12-10T17:00:00Z").await;
    let id = env
        .enqueue(NoticeKind::NewMessage, THABO, "message-77")
        .await;
    assert_eq!(env.row(id).await.state, "deferred");

    // 07:00 Johannesburg: the owner reads message-77 in the app.
    env.clock.set("2026-12-11T05:00:00Z");
    env.facts
        .seen
        .lock()
        .unwrap()
        .insert((THABO.to_owned(), "message-77".to_owned()));

    env.clock.set("2026-12-11T06:00:00Z");
    let report = env.tick().await;
    assert_eq!((report.claimed, report.skipped, report.sent), (1, 1, 0));
    let row = env.row(id).await;
    assert_eq!(row.state, "skipped");
    assert_eq!(row.skip_reason.as_deref(), Some("already_seen"));
    assert_eq!(env.sender.calls(), 0);
}

/// Opening the link as a browser, a preview fetcher or a scanner does (a GET, a HEAD) leaves
/// `opened_at` empty; the app's POST sets it once and a second POST changes nothing.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn get_does_not_open_post_does() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let dir = portal_dir();
    let app = notice_app(&env, &dir);
    let id = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    env.tick().await;
    let token = env.sender.last().token;
    assert_eq!(env.row(id).await.state, "sent");

    let page = format!("/n/{token}");
    let opened = format!("/api/ss/portal/notices/{token}/opened");

    for method in [Method::GET, Method::HEAD] {
        let (status, body) = call(&app, method.clone(), PORTAL, &page).await;
        assert_eq!(status, StatusCode::OK, "{method}");
        if method == Method::GET {
            assert!(body.contains("<div id=root>"), "the app page: {body}");
        }
        assert_eq!(env.row(id).await.opened_at, None, "{method} must not open");
    }
    // A link on any other host is not served.
    let (status, _) = call(&app, Method::GET, "api.canary.test", &page).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The POST opens it, with the clock's time.
    env.clock.set("2026-12-10T08:04:00Z");
    let (status, body) = call(&app, Method::POST, PORTAL, &opened).await;
    assert_eq!((status, body.as_str()), (StatusCode::NO_CONTENT, ""));
    let first = env.row(id).await.opened_at;
    assert_eq!(first, Some(at("2026-12-10T08:04:00Z")));

    // A second POST, later, changes nothing.
    env.clock.set("2026-12-10T09:30:00Z");
    let (status, _) = call(&app, Method::POST, PORTAL, &opened).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(env.row(id).await.opened_at, first);

    // The POST on another host, with an unknown token, or with a malformed one, opens nothing.
    let (status, _) = call(&app, Method::POST, "api.canary.test", &opened).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let unknown = format!("/api/ss/portal/notices/{}/opened", "x".repeat(43));
    let (status, _) = call(&app, Method::POST, PORTAL, &unknown).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &app,
        Method::POST,
        PORTAL,
        "/api/ss/portal/notices/short/opened",
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The Messages line is worded from the two times: sent 08:00, opened 08:04.
    let first_open = env.row(id).await;
    assert_eq!(first_open.sent_at, Some(at("2026-12-10T08:00:00Z")));
}

/// Two machines tick at the same moment: one gets the lock and sends each due notice once, the
/// other does nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires Postgres"]
async fn two_machines_one_send() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    for n in 0..3 {
        env.enqueue(
            NoticeKind::PreviewReady,
            &format!("2782555010{n}"),
            &format!("preview-{n}"),
        )
        .await;
    }
    // The send is slow enough that the second tick arrives while the first holds the lock.
    *env.sender.delay.lock().unwrap() = Duration::from_millis(500);
    let other = Scheduler::new(env.db.app.clone(), Arc::clone(&env.deps));

    let (a, b) = tokio::join!(env.scheduler.tick(), other.tick());
    let (a, b) = (a.expect("tick a"), b.expect("tick b"));

    assert_eq!(
        [a.ran, b.ran].iter().filter(|ran| **ran).count(),
        1,
        "exactly one machine holds the lock: {a:?} {b:?}"
    );
    assert_eq!(a.sent + b.sent, 3);
    assert_eq!(env.sender.calls(), 3, "each due notice is sent once");
    let mut people: Vec<String> = env
        .sender
        .requests
        .lock()
        .unwrap()
        .iter()
        .map(|r| r.person_key.clone())
        .collect();
    people.sort();
    people.dedup();
    assert_eq!(people.len(), 3);
    assert_eq!(
        env.count("SELECT count(*) FROM ss_notices WHERE state = 'sent' AND attempts = 1")
            .await,
        3
    );
}

/// Even with no lock, two claims never take the same row: the claim itself is exclusive.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires Postgres"]
async fn claim_is_exclusive_without_the_lock() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    for n in 0..40 {
        env.enqueue(
            NoticeKind::PreviewReady,
            &format!("278255501{n:02}"),
            &format!("preview-{n}"),
        )
        .await;
    }
    let now = at("2026-12-10T08:00:00Z");
    let (a, b) = tokio::join!(
        scheduler::claim(&env.db.app, now, 40),
        scheduler::claim(&env.db.app, now, 40)
    );
    let mut ids: Vec<Uuid> = a
        .expect("claim a")
        .into_iter()
        .chain(b.expect("claim b"))
        .filter(|r| r.work == "send")
        .map(|r| r.id)
        .collect();
    assert_eq!(ids.len(), 40, "every row claimed");
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 40, "no row claimed twice");
}

/// 500 due notices use three statements on the ledger (claim, history, outcomes), however many are
/// due and however many rows the table holds, and the tick is fast at 10 times launch size.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn batch_query_count() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    seed_at_ten_times_launch(&env, at("2026-12-10T08:00:00Z")).await;
    assert_eq!(
        env.count("SELECT count(*) FROM ss_notices").await,
        50_500,
        "the table holds 50,000 notices of history plus 500 due and 500 later"
    );

    let started = Instant::now();
    let (report, statements) = notices_statements(env.scheduler.tick()).await;
    let elapsed = started.elapsed();
    let report = report.expect("the tick runs");
    eprintln!(
        "batch_query_count: tick over 50,500 rows with 500 due took {elapsed:?}, {statements} statements on ss_notices, {report:?}"
    );

    assert_eq!(report.claimed, 500);
    assert_eq!(report.sent, 500, "every due notice went: {report:?}");
    assert_eq!(env.sender.calls(), 500);
    assert_eq!(
        statements, 3,
        "claim, history and outcomes: three statements, whatever the batch size"
    );
    assert_eq!(
        env.facts.batches.lock().unwrap().as_slice(),
        [500],
        "one facts call for the whole batch"
    );
    assert!(
        elapsed < Duration::from_millis(250),
        "a tick over 500 due notices took {elapsed:?}"
    );

    // The next minute nothing is due: one statement on the ledger, and fast over 50,500 rows.
    let started = Instant::now();
    let (idle, idle_statements) = notices_statements(env.scheduler.tick()).await;
    let idle_elapsed = started.elapsed();
    let idle = idle.expect("tick");
    eprintln!(
        "batch_query_count: idle tick over 50,500 rows took {idle_elapsed:?}, {idle_statements} statements"
    );
    assert_eq!((idle.claimed, idle.sent), (0, 0));
    assert_eq!(
        idle_statements, 1,
        "an idle tick is the claim and nothing else"
    );
    assert!(
        idle_elapsed < Duration::from_millis(50),
        "an idle tick over 50,500 rows took {idle_elapsed:?}"
    );
}

/// 50,000 rows of history for 5,000 people, 500 due now and 500 later. Rows are built in SQL.
async fn seed_at_ten_times_launch(env: &Env, now: DateTime<Utc>) {
    // 49,500 sent notices of 5,000 people over the last 30 days, a hundred of them within the last
    // two days and opened.
    sqlx::query(
        "INSERT INTO ss_notices \
             (person_key, business_id, kind, vars, supersede_key, state, send_after, sent_at, \
              opened_at, indexed_at, link_token_hash, created_at) \
         SELECT '27' || lpad((g % 5000)::text, 9, '0'), \
                ('00000000-0000-4000-8000-' || lpad(to_hex(g % 5000), 12, '0'))::uuid, \
                (ARRAY['preview_ready', 'new_message', 'receipt'])[1 + g % 3], \
                '[\"Thabo\", \"Kasi Coals\"]'::jsonb, \
                'seed-' || g, 'sent', \
                s.at, s.at, s.at + interval '5 minutes', s.at, \
                sha256(convert_to('seed-token-' || g, 'UTF8')), s.at \
         FROM generate_series(1, 49500) g, \
              LATERAL (SELECT CASE WHEN g < 5000 AND g % 50 = 0 \
                                   THEN $1::timestamptz - interval '3 hours' \
                                   ELSE $1::timestamptz - interval '3 days' \
                                        - ((g % 27) * interval '1 day') \
                                        - ((g % 1440) * interval '1 minute') END AS at) s",
    )
    .bind(now)
    .execute(&env.db.owner)
    .await
    .expect("seed history");
    // 500 due now (people 0 to 499) and 500 later.
    sqlx::query(
        "INSERT INTO ss_notices \
             (person_key, business_id, kind, vars, supersede_key, state, send_after, created_at) \
         SELECT '27' || lpad((g % 5000)::text, 9, '0'), \
                ('00000000-0000-4000-8000-' || lpad(to_hex(g % 5000), 12, '0'))::uuid, \
                'preview_ready', '[\"Thabo\", \"Kasi Coals\"]'::jsonb, \
                'due-' || g, \
                CASE WHEN g < 500 THEN 'pending' ELSE 'deferred' END, \
                CASE WHEN g < 500 THEN $1::timestamptz - interval '1 minute' \
                     ELSE $1::timestamptz + interval '1 day' END, \
                $1::timestamptz - interval '1 hour' \
         FROM generate_series(0, 999) g",
    )
    .bind(now)
    .execute(&env.db.owner)
    .await
    .expect("seed due rows");
    sqlx::raw_sql("ANALYZE ss_notices")
        .execute(&env.db.owner)
        .await
        .expect("analyze");
}

/// A stop-listed number leaves a row `skipped / stop_list`, nothing reaches the sender, and the
/// Messages line text comes from that row.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn skips_are_visible() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let business = Uuid::new_v4();
    env.facts.stopped.lock().unwrap().insert(THABO.to_owned());
    let id = env
        .enqueue_new(NewNotice {
            business: Some(business),
            ..Env::new_notice(NoticeKind::PreviewReady, THABO, "preview-1")
        })
        .await;

    let report = env.tick().await;
    assert_eq!((report.claimed, report.skipped, report.sent), (1, 1, 0));
    let row = env.row(id).await;
    assert_eq!(row.state, "skipped");
    assert_eq!(row.skip_reason.as_deref(), Some("stop_list"));
    assert_eq!(
        env.sender.calls(),
        0,
        "a stopped number never reaches the sender"
    );

    let lines = lines_for_business(&env.db.app, business, env.clock.now(), None, 10)
        .await
        .expect("the lines");
    assert_eq!(lines.len(), 1);
    assert_eq!(
        lines[0].text,
        "WhatsApp notice not sent. This number is on the stop list."
    );
}

// ---- the ledger ----------------------------------------------------------------------------------

/// The same subject enqueued twice is one row, from one transaction or two; another subject, kind
/// or person is another row.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn enqueue_is_idempotent_on_person_kind_and_subject() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let a = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    let b = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    assert_eq!(a, b);
    let c = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-2")
        .await;
    let d = env
        .enqueue(NoticeKind::NewMessage, THABO, "preview-1")
        .await;
    let e = env
        .enqueue(NoticeKind::PreviewReady, "27825550143", "preview-1")
        .await;
    let all: HashSet<_> = [a, c, d, e].into_iter().collect();
    assert_eq!(all.len(), 4);
    assert_eq!(env.count("SELECT count(*) FROM ss_notices").await, 4);
}

/// A sign-in code is never queued, a wrong number of values is refused, and nothing is written.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn enqueue_refuses_what_cannot_be_sent() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let mut tx = env.db.app.begin().await.expect("begin");
    let code = NewNotice {
        kind: NoticeKind::SignInCode,
        vars: vec!["123456".into()],
        ..Env::new_notice(NoticeKind::PreviewReady, THABO, "code-1")
    };
    assert!(enqueue(&mut tx, &env.clock, code).await.is_err());
    let few = NewNotice {
        vars: vec!["Thabo".into()],
        ..Env::new_notice(NoticeKind::PreviewReady, THABO, "preview-1")
    };
    assert!(enqueue(&mut tx, &env.clock, few).await.is_err());
    tx.rollback().await.expect("rollback");
    assert_eq!(env.count("SELECT count(*) FROM ss_notices").await, 0);
}

/// The notice rides in the caller's transaction: a rollback leaves no notice.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn enqueue_belongs_to_the_callers_transaction() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let mut tx = env.db.app.begin().await.expect("begin");
    enqueue(
        &mut tx,
        &env.clock,
        Env::new_notice(NoticeKind::Receipt, THABO, "payment-1"),
    )
    .await
    .expect("enqueue");
    tx.rollback().await.expect("rollback");
    assert_eq!(env.count("SELECT count(*) FROM ss_notices").await, 0);
}

/// The link carries a token that is not stored: the row holds the sha256, no column holds the text.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_link_token_is_stored_only_as_a_hash() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let id = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    env.tick().await;
    let request = env.sender.last();

    assert_eq!(request.token.len(), 43);
    assert!(request
        .token
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));
    assert_eq!(
        request.link,
        format!("https://{PORTAL}/n/{}", request.token)
    );
    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT link_token_hash FROM ss_notices WHERE id = $1")
            .bind(id)
            .fetch_one(&env.db.owner)
            .await
            .expect("hash");
    assert_eq!(stored, open::token_hash(&request.token).to_vec());
    let everything: String = sqlx::query_scalar("SELECT row_to_json(n)::text FROM ss_notices n")
        .fetch_one(&env.db.owner)
        .await
        .expect("row");
    assert!(
        !everything.contains(&request.token),
        "no column holds the token text"
    );
}

/// The relay's role can update a notice but never delete or truncate the ledger.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_ledger_is_never_deleted_from() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    env.enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    assert!(sqlx::query("DELETE FROM ss_notices")
        .execute(&env.db.app)
        .await
        .is_err());
    assert!(sqlx::query("TRUNCATE ss_notices")
        .execute(&env.db.app)
        .await
        .is_err());
    assert_eq!(env.count("SELECT count(*) FROM ss_notices").await, 1);
}

/// Two due notices for one person in one tick: the first goes, the second waits two hours after
/// it (the person has not opened it), and goes when the time has passed.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_second_notice_waits_two_hours_after_an_unopened_one() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let first = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    let second = env
        .enqueue(NoticeKind::NewMessage, THABO, "message-1")
        .await;
    // The first one is due a minute earlier, so the order inside the tick is not left to the ids.
    sqlx::query(
        "UPDATE ss_notices SET send_after = send_after - interval '1 minute' WHERE id = $1",
    )
    .bind(first)
    .execute(&env.db.owner)
    .await
    .expect("make the first one due first");

    let report = env.tick().await;
    assert_eq!((report.sent, report.deferred), (1, 1));
    assert_eq!(env.row(first).await.state, "sent");
    let row = env.row(second).await;
    assert_eq!(row.state, "deferred");
    assert_eq!(row.send_after, at("2026-12-10T10:00:00Z"));
    assert_eq!(
        row.defer_reason.as_deref(),
        Some("waiting_for_earlier_notice")
    );

    env.clock.set("2026-12-10T09:59:00Z");
    assert_eq!(env.tick().await.claimed, 0);
    env.clock.set("2026-12-10T10:00:00Z");
    let report = env.tick().await;
    assert_eq!(report.sent, 1);
    assert_eq!(env.row(second).await.state, "sent");
}

/// The wait comes from the setting, read through the one registry.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_wait_follows_the_setting() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    settings::set_in_tx(
        &env.db.app,
        "notices.second_after_minutes",
        json!(30),
        Actor::admin(env.db.owner_admin),
    )
    .await
    .expect("set");
    let first = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    let second = env
        .enqueue(NoticeKind::NewMessage, THABO, "message-1")
        .await;
    sqlx::query(
        "UPDATE ss_notices SET send_after = send_after - interval '1 minute' WHERE id = $1",
    )
    .bind(first)
    .execute(&env.db.owner)
    .await
    .expect("make the first one due first");
    env.tick().await;
    assert_eq!(env.row(second).await.send_after, at("2026-12-10T08:30:00Z"));
}

/// A critical third notice in a Johannesburg day waits for tomorrow's 08:00 and says why; a
/// non-critical one is skipped for the cap.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_daily_cap_defers_critical_notices_and_skips_the_rest() {
    let env = Env::new("2026-12-10T06:00:00Z").await;
    // Two notices already sent today, both opened (so no wait), straight into the ledger.
    for n in 0..2 {
        sqlx::query(
            "INSERT INTO ss_notices (person_key, kind, vars, supersede_key, state, send_after, \
                                     sent_at, opened_at, indexed_at) \
             VALUES ($1, 'new_message', '[\"Lerato\", \"Kasi Coals\"]', $2, 'sent', $3, $3, $4, $3)",
        )
        .bind(THABO)
        .bind(format!("old-{n}"))
        .bind(at("2026-12-10T05:00:00Z") + chrono::Duration::minutes(n))
        .bind(at("2026-12-10T05:10:00Z"))
        .execute(&env.db.owner)
        .await
        .expect("history");
    }
    let critical = env.enqueue(NoticeKind::Receipt, THABO, "payment-1").await;
    let other = env
        .enqueue(NoticeKind::NewMessage, THABO, "message-9")
        .await;
    let report = env.tick().await;
    assert_eq!((report.deferred, report.skipped, report.sent), (1, 1, 0));
    let row = env.row(critical).await;
    assert_eq!(row.state, "deferred");
    assert_eq!(row.send_after, at("2026-12-11T06:00:00Z"));
    assert_eq!(row.defer_reason.as_deref(), Some("daily_cap"));
    let row = env.row(other).await;
    assert_eq!(row.state, "skipped");
    assert_eq!(row.skip_reason.as_deref(), Some("daily_cap"));
}

// ---- what the sender can answer ------------------------------------------------------------------

/// A sent notice is indexed in the Messages thread with its words, once; the row remembers it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_sent_notice_is_indexed_in_the_thread() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let business = Uuid::new_v4();
    let id = env
        .enqueue_new(NewNotice {
            business: Some(business),
            ..Env::new_notice(NoticeKind::PreviewReady, THABO, "preview-1")
        })
        .await;
    let report = env.tick().await;
    assert_eq!((report.sent, report.indexed), (1, 1));
    {
        let told = env.index.told.lock().unwrap();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].notice, id);
        assert_eq!(told[0].business_id, Some(business));
        assert_eq!(told[0].template, "ss_preview_ready");
        assert_eq!(
            told[0].body,
            "Hi Thabo. Your new website for Kasi Coals is ready, with your first week of posts. Have a look. Nothing to pay yet."
        );
        assert_eq!(told[0].sent_at, at("2026-12-10T08:00:00Z"));
    }
    let row = env.row(id).await;
    assert_eq!(row.indexed_at, Some(at("2026-12-10T08:00:00Z")));
    assert!(row
        .provider_ref
        .as_deref()
        .unwrap_or_default()
        .starts_with("wamid."));
    env.tick().await;
    assert_eq!(env.index.told.lock().unwrap().len(), 1, "told once");
}

/// If the thread cannot be told, the notice is still sent (and not sent again), and a later tick
/// tells the thread.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_index_failure_is_retried_without_sending_again() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let id = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    env.index.fail.store(true, Ordering::SeqCst);
    let report = env.tick().await;
    assert_eq!((report.sent, report.indexed), (1, 0));
    let row = env.row(id).await;
    assert_eq!((row.state.as_str(), row.indexed_at), ("sent", None));

    env.index.fail.store(false, Ordering::SeqCst);
    env.clock.set("2026-12-10T08:01:00Z");
    let report = env.tick().await;
    assert_eq!((report.sent, report.indexed), (0, 1));
    assert_eq!(
        env.sender.calls(),
        1,
        "the notice is not sent a second time"
    );
    let row = env.row(id).await;
    assert_eq!(row.indexed_at, Some(at("2026-12-10T08:01:00Z")));
    assert_eq!(
        row.sent_at,
        Some(at("2026-12-10T08:00:00Z")),
        "sent_at is not rewritten"
    );
}

/// A retry answer puts the row back with a later time and a fresh token; the old token opens
/// nothing.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_retry_answer_waits_and_mints_a_new_token() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let dir = portal_dir();
    let app = notice_app(&env, &dir);
    let id = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    env.sender
        .script
        .lock()
        .unwrap()
        .push_back(SendOutcome::Retry {
            after: Duration::from_secs(300),
            error: "rate limited".into(),
        });
    let report = env.tick().await;
    assert_eq!((report.retried, report.sent), (1, 0));
    let row = env.row(id).await;
    assert_eq!(row.state, "pending");
    assert_eq!(row.send_after, at("2026-12-10T08:05:00Z"));
    assert_eq!(row.last_error.as_deref(), Some("rate limited"));
    assert_eq!(row.attempts, 1);
    let old = env.sender.last().token;

    // The token of an attempt that did not go opens nothing.
    let (status, _) = call(
        &app,
        Method::POST,
        PORTAL,
        &format!("/api/ss/portal/notices/{old}/opened"),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    env.clock.set("2026-12-10T08:04:00Z");
    assert_eq!(env.tick().await.claimed, 0);
    env.clock.set("2026-12-10T08:05:00Z");
    let report = env.tick().await;
    assert_eq!(report.sent, 1);
    let second = env.sender.last();
    assert_eq!(second.attempt, 2);
    assert_ne!(second.token, old);
    let row = env.row(id).await;
    assert_eq!((row.state.as_str(), row.attempts), ("sent", 2));
    assert_eq!(row.last_error, None, "a sent notice carries no old error");
}

/// A sender that says skip, fail, or panics leaves a visible row and is never asked again.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn skip_fail_and_panic_answers_are_rows_not_retries() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let skipped = env
        .enqueue(NoticeKind::PreviewReady, "27825550101", "a")
        .await;
    let failed = env
        .enqueue(NoticeKind::PreviewReady, "27825550102", "b")
        .await;
    env.sender.script.lock().unwrap().extend([
        SendOutcome::Skip {
            reason: "undeliverable".into(),
        },
        SendOutcome::Fail {
            reason: "attempts_exhausted".into(),
            error: "HTTP 500".into(),
        },
    ]);
    // The two sends run side by side, so which one gets which answer is not fixed: check the set.
    let report = env.tick().await;
    assert_eq!((report.skipped, report.failed), (1, 1));
    let rows = [env.row(skipped).await, env.row(failed).await];
    let states: HashSet<_> = rows.iter().map(|r| r.state.clone()).collect();
    assert_eq!(
        states,
        HashSet::from(["skipped".to_owned(), "failed".to_owned()])
    );
    let reasons: HashSet<_> = rows.iter().filter_map(|r| r.skip_reason.clone()).collect();
    assert_eq!(
        reasons,
        HashSet::from(["undeliverable".to_owned(), "attempts_exhausted".to_owned()])
    );

    let panicked = env
        .enqueue(NoticeKind::PreviewReady, "27825550103", "c")
        .await;
    env.sender.panic_next.store(true, Ordering::SeqCst);
    let before = env.sender.calls();
    let report = env.tick().await;
    assert_eq!(report.failed, 1);
    let row = env.row(panicked).await;
    assert_eq!(row.state, "failed");
    assert_eq!(row.skip_reason.as_deref(), Some("sender_panicked"));

    env.clock.set("2026-12-10T12:00:00Z");
    env.tick().await;
    assert_eq!(
        env.sender.calls(),
        before + 1,
        "none of the three is sent again"
    );
}

// ---- failure paths -------------------------------------------------------------------------------

/// If the facts cannot be read, nothing is sent, the claimed rows go back as if never claimed, and
/// the next tick (with the facts back) sends them.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failed_tick_before_sending_releases_the_rows() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let id = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    env.facts.fail.store(true, Ordering::SeqCst);
    let result = env.scheduler.tick().await;
    assert!(result.is_err(), "{result:?}");
    assert_eq!(env.sender.calls(), 0);
    let row = env.row(id).await;
    assert_eq!((row.state.as_str(), row.attempts), ("pending", 0));

    env.facts.fail.store(false, Ordering::SeqCst);
    let report = env.tick().await;
    assert_eq!(report.sent, 1);
    assert_eq!(env.row(id).await.attempts, 1);
}

/// A row a dead tick left `sending` is marked failed (interrupted) after ten minutes and never sent
/// again; a younger one is left alone.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_row_left_sending_is_marked_interrupted_not_resent() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let old = env
        .enqueue(NoticeKind::PreviewReady, "27825550101", "a")
        .await;
    let young = env
        .enqueue(NoticeKind::PreviewReady, "27825550102", "b")
        .await;
    for (id, age) in [(old, "11 minutes"), (young, "1 minute")] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE ss_notices SET state = 'sending', attempts = 1, claimed_at = now() - interval '{age}', \
                    link_token_hash = sha256(convert_to($2, 'UTF8')) WHERE id = $1"
        )))
        .bind(id)
        .bind(id.to_string())
        .execute(&env.db.owner)
        .await
        .expect("leave it sending");
    }
    env.tick().await;
    let row = env.row(old).await;
    assert_eq!(row.state, "failed");
    assert_eq!(row.skip_reason.as_deref(), Some("interrupted"));
    assert_eq!(env.row(young).await.state, "sending");
    assert_eq!(
        env.sender.calls(),
        0,
        "an interrupted notice is not sent again"
    );

    let lines = {
        let business = Uuid::new_v4();
        sqlx::query("UPDATE ss_notices SET business_id = $1 WHERE id = $2")
            .bind(business)
            .bind(old)
            .execute(&env.db.owner)
            .await
            .unwrap();
        lines_for_business(&env.db.app, business, env.clock.now(), None, 5)
            .await
            .unwrap()
    };
    assert_eq!(
        lines[0].text,
        "WhatsApp notice not sent. Signal Story stopped while it was being sent."
    );
}

/// The open mark only counts for a notice that is being sent or was sent.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn mark_opened_answers_first_already_and_unknown() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    env.enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    env.tick().await;
    let token = env.sender.last().token;
    let clock: &dyn Clock = &env.clock;
    assert_eq!(
        open::mark_opened(&env.db.app, clock, &token).await.unwrap(),
        Opened::First
    );
    assert_eq!(
        open::mark_opened(&env.db.app, clock, &token).await.unwrap(),
        Opened::Already
    );
    assert_eq!(
        open::mark_opened(&env.db.app, clock, &"y".repeat(43))
            .await
            .unwrap(),
        Opened::Unknown
    );
}

/// Two calls that both read "not opened" before either writes: the second changes nothing. The
/// guard is in the UPDATE itself, so the first open time is never overwritten.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_racing_second_open_leaves_the_first_time() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let id = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    env.tick().await;
    let first = at("2026-12-10T08:04:00Z");
    assert!(open::stamp_opened(&env.db.app, id, first).await.unwrap());
    assert!(
        !open::stamp_opened(&env.db.app, id, at("2026-12-10T09:00:00Z"))
            .await
            .unwrap()
    );
    assert_eq!(env.row(id).await.opened_at, Some(first));
}

/// A business's lines are a keyset page: newest first, and the next page starts after the last row.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn business_lines_page_by_keyset() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let business = Uuid::new_v4();
    for n in 0..5 {
        env.clock.set(&format!("2026-12-10T08:0{n}:00Z"));
        sqlx::query(
            "INSERT INTO ss_notices (person_key, business_id, kind, vars, supersede_key, send_after, created_at) \
             VALUES ($1, $2, 'preview_ready', '[\"a\", \"b\"]', $3, $4, $4)",
        )
        .bind(THABO)
        .bind(business)
        .bind(format!("k{n}"))
        .bind(env.clock.now())
        .execute(&env.db.owner)
        .await
        .unwrap();
    }
    let now = env.clock.now();
    let first = lines_for_business(&env.db.app, business, now, None, 2)
        .await
        .unwrap();
    assert_eq!(first.len(), 2);
    let cursor: (DateTime<Utc>, Uuid) =
        sqlx::query_as("SELECT created_at, id FROM ss_notices WHERE id = $1")
            .bind(first[1].notice)
            .fetch_one(&env.db.owner)
            .await
            .unwrap();
    let rest = lines_for_business(&env.db.app, business, now, Some(cursor), 10)
        .await
        .unwrap();
    assert_eq!(rest.len(), 3);
    let all: HashSet<_> = first.iter().chain(&rest).map(|l| l.notice).collect();
    assert_eq!(all.len(), 5, "no row repeated or skipped across pages");
}

// ---- speed at 10 times launch size ---------------------------------------------------------------

/// The plans of the four lookups at 50,500 rows use their indexes, and none scans the table.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn explain_every_lookup_uses_its_index_at_ten_times_launch() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    seed_at_ten_times_launch(&env, at("2026-12-10T08:00:00Z")).await;
    let now = at("2026-12-10T08:00:00Z");
    let business = "00000000-0000-4000-8000-000000000007";
    let probes: Vec<(&str, String, &str)> = vec![
        (
            "claim (the due rows)",
            format!(
                "EXPLAIN (ANALYZE, BUFFERS) SELECT id FROM ss_notices \
                 WHERE state IN ('pending', 'deferred') AND send_after <= '{}' \
                 ORDER BY send_after, id LIMIT 1000 FOR UPDATE SKIP LOCKED",
                now.to_rfc3339()
            ),
            "ss_notices_due_idx",
        ),
        (
            "history (500 people)",
            format!(
                "EXPLAIN (ANALYZE, BUFFERS) SELECT person_key, kind, sent_at, opened_at FROM ss_notices \
                 WHERE person_key = ANY(ARRAY(SELECT '27' || lpad(g::text, 9, '0') FROM generate_series(0, 499) g)) \
                   AND state = 'sent' AND sent_at >= '{}'",
                (now - chrono::Duration::days(2)).to_rfc3339()
            ),
            "ss_notices_person_sent_idx",
        ),
        (
            "open (token lookup)",
            "EXPLAIN (ANALYZE, BUFFERS) SELECT id, business_id, opened_at IS NOT NULL FROM ss_notices \
             WHERE link_token_hash = sha256(convert_to('seed-token-77', 'UTF8')) AND state IN ('sending', 'sent')"
                .to_owned(),
            "ss_notices_token_idx",
        ),
        (
            "a business's lines",
            format!(
                "EXPLAIN (ANALYZE, BUFFERS) SELECT id FROM ss_notices WHERE business_id = '{business}' \
                 ORDER BY created_at DESC, id DESC LIMIT 50"
            ),
            "ss_notices_business_idx",
        ),
        (
            "unindexed sent",
            "EXPLAIN (ANALYZE, BUFFERS) SELECT id FROM ss_notices WHERE state = 'sent' AND indexed_at IS NULL \
             ORDER BY sent_at, id LIMIT 200"
                .to_owned(),
            "ss_notices_unindexed_idx",
        ),
    ];
    for (name, sql, index) in probes {
        let plan: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_all(&env.db.owner)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let plan = plan.join("\n");
        eprintln!("--- {name}\n{plan}");
        assert!(plan.contains(index), "{name} must use {index}:\n{plan}");
        assert!(
            !plan.contains("Seq Scan on ss_notices"),
            "{name} must not scan the table:\n{plan}"
        );
    }
}
