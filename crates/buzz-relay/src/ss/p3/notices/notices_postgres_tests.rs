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
    fn advance_seconds(&self, seconds: i64) {
        let mut now = self.0.lock().unwrap();
        *now += chrono::Duration::seconds(seconds);
    }
    fn advance_minutes(&self, minutes: i64) {
        let mut now = self.0.lock().unwrap();
        *now += chrono::Duration::minutes(minutes);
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
    /// Never answers (a hung adapter).
    hang: AtomicBool,
    /// People the answer leaves out (a notice the source has nothing usable for).
    omitted: Mutex<HashSet<String>>,
    batches: Mutex<Vec<usize>>,
}

#[async_trait]
impl NoticeFacts for FakeFacts {
    async fn facts(&self, probes: &[FactsProbe]) -> Result<HashMap<NoticeId, Facts>, PortError> {
        self.batches.lock().unwrap().push(probes.len());
        if self.hang.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        if self.fail.load(Ordering::SeqCst) {
            return Err("the facts source is down".into());
        }
        let stopped = self.stopped.lock().unwrap();
        let seen = self.seen.lock().unwrap();
        let without = self.without_consent.lock().unwrap();
        let omitted = self.omitted.lock().unwrap();
        Ok(probes
            .iter()
            .filter(|p| !omitted.contains(&p.person_key))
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
    /// Never answers (a hung adapter).
    hang: AtomicBool,
    /// People whose notices always fail to index.
    fail_people: Mutex<HashSet<String>>,
    /// People whose notices never get an answer.
    hang_people: Mutex<HashSet<String>>,
    /// Every notice it was asked about, in order, answered or not.
    asked: Mutex<Vec<NoticeId>>,
}

#[async_trait]
impl NoticeIndex for FakeIndex {
    async fn index_notice(&self, notice: &IndexedNotice) -> Result<(), PortError> {
        self.asked.lock().unwrap().push(notice.notice);
        if self.hang.load(Ordering::SeqCst)
            || self
                .hang_people
                .lock()
                .unwrap()
                .contains(&notice.person_key)
        {
            std::future::pending::<()>().await;
        }
        if self.fail.load(Ordering::SeqCst)
            || self
                .fail_people
                .lock()
                .unwrap()
                .contains(&notice.person_key)
        {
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
            NoticeKind::EntrepreneurMessage => vec!["Thabo".into(), "Kasi Coals".into()],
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
    // Wall clock over the whole tick with fakes: a loose smoke bound only. The database work is
    // held to 50 ms by `database_work_of_a_500_due_tick_is_under_50_ms`.
    let time_bar = crate::ss::perf_bar::time_bar_ms(1000.0);
    assert!(
        elapsed.as_secs_f64() * 1000.0 < time_bar,
        "a tick over 500 due notices took {elapsed:?} (bar {time_bar} ms)"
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
    let time_bar = crate::ss::perf_bar::time_bar_ms(50.0);
    assert!(
        idle_elapsed.as_secs_f64() * 1000.0 < time_bar,
        "an idle tick over 50,500 rows took {idle_elapsed:?} (bar {time_bar} ms)"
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
    assert_eq!(facts_misses(&env, id).await, 1, "the release counts a miss");
    assert_eq!(
        row.send_after,
        at("2026-12-10T08:01:00Z"),
        "and waits a minute"
    );

    env.facts.fail.store(false, Ordering::SeqCst);
    env.clock.advance_minutes(2);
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
            "claim (the due rows the facts source never missed)",
            format!(
                "EXPLAIN (ANALYZE, BUFFERS) SELECT id FROM ss_notices \
                 WHERE state IN ('pending', 'deferred') AND facts_misses = 0 \
                   AND send_after <= '{}' \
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
             AND index_attempts < 10 AND (next_index_at IS NULL OR next_index_at <= now()) \
             ORDER BY index_attempts, sent_at, id LIMIT 200"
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

// ---- fix round 1 ---------------------------------------------------------------------------------

/// A scheduler over the same deps with short time limits, for the hung adapter tests.
fn quick(env: &Env) -> Scheduler {
    Scheduler::new(env.db.app.clone(), Arc::clone(&env.deps)).with_timeouts(scheduler::Timeouts {
        send: Duration::from_millis(300),
        facts: Duration::from_millis(300),
        index: Duration::from_millis(300),
    })
}

async fn index_attempts(env: &Env, id: NoticeId) -> i32 {
    sqlx::query_scalar("SELECT index_attempts FROM ss_notices WHERE id = $1")
        .bind(id)
        .fetch_one(&env.db.owner)
        .await
        .expect("index_attempts")
}

/// Waiting for quiet hours does not use up an attempt: after many holds the first real send is
/// attempt 1, and a skip by the rules leaves the count at 0 as well.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_held_back_notice_keeps_its_attempts_for_real_sends() {
    // 17:30 UTC is 19:30 in Johannesburg: quiet hours.
    let env = Env::new("2026-12-10T17:30:00Z").await;
    let id = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    for round in 1..=7 {
        sqlx::query("UPDATE ss_notices SET send_after = $2 WHERE id = $1")
            .bind(id)
            .bind(at("2026-12-10T17:00:00Z"))
            .execute(&env.db.owner)
            .await
            .expect("make it due again");
        let report = env.tick().await;
        assert_eq!((report.deferred, report.sent), (1, 0), "round {round}");
        let row = env.row(id).await;
        assert_eq!(
            (row.state.as_str(), row.attempts),
            ("deferred", 0),
            "round {round}: a hold is not an attempt"
        );
    }
    assert_eq!(env.sender.calls(), 0);

    env.clock.set("2026-12-11T06:00:00Z");
    let report = env.tick().await;
    assert_eq!(report.sent, 1, "{report:?}");
    assert_eq!(
        env.sender.last().attempt,
        1,
        "the first real send is attempt 1"
    );
    assert_eq!(env.row(id).await.attempts, 1);

    // A notice the rules skip never reached the sender: no attempt either.
    let other = env
        .enqueue(NoticeKind::PreviewReady, "27825550111", "preview-2")
        .await;
    env.facts
        .stopped
        .lock()
        .unwrap()
        .insert("27825550111".to_owned());
    env.clock.set("2026-12-11T07:00:00Z");
    env.tick().await;
    let row = env.row(other).await;
    assert_eq!((row.state.as_str(), row.attempts), ("skipped", 0));
}

/// A facts source that never answers cannot hold the tick: it fails within the facts timeout, the
/// claimed rows go back uncounted, and the next tick (with the facts back) sends them.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_hung_facts_source_releases_the_rows_and_the_lock() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let id = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    env.facts.hang.store(true, Ordering::SeqCst);
    let scheduler = quick(&env);
    let started = Instant::now();
    let result = tokio::time::timeout(Duration::from_secs(10), scheduler.tick())
        .await
        .expect("the tick must not hang");
    let waited = started.elapsed();
    assert!(result.is_err(), "{result:?}");
    assert!(
        waited < Duration::from_secs(5),
        "the tick waited {waited:?}"
    );
    assert_eq!(env.sender.calls(), 0);
    let row = env.row(id).await;
    assert_eq!((row.state.as_str(), row.attempts), ("pending", 0));

    env.facts.hang.store(false, Ordering::SeqCst);
    env.clock.advance_minutes(2);
    let report = tokio::time::timeout(Duration::from_secs(10), scheduler.tick())
        .await
        .expect("the tick must not hang")
        .expect("the lock was released");
    assert_eq!(report.sent, 1);
}

/// An index that never answers cannot hold the tick either, on a fresh send or on a reindex. The
/// notice stays sent and unindexed, each miss is counted, and after five it is left alone.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_hung_index_cannot_hold_the_tick() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let id = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    env.index.hang.store(true, Ordering::SeqCst);
    let scheduler = quick(&env);

    let started = Instant::now();
    let report = tokio::time::timeout(Duration::from_secs(10), scheduler.tick())
        .await
        .expect("the tick must not hang")
        .expect("the tick runs");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!((report.sent, report.indexed), (1, 0));
    let row = env.row(id).await;
    assert_eq!((row.state.as_str(), row.indexed_at), ("sent", None));
    assert_eq!(index_attempts(&env, id).await, 1);

    // The next try waits a minute: half a minute later the index is not asked again.
    let asked = env.index.asked.lock().unwrap().len();
    env.clock.advance_seconds(30);
    tokio::time::timeout(Duration::from_secs(10), scheduler.tick())
        .await
        .expect("the tick must not hang")
        .expect("tick");
    assert_eq!(env.index.asked.lock().unwrap().len(), asked, "backed off");
    assert_eq!(index_attempts(&env, id).await, 1);

    for expected in 2..=scheduler::MAX_INDEX_ATTEMPTS {
        // A day is longer than any backoff, so each round is due.
        env.clock.advance_minutes(24 * 60);
        let started = Instant::now();
        tokio::time::timeout(Duration::from_secs(10), scheduler.tick())
            .await
            .expect("the tick must not hang")
            .expect("the reindex tick runs");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(index_attempts(&env, id).await, expected);
        // The next try waits twice as long as the last.
        let next: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT next_index_at FROM ss_notices WHERE id = $1")
                .bind(id)
                .fetch_one(&env.db.owner)
                .await
                .expect("next_index_at");
        assert_eq!(
            next,
            Some(
                env.clock.now()
                    + chrono::Duration::minutes(scheduler::index_backoff_minutes(expected - 1))
            ),
            "after miss {expected}"
        );
    }

    // Left alone after MAX_INDEX_ATTEMPTS misses, even with the index back: the index was asked
    // exactly that many times in all.
    env.index.hang.store(false, Ordering::SeqCst);
    env.clock.advance_minutes(24 * 60);
    let asked = env.index.asked.lock().unwrap().len();
    assert_eq!(asked, scheduler::MAX_INDEX_ATTEMPTS as usize);
    let report = tokio::time::timeout(Duration::from_secs(10), scheduler.tick())
        .await
        .expect("the tick must not hang")
        .expect("tick");
    assert_eq!(report.indexed, 0);
    assert_eq!(
        env.index.asked.lock().unwrap().len(),
        asked,
        "not asked again"
    );
    assert_eq!(env.sender.calls(), 1, "never sent twice");
}

/// A sender that does not answer fails its notice (it may have gone), and the notices behind it
/// go back uncounted instead of each waiting out its own timeout.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_silent_sender_holds_the_rest_back_uncounted() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    for n in 0..20 {
        env.enqueue(
            NoticeKind::PreviewReady,
            &format!("2782555{n:04}"),
            "preview",
        )
        .await;
    }
    *env.sender.delay.lock().unwrap() = Duration::from_secs(30);
    let scheduler = quick(&env);
    let started = Instant::now();
    tokio::time::timeout(Duration::from_secs(10), scheduler.tick())
        .await
        .expect("the tick must not hang")
        .expect("tick");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "one chunk of eight waited out the timeout, not twenty sends: {:?}",
        started.elapsed()
    );
    assert_eq!(
        env.sender.calls(),
        8,
        "only the first chunk was handed over"
    );
    let failed = env
        .count("SELECT count(*) FROM ss_notices WHERE state = 'failed'")
        .await;
    let pending = env
        .count("SELECT count(*) FROM ss_notices WHERE state = 'pending' AND attempts = 0")
        .await;
    assert_eq!((failed, pending), (8, 12));
}

/// A sender that keeps saying retry gets five attempts, then the row fails visibly.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn retry_answers_stop_at_the_attempt_limit() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let id = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    for _ in 0..10 {
        env.sender
            .script
            .lock()
            .unwrap()
            .push_back(SendOutcome::Retry {
                after: Duration::from_secs(60),
                error: "rate limited".into(),
            });
    }
    for round in 1..=scheduler::MAX_SEND_ATTEMPTS {
        let report = env.tick().await;
        assert_eq!(report.claimed, 1, "round {round}");
        env.clock.advance_minutes(2);
    }
    assert_eq!(env.sender.calls(), scheduler::MAX_SEND_ATTEMPTS as usize);
    let row = env.row(id).await;
    assert_eq!(
        (row.state.as_str(), row.skip_reason.as_deref()),
        ("failed", Some("attempts_exhausted"))
    );
    assert_eq!(env.tick().await.claimed, 0);
}

