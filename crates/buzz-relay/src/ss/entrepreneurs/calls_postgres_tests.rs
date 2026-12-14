//! Postgres backed proofs for the call list (`calls.rs`): the sweep, who gets a call, the brief
//! and the number, results and their effects, call backs, trial calls, the owner's tap and the
//! plans of the queries at ten times the size.
//!
//! Every test builds the real router over a fresh database, the recording fake ports and a
//! movable clock, so a refusal comes from the code under test and not from the test. No Redis is
//! needed: the sign-in is not exercised, a session is made straight in the table.
//!
//! Run with `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`:
//! `cargo nextest run -p buzz-relay -E 'test(/calls/)' --run-ignored all`.
//!
//! [`Harness`] is shared with the chat tests (`chat_postgres_tests.rs`).

use std::sync::{Arc, Mutex};

use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::Method;
use axum::Router;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use buzz_core::ss::clock::Clock;
use buzz_core::ss::roles::Role;
use buzz_core::ss_entrepreneurs::call_rules::{Business, Reason};
use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

use super::auth::{self, TeamAuth};
use super::calls::{self, Opened, SweepReport};
use super::ports::{
    Fakes, NeedsCall, PayLinkCall, PipelineCall, Ports, QuietBusiness, StopListCall, ThreadsCall,
};
use super::EntrepreneurState;
use crate::ss::permission::CurrentAdmin;
use crate::ss::test_support::TestDb;

pub(super) const TEAM_HOST: &str = "team.example.test";
pub(super) const TEAM_ORIGIN: &str = "https://team.example.test";
/// Corner Bakery's owner, the board's 555 number, as a WhatsApp id.
pub(super) const OWNER_WA: &str = "27825550171";

/// A clock a test moves by hand.
pub(super) struct TestClock(Mutex<DateTime<Utc>>);

impl TestClock {
    pub(super) fn advance(&self, by: Duration) {
        *self.0.lock().expect("clock") += by;
    }
}

impl Clock for TestClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().expect("clock")
    }
}

/// What a request got back.
pub(super) struct Answer {
    pub(super) status: u16,
    pub(super) body: Value,
    pub(super) text: String,
}

impl Answer {
    pub(super) fn error(&self) -> &str {
        self.body["error"].as_str().unwrap_or_default()
    }
}

/// Wednesday 9 December 2026, 12:00 in Johannesburg.
fn start() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 9, 10, 0, 0)
        .single()
        .expect("a time")
}

pub(super) struct Harness {
    pub(super) db: TestDb,
    pub(super) state: EntrepreneurState,
    pub(super) fakes: Fakes,
    pub(super) clock: Arc<TestClock>,
    router: Router,
    next: Mutex<u32>,
}

impl Harness {
    pub(super) async fn new() -> Self {
        let db = TestDb::new().await;
        // The pool connects only when asked: nothing here signs in through Redis.
        let redis = deadpool_redis::Config::from_url("redis://127.0.0.1:1")
            .create_pool(Some(deadpool_redis::Runtime::Tokio1))
            .expect("a redis pool that has not connected");
        let team = Arc::new(TeamAuth::new(
            redis,
            rand::random::<[u8; 32]>(),
            TEAM_HOST,
            false,
        ));
        let (ports, fakes) = Ports::fakes();
        let clock = Arc::new(TestClock(Mutex::new(start())));
        let state = EntrepreneurState::new(db.app.clone(), ports, clock.clone());
        let router = auth::with_team(super::routes(), team).with_state(state.clone());
        Self {
            db,
            state,
            fakes,
            clock,
            router,
            next: Mutex::new(0),
        }
    }

    pub(super) fn now(&self) -> DateTime<Utc> {
        self.clock.now()
    }

    fn number(&self) -> u32 {
        let mut next = self.next.lock().expect("counter");
        *next += 1;
        *next
    }

    /// A person with a cell of their own, working every day (office hours).
    pub(super) async fn person(&self, name: &str, status: &str) -> Uuid {
        self.person_on(name, status, &[1, 2, 3, 4, 5, 6, 7]).await
    }

    pub(super) async fn person_on(&self, name: &str, status: &str, work_days: &[i16]) -> Uuid {
        let n = self.number();
        sqlx::query_scalar(
            "INSERT INTO ss_entrepreneurs (name, cell, status, area, work_days) \
             VALUES ($1, '+2773555' || lpad($2::text, 4, '0'), $3, 'Tembisa', $4) RETURNING id",
        )
        .bind(name)
        .bind(i32::try_from(n).expect("small"))
        .bind(status)
        .bind(work_days)
        .fetch_one(&self.db.owner)
        .await
        .expect("insert the entrepreneur")
    }

    /// A business with an owner on WhatsApp.
    pub(super) async fn business(
        &self,
        name: &str,
        contact: &str,
        wa_id: &str,
        stage: &str,
    ) -> Uuid {
        let n = self.number();
        sqlx::query_scalar(
            "INSERT INTO ss_businesses (name, contact_name, wa_id, dedupe_key, source, stage, \
                                        accepted_at, stage_changed_at, location, language) \
             VALUES ($1, $2, $3, 'calls-test-' || $4::text, 'manual', $5, now(), now(), \
                     'Tembisa', 'en') RETURNING id",
        )
        .bind(name)
        .bind(contact)
        .bind(wa_id)
        .bind(i32::try_from(n).expect("small"))
        .bind(stage)
        .fetch_one(&self.db.owner)
        .await
        .expect("insert the business")
    }

    /// Corner Bakery, offer sent.
    pub(super) async fn bakery(&self) -> Uuid {
        self.business("Corner Bakery", "Ma Dlamini", OWNER_WA, "offer_sent")
            .await
    }

    /// Another business with its own number.
    pub(super) async fn other_business(&self, name: &str) -> Uuid {
        let n = self.number();
        self.business(name, "Sipho Dube", &format!("2782555{n:04}"), "offer_sent")
            .await
    }

    /// A signed-in session for `person` at the clock's time: the cookie token.
    pub(super) async fn token(&self, person: Uuid) -> String {
        let token = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
        let now = self.now();
        sqlx::query(
            "INSERT INTO ss_team_sessions (entrepreneur_id, token_hash, last_seen_at, expires_at, created_at) \
             VALUES ($1, $2, $3, $4, $3)",
        )
        .bind(person)
        .bind(Sha256::digest(token.as_bytes()).to_vec())
        .bind(now)
        .bind(now + Duration::days(30))
        .execute(&self.db.owner)
        .await
        .expect("a session");
        token
    }

    /// Tell the fake pipeline these businesses went quiet, each with its offer sent at the time
    /// given.
    pub(super) fn quiet(&self, businesses: &[(Uuid, DateTime<Utc>)]) {
        self.fakes.pipeline_facts.set_quiet(
            businesses
                .iter()
                .map(|(id, sent)| QuietBusiness {
                    business_id: *id,
                    reason: Reason::OfferIgnored,
                    timeline: Business {
                        offer_sent_at: Some(*sent),
                        ..Business::default()
                    },
                })
                .collect(),
        );
    }

    /// The first call of a business, made the way the sweep makes it: offer sent three days ago.
    pub(super) async fn call_for(&self, business: Uuid) -> Uuid {
        self.quiet(&[(business, self.now() - Duration::hours(72))]);
        self.sweep().await;
        self.call_id(business).await
    }

    pub(super) async fn sweep(&self) -> SweepReport {
        calls::sweep(&self.state).await.expect("the sweep runs")
    }

