//! Postgres proofs for entrepreneur alerts, notices and needs items (`alerts.rs`).
//!
//! Every test builds the real routes over a fresh database, the recording fake ports and a clock
//! the test moves. Test names carry `alerts` so `cargo nextest run -p buzz-relay -E
//! 'test(/alerts/)'` runs them all. Each test names the guard it depends on.
//!
//! Run locally with `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`.

use std::sync::{Arc, Mutex};

use axum::body::{to_bytes, Body};
use axum::extract::Request;
use axum::http::Method;
use axum::Router;
use buzz_core::ss::clock::Clock;
use buzz_core::ss::roles::Permission;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tower::ServiceExt;
use uuid::Uuid;

use super::alerts::{self, copy, needs};
use super::auth::{self, TeamAuth};
use super::ports::{Fakes, NeedsCall, NoticesCall, Ports};
use super::EntrepreneurState;
use crate::ss::test_support::TestDb;

const TEAM_ORIGIN: &str = "https://team.example.test";
const THABO_CELL: &str = "+27735550118";
const NANDI_CELL: &str = "+27735550110";

struct TestClock(Mutex<DateTime<Utc>>);

impl TestClock {
    fn set(&self, at: DateTime<Utc>) {
        *self.0.lock().expect("clock") = at;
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
        let router = auth::with_team(alerts::routes(), team).with_state(state.clone());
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
            "INSERT INTO ss_entrepreneurs (name, cell, status, active_from) \
             VALUES ($1, $2, $3, '2026-01-01T00:00:00Z') RETURNING id",
        )
        .bind(name)
        .bind(cell)
        .bind(status)
        .fetch_one(&self.db.owner)
        .await
        .expect("insert the entrepreneur")
    }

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

    async fn request(&self, method: Method, uri: &str, body: Option<Value>, token: &str) -> Answer {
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
        let response = self
            .router
            .clone()
            .oneshot(request.body(body).expect("request"))
            .await
            .expect("the router answers");
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
        Answer {
            status,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        }
    }

    async fn get(&self, uri: &str, token: &str) -> Answer {
        self.request(Method::GET, uri, None, token).await
    }

    async fn post(&self, uri: &str, body: Option<Value>, token: &str) -> Answer {
        self.request(Method::POST, uri, body, token).await
    }

    /// Raise one alert in its own transaction, as another module would, then notify.
    async fn raise(
        &self,
        person: Uuid,
        words: copy::AlertCopy,
        link: Option<&str>,
        when: DateTime<Utc>,
    ) -> alerts::Raised {
        let mut tx = self.db.app.begin().await.expect("begin");
        let raised = alerts::raise_at(
            &mut tx,
            person,
            words.kind,
            &words.title,
            words.detail,
            link,
            when,
        )
        .await
        .expect("raise");
        tx.commit().await.expect("commit");
        alerts::notify(&self.state, &raised).await.expect("notify");
        raised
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

    async fn alert_count(&self, person: Uuid) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM ss_entrepreneur_alerts WHERE entrepreneur_id = $1")
            .bind(person)
            .fetch_one(&self.db.owner)
            .await
            .expect("count")
    }
}

// ---- the row and the notice ------------------------------------------------------------------

/// Guard: one alert is one row; a WhatsApp copy goes only for a kind that has a template, sent
/// after the row with the template's variables. `client_paid` has no template, so its row is
/// kept and no notice goes. A client's question is sent under the message template's kind with
/// the sender and business as its two variables. With WhatsApp copies off the row stays and no
/// notice goes, even for the templated kind.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_alert_row_and_notice() {
    let h = Harness::new().await;
    let thabo = h.person("Thabo M.", THABO_CELL, "active").await;
    h.raise(
        thabo,
        copy::client_paid("Corner Bakery", 5000),
        Some("/clients/corner-bakery"),
        h.clock.now(),
    )
    .await;
    assert_eq!(h.alert_count(thabo).await, 1);
    assert!(
        h.notices().is_empty(),
        "client_paid has no WhatsApp template, so no copy may go: {:?}",
        h.notices()
    );

    h.raise(
        thabo,
        copy::client_asked("Nomsa", "Nomsa Beauty", "A page for her second branch"),
        None,
        h.clock.now(),
    )
    .await;
    assert_eq!(
        h.notices(),
        vec![(
            thabo,
            alerts::NOTICE_MESSAGE.to_owned(),
            vec!["Nomsa".to_owned(), "Nomsa Beauty".to_owned()]
        )]
    );

    // Copies off: the row stays, no notice, even for the templated kind.
    sqlx::query("UPDATE ss_entrepreneurs SET notify_whatsapp = false WHERE id = $1")
        .bind(thabo)
        .execute(&h.db.owner)
        .await
        .unwrap();
    h.raise(
        thabo,
        copy::client_asked("Nomsa", "Nomsa Beauty", "And the second branch too"),
        None,
        h.clock.now(),
    )
    .await;
    h.raise(
        thabo,
        copy::call_back_due("Bheki Auto Electric", "14:00"),
        None,
        h.clock.now(),
    )
    .await;
    assert_eq!(h.alert_count(thabo).await, 4);
    assert_eq!(
        h.notices().len(),
        1,
        "a notice went to someone who turned them off"
    );
}

/// Guard: `raise` stamps the injected clock, never the database time, so an alert raised at the
/// test clock's instant is stored at that instant (the database's own time is a different day).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_raise_stamps_the_injected_clock() {
    let h = Harness::new().await;
    let thabo = h.person("Thabo M.", THABO_CELL, "active").await;
    let words = copy::client_paid("Corner Bakery", 5000);
    let mut tx = h.db.app.begin().await.unwrap();
    let raised = alerts::raise(
        &mut tx,
        &*h.clock,
        thabo,
        words.kind,
        &words.title,
        words.detail.clone(),
        None,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(raised.detail, words.detail);
    let stored: DateTime<Utc> = sqlx::query_scalar(
        "SELECT created_at FROM ss_entrepreneur_alerts WHERE entrepreneur_id = $1",
    )
    .bind(thabo)
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    assert_eq!(stored, at("2026-12-08T10:00:00+02:00"));
}

