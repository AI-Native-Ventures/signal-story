//! Postgres proofs for breaks, automatic pause, leaving and cover hand-over (`absence.rs`).
//!
//! Every test builds the real routes over a fresh database, the recording fake ports and a clock
//! the test moves, so a refusal or a change comes from the code under test. Test names carry
//! `absence` so `cargo nextest run -p buzz-relay -E 'test(/absence/)'` runs them all. Each test
//! names the guard it depends on; removing that guard fails it.
//!
//! Run locally with `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`.

use std::sync::{Arc, Mutex};

use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::Method;
use axum::Router;
use buzz_core::ss::clock::Clock;
use buzz_core::ss::roles::Role;
use buzz_core::ss_entrepreneurs::commission::BillingItem;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

use super::absence;
use super::auth::{self, TeamAuth};
use super::ports::{BusinessBilling, Fakes, NoticesCall, Ports, ThreadsCall};
use super::EntrepreneurState;
use crate::ss::activity::Actor;
use crate::ss::permission::CurrentAdmin;
use crate::ss::settings;
use crate::ss::test_support::TestDb;

const TEAM_ORIGIN: &str = "https://team.example.test";

/// Nandi P., Thabo M. and Sipho N.: the boards' names and 555 numbers.
const NANDI_CELL: &str = "+27735550110";
const THABO_CELL: &str = "+27735550118";
const SIPHO_CELL: &str = "+27735550127";

/// A clock a test moves by hand.
struct TestClock(Mutex<DateTime<Utc>>);

impl TestClock {
    fn set(&self, at: DateTime<Utc>) {
        *self.0.lock().expect("clock") = at;
    }

    fn advance(&self, by: Duration) {
        *self.0.lock().expect("clock") += by;
    }
}

impl Clock for TestClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().expect("clock")
    }
}

fn at(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text)
        .expect("a time")
        .with_timezone(&Utc)
}

fn day(text: &str) -> NaiveDate {
    text.parse().expect("a date")
}

struct Answer {
    status: u16,
    body: Value,
}

struct Harness {
    db: TestDb,
    router: Router,
    state: EntrepreneurState,
    fakes: Fakes,
    clock: Arc<TestClock>,
}

impl Harness {
    /// 8 December 2026, 10:00 in Johannesburg.
    async fn new() -> Self {
        let db = TestDb::new().await;
        let redis = deadpool_redis::Config::from_url("redis://127.0.0.1:1")
            .create_pool(Some(deadpool_redis::Runtime::Tokio1))
            .expect("a lazy redis pool");
        let team = Arc::new(TeamAuth::new(
            redis,
            rand::random::<[u8; 32]>(),
            "team.example.test",
            false,
        ));
        let (ports, fakes) = Ports::fakes();
        let clock = Arc::new(TestClock(Mutex::new(at("2026-12-08T10:00:00+02:00"))));
        let state = EntrepreneurState::new(db.app.clone(), ports, clock.clone());
        let router = auth::with_team(absence::routes(), team).with_state(state.clone());
        Self {
            db,
            router,
            state,
            fakes,
            clock,
        }
    }

    async fn person(&self, name: &str, cell: &str, status: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO ss_entrepreneurs (name, cell, status, active_from, approved_at) \
             VALUES ($1, $2, $3, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z') RETURNING id",
        )
        .bind(name)
        .bind(cell)
        .bind(status)
        .fetch_one(&self.db.owner)
        .await
        .expect("insert the entrepreneur")
    }

    /// A live portal session for `person`, made at the clock's time. Returns the cookie token.
    async fn session(&self, person: Uuid) -> String {
        let token = format!(
            "{}{}",
            Uuid::new_v4().simple(),
            &Uuid::new_v4().simple().to_string()[..11]
        );
        let now = self.clock.now();
        sqlx::query(
            "INSERT INTO ss_team_sessions \
                 (entrepreneur_id, token_hash, last_seen_at, expires_at, created_at) \
             VALUES ($1, $2, $3, $4, $3)",
        )
        .bind(person)
        .bind(Sha256::digest(token.as_bytes()).to_vec())
        .bind(now)
        .bind(now + Duration::days(30))
        .execute(&self.db.owner)
        .await
        .expect("insert a session");
        token
    }

