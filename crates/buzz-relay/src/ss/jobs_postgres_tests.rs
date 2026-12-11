//! Postgres backed proofs for the Mac job queue (P2-T24).
//!
//! All `#[ignore = "requires Postgres"]` like the other Signal Story database tests: the Postgres
//! lane runs them with `--run-ignored ignored-only`. Run locally with `BUZZ_TEST_DATABASE_URL` set
//! and `--run-ignored all`.
//!
//! The routes under test are `jobs::router`, the same function the relay serves (it adds the
//! sign-in layer around it), over the restricted `ss_app` role. The sign-in layer is stood in for
//! by the device lookup the real layer ends in (`load_current_admin`). The clock is a manual one
//! the tests move; every lease, run-after and Johannesburg day follows it.

use std::future::Future;
use std::io::Write;
use std::sync::{Arc, Mutex};

use axum::body::{to_bytes, Body};
use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::routing::get;
use axum::{Json, Router};
use buzz_core::ss::clock::Clock;
use buzz_core::ss::jobs::JobInputs;
use buzz_core::ss::roles::Role;
use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use super::job_token::JobAuth;
use super::jobs::{self, enqueue, JobSpec, JobsState, Origin};
use super::test_support::TestDb;

// ---- a clock the tests move -------------------------------------------------------------------

struct ManualClock(Mutex<DateTime<Utc>>);

impl ManualClock {
    fn at(t: DateTime<Utc>) -> Arc<Self> {
        Arc::new(Self(Mutex::new(t)))
    }
    fn advance(&self, by: Duration) {
        let mut t = self.0.lock().expect("clock lock");
        *t += by;
    }
    fn set(&self, to: DateTime<Utc>) {
        *self.0.lock().expect("clock lock") = to;
    }
}

impl Clock for ManualClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().expect("clock lock")
    }
}

/// 10:00 in Johannesburg on 10 December 2026.
fn start_time() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 10, 8, 0, 0)
        .single()
        .expect("a date")
}

// ---- the fixture ------------------------------------------------------------------------------

const DEVICE_HEADER: &str = "x-test-device";

