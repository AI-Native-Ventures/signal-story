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
    // 7 days ago is the 2nd of December; the last seven Johannesburg days start on the 3rd.
    let board = t.board("?period=7d").await;
    assert_eq!(column(&board, "offer_sent")["moveOnPercent"], Value::Null);
    let board = t.board("?period=8d").await;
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

/// Insert one stage event at an absolute instant.
async fn event_at(t: &T, id: Uuid, to: &str, at: DateTime<Utc>) {
    sqlx::query(
        "INSERT INTO ss_stage_events (business_id, from_stage, to_stage, at, actor_kind, evidence_kind) \
         VALUES ($1, NULL, $2, $3, 'system', 'system')",
    )
    .bind(id)
    .bind(to)
    .bind(at)
    .execute(&t.app.db.owner)
    .await
    .expect("event");
}

type RollupRow = (String, chrono::NaiveDate, Uuid, String, i64, i64);

/// Every row of the rollup, in key order, to compare two states of the table.
async fn rollup_rows(t: &T) -> Vec<RollupRow> {
    sqlx::query_as(
        "SELECT grain::text, bucket, campaign_key, stage, entered, moved_on FROM ss_stage_rollup \
         ORDER BY grain, bucket, campaign_key, stage",
    )
    .fetch_all(&t.app.db.owner)
    .await
    .expect("rollup rows")
}

/// R148: the percent is of the businesses that FIRST entered the column in the period. A
/// business that entered before the period and moved on inside it is in neither number.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn entered_before_the_period_and_moved_inside_does_not_count() {
    let t = T::new().await;
    let early = t.lead("said_build_it").await;
    let recent = t.lead("offer_sent").await;
    event(&t, early, None, "offer_sent", Duration::days(100)).await;
    event(
        &t,
        early,
        Some("offer_sent"),
        "said_build_it",
        Duration::days(5),
    )
    .await;
    event(&t, recent, None, "offer_sent", Duration::days(5)).await;
    let board = t.board("?period=30d").await;
    // One business entered Offer sent in the period and has not moved on: 0 percent. (Counting
    // the event of `early` would give 1 of 1 = 100.)
    assert_eq!(board["totals"]["offersSent"], 1);
    assert_eq!(column(&board, "offer_sent")["moveOnPercent"], 0);
    assert_eq!(board["totals"]["saidBuildIt"], 1);
    // Over all time both entered and one moved on.
    let board = t.board("?period=all").await;
    assert_eq!(board["totals"]["offersSent"], 2);
    assert_eq!(column(&board, "offer_sent")["moveOnPercent"], 50);
}

/// A week nobody entered a column in shows no figure (zero entered), not 100 percent.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_paused_week_has_nobody_entered_and_no_percent() {
    let t = T::new().await;
    let a = t.lead("said_build_it").await;
    event(&t, a, None, "offer_sent", Duration::days(20)).await;
    event(
        &t,
        a,
        Some("offer_sent"),
        "said_build_it",
        Duration::days(2),
    )
    .await;
    let board = t.board("?period=7d").await;
    assert_eq!(board["totals"]["offersSent"], 0);
    assert_eq!(column(&board, "offer_sent")["moveOnPercent"], Value::Null);
    assert_eq!(board["whereTheyStop"], json!([]));
    assert_eq!(board["totals"]["saidBuildIt"], 1);
    assert_eq!(column(&board, "said_build_it")["moveOnPercent"], 0);
}

/// A business that bounces through a stage counts once, and moved never exceeds entered.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_bouncing_business_counts_once() {
    let t = T::new().await;
    let a = t.lead("offer_sent").await;
    for (stage, days) in [
        ("offer_sent", 6),
        ("said_build_it", 5),
        ("offer_sent", 4),
        ("said_build_it", 3),
        ("offer_sent", 2),
    ] {
        event(&t, a, None, stage, Duration::days(days)).await;
    }
    let board = t.board("?period=30d").await;
    assert_eq!(board["totals"]["offersSent"], 1);
    assert_eq!(board["totals"]["saidBuildIt"], 1);
    assert_eq!(column(&board, "offer_sent")["moveOnPercent"], 100);
    let over: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_stage_rollup WHERE moved_on > entered")
            .fetch_one(&t.app.db.owner)
            .await
            .expect("over");
    assert_eq!(over, 0, "moved never exceeds entered");
}