    pub(super) async fn call_id(&self, business: Uuid) -> Uuid {
        sqlx::query_scalar(
            "SELECT id FROM ss_calls WHERE business_id = $1 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(business)
        .fetch_one(&self.db.owner)
        .await
        .expect("the business has a call")
    }

    pub(super) async fn send(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        token: Option<&str>,
    ) -> Answer {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header("origin", TEAM_ORIGIN);
        if let Some(token) = token {
            request = request.header("cookie", format!("ss_team={token}"));
        }
        let body = match body {
            Some(value) => {
                request = request.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        self.answer(request.body(body).expect("request")).await
    }

    async fn answer(&self, request: Request) -> Answer {
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("the router answers");
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), 1 << 22).await.expect("body");
        Answer {
            status,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            text: String::from_utf8_lossy(&bytes).into_owned(),
        }
    }

    pub(super) async fn get(&self, token: &str, uri: &str) -> Answer {
        self.send(Method::GET, uri, None, Some(token)).await
    }

    pub(super) async fn post(&self, token: &str, uri: &str, body: Value) -> Answer {
        self.send(Method::POST, uri, Some(body), Some(token)).await
    }

    /// The share-out, as an admin of `role` (none: nobody signed in).
    async fn share_out(&self, role: Option<Role>, body: Option<Value>) -> Answer {
        let mut request = Request::builder()
            .method(Method::POST)
            .uri("/api/ss/entrepreneurs/calls/share-out");
        if let Some(role) = role {
            request = request.extension(CurrentAdmin {
                id: self.db.owner_admin,
                role,
                device_pubkey: "0".repeat(64),
            });
        }
        let body = match body {
            Some(value) => {
                request = request.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        self.answer(request.body(body).expect("request")).await
    }

    pub(super) async fn count(&self, sql: &str, id: Uuid) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_owned()))
            .bind(id)
            .fetch_one(&self.db.owner)
            .await
            .expect("count")
    }

    async fn reveals(&self, call: Uuid) -> Vec<Value> {
        sqlx::query_scalar(
            "SELECT detail FROM audit_log WHERE action = 'number.revealed' AND target_id = $1 \
             ORDER BY seq",
        )
        .bind(call.to_string())
        .fetch_all(&self.db.owner)
        .await
        .expect("reveal lines")
    }

    async fn state_of(&self, call: Uuid) -> (String, Option<Uuid>, i32) {
        sqlx::query_as("SELECT state, entrepreneur_id, tries_used FROM ss_calls WHERE id = $1")
            .bind(call)
            .fetch_one(&self.db.owner)
            .await
            .expect("the call")
    }
}

fn utc(h: u32, m: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 9, h, m, 0)
        .single()
        .expect("a time")
}

/// No digit run of seven or more anywhere in a body, apart from ids and times, and no key that
/// holds a number.
fn assert_no_number(value: &Value, path: &str) {
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                let lower = key.to_ascii_lowercase();
                assert!(
                    !["cell", "wa_id", "waid", "phone", "tel", "number"].contains(&lower.as_str()),
                    "{path}.{key} looks like a number field"
                );
                assert_no_number(inner, &format!("{path}.{key}"));
            }
        }
        Value::Array(items) => items
            .iter()
            .enumerate()
            .for_each(|(n, inner)| assert_no_number(inner, &format!("{path}[{n}]"))),
        Value::String(text) => {
            if Uuid::parse_str(text).is_ok() || DateTime::parse_from_rfc3339(text).is_ok() {
                return;
            }
            let longest = text
                .split(|c: char| !c.is_ascii_digit())
                .map(str::len)
                .max()
                .unwrap_or(0);
            assert!(
                longest < 7,
                "{path} holds a run of {longest} digits: {text}"
            );
            assert!(!text.contains("825550171"), "{path} holds the number");
        }
        Value::Number(n) => {
            assert!(n.to_string().len() < 7, "{path} is a long number: {n}");
        }
        _ => {}
    }
}

// ---- the sweep ------------------------------------------------------------------------------

/// Guard: one open call per business and the rule of one sweep call per business and reason, so
/// two sweeps at once, or two relay machines, leave one row, one brief job and one participant.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_sweep_creates_a_call_at_72h_once() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let bakery = h.bakery().await;
    h.quiet(&[(bakery, h.now() - Duration::hours(72))]);

    let (a, b, c) = tokio::join!(h.sweep(), h.sweep(), h.sweep());
    h.sweep().await;

    assert_eq!(
        h.count(
            "SELECT count(*) FROM ss_calls WHERE business_id = $1",
            bakery
        )
        .await,
        1
    );
    assert_eq!(a.opened + b.opened + c.opened, 1);
    let call = h.call_id(bakery).await;
    let (state, person, tries) = h.state_of(call).await;
    assert_eq!((state.as_str(), person, tries), ("to_call", Some(nandi), 0));
    assert_eq!(h.fakes.jobs.calls.len(), 1, "one brief job");
    let added = h
        .fakes
        .threads
        .calls
        .calls()
        .into_iter()
        .filter(|c| matches!(c, ThreadsCall::AddParticipant { .. }))
        .count();
    assert_eq!(added, 1, "one participant");
    let reason: String = sqlx::query_scalar("SELECT reason FROM ss_calls WHERE id = $1")
        .bind(call)
        .fetch_one(&h.db.owner)
        .await
        .expect("reason");
    assert_eq!(reason, "offer_ignored");
}

/// Guard: the sweep applies `call_rules::due` on the clock's time itself, so a port that answers
/// early changes nothing, and moving the clock moves the sweep.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_sweep_follows_the_test_clock() {
    let h = Harness::new().await;
    h.person("Nandi P.", "active").await;
    let bakery = h.bakery().await;
    let sent = h.now();
    h.quiet(&[(bakery, sent)]);

    h.clock.advance(Duration::hours(71) + Duration::minutes(59));
    let early = h.sweep().await;
    assert_eq!(early.opened, 0);
    assert_eq!(
        h.count(
            "SELECT count(*) FROM ss_calls WHERE business_id = $1",
            bakery
        )
        .await,
        0,
        "at 71h59m there is no call"
    );

    h.clock.advance(Duration::minutes(1));
    let on_time = h.sweep().await;
    assert_eq!(on_time.opened, 1);
    assert_eq!(
        h.count(
            "SELECT count(*) FROM ss_calls WHERE business_id = $1",
            bakery
        )
        .await,
        1,
        "at 72h there is one"
    );
}

/// Guard: a call that is over is not made again for the same reason, however long the business
/// stays quiet.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_sweep_does_not_call_again_when_the_call_is_over() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let bakery = h.bakery().await;
    let call = h.call_for(bakery).await;
    let token = h.token(nandi).await;
    let said = h
        .post(
            &token,
            &format!("/api/ss/team/calls/{call}/result"),
            json!({"result": "will_pay"}),
        )
        .await;
    assert_eq!(said.status, 200, "{}", said.text);

    h.clock.advance(Duration::days(10));
    let again = h.sweep().await;
    assert_eq!(again.opened, 0);
    assert_eq!(
        h.count(
            "SELECT count(*) FROM ss_calls WHERE business_id = $1",
            bakery
        )
        .await,
        1
    );
}