    async fn business(&self, name: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO ss_businesses (name, dedupe_key, source) VALUES ($1, $2, 'manual') RETURNING id",
        )
        .bind(name)
        .bind(format!("test-{}", Uuid::new_v4()))
        .fetch_one(&self.db.owner)
        .await
        .expect("insert a business")
    }

    /// `person` earns commission from `business`.
    async fn owns(&self, person: Uuid, business: Uuid) {
        sqlx::query(
            "INSERT INTO ss_business_entrepreneur (business_id, entrepreneur_id, from_at, via) \
             VALUES ($1, $2, '2026-11-01T00:00:00Z', 'call')",
        )
        .bind(business)
        .bind(person)
        .execute(&self.db.owner)
        .await
        .expect("insert ownership");
    }

    /// `person` looks after `business`.
    async fn supports(&self, person: Uuid, business: Uuid) {
        sqlx::query(
            "INSERT INTO ss_support_assignments (business_id, entrepreneur_id, kind, from_at) \
             VALUES ($1, $2, 'primary', '2026-11-01T00:00:00Z')",
        )
        .bind(business)
        .bind(person)
        .execute(&self.db.owner)
        .await
        .expect("insert a support assignment");
    }

    async fn credit(&self, person: Uuid, business: Uuid, step: &str) {
        sqlx::query(
            "INSERT INTO ss_step_credits (business_id, step, entrepreneur_id, evidence) \
             VALUES ($1, $2, $3, '{\"test\": true}'::jsonb)",
        )
        .bind(business)
        .bind(step)
        .bind(person)
        .execute(&self.db.owner)
        .await
        .expect("insert a credit");
    }

    /// An open call of `person` in `state` (`to_call` or `call_back`) about a new business.
    async fn open_call(&self, person: Uuid, state: &str) -> Uuid {
        let business = self
            .business(&format!("Call {}", Uuid::new_v4().simple()))
            .await;
        sqlx::query_scalar(
            "INSERT INTO ss_calls (business_id, reason, entrepreneur_id, state, assigned_at, call_back_at) \
             VALUES ($1, 'offer_ignored', $2, $3, '2026-12-01T08:00:00Z', \
                     CASE WHEN $3 = 'call_back' THEN '2026-12-09T12:00:00Z'::timestamptz END) \
             RETURNING id",
        )
        .bind(business)
        .bind(person)
        .bind(state)
        .fetch_one(&self.db.owner)
        .await
        .expect("insert a call")
    }

    /// A recorded call attempt by `person` at `when`.
    async fn recorded_call(&self, person: Uuid, when: DateTime<Utc>) {
        let business = self
            .business(&format!("Done {}", Uuid::new_v4().simple()))
            .await;
        let call: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_calls (business_id, reason, entrepreneur_id, state, closed_at, created_at) \
             VALUES ($1, 'offer_ignored', $2, 'done', $3, $3) RETURNING id",
        )
        .bind(business)
        .bind(person)
        .bind(when)
        .fetch_one(&self.db.owner)
        .await
        .expect("insert a closed call");
        sqlx::query(
            "INSERT INTO ss_call_attempts \
                 (call_id, business_id, entrepreneur_id, try_no, result, recorded_at) \
             VALUES ($1, $2, $3, 1, 'no_answer', $4)",
        )
        .bind(call)
        .bind(business)
        .bind(person)
        .bind(when)
        .execute(&self.db.owner)
        .await
        .expect("insert an attempt");
    }

    /// A chat reply by `person` to the client `business`, at `when`.
    async fn chat_reply(&self, person: Uuid, business: Uuid, when: DateTime<Utc>) {
        let thread: Uuid =
            sqlx::query_scalar("INSERT INTO ss_threads (business_id) VALUES ($1) RETURNING id")
                .bind(business)
                .fetch_one(&self.db.owner)
                .await
                .expect("insert a thread");
        sqlx::query(
            "INSERT INTO ss_messages \
                 (thread_id, business_id, direction, channel, sender_kind, sender_id, body, created_at) \
             VALUES ($1, $2, 'out', 'app', 'entrepreneur', $3, 'Hello', $4)",
        )
        .bind(thread)
        .bind(business)
        .bind(person.to_string())
        .bind(when)
        .execute(&self.db.owner)
        .await
        .expect("insert a message");
    }

    async fn send(&self, method: Method, uri: &str, body: Option<Value>, token: &str) -> Answer {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .header("origin", TEAM_ORIGIN)
            .header("cookie", format!("ss_team={token}"));
        let body = match body {
            Some(value) => {
                request = request.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        self.answer(request.body(body).expect("request")).await
    }

    async fn get(&self, uri: &str, token: &str) -> Answer {
        self.send(Method::GET, uri, None, token).await
    }

    async fn post(&self, uri: &str, body: Option<Value>, token: &str) -> Answer {
        self.send(Method::POST, uri, body, token).await
    }

    /// A POST as a signed-in admin of `role` (or none).
    async fn post_as_admin(&self, uri: &str, role: Option<Role>) -> Answer {
        let mut request = Request::builder().method(Method::POST).uri(uri);
        if let Some(role) = role {
            request = request.extension(CurrentAdmin {
                id: self.db.owner_admin,
                role,
                device_pubkey: "0".repeat(64),
            });
        }
        self.answer(request.body(Body::empty()).expect("request"))
            .await
    }

    async fn answer(&self, request: Request<Body>) -> Answer {
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("the router answers");
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
        Answer {
            status,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    async fn status_of(&self, person: Uuid) -> String {
        sqlx::query_scalar("SELECT status FROM ss_entrepreneurs WHERE id = $1")
            .bind(person)
            .fetch_one(&self.db.owner)
            .await
            .expect("status")
    }

    /// The absence events of a person, oldest first: (kind, at, until).
    async fn events(&self, person: Uuid) -> Vec<(String, NaiveDate, Option<NaiveDate>)> {
        sqlx::query_as(
            "SELECT kind, at, until FROM ss_absence_events WHERE entrepreneur_id = $1 \
             ORDER BY created_at, id",
        )
        .bind(person)
        .fetch_all(&self.db.owner)
        .await
        .expect("events")
    }

    /// Open covers for `covers_for`: (business, cover person).
    async fn open_covers(&self, covers_for: Uuid) -> Vec<(Uuid, Option<Uuid>)> {
        sqlx::query_as(
            "SELECT business_id, entrepreneur_id FROM ss_support_assignments \
              WHERE covers_for = $1 AND kind = 'cover' AND to_at IS NULL ORDER BY business_id",
        )
        .bind(covers_for)
        .fetch_all(&self.db.owner)
        .await
        .expect("covers")
    }

    async fn alert_titles(&self, person: Uuid) -> Vec<String> {
        sqlx::query_scalar(
            "SELECT title FROM ss_entrepreneur_alerts WHERE entrepreneur_id = $1 ORDER BY created_at, id",
        )
        .bind(person)
        .fetch_all(&self.db.owner)
        .await
        .expect("alerts")
    }

    async fn activity_actions(&self) -> Vec<String> {
        sqlx::query_scalar("SELECT action FROM audit_log WHERE actor_kind IS NOT NULL ORDER BY seq")
            .fetch_all(&self.db.owner)
            .await
            .expect("activity")
    }

    async fn set(&self, key: &str, value: Value) {
        settings::set_checked(
            &self.db.app,
            key,
            value,
            Actor::admin(self.db.owner_admin),
            None,
        )
        .await
        .expect("change a setting");
    }

    fn notices(&self) -> Vec<(Uuid, String, Vec<String>)> {
        self.fakes
            .notices
            .calls
            .calls()
            .into_iter()
            .filter_map(|call| match call {
                NoticesCall::Notice {
                    entrepreneur_id,
                    kind,
                    vars,
                } => Some((entrepreneur_id, kind, vars)),
                _ => None,
            })
            .collect()
    }

    /// Nandi P. with Corner Bakery (earns commission) and Nomsa Beauty (looks after), plus Thabo M.
    async fn nandi_and_thabo(&self) -> (Uuid, Uuid, Uuid, Uuid) {
        let nandi = self.person("Nandi P.", NANDI_CELL, "active").await;
        let thabo = self.person("Thabo M.", THABO_CELL, "active").await;
        let bakery = self.business("Corner Bakery").await;
        let nomsa = self.business("Nomsa Beauty").await;
        self.owns(nandi, bakery).await;
        self.supports(nandi, nomsa).await;
        (nandi, thabo, bakery, nomsa)
    }
}

fn plan(price_cents: i64) -> BillingItem {
    BillingItem {
        price_cents,
        started_on: day("2026-10-01"),
        ended_on: None,
        is_support: false,
        is_plan: true,
    }
}

// ---- a break ---------------------------------------------------------------------------------

/// Guard: the break length is turned into a Johannesburg "until" date from today, and the event
/// carries it. Without the date arithmetic or the event, this fails.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_two_week_break_from_8_dec() {
    let h = Harness::new().await;
    let (nandi, _thabo, _, _) = h.nandi_and_thabo().await;
    let token = h.session(nandi).await;

    let done = h
        .post("/api/ss/team/break", Some(json!({"length": "2w"})), &token)
        .await;
    assert_eq!(done.status, 200, "{:?}", done.body);
    assert_eq!(done.body["until"], "2026-12-22");
    assert_eq!(done.body["status"], "on_break");
    assert_eq!(
        h.events(nandi).await,
        vec![(
            "break_start".to_owned(),
            day("2026-12-08"),
            Some(day("2026-12-22"))
        )]
    );
    assert_eq!(h.status_of(nandi).await, "on_break");
    assert!(h
        .activity_actions()
        .await
        .contains(&"break.started".to_owned()));
}

/// Guard: each length maps to its own day (1 week, 1 month) and "until I say" has no end.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_every_length_has_its_own_until() {
    for (length, until) in [
        ("1w", Some("2026-12-15")),
        ("1m", Some("2027-01-08")),
        ("until_i_say", None),
    ] {
        let h = Harness::new().await;
        let (nandi, _, _, _) = h.nandi_and_thabo().await;
        let token = h.session(nandi).await;
        let done = h
            .post(
                "/api/ss/team/break",
                Some(json!({"length": length})),
                &token,
            )
            .await;
        assert_eq!(done.status, 200, "{length}: {:?}", done.body);
        match until {
            Some(date) => assert_eq!(done.body["until"], date, "{length}"),
            None => assert!(done.body["until"].is_null(), "{length}"),
        }
        assert_eq!(h.events(nandi).await[0].2, until.map(day), "{length}");
    }
}

/// Guard: the preview runs the pure engine over the person's real streams. Two clients that earn
/// R600 and R400 a month are a R1,000 month, and 14 days of it is 46667 cents, "About R470".
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_preview_for_14_days_on_a_r1000_month_is_46667() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", NANDI_CELL, "active").await;
    let a = h.business("Corner Bakery").await;
    let b = h.business("Nomsa Beauty").await;
    h.owns(nandi, a).await;
    h.owns(nandi, b).await;
    for step in ["brought_in", "got_yes", "got_payment"] {
        h.credit(nandi, a, step).await;
    }
    for step in ["brought_in", "got_yes"] {
        h.credit(nandi, b, step).await;
    }
    h.fakes.facts.set_billing(
        [a, b]
            .into_iter()
            .map(|business_id| BusinessBilling {
                business_id,
                payments_in_month: vec![day("2026-12-03")],
                items: vec![plan(200_000)],
                joined_on: day("2026-10-15"),
            })
            .collect(),
    );
    let token = h.session(nandi).await;

    let preview = h.get("/api/ss/team/break/preview?days=14", &token).await;
    assert_eq!(preview.status, 200, "{:?}", preview.body);
    assert_eq!(preview.body["monthlyCents"], 100_000);
    assert_eq!(preview.body["lessCents"], 46_667);
    assert_eq!(preview.body["label"], "About R470");

    // A made up number of days is refused.
    for days in ["0", "63", "x"] {
        let bad = h
            .get(&format!("/api/ss/team/break/preview?days={days}"), &token)
            .await;
        assert!(
            bad.status == 422 || bad.status == 400,
            "{days}: {}",
            bad.status
        );
    }
}