/// 200 old notices the thread never accepts must not keep newer unindexed ones waiting: the newer
/// one is told on the second tick.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn failing_reindex_rows_do_not_starve_newer_ones() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    env.index
        .fail_people
        .lock()
        .unwrap()
        .insert("27825559999".to_owned());
    sqlx::query(
        "INSERT INTO ss_notices \
             (person_key, kind, vars, supersede_key, state, send_after, sent_at, \
              link_token_hash, created_at) \
         SELECT '27825559999', 'preview_ready', '[\"Thabo\", \"Kasi Coals\"]'::jsonb, \
                'old-' || g, 'sent', $1::timestamptz - interval '2 days', \
                $1::timestamptz - interval '2 days' + g * interval '1 second', \
                sha256(convert_to('old-' || g, 'UTF8')), $1::timestamptz - interval '2 days' \
         FROM generate_series(1, 200) g",
    )
    .bind(env.clock.now())
    .execute(&env.db.owner)
    .await
    .expect("old unindexed rows");
    let newer: NoticeId = sqlx::query_scalar(
        "INSERT INTO ss_notices \
             (person_key, kind, vars, supersede_key, state, send_after, sent_at, \
              link_token_hash, created_at) \
         VALUES ('27825550123', 'preview_ready', '[\"Thabo\", \"Kasi Coals\"]'::jsonb, 'newer', \
                 'sent', $1, $1, sha256(convert_to('newer', 'UTF8')), $1) RETURNING id",
    )
    .bind(env.clock.now() - chrono::Duration::hours(1))
    .fetch_one(&env.db.owner)
    .await
    .expect("newer unindexed row");

    env.tick().await;
    assert_eq!(
        env.row(newer).await.indexed_at,
        None,
        "the first 200 filled the tick"
    );
    env.clock.advance_minutes(1);
    env.tick().await;
    assert!(
        env.row(newer).await.indexed_at.is_some(),
        "the newer row was reached on the second tick"
    );
}