/// Guard: when every business of a full page of quiet ones already has a call, the sweep asks for
/// more, so newer quiet businesses are not hidden behind old ones.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_sweep_reaches_past_a_page_of_businesses_that_already_have_calls() {
    let h = Harness::new().await;
    h.person("Nandi P.", "active").await;
    let sent = h.now() - Duration::hours(80);
    let mut quiet = Vec::new();
    // 500 old quiet businesses whose calls are over, then one new one.
    let old: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO ss_businesses (name, dedupe_key, source, stage) \
         SELECT 'Old ' || g, 'old-' || g, 'manual', 'offer_sent' FROM generate_series(1, 500) g \
         RETURNING id",
    )
    .fetch_all(&h.db.owner)
    .await
    .expect("old businesses");
    sqlx::query(
        "INSERT INTO ss_calls (business_id, reason, state, entrepreneur_id, closed_at, created_at) \
         SELECT b, 'offer_ignored', 'done', (SELECT id FROM ss_entrepreneurs LIMIT 1), now(), now() \
         FROM unnest($1::uuid[]) b",
    )
    .bind(&old)
    .execute(&h.db.owner)
    .await
    .expect("old calls");
    quiet.extend(old.iter().map(|id| (*id, sent)));
    let fresh = h.bakery().await;
    quiet.push((fresh, sent));
    h.quiet(&quiet);

    let report = h.sweep().await;
    assert_eq!(report.opened, 1, "the new business was reached");
    assert_eq!(
        h.count(
            "SELECT count(*) FROM ss_calls WHERE business_id = $1",
            fresh
        )
        .await,
        1
    );
}

// ---- who gets the call ----------------------------------------------------------------------

/// Guard: `call_rules::pick` through the sweep: a person on a break and a person outside their
/// hours are skipped, and the call goes to the one who is free.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_go_to_the_right_person() {
    let h = Harness::new().await;
    let _on_break = h.person("Ona B.", "on_break").await;
    // Mondays only: the clock is a Wednesday.
    let _outside = h.person_on("Pule O.", "active", &[1]).await;
    let free = h.person("Zinhle F.", "active").await;
    let bakery = h.bakery().await;

    let call = h.call_for(bakery).await;
    let (state, person, _) = h.state_of(call).await;
    assert_eq!((state.as_str(), person), ("to_call", Some(free)));
}

/// Guard: nobody free means the call waits, and the admin's share-out gives it to somebody who is
/// active even outside their hours, never to somebody on a break; a person who cannot take calls
/// is a 409; the role is checked.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_wait_unassigned_until_the_share_out_answers_them() {
    let h = Harness::new().await;
    let on_break = h.person("Ona B.", "on_break").await;
    let outside = h.person_on("Pule O.", "active", &[1]).await;
    let bakery = h.bakery().await;

    let call = h.call_for(bakery).await;
    let (state, person, _) = h.state_of(call).await;
    assert_eq!((state.as_str(), person), ("waiting_unassigned", None));
    // Another sweep does not change that: Pule is outside their hours.
    h.sweep().await;
    assert_eq!(h.state_of(call).await.0, "waiting_unassigned");

    let nobody = h.share_out(None, None).await;
    assert_eq!(nobody.status, 401);
    let money = h.share_out(Some(Role::SeeMoney), None).await;
    assert_eq!(money.status, 403);
    let break_only = h
        .share_out(
            Some(Role::RunTheDay),
            Some(json!({"entrepreneurId": on_break})),
        )
        .await;
    assert_eq!(
        (break_only.status, break_only.error()),
        (409, "not_available")
    );
    assert_eq!(h.state_of(call).await.0, "waiting_unassigned");

    let shared = h.share_out(Some(Role::RunTheDay), None).await;
    assert_eq!(shared.status, 200, "{}", shared.text);
    assert_eq!(shared.body["given"], 1);
    let (state, person, _) = h.state_of(call).await;
    assert_eq!((state.as_str(), person), ("to_call", Some(outside)));
    let line = h.db.last_activity().await;
    assert_eq!(line.action, "calls.shared_out");
    assert_eq!(line.details["given"], 1);
    // Nothing left to give: the second share-out gives none.
    let again = h.share_out(Some(Role::Everything), None).await;
    assert_eq!(again.body["given"], 0);
}

/// Guard: people on trial take trial calls first (two waiting at most, five in all), the rest go to
/// active people.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_trial_people_get_at_most_two_waiting_trial_calls() {
    let h = Harness::new().await;
    let tariq = h.person("Tariq T.", "trial").await;
    let zinhle = h.person("Zinhle F.", "active").await;
    let mut quiet = Vec::new();
    let mut ids = Vec::new();
    for n in 0..3 {
        let id = h.other_business(&format!("Shop {n}")).await;
        quiet.push((id, h.now() - Duration::hours(72)));
        ids.push(id);
    }
    h.quiet(&quiet);
    h.sweep().await;

    let mut by_person = Vec::new();
    for id in &ids {
        let (person, trial_no, is_trial): (Option<Uuid>, Option<i32>, bool) = sqlx::query_as(
            "SELECT entrepreneur_id, trial_no, is_trial FROM ss_calls WHERE business_id = $1",
        )
        .bind(id)
        .fetch_one(&h.db.owner)
        .await
        .expect("a call");
        by_person.push((person, trial_no, is_trial));
    }
    by_person.sort_by_key(|(_, trial_no, _)| *trial_no);
    // Two trial calls to Tariq, numbered 1 and 2, and the third to Zinhle as an ordinary call.
    assert_eq!(
        by_person
            .iter()
            .filter(|(p, _, t)| *p == Some(tariq) && *t)
            .count(),
        2
    );
    assert!(by_person.contains(&(Some(tariq), Some(1), true)));
    assert!(by_person.contains(&(Some(tariq), Some(2), true)));
    assert!(by_person.contains(&(Some(zinhle), None, false)));
}

/// Guard: a person on trial is judged on five recorded calls: the fifth raises one Needs item, the
/// fourth none, `GET /trial` counts them, and no sixth trial call is given.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_the_fifth_trial_call_raises_a_needs_item() {
    let h = Harness::new().await;
    let tariq = h.person("Tariq T.", "trial").await;
    let token = h.token(tariq).await;
    let mut quiet = Vec::new();
    for n in 1..=6 {
        let id = h.other_business(&format!("Shop {n}")).await;
        quiet.push((id, h.now() - Duration::hours(72)));
        h.quiet(&quiet);
        h.sweep().await;
        if n == 6 {
            // Tariq has had five trial calls: the sixth waits for somebody else.
            let state: (String, Option<Uuid>) = sqlx::query_as(
                "SELECT state, entrepreneur_id FROM ss_calls WHERE business_id = $1",
            )
            .bind(id)
            .fetch_one(&h.db.owner)
            .await
            .expect("sixth call");
            assert_eq!(state, ("waiting_unassigned".to_owned(), None));
            break;
        }
        let call = h.call_id(id).await;
        let said = h
            .post(
                &token,
                &format!("/api/ss/team/calls/{call}/result"),
                json!({"result": "will_pay"}),
            )
            .await;
        assert_eq!(said.status, 200, "{}", said.text);
        assert_eq!(said.body["trialDone"], n == 5, "after call {n}");
        if n == 3 {
            let trial = h.get(&token, "/api/ss/team/trial").await;
            assert_eq!(trial.status, 200);
            assert_eq!(
                (trial.body["done"].clone(), trial.body["of"].clone()),
                (json!(3), json!(5))
            );
            assert!(
                trial.body.get("waiting").is_none(),
                "GET /trial answers {{done, of}} and nothing else: {}",
                trial.text
            );
        }
        let raised = h
            .fakes
            .needs
            .calls
            .calls()
            .into_iter()
            .filter(|c| {
                matches!(c, NeedsCall::Raise { kind, subject_id, .. }
                if kind == "entrepreneur_trial_done" && *subject_id == tariq)
            })
            .count();
        assert_eq!(raised, usize::from(n == 5), "after call {n}");
    }
}

// ---- the brief and the number ---------------------------------------------------------------