/// The percent does not depend on the order the events arrive in: a business whose Said Build it
/// event was written before its Offer sent event moved on just the same.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_order_events_arrive_in_does_not_matter() {
    let t = T::new().await;
    let forward = t.lead("said_build_it").await;
    let backward = t.lead("said_build_it").await;
    event(&t, forward, None, "offer_sent", Duration::days(3)).await;
    event(&t, forward, None, "said_build_it", Duration::days(2)).await;
    event(&t, backward, None, "said_build_it", Duration::days(2)).await;
    event(&t, backward, None, "offer_sent", Duration::days(3)).await;
    let board = t.board("?period=30d").await;
    assert_eq!(board["totals"]["offersSent"], 2);
    assert_eq!(column(&board, "offer_sent")["moveOnPercent"], 100);
}

/// R149: a day is a Johannesburg day. 23:30 and 00:30 local fall on different days, and the
/// UTC day would put both on the same one.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn days_are_johannesburg_days() {
    let t = T::new().await;
    let before = t.lead("offer_sent").await;
    let after = t.lead("offer_sent").await;
    // The test clock is 2026-12-09 12:00 in Johannesburg. 23:30 on the 8th is 21:30 UTC, 00:30 on
    // the 9th is 22:30 UTC.
    event_at(
        &t,
        before,
        "offer_sent",
        Utc.with_ymd_and_hms(2026, 12, 8, 21, 30, 0).unwrap(),
    )
    .await;
    event_at(
        &t,
        after,
        "offer_sent",
        Utc.with_ymd_and_hms(2026, 12, 8, 22, 30, 0).unwrap(),
    )
    .await;
    let one = t.board("?period=1d").await;
    assert_eq!(
        one["totals"]["offersSent"], 1,
        "only 00:30 on the 9th is today"
    );
    let two = t.board("?period=2d").await;
    assert_eq!(two["totals"]["offersSent"], 2);
    let days: Vec<String> = sqlx::query_scalar(
        "SELECT bucket::text FROM ss_stage_rollup WHERE grain = 'd' AND stage = 'offer_sent' ORDER BY bucket",
    )
    .fetch_all(&t.app.db.owner)
    .await
    .expect("buckets");
    assert_eq!(days, ["2026-12-08", "2026-12-09"]);
}

/// The SQL stage order is the Rust one (the Rust order is the source).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn sql_stage_order_equals_the_rust_order() {
    let t = T::new().await;
    let board: Vec<&str> = Stage::ALL
        .iter()
        .filter(|s| **s != Stage::Lost)
        .map(|s| s.as_str())
        .collect();
    let sql: Vec<String> = sqlx::query_scalar("SELECT unnest(ss_board_stages())")
        .fetch_all(&t.app.db.owner)
        .await
        .expect("stages");
    assert_eq!(sql, board);
    for (i, stage) in board.iter().enumerate() {
        let rank: i32 = sqlx::query_scalar("SELECT ss_stage_rank($1)")
            .bind(stage)
            .fetch_one(&t.app.db.owner)
            .await
            .expect("rank");
        assert_eq!(usize::try_from(rank).unwrap(), i + 1, "{stage}");
    }
    let lost: i32 = sqlx::query_scalar("SELECT ss_stage_rank('lost')")
        .fetch_one(&t.app.db.owner)
        .await
        .expect("rank");
    assert_eq!(lost, 0);
    let checks: Vec<String> = sqlx::query_scalar(
        "SELECT pg_get_constraintdef(oid) FROM pg_constraint \
         WHERE conrelid = 'ss_stage_rollup'::regclass AND contype = 'c' \
           AND pg_get_constraintdef(oid) LIKE '%not_contacted%'",
    )
    .fetch_all(&t.app.db.owner)
    .await
    .expect("check");
    assert_eq!(checks.len(), 1);
    for stage in &board {
        assert!(checks[0].contains(stage), "{stage} in the table's check");
    }
}