/// `SendRequest` prints with no token and no link.
#[test]
fn the_send_request_debug_hides_the_token() {
    let request = SendRequest {
        notice: Uuid::nil(),
        person_key: THABO.to_owned(),
        business_id: None,
        kind: NoticeKind::PreviewReady,
        template: "ss_preview_ready",
        vars: vec!["Thabo".into()],
        token: "SECRET-TOKEN-VALUE".into(),
        link: "https://my.example/n/SECRET-TOKEN-VALUE".into(),
        attempt: 1,
    };
    let printed = format!("{request:?} {request:#?}");
    assert!(!printed.contains("SECRET-TOKEN-VALUE"), "{printed}");
    assert!(printed.contains("[redacted]"));
    assert!(printed.contains(THABO), "the rest still prints");
}

/// The relay's own mount of the notice routes stamps `opened_at` from the installed clock, the one
/// that stamped `sent_at`, not from the real time. (`install` is process wide: nextest runs each
/// test in its own process.)
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_mounted_open_routes_read_the_installed_clock() {
    let env = Env::new("2031-03-04T10:00:00Z").await;
    assert!(
        super::install(Arc::clone(&env.deps)).is_ok(),
        "nothing installed yet"
    );
    let dir = portal_dir();
    let portal_dir = dir.path().to_path_buf();
    // The relay's own `p3::routes`, over an app state whose configuration turns the portal on.
    let state = crate::state::tests::test_state_with_database_pool_and_config(
        env.db.app.clone(),
        |config| {
            config.ss = crate::config::SsConfig::from_lookup(|key| match key {
                "SS_PORTAL_HOST" => Some(PORTAL.to_owned()),
                "SS_PREVIEW_HOST" => Some(PREVIEW.to_owned()),
                "SS_PORTAL_DIR" => Some(portal_dir.display().to_string()),
                _ => None,
            })
            .expect("a valid portal configuration");
        },
    )
    .await;
    let auth = crate::ss::session::SsAuth::from_state(&state);
    let app = crate::ss::p3::routes(&state, auth);
    // With no portal configured, the routes do not exist.
    let none = crate::config::SsConfig::from_lookup(|_| None).expect("no portal");
    assert!(super::open_routes(&none, env.db.app.clone()).is_none());

    let id = env
        .enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    env.tick().await;
    let token = env.sender.last().token;
    env.clock.set("2031-03-04T10:07:00Z");
    let (status, _) = call(
        &app,
        Method::POST,
        PORTAL,
        &format!("/api/ss/portal/notices/{token}/opened"),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let row = env.row(id).await;
    assert_eq!(row.sent_at, Some(at("2031-03-04T10:00:00Z")));
    assert_eq!(
        row.opened_at,
        Some(at("2031-03-04T10:07:00Z")),
        "opened_at comes from the installed clock"
    );
}

type ExplainQuery<'q> =
    sqlx::query::QueryScalar<'q, sqlx::Postgres, serde_json::Value, sqlx::postgres::PgArguments>;

/// Server side time of one statement: planning plus execution from `EXPLAIN (ANALYZE)`, run in a
/// transaction that is rolled back, so the table is left as it was. The best of three runs: the
/// first one reads a cold cache (a live table is warm) and a loaded machine adds scheduling noise
/// to any one run, but no run can be faster than the work itself.
async fn explain_ms(
    env: &Env,
    sql: &'static str,
    bind: impl for<'q> Fn(ExplainQuery<'q>) -> ExplainQuery<'q>,
) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..3 {
        let mut tx = env.db.owner.begin().await.expect("begin");
        let explain = format!("EXPLAIN (ANALYZE, FORMAT JSON) {sql}");
        let plan: serde_json::Value = bind(sqlx::query_scalar(sqlx::AssertSqlSafe(explain)))
            .fetch_one(&mut *tx)
            .await
            .expect("explain");
        tx.rollback().await.expect("rollback");
        let top = &plan[0];
        let ms = top["Planning Time"].as_f64().expect("planning time")
            + top["Execution Time"].as_f64().expect("execution time");
        best = best.min(ms);
    }
    best
}