/// Guard: a `client_asked` alert whose detail carries no sender or business cannot render the
/// two-variable message template, so nothing is sent (the row still stands).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_notify_never_sends_a_template_it_cannot_render() {
    let h = Harness::new().await;
    let thabo = h.person("Thabo M.", THABO_CELL, "active").await;
    let mut tx = h.db.app.begin().await.unwrap();
    let raised = alerts::raise_at(
        &mut tx,
        thabo,
        "client_asked",
        "Nomsa Beauty asked a question",
        json!({ "text": "A page for her second branch" }),
        None,
        h.clock.now(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    alerts::notify(&h.state, &raised).await.expect("notify");
    assert_eq!(h.alert_count(thabo).await, 1);
    assert!(
        h.notices().is_empty(),
        "a notice went out with a template variable missing: {:?}",
        h.notices()
    );
}

/// Guard: the alert is part of the caller's transaction. A rolled back change leaves no alert and
/// nobody is messaged (the notice is sent only after the commit).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_a_rolled_back_change_leaves_no_alert() {
    let h = Harness::new().await;
    let thabo = h.person("Thabo M.", THABO_CELL, "active").await;
    let mut tx = h.db.app.begin().await.unwrap();
    let words = copy::client_paid("Corner Bakery", 5000);
    alerts::raise_at(
        &mut tx,
        thabo,
        words.kind,
        &words.title,
        words.detail,
        None,
        h.clock.now(),
    )
    .await
    .unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(h.alert_count(thabo).await, 0);
    assert!(h.notices().is_empty());
}

// ---- the list --------------------------------------------------------------------------------

/// Guard: newest first, stable across pages even when alerts share an instant, each exactly once,
/// with the unread count and the unread flag; marking read changes the flag and the count.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_list_order_and_unread() {
    let h = Harness::new().await;
    let thabo = h.person("Thabo M.", THABO_CELL, "active").await;
    let token = h.session(thabo).await;
    let base = at("2026-12-08T08:00:00Z");
    // Seven alerts: the middle three share one instant.
    let mut ids = Vec::new();
    for n in 0..7i64 {
        let when = base + Duration::minutes(if (2..5).contains(&n) { 2 } else { n * 10 });
        let raised = h
            .raise(
                thabo,
                copy::new_calls(&[&format!("Business {n}")]),
                None,
                when,
            )
            .await;
        ids.push(raised.id);
    }
    assert!(
        h.notices().is_empty(),
        "new_calls has no WhatsApp template, so no copy may go: {:?}",
        h.notices()
    );

    let mut seen: Vec<String> = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let uri = match &cursor {
            Some(c) => format!("/api/ss/team/alerts?limit=3&cursor={c}"),
            None => "/api/ss/team/alerts?limit=3".to_owned(),
        };
        let page = h.get(&uri, &token).await;
        assert_eq!(page.status, 200, "{:?}", page.body);
        assert_eq!(page.body["unread"], 7);
        for alert in page.body["alerts"].as_array().unwrap() {
            assert_eq!(alert["unread"], true);
            seen.push(alert["id"].as_str().unwrap().to_owned());
        }
        pages += 1;
        match page.body["nextCursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
    }
    assert_eq!(pages, 3);
    assert_eq!(seen.len(), 7);
    let mut unique = seen.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 7, "an alert came twice or was skipped");
    // Newest first: created_at desc, id desc.
    let order: Vec<(DateTime<Utc>, Uuid)> = {
        let mut rows: Vec<(DateTime<Utc>, Uuid)> = sqlx::query_as(
            "SELECT created_at, id FROM ss_entrepreneur_alerts WHERE entrepreneur_id = $1",
        )
        .bind(thabo)
        .fetch_all(&h.db.owner)
        .await
        .unwrap();
        rows.sort_by(|a, b| b.cmp(a));
        rows
    };
    let want: Vec<String> = order.iter().map(|(_, id)| id.to_string()).collect();
    assert_eq!(seen, want);

    // Read two, then all.
    let read = h
        .post(
            "/api/ss/team/alerts/read",
            Some(json!({"ids": [ids[0], ids[1]]})),
            &token,
        )
        .await;
    assert_eq!(read.status, 200, "{:?}", read.body);
    assert_eq!(
        (read.body["read"].as_i64(), read.body["unread"].as_i64()),
        (Some(2), Some(5))
    );
    let again = h
        .post(
            "/api/ss/team/alerts/read",
            Some(json!({"ids": [ids[0]]})),
            &token,
        )
        .await;
    assert_eq!(again.body["read"], 0, "reading twice must not count twice");
    let list = h.get("/api/ss/team/alerts?limit=100", &token).await;
    let unread_flags = list.body["alerts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["unread"] == true)
        .count();
    assert_eq!(unread_flags, 5);
    let all = h.post("/api/ss/team/alerts/read", None, &token).await;
    assert_eq!(all.status, 200, "{:?}", all.body);
    assert_eq!(
        (all.body["read"].as_i64(), all.body["unread"].as_i64()),
        (Some(5), Some(0))
    );
    let bad = h.get("/api/ss/team/alerts?cursor=nonsense", &token).await;
    assert_eq!(bad.status, 400);
}