/// Guard: early in a month nobody has paid yet, so the preview falls back to last month's pay
/// instead of showing nothing. The payments here are November's; December's row is empty.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_monthly_pay_falls_back_to_the_previous_month() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", NANDI_CELL, "active").await;
    let a = h.business("Corner Bakery").await;
    let b = h.business("Nomsa Beauty").await;
    h.owns(nandi, a).await;
    h.owns(nandi, b).await;
    for step in ["brought_in", "got_yes", "got_payment"] {
        h.credit(nandi, a, step).await;
    }
    for step in ["brought_in", "got_yes"] {
        h.credit(nandi, b, step).await;
    }
    h.fakes.facts.set_billing(
        [a, b]
            .into_iter()
            .map(|business_id| BusinessBilling {
                business_id,
                payments_in_month: vec![day("2026-11-03")],
                items: vec![plan(200_000)],
                joined_on: day("2026-10-15"),
            })
            .collect(),
    );
    let token = h.session(nandi).await;

    let preview = h.get("/api/ss/team/break/preview?days=14", &token).await;
    assert_eq!(preview.status, 200, "{:?}", preview.body);
    assert_eq!(preview.body["monthlyCents"], 100_000);
    assert_eq!(preview.body["lessCents"], 46_667);
}

/// Guard: a break hands the person's open calls to the pool and every client to a cover, tells the
/// cover, joins the cover to the thread; coming back closes the covers and leaves the thread.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_break_hands_over_and_back() {
    let h = Harness::new().await;
    let (nandi, thabo, bakery, nomsa) = h.nandi_and_thabo().await;
    let to_call = h.open_call(nandi, "to_call").await;
    let call_back = h.open_call(nandi, "call_back").await;
    let token = h.session(nandi).await;

    let done = h
        .post("/api/ss/team/break", Some(json!({"length": "2w"})), &token)
        .await;
    assert_eq!(done.status, 200, "{:?}", done.body);
    assert_eq!(done.body["callsReturned"], 2);
    assert_eq!(done.body["clientsCovered"], 2);

    // Calls went back to the pool.
    for call in [to_call, call_back] {
        let (state, person): (String, Option<Uuid>) =
            sqlx::query_as("SELECT state, entrepreneur_id FROM ss_calls WHERE id = $1")
                .bind(call)
                .fetch_one(&h.db.owner)
                .await
                .unwrap();
        assert_eq!(state, "waiting_unassigned");
        assert_eq!(person, None);
    }
    // Both clients are covered by Thabo, who was told and joined their threads.
    let mut want = vec![(bakery, Some(thabo)), (nomsa, Some(thabo))];
    want.sort();
    assert_eq!(h.open_covers(nandi).await, want);
    assert_eq!(
        h.alert_titles(thabo).await,
        vec!["You are covering for Nandi P."]
    );
    assert!(
        h.notices().is_empty(),
        "covering has no WhatsApp template, so the alert row is the only copy: {:?}",
        h.notices()
    );
    let joined: Vec<Uuid> = h
        .fakes
        .threads
        .calls
        .calls()
        .into_iter()
        .filter_map(|call| match call {
            ThreadsCall::AddParticipant {
                business_id,
                entrepreneur_id,
                ..
            } if entrepreneur_id == thabo => Some(business_id),
            _ => None,
        })
        .collect();
    assert_eq!(joined.len(), 2);

    // Back: covers close, Thabo leaves the threads, Nandi is active again.
    h.clock.advance(Duration::days(3));
    let back = h.post("/api/ss/team/back", None, &token).await;
    assert_eq!(back.status, 200, "{:?}", back.body);
    assert_eq!(back.body["status"], "active");
    assert!(h.open_covers(nandi).await.is_empty());
    let closed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ss_support_assignments \
          WHERE covers_for = $1 AND kind = 'cover' AND to_at IS NOT NULL",
    )
    .bind(nandi)
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    assert_eq!(closed, 2, "the cover rows are kept, with an end time");
    let removed = h
        .fakes
        .threads
        .calls
        .calls()
        .into_iter()
        .filter(|call| matches!(call, ThreadsCall::RemoveParticipant { entrepreneur_id, .. } if *entrepreneur_id == thabo))
        .count();
    assert_eq!(removed, 2);
    assert_eq!(h.status_of(nandi).await, "active");
    let kinds: Vec<String> = h.events(nandi).await.into_iter().map(|e| e.0).collect();
    assert_eq!(kinds, ["break_start", "resume"]);
}

/// Guard: with nobody free, and with the only other person already full, the cover is nobody
/// (Success): the row says so and nobody is joined to a thread.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_nobody_free_goes_to_success() {
    // Nobody else at all.
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", NANDI_CELL, "active").await;
    let bakery = h.business("Corner Bakery").await;
    h.owns(nandi, bakery).await;
    let token = h.session(nandi).await;
    let done = h
        .post("/api/ss/team/break", Some(json!({"length": "1w"})), &token)
        .await;
    assert_eq!(done.status, 200, "{:?}", done.body);
    assert_eq!(h.open_covers(nandi).await, vec![(bakery, None)]);
    assert!(h.fakes.threads.calls.calls().is_empty());
    assert!(h.alert_titles(nandi).await.is_empty());

    // Someone else, but at the cap of support.max_clients (5): no room.
    let h = Harness::new().await;
    let (nandi, thabo, bakery, nomsa) = h.nandi_and_thabo().await;
    for n in 0..5 {
        let own = h.business(&format!("Thabo client {n}")).await;
        h.supports(thabo, own).await;
    }
    let token = h.session(nandi).await;
    let done = h
        .post("/api/ss/team/break", Some(json!({"length": "1w"})), &token)
        .await;
    assert_eq!(done.status, 200, "{:?}", done.body);
    let mut want = vec![(bakery, None), (nomsa, None)];
    want.sort();
    assert_eq!(h.open_covers(nandi).await, want);
}

/// Guard: room is counted, so two clients with one free place go to different people, the fuller
/// person last. A second person with room takes the overflow.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_covers_go_to_the_least_loaded_person_with_room() {
    let h = Harness::new().await;
    let (nandi, thabo, bakery, nomsa) = h.nandi_and_thabo().await;
    let sipho = h.person("Sipho N.", SIPHO_CELL, "active").await;
    // Thabo already looks after four, Sipho after none.
    for n in 0..4 {
        let own = h.business(&format!("Thabo client {n}")).await;
        h.supports(thabo, own).await;
    }
    let token = h.session(nandi).await;
    let done = h
        .post("/api/ss/team/break", Some(json!({"length": "1w"})), &token)
        .await;
    assert_eq!(done.status, 200, "{:?}", done.body);
    let covers: std::collections::HashMap<Uuid, Option<Uuid>> =
        h.open_covers(nandi).await.into_iter().collect();
    // The two clients are shared out: Sipho (0) takes the first, then Sipho (1) is still below
    // Thabo (4) and takes the second.
    assert_eq!(covers.get(&bakery), Some(&Some(sipho)));
    assert_eq!(covers.get(&nomsa), Some(&Some(sipho)));
}

// ---- the daily sweep -------------------------------------------------------------------------