/// Guard: the brief holds no number and no field for one, `/dial` is the one place it appears, one
/// `number.revealed` line per call and day, and the start time does not move with a second tap.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_brief_never_contains_the_phone_number() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let bakery = h.bakery().await;
    let call = h.call_for(bakery).await;
    let token = h.token(nandi).await;
    h.fakes.pipeline_facts.set_timeline(
        bakery,
        Business {
            offer_sent_at: Some(h.now() - Duration::hours(72)),
            ..Business::default()
        },
    );

    let brief = h.get(&token, &format!("/api/ss/team/calls/{call}")).await;
    assert_eq!(brief.status, 200, "{}", brief.text);
    assert_no_number(&brief.body, "$");
    assert_eq!(brief.body["business"]["name"], "Corner Bakery");
    assert_eq!(brief.body["owner"]["firstName"], "Ma");
    assert_eq!(brief.body["tag"], "Offer ignored");
    assert_eq!(
        brief.body["earn"],
        json!({"kind": "up_to", "cents": 10_000})
    );
    assert_eq!(brief.body["triesUsed"], 0);
    assert_eq!(brief.body["triesOf"], 3);
    assert_eq!(brief.body["say"], json!([]));
    assert_eq!(brief.body["timeline"][0]["kind"], "offer_sent");
    assert!(!brief.text.contains("825550171"));

    let first = h
        .post(
            &token,
            &format!("/api/ss/team/calls/{call}/dial"),
            json!({}),
        )
        .await;
    assert_eq!(first.status, 200, "{}", first.text);
    assert_eq!(first.body["tel"], "tel:+27825550171");
    let started = first.body["startedAt"].clone();
    h.clock.advance(Duration::minutes(3));
    let second = h
        .post(
            &token,
            &format!("/api/ss/team/calls/{call}/dial"),
            json!({}),
        )
        .await;
    assert_eq!(second.body["tel"], "tel:+27825550171");
    assert_eq!(second.body["startedAt"], started, "the start time stays");
    assert_eq!(h.reveals(call).await.len(), 1, "one line a day");

    // The next day: a new line, the same start of this try.
    h.clock.advance(Duration::days(1));
    let third = h
        .post(
            &token,
            &format!("/api/ss/team/calls/{call}/dial"),
            json!({}),
        )
        .await;
    assert_eq!(third.body["startedAt"], started);
    let lines = h.reveals(call).await;
    assert_eq!(lines.len(), 2);
    for line in &lines {
        assert_no_number(line, "$line");
    }
    let last = h.db.last_activity().await;
    assert_eq!(
        (
            last.action.as_str(),
            last.actor_kind.as_str(),
            last.actor_id
        ),
        ("number.revealed", "person", Some(nandi.to_string()))
    );
}

/// Guard: a try that spans more than three days keeps its first reveal: the start time does not
/// move, the day line still lands once a day, and the attempt records the first start. The
/// activity lines are backdated four days (their `created_at` is the database wall clock, which
/// this test moves by editing the row as an operator passage of time would), and the injected
/// clock advances the same four days.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_reveal_survives_a_try_spanning_more_than_three_days() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let bakery = h.bakery().await;
    let call = h.call_for(bakery).await;
    let token = h.token(nandi).await;

    let first = h
        .post(
            &token,
            &format!("/api/ss/team/calls/{call}/dial"),
            json!({}),
        )
        .await;
    assert_eq!(first.status, 200, "{}", first.text);
    let started = first.body["startedAt"].clone();
    assert_eq!(h.reveals(call).await.len(), 1);

    // Four days pass, on the injected clock and on the database wall clock that stamps the
    // activity lines.
    h.clock.advance(Duration::days(4));
    sqlx::raw_sql("ALTER TABLE audit_log DISABLE TRIGGER audit_log_append_only_rows")
        .execute(&h.db.owner)
        .await
        .expect("pause the append-only guard for the backdate");
    sqlx::query(
        "UPDATE audit_log SET created_at = created_at - interval '4 days' \
         WHERE action = 'number.revealed' AND target_id = $1",
    )
    .bind(call.to_string())
    .execute(&h.db.owner)
    .await
    .expect("backdate the reveal lines by the four days that passed");
    sqlx::raw_sql("ALTER TABLE audit_log ENABLE TRIGGER audit_log_append_only_rows")
        .execute(&h.db.owner)
        .await
        .expect("the append-only guard back on");

    let again = h
        .post(
            &token,
            &format!("/api/ss/team/calls/{call}/dial"),
            json!({}),
        )
        .await;
    assert_eq!(again.status, 200, "{}", again.text);
    assert_eq!(
        again.body["startedAt"], started,
        "the first reveal of the try is still found past three days"
    );
    assert_eq!(
        h.reveals(call).await.len(),
        2,
        "one line for the new day, on top of the first day's"
    );

    // And the attempt this try records carries the first start, not the later dial.
    let recorded = h
        .post(
            &token,
            &format!("/api/ss/team/calls/{call}/result"),
            json!({"result": "no_answer"}),
        )
        .await;
    assert_eq!(recorded.status, 200, "{}", recorded.text);
    let call_started_at: Option<DateTime<Utc>> = sqlx::query_scalar(
        "SELECT call_started_at FROM ss_call_attempts WHERE call_id = $1 ORDER BY try_no DESC LIMIT 1",
    )
    .bind(call)
    .fetch_one(&h.db.owner)
    .await
    .expect("attempt");
    let started_at = DateTime::parse_from_rfc3339(started.as_str().expect("startedAt"))
        .expect("startedAt parses")
        .with_timezone(&Utc);
    assert_eq!(call_started_at, Some(started_at));
}

/// Guard: an empty `state=` is the default tab, like an empty `cursor=` is the first page.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_list_empty_state_is_the_default_tab() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let bakery = h.bakery().await;
    h.call_for(bakery).await;
    let token = h.token(nandi).await;

    let empty = h.get(&token, "/api/ss/team/calls?state=&cursor=").await;
    assert_eq!(empty.status, 200, "{}", empty.text);
    assert_eq!(empty.body["calls"].as_array().expect("calls").len(), 1);
    assert_eq!(empty.body["counts"]["toCall"], 1);
}

/// Guard: a call that is not theirs is a 404 on every route, never a 403, and nothing happens.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_someone_elses_call_is_a_404() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let thabo = h.person("Thabo M.", "active").await;
    let bakery = h.bakery().await;
    // Either active person may hold the call (the pick breaks ties on the lowest id, which the
    // database hands out at random); the other one asks for it.
    let call = h.call_for(bakery).await;
    let holder = h.state_of(call).await.1;
    assert!(
        holder == Some(nandi) || holder == Some(thabo),
        "one of the two active people holds the call"
    );
    let stranger_person = if holder == Some(nandi) { thabo } else { nandi };
    let stranger = h.token(stranger_person).await;

    for (method, uri, body) in [
        (Method::GET, format!("/api/ss/team/calls/{call}"), None),
        (
            Method::POST,
            format!("/api/ss/team/calls/{call}/dial"),
            Some(json!({})),
        ),
        (
            Method::POST,
            format!("/api/ss/team/calls/{call}/result"),
            Some(json!({"result": "will_pay"})),
        ),
        (
            Method::GET,
            format!("/api/ss/team/calls/{}", Uuid::new_v4()),
            None,
        ),
    ] {
        let answer = h.send(method, &uri, body, Some(&stranger)).await;
        assert_eq!((answer.status, answer.error()), (404, "not_found"), "{uri}");
    }
    assert_eq!(h.reveals(call).await.len(), 0);
    assert!(h.fakes.pay_link.calls.is_empty());
    // His own list does not show it either.
    let list = h.get(&stranger, "/api/ss/team/calls").await;
    assert_eq!(list.body["calls"], json!([]));
    assert_eq!(
        list.body["counts"],
        json!({"toCall": 0, "callBacks": 0, "done": 0})
    );
}