/// Stand-in for the sign-in layer: resolve the device key with the real lookup.
async fn test_sign_in(State(pool): State<PgPool>, mut request: Request, next: Next) -> Response {
    let device = request
        .headers()
        .get(DEVICE_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    if let Some(device) = device {
        if let Ok(Some(admin)) = super::permission::load_current_admin(&pool, &device).await {
            request.extensions_mut().insert(admin);
        }
    }
    next.run(request).await
}

async fn send(
    router: &Router,
    method: &str,
    uri: &str,
    device: Option<&str>,
    bearer: Option<&str>,
    body: Option<Value>,
) -> (u16, Value) {
    let mut request = Request::builder()
        .method(Method::from_bytes(method.as_bytes()).expect("a method"))
        .uri(uri);
    if let Some(device) = device {
        request = request.header(DEVICE_HEADER, device);
    }
    if let Some(token) = bearer {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let body = match body {
        Some(value) => {
            request = request.header("content-type", "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = router
        .clone()
        .oneshot(request.body(body).expect("build the request"))
        .await
        .expect("the router answers");
    let status = response.status().as_u16();
    let bytes = to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("read the body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

struct Fixture {
    db: TestDb,
    clock: Arc<ManualClock>,
    router: Router,
    admin: Uuid,
    /// The device of the home computer, signed in as an Everything admin.
    mac_device: String,
    mac: Uuid,
    /// A second computer that is no agent's home.
    laptop_device: String,
    laptop: Uuid,
}

impl Fixture {
    async fn new() -> Self {
        let db = TestDb::new().await;
        let clock = ManualClock::at(start_time());
        let admin = insert_admin(&db, "ada@example.test", Role::Everything).await;
        let (mac_device, mac) = insert_computer(&db, admin, "Studio Mac").await;
        let (laptop_device, laptop) = insert_computer(&db, admin, "Laptop").await;
        for slug in [
            "scout",
            "messenger",
            "designer",
            "support",
            "success",
            "publisher",
            "bookkeeper",
        ] {
            let home = matches!(slug, "scout" | "messenger").then_some(mac);
            sqlx::query(
                "INSERT INTO ss_agents (slug, owner_admin_id, daily_job_cap, home_computer_id) \
                 VALUES ($1, $2, 100, $3)",
            )
            .bind(slug)
            .bind(admin)
            .bind(home)
            .execute(&db.owner)
            .await
            .expect("insert an agent");
        }
        let router = jobs::router(JobsState {
            pool: db.app.clone(),
            clock: clock.clone(),
        })
        .layer(middleware::from_fn_with_state(db.app.clone(), test_sign_in));
        Self {
            db,
            clock,
            router,
            admin,
            mac_device,
            mac,
            laptop_device,
            laptop,
        }
    }

    async fn call(
        &self,
        method: &str,
        uri: &str,
        device: Option<&str>,
        bearer: Option<&str>,
        body: Option<Value>,
    ) -> (u16, Value) {
        send(&self.router, method, uri, device, bearer, body).await
    }

    async fn claim_as(&self, device: &str, computer: Uuid) -> (u16, Value) {
        self.call(
            "POST",
            "/api/ss/jobs/claim",
            Some(device),
            None,
            Some(json!({ "computerId": computer })),
        )
        .await
    }

    /// The home computer claims.
    async fn claim(&self) -> (u16, Value) {
        self.claim_as(&self.mac_device, self.mac).await
    }

    /// Claim and return `(job id, token)`; the claim must give a job.
    async fn claim_job(&self) -> (Uuid, String) {
        let (status, body) = self.claim().await;
        assert_eq!(status, 200, "{body}");
        let job = &body["job"];
        (
            Uuid::parse_str(job["id"].as_str().expect("an id")).expect("a uuid"),
            job["claimToken"].as_str().expect("a token").to_owned(),
        )
    }

    async fn job_call(&self, id: Uuid, action: &str, token: &str, body: Value) -> (u16, Value) {
        self.call(
            "POST",
            &format!("/api/ss/jobs/{id}/{action}"),
            None,
            Some(token),
            Some(body),
        )
        .await
    }

    async fn queue(&self, inputs: JobInputs, run_after: DateTime<Utc>) -> Uuid {
        let mut tx = self.db.app.begin().await.expect("begin");
        let id = enqueue(
            &mut tx,
            JobSpec {
                inputs,
                dedupe_key: format!("test-{}", Uuid::new_v4()),
                run_after,
                business_id: None,
                campaign_id: None,
            },
            Origin::Rule("test_rule"),
        )
        .await
        .expect("enqueue");
        tx.commit().await.expect("commit");
        id
    }

    async fn queue_scout(&self) -> Uuid {
        self.queue(
            JobInputs::ScoutFindProspects {
                campaign_id: Uuid::new_v4(),
            },
            self.clock.now(),
        )
        .await
    }

    async fn queue_reply(&self) -> Uuid {
        self.queue(
            JobInputs::MessengerReadReply {
                message_id: Uuid::new_v4(),
            },
            self.clock.now(),
        )
        .await
    }

    async fn sweep(&self) -> jobs::SweepReport {
        jobs::sweep(&self.db.app, self.clock.as_ref())
            .await
            .expect("sweep")
    }

    async fn status(&self, id: Uuid) -> (String, i32) {
        sqlx::query_as("SELECT status, attempts FROM ss_agent_jobs WHERE id = $1")
            .bind(id)
            .fetch_one(&self.db.owner)
            .await
            .expect("read the job")
    }

    async fn count(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
            .fetch_one(&self.db.owner)
            .await
            .expect("count")
    }

    async fn extra_admin(&self, role: Role) -> String {
        let tag = Uuid::new_v4().simple().to_string();
        let admin = insert_admin(
            &self.db,
            &format!("admin-{}@example.test", &tag[..10]),
            role,
        )
        .await;
        insert_device(&self.db, admin, "Other Mac").await
    }
}

async fn insert_admin(db: &TestDb, email: &str, role: Role) -> Uuid {
    let mut conn = db.app.acquire().await.expect("acquire");
    buzz_db::ss_admins::insert(&mut conn, email, "Test admin", role.as_str(), None)
        .await
        .expect("insert an admin")
}

async fn insert_device(db: &TestDb, admin: Uuid, name: &str) -> String {
    let device = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    sqlx::query(
        "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform) \
         VALUES ($1, $2, $3, 'macos')",
    )
    .bind(&device)
    .bind(admin)
    .bind(name)
    .execute(&db.owner)
    .await
    .expect("insert a device");
    device
}

async fn insert_computer(db: &TestDb, admin: Uuid, name: &str) -> (String, Uuid) {
    let device = insert_device(db, admin, name).await;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_computers (device_pubkey, name, platform, app_version, linked_by) \
         VALUES ($1, $2, 'macos', '0.1.0', $3) RETURNING id",
    )
    .bind(&device)
    .bind(name)
    .bind(admin)
    .fetch_one(&db.owner)
    .await
    .expect("insert a computer");
    (device, id)
}

// ---- log capture ------------------------------------------------------------------------------

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().expect("sink lock").extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Sink {
    type Writer = Sink;
    fn make_writer(&'a self) -> Sink {
        self.clone()
    }
}

/// Everything logged, at every level, while `f` runs on this thread; and what `f` returned.
async fn capture_logs<F, Fut, T>(f: F) -> (String, T)
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = T>,
{
    let sink = Sink::default();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .with_writer(sink.clone())
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    let out = f().await;
    drop(guard);
    let text = String::from_utf8_lossy(&sink.0.lock().expect("sink lock")).into_owned();
    (text, out)
}

fn secret_of(token: &str) -> &str {
    token.rsplit('.').next().expect("the secret part")
}

// ---- the tests --------------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_computers_claim_one_job_once() {
    let f = Fixture::new().await;
    // Two real computers: the Mac is the scout's home, the laptop the messenger's.
    sqlx::query("UPDATE ss_agents SET home_computer_id = $1 WHERE slug = 'messenger'")
        .bind(f.laptop)
        .execute(&f.db.owner)
        .await
        .expect("move the messenger home");
    let scout_job = f.queue_scout().await;
    let reply_job = f.queue_reply().await;
    // Both computers poll at the same moment, twice each, on one job apiece: each job goes out
    // once, to the computer that is its agent's home, and the other polls get 204.
    let (m1, m2, l1, l2) = tokio::join!(
        f.claim_as(&f.mac_device, f.mac),
        f.claim_as(&f.mac_device, f.mac),
        f.claim_as(&f.laptop_device, f.laptop),
        f.claim_as(&f.laptop_device, f.laptop),
    );
    let mac_codes = {
        let mut c = [m1.0, m2.0];
        c.sort_unstable();
        c
    };
    let laptop_codes = {
        let mut c = [l1.0, l2.0];
        c.sort_unstable();
        c
    };
    assert_eq!(mac_codes, [200, 204], "{m1:?} {m2:?}");
    assert_eq!(laptop_codes, [200, 204], "{l1:?} {l2:?}");
    let mac_win = if m1.0 == 200 { &m1.1 } else { &m2.1 };
    let laptop_win = if l1.0 == 200 { &l1.1 } else { &l2.1 };
    assert_eq!(mac_win["job"]["id"], json!(scout_job));
    assert_eq!(laptop_win["job"]["id"], json!(reply_job));
    assert_ne!(
        mac_win["job"]["claimToken"],
        laptop_win["job"]["claimToken"]
    );
    assert_eq!(f.status(scout_job).await, ("claimed".to_owned(), 0));
    assert_eq!(f.status(reply_job).await, ("claimed".to_owned(), 0));
    let computers: Vec<(Uuid, Uuid)> =
        sqlx::query_as("SELECT id, claimed_by_computer_id FROM ss_agent_jobs WHERE id = ANY($1)")
            .bind(vec![scout_job, reply_job])
            .fetch_all(&f.db.owner)
            .await
            .expect("who holds what");
    for (job, computer) in computers {
        assert_eq!(computer, if job == scout_job { f.mac } else { f.laptop });
    }

    // Many at once, many jobs, both computers: every job goes to exactly one claim.
    let mut scouts = Vec::new();
    let mut replies = Vec::new();
    for _ in 0..6 {
        scouts.push(f.queue_scout().await);
        replies.push(f.queue_reply().await);
    }
    let (mac_results, laptop_results) = tokio::join!(
        futures::future::join_all((0..12).map(|_| f.claim_as(&f.mac_device, f.mac))),
        futures::future::join_all((0..12).map(|_| f.claim_as(&f.laptop_device, f.laptop))),
    );
    let won = |results: &[(u16, Value)]| {
        let mut ids: Vec<String> = results
            .iter()
            .filter(|(s, _)| *s == 200)
            .map(|(_, b)| b["job"]["id"].as_str().expect("id").to_owned())
            .collect();
        ids.sort();
        ids
    };
    let mut want_mac: Vec<String> = scouts.iter().map(Uuid::to_string).collect();
    want_mac.sort();
    let mut want_laptop: Vec<String> = replies.iter().map(Uuid::to_string).collect();
    want_laptop.sort();
    assert_eq!(
        won(&mac_results),
        want_mac,
        "the Mac got each scout job once"
    );
    assert_eq!(
        won(&laptop_results),
        want_laptop,
        "the laptop got each messenger job once"
    );
}

/// The row lock itself, without the per-computer lock in front of it: a job another transaction
/// holds is skipped, not waited for.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_locked_job_is_skipped_not_waited_for() {
    let f = Fixture::new().await;
    f.queue_scout().await;
    let agents = vec!["scout".to_owned()];
    let mut first = f.db.app.begin().await.expect("begin");
    let got = buzz_db::ss_agent_jobs::candidates(&mut first, &agents, f.clock.now())
        .await
        .expect("candidates");
    assert_eq!(got.len(), 1);
    let mut second = f.db.app.begin().await.expect("begin");
    let started = std::time::Instant::now();
    let got = buzz_db::ss_agent_jobs::candidates(&mut second, &agents, f.clock.now())
        .await
        .expect("candidates");
    assert!(got.is_empty(), "the held job is skipped");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "and not waited for"
    );
    first.rollback().await.expect("rollback");
    second.rollback().await.expect("rollback");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn only_the_home_computer_claims() {
    let f = Fixture::new().await;
    f.queue_scout().await;
    // The laptop is a real computer of this device, and no agent's home.
    let (status, body) = f.claim_as(&f.laptop_device, f.laptop).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (409, Some("not_home")),
        "{body}"
    );
    // A device cannot claim as another device's computer, and an unknown computer is the same 404.
    let (status, _) = f.claim_as(&f.laptop_device, f.mac).await;
    assert_eq!(status, 404);
    let (status, _) = f.claim_as(&f.mac_device, Uuid::new_v4()).await;
    assert_eq!(status, 404);
    // No sign-in is a 401.
    let (status, body) = f
        .call(
            "POST",
            "/api/ss/jobs/claim",
            None,
            None,
            Some(json!({ "computerId": f.mac })),
        )
        .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (401, Some("not_signed_in"))
    );
    // The job is still there, and the home computer gets it.
    assert_eq!(
        f.count("SELECT count(*) FROM ss_agent_jobs WHERE status = 'queued'")
            .await,
        1
    );
    let (status, body) = f.claim().await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["job"]["type"], "scout_find_prospects");
    assert_eq!(body["job"]["leaseSeconds"], 600);
    assert!(body["job"]["claimToken"]
        .as_str()
        .expect("token")
        .starts_with("ssjt."));
    // An empty queue is a 204.
    let (status, _) = f.claim().await;
    assert_eq!(status, 204);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_computer_takes_only_the_work_of_agents_homed_on_it() {
    let f = Fixture::new().await;
    // A designer job: the designer has no home, so nobody can claim it.
    f.queue(
        JobInputs::MessengerPrepareList {
            list_id: Uuid::new_v4(),
        },
        f.clock.now(),
    )
    .await;
    sqlx::query(
        "UPDATE ss_agents SET home_computer_id = NULL WHERE slug IN ('messenger', 'scout')",
    )
    .execute(&f.db.owner)
    .await
    .expect("remove the home");
    // No agent is homed on the Mac now: not home.
    let (status, body) = f.claim().await;
    assert_eq!((status, body["error"].as_str()), (409, Some("not_home")));
    // The laptop becomes the messenger's home and the Mac the scout's: each takes only its own.
    sqlx::query("UPDATE ss_agents SET home_computer_id = $1 WHERE slug = 'scout'")
        .bind(f.mac)
        .execute(&f.db.owner)
        .await
        .expect("move the scout home");
    sqlx::query("UPDATE ss_agents SET home_computer_id = $1 WHERE slug = 'messenger'")
        .bind(f.laptop)
        .execute(&f.db.owner)
        .await
        .expect("move the home");
    let (status, body) = f.claim_as(&f.laptop_device, f.laptop).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["job"]["type"], "messenger_prepare_list");
    let (status, _) = f.claim().await;
    assert_eq!(
        status, 204,
        "the Mac has no scout work and never sees messenger work"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn expired_lease_requeues_then_fails_after_three_runs() {
    let f = Fixture::new().await;
    let job = f.queue_scout().await;

    // Run 1 and run 2 lose their lease: the job goes back to the queue each time.
    for run in 1..=2 {
        let (_, _) = f.claim_job().await;
        f.clock.advance(Duration::minutes(11));
        let report = f.sweep().await;
        assert_eq!((report.requeued, report.failed), (1, 0), "run {run}");
        assert_eq!(f.status(job).await, ("queued".to_owned(), run));
    }
    // A lease that has not run out is left alone.
    let (_, _) = f.claim_job().await;
    f.clock.advance(Duration::minutes(9));
    assert_eq!(f.sweep().await.requeued, 0);
    assert_eq!(f.status(job).await.0, "claimed");
    // Run 3 loses its lease: the job fails for good, with one alert and one activity line.
    f.clock.advance(Duration::minutes(2));
    let report = f.sweep().await;
    assert_eq!((report.requeued, report.failed), (0, 1));
    assert_eq!(f.status(job).await, ("failed".to_owned(), 3));
    let code: Option<String> =
        sqlx::query_scalar("SELECT error_code FROM ss_agent_jobs WHERE id = $1")
            .bind(job)
            .fetch_one(&f.db.owner)
            .await
            .expect("code");
    assert_eq!(code.as_deref(), Some("lease_expired"));
    let alerts = format!("SELECT count(*) FROM ss_alerts WHERE kind = 'job_failed' AND target = '{job}' AND cleared_at IS NULL");
    assert_eq!(f.count(&alerts).await, 1);
    let lines = "SELECT count(*) FROM audit_log WHERE action = 'job.failed'";
    assert_eq!(f.count(lines).await, 1);
    let line = f.db.last_activity().await;
    assert_eq!(line.action, "job.failed");
    assert_eq!(line.actor_kind, "agent");
    assert_eq!(line.actor_id.as_deref(), Some("scout"));
    assert_eq!(line.target_id, job.to_string());
    // Nothing more happens, and a failed job is never claimed again.
    f.clock.advance(Duration::hours(2));
    assert_eq!(f.sweep().await, jobs::SweepReport::default());
    assert_eq!(f.count(&alerts).await, 1);
    assert_eq!(f.count(lines).await, 1);
    assert_eq!(f.claim().await.0, 204);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn late_complete_is_refused() {
    let f = Fixture::new().await;
    let job = f.queue_scout().await;
    let (_, first) = f.claim_job().await;
    f.clock.advance(Duration::minutes(11));
    f.sweep().await;

    // Queued again: the first claimer's token is no longer the holder's.
    let (status, body) = f
        .job_call(job, "complete", &first, json!({"result": {"late": true}}))
        .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (409, Some("job_reassigned")),
        "{body}"
    );

    // Claimed again: still refused, and nothing is stored. The old token's secret is no longer
    // the one the job holds, so it learns nothing: the same 401 a wrong token gets.
    let (second_job, second) = f.claim_job().await;
    assert_eq!(second_job, job);
    assert_ne!(first, second);
    for action in ["complete", "heartbeat", "steps", "fail"] {
        let body = match action {
            "complete" => json!({"result": {"late": true}}),
            "fail" => json!({"code": "timeout"}),
            "steps" => {
                json!({"label": "late", "costCents": 0, "startedAt": "2026-12-10T08:00:00Z"})
            }
            _ => json!({}),
        };
        let (status, body) = f.job_call(job, action, &first, body).await;
        assert_eq!(
            (status, body["error"].as_str()),
            (401, Some("invalid_job_token")),
            "{action}: {body}"
        );
    }
    let result: Option<Value> =
        sqlx::query_scalar("SELECT result FROM ss_agent_jobs WHERE id = $1")
            .bind(job)
            .fetch_one(&f.db.owner)
            .await
            .expect("result");
    assert_eq!(result, None, "the late result is not stored");
    assert_eq!(f.status(job).await, ("claimed".to_owned(), 1));
    assert_eq!(f.count("SELECT count(*) FROM ss_job_steps").await, 0);

    // The second claimer completes; the result is theirs.
    let (status, _) = f
        .job_call(job, "complete", &second, json!({"result": {"ok": true}}))
        .await;
    assert_eq!(status, 200);
    let result: Option<Value> =
        sqlx::query_scalar("SELECT result FROM ss_agent_jobs WHERE id = $1")
            .bind(job)
            .fetch_one(&f.db.owner)
            .await
            .expect("result");
    assert_eq!(result, Some(json!({"ok": true})));
    assert_eq!(f.status(job).await.0, "done");
    // A finished job answers every later call 409 job_finished.
    let (status, body) = f
        .job_call(job, "complete", &second, json!({"result": {}}))
        .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (409, Some("job_finished"))
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn no_route_lets_an_agent_enqueue() {
    let f = Fixture::new().await;
    f.queue_scout().await;
    let (_, token) = f.claim_job().await;
    let body = json!({"jobType": "scout_find_prospects", "inputs": {"campaignId": Uuid::new_v4()}});
    // A job token on POST /api/ss/jobs: 404. So is an admin's signed request, and every other method.
    for method in ["POST", "PUT", "PATCH", "DELETE"] {
        let (status, _) = f
            .call(
                method,
                "/api/ss/jobs",
                None,
                Some(&token),
                Some(body.clone()),
            )
            .await;
        assert_eq!(status, 404, "{method} with a job token");
        let (status, _) = f
            .call(
                method,
                "/api/ss/jobs",
                Some(&f.mac_device),
                None,
                Some(body.clone()),
            )
            .await;
        assert_eq!(status, 404, "{method} as an admin");
    }
    for path in [
        "/api/ss/jobs/enqueue",
        "/api/ss/jobs/queue",
        "/api/ss/jobs/new",
        "/api/ss/jobs/claim/enqueue",
    ] {
        let (status, _) = f
            .call("POST", path, None, Some(&token), Some(body.clone()))
            .await;
        assert!(status == 404 || status == 405, "{path}: {status}");
    }
    assert_eq!(
        f.count("SELECT count(*) FROM ss_agent_jobs").await,
        1,
        "nothing was queued"
    );
    // A job token is not an admin: the lists refuse it.
    let (status, _) = f
        .call("GET", "/api/ss/jobs", None, Some(&token), None)
        .await;
    assert_eq!(status, 401);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn cap_pauses_once() {
    let f = Fixture::new().await;
    sqlx::query("UPDATE ss_agents SET daily_job_cap = 2 WHERE slug = 'scout'")
        .execute(&f.db.owner)
        .await
        .expect("cap");
    for _ in 0..6 {
        f.queue_scout().await;
    }
    // Two jobs run today.
    for _ in 0..2 {
        let (id, token) = f.claim_job().await;
        let (status, _) = f
            .job_call(id, "complete", &token, json!({"result": {}}))
            .await;
        assert_eq!(status, 200);
    }
    // The third claim is 204, however often the Mac asks: one alert, one activity line.
    for _ in 0..4 {
        assert_eq!(f.claim().await.0, 204);
    }
    let open = "SELECT count(*) FROM ss_alerts WHERE kind = 'agent_at_cap' AND target = 'scout' AND cleared_at IS NULL";
    assert_eq!(f.count(open).await, 1);
    assert_eq!(
        f.count("SELECT count(*) FROM ss_alerts WHERE kind = 'agent_at_cap'")
            .await,
        1
    );
    let lines = "SELECT count(*) FROM audit_log WHERE action = 'agent.paused_at_cap'";
    assert_eq!(f.count(lines).await, 1);
    let line = f.db.last_activity().await;
    assert_eq!(line.action, "agent.paused_at_cap");
    assert_eq!(line.actor_id.as_deref(), Some("scout"));
    assert_eq!(line.details["cap"], 2);

    // The cap is the agent's: the messenger still works while the scout is paused.
    f.queue_reply().await;
    let (status, body) = f.claim().await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["job"]["type"], "messenger_read_reply");
    assert_eq!(f.count(lines).await, 1, "still one line");

    // The next Johannesburg day: claims work again and the pause ends.
    f.clock.set(
        Utc.with_ymd_and_hms(2026, 12, 10, 22, 1, 0)
            .single()
            .expect("date"),
    );
    let (status, body) = f.claim().await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["job"]["type"], "scout_find_prospects");
    assert_eq!(f.count(open).await, 0, "the pause ended");
    assert_eq!(
        f.count("SELECT count(*) FROM ss_alerts WHERE kind = 'agent_at_cap'")
            .await,
        1
    );
    // That day has its own count: one more is allowed, then the cap again, with a second alert.
    assert_eq!(f.claim().await.0, 200);
    assert_eq!(f.claim().await.0, 204);
    assert_eq!(f.count(open).await, 1);
    assert_eq!(f.count(lines).await, 2);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_cap_of_zero_pauses_the_agent_and_the_sweep_ends_an_old_pause() {
    let f = Fixture::new().await;
    sqlx::query("UPDATE ss_agents SET daily_job_cap = 0 WHERE slug = 'scout'")
        .execute(&f.db.owner)
        .await
        .expect("cap");
    f.queue_scout().await;
    assert_eq!(f.claim().await.0, 204);
    let open = "SELECT count(*) FROM ss_alerts WHERE kind = 'agent_at_cap' AND cleared_at IS NULL";
    assert_eq!(f.count(open).await, 1);
    // The pause belongs to its Johannesburg day: the sweep of the next day ends it even when
    // nobody asks for a job.
    assert_eq!(f.sweep().await.pauses_ended, 0);
    f.clock.advance(Duration::hours(15));
    assert_eq!(f.sweep().await.pauses_ended, 1);
    assert_eq!(f.count(open).await, 0);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn token_never_logged() {
    let f = Fixture::new().await;
    f.queue_scout().await;
    f.queue_scout().await;
    let (logs, tokens) = capture_logs(|| async {
        tracing::info!("capture is on");
        let mut tokens = Vec::new();
        let (id, token) = f.claim_job().await;
        tokens.push(token.clone());
        f.job_call(id, "heartbeat", &token, json!({})).await;
        f.job_call(
            id,
            "steps",
            &token,
            json!({"label": "read", "costCents": 5, "startedAt": "2026-12-10T08:00:00Z"}),
        )
        .await;
        f.job_call(id, "fail", &token, json!({"code": "timeout"}))
            .await;
        // A stale token, a wrong secret and garbage: refused, and not echoed.
        f.job_call(id, "complete", &token, json!({"result": {}}))
            .await;
        let wrong = format!(
            "{}.{}",
            token.rsplit_once('.').expect("dot").0,
            "A".repeat(43)
        );
        f.job_call(id, "complete", &wrong, json!({"result": {}}))
            .await;
        tokens.push(wrong);
        let (id, token) = f.claim_job().await;
        tokens.push(token.clone());
        f.job_call(id, "complete", &token, json!({"result": {"ok": true}}))
            .await;
        f.job_call(id, "complete", &token, json!({"result": {}}))
            .await;
        tokens
    })
    .await;
    assert!(logs.contains("capture is on"), "the capture works");
    for token in &tokens {
        assert!(!logs.contains(token.as_str()), "a token is in the logs");
        assert!(
            !logs.contains(secret_of(token)),
            "a token secret is in the logs"
        );
    }
    assert!(!logs.contains("ssjt."), "no token shape in the logs");
    // Not in the activity log, the alerts, the steps or the jobs either: only a hash is stored.
    let stored: Vec<String> = sqlx::query_scalar(
        "SELECT detail::text FROM audit_log \
         UNION ALL SELECT detail::text FROM ss_alerts \
         UNION ALL SELECT coalesce(label, '') || coalesce(detail, '') FROM ss_job_steps \
         UNION ALL SELECT coalesce(result::text, '') || coalesce(inputs::text, '') || coalesce(error_code, '') FROM ss_agent_jobs",
    )
    .fetch_all(&f.db.owner)
    .await
    .expect("read what is stored");
    for token in &tokens {
        for text in &stored {
            assert!(
                !text.contains(token.as_str()) && !text.contains(secret_of(token)),
                "{text}"
            );
        }
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn wrong_token_is_401() {
    let f = Fixture::new().await;
    f.queue_scout().await;
    let other = f.queue_scout().await;
    let (id, token) = f.claim_job().await;
    let (head, secret) = token.rsplit_once('.').expect("dot");
    let bad = [
        None,
        Some("not a token".to_owned()),
        Some(String::new()),
        Some(format!("{head}.{}", "B".repeat(43))),
        Some(format!("{head}.{secret}x")),
        Some(format!("ssjt.{}.1.{secret}", Uuid::new_v4().simple())),
        Some(token.to_lowercase()),
    ];
    for bearer in bad {
        for action in ["heartbeat", "steps", "complete", "fail"] {
            let payload = match action {
                "steps" => {
                    json!({"label": "x", "costCents": 0, "startedAt": "2026-12-10T08:00:00Z"})
                }
                "complete" => json!({"result": {}}),
                "fail" => json!({"code": "timeout"}),
                _ => json!({}),
            };
            let (status, body) = f
                .job_call(id, action, bearer.as_deref().unwrap_or(""), payload)
                .await;
            // An empty header value means no usable token at all.
            assert_eq!(
                (status, body["error"].as_str()),
                (401, Some("invalid_job_token")),
                "{action} with {bearer:?}: {body}"
            );
        }
    }
    // No header at all.
    let (status, body) = f
        .call(
            "POST",
            &format!("/api/ss/jobs/{id}/heartbeat"),
            None,
            None,
            Some(json!({})),
        )
        .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (401, Some("invalid_job_token"))
    );
    // A valid token used on another job's path is as good as a wrong one.
    let (status, body) = f.job_call(other, "heartbeat", &token, json!({})).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (401, Some("invalid_job_token"))
    );
    // The right token works, and nothing above changed the job.
    let (status, _) = f.job_call(id, "heartbeat", &token, json!({})).await;
    assert_eq!(status, 200);
    assert_eq!(f.status(id).await.0, "running");
    // A signed-in admin without the token is still refused.
    let (status, _) = f
        .call(
            "POST",
            &format!("/api/ss/jobs/{id}/complete"),
            Some(&f.mac_device),
            None,
            Some(json!({"result": {}})),
        )
        .await;
    assert_eq!(status, 401);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn enqueue_queues_the_same_work_once_and_records_its_origin() {
    let f = Fixture::new().await;
    let campaign = Uuid::new_v4();
    let spec = |key: &str| JobSpec {
        inputs: JobInputs::ScoutFindProspects {
            campaign_id: campaign,
        },
        dedupe_key: key.to_owned(),
        run_after: f.clock.now(),
        business_id: None,
        campaign_id: None,
    };
    let mut tx = f.db.app.begin().await.expect("begin");
    let first = enqueue(
        &mut tx,
        spec("campaign-page-1"),
        Origin::Rule("campaign_page"),
    )
    .await
    .expect("enqueue");
    let again = enqueue(
        &mut tx,
        spec("campaign-page-1"),
        Origin::Rule("campaign_page"),
    )
    .await
    .expect("enqueue");
    let approval = Uuid::new_v4();
    let approved = enqueue(
        &mut tx,
        spec("campaign-page-2"),
        Origin::AdminApproval {
            admin: f.admin,
            approval,
        },
    )
    .await
    .expect("enqueue");
    tx.commit().await.expect("commit");
    assert_eq!(first, again, "the same work is queued once");
    assert_ne!(first, approved);
    assert_eq!(f.count("SELECT count(*) FROM ss_agent_jobs").await, 2);
    let (kind, reference): (String, String) =
        sqlx::query_as("SELECT origin_kind, origin_ref FROM ss_agent_jobs WHERE id = $1")
            .bind(first)
            .fetch_one(&f.db.owner)
            .await
            .expect("origin");
    assert_eq!(
        (kind.as_str(), reference.as_str()),
        ("rule", "campaign_page")
    );
    let (kind, reference): (String, String) =
        sqlx::query_as("SELECT origin_kind, origin_ref FROM ss_agent_jobs WHERE id = $1")
            .bind(approved)
            .fetch_one(&f.db.owner)
            .await
            .expect("origin");
    assert_eq!(kind, "admin_approval");
    assert_eq!(reference, format!("{}:{approval}", f.admin));
    // The agent follows the job type, and the inputs are the typed ids only.
    let (agent, inputs): (String, Value) =
        sqlx::query_as("SELECT agent_slug, inputs FROM ss_agent_jobs WHERE id = $1")
            .bind(first)
            .fetch_one(&f.db.owner)
            .await
            .expect("job");
    assert_eq!(agent, "scout");
    assert_eq!(inputs, json!({"campaignId": campaign}));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_oldest_due_job_goes_first_and_a_future_job_waits() {
    let f = Fixture::new().await;
    let now = f.clock.now();
    let later = f
        .queue(
            JobInputs::ScoutFindProspects {
                campaign_id: Uuid::new_v4(),
            },
            now - Duration::hours(1),
        )
        .await;
    let oldest = f
        .queue(
            JobInputs::MessengerReadReply {
                message_id: Uuid::new_v4(),
            },
            now - Duration::hours(2),
        )
        .await;
    let future = f
        .queue(
            JobInputs::ScoutFindProspects {
                campaign_id: Uuid::new_v4(),
            },
            now + Duration::hours(1),
        )
        .await;
    let (first, _) = f.claim_job().await;
    assert_eq!(first, oldest, "oldest by run_after, across agents");
    let (second, _) = f.claim_job().await;
    assert_eq!(second, later);
    assert_eq!(f.claim().await.0, 204, "the future job is not due");
    f.clock.advance(Duration::hours(1) + Duration::seconds(1));
    let (third, _) = f.claim_job().await;
    assert_eq!(third, future);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failed_run_requeues_and_the_third_fails_with_one_alert() {
    let f = Fixture::new().await;
    let job = f.queue_scout().await;
    for (run, expect) in [(1, "queued"), (2, "queued")] {
        let (id, token) = f.claim_job().await;
        let (status, body) = f
            .job_call(id, "fail", &token, json!({"code": "timeout"}))
            .await;
        assert_eq!(
            (status, body["status"].as_str()),
            (200, Some(expect)),
            "{body}"
        );
        assert_eq!(body["attempts"], run);
        assert_eq!(f.status(job).await, (expect.to_owned(), run));
    }
    let (id, token) = f.claim_job().await;
    let (status, body) = f
        .job_call(id, "fail", &token, json!({"code": "bad_output"}))
        .await;
    assert_eq!(
        (status, body["status"].as_str()),
        (200, Some("failed")),
        "{body}"
    );
    assert_eq!(f.status(job).await, ("failed".to_owned(), 3));
    assert_eq!(
        f.count("SELECT count(*) FROM ss_alerts WHERE kind = 'job_failed'")
            .await,
        1
    );
    let line = f.db.last_activity().await;
    assert_eq!(line.action, "job.failed");
    assert_eq!(line.details["code"], "bad_output");
    assert_eq!(line.details["jobType"], "scout_find_prospects");
    // The failed job answers 409 job_finished.
    let (status, body) = f
        .job_call(job, "fail", &token, json!({"code": "timeout"}))
        .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (409, Some("job_finished"))
    );
    assert_eq!(f.claim().await.0, 204);
    // A code must be a short word.
    f.queue_scout().await;
    let (id, token) = f.claim_job().await;
    for code in ["", "Bad Code", "x".repeat(65).as_str(), "UPPER", "1abc"] {
        let (status, _) = f.job_call(id, "fail", &token, json!({"code": code})).await;
        assert_eq!(status, 400, "{code:?}");
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn steps_are_recorded_in_order_and_start_the_run() {
    let f = Fixture::new().await;
    f.queue_scout().await;
    let (id, token) = f.claim_job().await;
    assert_eq!(f.status(id).await.0, "claimed");
    let step = |label: &str, cost: i64| {
        json!({
            "label": label, "detail": "looked at the page", "costCents": cost,
            "startedAt": "2026-12-10T08:00:00Z", "endedAt": "2026-12-10T08:00:05Z"
        })
    };
    let (status, body) = f.job_call(id, "steps", &token, step("search", 75)).await;
    assert_eq!((status, body["seq"].as_i64()), (200, Some(1)), "{body}");
    let (status, body) = f.job_call(id, "steps", &token, step("read", 0)).await;
    assert_eq!((status, body["seq"].as_i64()), (200, Some(2)), "{body}");
    assert_eq!(
        f.status(id).await.0,
        "running",
        "the first step starts the run"
    );
    let rows: Vec<(i32, String, i64)> = sqlx::query_as(
        "SELECT seq, label, cost_cents FROM ss_job_steps WHERE job_id = $1 ORDER BY seq",
    )
    .bind(id)
    .fetch_all(&f.db.owner)
    .await
    .expect("steps");
    assert_eq!(
        rows,
        vec![(1, "search".to_owned(), 75), (2, "read".to_owned(), 0)]
    );
    // Refused: an empty label, a negative cost, a step that ends before it starts, a bad time.
    for body in [
        step("", 0),
        step("x", -1),
        json!({"label": "x", "costCents": 0, "startedAt": "2026-12-10T08:00:05Z", "endedAt": "2026-12-10T08:00:00Z"}),
        json!({"label": "x", "costCents": 0, "startedAt": "yesterday"}),
        json!({"label": "x", "costCents": 0, "startedAt": "2026-12-10T08:00:00Z", "extra": 1}),
    ] {
        let (status, _) = f.job_call(id, "steps", &token, body.clone()).await;
        assert_eq!(status, 400, "{body}");
    }
    assert_eq!(f.count("SELECT count(*) FROM ss_job_steps").await, 2);
    // A job holds at most 500 steps.
    sqlx::query(
        "INSERT INTO ss_job_steps (job_id, seq, label) SELECT $1, g, 'bulk' FROM generate_series(3, 500) g",
    )
    .bind(id)
    .execute(&f.db.owner)
    .await
    .expect("fill the steps");
    let (status, body) = f
        .job_call(id, "steps", &token, step("one too many", 0))
        .await;
    assert_eq!(
        (status, body["error"].as_str()),
        (400, Some("too_many_steps"))
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_heartbeat_renews_the_lease_and_the_setting_sets_its_length() {
    let f = Fixture::new().await;
    f.queue_scout().await;
    let (id, token) = f.claim_job().await;
    f.clock.advance(Duration::minutes(5));
    let (status, body) = f.job_call(id, "heartbeat", &token, json!({})).await;
    assert_eq!((status, body["leaseSeconds"].as_i64()), (200, Some(600)));
    let lease: DateTime<Utc> =
        sqlx::query_scalar("SELECT lease_expires_at FROM ss_agent_jobs WHERE id = $1")
            .bind(id)
            .fetch_one(&f.db.owner)
            .await
            .expect("lease");
    assert_eq!(lease, f.clock.now() + Duration::minutes(10));
    assert_eq!(f.status(id).await.0, "running");
    // Nine minutes after the beat the original lease is long gone, the renewed one is not.
    f.clock.advance(Duration::minutes(9));
    assert_eq!(f.sweep().await.requeued, 0);
    // A longer lease from the setting.
    super::settings::set_in_tx(
        &f.db.app,
        "jobs.lease_minutes",
        json!(30),
        super::activity::Actor::admin(f.admin),
    )
    .await
    .expect("set the lease");
    f.job_call(id, "complete", &token, json!({"result": {}}))
        .await;
    f.queue_scout().await;
    let (status, body) = f.claim().await;
    assert_eq!(
        (status, body["job"]["leaseSeconds"].as_i64()),
        (200, Some(1800))
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_sweeps_at_once_requeue_a_job_once() {
    let f = Fixture::new().await;
    let job = f.queue_scout().await;
    f.claim_job().await;
    f.clock.advance(Duration::minutes(11));
    let (a, b) = tokio::join!(f.sweep(), f.sweep());
    assert_eq!(a.requeued + b.requeued, 1, "{a:?} {b:?}");
    assert_eq!(
        f.status(job).await,
        ("queued".to_owned(), 1),
        "one failed run, not two"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn complete_needs_an_object_result() {
    let f = Fixture::new().await;
    f.queue_scout().await;
    let (id, token) = f.claim_job().await;
    for body in [
        json!({"result": "text"}),
        json!({"result": [1]}),
        json!({}),
        json!({"result": {}, "x": 1}),
    ] {
        let (status, _) = f.job_call(id, "complete", &token, body.clone()).await;
        assert_eq!(status, 400, "{body}");
    }
    assert_eq!(f.status(id).await.0, "claimed");
}

/// The extractor later tasks' tool endpoints take: a valid token gives the job, its agent and the
/// ids it was given; anything else never reaches the handler.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn job_auth_gives_the_agent_and_the_scope() {
    let f = Fixture::new().await;
    let campaign = Uuid::new_v4();
    let prospect = Uuid::new_v4();
    f.queue(
        JobInputs::ScoutReadPages {
            campaign_id: campaign,
            prospect_ids: vec![prospect],
        },
        f.clock.now(),
    )
    .await;
    let tool = Router::new()
        .route(
            "/tool/whoami",
            get(|auth: JobAuth| async move {
                Json(json!({
                    "jobId": auth.job_id,
                    "agent": auth.agent.as_str(),
                    "type": auth.job_type.as_str(),
                    "campaign": auth.scope.campaign_id,
                    "prospects": auth.scope.prospect_ids,
                }))
            }),
        )
        .with_state(f.db.app.clone());
    let (id, token) = f.claim_job().await;
    let (status, body) = send(&tool, "GET", "/tool/whoami", None, Some(&token), None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["jobId"], json!(id));
    assert_eq!(body["agent"], "scout");
    assert_eq!(body["type"], "scout_read_pages");
    assert_eq!(body["campaign"], json!(campaign));
    assert_eq!(body["prospects"], json!([prospect]));
    let (status, body) = send(&tool, "GET", "/tool/whoami", None, None, None).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (401, Some("invalid_job_token"))
    );
    let (status, _) = send(
        &tool,
        "GET",
        "/tool/whoami",
        Some(&f.mac_device),
        None,
        None,
    )
    .await;
    assert_eq!(status, 401, "an admin device is not a job token");
    // Once the job is finished the token opens nothing.
    f.job_call(id, "complete", &token, json!({"result": {}}))
        .await;
    let (status, body) = send(&tool, "GET", "/tool/whoami", None, Some(&token), None).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (409, Some("job_finished"))
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_list_pages_by_keyset_and_filters() {
    let f = Fixture::new().await;
    let mut all = Vec::new();
    for _ in 0..5 {
        all.push(f.queue_scout().await);
    }
    // The replies are due a second later, so the oldest due job is a scout job (ties go by id).
    f.clock.advance(Duration::seconds(1));
    for _ in 0..2 {
        all.push(f.queue_reply().await);
    }
    // One of the scout jobs is done.
    let (done, token) = f.claim_job().await;
    f.job_call(done, "complete", &token, json!({"result": {}}))
        .await;

    let mut seen: Vec<String> = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let uri = match &cursor {
            Some(c) => format!("/api/ss/jobs?limit=3&cursor={c}"),
            None => "/api/ss/jobs?limit=3".to_owned(),
        };
        let (status, body) = f.call("GET", &uri, Some(&f.mac_device), None, None).await;
        assert_eq!(status, 200, "{body}");
        for job in body["jobs"].as_array().expect("jobs") {
            seen.push(job["id"].as_str().expect("id").to_owned());
        }
        pages += 1;
        cursor = body["nextCursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
        assert!(pages < 10);
    }
    assert_eq!(pages, 3);
    let mut expected: Vec<String> = all.iter().map(Uuid::to_string).collect();
    expected.sort();
    seen.sort();
    assert_eq!(seen, expected, "every job once, none skipped");

    let (_, body) = f
        .call(
            "GET",
            "/api/ss/jobs?agent=messenger",
            Some(&f.mac_device),
            None,
            None,
        )
        .await;
    assert_eq!(body["jobs"].as_array().expect("jobs").len(), 2);
    let (_, body) = f
        .call(
            "GET",
            "/api/ss/jobs?status=done",
            Some(&f.mac_device),
            None,
            None,
        )
        .await;
    let jobs = body["jobs"].as_array().expect("jobs");
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0]["id"], json!(done));
    assert_eq!(jobs[0]["status"], "done");
    assert!(jobs[0].get("claimToken").is_none() && jobs[0].get("claim_token_hash").is_none());
    let (_, body) = f
        .call(
            "GET",
            "/api/ss/jobs?status=queued&agent=scout",
            Some(&f.mac_device),
            None,
            None,
        )
        .await;
    assert_eq!(body["jobs"].as_array().expect("jobs").len(), 4);
    for bad in ["?agent=ceo", "?status=sleeping", "?cursor=nonsense"] {
        let (status, _) = f
            .call(
                "GET",
                &format!("/api/ss/jobs{bad}"),
                Some(&f.mac_device),
                None,
                None,
            )
            .await;
        assert_eq!(status, 400, "{bad}");
    }
    // See money may not read the queue.
    let see_money = f.extra_admin(Role::SeeMoney).await;
    let (status, _) = f
        .call("GET", "/api/ss/jobs", Some(&see_money), None, None)
        .await;
    assert_eq!(status, 403);
    let (status, _) = f.call("GET", "/api/ss/jobs", None, None, None).await;
    assert_eq!(status, 401);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_rare_status_pages_through_the_open_index() {
    let f = Fixture::new().await;
    // Five failed and two cancelled jobs among done ones, over three agents.
    let now = f.clock.now();
    let mut failed = Vec::new();
    for i in 0..5i64 {
        let agent = ["scout", "messenger", "designer"][(i % 3) as usize];
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_agent_jobs \
                 (agent_slug, job_type, status, origin_kind, origin_ref, dedupe_key, attempts, \
                  run_after, started_at, finished_at, error_code, created_at) \
             VALUES ($1, 'seed_job', 'failed', 'rule', 't', $2, 3, $3, $3, $3, 'timeout', $3) \
             RETURNING id",
        )
        .bind(agent)
        .bind(format!("failed-{i}"))
        .bind(now - Duration::hours(i))
        .fetch_one(&f.db.owner)
        .await
        .expect("a failed job");
        failed.push(id.to_string());
    }
    for i in 0..2i64 {
        insert_started_job(
            &f,
            "scout",
            now - Duration::hours(i + 20),
            now - Duration::hours(i + 20),
        )
        .await;
        sqlx::query(
            "INSERT INTO ss_agent_jobs \
                 (agent_slug, job_type, status, origin_kind, origin_ref, dedupe_key, run_after, \
                  created_at) \
             VALUES ('scout', 'seed_job', 'cancelled', 'rule', 't', $1, $2, $2)",
        )
        .bind(format!("cancelled-{i}"))
        .bind(now - Duration::hours(i + 30))
        .execute(&f.db.owner)
        .await
        .expect("a cancelled job");
    }
    let mut seen: Vec<String> = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let uri = match &cursor {
            Some(c) => format!("/api/ss/jobs?status=failed&limit=2&cursor={c}"),
            None => "/api/ss/jobs?status=failed&limit=2".to_owned(),
        };
        let (status, body) = f.call("GET", &uri, Some(&f.mac_device), None, None).await;
        assert_eq!(status, 200, "{body}");
        for job in body["jobs"].as_array().expect("jobs") {
            assert_eq!(job["status"], "failed");
            seen.push(job["id"].as_str().expect("id").to_owned());
        }
        pages += 1;
        cursor = body["nextCursor"].as_str().map(str::to_owned);
        if cursor.is_none() {
            break;
        }
        assert!(pages < 10);
    }
    assert_eq!(pages, 3);
    assert_eq!(seen, failed, "newest first, each once, none skipped");
    let (_, body) = f
        .call(
            "GET",
            "/api/ss/jobs?status=cancelled",
            Some(&f.mac_device),
            None,
            None,
        )
        .await;
    assert_eq!(body["jobs"].as_array().expect("jobs").len(), 2);
    let (_, body) = f
        .call(
            "GET",
            "/api/ss/jobs?status=failed&agent=designer",
            Some(&f.mac_device),
            None,
            None,
        )
        .await;
    assert_eq!(body["jobs"].as_array().expect("jobs").len(), 1);
    // Done still pages by the history order, and never shows a failed job.
    let (_, body) = f
        .call(
            "GET",
            "/api/ss/jobs?status=done",
            Some(&f.mac_device),
            None,
            None,
        )
        .await;
    assert_eq!(body["jobs"].as_array().expect("jobs").len(), 2);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn waiting_counts_the_queue_for_one_computer() {
    let f = Fixture::new().await;
    for _ in 0..3 {
        f.queue_scout().await;
    }
    f.queue_reply().await;
    // A job of an agent with no home waits for nobody.
    sqlx::query(
        "INSERT INTO ss_agent_jobs (agent_slug, job_type, origin_kind, origin_ref, dedupe_key) \
         VALUES ('designer', 'design_site', 'rule', 'x', 'designer-1')",
    )
    .execute(&f.db.owner)
    .await
    .expect("a designer job");
    let uri = format!("/api/ss/jobs/waiting?computerId={}", f.mac);
    let (status, body) = f.call("GET", &uri, Some(&f.mac_device), None, None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["waiting"], 4);
    assert_eq!(body["agents"], json!({"messenger": 1, "scout": 3}));
    let uri = format!("/api/ss/jobs/waiting?computerId={}", f.laptop);
    let (_, body) = f.call("GET", &uri, Some(&f.mac_device), None, None).await;
    assert_eq!(body["waiting"], 0);
    let uri = format!("/api/ss/jobs/waiting?computerId={}", Uuid::new_v4());
    assert_eq!(
        f.call("GET", &uri, Some(&f.mac_device), None, None).await.0,
        404
    );
    let see_money = f.extra_admin(Role::SeeMoney).await;
    let uri = format!("/api/ss/jobs/waiting?computerId={}", f.mac);
    assert_eq!(
        f.call("GET", &uri, Some(&see_money), None, None).await.0,
        403
    );
    assert_eq!(f.call("GET", &uri, None, None, None).await.0, 401);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_claim_body_is_strict() {
    let f = Fixture::new().await;
    for body in [
        json!({}),
        json!({"computerId": "x"}),
        json!({"computerId": f.mac, "agent": "scout"}),
    ] {
        let (status, _) = f
            .call(
                "POST",
                "/api/ss/jobs/claim",
                Some(&f.mac_device),
                None,
                Some(body.clone()),
            )
            .await;
        assert_eq!(status, 400, "{body}");
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_stale_or_guessed_token_learns_nothing() {
    let f = Fixture::new().await;
    let job = f.queue_scout().await;
    let (_, first) = f.claim_job().await;
    let (head, secret) = first.rsplit_once('.').expect("dot");
    let head_parts: Vec<&str> = head.split('.').collect();
    let job_part = head_parts[1];
    // While the job is queued again, the old holder still proves it held the job: 409.
    f.clock.advance(Duration::minutes(11));
    f.sweep().await;
    let (status, body) = f.job_call(job, "heartbeat", &first, json!({})).await;
    assert_eq!(
        (status, body["error"].as_str()),
        (409, Some("job_reassigned"))
    );
    // Once another claim has the job, the old token's secret proves nothing, and neither does a
    // guess: an older generation, a newer one and a made up secret all get the one wrong token
    // answer, so a probe cannot tell that the job exists or was claimed again.
    let (_, second) = f.claim_job().await;
    let guessed = [
        first.clone(),
        format!("ssjt.{job_part}.1.{}", "A".repeat(43)),
        format!("ssjt.{job_part}.2.{}", "A".repeat(43)),
        format!("ssjt.{job_part}.99.{}", "A".repeat(43)),
        format!("ssjt.{job_part}.0.{secret}"),
    ];
    for token in &guessed {
        for action in ["heartbeat", "complete", "fail", "steps"] {
            let body = match action {
                "complete" => json!({"result": {}}),
                "fail" => json!({"code": "timeout"}),
                "steps" => {
                    json!({"label": "x", "costCents": 0, "startedAt": "2026-12-10T08:00:00Z"})
                }
                _ => json!({}),
            };
            let (status, body) = f.job_call(job, action, token, body).await;
            assert_eq!(
                (status, body["error"].as_str()),
                (401, Some("invalid_job_token")),
                "{action} with {token}: {body}"
            );
        }
    }
    // The current holder still works.
    let (status, _) = f.job_call(job, "heartbeat", &second, json!({})).await;
    assert_eq!(status, 200);
}

/// Start a done job of `agent` by SQL: created and started at the given times.
async fn insert_started_job(
    f: &Fixture,
    agent: &str,
    created_at: DateTime<Utc>,
    started_at: DateTime<Utc>,
) {
    sqlx::query(
        "INSERT INTO ss_agent_jobs \
             (agent_slug, job_type, status, origin_kind, origin_ref, dedupe_key, attempts, \
              run_after, started_at, finished_at, created_at) \
         VALUES ($1, 'seed_job', 'done', 'rule', 'test', $2, 1, $3, $4, $4, $3)",
    )
    .bind(agent)
    .bind(format!("started-{}", Uuid::new_v4()))
    .bind(created_at)
    .bind(started_at)
    .execute(&f.db.owner)
    .await
    .expect("insert a started job");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_job_made_long_ago_counts_on_the_day_it_starts() {
    let f = Fixture::new().await;
    sqlx::query("UPDATE ss_agents SET daily_job_cap = 1 WHERE slug = 'scout'")
        .execute(&f.db.owner)
        .await
        .expect("cap");
    // Made three days ago, started an hour ago: today's work.
    insert_started_job(
        &f,
        "scout",
        f.clock.now() - Duration::days(3),
        f.clock.now() - Duration::hours(1),
    )
    .await;
    f.queue_scout().await;
    assert_eq!(f.claim().await.0, 204, "the old job already used the cap");
    assert_eq!(
        f.count(
            "SELECT count(*) FROM ss_alerts WHERE kind = 'agent_at_cap' AND cleared_at IS NULL"
        )
        .await,
        1
    );
    // A job started yesterday (Johannesburg) does not count.
    let g = Fixture::new().await;
    sqlx::query("UPDATE ss_agents SET daily_job_cap = 1 WHERE slug = 'scout'")
        .execute(&g.db.owner)
        .await
        .expect("cap");
    insert_started_job(
        &g,
        "scout",
        g.clock.now() - Duration::days(3),
        g.clock.now() - Duration::hours(12),
    )
    .await;
    g.queue_scout().await;
    assert_eq!(g.claim().await.0, 200, "yesterday's job is not today's");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_job_started_on_another_day_does_not_count_today() {
    let f = Fixture::new().await;
    sqlx::query("UPDATE ss_agents SET daily_job_cap = 1 WHERE slug = 'scout'")
        .execute(&f.db.owner)
        .await
        .expect("cap");
    // Started tomorrow (Johannesburg), as when a test clock was moved back afterwards.
    insert_started_job(
        &f,
        "scout",
        f.clock.now(),
        f.clock.now() + Duration::days(1),
    )
    .await;
    f.queue_scout().await;
    assert_eq!(f.claim().await.0, 200, "tomorrow's job is not today's");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_backlog_after_a_long_outage_cannot_exceed_the_cap() {
    let f = Fixture::new().await;
    sqlx::query("UPDATE ss_agents SET daily_job_cap = 2 WHERE slug = 'scout'")
        .execute(&f.db.owner)
        .await
        .expect("cap");
    let mut ids = Vec::new();
    for _ in 0..5 {
        ids.push(f.queue_scout().await);
    }
    // The Mac was away for four days: every queued job is four days old.
    sqlx::query("UPDATE ss_agent_jobs SET created_at = $1")
        .bind(f.clock.now() - Duration::days(4))
        .execute(&f.db.owner)
        .await
        .expect("age the backlog");
    let codes = [
        f.claim().await.0,
        f.claim().await.0,
        f.claim().await.0,
        f.claim().await.0,
    ];
    assert_eq!(
        codes,
        [200, 200, 204, 204],
        "two jobs run, then the cap holds"
    );
    assert_eq!(
        f.count("SELECT count(*) FROM ss_agent_jobs WHERE status = 'queued'")
            .await,
        3
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_job_scheduled_days_ahead_counts_on_the_day_it_runs() {
    let f = Fixture::new().await;
    sqlx::query("UPDATE ss_agents SET daily_job_cap = 1 WHERE slug = 'scout'")
        .execute(&f.db.owner)
        .await
        .expect("cap");
    let due = f.clock.now() + Duration::days(3);
    for offset in [0, 1] {
        f.queue(
            JobInputs::ScoutFindProspects {
                campaign_id: Uuid::new_v4(),
            },
            due + Duration::seconds(offset),
        )
        .await;
    }
    // Made today, due in three days: nothing runs today.
    assert_eq!(f.claim().await.0, 204);
    f.clock.advance(Duration::days(3) + Duration::minutes(1));
    assert_eq!(f.claim().await.0, 200, "the first runs on its day");
    assert_eq!(f.claim().await.0, 204, "and it counted: the cap is one");
}

// ---- the cost at one million jobs -------------------------------------------------------------

/// A value for one bind parameter of a production statement.
enum Bind {
    Text(String),
    TextList(Vec<String>),
    Time(DateTime<Utc>),
    Int(i64),
    OptText(Option<String>),
    Uuid(Uuid),
}

/// EXPLAIN (ANALYZE, BUFFERS) a production statement with real binds. Three runs (the first two
/// warm the cache), each rolled back to a savepoint. Returns the last plan and its execution time.
async fn explain_bound(
    conn: &mut sqlx::PgConnection,
    name: &str,
    sql: &str,
    binds: &[Bind],
) -> (String, f64) {
    let mut plan = String::new();
    for _ in 0..3 {
        let mut query = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {sql}"
        )));
        for bind in binds {
            query = match bind {
                Bind::Text(v) => query.bind(v.clone()),
                Bind::TextList(v) => query.bind(v.clone()),
                Bind::Time(v) => query.bind(*v),
                Bind::Int(v) => query.bind(*v),
                Bind::OptText(v) => query.bind(v.clone()),
                Bind::Uuid(v) => query.bind(*v),
            };
        }
        sqlx::query("SAVEPOINT explain_run")
            .execute(&mut *conn)
            .await
            .expect("savepoint");
        plan = query
            .fetch_all(&mut *conn)
            .await
            .expect("explain")
            .join("\n");
        sqlx::query("ROLLBACK TO SAVEPOINT explain_run")
            .execute(&mut *conn)
            .await
            .expect("rollback to savepoint");
    }
    eprintln!("---- {name}\n{plan}\n");
    let ms = plan
        .lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"));
    (plan, ms)
}

/// One million jobs (seven agents, the seeder's mix: 1 in 1,000 queued, 1 in 1,000 running, the
/// rest done over about eleven days): the claim, the cap count, the list, the lease sweep and the
/// waiting count are each measured with EXPLAIN (ANALYZE, BUFFERS) on the production statement,
/// and the claim and list routes end to end. Run with `--nocapture` for the plans.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn job_queue_stays_fast_at_one_million_jobs() {
    use buzz_db::ss_agent_jobs as store;
    let f = Fixture::new().await;
    let seeded = f.db.seed_jobs(1_000_000).await;
    assert_eq!(seeded.rows, 1_000_000);
    eprintln!("seeded {} jobs in {:?}", seeded.rows, seeded.elapsed);
    // The seeder's queued rows have a job type the typed inputs do not know: end to end, only
    // real jobs may be claimable, so the home agents' seeded queue is finished first (the
    // seven-agent shape and the size stay). The other five agents keep their queued rows.
    sqlx::query(
        "UPDATE ss_agent_jobs SET status = 'done', attempts = 1, started_at = created_at, \
         finished_at = created_at + interval '3 seconds' \
         WHERE status = 'queued' AND agent_slug IN ('scout', 'messenger')",
    )
    .execute(&f.db.owner)
    .await
    .expect("finish the home agents' seeded queue");
    sqlx::query("ANALYZE ss_agent_jobs")
        .execute(&f.db.owner)
        .await
        .expect("analyze");
    f.clock.set(Utc::now());
    for _ in 0..5 {
        f.queue_scout().await;
    }
    f.queue_reply().await;

    let now = f.clock.now();
    let day_start = buzz_core::ss::p2_runtime::johannesburg_day_start(now);
    let homed = vec!["scout".to_owned(), "messenger".to_owned()];
    let all: Vec<String> = [
        "scout",
        "messenger",
        "designer",
        "support",
        "success",
        "publisher",
        "bookkeeper",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    let mut conn = f.db.owner.acquire().await.expect("acquire");
    let mut tx = sqlx::Connection::begin(&mut *conn).await.expect("begin");
    let mut times: Vec<(&str, f64)> = Vec::new();

    let (plan, ms) = explain_bound(
        &mut tx,
        "claim: the oldest due queued job of each home agent (FOR UPDATE SKIP LOCKED)",
        store::CANDIDATES_SQL,
        &[Bind::TextList(homed.clone()), Bind::Time(now)],
    )
    .await;
    assert!(
        plan.contains("ss_agent_jobs_queued_idx"),
        "the claim uses the queued index:\n{plan}"
    );
    assert!(
        !plan.contains("Seq Scan"),
        "the claim never scans the table:\n{plan}"
    );
    let time_bar = crate::ss::perf_bar::time_bar_ms(20.0);
    assert!(ms < time_bar, "claim took {ms} ms (bar {time_bar} ms)");
    times.push(("claim", ms));

    let (plan, ms) = explain_bound(
        &mut tx,
        "cap: jobs started today (whenever made), counted up to the cap",
        store::COUNT_STARTED_SQL,
        &[
            Bind::Text("scout".to_owned()),
            Bind::Time(day_start),
            Bind::Time(day_start + Duration::days(1)),
            Bind::Int(100),
        ],
    )
    .await;
    assert!(
        plan.contains("ss_agent_jobs_started_idx"),
        "the cap count uses the started index:\n{plan}"
    );
    assert!(!plan.contains("Seq Scan"), "{plan}");
    let time_bar = crate::ss::perf_bar::time_bar_ms(20.0);
    assert!(ms < time_bar, "cap count took {ms} ms (bar {time_bar} ms)");
    times.push(("cap count, cap reached (limit 100)", ms));

    // The slow shape of the count: the cap is never reached, so every job created in the lookback
    // window is read. This seed holds about 12,000 jobs a day for the agent (a real agent holds
    // its cap or less, so this is a hundred times the real density).
    let (plan, ms) = explain_bound(
        &mut tx,
        "cap: worst case, the cap is never reached (limit 100000)",
        store::COUNT_STARTED_SQL,
        &[
            Bind::Text("scout".to_owned()),
            Bind::Time(day_start),
            Bind::Time(day_start + Duration::days(1)),
            Bind::Int(100_000),
        ],
    )
    .await;
    assert!(plan.contains("ss_agent_jobs_started_idx"), "{plan}");
    assert!(!plan.contains("Seq Scan"), "{plan}");
    let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
    assert!(
        ms < time_bar,
        "the worst cap count took {ms} ms (bar {time_bar} ms)"
    );
    times.push((
        "cap count, worst case (cap never reached, 3 days at 100x density)",
        ms,
    ));

    let (plan, ms) = explain_bound(
        &mut tx,
        "list, first page: newest first over the seven agents",
        store::LIST_FIRST_SQL,
        &[
            Bind::TextList(all.clone()),
            Bind::OptText(None),
            Bind::Int(51),
        ],
    )
    .await;
    assert!(
        plan.contains("ss_agent_jobs_history_idx"),
        "the list uses the history index:\n{plan}"
    );
    assert!(!plan.contains("Seq Scan"), "{plan}");
    let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
    assert!(ms < time_bar, "list took {ms} ms (bar {time_bar} ms)");
    times.push(("list first page", ms));

    let (_, ms) = explain_bound(
        &mut tx,
        "list, a deep page by keyset cursor, one status",
        store::LIST_AFTER_SQL,
        &[
            Bind::TextList(all.clone()),
            Bind::OptText(Some("done".to_owned())),
            Bind::Int(51),
            Bind::Time(now - Duration::days(6)),
            Bind::Uuid(Uuid::nil()),
        ],
    )
    .await;
    let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
    assert!(
        ms < time_bar,
        "a deep list page took {ms} ms (bar {time_bar} ms)"
    );
    times.push(("list deep page", ms));

    let (_, ms) = explain_bound(
        &mut tx,
        "list, first page, status queued only (the rare status)",
        store::LIST_OPEN_FIRST_SQL,
        &[
            Bind::TextList(all.clone()),
            Bind::OptText(Some("queued".to_owned())),
            Bind::Int(51),
        ],
    )
    .await;
    let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
    assert!(
        ms < time_bar,
        "the rare status took {ms} ms (bar {time_bar} ms)"
    );
    times.push(("list rare status", ms));

    let (plan, ms) = explain_bound(
        &mut tx,
        "list, a later page by keyset cursor, status failed",
        store::LIST_OPEN_AFTER_SQL,
        &[
            Bind::TextList(all.clone()),
            Bind::OptText(Some("failed".to_owned())),
            Bind::Int(51),
            Bind::Time(now - Duration::days(6)),
            Bind::Uuid(Uuid::nil()),
        ],
    )
    .await;
    assert!(plan.contains("ss_agent_jobs_open_idx"), "{plan}");
    let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
    assert!(
        ms < time_bar,
        "a later page of failed took {ms} ms (bar {time_bar} ms)"
    );
    times.push(("list later page, rare status", ms));

    // The worst case of the list: a status almost nothing has. `failed` and `cancelled` have no
    // rows in this seed, so a plan that walks the agent's history to find them reads every job.
    for status in ["failed", "cancelled", "running", "claimed"] {
        let (plan, ms) = explain_bound(
            &mut tx,
            &format!("list, first page, status {status} (rare, worst case)"),
            store::LIST_OPEN_FIRST_SQL,
            &[
                Bind::TextList(all.clone()),
                Bind::OptText(Some(status.to_owned())),
                Bind::Int(51),
            ],
        )
        .await;
        // The not-done index, or for the in-flight statuses the lease index (the planner may
        // take either: both hold only the unfinished jobs, so both are a bounded range).
        let in_flight = matches!(status, "running" | "claimed");
        assert!(
            plan.contains("ss_agent_jobs_open_idx")
                || (in_flight && plan.contains("ss_agent_jobs_lease_idx")),
            "{status} reads only the unfinished jobs:\n{plan}"
        );
        assert!(!plan.contains("Seq Scan"), "{status}:\n{plan}");
        let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
        assert!(
            ms < time_bar,
            "the list at status {status} took {ms} ms (bar {time_bar} ms)"
        );
        times.push(("list rare status, worst case", ms));
    }

    let (plan, ms) = explain_bound(
        &mut tx,
        "lease sweep: running jobs whose lease ran out",
        store::EXPIRED_LEASES_SQL,
        &[Bind::Time(now + Duration::hours(1)), Bind::Int(100)],
    )
    .await;
    assert!(
        plan.contains("ss_agent_jobs_lease_idx"),
        "the sweep uses the lease index:\n{plan}"
    );
    let time_bar = crate::ss::perf_bar::time_bar_ms(100.0);
    assert!(ms < time_bar, "the sweep took {ms} ms (bar {time_bar} ms)");
    times.push(("lease sweep (every running job expired)", ms));

    let (_, ms) = explain_bound(
        &mut tx,
        "waiting: queued jobs per agent",
        store::WAITING_SQL,
        &[Bind::TextList(homed.clone())],
    )
    .await;
    let time_bar = crate::ss::perf_bar::time_bar_ms(20.0);
    assert!(ms < time_bar, "waiting took {ms} ms (bar {time_bar} ms)");
    times.push(("waiting", ms));
    tx.rollback().await.expect("rollback");
    drop(conn);

    // End to end: the routes, a debug build, the restricted role. No assertion tighter than a
    // second: the statements above carry the budget, this proves the route adds nothing big.
    // The seeded history holds far more than the cap for today: the claim answers 204 and pauses.
    let started = std::time::Instant::now();
    let (status, _) = f.claim().await;
    let capped_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(status, 204, "the seeded day is over the cap");
    sqlx::query("UPDATE ss_agents SET daily_job_cap = 100000")
        .execute(&f.db.owner)
        .await
        .expect("raise the cap");
    let started = std::time::Instant::now();
    let (status, body) = f.claim().await;
    let claim_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(status, 200, "{body}");
    let started = std::time::Instant::now();
    let (status, body) = f
        .call(
            "GET",
            "/api/ss/jobs?limit=50",
            Some(&f.mac_device),
            None,
            None,
        )
        .await;
    let list_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(status, 200);
    assert_eq!(body["jobs"].as_array().expect("jobs").len(), 50);
    let time_bar = crate::ss::perf_bar::time_bar_ms(1000.0);
    assert!(
        claim_ms < time_bar && list_ms < time_bar && capped_ms < time_bar,
        "claim {claim_ms} ms, at cap {capped_ms} ms, list {list_ms} ms (bar {time_bar} ms)"
    );

    eprintln!("==== execution times at 1,000,000 jobs");
    for (name, ms) in &times {
        eprintln!("{ms:>9.3} ms  {name}");
    }
    eprintln!("{capped_ms:>9.3} ms  POST /api/ss/jobs/claim at the cap, end to end (debug build)");
    eprintln!("{claim_ms:>9.3} ms  POST /api/ss/jobs/claim, a job given, end to end (debug build, cap 100000)");
    eprintln!("{list_ms:>9.3} ms  GET /api/ss/jobs?limit=50 end to end (debug build)");
}