/// A deterministic pseudo-random run of events (including Lost, repeats and any order), checked
/// three ways: the rollup the trigger kept against a plain Rust oracle for several periods, the
/// percent against the pure rule, and a rebuild against what the trigger kept.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn trigger_rollup_matches_the_pure_rule_and_a_rebuild() {
    use buzz_core::ss::stage::{move_on_percent, Entry};
    use buzz_db::ss_stage_rollup::{self, johannesburg_date, RollupWindow};
    use std::collections::{HashMap, HashSet};

    let t = T::new().await;
    let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
    let mut next = move |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let stages: Vec<&str> = Stage::ALL.iter().map(|s| s.as_str()).collect();
    // (business, stage, instant) in the order written.
    let mut written: Vec<(Uuid, &str, DateTime<Utc>)> = Vec::new();
    let mut ids = Vec::new();
    for _ in 0..60 {
        ids.push(t.lead("offer_sent").await);
    }
    for _ in 0..260 {
        let id = ids[usize::try_from(next(ids.len() as u64)).unwrap()];
        let stage = stages[usize::try_from(next(stages.len() as u64)).unwrap()];
        let at = t0() - Duration::minutes(i64::try_from(next(70 * 24 * 60)).unwrap());
        event_at(&t, id, stage, at).await;
        written.push((id, stage, at));
    }

    // The oracle: first entry (lowest id, which is write order) per business and board stage.
    let board_stages = &stages[..6];
    let mut first: HashMap<(Uuid, &str), DateTime<Utc>> = HashMap::new();
    let mut any: HashSet<(Uuid, &str)> = HashSet::new();
    for (id, stage, at) in &written {
        any.insert((*id, stage));
        first.entry((*id, stage)).or_insert(*at);
    }
    let today = johannesburg_date(t0());
    let mut conn = t.app.db.owner.acquire().await.expect("connection");
    for days in [
        Some(1),
        Some(7),
        Some(30),
        Some(45),
        Some(90),
        Some(200),
        None,
    ] {
        let window = RollupWindow::ending(today, days);
        let rows = ss_stage_rollup::funnel(&mut conn, Default::default(), &window)
            .await
            .expect("funnel");
        let row = rows.first().copied().unwrap_or_default();
        let got = [
            (row.entered_not_contacted, row.moved_not_contacted),
            (row.entered_offer_sent, row.moved_offer_sent),
            (row.entered_said_build_it, row.moved_said_build_it),
            (row.entered_preview_sent, row.moved_preview_sent),
            (row.entered_opened_not_paying, row.moved_opened_not_paying),
            (row.entered_paying, 0),
        ];
        for (n, stage) in board_stages.iter().enumerate() {
            let cohort: Vec<Uuid> = ids
                .iter()
                .copied()
                .filter(|id| {
                    first.get(&(*id, *stage)).is_some_and(|at| {
                        days.is_none_or(|d| johannesburg_date(*at) > today - Duration::days(d))
                    })
                })
                .collect();
            let moved: Vec<Uuid> = if n < 5 {
                cohort
                    .iter()
                    .copied()
                    .filter(|id| any.contains(&(*id, board_stages[n + 1])))
                    .collect()
            } else {
                Vec::new()
            };
            let want = (
                i64::try_from(cohort.len()).unwrap(),
                i64::try_from(moved.len()).unwrap(),
            );
            assert_eq!(got[n], want, "{stage}, period {days:?}");
            if n < 5 {
                // The pure rule takes this column's cohort and who of it entered the next one.
                let mut entries: Vec<Entry> = cohort
                    .iter()
                    .map(|id| Entry {
                        business: *id,
                        stage: Stage::parse(stage).unwrap(),
                    })
                    .collect();
                entries.extend(moved.iter().map(|id| Entry {
                    business: *id,
                    stage: Stage::parse(board_stages[n + 1]).unwrap(),
                }));
                let pure = move_on_percent(&entries, Stage::parse(board_stages[n + 1]).unwrap());
                assert_eq!(
                    super::pipeline::percent(want.1, want.0).unwrap_or(0),
                    pure,
                    "{stage}, period {days:?}"
                );
            }
        }
    }
    drop(conn);

    // A rebuild writes exactly what the trigger kept.
    let kept = rollup_rows(&t).await;
    assert!(!kept.is_empty());
    let written_rows: i64 = sqlx::query_scalar("SELECT ss_stage_rollup_rebuild()")
        .fetch_one(&t.app.db.owner)
        .await
        .expect("rebuild");
    assert_eq!(usize::try_from(written_rows).unwrap(), kept.len());
    assert_eq!(rollup_rows(&t).await, kept);
    let over: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_stage_rollup WHERE moved_on > entered")
            .fetch_one(&t.app.db.owner)
            .await
            .expect("over");
    assert_eq!(over, 0);
}

