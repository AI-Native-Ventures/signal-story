//! The Pipeline board and card moves, against a real database through the real routes.

use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::Arc;

use axum::Router;
use buzz_core::ss::clock::Clock;
use buzz_core::ss::roles::Role;
use buzz_core::ss::stage::Stage;
use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::{json, Value};
use uuid::Uuid;

use super::pipeline::{
    self, Evidence, EvidenceKind, Hook, HookError, Hooks, Move, MoveActor, MoveError, MoveOptions,
};
use super::test_support::{TestApp, TestClient};

/// A clock that stands still at one moment.
struct FixedClock(DateTime<Utc>);

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
}

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 9, 10, 0, 0).unwrap()
}

static NEXT_NUMBER: AtomicI64 = AtomicI64::new(1);

struct T {
    app: TestApp,
    client: TestClient,
    hooks: Hooks,
}

impl T {
    async fn new() -> Self {
        Self::with_hooks(Hooks::new()).await
    }

    async fn with_hooks(hooks: Hooks) -> Self {
        let app = TestApp::new().await;
        let router: Router = pipeline::routes_with_hooks(
            app.db.app.clone(),
            Arc::new(FixedClock(t0())),
            hooks.clone(),
        );
        let client = app.client_for(router, &app.owner_admin.clone());
        Self { app, client, hooks }
    }

    fn client_as(&self, admin: &super::test_support::TestAdmin) -> TestClient {
        let router = pipeline::routes_with_hooks(
            self.app.db.app.clone(),
            Arc::new(FixedClock(t0())),
            self.hooks.clone(),
        );
        self.app.client_for(router, admin)
    }

    /// One accepted lead in `stage`.
    async fn lead(&self, stage: &str) -> Uuid {
        let n = NEXT_NUMBER.fetch_add(1, Ordering::SeqCst);
        sqlx::query_scalar(
            "INSERT INTO ss_businesses (name, wa_id, dedupe_key, source, stage, accepted_at, \
                                        stage_changed_at, location) \
             VALUES ('Card ' || $1::text, '27' || lpad($1::text, 9, '0'), 'card-' || $1::text, \
                     'manual', $2, now(), now(), 'Soweto') RETURNING id",
        )
        .bind(n)
        .bind(stage)
        .fetch_one(&self.app.db.owner)
        .await
        .expect("insert a lead")
    }

    async fn mv(&self, id: Uuid, to: &str, from: &str) -> super::test_support::TestResponse {
        self.client
            .post(
                "/api/ss/pipeline/move",
                json!({"businessId": id, "to": to, "expectedFrom": from}),
            )
            .await
    }

    async fn stage_of(&self, id: Uuid) -> String {
        sqlx::query_scalar("SELECT stage FROM ss_businesses WHERE id = $1")
            .bind(id)
            .fetch_one(&self.app.db.owner)
            .await
            .expect("stage")
    }

    async fn events_of(&self, id: Uuid) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM ss_stage_events WHERE business_id = $1")
            .bind(id)
            .fetch_one(&self.app.db.owner)
            .await
            .expect("events")
    }

    async fn board(&self, query: &str) -> Value {
        let r = self.client.get(&format!("/api/ss/pipeline{query}")).await;
        assert_eq!(r.status(), 200, "{}", r.text());
        r.json()
    }
}

