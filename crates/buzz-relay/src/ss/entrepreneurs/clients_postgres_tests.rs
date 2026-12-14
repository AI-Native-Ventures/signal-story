//! Postgres backed proofs for My clients, the care list, support assignments and offer more
//! (`clients.rs`, `support.rs`). Every test builds the real routes over a fresh database, the
//! recording fake ports and a movable clock, so a refusal comes from the code under test.
//!
//! Test names contain `clients` or `support` so `cargo nextest run -p buzz-relay -E
//! 'test(/clients|support/)'` runs them all. They need Postgres only (the sign-in code store,
//! Redis, is never reached: a session is a row, as `/auth/verify` would have made it).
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
use buzz_db::ss_entrepreneurs::cover_evidence::{note_for, CoverKind};
use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

use super::auth::{self, TeamAuth};
use super::ports::{BusinessBilling, FactsCall, Fakes, Ports};
use super::EntrepreneurState;
use crate::ss::permission::CurrentAdmin;
use crate::ss::test_support::TestDb;

pub(super) const TEAM_HOST: &str = "team.example.test";
pub(super) const TEAM_ORIGIN: &str = "https://team.example.test";

/// A clock a test moves by hand.
pub(super) struct TestClock(Mutex<DateTime<Utc>>);

impl Clock for TestClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().expect("clock")
    }
}

/// What a request got back.
pub(super) struct Answer {
    pub status: u16,
    pub body: Value,
}

impl Answer {
    pub(super) fn error(&self) -> &str {
        self.body["error"].as_str().unwrap_or_default()
    }
}

pub(super) fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).expect("a real date")
}

/// 10:00 UTC is 12:00 in Johannesburg.
pub(super) fn at(y: i32, m: u32, d: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, m, d, 10, 0, 0)
        .single()
        .expect("a real time")
}

/// A plan the client joined on.
pub(super) fn plan(cents: i64, from: NaiveDate) -> BillingItem {
    BillingItem {
        price_cents: cents,
        started_on: from,
        ended_on: None,
        is_support: false,
        is_plan: true,
    }
}

/// The A person for support add-on.
pub(super) fn support_item(cents: i64, from: NaiveDate) -> BillingItem {
    BillingItem {
        price_cents: cents,
        started_on: from,
        ended_on: None,
        is_support: true,
        is_plan: false,
    }
}

pub(super) struct Harness {
    pub db: TestDb,
    pub router: Router,
    pub fakes: Fakes,
    pub clock: Arc<TestClock>,
    pub state: EntrepreneurState,
}

impl Harness {
    /// The routes of this phase over a fresh database, with the clock at 8 December 2026.
    pub(super) async fn new() -> Self {
        let db = TestDb::new().await;
        let redis_url = std::env::var("BUZZ_TEST_REDIS_URL")
            .unwrap_or_else(|_| "redis://127.0.0.1:6379".to_owned());
        // The pool connects on first use, and nothing here reaches Redis.
        let redis = deadpool_redis::Config::from_url(redis_url)
            .create_pool(Some(deadpool_redis::Runtime::Tokio1))
            .expect("redis pool");
        let team = Arc::new(TeamAuth::new(
            redis,
            rand::random::<[u8; 32]>(),
            TEAM_HOST,
            false,
        ));
        let (ports, fakes) = Ports::fakes();
        let clock = Arc::new(TestClock(Mutex::new(at(2026, 12, 8))));
        let state = EntrepreneurState::new(db.app.clone(), ports, clock.clone());
        let router = auth::with_team(super::routes(), team).with_state(state.clone());
        Self {
            db,
            router,
            fakes,
            clock,
            state,
        }
    }