/// Many writers at once, all booking into the same hot rows: no deadlock, and the table is what a
/// rebuild would write.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn concurrent_moves_do_not_deadlock_and_equal_a_rebuild() {
    let t = T::new().await;
    let mut ids = Vec::new();
    for _ in 0..40 {
        ids.push(t.lead("offer_sent").await);
    }
    let mut tasks = Vec::new();
    for chunk in ids.chunks(5) {
        let pool = t.app.db.owner.clone();
        let chunk = chunk.to_vec();
        let at = t0();
        tasks.push(tokio::spawn(async move {
            for (i, id) in chunk.iter().enumerate() {
                let mut tx = pool.begin().await.expect("begin");
                // Alternate the order so some businesses write the later stage first.
                let order: [&str; 3] = if i % 2 == 0 {
                    ["offer_sent", "said_build_it", "preview_sent"]
                } else {
                    ["preview_sent", "said_build_it", "offer_sent"]
                };
                for stage in order {
                    sqlx::query(
                        "INSERT INTO ss_stage_events (business_id, to_stage, at, actor_kind, evidence_kind) \
                         VALUES ($1, $2, $3, 'system', 'system')",
                    )
                    .bind(id)
                    .bind(stage)
                    .bind(at)
                    .execute(&mut *tx)
                    .await
                    .expect("event");
                }
                tx.commit().await.expect("commit");
            }
        }));
    }
    for task in tasks {
        task.await.expect("writer");
    }
    let kept = rollup_rows(&t).await;
    sqlx::query("SELECT ss_stage_rollup_rebuild()")
        .execute(&t.app.db.owner)
        .await
        .expect("rebuild");
    assert_eq!(rollup_rows(&t).await, kept);
    let board = t.board("?period=all").await;
    assert_eq!(board["totals"]["offersSent"], 40);
    assert_eq!(column(&board, "offer_sent")["moveOnPercent"], 100);
}