/// Guard: the routes need a person who is signed in and on trial or active.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_need_a_signed_in_person_who_can_take_calls() {
    let h = Harness::new().await;
    let waiting = h.person("Wanda W.", "waiting").await;
    let nobody = h.send(Method::GET, "/api/ss/team/calls", None, None).await;
    assert_eq!(nobody.status, 401);
    let token = h.token(waiting).await;
    let not_yet = h.get(&token, "/api/ss/team/calls").await;
    assert_eq!((not_yet.status, not_yet.error()), (403, "not_yet"));
    let bad_origin = h
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(format!("/api/ss/team/calls/{}/dial", Uuid::new_v4()))
                .header("cookie", format!("ss_team={token}"))
                .header("origin", "https://elsewhere.example.test")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("answer");
    assert_eq!(bad_origin.status().as_u16(), 403);
}

// ---- results --------------------------------------------------------------------------------

/// Guard: `will_pay` sends the link once through the port, writes the attempt with the time the
/// call started and the time the link went, repeats it as a 409 with no second send, and a port
/// that fails leaves nothing recorded so the same result can be sent again.
#[tokio::test]
#[ignore = "requires Postgres"]
#[allow(clippy::type_complexity)]
async fn calls_will_pay_sends_the_link_once() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let bakery = h.bakery().await;
    let call = h.call_for(bakery).await;
    let token = h.token(nandi).await;
    let uri = format!("/api/ss/team/calls/{call}/result");
    let sent_at = h.now() + Duration::seconds(5);
    h.fakes.pay_link.set_sent_at(sent_at);

    let dialled = h
        .post(
            &token,
            &format!("/api/ss/team/calls/{call}/dial"),
            json!({}),
        )
        .await;
    let started = dialled.body["startedAt"]
        .as_str()
        .expect("start")
        .to_owned();
    h.clock.advance(Duration::minutes(4));

    // The link service is down: nothing is recorded.
    h.fakes.pay_link.calls.fail_with("down");
    let down = h.post(&token, &uri, json!({"result": "will_pay"})).await;
    assert_eq!((down.status, down.error()), (503, "try_again"));
    assert_eq!(h.state_of(call).await.0, "to_call");
    assert_eq!(
        h.count(
            "SELECT count(*) FROM ss_call_attempts WHERE call_id = $1",
            call
        )
        .await,
        0
    );
    h.fakes.pay_link.calls.recover();

    let said = h.post(&token, &uri, json!({"result": "will_pay"})).await;
    assert_eq!(said.status, 200, "{}", said.text);
    assert_eq!(said.body["call"]["state"], "done");
    let repeated = h.post(&token, &uri, json!({"result": "will_pay"})).await;
    assert_eq!((repeated.status, repeated.error()), (409, "already_closed"));
    assert_eq!(repeated.body["result"], "will_pay");

    // The two tries (one refused by the port, one sent) and no more.
    let sends = h.fakes.pay_link.calls.calls();
    assert_eq!(sends.len(), 2);
    assert_eq!(
        sends[1],
        PayLinkCall {
            business_id: bakery,
            by_entrepreneur: nandi
        }
    );
    let (result, call_started, link_sent, recorded): (
        String,
        Option<DateTime<Utc>>,
        Option<DateTime<Utc>>,
        DateTime<Utc>,
    ) = sqlx::query_as(
        "SELECT result, call_started_at, link_sent_at, recorded_at FROM ss_call_attempts WHERE call_id = $1",
    )
    .bind(call)
    .fetch_one(&h.db.owner)
    .await
    .expect("one attempt");
    assert_eq!(result, "will_pay");
    assert_eq!(
        call_started.map(|t| t.to_rfc3339()).as_deref(),
        DateTime::parse_from_rfc3339(&started)
            .ok()
            .map(|t| t.to_rfc3339())
            .as_deref()
    );
    assert_eq!(link_sent, Some(sent_at));
    assert_eq!(recorded, h.now());
    let line = h.db.last_activity().await;
    assert_eq!(line.action, "call.recorded");
    assert_eq!(line.details["result"], "will_pay");
    assert_no_number(&line.details, "$line");
}

/// Guard: `not_interested` puts the number on the stop list and marks the lead lost; `wants_change`
/// needs a note and asks for the change once; a call back needs a time that has not passed.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_result_effects() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let token = h.token(nandi).await;

    // not_interested
    let bakery = h.bakery().await;
    let call = h.call_for(bakery).await;
    let said = h
        .post(
            &token,
            &format!("/api/ss/team/calls/{call}/result"),
            json!({"result": "not_interested", "note": "has a site"}),
        )
        .await;
    assert_eq!(said.status, 200, "{}", said.text);
    assert_eq!(said.body["call"]["state"], "done");
    assert_eq!(
        h.fakes.stop_list.calls.calls(),
        vec![StopListCall::Add {
            cell: OWNER_WA.to_owned(),
            reason: "not interested on a call".to_owned()
        }]
    );
    assert!(matches!(
        h.fakes.pipeline.calls.calls().as_slice(),
        [PipelineCall::MarkLost { business_id, .. }] if *business_id == bakery
    ));
    let (closed, reason): (Option<DateTime<Utc>>, Option<String>) =
        sqlx::query_as("SELECT closed_at, close_reason FROM ss_calls WHERE id = $1")
            .bind(call)
            .fetch_one(&h.db.owner)
            .await
            .expect("call");
    assert_eq!(
        (closed, reason.as_deref()),
        (Some(h.now()), Some("not_interested"))
    );

    // wants_change
    let salon = h.other_business("Nomsa Beauty").await;
    let call = h.call_for(salon).await;
    let uri = format!("/api/ss/team/calls/{call}/result");
    let no_note = h
        .post(&token, &uri, json!({"result": "wants_change"}))
        .await;
    assert_eq!((no_note.status, no_note.error()), (422, "note_needed"));
    assert!(h.fakes.change_requests.calls.is_empty());
    let with_note = h
        .post(
            &token,
            &uri,
            json!({"result": "wants_change", "note": "new opening hours"}),
        )
        .await;
    assert_eq!(with_note.status, 200, "{}", with_note.text);
    let requests = h.fakes.change_requests.calls.calls();
    assert_eq!(requests.len(), 1);
    assert_eq!(
        (
            requests[0].business_id,
            requests[0].note.as_str(),
            requests[0].via_entrepreneur
        ),
        (salon, "new opening hours", Some(nandi))
    );

    // Refusals.
    let tyres = h.other_business("Tyre Bay").await;
    let call = h.call_for(tyres).await;
    let uri = format!("/api/ss/team/calls/{call}/result");
    for (body, code) in [
        (json!({"result": "call_back"}), "call_back_time_needed"),
        (
            json!({"result": "call_back", "callBackAt": h.now() - Duration::minutes(1)}),
            "call_back_in_the_past",
        ),
        (json!({"result": "maybe"}), "bad_result"),
        (
            json!({"result": "no_answer", "note": "x".repeat(1_001)}),
            "note_too_long",
        ),
    ] {
        let refused = h.post(&token, &uri, body).await;
        assert_eq!((refused.status, refused.error()), (422, code));
    }
    let junk = h
        .post(&token, &uri, json!({"result": "no_answer", "other": 1}))
        .await;
    assert_eq!(junk.status, 400);
    assert_eq!(
        h.count(
            "SELECT count(*) FROM ss_call_attempts WHERE call_id = $1",
            call
        )
        .await,
        0
    );
}