    async fn answer(&self, request: Request<Body>) -> Answer {
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("the router answers");
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), 4 << 20).await.expect("body");
        Answer {
            status,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    /// A request as a signed-in entrepreneur (`token` of [`Harness::session`]).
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

    pub(super) async fn get(&self, uri: &str, token: &str) -> Answer {
        self.send(Method::GET, uri, None, Some(token)).await
    }

    /// A request as a signed-in admin of `role`.
    pub(super) async fn admin(
        &self,
        method: Method,
        uri: &str,
        body: Option<Value>,
        role: Role,
    ) -> Answer {
        let mut request = Request::builder()
            .method(method)
            .uri(uri)
            .extension(CurrentAdmin {
                id: self.db.owner_admin,
                role,
                device_pubkey: "0".repeat(64),
            });
        let body = match body {
            Some(value) => {
                request = request.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        self.answer(request.body(body).expect("request")).await
    }

    /// A person on file with `status`.
    pub(super) async fn person(&self, name: &str, cell: &str, status: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO ss_entrepreneurs (name, cell, status) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(name)
        .bind(cell)
        .bind(status)
        .fetch_one(&self.db.owner)
        .await
        .expect("insert the entrepreneur")
    }

    /// A live portal session for a person, as `/auth/verify` makes one: the cookie token.
    pub(super) async fn session(&self, person: Uuid) -> String {
        let token = format!(
            "{}{}",
            Uuid::new_v4().simple(),
            &Uuid::new_v4().simple().to_string()[..11]
        );
        let now = self.clock.now();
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
        .expect("insert the session");
        token
    }

    /// A business with an owner number (digits only).
    pub(super) async fn business(&self, name: &str, wa_id: Option<&str>) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO ss_businesses (name, contact_name, wa_id, dedupe_key, source, stage) \
             VALUES ($1, $2, $3, $4, 'manual', 'paying') RETURNING id",
        )
        .bind(name)
        .bind(format!(
            "{} Owner",
            name.split_whitespace().next().unwrap_or("A")
        ))
        .bind(wa_id)
        .bind(format!("test:{}", Uuid::new_v4()))
        .fetch_one(&self.db.owner)
        .await
        .expect("insert the business")
    }

    /// A live step credit with evidence.
    pub(super) async fn credit(&self, business: Uuid, step: &str, person: Option<Uuid>) {
        sqlx::query(
            "INSERT INTO ss_step_credits (business_id, step, entrepreneur_id, evidence) \
             VALUES ($1, $2, $3, '{\"kind\": \"link\"}'::jsonb)",
        )
        .bind(business)
        .bind(step)
        .bind(person)
        .execute(&self.db.owner)
        .await
        .expect("insert the credit");
    }

    /// An open assignment of `kind` (`primary` or `cover`) since `from`.
    pub(super) async fn assignment(
        &self,
        business: Uuid,
        person: Option<Uuid>,
        kind: &str,
        covers_for: Option<Uuid>,
        from: DateTime<Utc>,
    ) {
        sqlx::query(
            "INSERT INTO ss_support_assignments (business_id, entrepreneur_id, kind, covers_for, from_at) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(business)
        .bind(person)
        .bind(kind)
        .bind(covers_for)
        .bind(from)
        .execute(&self.db.owner)
        .await
        .expect("insert the assignment");
    }

    /// The person for support add-on (or any kind) bought by a client.
    pub(super) async fn addon(&self, business: Uuid, kind: &str, price_cents: i64) {
        sqlx::query(
            "INSERT INTO ss_addons (business_id, kind, price_cents, status, with_party, started_on) \
             VALUES ($1, $2, $3, 'running', 'person', '2026-12-05')",
        )
        .bind(business)
        .bind(kind)
        .bind(price_cents)
        .execute(&self.db.owner)
        .await
        .expect("insert the add-on");
    }

    /// Set what the billing facts say, replacing earlier facts.
    pub(super) fn billing(&self, billing: Vec<BusinessBilling>) {
        self.fakes.facts.set_billing(billing);
    }

    pub(super) async fn setting(&self, key: &str, value: Value) {
        let mut tx = self.db.app.begin().await.expect("begin");
        crate::ss::settings::set_in_tx(
            &mut tx,
            key,
            value,
            crate::ss::activity::Actor::admin(self.db.owner_admin),
        )
        .await
        .expect("set the setting");
        tx.commit().await.expect("commit");
    }
}

/// One client that pays R500 a month from 1 Nov and paid on 5 Dec.
pub(super) fn paying(business: Uuid, cents: i64) -> BusinessBilling {
    BusinessBilling {
        business_id: business,
        payments_in_month: vec![day(2026, 12, 5)],
        items: vec![plan(cents, day(2026, 11, 1))],
        joined_on: day(2026, 11, 1),
    }
}

// ---- the list -------------------------------------------------------------------------------

/// The board's four clients: Nomsa Beauty (all three steps and support, R1,500 plus R500), Mzansi
/// Braai Spot (yes and payment), Tembisa Glass (payment) and Vuka Car Sound (no payment this month).
struct Four {
    h: Harness,
    thabo: Uuid,
    token: String,
    nomsa: Uuid,
    mzansi: Uuid,
    tembisa: Uuid,
    vuka: Uuid,
}

async fn four_clients() -> Four {
    let h = Harness::new().await;
    let thabo = h.person("Thabo M.", "+27735550118", "active").await;
    let token = h.session(thabo).await;
    let nomsa = h.business("Nomsa Beauty", Some("27835550127")).await;
    let mzansi = h.business("Mzansi Braai Spot", Some("27835550128")).await;
    let tembisa = h.business("Tembisa Glass", Some("27835550129")).await;
    let vuka = h.business("Vuka Car Sound", Some("27835550130")).await;
    for step in ["brought_in", "got_yes", "got_payment"] {
        h.credit(nomsa, step, Some(thabo)).await;
    }
    h.credit(mzansi, "got_yes", Some(thabo)).await;
    h.credit(mzansi, "got_payment", Some(thabo)).await;
    h.credit(tembisa, "got_payment", Some(thabo)).await;
    h.credit(vuka, "got_payment", Some(thabo)).await;
    h.assignment(nomsa, Some(thabo), "primary", None, at(2026, 12, 5))
        .await;
    h.addon(nomsa, "person_support", 50_000).await;
    h.billing(vec![
        BusinessBilling {
            business_id: nomsa,
            payments_in_month: vec![day(2026, 12, 5)],
            items: vec![
                plan(150_000, day(2026, 11, 1)),
                support_item(50_000, day(2026, 12, 5)),
            ],
            joined_on: day(2026, 11, 1),
        },
        paying(mzansi, 50_000),
        paying(tembisa, 50_000),
        BusinessBilling {
            business_id: vuka,
            payments_in_month: Vec::new(),
            items: vec![plan(50_000, day(2026, 11, 1))],
            joined_on: day(2026, 11, 1),
        },
    ]);
    Four {
        h,
        thabo,
        token,
        nomsa,
        mzansi,
        tembisa,
        vuka,
    }
}

/// The tabs, counts and this month's amounts come from the engine through the facts port, and the
/// list pages by a keyset cursor.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn clients_list_has_both_tabs_with_counts_and_the_engine_amounts() {
    let f = four_clients().await;
    let answer = f.h.get("/api/ss/team/clients", &f.token).await;
    assert_eq!(answer.status, 200, "{:?}", answer.body);
    assert_eq!(answer.body["month"], "2026-12");
    assert_eq!(
        answer.body["counts"],
        json!({"earnFrom": 4, "lookAfter": 1})
    );
    let rows = answer.body["earnFrom"].as_array().expect("rows");
    let shown: Vec<(&str, i64)> = rows
        .iter()
        .map(|r| {
            (
                r["name"].as_str().unwrap(),
                r["earnsCents"].as_i64().unwrap(),
            )
        })
        .collect();
    // R800 (R600 commission, R200 support), R100, R50, nothing: the board's four rows.
    assert_eq!(
        shown,
        [
            ("Nomsa Beauty", 80_000),
            ("Mzansi Braai Spot", 10_000),
            ("Tembisa Glass", 5_000),
            ("Vuka Car Sound", 0),
        ]
    );
    assert_eq!(rows[0]["percentBps"], 3000);
    assert_eq!(rows[0]["looksAfter"], true);
    assert_eq!(rows[1]["steps"], json!(["got_yes", "got_payment"]));
    assert_eq!(rows[3]["paidThisMonth"], false);
    assert_eq!(answer.body["lookAfter"][0]["name"], "Nomsa Beauty");
    assert_eq!(answer.body["lookAfter"][0]["role"], "primary");
    // The owner's number is nowhere in the answer.
    assert!(!answer.body.to_string().contains("2783555"));
    // One call to the facts port for the whole list, never one per client.
    let asked =
        f.h.fakes
            .facts
            .calls
            .calls()
            .into_iter()
            .filter(|c| matches!(c, FactsCall::BillingFor { .. }))
            .count();
    assert_eq!(asked, 1);
    let _ = (f.thabo, f.mzansi, f.tembisa, f.vuka);
}

/// Guard: the keyset cursor. Pages of two never repeat or skip a client.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn clients_list_pages_by_keyset_without_repeats() {
    let f = four_clients().await;
    let first = f.h.get("/api/ss/team/clients?limit=2", &f.token).await;
    assert_eq!(first.status, 200);
    let cursor = first.body["nextCursor"]
        .as_str()
        .expect("a next page")
        .to_owned();
    let second =
        f.h.get(
            &format!("/api/ss/team/clients?limit=2&cursor={cursor}"),
            &f.token,
        )
        .await;
    assert_eq!(second.status, 200, "{:?}", second.body);
    let names = |a: &Answer| -> Vec<String> {
        a.body["earnFrom"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let mut all = names(&first);
    all.extend(names(&second));
    assert_eq!(
        all,
        [
            "Nomsa Beauty",
            "Mzansi Braai Spot",
            "Tembisa Glass",
            "Vuka Car Sound"
        ]
    );
    assert!(second.body["nextCursor"].is_null());
    let bad = f.h.get("/api/ss/team/clients?cursor=junk", &f.token).await;
    assert_eq!(bad.status, 400);
}

/// Guard: no session is a 401, and a person who has not joined yet is refused `not_yet`.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn clients_need_a_session_and_a_status_past_joining() {
    let h = Harness::new().await;
    let anonymous = h
        .send(Method::GET, "/api/ss/team/clients", None, None)
        .await;
    assert_eq!(anonymous.status, 401);
    let joining = h.person("Sipho N.", "+27735550199", "approved").await;
    let token = h.session(joining).await;
    let answer = h.get("/api/ss/team/clients", &token).await;
    assert_eq!(answer.status, 403);
    assert_eq!(answer.error(), "not_yet");
}

// ---- one client -----------------------------------------------------------------------------