/// Guard: an alert is the person's own. Another person's alert id is a 404 (not a 403, not a
/// silent skip), changes nothing, and the list never shows it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_are_private() {
    let h = Harness::new().await;
    let thabo = h.person("Thabo M.", THABO_CELL, "active").await;
    let nandi = h.person("Nandi P.", NANDI_CELL, "active").await;
    let mine = h
        .raise(
            thabo,
            copy::client_paid("Corner Bakery", 5000),
            None,
            h.clock.now(),
        )
        .await;
    let theirs = h
        .raise(
            nandi,
            copy::client_paid("Nomsa Beauty", 20000),
            None,
            h.clock.now(),
        )
        .await;
    let thabo_token = h.session(thabo).await;

    let refused = h
        .post(
            "/api/ss/team/alerts/read",
            Some(json!({"ids": [mine.id, theirs.id]})),
            &thabo_token,
        )
        .await;
    assert_eq!(refused.status, 404, "{:?}", refused.body);
    let unknown = h
        .post(
            "/api/ss/team/alerts/read",
            Some(json!({"ids": [Uuid::new_v4()]})),
            &thabo_token,
        )
        .await;
    assert_eq!(unknown.status, 404);
    // Nothing changed, for either person.
    let unread: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_entrepreneur_alerts WHERE read_at IS NULL")
            .fetch_one(&h.db.owner)
            .await
            .unwrap();
    assert_eq!(unread, 2);
    let list = h.get("/api/ss/team/alerts", &thabo_token).await;
    let ids: Vec<&str> = list.body["alerts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![mine.id.to_string().as_str()]);
    // No session, no alerts.
    let nobody = h.get("/api/ss/team/alerts", "x".repeat(43).as_str()).await;
    assert_eq!(nobody.status, 401);
}

// ---- the words -------------------------------------------------------------------------------

/// Guard: titles and details are the Alerts board's words (Alerts.dc.html), word for word, and the
/// list sends them as written.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_copy_matches_the_boards() {
    // Copied from the board, not from the builders.
    let board = [
        ("Corner Bakery paid", "You now earn R50 a month"),
        (
            "Nomsa Beauty asked a question",
            "A page for her second branch",
        ),
        ("Call back due at 14:00", "Bheki Auto Electric"),
        ("2 new calls on your list", "Jozi Tiles, Zama Hair Studio"),
        ("November paid: R800", "To Capitec, ending 4410"),
    ];
    let built = [
        copy::client_paid("Corner Bakery", 5000),
        copy::client_asked("Nomsa", "Nomsa Beauty", "A page for her second branch"),
        copy::call_back_due("Bheki Auto Electric", "14:00"),
        copy::new_calls(&["Jozi Tiles", "Zama Hair Studio"]),
        copy::month_paid(11, 80000, "Capitec", "4410"),
    ];
    for (words, (title, detail)) in built.iter().zip(board) {
        assert_eq!(words.title, title);
        assert_eq!(words.detail["text"], detail, "{title}");
        assert!(!words.title.contains('\u{2014}') && !detail.contains('\u{2014}'));
    }
    assert_eq!(
        copy::new_calls(&["Jozi Tiles"]).title,
        "1 new call on your list"
    );

    // And through the route.
    let h = Harness::new().await;
    let thabo = h.person("Thabo M.", THABO_CELL, "active").await;
    let token = h.session(thabo).await;
    for (n, words) in built.into_iter().enumerate() {
        let n = i64::try_from(n).unwrap();
        h.raise(
            thabo,
            words,
            None,
            at("2026-12-08T08:00:00Z") + Duration::minutes(n),
        )
        .await;
    }
    let list = h.get("/api/ss/team/alerts", &token).await;
    let shown: Vec<(String, String)> = list.body["alerts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| {
            (
                a["title"].as_str().unwrap().to_owned(),
                a["detail"]["text"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    let mut want: Vec<(String, String)> = board
        .iter()
        .map(|(t, d)| ((*t).to_owned(), (*d).to_owned()))
        .collect();
    want.reverse();
    assert_eq!(shown, want);
}

// ---- needs a person --------------------------------------------------------------------------

fn raised(h: &Harness) -> Vec<(String, Uuid)> {
    h.fakes
        .needs
        .calls
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            NeedsCall::Raise {
                kind, subject_id, ..
            } => Some((kind, subject_id)),
            _ => None,
        })
        .collect()
}

fn cleared(h: &Harness) -> Vec<(String, Uuid)> {
    h.fakes
        .needs
        .calls
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            NeedsCall::Clear { kind, subject_id } => Some((kind, subject_id)),
            _ => None,
        })
        .collect()
}

/// Guard: a new application is one item until it is decided, then it is cleared and not raised
/// again; a draft payout becomes an item on its pay date and only for the people who approve
/// payouts.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_needs_items_follow_state() {
    let h = Harness::new().await;
    let thabo = h.person("Thabo M.", THABO_CELL, "applied").await;

    let synced = needs::sync(&h.state).await.expect("sync");
    assert_eq!(synced.raised, 1);
    assert_eq!(raised(&h), vec![(needs::APPLICATION.to_owned(), thabo)]);
    assert!(cleared(&h).is_empty());

    // Approved: cleared, and not raised again.
    sqlx::query("UPDATE ss_entrepreneurs SET status = 'approved' WHERE id = $1")
        .bind(thabo)
        .execute(&h.db.owner)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO ss_applications (entrepreneur_id, decision, decided_at) \
         VALUES ($1, 'approve', $2)",
    )
    .bind(thabo)
    .bind(h.clock.now())
    .execute(&h.db.owner)
    .await
    .unwrap();
    let before = raised(&h).len();
    needs::sync(&h.state).await.expect("sync");
    assert_eq!(raised(&h).len(), before, "raised again after the decision");
    assert_eq!(cleared(&h), vec![(needs::APPLICATION.to_owned(), thabo)]);

    // A draft run: nothing before its pay date, one item on it, cleared once approved.
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_payout_runs (month, pay_date) VALUES ('2026-12-01', '2026-12-31') RETURNING id",
    )
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    h.clock.set(at("2026-12-30T10:00:00+02:00"));
    needs::sync(&h.state).await.expect("sync");
    assert!(!raised(&h).iter().any(|(k, _)| k == needs::PAYOUT_RUN_READY));
    h.clock.set(at("2026-12-31T08:00:00+02:00"));
    needs::sync(&h.state).await.expect("sync");
    let payout_items: Vec<_> = raised(&h)
        .into_iter()
        .filter(|(k, _)| k == needs::PAYOUT_RUN_READY)
        .collect();
    assert_eq!(
        payout_items,
        vec![(needs::PAYOUT_RUN_READY.to_owned(), run)]
    );
    assert_eq!(
        needs::permissions_for(needs::PAYOUT_RUN_READY),
        &[Permission::ApprovePayoutsRefunds]
    );
    // The clock moved back before the pay date: the item goes.
    h.clock.set(at("2026-12-30T10:00:00+02:00"));
    needs::sync(&h.state).await.expect("sync");
    assert!(cleared(&h)
        .iter()
        .any(|(k, id)| k == needs::PAYOUT_RUN_READY && *id == run));
}