/// Guard: only a no answer uses a try, the third takes the call off the list and loses the lead
/// once, every try is an attempt row, and the Done tab shows the result.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_third_no_answer_leaves_the_list() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let bakery = h.bakery().await;
    let call = h.call_for(bakery).await;
    let token = h.token(nandi).await;
    let uri = format!("/api/ss/team/calls/{call}/result");

    for (n, state) in [(1, "to_call"), (2, "to_call"), (3, "left_list")] {
        h.clock.advance(Duration::minutes(10));
        let said = h.post(&token, &uri, json!({"result": "no_answer"})).await;
        assert_eq!(said.status, 200, "{}", said.text);
        assert_eq!(said.body["call"]["state"], state, "try {n}");
        assert_eq!(said.body["call"]["triesUsed"], n);
    }
    let (state, _, tries) = h.state_of(call).await;
    assert_eq!((state.as_str(), tries), ("left_list", 3));
    assert_eq!(
        h.count(
            "SELECT count(*) FROM ss_call_attempts WHERE call_id = $1",
            call
        )
        .await,
        3
    );
    assert_eq!(h.fakes.pipeline.calls.len(), 1, "the lead is lost once");
    assert_eq!(h.fakes.stop_list.calls.len(), 0);
    let to_call = h.get(&token, "/api/ss/team/calls?state=to_call").await;
    let call_backs = h.get(&token, "/api/ss/team/calls?state=call_back").await;
    let done = h.get(&token, "/api/ss/team/calls?state=done").await;
    assert_eq!(to_call.body["calls"], json!([]));
    assert_eq!(call_backs.body["calls"], json!([]));
    assert_eq!(
        done.body["counts"],
        json!({"toCall": 0, "callBacks": 0, "done": 1})
    );
    assert_eq!(done.body["calls"][0]["result"], "no_answer");
    assert_eq!(done.body["calls"][0]["state"], "left_list");
    assert_eq!(done.body["calls"][0]["businessName"], "Corner Bakery");
}

/// Guard: a call back keeps the tries, sits under Call backs until the clock reaches its time,
/// and then returns to To call (the sweep moves it, on the clock).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_call_back_returns_at_its_time_with_the_tries_unchanged() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let bakery = h.bakery().await;
    let call = h.call_for(bakery).await;
    let token = h.token(nandi).await;
    // One no answer first: the try stays used.
    h.post(
        &token,
        &format!("/api/ss/team/calls/{call}/result"),
        json!({"result": "no_answer"}),
    )
    .await;
    // 14:00 in Johannesburg is 12:00 here.
    let said = h
        .post(
            &token,
            &format!("/api/ss/team/calls/{call}/result"),
            json!({"result": "call_back", "callBackAt": utc(12, 0)}),
        )
        .await;
    assert_eq!(said.status, 200, "{}", said.text);
    assert_eq!(said.body["call"]["state"], "call_back");
    assert_eq!(said.body["call"]["triesUsed"], 1);
    let tabs = h.get(&token, "/api/ss/team/calls?state=call_back").await;
    assert_eq!(
        tabs.body["counts"],
        json!({"toCall": 0, "callBacks": 1, "done": 0})
    );
    assert_eq!(tabs.body["calls"][0]["callBackAt"], json!(utc(12, 0)));

    h.clock.advance(Duration::minutes(119));
    let early = h.sweep().await;
    assert_eq!(early.returned, 0);
    assert_eq!(h.state_of(call).await.0, "call_back");

    h.clock.advance(Duration::minutes(1));
    let due = h.sweep().await;
    assert_eq!(due.returned, 1);
    let (state, person, tries) = h.state_of(call).await;
    assert_eq!((state.as_str(), person, tries), ("to_call", Some(nandi), 1));
    let tabs = h.get(&token, "/api/ss/team/calls?state=to_call").await;
    assert_eq!(
        tabs.body["counts"],
        json!({"toCall": 1, "callBacks": 0, "done": 0})
    );
}

/// Guard: a person who covers for somebody earns the day through `cover_evidence::note`; a person
/// who does not, writes no evidence.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_a_cover_persons_call_is_cover_evidence() {
    let h = Harness::new().await;
    let lerato = h.person("Lerato K.", "on_break").await;
    let sipho = h.person("Sipho N.", "active").await;
    let covered = h.bakery().await;
    sqlx::query(
        "INSERT INTO ss_support_assignments (business_id, entrepreneur_id, kind, covers_for, from_at) \
         VALUES ($1, $2, 'cover', $3, $4)",
    )
    .bind(covered)
    .bind(sipho)
    .bind(lerato)
    .bind(h.now() - Duration::days(1))
    .execute(&h.db.owner)
    .await
    .expect("cover assignment");
    let token = h.token(sipho).await;
    let call = h.call_for(covered).await;
    let ordinary = h.other_business("Tyre Bay").await;
    let other_call = h.call_for(ordinary).await;

    for call in [call, other_call] {
        let said = h
            .post(
                &token,
                &format!("/api/ss/team/calls/{call}/result"),
                json!({"result": "no_answer"}),
            )
            .await;
        assert_eq!(said.status, 200, "{}", said.text);
    }
    let rows: Vec<(Uuid, Uuid, String)> =
        sqlx::query_as("SELECT business_id, cover_entrepreneur_id, kind FROM ss_cover_days")
            .fetch_all(&h.db.owner)
            .await
            .expect("cover days");
    assert_eq!(rows, vec![(covered, sipho, "call".to_owned())]);
}

// ---- asking for a person --------------------------------------------------------------------

/// Guard: `request_person` puts the business on the list at once and gives it to somebody free,
/// once however often it is asked, through Phase 3's callback port too.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_request_person_opens_one_call_and_gives_it_out() {
    use crate::ss::p3::ports::{CallbackPort, CallbackReason};

    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let bakery = h.bakery().await;

    let mut tx = h.state.pool.begin().await.expect("tx");
    let opened = calls::request_person(
        &mut tx,
        &h.state.ports,
        h.now(),
        bakery,
        Reason::AskedForPerson,
    )
    .await
    .expect("request");
    tx.commit().await.expect("commit");
    let Opened::New(call) = opened else {
        panic!("a new call: {opened:?}");
    };
    let (state, person, _) = h.state_of(call).await;
    assert_eq!((state.as_str(), person), ("to_call", Some(nandi)));
    let reason: String = sqlx::query_scalar("SELECT reason FROM ss_calls WHERE id = $1")
        .bind(call)
        .fetch_one(&h.db.owner)
        .await
        .expect("reason");
    assert_eq!(reason, "asked_for_person");

    let callbacks = calls::CallListCallbacks::new(h.state.clone());
    callbacks
        .request(bakery, CallbackReason::OwnerRequested)
        .await
        .expect("the port answers");
    assert_eq!(
        h.count(
            "SELECT count(*) FROM ss_calls WHERE business_id = $1",
            bakery
        )
        .await,
        1
    );
    assert_eq!(h.fakes.jobs.calls.len(), 1);
}