/// Guard: `store::access` and the 404 of `scoped`. Another person's client, or a client with no
/// credit and no assignment of theirs, is a 404, not a 403.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn client_read_is_scoped() {
    let f = four_clients().await;
    let lerato = f.h.person("Lerato K.", "+27735550140", "active").await;
    let other = f.h.session(lerato).await;
    let unrelated =
        f.h.business("Royal Funeral Services", Some("27835550131"))
            .await;
    f.h.credit(unrelated, "got_payment", Some(lerato)).await;

    // Their own client.
    let own =
        f.h.get(&format!("/api/ss/team/clients/{}", f.nomsa), &f.token)
            .await;
    assert_eq!(own.status, 200, "{:?}", own.body);
    // Another person's client, and a client nobody holds for them.
    let not_theirs =
        f.h.get(&format!("/api/ss/team/clients/{unrelated}"), &f.token)
            .await;
    assert_eq!(not_theirs.status, 404);
    assert_eq!(not_theirs.error(), "not_found");
    let no_tie =
        f.h.get(&format!("/api/ss/team/clients/{}", f.nomsa), &other)
            .await;
    assert_eq!(no_tie.status, 404);
    let missing =
        f.h.get(
            &format!("/api/ss/team/clients/{}", Uuid::new_v4()),
            &f.token,
        )
        .await;
    assert_eq!(missing.status, 404);
    // A credit that was reversed no longer opens the client.
    let held =
        f.h.get(&format!("/api/ss/team/clients/{}", f.vuka), &f.token)
            .await;
    assert_eq!(held.status, 200);
    sqlx::query(
        "INSERT INTO ss_step_credits (business_id, step, entrepreneur_id, evidence, reverses_id, reason) \
         SELECT business_id, step, entrepreneur_id, evidence, id, 'test' FROM ss_step_credits \
         WHERE business_id = $1 AND entrepreneur_id = $2",
    )
    .bind(f.vuka)
    .bind(f.thabo)
    .execute(&f.h.db.owner)
    .await
    .unwrap();
    let after =
        f.h.get(&format!("/api/ss/team/clients/{}", f.vuka), &f.token)
            .await;
    assert_eq!(after.status, 404);
}

/// The board's client view: steps with evidence, what they earn, the plan, the last payment, the
/// website and who looks after it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn clients_view_shows_steps_with_evidence_plan_and_who_looks_after() {
    let f = four_clients().await;
    sqlx::query(
        "INSERT INTO ss_websites (business_id, state, live_host, live_at) \
         VALUES ($1, 'live', 'nomsa.example.test', now())",
    )
    .bind(f.nomsa)
    .execute(&f.h.db.owner)
    .await
    .unwrap();
    let view =
        f.h.get(&format!("/api/ss/team/clients/{}", f.nomsa), &f.token)
            .await;
    assert_eq!(view.status, 200, "{:?}", view.body);
    let b = &view.body;
    assert_eq!(b["name"], "Nomsa Beauty");
    assert_eq!(b["ownerFirstName"], "Nomsa");
    assert_eq!(
        b["earn"],
        json!({"percentBps": 3000, "monthlyCents": 80_000, "thisMonthCents": 80_000})
    );
    assert_eq!(b["plan"]["planCents"], 150_000);
    assert_eq!(b["plan"]["theyPayCents"], 200_000);
    assert_eq!(b["plan"]["addOns"][0]["kind"], "person_support");
    assert_eq!(b["lastPaymentOn"], "2026-12-05");
    assert_eq!(
        b["website"],
        json!({"state": "live", "host": "nomsa.example.test"})
    );
    assert_eq!(b["lookedAfterBy"], json!({"kind": "you"}));
    let steps = b["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 3);
    assert!(steps
        .iter()
        .all(|s| s["holder"] == "you" && s["evidence"]["kind"] == "link"));

    // Mzansi: she holds yes and payment; Signal Story found it (nobody holds brought_in here).
    f.h.credit(f.mzansi, "brought_in", None).await;
    let mzansi =
        f.h.get(&format!("/api/ss/team/clients/{}", f.mzansi), &f.token)
            .await;
    assert_eq!(mzansi.body["steps"][0]["holder"], "signal_story");
    assert_eq!(mzansi.body["steps"][1]["holder"], "you");
    assert_eq!(mzansi.body["earn"]["monthlyCents"], 10_000);
    assert_eq!(
        mzansi.body["lookedAfterBy"],
        json!({"kind": "signal_story"})
    );
    // A client that has not paid this month still shows what it will be worth.
    let vuka =
        f.h.get(&format!("/api/ss/team/clients/{}", f.vuka), &f.token)
            .await;
    assert_eq!(vuka.body["earn"]["thisMonthCents"], 0);
    assert_eq!(vuka.body["earn"]["monthlyCents"], 5_000);
}

/// Guard: the owner's number leaves the server only through `/dial`.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn phone_only_in_dial() {
    let f = four_clients().await;
    let digits = |text: &str| -> usize {
        // The longest run of digits written with any separator a number is written with
        // (whitespace, dashes, dots, commas, slashes, brackets, a plus): the same spellings
        // `hide_numbers` must catch, so this detector cannot be blind where the hiding is not.
        let mut best = 0;
        let mut run = 0;
        for c in text.chars() {
            if c.is_ascii_digit() {
                run += 1;
                best = best.max(run);
            } else if !(c.is_whitespace()
                || matches!(
                    c,
                    '-' | '/' | '.' | ',' | '(' | ')' | '+' | '\u{2010}'
                        ..='\u{2015}' | '\u{2212}' | '\u{ff0d}'
                ))
            {
                run = 0;
            }
        }
        best
    };
    // One waiting question per spelling of the number (the shared list, ruling R206): the care
    // list must show every one hidden, and the detector above must find no long digit run.
    let thread: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_threads (business_id, unanswered, last_heard_at) VALUES ($1, true, $2) RETURNING id",
    )
    .bind(f.nomsa)
    .bind(at(2026, 12, 8) - Duration::hours(3))
    .fetch_one(&f.h.db.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ss_messages (thread_id, business_id, direction, channel, sender_kind, body) \
         VALUES ($1, $2, 'in', 'whatsapp', 'owner', 'call 0825550171 please')",
    )
    .bind(thread)
    .bind(f.nomsa)
    .execute(&f.h.db.owner)
    .await
    .unwrap();
    for spelling in super::clients::NUMBER_SPELLINGS {
        let body = format!("call {spelling} please");
        sqlx::query("UPDATE ss_messages SET body = $2 WHERE thread_id = $1")
            .bind(thread)
            .bind(&body)
            .execute(&f.h.db.owner)
            .await
            .unwrap();
        let care = f.h.get("/api/ss/team/care", &f.token).await;
        assert_eq!(care.status, 200, "{body}: {:?}", care.body);
        let shown = care.body["rows"][0]["lastQuestion"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        assert_eq!(shown, "call [number hidden] please", "{body}");
        assert!(digits(&shown) < 7, "{body} shows a long digit run: {shown}");
    }
    for uri in [
        format!("/api/ss/team/clients/{}", f.nomsa),
        "/api/ss/team/clients".to_owned(),
        "/api/ss/team/care".to_owned(),
        format!("/api/ss/team/clients/{}/offer-more", f.nomsa),
    ] {
        let answer = f.h.get(&uri, &f.token).await;
        assert_eq!(answer.status, 200, "{uri}: {:?}", answer.body);
        let text = answer.body.to_string();
        assert!(!text.contains("27835550127"), "{uri} leaks the number");
        assert!(!text.contains("835550127"), "{uri} leaks the number");
        // Only string values can carry a phone number. Ids, dates and timestamps hold
        // digit runs of their own, and amounts are numbers, never strings, so collect
        // the string values apart from those shapes and look for 7 or more digits.
        fn collect_strings(value: &Value, out: &mut String) {
            match value {
                Value::String(text) => {
                    let is_date = text.len() == 10
                        && text.as_bytes().get(4) == Some(&b'-')
                        && text.as_bytes().get(7) == Some(&b'-')
                        && text
                            .chars()
                            .enumerate()
                            .all(|(index, c)| index == 4 || index == 7 || c.is_ascii_digit());
                    if Uuid::parse_str(text).is_err() && !text.contains('T') && !is_date {
                        out.push_str(text);
                        // A character that is no separator: neighbouring string values must
                        // never merge into one digit run in the detector above.
                        out.push('|');
                    }
                }
                Value::Array(items) => items.iter().for_each(|item| collect_strings(item, out)),
                Value::Object(fields) => {
                    fields.values().for_each(|item| collect_strings(item, out))
                }
                _ => {}
            }
        }
        let mut stripped = String::new();
        collect_strings(&answer.body, &mut stripped);
        assert!(
            digits(&stripped) < 7,
            "{uri} has a long run of digits: {stripped}"
        );
    }

    let dial =
        f.h.send(
            Method::POST,
            &format!("/api/ss/team/clients/{}/dial", f.nomsa),
            None,
            Some(&f.token),
        )
        .await;
    assert_eq!(dial.status, 200, "{:?}", dial.body);
    assert_eq!(dial.body["tel"], "tel:+27835550127");
    let line = f.h.db.last_activity().await;
    assert_eq!(line.action, "number.revealed");
    assert_eq!(line.actor_kind, "person");
    assert_eq!(line.actor_id.as_deref(), Some(f.thabo.to_string().as_str()));
    assert_eq!(line.target_id, f.nomsa.to_string());
    assert_eq!(f.h.db.activity_count().await, 1);

    // A client she only earns from is not one she looks after: 403, and nothing is logged.
    let earn_only =
        f.h.send(
            Method::POST,
            &format!("/api/ss/team/clients/{}/dial", f.mzansi),
            None,
            Some(&f.token),
        )
        .await;
    assert_eq!(earn_only.status, 403);
    assert_eq!(earn_only.error(), "not_looked_after");
    // A stranger's client is a 404.
    let stranger = f.h.business("Stranger Cafe", Some("27835550199")).await;
    let none =
        f.h.send(
            Method::POST,
            &format!("/api/ss/team/clients/{stranger}/dial"),
            None,
            Some(&f.token),
        )
        .await;
    assert_eq!(none.status, 404);
    assert_eq!(f.h.db.activity_count().await, 1);
}