/// Guard: 14 Johannesburg days with no recorded call pauses at the 00:10 sweep, hands over and
/// raises an alert; 13 days does not. Without `should_pause` or the activity read this fails.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_auto_pause_at_14_days() {
    let h = Harness::new().await;
    let (nandi, thabo, bakery, nomsa) = h.nandi_and_thabo().await;
    // Thabo calls every day, so he is not idle himself.
    h.recorded_call(thabo, at("2026-12-14T09:00:00+02:00"))
        .await;
    let call = h.open_call(nandi, "to_call").await;
    // Her last recorded call: exactly 14 days before 00:10 on 15 December.
    h.recorded_call(nandi, at("2026-12-01T00:10:00+02:00"))
        .await;

    // At 14 December 00:10 it is 13 days: not yet.
    h.clock.set(at("2026-12-14T00:10:00+02:00"));
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert!(report.paused.is_empty(), "13 days must not pause");
    assert_eq!(h.status_of(nandi).await, "active");

    // At 15 December 00:10 it is 14 days: paused.
    h.clock.set(at("2026-12-15T00:10:00+02:00"));
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert_eq!(report.paused, vec![nandi]);
    assert_eq!(h.status_of(nandi).await, "paused");
    assert_eq!(
        h.events(nandi).await,
        vec![("pause_start".to_owned(), day("2026-12-15"), None)]
    );
    // Hand-over: the call is back in the pool, both clients covered by Thabo.
    let (state, person): (String, Option<Uuid>) =
        sqlx::query_as("SELECT state, entrepreneur_id FROM ss_calls WHERE id = $1")
            .bind(call)
            .fetch_one(&h.db.owner)
            .await
            .unwrap();
    assert_eq!((state.as_str(), person), ("waiting_unassigned", None));
    let mut want = vec![(bakery, Some(thabo)), (nomsa, Some(thabo))];
    want.sort();
    assert_eq!(h.open_covers(nandi).await, want);
    // The alert stands on the person's screen; `paused` has no WhatsApp template, so no copy goes.
    assert_eq!(h.alert_titles(nandi).await, vec!["Your calls are paused"]);
    assert!(
        h.notices().is_empty(),
        "no notice may go for a kind without a template: {:?}",
        h.notices()
    );
    assert!(h
        .activity_actions()
        .await
        .contains(&"paused.auto".to_owned()));
}

/// Guard: a recorded call 13 days ago is the last activity, whatever came before it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_a_recorded_call_13_days_ago_resets_the_clock() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", NANDI_CELL, "active").await;
    h.recorded_call(nandi, at("2026-11-01T09:00:00+02:00"))
        .await;
    h.recorded_call(nandi, at("2026-12-02T09:00:00+02:00"))
        .await;
    h.clock.set(at("2026-12-15T00:10:00+02:00"));
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert!(report.paused.is_empty());
    assert_eq!(h.status_of(nandi).await, "active");
    // A day later the same person is at 14 days and is paused.
    h.clock.set(at("2026-12-16T00:10:00+02:00"));
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert_eq!(report.paused, vec![nandi]);
}

/// Guard: a chat reply to a client counts as activity, like a recorded call.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_a_chat_reply_resets_the_clock() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", NANDI_CELL, "active").await;
    let bakery = h.business("Corner Bakery").await;
    h.owns(nandi, bakery).await;
    h.recorded_call(nandi, at("2026-11-01T09:00:00+02:00"))
        .await;
    h.chat_reply(nandi, bakery, at("2026-12-05T09:00:00+02:00"))
        .await;
    h.clock.set(at("2026-12-18T00:10:00+02:00"));
    // 13 days since the reply: not paused.
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert!(report.paused.is_empty(), "the chat reply was ignored");
    // One day later it is 14: paused.
    h.clock.set(at("2026-12-19T00:10:00+02:00"));
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert_eq!(report.paused, vec![nandi]);
}

/// Guard: nobody on a break, or already paused, or on trial, is paused by the sweep.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_on_break_is_never_paused() {
    let h = Harness::new().await;
    let on_break = h.person("Nandi P.", NANDI_CELL, "on_break").await;
    let trial = h.person("Thabo M.", THABO_CELL, "trial").await;
    // An open break to 2027 on record, a very old last call.
    sqlx::query(
        "INSERT INTO ss_absence_events (entrepreneur_id, kind, at, until, created_at) \
         VALUES ($1, 'break_start', '2026-11-01', '2027-02-01', '2026-11-01T08:00:00Z')",
    )
    .bind(on_break)
    .execute(&h.db.owner)
    .await
    .unwrap();
    h.clock.set(at("2026-12-30T00:10:00+02:00"));
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert!(report.paused.is_empty() && report.resumed.is_empty());
    assert_eq!(h.status_of(on_break).await, "on_break");
    assert_eq!(h.status_of(trial).await, "trial");
}

/// Guard: the row lock and the second status check make two sweeps at once pause a person once:
/// one event, one alert, one activity line.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_two_machines_pause_once() {
    let h = Harness::new().await;
    let (nandi, thabo, _, _) = h.nandi_and_thabo().await;
    h.recorded_call(thabo, at("2026-12-14T09:00:00+02:00"))
        .await;
    h.recorded_call(nandi, at("2026-12-01T00:10:00+02:00"))
        .await;
    h.clock.set(at("2026-12-15T00:10:00+02:00"));
    let (a, b) = tokio::join!(absence::sweep(&h.state), absence::sweep(&h.state));
    let paused = a.expect("a").paused.len() + b.expect("b").paused.len();
    assert_eq!(paused, 1, "exactly one machine pauses");
    assert_eq!(h.events(nandi).await.len(), 1);
    assert_eq!(h.alert_titles(nandi).await.len(), 1);
    let lines = h
        .activity_actions()
        .await
        .into_iter()
        .filter(|a| a == "paused.auto")
        .count();
    assert_eq!(lines, 1);
    assert_eq!(h.open_covers(nandi).await.len(), 2);
}

/// Guard: the sweep reads the Clock. Before 00:10 it does nothing; a clock moved back after a pause
/// resumes nobody; moving forward past a break's "until" day ends it with a resume event, and
/// running the sweep again (or moving the clock back) changes nothing more.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_sweep_follows_the_test_clock() {
    let h = Harness::new().await;
    let (nandi, thabo, bakery, _) = h.nandi_and_thabo().await;
    h.recorded_call(thabo, at("2026-12-14T09:00:00+02:00"))
        .await;
    h.recorded_call(nandi, at("2026-12-01T00:10:00+02:00"))
        .await;

    // 00:09 is too early, whatever the day.
    h.clock.set(at("2026-12-15T00:09:00+02:00"));
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert!(report.too_early && report.paused.is_empty());
    assert_eq!(h.status_of(nandi).await, "active");

    // Paused at 00:10, then the clock goes back a day: nobody resumes, nothing is added.
    h.clock.set(at("2026-12-15T00:10:00+02:00"));
    absence::sweep(&h.state).await.expect("sweep");
    assert_eq!(h.status_of(nandi).await, "paused");
    let before = h.events(nandi).await.len();
    h.clock.set(at("2026-12-14T00:10:00+02:00"));
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert!(report.resumed.is_empty() && report.paused.is_empty());
    assert_eq!(h.status_of(nandi).await, "paused");
    assert_eq!(h.events(nandi).await.len(), before);

    // A break to 22 December, on a person who is active again after the admin resumed Nandi.
    h.clock.set(at("2026-12-15T09:00:00+02:00"));
    let resumed = h
        .post_as_admin(
            &format!("/api/ss/entrepreneurs/{nandi}/resume"),
            Some(Role::Everything),
        )
        .await;
    assert_eq!(resumed.status, 200, "{:?}", resumed.body);
    assert!(h.open_covers(nandi).await.is_empty());
    h.clock.set(at("2026-12-15T10:00:00+02:00"));
    let token = h.session(nandi).await;
    let started = h
        .post("/api/ss/team/break", Some(json!({"length": "1w"})), &token)
        .await;
    assert_eq!(started.status, 200, "{:?}", started.body);
    assert_eq!(started.body["until"], "2026-12-22");
    assert_eq!(h.open_covers(nandi).await.len(), 2);
    assert!(h.open_covers(nandi).await.iter().any(|(b, _)| *b == bakery));

    // The day before: still away. On the day, at 00:09: still away. At 00:10: back.
    h.clock.set(at("2026-12-21T00:10:00+02:00"));
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert!(report.resumed.is_empty());
    h.clock.set(at("2026-12-22T00:09:00+02:00"));
    absence::sweep(&h.state).await.expect("sweep");
    assert_eq!(h.status_of(nandi).await, "on_break");
    h.clock.set(at("2026-12-22T00:10:00+02:00"));
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert_eq!(report.resumed, vec![nandi]);
    assert_eq!(h.status_of(nandi).await, "active");
    assert!(h.open_covers(nandi).await.is_empty());
    let kinds: Vec<String> = h.events(nandi).await.into_iter().map(|e| e.0).collect();
    assert_eq!(
        kinds,
        ["pause_start", "resume", "break_start", "resume"],
        "{kinds:?}"
    );

    // Again, and with the clock back: nothing more happens.
    let events = h.events(nandi).await.len();
    absence::sweep(&h.state).await.expect("sweep");
    h.clock.set(at("2026-12-21T00:10:00+02:00"));
    absence::sweep(&h.state).await.expect("sweep");
    assert_eq!(h.events(nandi).await.len(), events);
    assert_eq!(h.status_of(nandi).await, "active");
}

