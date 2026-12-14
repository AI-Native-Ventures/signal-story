//! Postgres-backed proofs for the Sending numbers and Messages settings (P2-T30).
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only`. Run locally with `BUZZ_TEST_DATABASE_URL` set and
//! `--run-ignored all`.

use std::sync::Arc;

use buzz_core::ss::clock::{Clock, OffsetClock, SystemClock, TestClockAllowed};
use buzz_core::ss::replies::{classify, Reply, Rules};
use buzz_core::ss::roles::Role;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use super::activity::Actor;
use super::settings;
use super::settings_messaging::{self, current_rules};
use super::test_support::{TestApp, TestClient};

// ---- helpers -------------------------------------------------------------------------------

pub(super) struct Harness {
    pub(super) app: TestApp,
    pub(super) admin: TestClient,
}

impl Harness {
    pub(super) async fn new() -> Self {
        Self::with_clock(Arc::new(SystemClock)).await
    }

    pub(super) async fn with_clock(clock: Arc<dyn Clock>) -> Self {
        let app = TestApp::new().await;
        let admin = app.as_admin_with(
            &app.owner_admin,
            settings_messaging::router(app.db.app.clone(), clock),
        );
        Self { app, admin }
    }

    pub(super) fn pool(&self) -> &PgPool {
        &self.app.db.app
    }

    pub(super) async fn setting(&self, key: &str) -> Value {
        settings::get(self.pool(), key)
            .await
            .expect("read a setting")
    }

    async fn versions(&self, key: &str) -> i32 {
        settings::get_versioned(self.pool(), key)
            .await
            .expect("read a setting")
            .0
    }

    pub(super) async fn sending(&self) -> Value {
        let r = self.admin.get("/api/ss/sending").await;
        assert_eq!(r.status(), 200, "{}", r.text());
        r.json()
    }
}

/// A Colony WhatsApp connection (one sending number).
pub(super) async fn connection(
    pool: &PgPool,
    n: u32,
    brand: &str,
    quality: &str,
    cap: i32,
) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO whatsapp_connections \
             (community_id, id, phone_number_id, waba_id, verified_name, quality_rating, \
              daily_new_chat_cap, kek_id, sealed_token, token_nonce, sealed_app_secret, \
              app_secret_nonce, verify_token_hash, created_by, created_at) \
         VALUES ($1, $2, $3, 'waba-1', $4, $5, $6, 'kek', '\\x00', decode(repeat('00', 12), 'hex'), \
                 '\\x00', decode(repeat('00', 12), 'hex'), decode(repeat('00', 32), 'hex'), \
                 decode(repeat('00', 32), 'hex'), now() + $7 * interval '1 second')",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(id)
    .bind(format!("pn-{n}"))
    .bind(brand)
    .bind(quality)
    .bind(cap)
    .bind(f64::from(n))
    .execute(pool)
    .await
    .expect("insert a connection");
    id
}

/// A message the sender sent on `connection`, `days_ago` days ago.
pub(super) async fn sent_message(pool: &PgPool, connection: Uuid, new_chat: bool, days_ago: i32) {
    sqlx::query(
        "INSERT INTO whatsapp_contacts (community_id, wa_id) VALUES ($1, '27820000001') \
         ON CONFLICT DO NOTHING",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .execute(pool)
    .await
    .expect("insert the contact");
    sqlx::query(
        "INSERT INTO whatsapp_messages \
             (community_id, id, wa_id, direction, kind, state, new_chat, sent_at, connection_id) \
         VALUES ($1, gen_random_uuid(), '27820000001', 'out', 'text', 'sent', $2, \
                 now() - $3 * interval '1 day', $4)",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(new_chat)
    .bind(days_ago)
    .bind(connection)
    .execute(pool)
    .await
    .expect("insert a sent message");
}

pub(super) async fn template(
    pool: &PgPool,
    name: &str,
    language: &str,
    category: &str,
    status: &str,
) {
    sqlx::query(
        "INSERT INTO whatsapp_templates (community_id, name, language, category, status, waba_id) \
         VALUES ($1, $2, $3, $4, $5, 'waba-1')",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(name)
    .bind(language)
    .bind(category)
    .bind(status)
    .execute(pool)
    .await
    .expect("insert a template");
}

// ---- the window ------------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn window_can_only_narrow() {
    let t = Harness::new().await;
    let view = t.sending().await;
    assert_eq!(view["windowStart"], "08:00");
    assert_eq!(view["windowEnd"], "18:00");

    for (what, body) in [
        ("start at 07:00", json!({"windowStart": "07:00"})),
        ("end at 19:00", json!({"windowEnd": "19:00"})),
        ("start at midnight", json!({"windowStart": "00:00"})),
        ("end at 18:01", json!({"windowEnd": "18:01"})),
    ] {
        let r = t.admin.put("/api/ss/sending", body).await;
        assert_eq!(r.status(), 422, "{what}: {}", r.text());
        assert_eq!(r.json()["error"], "out_of_range", "{what}");
    }
    assert_eq!(
        t.versions("outreach.send_start").await,
        1,
        "a refusal stores nothing"
    );
    assert_eq!(t.versions("outreach.send_end").await, 1);

    let r = t
        .admin
        .put(
            "/api/ss/sending",
            json!({"windowStart": "09:00", "windowEnd": "17:00"}),
        )
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(r.json()["windowStart"], "09:00");
    assert_eq!(r.json()["windowEnd"], "17:00");
    assert_eq!(t.setting("outreach.send_start").await, json!("09:00"));
    assert_eq!(t.setting("outreach.send_end").await, json!("17:00"));

    // The order is checked against what is saved when only one end is sent.
    let r = t
        .admin
        .put("/api/ss/sending", json!({"windowStart": "17:30"}))
        .await;
    assert_eq!(r.status(), 422);
    assert_eq!(r.json()["error"], "window_order");
    let r = t
        .admin
        .put("/api/ss/sending", json!({"windowEnd": "09:00"}))
        .await;
    assert_eq!(r.status(), 422);
    assert_eq!(r.json()["error"], "window_order");
    // Not a time.
    for bad in ["9am", "25:00", "", "09:60", "9:00"] {
        let r = t
            .admin
            .put("/api/ss/sending", json!({"windowStart": bad}))
            .await;
        assert_eq!(r.status(), 422, "{bad:?}");
        assert_eq!(r.json()["error"], "bad_value", "{bad:?}");
    }
    // The widest window is allowed (it is Colony's own).
    let r = t
        .admin
        .put(
            "/api/ss/sending",
            json!({"windowStart": "08:00", "windowEnd": "18:00"}),
        )
        .await;
    assert_eq!(r.status(), 200);
    // Unknown fields and empty bodies are refused, not ignored.
    assert_eq!(
        t.admin
            .put("/api/ss/sending", json!({"window": "x"}))
            .await
            .status(),
        400
    );
}

// ---- the gap ---------------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn gap_rules() {
    let t = Harness::new().await;
    let view = t.sending().await;
    assert_eq!(view["gapMinutes"], json!({"min": 3, "max": 6}));

    let r = t
        .admin
        .put(
            "/api/ss/sending",
            json!({"gapMinutes": {"min": 4, "max": 7}}),
        )
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(r.json()["gapMinutes"], json!({"min": 4, "max": 7}));
    assert_eq!(t.setting("outreach.gap_min_seconds").await, json!(240));
    assert_eq!(t.setting("outreach.gap_max_seconds").await, json!(420));

    // 3 and 6 minutes are saved as 180 and 360 seconds.
    let r = t
        .admin
        .put(
            "/api/ss/sending",
            json!({"gapMinutes": {"min": 3, "max": 6}}),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(t.setting("outreach.gap_min_seconds").await, json!(180));
    assert_eq!(t.setting("outreach.gap_max_seconds").await, json!(360));

    // Fractions of a minute are whole seconds.
    let r = t
        .admin
        .put(
            "/api/ss/sending",
            json!({"gapMinutes": {"min": 0.5, "max": 1.5}}),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(t.setting("outreach.gap_min_seconds").await, json!(30));
    assert_eq!(t.setting("outreach.gap_max_seconds").await, json!(90));
    assert_eq!(r.json()["gapMinutes"], json!({"min": 0.5, "max": 1.5}));

    let versions = t.versions("outreach.gap_min_seconds").await;
    for (what, min, max, code) in [
        ("min above max", 7.0, 3.0, "gap_order"),
        ("under 20 seconds", 0.25, 5.0, "out_of_range"),
        ("max under 20 seconds", 0.25, 0.3, "out_of_range"),
        ("over an hour", 3.0, 61.0, "out_of_range"),
        ("not whole seconds", 0.3333333, 5.0, "bad_gap"),
    ] {
        let r = t
            .admin
            .put(
                "/api/ss/sending",
                json!({"gapMinutes": {"min": min, "max": max}}),
            )
            .await;
        assert_eq!(r.status(), 422, "{what}: {}", r.text());
        assert_eq!(r.json()["error"], code, "{what}");
    }
    assert_eq!(
        t.versions("outreach.gap_min_seconds").await,
        versions,
        "a refusal stores nothing"
    );
    // Missing half of the gap is a malformed request.
    assert_eq!(
        t.admin
            .put("/api/ss/sending", json!({"gapMinutes": {"min": 3}}))
            .await
            .status(),
        400
    );

    // All or nothing: a good window with a bad gap saves neither.
    let r = t
        .admin
        .put(
            "/api/ss/sending",
            json!({"windowStart": "10:00", "gapMinutes": {"min": 9, "max": 2}}),
        )
        .await;
    assert_eq!(r.status(), 422);
    assert_eq!(t.setting("outreach.send_start").await, json!("08:00"));
    // The registry itself refuses a gap under 20 seconds, whoever writes it.
    let refused = settings::set_in_tx(
        t.pool(),
        "outreach.gap_min_seconds",
        json!(19),
        Actor::admin(t.app.owner_admin.id),
    )
    .await;
    assert!(refused.is_err());
}

// ---- list approval ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn list_approval_cannot_be_turned_off() {
    let t = Harness::new().await;
    assert_eq!(t.sending().await["requireListApproval"], true);
    let r = t
        .admin
        .put("/api/ss/sending", json!({"requireListApproval": false}))
        .await;
    assert_eq!(r.status(), 409, "{}", r.text());
    assert_eq!(r.json()["error"], "list_approval_required");
    assert_eq!(
        t.setting("outreach.require_list_approval").await,
        json!(true)
    );
    assert_eq!(t.versions("outreach.require_list_approval").await, 1);

    // Saying "true" is fine and is not a change.
    let before = t.app.db.activity_count().await;
    let r = t
        .admin
        .put("/api/ss/sending", json!({"requireListApproval": true}))
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(
        t.app.db.activity_count().await,
        before,
        "no change, no line"
    );

    // No writer can turn it off: the rule is in the registry, not only in the route.
    let refused = settings::set_in_tx(
        t.pool(),
        "outreach.require_list_approval",
        json!(false),
        Actor::System,
    )
    .await;
    assert!(refused.is_err());
    // And the single-key route is closed to every Phase 2 key outside the notice limits.
    let r = t
        .app
        .as_admin(&t.app.owner_admin)
        .put(
            "/api/ss/settings/outreach.require_list_approval",
            json!({"value": false}),
        )
        .await;
    assert_eq!(r.status(), 403);
    assert_eq!(
        t.setting("outreach.require_list_approval").await,
        json!(true)
    );
}

// ---- stop words ------------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn stop_words() {
    let t = Harness::new().await;
    let view = t.admin.get("/api/ss/messages/settings").await.json();
    assert_eq!(
        view["stopWords"],
        json!(["Stop", "Unsubscribe", "Remove me", "Yeka", "Emisa"])
    );
    let rules = current_rules(t.pool()).await.unwrap();
    assert!(
        matches!(classify("Hamba", &rules), Reply::Other),
        "not a stop word yet"
    );

    // "no" is refused (it would stop ordinary replies); nothing is saved.
    let r = t
        .admin
        .put(
            "/api/ss/messages/settings/stop-words",
            json!({"stopWords": ["no"]}),
        )
        .await;
    assert_eq!(r.status(), 422, "{}", r.text());
    assert_eq!(r.json()["error"], "bad_stop_word");
    assert_eq!(r.json()["word"], "no");
    for bad in [
        "x".repeat(41),
        "go 2".to_owned(),
        "  ".to_owned(),
        "st0p".to_owned(),
    ] {
        let r = t
            .admin
            .put(
                "/api/ss/messages/settings/stop-words",
                json!({"stopWords": [bad]}),
            )
            .await;
        assert_eq!(r.status(), 422, "{bad:?}");
    }
    assert_eq!(t.versions("messaging.stop_words").await, 1);

    // "Hamba" is saved (and a repeat in another case is kept once).
    let r = t
        .admin
        .put(
            "/api/ss/messages/settings/stop-words",
            json!({"stopWords": ["Hamba", "Stop", "hamba"]}),
        )
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(r.json()["stopWords"], json!(["Hamba", "Stop"]));
    assert_eq!(
        t.setting("messaging.stop_words").await,
        json!("Hamba\nStop")
    );
    let rules = current_rules(t.pool()).await.unwrap();
    assert!(
        matches!(classify("Hamba", &rules), Reply::Stop { ref rule, .. } if rule == "custom_hamba"),
        "the new word stops"
    );

    // Removing "Stop" from the list leaves Colony's own rule active: it is added to, never
    // replaced.
    let r = t
        .admin
        .put(
            "/api/ss/messages/settings/stop-words",
            json!({"stopWords": ["Hamba"]}),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.json()["stopWords"], json!(["Hamba"]));
    let rules = current_rules(t.pool()).await.unwrap();
    assert!(
        matches!(classify("Stop", &rules), Reply::Stop { .. }),
        "Colony's rule still stops"
    );
    assert!(matches!(
        classify("Unsubscribe", &rules),
        Reply::Stop { .. }
    ));
    assert!(matches!(classify("Hamba", &rules), Reply::Stop { .. }));
    // The same through the pure rules, with the saved list empty.
    let empty = Rules::from_settings(&[] as &[&str], &[] as &[&str]);
    assert!(matches!(classify("Stop", &empty), Reply::Stop { .. }));

    // Saving the same list again is not a change; an empty list is allowed.
    let version = t.versions("messaging.stop_words").await;
    let r = t
        .admin
        .put(
            "/api/ss/messages/settings/stop-words",
            json!({"stopWords": ["Hamba"]}),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(t.versions("messaging.stop_words").await, version);
    let r = t
        .admin
        .put(
            "/api/ss/messages/settings/stop-words",
            json!({"stopWords": []}),
        )
        .await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.json()["stopWords"], json!([]));
    // Wrong shapes.
    for body in [
        json!({}),
        json!({"stopWords": "Stop"}),
        json!({"stopWords": [1]}),
    ] {
        assert_eq!(
            t.admin
                .put("/api/ss/messages/settings/stop-words", body)
                .await
                .status(),
            400
        );
    }
    // Too many: 51 distinct, valid words.
    let many: Vec<String> = (0..51u8)
        .map(|i| {
            format!(
                "word {}{}",
                char::from(b'a' + i / 26),
                char::from(b'a' + i % 26)
            )
        })
        .collect();
    let r = t
        .admin
        .put(
            "/api/ss/messages/settings/stop-words",
            json!({"stopWords": many}),
        )
        .await;
    assert_eq!(r.status(), 422, "{}", r.text());
    assert_eq!(r.json()["error"], "too_many_stop_words");
}

// ---- the log ---------------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn change_is_logged_with_diff() {
    let t = Harness::new().await;
    let r = t
        .admin
        .put("/api/ss/sending", json!({"windowStart": "09:00"}))
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, "setting.changed");
    assert_eq!(
        line.details,
        json!({"key": "outreach.send_start", "from": "08:00", "to": "09:00"})
    );
    assert_eq!(line.actor_kind, "person");
    assert_eq!(
        line.actor_id.as_deref(),
        Some(t.app.owner_admin.id.to_string().as_str())
    );
    assert_eq!(line.target_kind, "setting");
    assert_eq!(line.target_id, "outreach.send_start");

    // One line per key that changed; a key sent with its current value writes none.
    let before = t.app.db.activity_count().await;
    let r = t
        .admin
        .put(
            "/api/ss/sending",
            json!({"windowStart": "09:00", "windowEnd": "16:00", "gapMinutes": {"min": 3, "max": 8}}),
        )
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(
        t.app.db.activity_count().await,
        before + 2,
        "the end and the longest gap changed, nothing else"
    );
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, "setting.changed");
    assert_eq!(
        line.details,
        json!({"key": "outreach.gap_max_seconds", "from": 360, "to": 480})
    );

    // A refusal writes no line.
    let before = t.app.db.activity_count().await;
    let r = t
        .admin
        .put("/api/ss/sending", json!({"windowEnd": "23:00"}))
        .await;
    assert_eq!(r.status(), 422);
    assert_eq!(t.app.db.activity_count().await, before);

    // Stop words are logged with the old and the new text.
    t.admin
        .put(
            "/api/ss/messages/settings/stop-words",
            json!({"stopWords": ["Hamba"]}),
        )
        .await;
    let line = t.app.db.last_activity().await;
    assert_eq!(line.details["key"], "messaging.stop_words");
    assert_eq!(
        line.details["from"],
        "Stop\nUnsubscribe\nRemove me\nYeka\nEmisa"
    );
    assert_eq!(line.details["to"], "Hamba");
}

// ---- permission ------------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn run_the_day_forbidden() {
    let t = Harness::new().await;
    let connection = connection(&t.app.db.owner, 1, "Signal Story", "GREEN", 30).await;
    for role in [Role::RunTheDay, Role::SeeMoney] {
        let admin = t.app.admin(role).await;
        let client = t.app.as_admin_with(
            &admin,
            settings_messaging::router(t.app.db.app.clone(), Arc::new(SystemClock)),
        );
        for (what, response) in [
            ("GET sending", client.get("/api/ss/sending").await),
            (
                "GET messages",
                client.get("/api/ss/messages/settings").await,
            ),
            (
                "PUT sending",
                client
                    .put("/api/ss/sending", json!({"windowStart": "09:00"}))
                    .await,
            ),
            (
                "PUT number",
                client
                    .put(
                        &format!("/api/ss/sending/numbers/{connection}"),
                        json!({"cap": 5, "on": false}),
                    )
                    .await,
            ),
            (
                "PUT stop words",
                client
                    .put(
                        "/api/ss/messages/settings/stop-words",
                        json!({"stopWords": ["Hamba"]}),
                    )
                    .await,
            ),
        ] {
            assert_eq!(response.status(), 403, "{role:?} {what}");
            assert_eq!(response.json()["error"], "not_allowed", "{role:?} {what}");
        }
    }
    // Nothing moved.
    assert_eq!(t.setting("outreach.send_start").await, json!("08:00"));
    let (cap, paused): (i32, bool) = sqlx::query_as(
        "SELECT daily_new_chat_cap, owner_paused FROM whatsapp_connections WHERE id = $1",
    )
    .bind(connection)
    .fetch_one(&t.app.db.owner)
    .await
    .unwrap();
    assert_eq!((cap, paused), (30, false));
    // No sign-in at all: 401.
    let stranger = t.app.anonymous_with(settings_messaging::router(
        t.app.db.app.clone(),
        Arc::new(SystemClock),
    ));
    assert_eq!(stranger.get("/api/ss/sending").await.status(), 401);
    assert_eq!(
        stranger
            .put("/api/ss/sending", json!({"windowStart": "09:00"}))
            .await
            .status(),
        401
    );
}

// ---- the numbers -----------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn numbers_list_change_and_count_today() {
    let allowed = TestClockAllowed::check(Some("dev"), Some("1"))
        .unwrap()
        .unwrap();
    let t = Harness::new().await;
    let one = connection(&t.app.db.owner, 1, "Signal Story", "GREEN", 30).await;
    let two = connection(&t.app.db.owner, 2, "Horizon Labs", "YELLOW", 12).await;
    // Two new chats today, one yesterday, one reply today (not a new chat) on number 1.
    sent_message(&t.app.db.owner, one, true, 0).await;
    sent_message(&t.app.db.owner, one, true, 0).await;
    sent_message(&t.app.db.owner, one, true, 1).await;
    sent_message(&t.app.db.owner, one, false, 0).await;

    let view = t.sending().await;
    let numbers = view["numbers"].as_array().unwrap();
    assert_eq!(numbers.len(), 2);
    assert_eq!(numbers[0]["id"], one.to_string());
    assert_eq!(numbers[0]["name"], "Number 1");
    assert_eq!(numbers[0]["brand"], "Signal Story");
    assert_eq!(numbers[0]["quality"], "high");
    assert_eq!(numbers[0]["newChatsPerDay"], 30);
    assert_eq!(numbers[0]["sentToday"], 2);
    assert_eq!(numbers[0]["on"], true);
    assert_eq!(numbers[1]["name"], "Number 2");
    assert_eq!(numbers[1]["quality"], "medium");
    assert_eq!(numbers[1]["sentToday"], 0);
    // Never a phone number or a secret.
    let text = view.to_string();
    assert!(!text.contains("pn-1") && !text.contains("waba-1"), "{text}");

    // Change the cap and switch it off.
    let url = format!("/api/ss/sending/numbers/{one}");
    let r = t.admin.put(&url, json!({"cap": 40, "on": false})).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(r.json()["newChatsPerDay"], 40);
    assert_eq!(r.json()["on"], false);
    let (cap, paused, by, at): (
        i32,
        bool,
        Option<Vec<u8>>,
        Option<chrono::DateTime<chrono::Utc>>,
    ) = sqlx::query_as(
        "SELECT daily_new_chat_cap, owner_paused, owner_paused_by, owner_paused_at \
             FROM whatsapp_connections WHERE id = $1",
    )
    .bind(one)
    .fetch_one(&t.app.db.owner)
    .await
    .unwrap();
    assert_eq!((cap, paused), (40, true));
    assert_eq!(by.map(|b| b.len()), Some(32));
    assert!(at.is_some());
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, "setting.changed");
    assert_eq!(line.details["key"], format!("sending_number.{one}"));
    assert_eq!(line.details["from"], json!({"cap": 30, "on": true}));
    assert_eq!(line.details["to"], json!({"cap": 40, "on": false}));

    // Switch it back on: the pause is cleared whole (Colony's own check needs all three columns).
    let r = t.admin.put(&url, json!({"on": true})).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let (paused, by): (bool, Option<Vec<u8>>) = sqlx::query_as(
        "SELECT owner_paused, owner_paused_by FROM whatsapp_connections WHERE id = $1",
    )
    .bind(one)
    .fetch_one(&t.app.db.owner)
    .await
    .unwrap();
    assert!(!paused && by.is_none());
    // Saying what is already true writes no line.
    let before = t.app.db.activity_count().await;
    assert_eq!(
        t.admin
            .put(&url, json!({"on": true, "cap": 40}))
            .await
            .status(),
        200
    );
    assert_eq!(t.app.db.activity_count().await, before);

    // Refusals.
    assert_eq!(t.admin.put(&url, json!({"cap": 1001})).await.status(), 422);
    assert_eq!(t.admin.put(&url, json!({"cap": -1})).await.status(), 422);
    assert_eq!(t.admin.put(&url, json!({})).await.status(), 400);
    assert_eq!(
        t.admin.put(&url, json!({"cap": 1, "x": 1})).await.status(),
        400
    );
    assert_eq!(
        t.admin
            .put(
                &format!("/api/ss/sending/numbers/{}", Uuid::new_v4()),
                json!({"cap": 5})
            )
            .await
            .status(),
        404
    );
    assert_eq!(
        t.admin
            .put("/api/ss/sending/numbers/nope", json!({"cap": 5}))
            .await
            .status(),
        404
    );
    let _ = two;

    // "Sent today" follows the clock: two days on, nothing was sent "today".
    let later = Harness::with_clock(Arc::new(OffsetClock::new(allowed, 2 * 24 * 3600))).await;
    let one_later = connection(&later.app.db.owner, 1, "Signal Story", "GREEN", 30).await;
    sent_message(&later.app.db.owner, one_later, true, 0).await;
    let view = later.sending().await;
    assert_eq!(view["numbers"][0]["sentToday"], 0, "{view}");
}

// ---- the messages screen ----------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn messages_settings_read_what_colony_synced() {
    let t = Harness::new().await;
    // Colony lists the templates of the accounts that are connected.
    connection(&t.app.db.owner, 1, "Signal Story", "GREEN", 30).await;
    template(
        &t.app.db.owner,
        "first_offer",
        "en",
        "MARKETING",
        "APPROVED",
    )
    .await;
    template(&t.app.db.owner, "receipt", "en", "UTILITY", "PENDING").await;
    template(
        &t.app.db.owner,
        "sign_in_code",
        "en",
        "AUTHENTICATION",
        "APPROVED",
    )
    .await;
    template(
        &t.app.db.owner,
        "first_offer",
        "fr",
        "MARKETING",
        "REJECTED",
    )
    .await;
    let r = t.admin.get("/api/ss/messages/settings").await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let v = r.json();
    assert_eq!(
        v["templates"],
        json!([
            {"name": "first_offer", "language": "en", "kind": "marketing", "meta": "approved"},
            {"name": "first_offer", "language": "fr", "kind": "marketing", "meta": "rejected"},
            {"name": "receipt", "language": "en", "kind": "utility", "meta": "inReview"},
            {"name": "sign_in_code", "language": "en", "kind": "signInCode", "meta": "approved"},
        ])
    );
    assert_eq!(
        v["languages"],
        json!([
            {"language": "en", "approved": 2, "total": 3},
            {"language": "fr", "approved": 0, "total": 1},
        ])
    );
    // The notice limits are the stored values.
    assert_eq!(v["maxNoticesPerDay"], 2);
    assert_eq!(v["quietStart"], "18:00");
    assert_eq!(v["quietEnd"], "08:00");
    assert_eq!(v["yesPhrases"], json!(["build it"]));

    // Notice limits are saved key by key through the settings route (they are stored values).
    let client = t.app.as_admin(&t.app.owner_admin);
    let r = client
        .put("/api/ss/settings/notices.max_per_day", json!({"value": 3}))
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let r = client
        .put(
            "/api/ss/settings/notices.quiet_from",
            json!({"value": "25:00"}),
        )
        .await;
    assert_eq!(r.status(), 422, "a time of day must be a time of day");
    let r = client
        .put(
            "/api/ss/settings/notices.quiet_from",
            json!({"value": "19:30"}),
        )
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let v = t.admin.get("/api/ss/messages/settings").await.json();
    assert_eq!(v["maxNoticesPerDay"], 3);
    assert_eq!(v["quietStart"], "19:30");

    // Keys a dedicated route writes (it has rules the single-key route does not know) are not
    // writable key by key. Every other Phase 2 key is: see the one-writer test.
    for key in [
        "outreach.send_start",
        "outreach.gap_min_seconds",
        "messaging.stop_words",
    ] {
        let r = client
            .put(&format!("/api/ss/settings/{key}"), json!({"value": 1}))
            .await;
        assert_eq!(r.status(), 403, "{key}");
    }
}