// ---- notes ----------------------------------------------------------------------------------

/// Guard: a note belongs to a client they can read, is trimmed and bounded, and shows on the client.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn clients_notes_are_saved_for_a_client_they_can_read() {
    let f = four_clients().await;
    let uri = format!("/api/ss/team/clients/{}/notes", f.nomsa);
    let saved =
        f.h.send(
            Method::POST,
            &uri,
            Some(json!({"body": "  Call her after the 15th  "})),
            Some(&f.token),
        )
        .await;
    assert_eq!(saved.status, 201, "{:?}", saved.body);
    assert_eq!(saved.body["body"], "Call her after the 15th");
    for bad in ["", "   ", &"x".repeat(4001)] {
        let refused =
            f.h.send(
                Method::POST,
                &uri,
                Some(json!({"body": bad})),
                Some(&f.token),
            )
            .await;
        assert_eq!(refused.status, 422);
        assert_eq!(refused.error(), "invalid_note");
    }
    let view =
        f.h.get(&format!("/api/ss/team/clients/{}", f.nomsa), &f.token)
            .await;
    assert_eq!(view.body["notes"][0]["body"], "Call her after the 15th");
    assert!(view.body["lastNoteAt"].is_string());
    let stranger = f.h.business("Stranger Cafe", None).await;
    let other =
        f.h.send(
            Method::POST,
            &format!("/api/ss/team/clients/{stranger}/notes"),
            Some(json!({"body": "hi"})),
            Some(&f.token),
        )
        .await;
    assert_eq!(other.status, 404);
    // A mutation from another site is refused before anything is read.
    let bad_origin = {
        let request = Request::builder()
            .method(Method::POST)
            .uri(&uri)
            .header("origin", "https://evil.example.test")
            .header("cookie", format!("ss_team={}", f.token))
            .header("content-type", "application/json")
            .body(Body::from(json!({"body": "x"}).to_string()))
            .unwrap();
        f.h.answer(request).await
    };
    assert_eq!(bad_origin.status, 403);
}

// ---- offer more -----------------------------------------------------------------------------

/// Guard: offering more is for the clients they look after (403 for one they only earn from, 404
/// for a stranger's).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn offer_more_only_for_clients_they_look_after() {
    let f = four_clients().await;
    let looks_after =
        f.h.get(
            &format!("/api/ss/team/clients/{}/offer-more", f.nomsa),
            &f.token,
        )
        .await;
    assert_eq!(looks_after.status, 200, "{:?}", looks_after.body);
    let earn_only =
        f.h.get(
            &format!("/api/ss/team/clients/{}/offer-more", f.mzansi),
            &f.token,
        )
        .await;
    assert_eq!(earn_only.status, 403);
    assert_eq!(earn_only.error(), "not_looked_after");
    let stranger = f.h.business("Stranger Cafe", None).await;
    let none =
        f.h.get(
            &format!("/api/ss/team/clients/{stranger}/offer-more"),
            &f.token,
        )
        .await;
    assert_eq!(none.status, 404);
}

/// The first payment and the period come from the part month port; this module never divides by 30.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn part_month_comes_from_the_port() {
    let f = four_clients().await;
    // R500 posting add-on (the shipped price), offered on 8 December: the port says R300.
    f.h.fakes.part_month.set(50_000, day(2026, 12, 8), 30_000);
    let offer =
        f.h.get(
            &format!("/api/ss/team/clients/{}/offer-more", f.nomsa),
            &f.token,
        )
        .await;
    assert_eq!(offer.status, 200, "{:?}", offer.body);
    let posting = &offer.body["addOns"][0];
    assert_eq!(posting["kind"], "posting");
    assert_eq!(posting["priceCents"], 50_000);
    assert_eq!(posting["earnMoreCents"], 15_000);
    assert_eq!(posting["firstPaymentCents"], 30_000);
    assert_eq!(posting["thenCents"], 50_000);
    assert_eq!(
        offer.body["period"],
        json!({"from": "2026-12-08", "to": "2026-12-25"})
    );
    assert_eq!(offer.body["thenFrom"], "2026-12-25");
    assert_eq!(offer.body["paysNowCents"], 200_000);
    let asked = f.h.fakes.part_month.calls.calls();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        (asked[0].price_cents, asked[0].on),
        (50_000, day(2026, 12, 8))
    );
    // An add-on the client already has is not offered again.
    f.h.addon(f.nomsa, "posting", 50_000).await;
    let again =
        f.h.get(
            &format!("/api/ss/team/clients/{}/offer-more", f.nomsa),
            &f.token,
        )
        .await;
    assert_eq!(again.body["addOns"], json!([]));
}

// ---- the care list --------------------------------------------------------------------------