/// R137: the database work of one tick with 500 due notices at 50,000 notices of history, measured
/// on the server (planning plus execution of the three statements, from EXPLAIN ANALYZE), is under
/// 50 ms. The whole tick with fakes is held only to a loose wall clock bound in
/// `batch_query_count`, because the fakes, the test runner and a busy machine are not the system
/// under test.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn database_work_of_a_500_due_tick_is_under_50_ms() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let now = at("2026-12-10T08:00:00Z");
    seed_at_ten_times_launch(&env, now).await;

    // Statement 1, the claim (including the 200 row reindex branch, which finds nothing here).
    let claim_ms = explain_ms(&env, scheduler::CLAIM_SQL, |q| {
        q.bind(now)
            .bind(scheduler::MAX_PER_TICK)
            .bind(scheduler::STALE_CLAIM_MINUTES)
            .bind(scheduler::MAX_REINDEX_PER_TICK)
    })
    .await;

    // The real claim, so statements 2 and 3 run over the rows a tick would hold.
    let claimed = scheduler::claim(&env.db.app, now, scheduler::MAX_PER_TICK)
        .await
        .expect("claim");
    assert_eq!(claimed.len(), 500);
    let people: Vec<String> = claimed
        .iter()
        .map(|c| c.person_key.clone())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let ids: Vec<Uuid> = claimed.iter().map(|c| c.id).collect();

    // Statement 2, the history of those people over the last two days.
    let since = now - chrono::Duration::days(scheduler::HISTORY_DAYS);
    let history_ms = explain_ms(&env, scheduler::HISTORY_SQL, |q| {
        q.bind(people.clone()).bind(since)
    })
    .await;

    // Statement 3, 500 outcomes at once: every notice sent.
    let n = ids.len();
    let write_ms = explain_ms(&env, scheduler::WRITE_SQL, |q| {
        q.bind(ids.clone())
            .bind(vec!["sent"; n])
            .bind(vec![None::<DateTime<Utc>>; n])
            .bind(vec![Some(now); n])
            .bind(vec![None::<String>; n])
            .bind(vec![None::<String>; n])
            .bind(vec![None::<String>; n])
            .bind(vec![Some("wamid.x".to_owned()); n])
            .bind(vec![Some(now); n])
            .bind(vec![false; n])
            .bind(vec![false; n])
            .bind(now)
            .bind(vec![false; n])
    })
    .await;

    let total = claim_ms + history_ms + write_ms;
    eprintln!(
        "database_work_of_a_500_due_tick: claim {claim_ms:.2} ms, history {history_ms:.2} ms, \
         outcomes {write_ms:.2} ms, total {total:.2} ms (50,500 rows, 500 due, {} people)",
        people.len()
    );
    let bar = crate::ss::perf_bar::time_bar_ms(50.0);
    eprintln!("database_work_of_a_500_due_tick: effective bar {bar:.0} ms");
    assert!(
        total < bar,
        "database work of a 500 due tick took {total:.2} ms, bar {bar:.0} ms (claim {claim_ms:.2}, history {history_ms:.2}, outcomes {write_ms:.2})"
    );
}

/// 40 sent notices for the reindex, `send_after` ascending so they are walked in this order. Row
/// `n` belongs to person `2782555{n:04}`.
async fn seed_unindexed(env: &Env, count: i32) {
    sqlx::query(
        "INSERT INTO ss_notices \
             (person_key, kind, vars, supersede_key, state, send_after, sent_at, \
              link_token_hash, created_at) \
         SELECT '2782555' || lpad(g::text, 4, '0'), 'preview_ready', \
                '[\"Thabo\", \"Kasi Coals\"]'::jsonb, 'seed-' || g, 'sent', \
                $1::timestamptz - interval '1 day' + g * interval '1 second', \
                $1::timestamptz - interval '1 day' + g * interval '1 second', \
                sha256(convert_to('seed-' || g, 'UTF8')), $1::timestamptz - interval '1 day' \
         FROM generate_series(0, $2 - 1) g",
    )
    .bind(env.clock.now())
    .bind(count)
    .execute(&env.db.owner)
    .await
    .expect("unindexed rows");
}

/// An index that answers no call stops the reindex after the first chunk of eight, not after
/// forty calls each waiting out the timeout.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_silent_index_ends_the_reindex_after_one_chunk() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    seed_unindexed(&env, 40).await;
    env.index.hang.store(true, Ordering::SeqCst);
    let scheduler = quick(&env);
    let started = Instant::now();
    tokio::time::timeout(Duration::from_secs(20), scheduler.tick())
        .await
        .expect("the tick must not hang")
        .expect("tick");
    let time_bar = crate::ss::perf_bar::time_bar_ms(1200.0);
    assert!(
        started.elapsed().as_secs_f64() * 1000.0 < time_bar,
        "the tick took {:?} (bar {time_bar} ms)",
        started.elapsed()
    );
    assert_eq!(
        env.index.asked.lock().unwrap().len(),
        8,
        "one chunk was tried, then the reindex stopped"
    );
}

/// An index that is slow for one notice in every chunk still cannot hold the tick for more than
/// three times the index timeout in all.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_slow_index_is_cut_off_by_the_reindex_budget() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    seed_unindexed(&env, 40).await;
    {
        let mut slow = env.index.hang_people.lock().unwrap();
        for n in (0..40).step_by(8) {
            slow.insert(format!("2782555{n:04}"));
        }
    }
    let scheduler = quick(&env);
    tokio::time::timeout(Duration::from_secs(20), scheduler.tick())
        .await
        .expect("the tick must not hang")
        .expect("tick");
    let asked = env.index.asked.lock().unwrap().len();
    assert!(
        (8..=32).contains(&asked),
        "the budget (three times the timeout) stopped the walk before all 40: asked {asked}"
    );
}

// ---- fix round 2 ---------------------------------------------------------------------------------

async fn facts_misses(env: &Env, id: NoticeId) -> i32 {
    sqlx::query_scalar("SELECT facts_misses FROM ss_notices WHERE id = $1")
        .bind(id)
        .fetch_one(&env.db.owner)
        .await
        .expect("facts_misses")
}

/// Alerts of the facts kind: `(open, all)`.
async fn facts_alerts(env: &Env) -> (i64, i64) {
    let open = env
        .count(
            "SELECT count(*) FROM ss_alerts WHERE kind = 'notices_facts_unavailable' \
             AND cleared_at IS NULL",
        )
        .await;
    let all = env
        .count("SELECT count(*) FROM ss_alerts WHERE kind = 'notices_facts_unavailable'")
        .await;
    (open, all)
}