fn column<'a>(board: &'a Value, stage: &str) -> &'a Value {
    board["columns"]
        .as_array()
        .expect("columns")
        .iter()
        .find(|c| c["stage"] == stage)
        .unwrap_or_else(|| panic!("column {stage}"))
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn hand_move_logs() {
    let t = T::new().await;
    let id = t.lead("offer_sent").await;
    let r = t.mv(id, "lost", "offer_sent").await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(r.json()["stage"], "lost");
    assert_eq!(t.stage_of(id).await, "lost");
    #[allow(clippy::type_complexity)]
    let events: Vec<(Option<String>, String, String, Option<String>, String)> = sqlx::query_as(
        "SELECT from_stage, to_stage, actor_kind, actor_id, evidence_kind \
         FROM ss_stage_events WHERE business_id = $1",
    )
    .bind(id)
    .fetch_all(&t.app.db.owner)
    .await
    .expect("events");
    assert_eq!(
        events,
        vec![(
            Some("offer_sent".into()),
            "lost".into(),
            "admin".into(),
            Some(t.app.owner_admin.id.to_string()),
            "manual".into()
        )]
    );
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, "pipeline.card_moved");
    assert_eq!(line.details, json!({"from": "offer_sent", "to": "lost"}));
    assert_eq!(
        line.actor_id.as_deref(),
        Some(t.app.owner_admin.id.to_string().as_str())
    );
    assert_eq!(line.target_id, id.to_string());
    assert_eq!(t.app.db.activity_count().await, 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn paying_cannot_be_set_by_hand() {
    let t = T::new().await;
    let id = t.lead("opened_not_paying").await;
    let r = t.mv(id, "paying", "opened_not_paying").await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (409, Some("paying_needs_payment"))
    );
    assert_eq!(
        (t.stage_of(id).await.as_str(), t.events_of(id).await),
        ("opened_not_paying", 0)
    );

    let paying = t.lead("paying").await;
    for to in ["lost", "offer_sent", "not_contacted"] {
        let r = t.mv(paying, to, "paying").await;
        assert_eq!(
            (r.status(), r.json()["error"].as_str()),
            (409, Some("paying_is_owned_by_billing")),
            "{to}"
        );
    }
    assert_eq!(
        (t.stage_of(paying).await.as_str(), t.events_of(paying).await),
        ("paying", 0)
    );
    // Marking a paying client lost by hand is refused the same way.
    let r = t
        .client
        .post(
            &format!("/api/ss/leads/{paying}/lost"),
            json!({"reason": "Other"}),
        )
        .await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (409, Some("paying_is_owned_by_billing"))
    );
    // The same stage is refused too.
    let r = t.mv(id, "opened_not_paying", "opened_not_paying").await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (409, Some("same_stage"))
    );
    assert_eq!(t.app.db.activity_count().await, 0);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_admins_move_the_same_card() {
    let t = T::new().await;
    let second = t.app.admin(Role::RunTheDay).await;
    let second_client = t.client_as(&second);
    let id = t.lead("offer_sent").await;
    let first = t.mv(id, "said_build_it", "offer_sent").await;
    assert_eq!(first.status(), 200, "{}", first.text());
    // The second admin still saw it in Offer sent.
    let r = second_client
        .post(
            "/api/ss/pipeline/move",
            json!({"businessId": id, "to": "lost", "expectedFrom": "offer_sent"}),
        )
        .await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (409, Some("stage_changed"))
    );
    assert_eq!(r.json()["currentStage"], "said_build_it");
    assert_eq!(t.stage_of(id).await, "said_build_it");
    assert_eq!(t.events_of(id).await, 1, "no event for the refused move");
    assert_eq!(t.app.db.activity_count().await, 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_admins_at_the_same_instant_make_one_move() {
    let t = T::new().await;
    let second = t.app.admin(Role::RunTheDay).await;
    let second_client = t.client_as(&second);
    let id = t.lead("offer_sent").await;
    let body = |to: &str| json!({"businessId": id, "to": to, "expectedFrom": "offer_sent"});
    let (a, b) = tokio::join!(
        t.client.post("/api/ss/pipeline/move", body("lost")),
        second_client.post("/api/ss/pipeline/move", body("said_build_it")),
    );
    let mut statuses = [a.status(), b.status()];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409], "{} / {}", a.text(), b.text());
    assert_eq!(t.events_of(id).await, 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn hook_is_in_the_same_transaction() {
    let t = T::new().await;
    let pool = t.app.db.app.clone();
    let id = t.lead("offer_sent").await;
    let calls = Arc::new(AtomicUsize::new(0));
    let fail = Arc::new(std::sync::atomic::AtomicBool::new(true));

    let hooks = Hooks::new();
    let (c, f, pool_seen) = (Arc::clone(&calls), Arc::clone(&fail), pool.clone());
    let hook: Hook = Arc::new(move |conn, event| {
        let (c, f, pool_seen) = (Arc::clone(&c), Arc::clone(&f), pool_seen.clone());
        Box::pin(async move {
            c.fetch_add(1, Ordering::SeqCst);
            // The hook's connection sees the event the move just wrote ...
            let mine: i64 =
                sqlx::query_scalar("SELECT count(*) FROM ss_stage_events WHERE id = $1")
                    .bind(event.id)
                    .fetch_one(&mut *conn)
                    .await
                    .map_err(|e| HookError(e.to_string()))?;
            // ... and nobody else does yet: it is not committed.
            let others: i64 =
                sqlx::query_scalar("SELECT count(*) FROM ss_stage_events WHERE id = $1")
                    .bind(event.id)
                    .fetch_one(&pool_seen)
                    .await
                    .map_err(|e| HookError(e.to_string()))?;
            if (mine, others) != (1, 0) {
                return Err(HookError(format!(
                    "not in the move's transaction: {mine} {others}"
                )));
            }
            if f.load(Ordering::SeqCst) {
                return Err(HookError("designer queue is down".into()));
            }
            Ok(())
        })
    });
    hooks.on_enter(Stage::SaidBuildIt, Arc::clone(&hook));

    let mv = || Move {
        business: id,
        to: Stage::SaidBuildIt,
        expected_from: Stage::OfferSent,
        actor: MoveActor::Admin(t.app.owner_admin.id),
        evidence: Evidence::manual(),
    };

    // A hook that errors rolls the move back, even when the caller then commits.
    let mut tx = pool.begin().await.expect("begin");
    let err = pipeline::move_with(&mut tx, mv(), MoveOptions::default(), &hooks)
        .await
        .expect_err("the hook fails");
    assert!(matches!(err, MoveError::Hook(_)), "{err:?}");
    tx.commit().await.expect("the caller commits anyway");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        (t.stage_of(id).await.as_str(), t.events_of(id).await),
        ("offer_sent", 0)
    );
    assert_eq!(t.app.db.activity_count().await, 0);

    // Over HTTP the same hook gives an error and changes nothing.
    let with_hook = T::with_hooks(hooks.clone()).await;
    let id2 = with_hook.lead("offer_sent").await;
    let r = with_hook.mv(id2, "said_build_it", "offer_sent").await;
    assert_eq!(r.status(), 500, "{}", r.text());
    assert_eq!(with_hook.stage_of(id2).await, "offer_sent");
    assert_eq!(with_hook.events_of(id2).await, 0);

    // A hook that succeeds is called exactly once and the move stands.
    fail.store(false, Ordering::SeqCst);
    calls.store(0, Ordering::SeqCst);
    let mut tx = pool.begin().await.expect("begin");
    let event = pipeline::move_with(&mut tx, mv(), MoveOptions::default(), &hooks)
        .await
        .expect("the move");
    tx.commit().await.expect("commit");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        (event.from, event.to),
        (Some(Stage::OfferSent), Stage::SaidBuildIt)
    );
    assert_eq!(
        (t.stage_of(id).await.as_str(), t.events_of(id).await),
        ("said_build_it", 1)
    );
    // Hooks of other stages are not called.
    let other = t.lead("not_contacted").await;
    let mut tx = pool.begin().await.expect("begin");
    pipeline::move_with(
        &mut tx,
        Move {
            business: other,
            to: Stage::OfferSent,
            expected_from: Stage::NotContacted,
            actor: MoveActor::System,
            evidence: Evidence {
                kind: EvidenceKind::Message,
                reference: Some("wamid.1".into()),
            },
        },
        MoveOptions::default(),
        &hooks,
    )
    .await
    .expect("move");
    tx.commit().await.expect("commit");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_registered_hooks_run_for_move_in_tx() {
    let t = T::new().await;
    let pool = t.app.db.app.clone();
    let mine = t.lead("not_contacted").await;
    let calls = Arc::new(AtomicUsize::new(0));
    let c = Arc::clone(&calls);
    // Registered for the life of the process, so it acts only on this test's card.
    pipeline::on_enter(
        Stage::OfferSent,
        Arc::new(move |_conn, event| {
            let c = Arc::clone(&c);
            let wanted = mine;
            Box::pin(async move {
                if event.business == wanted {
                    c.fetch_add(1, Ordering::SeqCst);
                }
                Ok(())
            })
        }),
    );
    let mut tx = pool.begin().await.expect("begin");
    pipeline::move_in_tx(
        &mut tx,
        Move {
            business: mine,
            to: Stage::OfferSent,
            expected_from: Stage::NotContacted,
            actor: MoveActor::System,
            evidence: Evidence {
                kind: EvidenceKind::Message,
                reference: None,
            },
        },
    )
    .await
    .expect("move");
    tx.commit().await.expect("commit");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_prospect_is_not_a_card() {
    let t = T::new().await;
    let prospect: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_businesses (name, dedupe_key, source) VALUES ('P', 'p|x', 'scout') RETURNING id",
    )
    .fetch_one(&t.app.db.owner)
    .await
    .expect("prospect");
    let r = t.mv(prospect, "lost", "not_contacted").await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (404, Some("not_found"))
    );
    let r = t
        .client
        .post(
            &format!("/api/ss/leads/{prospect}/lost"),
            json!({"reason": "x"}),
        )
        .await;
    assert_eq!(r.status(), 404);
    assert_eq!(t.events_of(prospect).await, 0);
    let board = t.board("").await;
    assert_eq!(column(&board, "not_contacted")["count"], 0);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn mark_lost_stores_the_reason_and_reopening_clears_it() {
    let t = T::new().await;
    let id = t.lead("preview_sent").await;
    for bad in [json!({"reason": "  "}), json!({"reason": "x".repeat(201)})] {
        let r = t
            .client
            .post(&format!("/api/ss/leads/{id}/lost"), bad)
            .await;
        assert_eq!(
            (r.status(), r.json()["error"].as_str()),
            (422, Some("reason_required"))
        );
    }
    let r = t
        .client
        .post(
            &format!("/api/ss/leads/{id}/lost"),
            json!({"reason": " Too expensive "}),
        )
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let reason: Option<String> =
        sqlx::query_scalar("SELECT lost_reason FROM ss_businesses WHERE id = $1")
            .bind(id)
            .fetch_one(&t.app.db.owner)
            .await
            .expect("reason");
    assert_eq!(reason.as_deref(), Some("Too expensive"));
    assert_eq!(
        t.app.db.last_activity().await.details,
        json!({"from": "preview_sent", "to": "lost"})
    );
    // Already lost.
    let r = t
        .client
        .post(
            &format!("/api/ss/leads/{id}/lost"),
            json!({"reason": "Again"}),
        )
        .await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (409, Some("same_stage"))
    );
    // A person reopens it: the reason goes.
    let r = t.mv(id, "offer_sent", "lost").await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let reason: Option<String> =
        sqlx::query_scalar("SELECT lost_reason FROM ss_businesses WHERE id = $1")
            .bind(id)
            .fetch_one(&t.app.db.owner)
            .await
            .expect("reason");
    assert_eq!(reason, None);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn hand_move_records_no_consent() {
    let t = T::new().await;
    let id = t.lead("offer_sent").await;
    let r = t.mv(id, "said_build_it", "offer_sent").await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(t.stage_of(id).await, "said_build_it");
    let consents: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_notice_consents")
        .fetch_one(&t.app.db.owner)
        .await
        .expect("consents");
    assert_eq!(consents, 0);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn who_may_move_and_who_may_look() {
    let t = T::new().await;
    let id = t.lead("offer_sent").await;
    let see_money = t.app.admin(Role::SeeMoney).await;
    let money = t.client_as(&see_money);
    for r in [
        money.get("/api/ss/pipeline").await,
        money.get("/api/ss/pipeline/columns/offer_sent").await,
        money
            .post(
                "/api/ss/pipeline/move",
                json!({"businessId": id, "to": "lost", "expectedFrom": "offer_sent"}),
            )
            .await,
        money
            .post(&format!("/api/ss/leads/{id}/lost"), json!({"reason": "x"}))
            .await,
    ] {
        assert_eq!(
            (r.status(), r.json()["error"].as_str()),
            (403, Some("not_allowed")),
            "{}",
            r.text()
        );
    }
    assert_eq!(t.stage_of(id).await, "offer_sent");
    let run = t.app.admin(Role::RunTheDay).await;
    let run_client = t.client_as(&run);
    assert_eq!(run_client.get("/api/ss/pipeline").await.status(), 200);
    assert_eq!(
        run_client
            .post(
                "/api/ss/pipeline/move",
                json!({"businessId": id, "to": "lost", "expectedFrom": "offer_sent"}),
            )
            .await
            .status(),
        200
    );
    // Bad bodies and queries.
    let r = t
        .client
        .post(
            "/api/ss/pipeline/move",
            json!({"businessId": id, "to": "nowhere", "expectedFrom": "lost"}),
        )
        .await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (400, Some("bad_body"))
    );
    for (uri, code) in [
        ("/api/ss/pipeline?period=forever", "bad_period"),
        ("/api/ss/pipeline?campaign=nope", "bad_campaign"),
        ("/api/ss/pipeline?entrepreneur=nope", "bad_entrepreneur"),
        ("/api/ss/pipeline/columns/lost?cursor=nope", "bad_cursor"),
    ] {
        let r = t.client.get(uri).await;
        assert_eq!(
            (r.status(), r.json()["error"].as_str()),
            (400, Some(code)),
            "{uri}"
        );
    }
    assert_eq!(
        t.client
            .get("/api/ss/pipeline/columns/nowhere")
            .await
            .status(),
        404
    );
}