/// The care list: a client with a waiting question (numbers hidden), `room`, the answer promise,
/// and a client they cover with the per day pay from the absent person's full month.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn clients_care_list_has_rows_room_and_cover() {
    let f = four_clients().await;
    // A waiting question on Nomsa's thread.
    let thread: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_threads (business_id, unanswered, last_heard_at) VALUES ($1, true, $2) RETURNING id",
    )
    .bind(f.nomsa)
    .bind(at(2026, 12, 8) - Duration::hours(3))
    .fetch_one(&f.h.db.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ss_messages (thread_id, business_id, direction, channel, sender_kind, body) \
         VALUES ($1, $2, 'in', 'whatsapp', 'owner', 'Can I get a page for my second branch? Call 082 555 0171')",
    )
    .bind(thread)
    .bind(f.nomsa)
    .execute(&f.h.db.owner)
    .await
    .unwrap();
    // Royal Funeral Services: Lerato looks after it and is on a break from 8 to 21 December; Thabo
    // covers and did work on 9 and 10 December.
    let lerato = f.h.person("Lerato K.", "+27735550140", "on_break").await;
    let royal =
        f.h.business("Royal Funeral Services", Some("27835550131"))
            .await;
    for step in ["brought_in", "got_yes", "got_payment"] {
        f.h.credit(royal, step, Some(lerato)).await;
    }
    f.h.assignment(royal, Some(lerato), "primary", None, at(2026, 12, 1))
        .await;
    f.h.assignment(royal, Some(f.thabo), "cover", Some(lerato), at(2026, 12, 8))
        .await;
    sqlx::query(
        "INSERT INTO ss_absence_events (entrepreneur_id, kind, at, until) VALUES ($1, 'break_start', '2026-12-08', '2026-12-22')",
    )
    .bind(lerato)
    .execute(&f.h.db.owner)
    .await
    .unwrap();
    {
        let mut conn = f.h.db.owner.acquire().await.unwrap();
        for d in [9, 10] {
            note_for(
                &mut conn,
                day(2026, 12, d),
                royal,
                f.thabo,
                lerato,
                CoverKind::Call,
                Uuid::new_v4(),
            )
            .await
            .unwrap()
            .expect("a cover day");
        }
    }
    let mut billing = vec![BusinessBilling {
        business_id: royal,
        payments_in_month: vec![day(2026, 12, 5)],
        items: vec![
            plan(150_000, day(2026, 11, 1)),
            support_item(50_000, day(2026, 12, 1)),
        ],
        joined_on: day(2026, 11, 1),
    }];
    billing.push(BusinessBilling {
        business_id: f.nomsa,
        payments_in_month: vec![day(2026, 12, 5)],
        items: vec![
            plan(150_000, day(2026, 11, 1)),
            support_item(50_000, day(2026, 12, 5)),
        ],
        joined_on: day(2026, 11, 1),
    });
    f.h.billing(billing);

    let care = f.h.get("/api/ss/team/care", &f.token).await;
    assert_eq!(care.status, 200, "{:?}", care.body);
    let b = &care.body;
    assert_eq!(b["room"], 4);
    assert_eq!(b["maxClients"], 5);
    assert_eq!(b["answerWithinHours"], 4);
    assert_eq!(b["rows"][0]["name"], "Nomsa Beauty");
    assert_eq!(b["rows"][0]["questionsWaiting"], 1);
    assert_eq!(b["rows"][0]["youEarnCents"], 20_000);
    let question = b["rows"][0]["lastQuestion"].as_str().unwrap();
    assert!(question.starts_with("Can I get a page for my second branch?"));
    assert!(
        question.contains("[number hidden]") && !question.contains("555"),
        "{question}"
    );
    let cover = &b["cover"][0];
    assert_eq!(cover["name"], "Royal Funeral Services");
    assert_eq!(cover["coveringFor"]["name"], "Lerato K.");
    assert_eq!(cover["until"], "2026-12-22");
    // R800 over 30 is R26.67 a day (ruling 1), two days so far R53.34.
    assert_eq!(cover["perDayCents"], 2667);
    assert_eq!(cover["daysSoFar"], 2);
    assert_eq!(cover["soFarCents"], 5334);
    assert_eq!(cover["questionsWaiting"], 0);
}

/// Guard: `room` counts primary assignments only. Five primary and one cover is no room; four
/// primary and one cover is one place.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn care_cap_is_five_primary() {
    let h = Harness::new().await;
    let thabo = h.person("Thabo M.", "+27735550118", "active").await;
    let lerato = h.person("Lerato K.", "+27735550140", "active").await;
    let token = h.session(thabo).await;
    let mut clients = Vec::new();
    for n in 0..6 {
        let id = h.business(&format!("Client {n}"), None).await;
        h.addon(id, "person_support", 50_000).await;
        clients.push(id);
    }
    for id in &clients[..4] {
        let done = h
            .admin(
                Method::PUT,
                &format!("/api/ss/entrepreneurs/support/{id}"),
                Some(json!({"entrepreneurId": thabo})),
                Role::RunTheDay,
            )
            .await;
        assert_eq!(done.status, 200, "{:?}", done.body);
    }
    // A cover place is not a place taken.
    h.assignment(
        clients[5],
        Some(thabo),
        "cover",
        Some(lerato),
        at(2026, 12, 8),
    )
    .await;
    let four = h.get("/api/ss/team/care", &token).await;
    assert_eq!(four.body["room"], 1);
    let fifth = h
        .admin(
            Method::PUT,
            &format!("/api/ss/entrepreneurs/support/{}", clients[4]),
            Some(json!({"entrepreneurId": thabo})),
            Role::Everything,
        )
        .await;
    assert_eq!(fifth.status, 200);
    let care = h.get("/api/ss/team/care", &token).await;
    assert_eq!(care.body["room"], 0);
    assert_eq!(care.body["cover"].as_array().unwrap().len(), 1);
    // The sixth is refused, and nothing was written for it.
    let extra = h.business("Client 7", None).await;
    h.addon(extra, "person_support", 50_000).await;
    let sixth = h
        .admin(
            Method::PUT,
            &format!("/api/ss/entrepreneurs/support/{extra}"),
            Some(json!({"entrepreneurId": thabo})),
            Role::Everything,
        )
        .await;
    assert_eq!(sixth.status, 409);
    assert_eq!(sixth.error(), "full");
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_support_assignments WHERE business_id = $1")
            .bind(extra)
            .fetch_one(&h.db.owner)
            .await
            .unwrap();
    assert_eq!(rows, 0);
    // The cap is a setting.
    h.setting("support.max_clients", json!(6)).await;
    let allowed = h
        .admin(
            Method::PUT,
            &format!("/api/ss/entrepreneurs/support/{extra}"),
            Some(json!({"entrepreneurId": thabo})),
            Role::Everything,
        )
        .await;
    assert_eq!(allowed.status, 200, "{:?}", allowed.body);
}

// ---- support assignments --------------------------------------------------------------------