/// Ten due notices, the facts source has nothing usable for one: the other nine go this tick and
/// only the one is held back, counting a miss.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn one_poison_notice_does_not_block_the_rest_of_the_batch() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let mut ids = Vec::new();
    for n in 0..10 {
        ids.push(
            env.enqueue(
                NoticeKind::PreviewReady,
                &format!("2782555{n:04}"),
                "preview",
            )
            .await,
        );
    }
    let poison = ids[3];
    env.facts
        .omitted
        .lock()
        .unwrap()
        .insert("27825550003".to_owned());

    let report = env.tick().await;
    assert_eq!(report.sent, 9, "{report:?}");
    assert_eq!(report.facts_missed, 1);
    assert_eq!(env.sender.calls(), 9);
    let row = env.row(poison).await;
    assert_eq!((row.state.as_str(), row.attempts), ("pending", 0));
    assert_eq!(row.send_after, at("2026-12-10T08:01:00Z"));
    assert_eq!(facts_misses(&env, poison).await, 1);
    for (n, id) in ids.iter().enumerate() {
        if n != 3 {
            assert_eq!(env.row(*id).await.state, "sent", "notice {n}");
        }
    }
    // The source answered, so this was not a failed tick: no alert.
    assert_eq!(facts_alerts(&env).await, (0, 0));
}

/// A notice the facts source never has anything for fails visibly at the cap, after each miss
/// waited a little longer than the last, and does not hold the notices around it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_notice_the_facts_source_never_answers_for_fails_visibly_at_the_cap() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let poison = env
        .enqueue(NoticeKind::PreviewReady, "27825550003", "preview")
        .await;
    let good = env
        .enqueue(NoticeKind::PreviewReady, "27825550004", "preview")
        .await;
    env.facts
        .omitted
        .lock()
        .unwrap()
        .insert("27825550003".to_owned());

    for round in 1..=scheduler::MAX_FACTS_MISSES {
        let report = env.tick().await;
        let row = env.row(poison).await;
        if round < scheduler::MAX_FACTS_MISSES {
            assert_eq!(row.state, "pending", "round {round}");
            // Twice as long each time, up to 30 minutes: 1, 2, 4, 8, 16, 30, 30 ...
            let wait = (1_i64 << (round - 1)).min(30);
            assert_eq!(wait, i64::from(scheduler::facts_backoff_minutes(round)));
            assert_eq!(
                row.send_after,
                env.clock.now() + chrono::Duration::minutes(wait),
                "round {round}"
            );
        } else {
            assert_eq!(report.failed, 1, "{report:?}");
        }
        // Past the longest wait, so the next round finds the notice due.
        env.clock.advance_minutes(31);
    }
    let row = env.row(poison).await;
    assert_eq!(
        (row.state.as_str(), row.skip_reason.as_deref(), row.attempts),
        ("failed", Some("facts_unavailable"), 0)
    );
    assert_eq!(
        facts_misses(&env, poison).await,
        scheduler::MAX_FACTS_MISSES
    );
    assert_eq!(
        env.row(good).await.state,
        "sent",
        "the notice beside it went on the first tick"
    );
    assert_eq!(env.sender.calls(), 1);
    // The Messages line says so.
    let text = super::line_text(
        &super::LineFacts {
            notice: poison,
            state: row.state,
            sent_at: row.sent_at,
            send_after: row.send_after,
            opened_at: row.opened_at,
            skip_reason: row.skip_reason,
            defer_reason: row.defer_reason,
        },
        env.clock.now(),
    );
    assert!(text.starts_with("WhatsApp notice not sent."), "{text}");
    assert!(text.contains("could not check"), "{text}");
}

/// A facts source that always fails: each tick releases the batch with a miss, the notices reach
/// facts_unavailable at the cap, and one alert opens on the third failed tick and stays one. A
/// source that comes back clears it on the next good tick.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failing_facts_source_fails_notices_at_the_cap_and_raises_one_alert() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let mut ids = Vec::new();
    for n in 0..3 {
        ids.push(
            env.enqueue(
                NoticeKind::PreviewReady,
                &format!("2782555{n:04}"),
                "preview",
            )
            .await,
        );
    }
    env.facts.fail.store(true, Ordering::SeqCst);

    for tick in 1..=scheduler::MAX_FACTS_MISSES {
        assert!(env.scheduler.tick().await.is_err(), "tick {tick}");
        let expected_open = i64::from(tick >= scheduler::FACTS_ALERT_AFTER_TICKS as i32);
        assert_eq!(
            facts_alerts(&env).await,
            (expected_open, expected_open),
            "after failed tick {tick}"
        );
        // Past the longest wait, so the next tick finds the notices due.
        env.clock.advance_minutes(31);
    }
    for id in &ids {
        let row = env.row(*id).await;
        assert_eq!(
            (row.state.as_str(), row.skip_reason.as_deref(), row.attempts),
            ("failed", Some("facts_unavailable"), 0)
        );
    }
    assert_eq!(env.sender.calls(), 0);
    assert_eq!(facts_alerts(&env).await, (1, 1), "one alert, still open");

    // The source recovers: the next notice goes, and the same tick clears the alert. (Morning, so
    // the quiet hours do not hold it: the rounds above moved the clock by half a day.)
    env.clock.set("2026-12-11T08:00:00Z");
    env.facts.fail.store(false, Ordering::SeqCst);
    let fresh = env
        .enqueue(NoticeKind::PreviewReady, "27825550099", "preview")
        .await;
    let report = env.tick().await;
    assert_eq!(report.sent, 1);
    assert_eq!(env.row(fresh).await.state, "sent");
    assert_eq!(facts_alerts(&env).await, (0, 1), "cleared, not deleted");
}

/// An alert another machine (or an earlier process) left open is cleared by the first good facts
/// answer of any machine: the alert is a row in the database, not a memory of one process.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_new_process_clears_an_alert_an_old_one_left_open() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    sqlx::query(
        "INSERT INTO ss_alerts (kind, target, detail) VALUES ('notices_facts_unavailable', 'notices', '{}')",
    )
    .execute(&env.db.owner)
    .await
    .expect("an old alert");
    env.enqueue(NoticeKind::PreviewReady, THABO, "preview-1")
        .await;
    let scheduler = Scheduler::new(env.db.app.clone(), Arc::clone(&env.deps));
    let report = scheduler.tick().await.expect("tick");
    assert_eq!(report.sent, 1);
    assert_eq!(facts_alerts(&env).await, (0, 1));
}