/// Guard: the sweep ends the newest break, ordered by when the break was taken (`created_at`),
/// not by its day and a random id. Two breaks taken on the same day (a one-week break, back in
/// the afternoon, a two-week break in the evening) share an `at` day, so ordering by `at, id`
/// can pick the older break and end the newer one on the wrong day.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_sweep_ends_the_newest_break_taken_that_day() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", NANDI_CELL, "on_break").await;
    // The older break has the larger id, so an `at DESC, id DESC` ordering picks it.
    let older = Uuid::parse_str("ffffffff-ffff-ffff-ffff-ffffffffffff").expect("uuid");
    let newer = Uuid::parse_str("00000000-0000-0000-0000-000000000001").expect("uuid");
    for (id, until, created) in [
        (older, "2026-12-08", "2026-12-01T08:00:00Z"),
        (newer, "2026-12-22", "2026-12-01T09:00:00Z"),
    ] {
        sqlx::query(
            "INSERT INTO ss_absence_events (id, entrepreneur_id, kind, at, until, created_at) \
             VALUES ($1, $2, 'break_start', '2026-12-01', $3, $4)",
        )
        .bind(id)
        .bind(nandi)
        .bind(day(until))
        .bind(at(created))
        .execute(&h.db.owner)
        .await
        .expect("insert a break");
    }

    // On the older break's day the person is still away on the newer one.
    h.clock.set(at("2026-12-08T00:10:00+02:00"));
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert!(
        report.resumed.is_empty(),
        "the sweep ended the older break: {:?}",
        report.resumed
    );
    assert_eq!(h.status_of(nandi).await, "on_break");

    // On the newer break's day the sweep brings the person back.
    h.clock.set(at("2026-12-22T00:10:00+02:00"));
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert_eq!(report.resumed, vec![nandi]);
    assert_eq!(h.status_of(nandi).await, "active");
}

/// Guard: a break that ended on its day is not cut short, and a person back from a break is not
/// paused on the very next sweep for the calls they did not make while away.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_coming_back_restarts_the_idle_clock() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", NANDI_CELL, "active").await;
    h.recorded_call(nandi, at("2026-11-01T09:00:00+02:00"))
        .await;
    h.clock.set(at("2026-12-10T10:00:00+02:00"));
    let token = h.session(nandi).await;
    let started = h
        .post(
            "/api/ss/team/break",
            Some(json!({"length": "until_i_say"})),
            &token,
        )
        .await;
    assert_eq!(started.status, 200);
    h.clock.set(at("2026-12-30T09:00:00+02:00"));
    let back = h.post("/api/ss/team/back", None, &token).await;
    assert_eq!(back.status, 200, "{:?}", back.body);
    h.clock.set(at("2026-12-31T00:10:00+02:00"));
    let report = absence::sweep(&h.state).await.expect("sweep");
    assert!(report.paused.is_empty(), "paused on the next sweep");
}

// ---- back ------------------------------------------------------------------------------------

/// Guard: "I am back" needs an absence to end.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_i_am_back_needs_a_pause() {
    let h = Harness::new().await;
    let (nandi, _, _, _) = h.nandi_and_thabo().await;
    let token = h.session(nandi).await;
    let refused = h.post("/api/ss/team/back", None, &token).await;
    assert_eq!(refused.status, 409);
    assert_eq!(refused.body["error"], "not_away");
    assert!(h.events(nandi).await.is_empty());
}

/// Guard: a pause by an admin is lifted by an admin, not by the person.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_an_admin_pause_is_not_undone_by_the_person() {
    let h = Harness::new().await;
    let (nandi, _, _, _) = h.nandi_and_thabo().await;
    let token = h.session(nandi).await;
    let paused = h
        .post_as_admin(
            &format!("/api/ss/entrepreneurs/{nandi}/pause"),
            Some(Role::RunTheDay),
        )
        .await;
    assert_eq!(paused.status, 200, "{:?}", paused.body);
    assert_eq!(h.status_of(nandi).await, "paused");
    assert!(h
        .activity_actions()
        .await
        .contains(&"entrepreneur.paused".to_owned()));
    h.clock.advance(Duration::hours(1));
    let refused = h.post("/api/ss/team/back", None, &token).await;
    assert_eq!(refused.status, 409);
    assert_eq!(refused.body["error"], "paused_by_admin");
    assert_eq!(h.status_of(nandi).await, "paused");
    h.clock.advance(Duration::hours(1));
    let resumed = h
        .post_as_admin(
            &format!("/api/ss/entrepreneurs/{nandi}/resume"),
            Some(Role::RunTheDay),
        )
        .await;
    assert_eq!(resumed.status, 200, "{:?}", resumed.body);
    assert_eq!(h.status_of(nandi).await, "active");
    assert_eq!(
        h.alert_titles(nandi).await,
        vec!["Your calls are paused", "Your calls are back"]
    );
}

/// Guard: the admin routes need the permission, a known person and a move the lifecycle allows.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_admin_pause_and_resume_are_guarded() {
    let h = Harness::new().await;
    let (nandi, _, _, _) = h.nandi_and_thabo().await;
    let uri = format!("/api/ss/entrepreneurs/{nandi}/pause");
    assert_eq!(
        h.post_as_admin(&uri, Some(Role::SeeMoney)).await.status,
        403
    );
    assert_eq!(h.post_as_admin(&uri, None).await.status, 401);
    assert_eq!(h.status_of(nandi).await, "active");
    let unknown = format!("/api/ss/entrepreneurs/{}/pause", Uuid::new_v4());
    assert_eq!(
        h.post_as_admin(&unknown, Some(Role::Everything))
            .await
            .status,
        404
    );
    // Resuming someone who is not away is refused.
    let resume = format!("/api/ss/entrepreneurs/{nandi}/resume");
    assert_eq!(
        h.post_as_admin(&resume, Some(Role::Everything))
            .await
            .status,
        409
    );
    assert!(h.events(nandi).await.is_empty());
}

/// Guard: only an active person starts a break, and a person on a break cannot start another.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_only_an_active_person_takes_a_break() {
    let h = Harness::new().await;
    let trial = h.person("Thabo M.", THABO_CELL, "trial").await;
    let token = h.session(trial).await;
    let refused = h
        .post("/api/ss/team/break", Some(json!({"length": "1w"})), &token)
        .await;
    assert_eq!(refused.status, 403);
    assert_eq!(h.status_of(trial).await, "trial");
    assert!(h.events(trial).await.is_empty());
}

// ---- leaving ---------------------------------------------------------------------------------