/// Guard: a supporter needs the add-on on the client.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn support_needs_the_add_on() {
    let h = Harness::new().await;
    let thabo = h.person("Thabo M.", "+27735550118", "active").await;
    let client = h.business("Nomsa Beauty", None).await;
    let uri = format!("/api/ss/entrepreneurs/support/{client}");
    let refused = h
        .admin(
            Method::PUT,
            &uri,
            Some(json!({"entrepreneurId": thabo})),
            Role::Everything,
        )
        .await;
    assert_eq!(refused.status, 409);
    assert_eq!(refused.error(), "needs_support_add_on");
    // A cancelled add-on is no add-on.
    h.addon(client, "person_support", 50_000).await;
    sqlx::query("UPDATE ss_addons SET status = 'cancelled' WHERE business_id = $1")
        .bind(client)
        .execute(&h.db.owner)
        .await
        .unwrap();
    let cancelled = h
        .admin(
            Method::PUT,
            &uri,
            Some(json!({"entrepreneurId": thabo})),
            Role::Everything,
        )
        .await;
    assert_eq!(cancelled.status, 409);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_support_assignments")
        .fetch_one(&h.db.owner)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

/// An assignment, a change of supporter (history kept, cover closed), the same person again, and
/// handing the client to Success.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn support_assign_change_and_hand_to_success_keep_history() {
    let h = Harness::new().await;
    let thabo = h.person("Thabo M.", "+27735550118", "active").await;
    let lerato = h.person("Lerato K.", "+27735550140", "active").await;
    let client = h.business("Nomsa Beauty", None).await;
    h.addon(client, "person_support", 50_000).await;
    let uri = format!("/api/ss/entrepreneurs/support/{client}");

    let first = h
        .admin(
            Method::PUT,
            &uri,
            Some(json!({"entrepreneurId": thabo})),
            Role::RunTheDay,
        )
        .await;
    assert_eq!(first.status, 200, "{:?}", first.body);
    assert_eq!(first.body["primary"]["entrepreneurId"], json!(thabo));
    assert_eq!(first.body["primary"]["name"], "Thabo M.");
    let line = h.db.last_activity().await;
    assert_eq!(line.action, "support.assigned");
    assert_eq!(line.target_id, client.to_string());
    assert_eq!(line.details["entrepreneurId"], json!(thabo));
    assert_eq!(h.db.activity_count().await, 1);
    // The supporter is added to the client's thread through the port.
    let threads = h.fakes.threads.calls.calls();
    assert_eq!(threads.len(), 1);

    // The same person again: nothing changes.
    let same = h
        .admin(
            Method::PUT,
            &uri,
            Some(json!({"entrepreneurId": thabo})),
            Role::RunTheDay,
        )
        .await;
    assert_eq!(same.status, 200);
    assert_eq!(h.db.activity_count().await, 1);
    assert_eq!(h.fakes.threads.calls.calls().len(), 1);

    // A cover row exists while Thabo is away; changing the supporter closes it.
    h.assignment(client, Some(lerato), "cover", Some(thabo), at(2026, 12, 8))
        .await;
    let moved = h
        .admin(
            Method::PUT,
            &uri,
            Some(json!({"entrepreneurId": lerato})),
            Role::RunTheDay,
        )
        .await;
    assert_eq!(moved.status, 200, "{:?}", moved.body);
    let history: Vec<(Option<Uuid>, String, bool)> = sqlx::query_as(
        "SELECT entrepreneur_id, kind, to_at IS NULL FROM ss_support_assignments \
         WHERE business_id = $1 ORDER BY created_at, kind",
    )
    .bind(client)
    .fetch_all(&h.db.owner)
    .await
    .unwrap();
    assert_eq!(
        history.iter().filter(|(_, _, open)| *open).count(),
        1,
        "{history:?}"
    );
    assert!(history.contains(&(Some(thabo), "primary".to_owned(), false)));
    assert!(history.contains(&(Some(lerato), "cover".to_owned(), false)));
    assert!(history.contains(&(Some(lerato), "primary".to_owned(), true)));

    // Success: an open row with no person, and the read shows it.
    let success = h
        .admin(
            Method::PUT,
            &uri,
            Some(json!({"entrepreneurId": null})),
            Role::RunTheDay,
        )
        .await;
    assert_eq!(success.status, 200, "{:?}", success.body);
    assert!(success.body["primary"]["entrepreneurId"].is_null());
    let read = h.admin(Method::GET, &uri, None, Role::RunTheDay).await;
    assert_eq!(read.status, 200);
    assert_eq!(read.body["hasSupportAddOn"], true);
    assert!(read.body["primary"]["entrepreneurId"].is_null());
    assert!(read.body["cover"].is_null());
}

/// Guards of the admin route: the permission, the body, the person and the client.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn support_route_checks_permission_body_person_and_client() {
    let h = Harness::new().await;
    let thabo = h.person("Thabo M.", "+27735550118", "active").await;
    let joining = h.person("Sipho N.", "+27735550199", "trial").await;
    let client = h.business("Nomsa Beauty", None).await;
    h.addon(client, "person_support", 50_000).await;
    let uri = format!("/api/ss/entrepreneurs/support/{client}");
    let body = Some(json!({"entrepreneurId": thabo}));
    // See money only has no say over people.
    assert_eq!(
        h.admin(Method::PUT, &uri, body.clone(), Role::SeeMoney)
            .await
            .status,
        403
    );
    assert_eq!(
        h.admin(Method::GET, &uri, None, Role::SeeMoney)
            .await
            .status,
        403
    );
    // No admin at all.
    let anonymous = {
        let request = Request::builder()
            .method(Method::PUT)
            .uri(&uri)
            .header("content-type", "application/json")
            .body(Body::from(body.clone().unwrap().to_string()))
            .unwrap();
        h.answer(request).await
    };
    assert_eq!(anonymous.status, 401);
    // The field must be there; null is a decision, a missing field is not.
    assert_eq!(
        h.admin(Method::PUT, &uri, Some(json!({})), Role::Everything)
            .await
            .status,
        422
    );
    assert_eq!(
        h.admin(
            Method::PUT,
            &uri,
            Some(json!({"entrepreneurId": "nope"})),
            Role::Everything
        )
        .await
        .status,
        422
    );
    // A person who is not active, one who does not exist, a client that does not exist.
    let trial = h
        .admin(
            Method::PUT,
            &uri,
            Some(json!({"entrepreneurId": joining})),
            Role::Everything,
        )
        .await;
    assert_eq!((trial.status, trial.error()), (409, "not_active"));
    let ghost = h
        .admin(
            Method::PUT,
            &uri,
            Some(json!({"entrepreneurId": Uuid::new_v4()})),
            Role::Everything,
        )
        .await;
    assert_eq!((ghost.status, ghost.error()), (404, "no_such_person"));
    let no_client = format!("/api/ss/entrepreneurs/support/{}", Uuid::new_v4());
    assert_eq!(
        h.admin(Method::PUT, &no_client, body.clone(), Role::Everything)
            .await
            .status,
        404
    );
    assert_eq!(
        h.admin(Method::GET, &no_client, None, Role::Everything)
            .await
            .status,
        404
    );
    assert_eq!(h.db.activity_count().await, 0);
    // A failing threads port leaves nothing behind (one atomic change).
    h.fakes.threads.calls.fail_with("down");
    let down = h.admin(Method::PUT, &uri, body, Role::Everything).await;
    assert_eq!((down.status, down.error()), (502, "threads_unavailable"));
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_support_assignments")
        .fetch_one(&h.db.owner)
        .await
        .unwrap();
    assert_eq!(rows, 0);
    assert_eq!(h.db.activity_count().await, 0);
}