/// Guard: asking for a person again gives out a call that is already open and still waiting
/// (somebody free now, when nobody was free for the first ask).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_request_person_gives_out_a_call_already_waiting() {
    let h = Harness::new().await;
    // Nobody free: the only person works no days.
    h.person_on("Wanda W.", "active", &[]).await;
    let bakery = h.bakery().await;

    let mut tx = h.state.pool.begin().await.expect("tx");
    let opened = calls::request_person(
        &mut tx,
        &h.state.ports,
        h.now(),
        bakery,
        Reason::AskedForPerson,
    )
    .await
    .expect("first ask");
    tx.commit().await.expect("commit");
    let Opened::New(call) = opened else {
        panic!("a new call: {opened:?}");
    };
    let (state, person, _) = h.state_of(call).await;
    assert_eq!(
        (state.as_str(), person),
        ("waiting_unassigned", None),
        "nobody free, so it waits"
    );

    // A person free now joins; asking again hands the waiting call to them.
    let nandi = h.person("Nandi P.", "active").await;
    let mut tx = h.state.pool.begin().await.expect("tx");
    let opened = calls::request_person(
        &mut tx,
        &h.state.ports,
        h.now(),
        bakery,
        Reason::AskedForPerson,
    )
    .await
    .expect("second ask");
    tx.commit().await.expect("commit");
    assert_eq!(opened, Opened::AlreadyOpen(call));
    let (state, person, _) = h.state_of(call).await;
    assert_eq!(
        (state.as_str(), person),
        ("to_call", Some(nandi)),
        "the already-open waiting call is given out at once"
    );
    assert_eq!(
        h.count(
            "SELECT count(*) FROM ss_calls WHERE business_id = $1",
            bakery
        )
        .await,
        1
    );
}

// ---- the list -------------------------------------------------------------------------------

/// Guard: tab counts come from their own query, not from the page; the page is keyset paged with
/// no repeats and no gaps, 30 at a time, newest first.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_list_pages_by_keyset_and_counts_every_tab() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let token = h.token(nandi).await;
    sqlx::query(
        "INSERT INTO ss_calls (business_id, reason, entrepreneur_id, state, created_at, closed_at, assigned_at) \
         SELECT gen_random_uuid(), 'offer_ignored', $1, \
                CASE WHEN g <= 70 THEN 'to_call' WHEN g <= 75 THEN 'done' ELSE 'call_back' END, \
                $2::timestamptz - g * interval '1 second', \
                CASE WHEN g > 70 AND g <= 75 THEN $2::timestamptz END, $2::timestamptz \
         FROM generate_series(1, 80) g",
    )
    .bind(nandi)
    .bind(h.now())
    .execute(&h.db.owner)
    .await
    .expect("calls");

    let mut seen = Vec::new();
    let mut cursor = String::new();
    for expected in [30, 30, 10] {
        let uri = format!("/api/ss/team/calls?state=to_call&cursor={cursor}");
        let page = h.get(&token, &uri).await;
        assert_eq!(page.status, 200, "{}", page.text);
        assert_eq!(
            page.body["counts"],
            json!({"toCall": 70, "callBacks": 5, "done": 5}),
            "counts are not the page length"
        );
        let calls = page.body["calls"].as_array().expect("calls");
        assert_eq!(calls.len(), expected);
        seen.extend(
            calls
                .iter()
                .map(|c| c["id"].as_str().expect("id").to_owned()),
        );
        cursor = page.body["nextCursor"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
    }
    assert!(cursor.is_empty(), "no page after the last");
    let mut unique = seen.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 70, "no call twice");
    let times: Vec<String> = {
        let mut rows: Vec<(DateTime<Utc>, Uuid)> = sqlx::query_as(
            "SELECT created_at, id FROM ss_calls WHERE entrepreneur_id = $1 AND state = 'to_call' \
             ORDER BY created_at DESC, id DESC",
        )
        .bind(nandi)
        .fetch_all(&h.db.owner)
        .await
        .expect("order");
        rows.drain(..).map(|(_, id)| id.to_string()).collect()
    };
    assert_eq!(seen, times, "server order, newest first");

    let bad = h.get(&token, "/api/ss/team/calls?state=nonsense").await;
    assert_eq!((bad.status, bad.error()), (422, "bad_state"));
    let bad = h.get(&token, "/api/ss/team/calls?cursor=nonsense").await;
    assert_eq!((bad.status, bad.error()), (422, "bad_cursor"));
}

// ---- the owner's tap ------------------------------------------------------------------------

/// Guard: the owner's link works once (410 after), an unknown link is a 404, only the hash of the
/// token is kept.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_helpful_tap_works_once() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let bakery = h.bakery().await;
    let call = h.call_for(bakery).await;
    let token = h.token(nandi).await;
    let said = h
        .post(
            &token,
            &format!("/api/ss/team/calls/{call}/result"),
            json!({"result": "will_pay"}),
        )
        .await;
    let attempt: Uuid = said.body["attempt"]["id"]
        .as_str()
        .expect("id")
        .parse()
        .expect("uuid");

    let mut conn = h.db.app.acquire().await.expect("conn");
    let link = calls::issue_helpful_token(&mut conn, attempt, h.now())
        .await
        .expect("issue")
        .expect("a token");
    assert!(
        calls::issue_helpful_token(&mut conn, attempt, h.now())
            .await
            .expect("issue")
            .is_none(),
        "one link per attempt"
    );
    drop(conn);
    assert_eq!(link.len(), 22);
    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT token_hash FROM ss_call_helpful WHERE attempt_id = $1")
            .bind(attempt)
            .fetch_one(&h.db.owner)
            .await
            .expect("hash");
    assert_eq!(stored, Sha256::digest(link.as_bytes()).to_vec());
    assert_ne!(stored, link.as_bytes());

    let uri = format!("/api/ss/helpful/{link}");
    let first = h
        .send(Method::POST, &uri, Some(json!({"helpful": true})), None)
        .await;
    assert_eq!(first.status, 200, "{}", first.text);
    let second = h
        .send(Method::POST, &uri, Some(json!({"helpful": false})), None)
        .await;
    assert_eq!((second.status, second.error()), (410, "already_tapped"));
    let kept: Option<bool> =
        sqlx::query_scalar("SELECT helpful FROM ss_call_helpful WHERE attempt_id = $1")
            .bind(attempt)
            .fetch_one(&h.db.owner)
            .await
            .expect("helpful");
    assert_eq!(kept, Some(true), "the second tap changed nothing");

    let unknown = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 16]>());
    let missing = h
        .send(
            Method::POST,
            &format!("/api/ss/helpful/{unknown}"),
            Some(json!({"helpful": true})),
            None,
        )
        .await;
    assert_eq!(missing.status, 404);
    let malformed = h
        .send(
            Method::POST,
            "/api/ss/helpful/not-a-token",
            Some(json!({"helpful": true})),
            None,
        )
        .await;
    assert_eq!(malformed.status, 404);
    let bad_body = h
        .send(Method::POST, &uri, Some(json!({"nope": 1})), None)
        .await;
    assert_eq!(bad_body.status, 400);
}

// ---- speed ----------------------------------------------------------------------------------

/// Execution time in milliseconds from an EXPLAIN ANALYZE plan.
fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

/// Shared buffers (hit and read) the root node of a plan touched.
fn shared_buffers(plan: &str) -> u64 {
    let line = plan
        .lines()
        .find(|l| l.trim_start().starts_with("Buffers:"))
        .unwrap_or_else(|| panic!("no buffers in plan:\n{plan}"));
    line.split_whitespace()
        .filter_map(|w| {
            w.strip_prefix("hit=")
                .or_else(|| w.strip_prefix("read="))
                .and_then(|n| n.parse::<u64>().ok())
        })
        .sum()
}