/// R166: the app role reads the rollup and cannot write it, yet its stage events still update it
/// (the trigger runs as the table owner).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_app_role_cannot_write_the_rollup_but_its_events_update_it() {
    let t = T::new().await;
    let app = &t.app.db.app;
    let denied = |e: sqlx::Error| {
        e.as_database_error()
            .and_then(|d| d.code().map(|c| c.to_string()))
            .as_deref()
            == Some("42501")
    };
    // Direct writes of every kind are refused with permission denied.
    for sql in [
        "INSERT INTO ss_stage_rollup (grain, bucket, campaign_key, stage, entered, moved_on) \
         VALUES ('t', DATE '1970-01-01', gen_random_uuid(), 'offer_sent', 5, 0)",
        "UPDATE ss_stage_rollup SET entered = entered + 1",
        "DELETE FROM ss_stage_rollup",
        "TRUNCATE ss_stage_rollup",
        "SELECT ss_stage_rollup_rebuild()",
        "SELECT ss_businesses_rebuild_wa_flags()",
    ] {
        let err = sqlx::query(sql)
            .execute(app)
            .await
            .expect_err("the app role must not write the rollup");
        assert!(denied(err), "{sql}");
    }
    // It can read.
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_stage_rollup")
        .fetch_one(app)
        .await
        .expect("ss_app reads the rollup");
    assert_eq!(before, 0);
    // A stage event written as the app role still updates the rollup.
    let id = t.lead("offer_sent").await;
    sqlx::query(
        "INSERT INTO ss_stage_events (business_id, from_stage, to_stage, at, actor_kind, evidence_kind) \
         VALUES ($1, NULL, 'offer_sent', $2, 'system', 'system')",
    )
    .bind(id)
    .bind(t0())
    .execute(app)
    .await
    .expect("ss_app inserts a stage event");
    let totals: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT grain::text, entered, moved_on FROM ss_stage_rollup WHERE stage = 'offer_sent' ORDER BY grain",
    )
    .fetch_all(app)
    .await
    .expect("rows");
    assert_eq!(
        totals,
        vec![("d".into(), 1, 0), ("t".into(), 1, 0), ("w".into(), 1, 0)]
    );
    // The lead flags (migration 1110) follow the same rule: a message written as the app role
    // still sets the flag of its business, while the rebuild is refused (checked above).
    let thread: Uuid =
        sqlx::query_scalar("INSERT INTO ss_threads (business_id) VALUES ($1) RETURNING id")
            .bind(id)
            .fetch_one(app)
            .await
            .expect("ss_app opens a thread");
    sqlx::query(
        "INSERT INTO ss_messages (thread_id, business_id, direction, channel, sender_kind, body) \
         VALUES ($1, $2, 'in', 'whatsapp', 'entrepreneur', 'hello')",
    )
    .bind(thread)
    .bind(id)
    .execute(app)
    .await
    .expect("ss_app inserts a message");
    let flags: (bool, bool) =
        sqlx::query_as("SELECT wa_has_inbound, wa_has_outbound FROM ss_businesses WHERE id = $1")
            .bind(id)
            .fetch_one(app)
            .await
            .expect("flags");
    assert_eq!(flags, (true, false));
    // The four functions are what the reconcile script asserts: definer, owned by the owner of
    // the table they keep, search_path pinned with pg_temp last, nobody but the owner may run
    // them by hand.
    let rows: Vec<(String, bool, bool, Vec<String>, bool)> = sqlx::query_as(
        "SELECT p.proname::text, p.prosecdef, p.proowner = c.relowner, p.proconfig, \
                has_function_privilege('ss_app', p.oid, 'EXECUTE') \
         FROM pg_proc p \
         JOIN pg_class c ON c.oid = CASE WHEN p.proname LIKE 'ss_stage_rollup%' \
                                         THEN 'ss_stage_rollup'::regclass \
                                         ELSE 'ss_businesses'::regclass END \
         WHERE p.proname IN ('ss_stage_rollup_add', 'ss_stage_rollup_rebuild', \
                             'ss_messages_set_wa_flags', 'ss_businesses_rebuild_wa_flags') \
         ORDER BY 1",
    )
    .fetch_all(&t.app.db.owner)
    .await
    .expect("catalog");
    assert_eq!(rows.len(), 4);
    for (name, definer, owned, config, app_may_run) in rows {
        assert!(definer && owned, "{name}");
        assert!(!app_may_run, "{name} must not be executable by ss_app");
        assert!(
            config
                .iter()
                .any(|c| c == "search_path=pg_catalog, public, pg_temp"),
            "{name}: {config:?}"
        );
    }
}