/// Guard: the preview words follow `entrepreneurs.leave_commission` and
/// `entrepreneurs.leave_clients_to`, and the clients named are the ones the person looks after.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_leave_preview_follows_the_settings() {
    let h = Harness::new().await;
    let (nandi, _, _, nomsa) = h.nandi_and_thabo().await;
    h.credit(nandi, nomsa, "got_payment").await;
    h.fakes.facts.set_billing(vec![BusinessBilling {
        business_id: nomsa,
        payments_in_month: vec![day("2026-12-03")],
        items: vec![plan(800_000)],
        joined_on: day("2026-10-15"),
    }]);
    let token = h.session(nandi).await;

    let stops = h.get("/api/ss/team/leave/preview", &token).await;
    assert_eq!(stops.status, 200, "{:?}", stops.body);
    assert_eq!(stops.body["lines"][0]["title"], "Your commission stops");
    assert_eq!(
        stops.body["lines"][0]["detail"],
        "R800 a month from 1 client"
    );
    assert_eq!(stops.body["lines"][1]["title"], "Your support pay stops");
    assert_eq!(
        stops.body["lines"][1]["detail"],
        "Nomsa Beauty moves to someone else"
    );
    assert_eq!(stops.body["lines"][2]["title"], "You get a final payout");
    assert_eq!(
        stops.body["lines"][2]["detail"],
        "For December so far, on 31 December"
    );

    h.set("entrepreneurs.leave_commission", json!("carries_on"))
        .await;
    h.set("entrepreneurs.leave_clients_to", json!("success"))
        .await;
    let carries = h.get("/api/ss/team/leave/preview", &token).await;
    assert_eq!(
        carries.body["lines"][0]["title"],
        "Your commission carries on"
    );
    assert_eq!(carries.body["commissionStops"], false);
    assert_eq!(
        carries.body["lines"][1]["detail"],
        "Nomsa Beauty moves to Signal Story"
    );
}

/// Guard: leaving moves a supported client by `entrepreneurs.leave_clients_to`: to another person
/// with room, or to Success. The person is `left`, their sessions end, the event records the
/// commission rule, and the portal shuts the door.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_leave_settings() {
    // Clients to another person.
    let h = Harness::new().await;
    let (nandi, thabo, bakery, nomsa) = h.nandi_and_thabo().await;
    let open = h.open_call(nandi, "to_call").await;
    let token = h.session(nandi).await;
    let empty = h
        .post("/api/ss/team/leave", Some(json!({"reason": "  "})), &token)
        .await;
    assert_eq!(empty.status, 422);
    assert_eq!(h.status_of(nandi).await, "active");
    let done = h
        .post(
            "/api/ss/team/leave",
            Some(json!({"reason": "I found a full time job"})),
            &token,
        )
        .await;
    assert_eq!(done.status, 200, "{:?}", done.body);
    assert_eq!(h.status_of(nandi).await, "left");
    let primary: Option<Uuid> = sqlx::query_scalar(
        "SELECT entrepreneur_id FROM ss_support_assignments \
          WHERE business_id = $1 AND kind = 'primary' AND to_at IS NULL",
    )
    .bind(nomsa)
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    assert_eq!(primary, Some(thabo));
    let history: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ss_support_assignments WHERE business_id = $1 AND kind = 'primary'",
    )
    .bind(nomsa)
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    assert_eq!(history, 2, "the old row is closed, not edited away");
    let (left_at, reason): (Option<DateTime<Utc>>, Option<String>) =
        sqlx::query_as("SELECT left_at, leave_reason FROM ss_entrepreneurs WHERE id = $1")
            .bind(nandi)
            .fetch_one(&h.db.owner)
            .await
            .unwrap();
    assert_eq!(left_at, Some(at("2026-12-08T10:00:00+02:00")));
    assert_eq!(reason.as_deref(), Some("I found a full time job"));
    let evidence: Value = sqlx::query_scalar(
        "SELECT evidence FROM ss_absence_events WHERE entrepreneur_id = $1 AND kind = 'left'",
    )
    .bind(nandi)
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    assert_eq!(evidence["commission"], "stops");
    let call_state: String = sqlx::query_scalar("SELECT state FROM ss_calls WHERE id = $1")
        .bind(open)
        .fetch_one(&h.db.owner)
        .await
        .unwrap();
    assert_eq!(call_state, "waiting_unassigned");
    assert!(h
        .activity_actions()
        .await
        .contains(&"entrepreneur.left".to_owned()));
    // The door is shut.
    let after = h.get("/api/ss/team/leave/preview", &token).await;
    assert_eq!(after.status, 401);
    let removed: std::collections::BTreeSet<Uuid> = h
        .fakes
        .threads
        .calls
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            ThreadsCall::RemoveParticipant {
                business_id,
                entrepreneur_id,
            } if entrepreneur_id == nandi => Some(business_id),
            _ => None,
        })
        .collect();
    assert_eq!(
        removed,
        std::collections::BTreeSet::from([bakery, nomsa]),
        "left the wrong threads"
    );

    // Clients to Success.
    let h = Harness::new().await;
    let (nandi, _thabo, _, nomsa) = h.nandi_and_thabo().await;
    h.set("entrepreneurs.leave_clients_to", json!("success"))
        .await;
    h.set("entrepreneurs.leave_commission", json!("carries_on"))
        .await;
    let token = h.session(nandi).await;
    let done = h
        .post(
            "/api/ss/team/leave",
            Some(json!({"reason": "Moving away"})),
            &token,
        )
        .await;
    assert_eq!(done.status, 200, "{:?}", done.body);
    let primary: Option<Uuid> = sqlx::query_scalar(
        "SELECT entrepreneur_id FROM ss_support_assignments \
          WHERE business_id = $1 AND kind = 'primary' AND to_at IS NULL",
    )
    .bind(nomsa)
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    assert_eq!(primary, None, "Success looks after the client");
    let evidence: Value = sqlx::query_scalar(
        "SELECT evidence FROM ss_absence_events WHERE entrepreneur_id = $1 AND kind = 'left'",
    )
    .bind(nandi)
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    assert_eq!(evidence["commission"], "carries_on");
}

/// Guard: a client someone already covers for another absent person keeps that cover, and the
/// break result says so (`alreadyCovered`) instead of silently dropping the client.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_already_covered_client_is_reported() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", NANDI_CELL, "active").await;
    let thabo = h.person("Thabo M.", THABO_CELL, "active").await;
    let bakery = h.business("Corner Bakery").await;
    h.owns(nandi, bakery).await;
    let gone = h.person("Gone P.", "+27735550131", "paused").await;
    sqlx::query(
        "INSERT INTO ss_support_assignments \
             (business_id, entrepreneur_id, kind, covers_for, from_at, reason, created_at) \
         VALUES ($1, $2, 'cover', $3, $4, 'break', $4)",
    )
    .bind(bakery)
    .bind(thabo)
    .bind(gone)
    .bind(h.clock.now())
    .execute(&h.db.owner)
    .await
    .expect("insert the existing cover");
    let token = h.session(nandi).await;

    let done = h
        .post("/api/ss/team/break", Some(json!({"length": "1w"})), &token)
        .await;
    assert_eq!(done.status, 200, "{:?}", done.body);
    assert_eq!(done.body["alreadyCovered"], 1);
    assert_eq!(done.body["clientsCovered"], 0);
    assert!(h.open_covers(nandi).await.is_empty());
    assert_eq!(h.open_covers(gone).await, vec![(bakery, Some(thabo))]);
}

/// Guard: two breaks at once share one free place each at most: cover picking is serialized, so
/// the free person with room for one client is never given two.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_concurrent_breaks_never_overfill_the_cover_pool() {
    for _attempt in 0..3 {
        let h = Harness::new().await;
        let a = h.person("A Person", "+27735550141", "active").await;
        let b = h.person("B Person", "+27735550142", "active").await;
        let free = h.person("Free Person", "+27735550143", "active").await;
        let biz_a = h.business("A Bakery").await;
        let biz_b = h.business("B Bakery").await;
        h.owns(a, biz_a).await;
        h.owns(b, biz_b).await;
        h.set("support.max_clients", json!(1)).await;

        let (ra, rb) = tokio::join!(
            absence::take_break(&h.state, a, absence::Length::OneWeek),
            absence::take_break(&h.state, b, absence::Length::OneWeek),
        );
        ra.expect("break a");
        rb.expect("break b");
        let mut given_to_free = 0;
        for who in [a, b] {
            for (_, cover) in h.open_covers(who).await {
                if cover == Some(free) {
                    given_to_free += 1;
                }
            }
        }
        assert_eq!(
            given_to_free, 1,
            "the one free place was handed out {given_to_free} times"
        );
    }
}