/// The claim takes the fewest facts misses first: with room for one row, a fresh notice goes
/// ahead of one the facts source keeps missing, even though that one is older.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_claim_takes_the_fewest_facts_misses_first() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let old = env
        .enqueue(NoticeKind::PreviewReady, "27825550001", "preview")
        .await;
    env.clock.advance_minutes(5);
    let fresh = env
        .enqueue(NoticeKind::PreviewReady, "27825550002", "preview")
        .await;
    sqlx::query("UPDATE ss_notices SET facts_misses = 3 WHERE id = $1")
        .bind(old)
        .execute(&env.db.owner)
        .await
        .expect("misses");
    env.clock.advance_minutes(5);
    let claimed = scheduler::claim(&env.db.app, env.clock.now(), 1)
        .await
        .expect("claim");
    assert_eq!(claimed.len(), 1);
    assert_eq!(claimed[0].id, fresh, "the older notice has more misses");
}

// ---- fix round 3 ---------------------------------------------------------------------------------

/// The failed ticks the database has counted.
async fn failed_ticks(env: &Env) -> i32 {
    sqlx::query_scalar("SELECT coalesce(max(failed_ticks), 0) FROM ss_notice_facts_health")
        .fetch_one(&env.db.owner)
        .await
        .expect("failed ticks")
}

/// Make the one seeded sent notice due for the Messages thread again (an index that keeps failing
/// leaves it unindexed, and each miss pushes its next try out).
async fn make_reindex_due(env: &Env) {
    sqlx::query(
        "UPDATE ss_notices SET next_index_at = NULL, index_attempts = 0 WHERE state = 'sent'",
    )
    .execute(&env.db.owner)
    .await
    .expect("reindex due");
}

/// N1: a tick that asked the facts source nothing (nothing due, or only a notice to tell the
/// Messages thread about) is not a good tick. Failed ticks are not back to back (each notice waits
/// out its backoff), so idle ticks that carry a reindex row sit between them: they must neither
/// reset the count nor clear the alert in the middle of the outage.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn ticks_that_ask_nothing_do_not_end_a_run_of_failed_facts_ticks() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    for n in 0..3 {
        env.enqueue(
            NoticeKind::PreviewReady,
            &format!("2782556{n:04}"),
            "preview",
        )
        .await;
    }
    // One sent notice the thread keeps refusing: every idle tick has a reindex row to claim.
    seed_unindexed(&env, 1).await;
    env.index.fail.store(true, Ordering::SeqCst);
    env.facts.fail.store(true, Ordering::SeqCst);

    for (failed, wait) in [(1, 1), (2, 2), (3, 4)] {
        assert!(env.scheduler.tick().await.is_err(), "failed tick {failed}");
        assert_eq!(failed_ticks(&env).await, failed);
        // The notices are backed off, so this tick has only the reindex row (the thread refuses
        // it): the facts source is not asked.
        let asked = env.facts.batches.lock().unwrap().len();
        make_reindex_due(&env).await;
        let asked_index = env.index.asked.lock().unwrap().len();
        let report = env.tick().await;
        assert_eq!((report.claimed, report.sent), (0, 0), "{report:?}");
        assert_eq!(env.facts.batches.lock().unwrap().len(), asked);
        assert!(
            env.index.asked.lock().unwrap().len() > asked_index,
            "the idle tick really carried a reindex row"
        );
        assert_eq!(
            failed_ticks(&env).await,
            failed,
            "a tick that asked nothing does not reset the count"
        );
        env.clock.advance_minutes(wait);
    }
    // Tick 3 was the third failed tick: the alert is open, and the idle tick after it left it so.
    assert_eq!(facts_alerts(&env).await, (1, 1));
    // A tick with nothing at all to do leaves it too.
    sqlx::query("UPDATE ss_notices SET indexed_at = now() WHERE state = 'sent'")
        .execute(&env.db.owner)
        .await
        .expect("nothing to reindex");
    sqlx::query(
        "UPDATE ss_notices SET send_after = send_after + interval '1 day' WHERE state = 'pending'",
    )
    .execute(&env.db.owner)
    .await
    .expect("nothing due");
    assert_eq!(env.tick().await.claimed, 0);
    assert_eq!(
        facts_alerts(&env).await,
        (1, 1),
        "an idle tick clears nothing"
    );

    // The source comes back: the first tick that asks it and gets an answer ends the run.
    env.facts.fail.store(false, Ordering::SeqCst);
    sqlx::query("UPDATE ss_notices SET send_after = $1 WHERE state = 'pending'")
        .bind(env.clock.now())
        .execute(&env.db.owner)
        .await
        .expect("due again");
    assert_eq!(env.tick().await.sent, 3);
    assert_eq!(failed_ticks(&env).await, 0);
    assert_eq!(facts_alerts(&env).await, (0, 1));
}

/// N1: an answer with nothing usable for a non-empty due set is a failed tick, not a good one. (An
/// answer with something usable for at least one notice is good.)
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_empty_answer_for_due_notices_counts_as_a_failed_tick() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    for n in 0..3 {
        env.enqueue(
            NoticeKind::PreviewReady,
            &format!("2782555{n:04}"),
            "preview",
        )
        .await;
        env.facts
            .omitted
            .lock()
            .unwrap()
            .insert(format!("2782555{n:04}"));
    }
    for tick in 1..=3_i32 {
        let report = env.tick().await;
        assert_eq!(report.facts_missed, 3, "tick {tick}: {report:?}");
        assert_eq!(failed_ticks(&env).await, tick);
        env.clock.advance_minutes(31);
    }
    assert_eq!(facts_alerts(&env).await, (1, 1));
    // The source answers for one of the three: a good tick, even though two are still missing.
    env.facts.omitted.lock().unwrap().remove("27825550000");
    let report = env.tick().await;
    assert_eq!((report.sent, report.facts_missed), (1, 2), "{report:?}");
    assert_eq!(failed_ticks(&env).await, 0);
    assert_eq!(facts_alerts(&env).await, (0, 1));
}