/// Two admins giving the same person their last place at once: exactly one succeeds. Both
/// requests wait on one barrier and are spawned as their own tasks, so neither can run to
/// completion before the other has started: a scheduling accident cannot serialize them
/// into a pass (review finding, fix round 1).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn support_last_place_goes_to_one_admin() {
    let h = Arc::new(Harness::new().await);
    let thabo = h.person("Thabo M.", "+27735550118", "active").await;
    h.setting("support.max_clients", json!(1)).await;
    let a = h.business("Client A", None).await;
    let b = h.business("Client B", None).await;
    h.addon(a, "person_support", 50_000).await;
    h.addon(b, "person_support", 50_000).await;
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let spawn = |business: Uuid| {
        let h = Arc::clone(&h);
        let barrier = Arc::clone(&barrier);
        tokio::spawn(async move {
            barrier.wait().await;
            h.admin(
                Method::PUT,
                &format!("/api/ss/entrepreneurs/support/{business}"),
                Some(json!({"entrepreneurId": thabo})),
                Role::Everything,
            )
            .await
        })
    };
    let (ra, rb) = tokio::join!(spawn(a), spawn(b));
    let (ra, rb) = (
        ra.expect("first request task"),
        rb.expect("second request task"),
    );
    let mut statuses = [ra.status, rb.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409], "{:?} {:?}", ra.body, rb.body);
}

// ---- speed ----------------------------------------------------------------------------------

/// The shape of the list statements at ten times expected size: 5,000 clients, 200 people, 15,000
/// live credits, 1,000 open primary assignments, 5,000 threads. Every statement answers a whole
/// person at once through an index, and the route asks the facts port once.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn lists_are_one_grouped_query() {
    let h = Harness::new().await;
    let (person, ids) = seed_ten_times(&h).await;
    measure_lists(&h, person, ids).await;
}

/// Ten times expected size: 5,000 clients, 200 people, 15,000 live credits, 1,000 open primary
/// assignments, 5,000 threads with two inbound messages each. Returns the person with the most
/// supported clients and the ids of the clients they hold credits on.
pub(super) async fn seed_ten_times(h: &Harness) -> (Uuid, Vec<Uuid>) {
    let mut conn = h.db.owner.acquire().await.unwrap();
    sqlx::raw_sql(
        "INSERT INTO ss_entrepreneurs (name, cell, status) \
         SELECT 'Person ' || i, '+2782' || lpad(i::text, 7, '0'), 'active' FROM generate_series(1, 200) i;
         INSERT INTO ss_businesses (name, wa_id, dedupe_key, source, stage) \
         SELECT 'Client ' || i, '2783' || lpad(i::text, 7, '0'), 'seed:' || i, 'manual', 'paying' \
         FROM generate_series(1, 5000) i;
         CREATE TEMP TABLE seed_people AS SELECT id, row_number() OVER (ORDER BY cell) AS n FROM ss_entrepreneurs;
         CREATE TEMP TABLE seed_biz AS SELECT id, row_number() OVER (ORDER BY name) AS n FROM ss_businesses;
         INSERT INTO ss_step_credits (business_id, step, entrepreneur_id, evidence) \
         SELECT b.id, s.step, p.id, '{\"kind\":\"link\"}'::jsonb \
         FROM seed_biz b CROSS JOIN (VALUES ('brought_in'), ('got_yes'), ('got_payment')) s(step) \
         JOIN seed_people p ON p.n = (b.n % 200) + 1;
         INSERT INTO ss_support_assignments (business_id, entrepreneur_id, kind) \
         SELECT b.id, p.id, 'primary' FROM seed_biz b JOIN seed_people p ON p.n = (b.n % 200) + 1 WHERE b.n <= 1000;
         INSERT INTO ss_threads (business_id, unanswered) SELECT id, (n % 5 = 0) FROM seed_biz;
         INSERT INTO ss_messages (thread_id, business_id, direction, channel, sender_kind, body) \
         SELECT t.id, t.business_id, 'in', 'whatsapp', 'owner', 'Question ' || g \
         FROM ss_threads t CROSS JOIN generate_series(1, 2) g;
         ANALYZE ss_step_credits; ANALYZE ss_support_assignments; ANALYZE ss_businesses;
         ANALYZE ss_threads; ANALYZE ss_messages; ANALYZE ss_entrepreneurs;",
    )
    .execute(&mut *conn)
    .await
    .expect("seed credits, assignments and threads");
    drop(conn);

    // One person with 25 clients, 5 of them supported.
    let person: Uuid = sqlx::query_scalar(
        "SELECT entrepreneur_id FROM ss_support_assignments WHERE to_at IS NULL \
         GROUP BY entrepreneur_id ORDER BY count(*) DESC, entrepreneur_id LIMIT 1",
    )
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT business_id FROM ss_step_credits WHERE entrepreneur_id = $1",
    )
    .bind(person)
    .fetch_all(&h.db.owner)
    .await
    .unwrap();
    assert!(ids.len() >= 20, "{} clients", ids.len());
    (person, ids)
}

/// How the binds of one statement are given.
#[derive(Clone, Copy, PartialEq)]
enum Binds {
    /// The settings keys `Cfg::load` reads.
    Keys,
    /// One person.
    Person,
    /// One person and the month bounds as datetimes.
    PersonMonth,
    /// One person and the month bounds as days.
    PersonDays,
    /// The person's client ids.
    Ids,
    /// The person's client ids and the month bounds as days.
    IdsDays,
    /// The people in play (the `load_around` set).
    People,
    /// The coverers in play.
    Coverers,
}

/// The shared buffers one plan read, summed over its nodes.
fn shared_buffers(plan: &str) -> i64 {
    let mut total = 0_i64;
    let mut words = plan.split_whitespace();
    while let Some(word) = words.next() {
        if word == "shared" {
            if let Some(next) = words.next() {
                if let Some(value) = next
                    .strip_prefix("hit=")
                    .or_else(|| next.strip_prefix("read="))
                {
                    total += value.parse::<i64>().unwrap_or(0);
                }
            }
        }
    }
    total
}