/// Guard: a commission query waits for an admin until it is decided, and a person on trial who has
/// made the trial calls is one item for the people who approve entrepreneurs.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_needs_items_for_queries_and_trials() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", NANDI_CELL, "active").await;
    let thabo = h.person("Thabo M.", THABO_CELL, "trial").await;
    let business: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_businesses (name, dedupe_key, source) VALUES ('Corner Bakery', $1, 'manual') RETURNING id",
    )
    .bind(format!("test-{}", Uuid::new_v4()))
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    let query: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_commission_queries (entrepreneur_id, business_id, step, text) \
         VALUES ($1, $2, 'got_yes', 'I got the yes') RETURNING id",
    )
    .bind(nandi)
    .bind(business)
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    // Five recorded trial calls for Thabo.
    for _ in 0..5 {
        let call_business: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_businesses (name, dedupe_key, source) VALUES ('Trial', $1, 'manual') RETURNING id",
        )
        .bind(format!("test-{}", Uuid::new_v4()))
        .fetch_one(&h.db.owner)
        .await
        .unwrap();
        let call: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_calls (business_id, reason, entrepreneur_id, state, is_trial, trial_no, closed_at) \
             VALUES ($1, 'offer_ignored', $2, 'done', true, 1, $3) RETURNING id",
        )
        .bind(call_business)
        .bind(thabo)
        .bind(h.clock.now())
        .fetch_one(&h.db.owner)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO ss_call_attempts (call_id, business_id, entrepreneur_id, try_no, result, recorded_at) \
             VALUES ($1, $2, $3, 1, 'will_pay', $4)",
        )
        .bind(call)
        .bind(call_business)
        .bind(thabo)
        .bind(h.clock.now())
        .execute(&h.db.owner)
        .await
        .unwrap();
    }
    needs::sync(&h.state).await.expect("sync");
    let items = raised(&h);
    assert!(
        items.contains(&(needs::COMMISSION_QUERY.to_owned(), query)),
        "{items:?}"
    );
    assert!(
        items.contains(&(needs::TRIAL_READY.to_owned(), thabo)),
        "{items:?}"
    );
    assert_eq!(
        needs::permissions_for(needs::COMMISSION_QUERY),
        &[
            Permission::ApproveEntrepreneurs,
            Permission::ChangePricesCommission
        ]
    );
    assert_eq!(
        needs::permissions_for(needs::TRIAL_READY),
        &[Permission::ApproveEntrepreneurs]
    );
    assert!(needs::permissions_for("something_else").is_empty());
    let text = h
        .fakes
        .needs
        .calls
        .calls()
        .into_iter()
        .find_map(|c| match c {
            NeedsCall::Raise { kind, text, .. } if kind == needs::COMMISSION_QUERY => Some(text),
            _ => None,
        })
        .unwrap();
    assert_eq!(text, "Nandi P. asks about Corner Bakery");

    // Decided: cleared. Passed the trial: cleared.
    sqlx::query(
        "UPDATE ss_commission_queries SET state = 'granted', decided_at = $2 WHERE id = $1",
    )
    .bind(query)
    .bind(h.clock.now())
    .execute(&h.db.owner)
    .await
    .unwrap();
    sqlx::query("UPDATE ss_entrepreneurs SET status = 'active', active_from = $2 WHERE id = $1")
        .bind(thabo)
        .bind(h.clock.now())
        .execute(&h.db.owner)
        .await
        .unwrap();
    needs::sync(&h.state).await.expect("sync");
    let gone = cleared(&h);
    assert!(gone.contains(&(needs::COMMISSION_QUERY.to_owned(), query)));
    assert!(gone.contains(&(needs::TRIAL_READY.to_owned(), thabo)));
}