/// R165: two relay machines share one count. Failed ticks on either machine add up to three, and a
/// good tick on the other machine clears the alert the first one raised.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_machines_share_one_count_and_either_clears_the_alert() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    for n in 0..2 {
        env.enqueue(
            NoticeKind::PreviewReady,
            &format!("2782555{n:04}"),
            "preview",
        )
        .await;
    }
    // Two machines: each has its own pool and its own scheduler, nothing in memory in common.
    let pool_b = sqlx::postgres::PgPoolOptions::new()
        .max_connections(3)
        .connect_with((*env.db.app.connect_options()).clone())
        .await
        .expect("second machine's pool");
    let machine_a = Scheduler::new(env.db.app.clone(), Arc::clone(&env.deps));
    let machine_b = Scheduler::new(pool_b, Arc::clone(&env.deps));
    env.facts.fail.store(true, Ordering::SeqCst);

    assert!(machine_a.tick().await.is_err());
    env.clock.advance_minutes(31);
    assert!(machine_b.tick().await.is_err());
    env.clock.advance_minutes(31);
    assert_eq!(facts_alerts(&env).await, (0, 0), "two failed ticks so far");
    assert!(machine_a.tick().await.is_err());
    assert_eq!(failed_ticks(&env).await, 3);
    assert_eq!(
        facts_alerts(&env).await,
        (1, 1),
        "the third failed tick, on whichever machine, raises the alert"
    );

    // Machine B's good tick clears the alert machine A raised.
    env.facts.fail.store(false, Ordering::SeqCst);
    env.clock.advance_minutes(31);
    let report = machine_b.tick().await.expect("tick");
    assert_eq!(report.sent, 2);
    assert_eq!(failed_ticks(&env).await, 0);
    assert_eq!(facts_alerts(&env).await, (0, 1));
}

/// R164: the waits between facts misses double from one minute and stop growing at 30, and the
/// nineteen of them before the cap add up to well over six hours.
#[test]
fn the_facts_backoff_spans_over_six_hours() {
    let waits: Vec<i32> = (1..scheduler::MAX_FACTS_MISSES)
        .map(scheduler::facts_backoff_minutes)
        .collect();
    assert_eq!(&waits[..7], &[1, 2, 4, 8, 16, 30, 30]);
    assert!(waits.iter().all(|w| *w <= 30));
    let total: i32 = waits.iter().sum();
    assert_eq!(total, 31 + 14 * 30, "1+2+4+8+16 then fourteen waits of 30");
    assert!(total >= 6 * 60, "{total} minutes");
}

/// The whole-call release (the SQL) waits as long as `facts_backoff_minutes` says after every miss.
/// The per-notice hold is checked against the same function by the cap test above.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_whole_call_release_waits_as_long_as_the_function_says() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let id = env
        .enqueue(NoticeKind::PreviewReady, "27825550001", "preview")
        .await;
    env.facts.fail.store(true, Ordering::SeqCst);
    for miss in 1..scheduler::MAX_FACTS_MISSES {
        let expected = env.clock.now()
            + chrono::Duration::minutes(i64::from(scheduler::facts_backoff_minutes(miss)));
        assert!(env.scheduler.tick().await.is_err());
        let row = env.row(id).await;
        assert_eq!(row.state, "pending", "miss {miss}");
        assert_eq!(row.send_after, expected, "whole call, miss {miss}");
        assert_eq!(facts_misses(&env, id).await, miss);
        env.clock.advance_minutes(31);
    }
}

/// Seeds `fresh` due notices the facts source never missed and `missed` it did (one to five
/// misses), all due before `now`, in one statement.
async fn seed_due(env: &Env, now: DateTime<Utc>, fresh: i32, missed: i32) {
    sqlx::query(
        "INSERT INTO ss_notices \
             (person_key, kind, vars, supersede_key, state, send_after, facts_misses, created_at) \
         SELECT '27' || lpad((g % 5000)::text, 9, '0'), 'new_message', \
                '[\"Lerato\", \"Kasi Coals\"]'::jsonb, 'bulk-' || g, 'pending', \
                $1::timestamptz - interval '1 minute' - g * interval '1 second', \
                CASE WHEN g < $2 THEN 0 ELSE 1 + g % 5 END, \
                $1::timestamptz - interval '1 hour' \
         FROM generate_series(0, $2 + $3 - 1) g",
    )
    .bind(now)
    .bind(fresh)
    .bind(missed)
    .execute(&env.db.owner)
    .await
    .expect("seed due rows");
    sqlx::raw_sql("ANALYZE ss_notices")
        .execute(&env.db.owner)
        .await
        .expect("analyze");
}

/// Turn the 500 notices `seed_at_ten_times_launch` left due into sent history, so a test controls
/// exactly which rows are due.
async fn retire_seeded_due_rows(env: &Env, now: DateTime<Utc>) {
    sqlx::query(
        "UPDATE ss_notices SET state = 'sent', sent_at = $1 - interval '5 days', \
                indexed_at = $1 - interval '5 days', skip_reason = NULL, \
                link_token_hash = sha256(convert_to(id::text, 'UTF8')) \
          WHERE state IN ('pending', 'deferred')",
    )
    .bind(now)
    .execute(&env.db.owner)
    .await
    .expect("no seeded due rows");
}

/// The real claim statement under EXPLAIN (ANALYZE, BUFFERS), in a transaction that is rolled back,
/// best of three. Returns the server side milliseconds (planning plus execution) and the plan.
async fn claim_plan(env: &Env, now: DateTime<Utc>) -> (f64, String) {
    let mut best = (f64::MAX, String::new());
    for _ in 0..3 {
        let mut tx = env.db.owner.begin().await.expect("begin");
        let explain = format!("EXPLAIN (ANALYZE, BUFFERS) {}", scheduler::CLAIM_SQL);
        let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(explain))
            .bind(now)
            .bind(scheduler::MAX_PER_TICK)
            .bind(scheduler::STALE_CLAIM_MINUTES)
            .bind(scheduler::MAX_REINDEX_PER_TICK)
            .fetch_all(&mut *tx)
            .await
            .expect("explain the claim");
        tx.rollback().await.expect("rollback");
        let plan = lines.join("\n");
        let ms_of = |label: &str| -> f64 {
            plan.lines()
                .find_map(|l| l.trim().strip_prefix(label))
                .and_then(|rest| rest.trim().strip_suffix("ms"))
                .and_then(|n| n.trim().parse::<f64>().ok())
                .unwrap_or_else(|| panic!("no {label} in the plan:\n{plan}"))
        };
        let ms = ms_of("Planning Time:") + ms_of("Execution Time:");
        if ms < best.0 {
            best = (ms, plan);
        }
    }
    best
}