/// The statements of the lists as the code runs them, each with its plan, then the routes.
///
/// Every statement below is the production constant or builder itself (`store::*_SQL`,
/// `*_sql()`, `LATEST_MANY_SQL`), never a copy typed into this test, so a production change
/// that slows a statement down fails here (ruling R206). The thirteen are every database
/// statement of the two list routes:
///
/// * `GET /clients`: settings; the person's credits, primaries in the month and cover days
///   (`businesses_of_person`); their open assignments; then `load_for_businesses` (credits on
///   the clients, primary history, cover days on the clients, absence events, work days; the
///   billing itself is the facts port, timed at the route below); cards; names of the people
///   covered for.
/// * `GET /care`: settings; open assignments; the same `load_for_businesses` five; cards;
///   the thread questions; names.
async fn measure_lists(h: &Harness, person: Uuid, ids: Vec<Uuid>) {
    use buzz_db::ss_entrepreneurs::clients as store;

    let month_start = day(2026, 12, 1);
    let next_month = day(2027, 1, 1);
    // The people sets `load_around` derives, from the production reads themselves.
    let (people, coverers) = {
        let mut conn = h.db.owner.acquire().await.unwrap();
        let credits = store::live_credits_on(&mut conn, &ids).await.unwrap();
        let primaries = store::primary_history_on(&mut conn, &ids).await.unwrap();
        let cover = store::live_cover_days_on(&mut conn, &ids, month_start, next_month)
            .await
            .unwrap();
        let mut people: std::collections::BTreeSet<Uuid> = std::collections::BTreeSet::new();
        people.extend(credits.iter().map(|c| c.entrepreneur_id));
        people.extend(primaries.iter().filter_map(|p| p.entrepreneur_id));
        people.extend(cover.iter().map(|c| c.cover_entrepreneur_id));
        people.extend(cover.iter().map(|c| c.covers_for_entrepreneur_id));
        let coverers: Vec<Uuid> = cover
            .iter()
            .map(|c| c.cover_entrepreneur_id)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        (people.into_iter().collect::<Vec<_>>(), coverers)
    };
    let keys: Vec<String> = super::earnings::CFG_KEYS
        .iter()
        .map(|k| (*k).to_owned())
        .collect();
    let statements: Vec<(&str, String, Binds, &[&str])> = vec![
        (
            "settings (Cfg::load)",
            buzz_db::ss_p6::rules_settings::LATEST_MANY_SQL.to_owned(),
            Binds::Keys,
            &["ss_settings"],
        ),
        (
            "credits of one person",
            store::LIVE_CREDITS_OF_PERSON_SQL.to_owned(),
            Binds::Person,
            &["ss_step_credits"],
        ),
        (
            "primaries of one person in the month",
            store::PRIMARY_ASSIGNMENTS_OF_PERSON_BETWEEN_SQL.to_owned(),
            Binds::PersonMonth,
            // No index serves open-or-closed overlap: the person index is partial on open
            // rows only, so the planner reads this history table in order at this scale.
            // The buffer ceiling and time bar below carry it.
            &[],
        ),
        (
            "cover days of one coverer",
            store::live_cover_days_of_cover_sql(),
            Binds::PersonDays,
            &[],
        ),
        (
            "open assignments of one person",
            store::OPEN_ASSIGNMENTS_OF_PERSON_SQL.to_owned(),
            Binds::Person,
            &["ss_support_assignments"],
        ),
        (
            "credits on the clients",
            store::LIVE_CREDITS_ON_SQL.to_owned(),
            Binds::Ids,
            &["ss_step_credits"],
        ),
        (
            "primary history on the clients",
            store::PRIMARY_HISTORY_ON_SQL.to_owned(),
            Binds::Ids,
            // The planner reads this 1,000-row history in order (14 buffers) rather than
            // probing the history index 25 times; the buffer ceiling carries it.
            &[],
        ),
        (
            "cover days on the clients",
            store::live_cover_days_on_sql(),
            Binds::IdsDays,
            &[],
        ),
        (
            "absence events of the people",
            store::absence_events_sql(),
            Binds::People,
            &[],
        ),
        (
            "work days of the coverers",
            store::WORK_DAYS_SQL.to_owned(),
            Binds::Coverers,
            &[],
        ),
        (
            "cards of the clients",
            store::CARDS_SQL.to_owned(),
            Binds::Ids,
            &[],
        ),
        (
            "names of the people",
            store::NAMES_OF_SQL.to_owned(),
            Binds::People,
            &[],
        ),
        (
            "threads of the clients",
            store::QUESTIONS_ON_SQL.to_owned(),
            Binds::Ids,
            &["ss_messages"],
        ),
    ];
    assert_eq!(statements.len(), 13, "every list-path statement");
    let bar = crate::ss::perf_bar::time_bar_ms(50.0);
    // A buffer ceiling per statement (ruling R192): a statement that starts reading whole
    // tables at this seed touches far more than this.
    const BUFFER_CEILING: i64 = 1000;
    for (name, sql, binds, seq_forbidden) in statements {
        let mut best = f64::MAX;
        let mut plan = String::new();
        for _ in 0..3 {
            let query = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
                "EXPLAIN (ANALYZE, BUFFERS) {sql}"
            )));
            let lines: Vec<String> = match binds {
                Binds::Keys => query
                    .bind(&keys)
                    .fetch_all(&h.db.owner)
                    .await
                    .expect("explain"),
                Binds::Person => query
                    .bind(person)
                    .fetch_all(&h.db.owner)
                    .await
                    .expect("explain"),
                Binds::PersonMonth => query
                    .bind(person)
                    .bind(super::earnings::day_start(month_start))
                    .bind(super::earnings::day_start(next_month))
                    .fetch_all(&h.db.owner)
                    .await
                    .expect("explain"),
                Binds::PersonDays => query
                    .bind(person)
                    .bind(month_start)
                    .bind(next_month)
                    .fetch_all(&h.db.owner)
                    .await
                    .expect("explain"),
                Binds::Ids => query
                    .bind(&ids)
                    .fetch_all(&h.db.owner)
                    .await
                    .expect("explain"),
                Binds::IdsDays => query
                    .bind(&ids)
                    .bind(month_start)
                    .bind(next_month)
                    .fetch_all(&h.db.owner)
                    .await
                    .expect("explain"),
                Binds::People => query
                    .bind(&people)
                    .fetch_all(&h.db.owner)
                    .await
                    .expect("explain"),
                Binds::Coverers => query
                    .bind(&coverers)
                    .fetch_all(&h.db.owner)
                    .await
                    .expect("explain"),
            };
            plan = lines.join("\n");
            let ms: f64 = plan
                .lines()
                .rev()
                .find_map(|l| l.strip_prefix("Execution Time: "))
                .and_then(|t| t.trim_end_matches(" ms").parse().ok())
                .unwrap_or(f64::MAX);
            best = best.min(ms);
        }
        let buffers = shared_buffers(&plan);
        eprintln!("---- {name}: {best} ms, {buffers} shared buffers\n{plan}\n");
        for table in seq_forbidden {
            assert!(
                !plan.contains(&format!("Seq Scan on {table}")),
                "{name} reads {table} in order:\n{plan}"
            );
        }
        assert!(
            buffers <= BUFFER_CEILING,
            "{name} read {buffers} shared buffers (ceiling {BUFFER_CEILING}):\n{plan}"
        );
        assert!(best < bar, "{name} took {best} ms (bar {bar} ms):\n{plan}");
    }

    // The routes: the facts port is asked once for the person's clients, on each list.
    h.billing(ids.iter().map(|id| paying(*id, 50_000)).collect::<Vec<_>>());
    let token = h.session(person).await;
    let mut best = f64::MAX;
    for _ in 0..3 {
        let started = std::time::Instant::now();
        let answer = h.get("/api/ss/team/clients?limit=100", &token).await;
        best = best.min(started.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(answer.status, 200);
        assert_eq!(answer.body["counts"]["earnFrom"], ids.len());
    }
    eprintln!("GET /clients for {} clients: {best} ms", ids.len());
    assert!(
        best < crate::ss::perf_bar::time_bar_ms(1000.0),
        "the list took {best} ms"
    );
    let mut best = f64::MAX;
    for _ in 0..3 {
        let started = std::time::Instant::now();
        let answer = h.get("/api/ss/team/care", &token).await;
        best = best.min(started.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(answer.status, 200, "{:?}", answer.body);
    }
    eprintln!("GET /care: {best} ms");
    assert!(
        best < crate::ss::perf_bar::time_bar_ms(1000.0),
        "the care list took {best} ms"
    );
    let asked = h
        .fakes
        .facts
        .calls
        .calls()
        .into_iter()
        .filter(|c| matches!(c, FactsCall::BillingFor { .. }))
        .count();
    assert_eq!(asked, 6, "one facts call per list request, three runs each");
}