/// Guard: an item whose need ended while the relay was down for weeks is still cleared on the
/// next sync, for every kind. A clear window of a few days would leave those items on the list
/// forever, pointing at people and runs that were decided long ago.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_needs_items_clear_after_long_downtime() {
    let h = Harness::new().await;
    let long_ago = h.clock.now() - Duration::days(30);

    // Application decided 30 days ago.
    let applicant = h.person("Thabo M.", THABO_CELL, "applied").await;
    needs::sync(&h.state).await.expect("sync");
    assert!(raised(&h)
        .iter()
        .any(|(k, id)| k == needs::APPLICATION && *id == applicant));
    sqlx::query("UPDATE ss_entrepreneurs SET status = 'approved' WHERE id = $1")
        .bind(applicant)
        .execute(&h.db.owner)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO ss_applications (entrepreneur_id, decision, decided_at) \
         VALUES ($1, 'approve', $2)",
    )
    .bind(applicant)
    .bind(long_ago)
    .execute(&h.db.owner)
    .await
    .unwrap();
    needs::sync(&h.state).await.expect("sync");
    assert!(
        cleared(&h)
            .iter()
            .any(|(k, id)| k == needs::APPLICATION && *id == applicant),
        "an application decided 30 days ago was not cleared"
    );

    // Commission query answered 30 days ago.
    let asker = h.person("Nandi P.", NANDI_CELL, "active").await;
    let business: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_businesses (name, dedupe_key, source) VALUES ('Corner Bakery', $1, 'manual') RETURNING id",
    )
    .bind(format!("test-{}", Uuid::new_v4()))
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    let query: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_commission_queries (entrepreneur_id, business_id, step, text) \
         VALUES ($1, $2, 'got_yes', 'I got the yes') RETURNING id",
    )
    .bind(asker)
    .bind(business)
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    needs::sync(&h.state).await.expect("sync");
    assert!(raised(&h)
        .iter()
        .any(|(k, id)| k == needs::COMMISSION_QUERY && *id == query));
    sqlx::query(
        "UPDATE ss_commission_queries SET state = 'granted', decided_at = $2 WHERE id = $1",
    )
    .bind(query)
    .bind(long_ago)
    .execute(&h.db.owner)
    .await
    .unwrap();
    needs::sync(&h.state).await.expect("sync");
    assert!(
        cleared(&h)
            .iter()
            .any(|(k, id)| k == needs::COMMISSION_QUERY && *id == query),
        "a query answered 30 days ago was not cleared"
    );

    // Payout run approved 30 days ago.
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_payout_runs (month, pay_date) VALUES ('2026-11-01', '2026-11-30') RETURNING id",
    )
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    needs::sync(&h.state).await.expect("sync");
    assert!(raised(&h)
        .iter()
        .any(|(k, id)| k == needs::PAYOUT_RUN_READY && *id == run));
    let approver: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_admins (email, name, role) \
         VALUES ('ada@example.test', 'Ada', 'everything') RETURNING id",
    )
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    sqlx::query(
        "UPDATE ss_payout_runs SET state = 'approved', approved_by = $3, \
         lines_hash = $4, approved_at = $2 WHERE id = $1",
    )
    .bind(run)
    .bind(long_ago)
    .bind(approver)
    .bind(vec![7u8; 32])
    .execute(&h.db.owner)
    .await
    .unwrap();
    needs::sync(&h.state).await.expect("sync");
    assert!(
        cleared(&h)
            .iter()
            .any(|(k, id)| k == needs::PAYOUT_RUN_READY && *id == run),
        "a run approved 30 days ago was not cleared"
    );
}

/// Guard (NEW-1): more decided applications than one run's page (500) must not hide a later
/// decided application that still has an open item. The clear read selects only terminal rows
/// that still have an open item, so the later item clears in one run and the next run is a no-op
/// (`Synced.cleared` counts only items that actually closed).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_application_clear_reaches_past_five_hundred_decided_rows() {
    let h = Harness::new().await;
    // 501 decided applications, all older than the later one below, none with an open item.
    sqlx::query(
        "WITH people AS ( \
           INSERT INTO ss_entrepreneurs (name, cell, status, active_from) \
           SELECT 'Decided ' || g, '+2774' || lpad(g::text, 7, '0'), 'approved', \
                  '2026-01-01T00:00:00Z' \
             FROM generate_series(1, 501) g RETURNING id, cell) \
         INSERT INTO ss_applications (entrepreneur_id, decision, decided_at) \
         SELECT id, 'approve', \
                '2026-06-01T00:00:00Z'::timestamptz \
                  + ((substring(cell from 6)::int) || ' hours')::interval \
           FROM people",
    )
    .execute(&h.db.owner)
    .await
    .unwrap();

    let applicant = h.person("Thabo M.", THABO_CELL, "applied").await;
    needs::sync(&h.state).await.expect("sync");
    assert!(raised(&h)
        .iter()
        .any(|(k, id)| k == needs::APPLICATION && *id == applicant));
    sqlx::query("UPDATE ss_entrepreneurs SET status = 'approved' WHERE id = $1")
        .bind(applicant)
        .execute(&h.db.owner)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO ss_applications (entrepreneur_id, decision, decided_at) \
         VALUES ($1, 'approve', $2)",
    )
    .bind(applicant)
    .bind(h.clock.now())
    .execute(&h.db.owner)
    .await
    .unwrap();

    let synced = needs::sync(&h.state).await.expect("sync");
    assert!(
        cleared(&h)
            .iter()
            .any(|(k, id)| k == needs::APPLICATION && *id == applicant),
        "a decided application past 500 older decided rows was not cleared"
    );
    assert_eq!(synced.cleared, 1, "only the one open item closed");

    let clears_before = cleared(&h).len();
    let synced = needs::sync(&h.state).await.expect("sync");
    assert_eq!(synced.cleared, 0, "a second run closes nothing");
    assert_eq!(
        cleared(&h).len(),
        clears_before,
        "a second run clears nothing"
    );
}

/// Guard (NEW-1): the same bound for answered commission queries: 501 answered queries older
/// than a later answered query with an open item must not hide it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_query_clear_reaches_past_five_hundred_answered_rows() {
    let h = Harness::new().await;
    let asker = h.person("Nandi P.", NANDI_CELL, "active").await;
    let business: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_businesses (name, dedupe_key, source) \
         VALUES ('Corner Bakery', $1, 'manual') RETURNING id",
    )
    .bind(format!("test-{}", Uuid::new_v4()))
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ss_commission_queries \
           (entrepreneur_id, business_id, step, text, state, decided_at) \
         SELECT $1, $2, 'got_yes', 'I got the yes', 'granted', \
                '2026-06-01T00:00:00Z'::timestamptz + ((g::text) || ' hours')::interval \
           FROM generate_series(1, 501) g",
    )
    .bind(asker)
    .bind(business)
    .execute(&h.db.owner)
    .await
    .unwrap();

    let query: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_commission_queries (entrepreneur_id, business_id, step, text) \
         VALUES ($1, $2, 'got_yes', 'Later question') RETURNING id",
    )
    .bind(asker)
    .bind(business)
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    needs::sync(&h.state).await.expect("sync");
    assert!(raised(&h)
        .iter()
        .any(|(k, id)| k == needs::COMMISSION_QUERY && *id == query));
    sqlx::query(
        "UPDATE ss_commission_queries SET state = 'granted', decided_at = $2 WHERE id = $1",
    )
    .bind(query)
    .bind(h.clock.now())
    .execute(&h.db.owner)
    .await
    .unwrap();

    let synced = needs::sync(&h.state).await.expect("sync");
    assert!(
        cleared(&h)
            .iter()
            .any(|(k, id)| k == needs::COMMISSION_QUERY && *id == query),
        "an answered query past 500 older answered rows was not cleared"
    );
    assert_eq!(synced.cleared, 1, "only the one open item closed");

    let clears_before = cleared(&h).len();
    let synced = needs::sync(&h.state).await.expect("sync");
    assert_eq!(synced.cleared, 0, "a second run closes nothing");
    assert_eq!(
        cleared(&h).len(),
        clears_before,
        "a second run clears nothing"
    );
}