/// Run `statement` under EXPLAIN (ANALYZE, BUFFERS) twice (the first warms the cache) and return
/// the plan of the second.
async fn explain(
    conn: &mut sqlx::PgConnection,
    name: &str,
    statement: &str,
    bind: impl Fn(
        sqlx::query::QueryScalar<'static, sqlx::Postgres, String, sqlx::postgres::PgArguments>,
    ) -> sqlx::query::QueryScalar<
        'static,
        sqlx::Postgres,
        String,
        sqlx::postgres::PgArguments,
    >,
) -> String {
    let mut plan = String::new();
    for _ in 0..2 {
        let sql = format!("EXPLAIN (ANALYZE, BUFFERS) {statement}");
        let lines: Vec<String> = bind(sqlx::query_scalar(sqlx::AssertSqlSafe(sql)))
            .fetch_all(&mut *conn)
            .await
            .expect("explain");
        plan = lines.join("\n");
    }
    eprintln!("---- {name}\n{plan}\n");
    plan
}

/// Speed: every statement the call list runs, at ten times the expected size (5,000 businesses,
/// 200 people of whom 50 are active, 5,000 open calls and 20,000 in all, 50,000 attempts). Plan
/// shape and buffers are strict; the time goes through `time_bar_ms`.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn calls_list_is_one_indexed_query_at_ten_times_the_size() {
    let h = Harness::new().await;
    sqlx::raw_sql(
        "INSERT INTO ss_entrepreneurs (name, cell, status, area, work_days) \
         SELECT 'Person ' || g, '+2771' || lpad(g::text, 7, '0'), \
                CASE WHEN g <= 50 THEN 'active' WHEN g <= 60 THEN 'trial' ELSE 'left' END, \
                'Tembisa', '{1,2,3,4,5,6,7}' \
         FROM generate_series(1, 200) g; \
         INSERT INTO ss_businesses (name, contact_name, wa_id, dedupe_key, source, stage, location) \
         SELECT 'Business ' || g, 'Owner ' || g, '2782' || lpad(g::text, 7, '0'), 'ten-' || g, \
                'manual', 'offer_sent', 'Tembisa' \
         FROM generate_series(1, 5000) g; \
         WITH people AS (SELECT id, row_number() OVER (ORDER BY name) rn FROM ss_entrepreneurs WHERE status = 'active'), \
              biz AS (SELECT id, row_number() OVER (ORDER BY name) rn FROM ss_businesses) \
         INSERT INTO ss_calls (business_id, reason, entrepreneur_id, state, created_at, assigned_at, closed_at) \
         SELECT b.id, 'offer_ignored', p.id, \
                CASE WHEN b.rn <= 5000 THEN 'to_call' END, \
                now() - b.rn * interval '1 minute', now(), NULL \
         FROM biz b JOIN people p ON p.rn = 1 + b.rn % 50 WHERE b.rn <= 5000; \
         INSERT INTO ss_calls (business_id, reason, entrepreneur_id, state, created_at, assigned_at, closed_at, close_reason) \
         SELECT gen_random_uuid(), 'offer_ignored', p.id, 'done', \
                now() - g * interval '1 minute', now(), now(), 'will_pay' \
         FROM generate_series(1, 15000) g JOIN (SELECT id, row_number() OVER (ORDER BY name) rn FROM ss_entrepreneurs WHERE status = 'active') p \
              ON p.rn = 1 + g % 50; \
         INSERT INTO ss_calls (business_id, reason, state, created_at) \
         SELECT gen_random_uuid(), 'asked_for_person', 'waiting_unassigned', now() - g * interval '1 minute' \
         FROM generate_series(1, 300) g; \
         INSERT INTO ss_call_attempts (call_id, business_id, entrepreneur_id, try_no, result, recorded_at) \
         SELECT c.id, c.business_id, c.entrepreneur_id, t, 'no_answer', now() \
         FROM ss_calls c, generate_series(1, 3) t WHERE c.state = 'done' AND c.entrepreneur_id IS NOT NULL; \
         INSERT INTO ss_call_attempts (call_id, business_id, entrepreneur_id, try_no, result, recorded_at) \
         SELECT c.id, c.business_id, c.entrepreneur_id, 1, 'no_answer', now() \
         FROM ss_calls c WHERE c.state = 'to_call' LIMIT 5000; \
         ANALYZE;",
    )
    .execute(&h.db.owner)
    .await
    .expect("seed ten times the expected size");
    let person: Uuid = sqlx::query_scalar(
        "SELECT entrepreneur_id FROM ss_calls WHERE state = 'to_call' GROUP BY entrepreneur_id ORDER BY count(*) DESC, entrepreneur_id LIMIT 1",
    )
    .fetch_one(&h.db.owner)
    .await
    .expect("a person with calls");
    let attempts: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_call_attempts")
        .fetch_one(&h.db.owner)
        .await
        .expect("attempts");
    assert!(attempts >= 40_000, "{attempts} attempts");

    let mut conn = h.db.owner.acquire().await.expect("conn");
    let bar = crate::ss::perf_bar::time_bar_ms(50.0);
    let far = Utc
        .with_ymd_and_hms(9999, 12, 31, 0, 0, 0)
        .single()
        .expect("far");

    // The first page of a tab: the person's index, no sort, no sequential scan.
    for (name, first, second) in [("to_call", "to_call", ""), ("done", "done", "left_list")] {
        let plan = explain(
            &mut conn,
            &format!("list page {name}"),
            buzz_db::ss_entrepreneurs::calls::PAGE_SQL,
            |q| {
                q.bind(person)
                    .bind(first.to_owned())
                    .bind(second.to_owned())
                    .bind(far)
                    .bind(Uuid::max())
                    .bind(31_i64)
            },
        )
        .await;
        assert!(!plan.contains("Seq Scan on ss_calls"), "{name}:\n{plan}");
        assert!(plan.contains("ss_calls_person_idx"), "{name}:\n{plan}");
        assert!(!plan.contains("Sort Method: external"), "{name}:\n{plan}");
        let buffers = shared_buffers(&plan);
        assert!(buffers < 1_500, "{name} touched {buffers} buffers:\n{plan}");
        let ms = execution_ms(&plan);
        assert!(ms < bar, "{name} took {ms} ms (bar {bar} ms):\n{plan}");
    }

    let plan = explain(
        &mut conn,
        "tab counts",
        buzz_db::ss_entrepreneurs::calls::TAB_COUNTS_SQL,
        |q| q.bind(person),
    )
    .await;
    assert!(plan.contains("ss_calls_person_idx"), "{plan}");
    assert!(!plan.contains("Seq Scan on ss_calls"), "{plan}");
    assert!(execution_ms(&plan) < bar, "{plan}");

    let plan = explain(
        &mut conn,
        "candidates",
        buzz_db::ss_entrepreneurs::calls::CANDIDATES_SQL,
        |q| q.bind(None::<Uuid>),
    )
    .await;
    assert!(plan.contains("ss_calls_person_idx"), "{plan}");
    let bar_candidates = crate::ss::perf_bar::time_bar_ms(100.0);
    assert!(execution_ms(&plan) < bar_candidates, "{plan}");

    let plan = explain(
        &mut conn,
        "waiting",
        &buzz_db::ss_entrepreneurs::calls::waiting_sql(),
        |q| q.bind(500_i64),
    )
    .await;
    assert!(plan.contains("ss_calls_waiting_idx"), "{plan}");
    assert!(execution_ms(&plan) < bar, "{plan}");

    // The sweep, end to end, over the same data: nothing quiet, 300 calls waiting, 50 people.
    let started = std::time::Instant::now();
    let report = calls::sweep(&h.state).await.expect("sweep");
    let took = started.elapsed().as_millis();
    eprintln!("sweep at ten times the size: {report:?} in {took} ms");
    assert!(report.given > 0);
    let sweep_bar = crate::ss::perf_bar::time_bar_ms(2_000.0);
    assert!(
        (took as f64) < sweep_bar,
        "sweep took {took} ms (bar {sweep_bar} ms): {report:?}"
    );
}