/// R163: the claim stays bounded by its index at a large backlog. The plan must name the index and
/// must not sort the due rows by their miss count, and the server side time is under 30 ms.
fn assert_claim_is_index_bounded(name: &str, ms: f64, plan: &str, index: &str) {
    eprintln!("--- claim, {name}: {ms:.2} ms\n{plan}");
    assert!(plan.contains(index), "{name} must use {index}:\n{plan}");
    assert!(
        !plan.contains("Seq Scan on ss_notices"),
        "{name} must not scan the table:\n{plan}"
    );
    assert!(
        !plan.contains("Sort Key: ss_notices.facts_misses")
            && !plan.contains("Sort Key: facts_misses"),
        "{name} must not sort the due rows by their misses:\n{plan}"
    );
    let bar = crate::ss::perf_bar::time_bar_ms(30.0);
    eprintln!("claim, {name}: effective bar {bar:.0} ms");
    assert!(
        ms < bar,
        "{name}: the claim took {ms:.2} ms, bar {bar:.0} ms:\n{plan}"
    );
}

/// R163: 50,000 notices due at once, none missed: the claim is a range scan of the due index that
/// stops at the limit.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn claim_of_50000_due_notices_is_index_bounded() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let now = at("2026-12-10T08:00:00Z");
    seed_at_ten_times_launch(&env, now).await;
    seed_due(&env, now, 50_000, 0).await;
    let (ms, plan) = claim_plan(&env, now).await;
    assert_claim_is_index_bounded("50,000 due, none missed", ms, &plan, "ss_notices_due_idx");
    let claimed = scheduler::claim(&env.db.app, now, scheduler::MAX_PER_TICK)
        .await
        .expect("claim");
    assert_eq!(claimed.len(), 1_000);

    // The outcome write of those thousand rows probes the primary key too, at 100,000 rows.
    let n = claimed.len();
    let ids: Vec<Uuid> = claimed.iter().map(|c| c.id).collect();
    let mut tx = env.db.owner.begin().await.expect("begin");
    let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "EXPLAIN (ANALYZE, BUFFERS) {}",
        scheduler::WRITE_SQL
    )))
    .bind(ids)
    .bind(vec!["sent"; n])
    .bind(vec![None::<DateTime<Utc>>; n])
    .bind(vec![Some(now); n])
    .bind(vec![None::<String>; n])
    .bind(vec![None::<String>; n])
    .bind(vec![None::<String>; n])
    .bind(vec![Some("wamid.x".to_owned()); n])
    .bind(vec![Some(now); n])
    .bind(vec![false; n])
    .bind(vec![false; n])
    .bind(now)
    .bind(vec![false; n])
    .fetch_all(&mut *tx)
    .await
    .expect("explain the write");
    tx.rollback().await.expect("rollback");
    let plan = lines.join("\n");
    eprintln!("--- outcome write of 1,000 rows at 100,000\n{plan}");
    assert!(
        !plan.contains("Seq Scan on ss_notices"),
        "the write must not scan the table:\n{plan}"
    );
}

/// R163: 50,000 notices due at once that the facts source missed (after an outage it comes back):
/// served by the missed index, fewest misses first, no sort of the 50,000.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn claim_of_50000_due_missed_notices_is_index_bounded_and_fewest_first() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let now = at("2026-12-10T08:00:00Z");
    seed_at_ten_times_launch(&env, now).await;
    retire_seeded_due_rows(&env, now).await;
    seed_due(&env, now, 0, 50_000).await;
    let (ms, plan) = claim_plan(&env, now).await;
    assert_claim_is_index_bounded("50,000 due, all missed", ms, &plan, "ss_notices_missed_idx");
    let claimed = scheduler::claim(&env.db.app, now, scheduler::MAX_PER_TICK)
        .await
        .expect("claim");
    assert_eq!(claimed.len(), 1_000);
    assert!(
        claimed.iter().all(|c| c.facts_misses == 1),
        "the thousand with the fewest misses go first"
    );
}

/// R163: a few fresh notices among 49,700 missed ones: the fresh ones fill the first slots, the
/// missed ones the rest, and both branches are index scans.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn claim_fills_the_slots_fresh_first_then_missed() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let now = at("2026-12-10T08:00:00Z");
    seed_at_ten_times_launch(&env, now).await;
    retire_seeded_due_rows(&env, now).await;
    seed_due(&env, now, 300, 49_700).await;
    let (ms, plan) = claim_plan(&env, now).await;
    assert_claim_is_index_bounded(
        "300 fresh among 49,700 missed",
        ms,
        &plan,
        "ss_notices_due_idx",
    );
    assert!(plan.contains("ss_notices_missed_idx"), "{plan}");
    let claimed = scheduler::claim(&env.db.app, now, scheduler::MAX_PER_TICK)
        .await
        .expect("claim");
    assert_eq!(claimed.len(), 1_000);
    assert_eq!(claimed.iter().filter(|c| c.facts_misses == 0).count(), 300);
    assert!(claimed
        .iter()
        .filter(|c| c.facts_misses > 0)
        .all(|c| c.facts_misses == 1));
}

/// With fewer fresh notices than slots the missed ones fill the rest, fewest misses first and the
/// older first among equals; nothing is claimed twice and nothing is left out while room remains.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn claim_fills_left_over_slots_with_the_fewest_missed_first() {
    let env = Env::new("2026-12-10T08:00:00Z").await;
    let now = env.clock.now();
    let mut ids = Vec::new();
    for n in 0..6 {
        ids.push(
            env.enqueue(
                NoticeKind::PreviewReady,
                &format!("2782555{n:04}"),
                "preview",
            )
            .await,
        );
    }
    // 0, 1: fresh. 2: three misses. 3, 4: one miss (4 is older). 5: two misses.
    for (id, misses, age) in [
        (ids[2], 3, 5),
        (ids[3], 1, 4),
        (ids[4], 1, 8),
        (ids[5], 2, 3),
    ] {
        sqlx::query("UPDATE ss_notices SET facts_misses = $1, send_after = $2 WHERE id = $3")
            .bind(misses)
            .bind(now - chrono::Duration::minutes(age))
            .bind(id)
            .execute(&env.db.owner)
            .await
            .expect("misses");
    }
    let claimed = scheduler::claim(&env.db.app, now, 5).await.expect("claim");
    let got: HashSet<NoticeId> = claimed.iter().map(|c| c.id).collect();
    let want: HashSet<NoticeId> = [ids[0], ids[1], ids[4], ids[3], ids[5]]
        .into_iter()
        .collect();
    assert_eq!(
        got, want,
        "two fresh, then the misses 1, 1, 2; not the one with 3"
    );
    assert_eq!(claimed.len(), 5);
}