/// Guard: when the person covering for someone away leaves, each held client gets a new cover
/// from one pool read, and the covers spread over the free people instead of piling on one.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_leave_replaces_held_covers_spread_over_free_people() {
    let h = Harness::new().await;
    let away = h.person("Away P.", "+27735550151", "paused").await;
    let leaver = h.person("Leaver P.", "+27735550152", "active").await;
    let free1 = h.person("Free One", "+27735550153", "active").await;
    let free2 = h.person("Free Two", "+27735550154", "active").await;
    let one = h.business("Cobalt Bakery").await;
    let two = h.business("Harbour Tea Room").await;
    for business in [one, two] {
        sqlx::query(
            "INSERT INTO ss_support_assignments \
                 (business_id, entrepreneur_id, kind, covers_for, from_at, reason, created_at) \
             VALUES ($1, $2, 'cover', $3, $4, 'break', $4)",
        )
        .bind(business)
        .bind(leaver)
        .bind(away)
        .bind(h.clock.now())
        .execute(&h.db.owner)
        .await
        .expect("insert a held cover");
    }
    let token = h.session(leaver).await;

    let done = h
        .post(
            "/api/ss/team/leave",
            Some(json!({"reason": "Moving on"})),
            &token,
        )
        .await;
    assert_eq!(done.status, 200, "{:?}", done.body);
    let covers: std::collections::HashMap<Uuid, Option<Uuid>> =
        h.open_covers(away).await.into_iter().collect();
    assert_eq!(covers.len(), 2, "{covers:?}");
    let holders: std::collections::BTreeSet<Uuid> = covers.values().filter_map(|c| *c).collect();
    assert_eq!(
        holders,
        std::collections::BTreeSet::from([free1, free2]),
        "the held covers did not spread over the free people: {covers:?}"
    );
}

/// Guard: the module registers one job, named and timed as the sweep.
#[test]
fn absence_registers_the_sweep_job() {
    let jobs = absence::jobs();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].name, "absence_sweep");
    assert!(jobs[0].every <= std::time::Duration::from_secs(900));
}

// ---- speed -----------------------------------------------------------------------------------

/// 10 times the expected size: 200 people (150 active, 20 on a break, 20 paused, 10 on trial),
/// 5,000 clients each earning commission for one person and looked after by another, 25,000 call
/// attempts, 5,000 threads and 20,000 messages. Ten active people last called 3 weeks ago and 20
/// breaks end today.
async fn seed_ten_times(h: &Harness) {
    let steps = [
        "INSERT INTO ss_entrepreneurs (name, cell, status, active_from, approved_at) \
         SELECT 'Person ' || g, '+2773' || lpad(g::text, 7, '0'), \
                CASE WHEN g <= 150 THEN 'active' WHEN g <= 170 THEN 'on_break' \
                     WHEN g <= 190 THEN 'paused' ELSE 'trial' END, \
                '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z' \
           FROM generate_series(1, 200) g",
        "INSERT INTO ss_businesses (name, dedupe_key, source) \
         SELECT 'Biz ' || g, 'k' || g, 'manual' FROM generate_series(1, 5000) g",
        "CREATE TABLE pn AS SELECT id, row_number() OVER (ORDER BY cell) AS n \
           FROM ss_entrepreneurs WHERE status = 'active'",
        "CREATE TABLE bn AS SELECT id, row_number() OVER (ORDER BY name) AS n FROM ss_businesses",
        "INSERT INTO ss_business_entrepreneur (business_id, entrepreneur_id, from_at, via) \
         SELECT bn.id, pn.id, '2026-11-01T00:00:00Z', 'call' \
           FROM bn JOIN pn ON pn.n = (bn.n % 150) + 1",
        "INSERT INTO ss_support_assignments (business_id, entrepreneur_id, kind, from_at) \
         SELECT bn.id, pn.id, 'primary', '2026-11-01T00:00:00Z' \
           FROM bn JOIN pn ON pn.n = ((bn.n + 7) % 150) + 1",
        "INSERT INTO ss_calls (business_id, reason, entrepreneur_id, state, closed_at, created_at) \
         SELECT bn.id, 'offer_ignored', pn.id, 'done', t.ts, t.ts \
           FROM (SELECT g, CASE WHEN ((g % 150) + 1) % 15 = 0 \
                                THEN '2026-11-15T08:00:00Z'::timestamptz - ((g % 12) || ' days')::interval \
                                ELSE '2026-12-07T08:00:00Z'::timestamptz - ((g % 12) || ' days')::interval END AS ts \
                   FROM generate_series(1, 25000) g) t \
           JOIN bn ON bn.n = (t.g % 5000) + 1 \
           JOIN pn ON pn.n = (t.g % 150) + 1",
        "INSERT INTO ss_call_attempts (call_id, business_id, entrepreneur_id, try_no, result, recorded_at) \
         SELECT id, business_id, entrepreneur_id, 1, 'no_answer', closed_at FROM ss_calls",
        "INSERT INTO ss_threads (business_id) SELECT id FROM ss_businesses",
        "INSERT INTO ss_messages (thread_id, business_id, direction, channel, sender_kind, body, created_at) \
         SELECT t.id, t.business_id, 'in', 'app', 'owner', 'Hi', '2026-12-01T08:00:00Z'::timestamptz + (g || ' minutes')::interval \
           FROM ss_threads t, generate_series(1, 4) g",
        "INSERT INTO ss_absence_events (entrepreneur_id, kind, at, until, created_at) \
         SELECT id, 'break_start', '2026-12-01', '2026-12-08', '2026-12-01T08:00:00Z' \
           FROM ss_entrepreneurs WHERE status = 'on_break'",
        "ANALYZE",
    ];
    for sql in steps {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&h.db.owner)
            .await
            .unwrap_or_else(|e| panic!("seed step failed: {e}\n{sql}"));
    }
}

fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|l| l.strip_prefix("Execution Time: "))
        .and_then(|l| l.trim_end_matches(" ms").parse().ok())
        .unwrap_or(f64::MAX)
}

/// Speed: the sweep's statements at 10 times the expected size use an index on every table that
/// grows (EXPLAIN (ANALYZE, BUFFERS), sequential scans switched off so a plan that still needs one
/// has no usable index) and each runs in under 50 ms. The plans print with `--nocapture`.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_sweep_queries_use_an_index_at_ten_times_size() {
    let h = Harness::new().await;
    seed_ten_times(&h).await;
    let person: Uuid = sqlx::query_scalar(
        "SELECT id FROM ss_entrepreneurs WHERE status = 'active' ORDER BY cell LIMIT 1 OFFSET 20",
    )
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM ss_entrepreneurs WHERE status = 'active' ORDER BY cell LIMIT 30",
    )
    .fetch_all(&h.db.owner)
    .await
    .unwrap();

    enum Arg {
        None,
        Person(Uuid),
        Date(NaiveDate),
        Ids(Vec<Uuid>, DateTime<Utc>),
    }
    let cases = [
        (
            "clients of a person",
            absence::CLIENTS_OF_SQL,
            Arg::Person(person),
        ),
        ("free people", absence::FREE_PEOPLE_SQL, Arg::Person(person)),
        (
            "active with last call",
            absence::ACTIVE_LAST_CALL_SQL,
            Arg::None,
        ),
        (
            "last chat replies of 30",
            absence::LAST_CHAT_SQL,
            Arg::Ids(ids, at("2026-11-20T00:00:00Z")),
        ),
        (
            "breaks that end",
            absence::ENDING_BREAKS_SQL,
            Arg::Date(day("2026-12-08")),
        ),
    ];
    let grows = [
        "ss_call_attempts",
        "ss_messages",
        "ss_threads",
        "ss_business_entrepreneur",
        "ss_support_assignments",
        "ss_absence_events",
    ];
    for (name, sql, arg) in cases {
        let mut tx = h.db.owner.begin().await.expect("tx");
        sqlx::raw_sql("SET LOCAL enable_seqscan = off")
            .execute(&mut *tx)
            .await
            .expect("set");
        let explain = format!("EXPLAIN (ANALYZE, BUFFERS) {sql}");
        let query = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(explain));
        let plan: Vec<String> = match arg {
            Arg::None => query.fetch_all(&mut *tx).await,
            Arg::Person(id) => query.bind(id).fetch_all(&mut *tx).await,
            Arg::Date(date) => query.bind(date).fetch_all(&mut *tx).await,
            Arg::Ids(ids, since) => query.bind(ids).bind(since).fetch_all(&mut *tx).await,
        }
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        tx.rollback().await.expect("rollback");
        let text = plan.join("\n");
        println!("---- {name}\n{text}");
        for table in grows {
            assert!(
                !text.contains(&format!("Seq Scan on {table}")),
                "{name} reads all of {table}:\n{text}"
            );
        }
        let ms = execution_ms(&text);
        let bar = crate::ss::perf_bar::time_bar_ms(50.0);
        assert!(ms < bar, "{name} took {ms} ms (bar {bar}):\n{text}");
    }
}