/// A business that is still a prospect (accepted_at IS NULL) is counted by none of the three
/// paths: the trigger, the rebuild and the per-business funnel (the board of one entrepreneur).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_prospect_is_counted_by_no_path() {
    let t = T::new().await;
    let entrepreneur = Uuid::new_v4();
    let accepted = t.lead("said_build_it").await;
    let prospect = t.lead("said_build_it").await;
    for id in [accepted, prospect] {
        sqlx::query("UPDATE ss_businesses SET entrepreneur_id = $1 WHERE id = $2")
            .bind(entrepreneur)
            .bind(id)
            .execute(&t.app.db.owner)
            .await
            .expect("assign");
    }
    // The second one is a prospect when its events are written.
    sqlx::query("UPDATE ss_businesses SET accepted_at = NULL WHERE id = $1")
        .bind(prospect)
        .execute(&t.app.db.owner)
        .await
        .expect("make a prospect");
    for id in [accepted, prospect] {
        event(&t, id, None, "offer_sent", Duration::days(3)).await;
        event(&t, id, None, "said_build_it", Duration::days(2)).await;
    }

    // 1. the rollup the trigger kept: only the accepted business is in it.
    let board = t.board("?period=all").await;
    assert_eq!(board["totals"]["offersSent"], 1);
    assert_eq!(board["totals"]["saidBuildIt"], 1);
    assert_eq!(column(&board, "offer_sent")["moveOnPercent"], 100);
    // 2. the per-business path (the entrepreneur filter) agrees.
    let board = t
        .board(&format!("?period=all&entrepreneur={entrepreneur}"))
        .await;
    assert_eq!(board["totals"]["offersSent"], 1);
    assert_eq!(board["totals"]["saidBuildIt"], 1);
    // 3. a rebuild gives the rollup the trigger kept, the prospect still left out.
    let kept = rollup_rows(&t).await;
    assert!(!kept.is_empty());
    sqlx::query("SELECT ss_stage_rollup_rebuild()")
        .execute(&t.app.db.owner)
        .await
        .expect("rebuild");
    assert_eq!(rollup_rows(&t).await, kept);
    let total_entered: i64 = sqlx::query_scalar(
        "SELECT sum(entered)::bigint FROM ss_stage_rollup WHERE grain = 't' AND stage = 'offer_sent'",
    )
    .fetch_one(&t.app.db.owner)
    .await
    .expect("sum");
    assert_eq!(total_entered, 1);
}