/// Guard (NEW-1): the same bound for trial moved-on clears: 501 people who moved on from trial
/// earlier (each with a recorded trial call) must not hide a later one with an open item.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_trial_clear_reaches_past_five_hundred_moved_on_rows() {
    let h = Harness::new().await;
    sqlx::query(
        "WITH people AS ( \
           INSERT INTO ss_entrepreneurs (name, cell, status, active_from) \
           SELECT 'Moved ' || g, '+2775' || lpad(g::text, 7, '0'), 'active', \
                  '2026-01-01T00:00:00Z' \
             FROM generate_series(1, 501) g RETURNING id, cell), \
         biz AS ( \
           INSERT INTO ss_businesses (name, dedupe_key, source) \
           VALUES ('Trial Biz', 'test-' || gen_random_uuid()::text, 'manual') RETURNING id), \
         calls AS ( \
           INSERT INTO ss_calls \
             (business_id, reason, entrepreneur_id, state, is_trial, trial_no, closed_at) \
           SELECT biz.id, 'offer_ignored', p.id, 'done', true, 1, \
                  '2026-06-01T00:00:00Z'::timestamptz \
                    + ((substring(p.cell from 6)::int) || ' hours')::interval \
             FROM people p, biz RETURNING id, entrepreneur_id) \
         INSERT INTO ss_call_attempts \
           (call_id, business_id, entrepreneur_id, try_no, result, recorded_at) \
         SELECT c.id, biz.id, c.entrepreneur_id, 1, 'will_pay', '2026-06-01T00:00:00Z' \
           FROM calls c, biz",
    )
    .execute(&h.db.owner)
    .await
    .unwrap();

    // A person on trial with enough recorded trial calls: one open trial item.
    let thabo = h.person("Thabo M.", THABO_CELL, "trial").await;
    let business: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_businesses (name, dedupe_key, source) VALUES ('Trial', $1, 'manual') RETURNING id",
    )
    .bind(format!("test-{}", Uuid::new_v4()))
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    for _ in 0..5 {
        let call: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_calls (business_id, reason, entrepreneur_id, state, is_trial, trial_no, closed_at) \
             VALUES ($1, 'offer_ignored', $2, 'done', true, 1, $3) RETURNING id",
        )
        .bind(business)
        .bind(thabo)
        .bind(h.clock.now())
        .fetch_one(&h.db.owner)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO ss_call_attempts (call_id, business_id, entrepreneur_id, try_no, result, recorded_at) \
             VALUES ($1, $2, $3, 1, 'will_pay', $4)",
        )
        .bind(call)
        .bind(business)
        .bind(thabo)
        .bind(h.clock.now())
        .execute(&h.db.owner)
        .await
        .unwrap();
    }
    needs::sync(&h.state).await.expect("sync");
    assert!(raised(&h)
        .iter()
        .any(|(k, id)| k == needs::TRIAL_READY && *id == thabo));

    // Moved on much later than the 501 seeded people.
    sqlx::query("UPDATE ss_entrepreneurs SET status = 'active', active_from = $2 WHERE id = $1")
        .bind(thabo)
        .bind(h.clock.now())
        .execute(&h.db.owner)
        .await
        .unwrap();

    let synced = needs::sync(&h.state).await.expect("sync");
    assert!(
        cleared(&h)
            .iter()
            .any(|(k, id)| k == needs::TRIAL_READY && *id == thabo),
        "a moved-on trial past 500 older moved-on rows was not cleared"
    );
    assert_eq!(synced.cleared, 1, "only the one open item closed");

    let clears_before = cleared(&h).len();
    let synced = needs::sync(&h.state).await.expect("sync");
    assert_eq!(synced.cleared, 0, "a second run closes nothing");
    assert_eq!(
        cleared(&h).len(),
        clears_before,
        "a second run clears nothing"
    );
}

/// Guard: the module registers the needs sync as a job.
#[test]
fn alerts_registers_the_needs_sync_job() {
    let jobs = alerts::jobs();
    assert!(jobs.iter().any(|j| j.name == "entrepreneur_needs_sync"));
}

// ---- speed -----------------------------------------------------------------------------------

fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|l| l.strip_prefix("Execution Time: "))
        .and_then(|l| l.trim_end_matches(" ms").parse().ok())
        .unwrap_or(f64::MAX)
}