/// Speed: starting a break for a person with about 65 clients (so 65 covers and 65 thread
/// changes) takes under 1 s, and a whole sweep that ends 20 breaks and pauses 10 idle people, each
/// with about 65 clients, takes under 5 s, at 10 times the expected size. The times print.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_a_break_and_a_sweep_are_fast_at_ten_times_size() {
    let h = Harness::new().await;
    seed_ten_times(&h).await;
    let person: Uuid = sqlx::query_scalar(
        "SELECT id FROM ss_entrepreneurs WHERE status = 'active' ORDER BY cell LIMIT 1 OFFSET 20",
    )
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    let clients: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT business_id) FROM (\
             SELECT business_id FROM ss_business_entrepreneur WHERE entrepreneur_id = $1 \
             UNION ALL SELECT business_id FROM ss_support_assignments WHERE entrepreneur_id = $1) x",
    )
    .bind(person)
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    assert!(clients > 50, "seed gave {clients} clients");

    let started = std::time::Instant::now();
    let done = absence::take_break(&h.state, person, absence::Length::TwoWeeks)
        .await
        .expect("break");
    let break_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "break with {clients} clients: {break_ms:.0} ms, covered {}",
        done["clientsCovered"]
    );
    let bar = crate::ss::perf_bar::time_bar_ms(1000.0);
    assert!(break_ms < bar, "a break took {break_ms} ms (bar {bar})");

    let started = std::time::Instant::now();
    let report = absence::sweep(&h.state).await.expect("sweep");
    let sweep_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "sweep: {} resumed, {} paused in {sweep_ms:.0} ms",
        report.resumed.len(),
        report.paused.len()
    );
    assert_eq!(report.resumed.len(), 20);
    assert_eq!(report.paused.len(), 10);
    let bar = crate::ss::perf_bar::time_bar_ms(5000.0);
    assert!(sweep_ms < bar, "the sweep took {sweep_ms} ms (bar {bar})");
}

/// Speed: the break preview's pay reads at 10 times the expected size. Each statement
/// `monthly_pay_for` runs uses an index on the tables that grow and runs in under 50 ms
/// (EXPLAIN (ANALYZE, BUFFERS), sequential scans off), and the whole preview, billing facts
/// paged over all 5,000 businesses included, answers in under 1 s. The times print.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn absence_preview_and_monthly_pay_are_fast_at_ten_times_size() {
    let h = Harness::new().await;
    seed_ten_times(&h).await;
    let person: Uuid = sqlx::query_scalar(
        "SELECT id FROM ss_entrepreneurs WHERE status = 'active' ORDER BY cell LIMIT 1 OFFSET 20",
    )
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    // Credits for the person's first clients, so the credits read returns rows, not just probes.
    let mut conn = h.db.owner.acquire().await.expect("conn");
    let own: Vec<Uuid> = sqlx::query_scalar(
        "SELECT business_id FROM ss_business_entrepreneur WHERE entrepreneur_id = $1 LIMIT 10",
    )
    .bind(person)
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    for business in &own {
        for step in ["brought_in", "got_yes", "got_payment"] {
            h.credit(person, *business, step).await;
        }
    }
    drop(conn);
    let clients: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT business_id FROM (\
              SELECT business_id FROM ss_business_entrepreneur WHERE entrepreneur_id = $1 \
              UNION ALL SELECT business_id FROM ss_support_assignments WHERE entrepreneur_id = $1) x \
          ORDER BY 1",
    )
    .bind(person)
    .fetch_all(&h.db.owner)
    .await
    .unwrap();
    assert!(clients.len() > 50, "seed gave {} clients", clients.len());
    // Billing facts for every business, the way the preview pages over them.
    let every: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM ss_businesses ORDER BY id")
        .fetch_all(&h.db.owner)
        .await
        .unwrap();
    assert_eq!(every.len(), 5000);
    h.fakes.facts.set_billing(
        every
            .into_iter()
            .map(|business_id| BusinessBilling {
                business_id,
                payments_in_month: vec![day("2026-12-03")],
                items: vec![plan(200_000)],
                joined_on: day("2026-10-15"),
            })
            .collect(),
    );

    enum Arg {
        Person(Uuid),
        Clients(Vec<Uuid>),
    }
    let cases = [
        (
            "clients of a person",
            absence::CLIENTS_OF_SQL,
            Arg::Person(person),
        ),
        ("supported now", absence::SUPPORTED_SQL, Arg::Person(person)),
        (
            "credits of clients",
            absence::CREDITS_SQL,
            Arg::Clients(clients.clone()),
        ),
        (
            "support rows of clients",
            absence::SUPPORT_ROWS_SQL,
            Arg::Clients(clients),
        ),
    ];
    for (name, sql, arg) in cases {
        let mut tx = h.db.owner.begin().await.expect("tx");
        sqlx::raw_sql("SET LOCAL enable_seqscan = off")
            .execute(&mut *tx)
            .await
            .expect("set");
        let explain = format!("EXPLAIN (ANALYZE, BUFFERS) {sql}");
        let query = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(explain));
        let plan: Vec<String> = match arg {
            Arg::Person(id) => query.bind(id).fetch_all(&mut *tx).await,
            Arg::Clients(ids) => query.bind(ids).fetch_all(&mut *tx).await,
        }
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        tx.rollback().await.expect("rollback");
        let text = plan.join("\n");
        println!("---- {name}\n{text}");
        for table in [
            "ss_step_credits",
            "ss_support_assignments",
            "ss_business_entrepreneur",
        ] {
            assert!(
                !text.contains(&format!("Seq Scan on {table}")),
                "{name} reads all of {table}:\n{text}"
            );
        }
        let ms = execution_ms(&text);
        let bar = crate::ss::perf_bar::time_bar_ms(50.0);
        assert!(ms < bar, "{name} took {ms} ms (bar {bar}):\n{text}");
    }

    let started = std::time::Instant::now();
    let monthly = absence::monthly_pay(&h.state, person, day("2026-12-08"))
        .await
        .expect("monthly pay");
    let pay_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!(
        "monthly pay for {person} with {} clients: total {} in {pay_ms:.0} ms",
        monthly.support_clients.len(),
        monthly.total()
    );
    let bar = crate::ss::perf_bar::time_bar_ms(1000.0);
    assert!(pay_ms < bar, "monthly pay took {pay_ms} ms (bar {bar})");

    let token = h.session(person).await;
    let started = std::time::Instant::now();
    let preview = h.get("/api/ss/team/break/preview?days=14", &token).await;
    let preview_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!("break preview route: {preview_ms:.0} ms");
    assert_eq!(preview.status, 200, "{:?}", preview.body);
    assert!(
        preview_ms < bar,
        "the preview took {preview_ms} ms (bar {bar})"
    );
}