/// `monthlyValueCents` is the plan price times the cards in the pipeline (Said Build it, Preview
/// sent, Opened not paying), and the price is the setting's (`plans.plan1.price_cents`, 50,000
/// by default).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn monthly_value_is_the_plan_price_times_the_cards_in_the_pipeline() {
    let t = T::new().await;
    for stage in [
        "offer_sent",
        "said_build_it",
        "said_build_it",
        "preview_sent",
        "opened_not_paying",
    ] {
        t.lead(stage).await;
    }
    let board = t.board("").await;
    assert_eq!(board["inPipeline"], 4);
    assert_eq!(board["monthlyValueCents"], 4 * 50_000);
    sqlx::query(
        "INSERT INTO ss_settings (key, version, value) VALUES ('plans.plan1.price_cents', 1, $1)",
    )
    .bind(json!(60_000))
    .execute(&t.app.db.owner)
    .await
    .expect("price setting");
    let board = t.board("").await;
    assert_eq!(board["monthlyValueCents"], 4 * 60_000);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn board_explain_at_500k() {
    use buzz_db::ss_stage_events::{self, BoardFilter};
    use buzz_db::ss_stage_rollup::{johannesburg_date, RollupWindow};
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
    let today = johannesburg_date(Utc::now());
    let cases: Vec<(&str, BoardFilter, RollupWindow)> = vec![
        (
            "7d",
            BoardFilter::default(),
            RollupWindow::ending(today, Some(7)),
        ),
        (
            "30d",
            BoardFilter::default(),
            RollupWindow::ending(today, Some(30)),
        ),
        (
            "90d",
            BoardFilter::default(),
            RollupWindow::ending(today, Some(90)),
        ),
        (
            "all time",
            BoardFilter::default(),
            RollupWindow::ending(today, None),
        ),
        (
            "30d by campaign",
            by_campaign,
            RollupWindow::ending(today, Some(30)),
        ),
        (
            "all by campaign",
            by_campaign,
            RollupWindow::ending(today, None),
        ),
    ];
    for (label, filter, window) in cases {
        // Once to warm the cache, then the one that is reported.
        let _ = ss_stage_events::explain_board(
            &mut conn,
            filter,
            Utc::now() - Duration::hours(72),
            &window,
        )
        .await
        .expect("warm-up");
        let plans = ss_stage_events::explain_board(
            &mut conn,
            filter,
            Utc::now() - Duration::hours(72),
            &window,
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
    for query in [
        "",
        "?period=7d",
        "?period=90d",
        "?period=all",
        &format!("?campaign={campaign}"),
    ] {
        let _ = t.client.get(&format!("/api/ss/pipeline{query}")).await;
        let mut times = Vec::new();
        for _ in 0..5 {
            let started = std::time::Instant::now();
            let r = t.client.get(&format!("/api/ss/pipeline{query}")).await;
            assert_eq!(r.status(), 200, "{}", r.text());
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        let body = t
            .client
            .get(&format!("/api/ss/pipeline{query}"))
            .await
            .text();
        eprintln!(
            "route /api/ss/pipeline{query}: {} bytes, {} campaign rows",
            body.len(),
            serde_json::from_str::<Value>(&body).unwrap()["byCampaign"]
                .as_array()
                .map_or(0, Vec::len)
        );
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
    // The trigger on a bulk insert: 5,000 first entries (one stage event for each of 5,000
    // different businesses) in one statement, then 5,000 more as the second entry of the same
    // stage (which the trigger must skip), then the whole table rebuilt.
    let started = std::time::Instant::now();
    let rows = sqlx::query(
        "INSERT INTO ss_stage_events (business_id, from_stage, to_stage, at, actor_kind, evidence_kind) \
         SELECT id, NULL, 'preview_sent', now(), 'system', 'system' FROM ss_businesses \
         WHERE accepted_at IS NOT NULL ORDER BY id LIMIT 5000",
    )
    .execute(&t.app.db.owner)
    .await
    .expect("bulk insert")
    .rows_affected();
    let bulk = started.elapsed().as_secs_f64() * 1000.0;
    eprintln!("bulk insert of {rows} stage events with the trigger: {bulk:.0} ms");
    summary.push((
        "bulk insert 5,000 events, trigger on (first entries)".to_owned(),
        bulk,
    ));
    let started = std::time::Instant::now();
    sqlx::query(
        "INSERT INTO ss_stage_events (business_id, from_stage, to_stage, at, actor_kind, evidence_kind) \
         SELECT id, NULL, 'preview_sent', now(), 'system', 'system' FROM ss_businesses \
         WHERE accepted_at IS NOT NULL ORDER BY id LIMIT 5000",
    )
    .execute(&t.app.db.owner)
    .await
    .expect("bulk insert again");
    let again = started.elapsed().as_secs_f64() * 1000.0;
    eprintln!("bulk insert of 5,000 repeat entries with the trigger: {again:.0} ms");
    summary.push((
        "bulk insert 5,000 events, trigger on (repeat entries)".to_owned(),
        again,
    ));
    let started = std::time::Instant::now();
    sqlx::query("SELECT ss_stage_rollup_rebuild()")
        .execute(&t.app.db.owner)
        .await
        .expect("rebuild");
    let rebuild = started.elapsed().as_secs_f64() * 1000.0;
    summary.push(("rebuild the whole rollup".to_owned(), rebuild));
    eprintln!("\nSUMMARY (ms)");
    for (name, ms) in &summary {
        eprintln!("{ms:9.2}  {name}");
    }
}