/// 10 times the expected size: 200 people with 100 alerts each (20,000 rows, a few unread), 500
/// applications waiting, 400 commission queries open, 36 payout runs and 10 people on trial.
async fn seed_ten_times(h: &Harness) {
    let steps = [
        "INSERT INTO ss_entrepreneurs (name, cell, status, active_from) \
         SELECT 'Person ' || g, '+2773' || lpad(g::text, 7, '0'), \
                CASE WHEN g <= 150 THEN 'active' WHEN g <= 190 THEN 'paused' \
                     WHEN g <= 200 THEN 'trial' ELSE 'applied' END, \
                '2026-01-01T00:00:00Z' \
           FROM generate_series(1, 700) g",
        "INSERT INTO ss_businesses (name, dedupe_key, source) \
         SELECT 'Biz ' || g, 'k' || g, 'manual' FROM generate_series(1, 2000) g",
        "INSERT INTO ss_entrepreneur_alerts (entrepreneur_id, kind, title, detail, read_at, created_at) \
         SELECT e.id, 'client_paid', 'Biz ' || g || ' paid', '{\"text\": \"You now earn R50 a month\"}'::jsonb, \
                CASE WHEN g > 5 THEN '2026-12-01T00:00:00Z'::timestamptz END, \
                '2026-06-01T00:00:00Z'::timestamptz + (g || ' hours')::interval \
           FROM (SELECT id FROM ss_entrepreneurs ORDER BY cell LIMIT 200) e, generate_series(1, 100) g",
        "INSERT INTO ss_commission_queries (entrepreneur_id, business_id, step, text) \
         SELECT (SELECT id FROM ss_entrepreneurs WHERE status = 'active' ORDER BY cell LIMIT 1 OFFSET (g % 150)), \
                b.id, 'got_yes', 'I got the yes' \
           FROM generate_series(1, 400) g JOIN (SELECT id, row_number() OVER (ORDER BY name) n FROM ss_businesses) b \
                ON b.n = g",
        "INSERT INTO ss_payout_runs (month, pay_date, state, approved_at, approved_by, lines_hash, paid_at) \
         SELECT (date '2024-01-01' + (g || ' months')::interval)::date, \
                (date '2024-01-01' + (g || ' months')::interval)::date + 27, 'draft', NULL, NULL, NULL, NULL \
           FROM generate_series(0, 35) g",
        "ANALYZE",
    ];
    for sql in steps {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&h.db.owner)
            .await
            .unwrap_or_else(|e| panic!("seed step failed: {e}\n{sql}"));
    }
}

/// Speed: the alert list, the cursor page, the unread count and "mark all read" at 10 times the
/// expected size use `ss_entrepreneur_alerts_person_idx` or the unread index (never a sequential
/// scan of the alerts), and each runs in under 50 ms (EXPLAIN (ANALYZE, BUFFERS)). The plans print
/// with `--nocapture`.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_every_query_uses_an_index_at_ten_times_size() {
    let h = Harness::new().await;
    seed_ten_times(&h).await;
    let (person, created_at, id): (Uuid, DateTime<Utc>, Uuid) = sqlx::query_as(
        "SELECT entrepreneur_id, created_at, id FROM ss_entrepreneur_alerts \
          WHERE entrepreneur_id = (SELECT id FROM ss_entrepreneurs ORDER BY cell LIMIT 1 OFFSET 50) \
          ORDER BY created_at DESC, id DESC LIMIT 1 OFFSET 30",
    )
    .fetch_one(&h.db.owner)
    .await
    .unwrap();

    for (name, sql, binds) in [
        ("first page", alerts::LIST_FIRST_SQL, 2),
        ("next page", alerts::LIST_AFTER_SQL, 4),
        ("unread count", alerts::UNREAD_SQL, 1),
        ("mark all read", alerts::MARK_ALL_SQL, 2),
    ] {
        let mut tx = h.db.owner.begin().await.expect("tx");
        sqlx::raw_sql("SET LOCAL enable_seqscan = off")
            .execute(&mut *tx)
            .await
            .expect("set");
        let explain = format!("EXPLAIN (ANALYZE, BUFFERS) {sql}");
        let query = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(explain)).bind(person);
        let plan: Vec<String> = match binds {
            1 => query.fetch_all(&mut *tx).await,
            2 if name == "mark all read" => query.bind(h.clock.now()).fetch_all(&mut *tx).await,
            2 => query.bind(31_i64).fetch_all(&mut *tx).await,
            _ => {
                query
                    .bind(created_at)
                    .bind(id)
                    .bind(31_i64)
                    .fetch_all(&mut *tx)
                    .await
            }
        }
        .unwrap_or_else(|e| panic!("{name}: {e}"));
        tx.rollback().await.expect("rollback");
        let text = plan.join("\n");
        println!("---- {name}\n{text}");
        assert!(
            !text.contains("Seq Scan on ss_entrepreneur_alerts"),
            "{name} reads all the alerts:\n{text}"
        );
        let ms = execution_ms(&text);
        let bar = crate::ss::perf_bar::time_bar_ms(50.0);
        assert!(ms < bar, "{name} took {ms} ms (bar {bar}):\n{text}");
    }
}

/// Speed: one `needs::sync` run over 500 waiting applications, 400 open commission queries, 36
/// payout runs and 10 people on trial (with the fake port) takes under 2 s, and a second run
/// right after it takes about the same (it does not grow). The times print.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_a_needs_sync_is_fast_at_ten_times_size() {
    let h = Harness::new().await;
    seed_ten_times(&h).await;
    let bar = crate::ss::perf_bar::time_bar_ms(2000.0);
    for run in 1..=2 {
        let started = std::time::Instant::now();
        let synced = needs::sync(&h.state).await.expect("sync");
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        println!(
            "needs sync {run}: raised {}, cleared {} in {ms:.0} ms",
            synced.raised, synced.cleared
        );
        assert!(ms < bar, "the needs sync took {ms} ms (bar {bar})");
    }
    // A page of the list and the unread count over the real route, with a real session.
    let person: Uuid = sqlx::query_scalar(
        "SELECT id FROM ss_entrepreneurs WHERE status = 'active' ORDER BY cell LIMIT 1 OFFSET 3",
    )
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    let token = h.session(person).await;
    let started = std::time::Instant::now();
    let page = h.get("/api/ss/team/alerts?limit=30", &token).await;
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    println!("alert list page: {ms:.0} ms");
    assert_eq!(page.status, 200, "{:?}", page.body);
    assert_eq!(page.body["alerts"].as_array().map(Vec::len), Some(30));
    let bar = crate::ss::perf_bar::time_bar_ms(500.0);
    assert!(ms < bar, "the alert list took {ms} ms (bar {bar})");
}