/// Insert stage events for one business, `age` before the test clock's now.
async fn event(t: &T, id: Uuid, from: Option<&str>, to: &str, age: Duration) {
    sqlx::query(
        "INSERT INTO ss_stage_events (business_id, from_stage, to_stage, at, actor_kind, evidence_kind) \
         VALUES ($1, $2, $3, $4, 'system', 'system')",
    )
    .bind(id)
    .bind(from)
    .bind(to)
    .bind(t0() - age)
    .execute(&t.app.db.owner)
    .await
    .expect("event");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn percent_and_stuck() {
    let t = T::new().await;
    // 846 in Offer sent, all of which entered Not contacted and Offer sent a day ago; 127 of
    // them also entered Said Build it (127 of 846 is 15 percent).
    let base = NEXT_NUMBER.fetch_add(846, Ordering::SeqCst);
    sqlx::query(
        "INSERT INTO ss_businesses (name, wa_id, dedupe_key, source, stage, accepted_at, \
                                    stage_changed_at, last_activity_at) \
         SELECT 'Offer ' || ($1 + g), '27' || lpad(($1 + g)::text, 9, '0'), 'offer-' || ($1 + g), \
                'scout', 'offer_sent', $2, $2, $2 \
         FROM generate_series(1, 846) g",
    )
    .bind(base)
    .bind(t0() - Duration::hours(1))
    .execute(&t.app.db.owner)
    .await
    .expect("846 offers");
    sqlx::query(
        "WITH b AS (SELECT id, row_number() OVER (ORDER BY id) AS rn FROM ss_businesses) \
         INSERT INTO ss_stage_events (business_id, from_stage, to_stage, at, actor_kind, evidence_kind) \
         SELECT b.id, m.f, m.t, $1, 'system', 'system' \
         FROM b JOIN (VALUES (NULL::text, 'not_contacted', 0), ('not_contacted', 'offer_sent', 0), \
                             ('offer_sent', 'said_build_it', 1)) AS m (f, t, only_first) ON true \
         WHERE m.only_first = 0 OR b.rn <= 127",
    )
    .bind(t0() - Duration::days(1))
    .execute(&t.app.db.owner)
    .await
    .expect("events");

    let board = t.board("").await;
    let offer = column(&board, "offer_sent");
    assert_eq!(offer["count"], 846);
    assert_eq!(offer["moveOnPercent"], 15);
    assert_eq!(offer["stuck"], 0, "nothing waited long yet");
    assert_eq!(column(&board, "not_contacted")["moveOnPercent"], 100);
    assert_eq!(column(&board, "paying")["moveOnPercent"], Value::Null);
    assert_eq!(column(&board, "lost")["stuck"], Value::Null);
    assert_eq!(offer["cards"].as_array().unwrap().len(), 5);
    assert_eq!(offer["more"], true);
    // Where they stop: 85 percent of the offers got no Build it. Nobody entered the others.
    assert_eq!(
        board["whereTheyStop"],
        json!([{"reason": "offerNotAnswered", "percent": 85}])
    );
    assert_eq!(board["keeping"], Value::Null);

    // The 72 hour line, on the test clock: 71h 59m 59s and exactly 72h are not stuck,
    // 72h 00m 01s is.
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM ss_businesses ORDER BY id LIMIT 3")
        .fetch_all(&t.app.db.owner)
        .await
        .expect("three cards");
    for (id, age) in [
        (
            ids[0],
            Duration::hours(71) + Duration::minutes(59) + Duration::seconds(59),
        ),
        (ids[1], Duration::hours(72)),
        (ids[2], Duration::hours(72) + Duration::seconds(1)),
    ] {
        sqlx::query("UPDATE ss_businesses SET stage_changed_at = $2 WHERE id = $1")
            .bind(id)
            .bind(t0() - age)
            .execute(&t.app.db.owner)
            .await
            .expect("age the card");
    }
    let board = t.board("").await;
    assert_eq!(column(&board, "offer_sent")["stuck"], 1);
    assert_eq!(
        board["stuck"][0],
        json!({"kind": "offerIgnored", "count": 1})
    );
    // The stuck flag of a card agrees with the count.
    // The aged cards are the oldest in the column, so follow the pages to the end.
    let mut stuck_cards: Vec<Value> = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let url = match &cursor {
            Some(c) => format!("/api/ss/pipeline/columns/offer_sent?limit=200&cursor={c}"),
            None => "/api/ss/pipeline/columns/offer_sent?limit=200".to_string(),
        };
        let page = t.client.get(&url).await.json();
        stuck_cards.extend(
            page["cards"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|c| c["stuck"] == true)
                .cloned(),
        );
        match page["next"].as_str() {
            Some(n) => cursor = Some(n.to_string()),
            None => break,
        }
    }
    assert_eq!(stuck_cards.len(), 1);
    assert_eq!(stuck_cards[0]["id"], ids[2].to_string());
    // The hours are the setting's: 100 hours makes none stuck. At 1 hour the three aged cards are
    // stuck and the 843 that are exactly 1 hour old are not (the line is strict, as at 72 hours).
    for (hours, want) in [(100, 0), (1, 3)] {
        sqlx::query("INSERT INTO ss_settings (key, version, value) VALUES ('outreach.ignored_hours', $1, $2)")
            .bind(if hours == 100 { 1 } else { 2 })
            .bind(json!(hours))
            .execute(&t.app.db.owner)
            .await
            .expect("setting");
        let board = t.board("").await;
        assert_eq!(column(&board, "offer_sent")["stuck"], want, "{hours} hours");
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_period_limits_the_percent() {
    let t = T::new().await;
    let a = t.lead("offer_sent").await;
    let b = t.lead("offer_sent").await;
    // `a` entered both columns long ago; `b` entered Offer sent and Said Build it last week.
    event(
        &t,
        a,
        Some("not_contacted"),
        "offer_sent",
        Duration::days(100),
    )
    .await;
    event(
        &t,
        a,
        Some("offer_sent"),
        "said_build_it",
        Duration::days(99),
    )
    .await;
    event(
        &t,
        b,
        Some("not_contacted"),
        "offer_sent",
        Duration::days(7),
    )
    .await;
    let board = t.board("?period=30d").await;
    assert_eq!(column(&board, "offer_sent")["moveOnPercent"], 0);
    assert_eq!(board["period"], "30d");
    let board = t.board("?period=all").await;
    assert_eq!(column(&board, "offer_sent")["moveOnPercent"], 50);
    let board = t.board("?period=7d").await;
    assert_eq!(column(&board, "offer_sent")["moveOnPercent"], 0);
    // Nobody entered a column in the period: no percent at all, not a made-up zero.
    let board = t.board("?period=1d").await;
    assert_eq!(column(&board, "offer_sent")["moveOnPercent"], Value::Null);
    assert_eq!(board["whereTheyStop"], json!([]));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn by_campaign_sums() {
    let t = T::new().await;
    let mut campaigns = Vec::new();
    for name in ["Upholstery", "Locksmiths"] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_campaigns (name, location, target, budget_cents, created_by) \
             VALUES ($1, 'Soweto', 10, 0, $2) RETURNING id",
        )
        .bind(name)
        .bind(t.app.owner_admin.id)
        .fetch_one(&t.app.db.owner)
        .await
        .expect("campaign");
        campaigns.push(id);
    }
    // (campaign, entered offer sent, of which said Build it): 5/2 and 3/1, and 4/1 with none.
    for (campaign, offers, builds) in [
        (Some(campaigns[0]), 5, 2),
        (Some(campaigns[1]), 3, 1),
        (None, 4, 1),
    ] {
        for i in 0..offers {
            let id = t.lead("offer_sent").await;
            sqlx::query("UPDATE ss_businesses SET campaign_id = $2 WHERE id = $1")
                .bind(id)
                .bind(campaign)
                .execute(&t.app.db.owner)
                .await
                .expect("tag");
            event(&t, id, None, "not_contacted", Duration::days(3)).await;
            event(
                &t,
                id,
                Some("not_contacted"),
                "offer_sent",
                Duration::days(2),
            )
            .await;
            if i < builds {
                event(
                    &t,
                    id,
                    Some("offer_sent"),
                    "said_build_it",
                    Duration::days(1),
                )
                .await;
            }
        }
    }
    // One business found a long time ago does not count in the period.
    let old = t.lead("offer_sent").await;
    event(&t, old, None, "not_contacted", Duration::days(200)).await;

    let board = t.board("").await;
    let rows = board["byCampaign"].as_array().expect("rows");
    assert_eq!(rows.len(), 3);
    let sum = |key: &str| rows.iter().map(|r| r[key].as_i64().unwrap()).sum::<i64>();
    let (found, offers, builds) = (sum("found"), sum("offersSent"), sum("saidBuildIt"));
    assert_eq!((found, offers, builds), (12, 12, 4));
    // The rows add up to the board's own figures ...
    assert_eq!(
        (
            board["totals"]["found"].as_i64(),
            board["totals"]["offersSent"].as_i64(),
            board["totals"]["saidBuildIt"].as_i64()
        ),
        (Some(found), Some(offers), Some(builds))
    );
    // ... and to what the events say, counted another way.
    let oracle = |stage: &'static str| {
        let pool = t.app.db.owner.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(DISTINCT business_id) FROM ss_stage_events WHERE to_stage = $1 AND at >= $2",
            )
            .bind(stage)
            .bind(t0() - Duration::days(30))
            .fetch_one(&pool)
            .await
            .expect("oracle")
        }
    };
    assert_eq!(
        (
            oracle("not_contacted").await,
            oracle("offer_sent").await,
            oracle("said_build_it").await
        ),
        (found, offers, builds)
    );
    // Each row is its campaign's own figures; the unnamed row is the businesses no campaign found.
    let row = |name: Option<&str>| {
        rows.iter()
            .find(|r| r["name"].as_str() == name)
            .unwrap_or_else(|| panic!("row {name:?}"))
    };
    assert_eq!(
        (
            row(Some("Upholstery"))["found"].as_i64(),
            row(Some("Upholstery"))["saidBuildIt"].as_i64()
        ),
        (Some(5), Some(2))
    );
    assert_eq!(row(Some("Upholstery"))["buildItPercent"], 40.0);
    assert_eq!(row(Some("Locksmiths"))["offersSent"], 3);
    assert_eq!(row(None)["found"], 4);
    assert_eq!(row(None)["id"], Value::Null);
    assert_eq!(
        rows.last().unwrap()["id"],
        Value::Null,
        "the no-campaign row is last"
    );
    // The figures later phases fill are null.
    assert_eq!(row(Some("Upholstery"))["previews"], Value::Null);
    assert_eq!(row(Some("Upholstery"))["paying"], Value::Null);
    // Filtering the board by campaign filters the rows and the columns together.
    let board = t.board(&format!("?campaign={}", campaigns[0])).await;
    assert_eq!(board["byCampaign"].as_array().unwrap().len(), 1);
    assert_eq!(board["totals"]["found"], 5);
    assert_eq!(column(&board, "offer_sent")["count"], 5);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn column_pages_never_repeat_and_follow_the_filter() {
    let t = T::new().await;
    let mut ids = Vec::new();
    for _ in 0..5 {
        ids.push(t.lead("said_build_it").await);
    }
    // All five entered the stage at the same instant.
    sqlx::query("UPDATE ss_businesses SET stage_changed_at = '2026-12-01T10:00:00Z' WHERE stage = 'said_build_it'")
        .execute(&t.app.db.owner)
        .await
        .expect("same instant");
    let entrepreneur = Uuid::new_v4();
    sqlx::query("UPDATE ss_businesses SET entrepreneur_id = $1 WHERE id = $2")
        .bind(entrepreneur)
        .bind(ids[0])
        .execute(&t.app.db.owner)
        .await
        .expect("assign");
    let mut seen = Vec::new();
    let mut cursor = String::new();
    loop {
        let r = t
            .client
            .get(&format!(
                "/api/ss/pipeline/columns/said_build_it?limit=2&cursor={cursor}"
            ))
            .await;
        assert_eq!(r.status(), 200, "{}", r.text());
        let page = r.json();
        for c in page["cards"].as_array().unwrap() {
            seen.push(c["id"].as_str().unwrap().to_owned());
        }
        match page["next"].as_str() {
            Some(n) => cursor = n.to_owned(),
            None => break,
        }
    }
    assert_eq!(seen.len(), 5);
    assert_eq!(
        seen.iter().collect::<std::collections::HashSet<_>>().len(),
        5
    );
    let board = t.board(&format!("?entrepreneur={entrepreneur}")).await;
    assert_eq!(column(&board, "said_build_it")["count"], 1);
    assert_eq!(column(&board, "said_build_it")["more"], false);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn board_explain_at_500k() {
    use buzz_db::ss_stage_events::{self, BoardFilter};
    let t = T::new().await;
    super::leads_postgres_tests::seed_at_ten_times_launch(&t.app.db).await;
    let campaign: Uuid = sqlx::query_scalar(
        "SELECT campaign_id FROM ss_businesses WHERE campaign_id IS NOT NULL LIMIT 1",
    )
    .fetch_one(&t.app.db.owner)
    .await
    .expect("a campaign");
    let mut conn = t.app.db.app.acquire().await.expect("connection");
    let mut summary: Vec<(String, f64)> = Vec::new();
    let by_campaign = BoardFilter {
        campaign: Some(campaign),
        ..Default::default()
    };
    for (label, filter, since) in [
        (
            "30d",
            BoardFilter::default(),
            Some(Utc::now() - Duration::days(30)),
        ),
        ("all time", BoardFilter::default(), None),
        (
            "30d by campaign",
            by_campaign,
            Some(Utc::now() - Duration::days(30)),
        ),
    ] {
        // Once to warm the cache, then the one that is reported.
        let _ = ss_stage_events::explain_board(
            &mut conn,
            filter,
            Utc::now() - Duration::hours(72),
            since,
        )
        .await
        .expect("warm-up");
        let plans = ss_stage_events::explain_board(
            &mut conn,
            filter,
            Utc::now() - Duration::hours(72),
            since,
        )
        .await
        .expect("plans");
        for (name, lines) in plans {
            let plan = lines.join("\n");
            let ms = super::leads_postgres_tests::execution_ms(&plan);
            eprintln!("---- board {label} / {name}: {ms} ms\n{plan}\n");
            summary.push((format!("{label} / {name}"), ms));
        }
    }
    drop(conn);
    // The whole board, as the route answers it, timed from the outside (warm, then five runs).
    for query in ["", "?period=all", &format!("?campaign={campaign}")] {
        let _ = t.client.get(&format!("/api/ss/pipeline{query}")).await;
        let mut times = Vec::new();
        for _ in 0..5 {
            let started = std::time::Instant::now();
            let r = t.client.get(&format!("/api/ss/pipeline{query}")).await;
            assert_eq!(r.status(), 200, "{}", r.text());
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        times.sort_by(|a, b| a.partial_cmp(b).unwrap());
        eprintln!(
            "route /api/ss/pipeline{query}: median {:.1} ms, worst {:.1} ms",
            times[2], times[4]
        );
        summary.push((format!("route {query:?} median"), times[2]));
    }
    // A move at this size: one warm-up move, then the median of five more.
    let cards: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM ss_businesses WHERE stage = 'offer_sent' AND accepted_at IS NOT NULL LIMIT 6",
    )
    .fetch_all(&t.app.db.owner)
    .await
    .expect("cards");
    let mut times = Vec::new();
    for (i, card) in cards.iter().enumerate() {
        let started = std::time::Instant::now();
        let r = t.mv(*card, "lost", "offer_sent").await;
        assert_eq!(r.status(), 200, "{}", r.text());
        if i > 0 {
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    summary.push(("move, median of five (warm)".to_owned(), times[2]));
    eprintln!("\nSUMMARY (ms)");
    for (name, ms) in &summary {
        eprintln!("{ms:9.2}  {name}");
    }
}