/// Speed (NEW-1): the three needs clear reads at ten times the decided-row volume (5,010 decided
/// applications, answered queries and moved-on trial people) follow the open-subject array by
/// index (never a sequential scan of the big tables) and run under the 50 ms bar. The cost is
/// bounded by the open items handed in, not by how many decided rows the tables hold. Plans
/// print with `--nocapture`.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn alerts_needs_clear_reads_use_indexes_at_ten_times_size() {
    let h = Harness::new().await;
    let decided_people: Vec<Uuid> = sqlx::query_scalar(
        "WITH people AS ( \
           INSERT INTO ss_entrepreneurs (name, cell, status, active_from) \
           SELECT 'Decided ' || g, '+2776' || lpad(g::text, 7, '0'), 'approved', \
                  '2026-01-01T00:00:00Z' \
             FROM generate_series(1, 5010) g RETURNING id) \
         INSERT INTO ss_applications (entrepreneur_id, decision, decided_at) \
         SELECT id, 'approve', \
                '2026-06-01T00:00:00Z'::timestamptz + (rn || ' hours')::interval \
           FROM (SELECT id, row_number() OVER (ORDER BY id) rn FROM people) p \
          RETURNING entrepreneur_id",
    )
    .fetch_all(&h.db.owner)
    .await
    .unwrap();
    assert_eq!(decided_people.len(), 5010, "seeded decided applications");
    let asker = h.person("Nandi P.", NANDI_CELL, "active").await;
    let business: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_businesses (name, dedupe_key, source) \
         VALUES ('Corner Bakery', $1, 'manual') RETURNING id",
    )
    .bind(format!("test-{}", Uuid::new_v4()))
    .fetch_one(&h.db.owner)
    .await
    .unwrap();
    let answered_queries: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO ss_commission_queries \
           (entrepreneur_id, business_id, step, text, state, decided_at) \
         SELECT $1, $2, 'got_yes', 'I got the yes', 'granted', \
                '2026-06-01T00:00:00Z'::timestamptz + (g || ' hours')::interval \
           FROM generate_series(1, 5010) g RETURNING id",
    )
    .bind(asker)
    .bind(business)
    .fetch_all(&h.db.owner)
    .await
    .unwrap();
    let moved_on_people: Vec<Uuid> = sqlx::query_scalar(
        "INSERT INTO ss_entrepreneurs (name, cell, status, active_from) \
         SELECT 'Moved ' || g, '+2777' || lpad(g::text, 7, '0'), 'active', \
                '2026-01-01T00:00:00Z' \
           FROM generate_series(1, 5010) g RETURNING id",
    )
    .fetch_all(&h.db.owner)
    .await
    .unwrap();
    sqlx::query(
        "WITH biz AS ( \
           INSERT INTO ss_businesses (name, dedupe_key, source) \
           VALUES ('Trial Biz', 'test-' || gen_random_uuid()::text, 'manual') RETURNING id), \
         calls AS ( \
           INSERT INTO ss_calls \
             (business_id, reason, entrepreneur_id, state, is_trial, trial_no, closed_at) \
           SELECT biz.id, 'offer_ignored', e.id, 'done', true, 1, \
                  '2026-06-01T00:00:00Z'::timestamptz + ((substring(e.cell from 6)::int) || ' minutes')::interval \
             FROM ss_entrepreneurs e, biz \
            WHERE e.cell LIKE '+2777%' \
           RETURNING id, entrepreneur_id) \
         INSERT INTO ss_call_attempts \
           (call_id, business_id, entrepreneur_id, try_no, result, recorded_at) \
         SELECT c.id, biz.id, c.entrepreneur_id, 1, 'will_pay', '2026-06-01T00:00:00Z' \
           FROM calls c, biz",
    )
    .execute(&h.db.owner)
    .await
    .unwrap();
    sqlx::raw_sql("ANALYZE").execute(&h.db.owner).await.unwrap();

    let open_applications: Vec<Uuid> = decided_people[..501].to_vec();
    let open_queries: Vec<Uuid> = answered_queries[..501].to_vec();
    let open_trials: Vec<Uuid> = moved_on_people[..501].to_vec();
    for (name, sql, open_ids, scanned) in [
        (
            "application clears",
            needs::APPLICATION_CLEARS_SQL,
            &open_applications,
            &["ss_applications", "ss_entrepreneurs"][..],
        ),
        (
            "trial clears",
            needs::TRIAL_CLEARS_SQL,
            &open_trials,
            &["ss_entrepreneurs", "ss_call_attempts", "ss_calls"][..],
        ),
        (
            "commission clears",
            needs::COMMISSION_CLEARS_SQL,
            &open_queries,
            &["ss_commission_queries"][..],
        ),
    ] {
        let mut tx = h.db.owner.begin().await.expect("tx");
        sqlx::raw_sql("SET LOCAL enable_seqscan = off")
            .execute(&mut *tx)
            .await
            .expect("set");
        let explain = format!("EXPLAIN (ANALYZE, BUFFERS) {sql}");
        let plan: Vec<String> = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(explain))
            .bind(open_ids)
            .bind(500_i64)
            .fetch_all(&mut *tx)
            .await
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        tx.rollback().await.expect("rollback");
        let text = plan.join("\n");
        println!("---- {name}\n{text}");
        for table in scanned {
            assert!(
                !text.contains(&format!("Seq Scan on {table}")),
                "{name} sequentially scans {table}:\n{text}"
            );
        }
        let ms = execution_ms(&text);
        let bar = crate::ss::perf_bar::time_bar_ms(50.0);
        assert!(ms < bar, "{name} took {ms} ms (bar {bar}):\n{text}");
    }
}
