//! Postgres-backed proofs for the parts of P2-T30 that must agree with Colony (ruling R161), the
//! one-writer rule for settings keys (ruling R162) and the saves that meet each other.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only`. Run locally with `BUZZ_TEST_DATABASE_URL` set and
//! `--run-ignored all`.

use buzz_core::ss::roles::Role;
use buzz_core::ss::settings_p2;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use super::settings_messaging::{self, serves};
use super::settings_messaging_postgres_tests::{connection, template, Harness};
use crate::whatsapp::policy::{decide_owner_send_now, sast_day_start, NewChatDecision};

/// A new-chat message on `connection` sent today, in the given Colony state.
async fn new_chat(pool: &PgPool, connection: Uuid, state: &str) {
    sqlx::query(
        "INSERT INTO whatsapp_contacts (community_id, wa_id) VALUES ($1, '27820000002') \
         ON CONFLICT DO NOTHING",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .execute(pool)
    .await
    .expect("insert the contact");
    sqlx::query(
        "INSERT INTO whatsapp_messages \
             (community_id, id, wa_id, direction, kind, state, new_chat, sent_at, connection_id) \
         VALUES ($1, gen_random_uuid(), '27820000002', 'out', 'template', $2, true, now(), $3)",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(state)
    .bind(connection)
    .execute(pool)
    .await
    .expect("insert a new chat");
}

async fn colony_count(pool: &PgPool, connection: Uuid) -> i64 {
    let db = buzz_db::Db::from_pool(pool.clone());
    db.whatsapp_count_new_chats_by_number_since(
        buzz_core::tenant::CommunityId::from_uuid(buzz_core::tenant::SS_COMMUNITY_ID),
        sast_day_start(chrono::Utc::now()),
    )
    .await
    .expect("Colony's count")
    .get(&connection)
    .copied()
    .unwrap_or(0)
}

fn sender_allows_one_more(sent_today: i64, cap: i32) -> bool {
    matches!(
        decide_owner_send_now(chrono::Utc::now(), sent_today, cap),
        NewChatDecision::SendNow
    )
}

// ---- "sent today" is what the sender's cap counts ----------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn sent_today_is_what_the_senders_cap_counts() {
    let t = Harness::new().await;
    let owner = &t.app.db.owner;
    // Cap 3: two sent, one failed (Meta refused it, so it never counted to the cap).
    let one = connection(owner, 1, "Signal Story", "GREEN", 3).await;
    new_chat(owner, one, "sent").await;
    new_chat(owner, one, "sent").await;
    new_chat(owner, one, "failed").await;
    // Colony's own count is 2, the screen shows 2, and the sender would still send one more.
    assert_eq!(colony_count(owner, one).await, 2);
    let view = t.sending().await;
    assert_eq!(view["numbers"][0]["sentToday"], 2, "{view}");
    assert!(sender_allows_one_more(2, 3));
    // A third real attempt: the screen shows 3 of 3 and the sender stops, together.
    new_chat(owner, one, "delivered").await;
    assert_eq!(colony_count(owner, one).await, 3);
    let view = t.sending().await;
    assert_eq!(view["numbers"][0]["sentToday"], 3, "{view}");
    assert_eq!(view["numbers"][0]["newChatsPerDay"], 3);
    assert!(!sender_allows_one_more(3, 3));
    // Replies are not new chats and a number with no attempts shows 0.
    let two = connection(owner, 2, "Horizon Labs", "GREEN", 30).await;
    let view = t.sending().await;
    assert_eq!(view["numbers"][1]["id"], two.to_string());
    assert_eq!(view["numbers"][1]["sentToday"], 0);
}

// ---- "blocked" is every hold Colony's is_paused knows ------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn blocked_is_every_hold_colony_knows() {
    let t = Harness::new().await;
    let owner = &t.app.db.owner;
    // One number per hold, in the order of the screen, and a control that holds nothing.
    let holds = [
        "quality_paused",
        "meta_paused",
        "token_paused",
        "health_payment",
        "health_meta",
    ];
    let mut ids = Vec::new();
    for (i, hold) in holds.iter().enumerate() {
        let id = connection(owner, i as u32 + 1, "Brand", "GREEN", 30).await;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE whatsapp_connections SET {hold} = true WHERE id = $1"
        )))
        .bind(id)
        .execute(owner)
        .await
        .unwrap_or_else(|e| panic!("{hold}: {e}"));
        ids.push(id);
    }
    let control = connection(owner, 6, "Brand", "GREEN", 30).await;
    // The admin's own switch alone is not "blocked": it is "off".
    let switched_off = connection(owner, 7, "Brand", "GREEN", 30).await;
    let url = format!("/api/ss/sending/numbers/{switched_off}");
    assert_eq!(t.admin.put(&url, json!({"on": false})).await.status(), 200);

    let view = t.sending().await;
    let numbers = view["numbers"].as_array().unwrap();
    for (i, hold) in holds.iter().enumerate() {
        assert_eq!(numbers[i]["id"], ids[i].to_string());
        assert_eq!(numbers[i]["blocked"], true, "{hold} must show as blocked");
        assert_eq!(numbers[i]["on"], true, "{hold} is not the admin's switch");
    }
    assert_eq!(numbers[5]["id"], control.to_string());
    assert_eq!(numbers[5]["blocked"], false);
    assert_eq!(numbers[5]["on"], true);
    assert_eq!(numbers[6]["id"], switched_off.to_string());
    assert_eq!(numbers[6]["blocked"], false);
    assert_eq!(numbers[6]["on"], false);

    // Colony says the same: every held number cannot send, the control can, and the switched off
    // number cannot (its switch is Colony's own owner pause).
    let db = buzz_db::Db::from_pool(t.pool().clone());
    let connections = db
        .whatsapp_list_connections(buzz_core::tenant::CommunityId::from_uuid(
            buzz_core::tenant::SS_COMMUNITY_ID,
        ))
        .await
        .unwrap();
    let can_send: Vec<bool> = connections.iter().map(|c| c.can_send()).collect();
    assert_eq!(can_send, [false, false, false, false, false, true, false]);

    // A held number that is also switched off stays blocked and off.
    let both = &ids[0];
    let url = format!("/api/ss/sending/numbers/{both}");
    assert_eq!(t.admin.put(&url, json!({"on": false})).await.status(), 200);
    let view = t.sending().await;
    assert_eq!(view["numbers"][0]["blocked"], true, "{view}");
    assert_eq!(view["numbers"][0]["on"], false);
}

// ---- the numbers are changed through Colony's setters -------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_cap_limit_is_colonys_and_a_change_is_logged_once() {
    let t = Harness::new().await;
    let one = connection(&t.app.db.owner, 1, "Signal Story", "GREEN", 30).await;
    let url = format!("/api/ss/sending/numbers/{one}");
    // Colony's limit is the screen's limit: 1000 is allowed, 1001 is not.
    assert_eq!(
        buzz_db::whatsapp::MAX_DAILY_NEW_CHAT_CAP,
        1000,
        "the screen follows Colony's own limit"
    );
    assert_eq!(t.admin.put(&url, json!({"cap": 1000})).await.status(), 200);
    assert_eq!(t.admin.put(&url, json!({"cap": 1001})).await.status(), 422);
    // Two admins changing the same number at once take turns: each line has an exact from and to.
    let before = t.app.db.activity_count().await;
    let (a, b) = tokio::join!(
        t.admin.put(&url, json!({"cap": 10})),
        t.admin.put(&url, json!({"cap": 20})),
    );
    assert_eq!((a.status(), b.status()), (200, 200));
    assert_eq!(t.app.db.activity_count().await, before + 2);
    let cap: i32 =
        sqlx::query_scalar("SELECT daily_new_chat_cap FROM whatsapp_connections WHERE id = $1")
            .bind(one)
            .fetch_one(&t.app.db.owner)
            .await
            .unwrap();
    assert!(cap == 10 || cap == 20, "{cap}");
}

// ---- templates come through Colony's read -------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn templates_of_an_account_that_is_not_connected_are_not_shown() {
    let t = Harness::new().await;
    // No connection: Colony's list holds no templates, so the screen shows none.
    template(
        &t.app.db.owner,
        "first_offer",
        "en",
        "MARKETING",
        "APPROVED",
    )
    .await;
    let view = t.admin.get("/api/ss/messages/settings").await.json();
    assert_eq!(view["templates"], json!([]), "{view}");
    connection(&t.app.db.owner, 1, "Signal Story", "GREEN", 30).await;
    let view = t.admin.get("/api/ss/messages/settings").await.json();
    assert_eq!(
        view["templates"].as_array().map(Vec::len),
        Some(1),
        "{view}"
    );
}

// ---- ruling R162: one writer per key ------------------------------------------------------------

/// A body for the dedicated route that writes `key`, and where the key's new value shows.
fn dedicated_request(key: &str) -> (&'static str, Value, Value) {
    match key {
        "outreach.send_start" => (
            "/api/ss/sending",
            json!({"windowStart": "09:00"}),
            json!("09:00"),
        ),
        "outreach.send_end" => (
            "/api/ss/sending",
            json!({"windowEnd": "17:00"}),
            json!("17:00"),
        ),
        "outreach.gap_min_seconds" => (
            "/api/ss/sending",
            json!({"gapMinutes": {"min": 2, "max": 7}}),
            json!(120),
        ),
        "outreach.gap_max_seconds" => (
            "/api/ss/sending",
            json!({"gapMinutes": {"min": 2, "max": 7}}),
            json!(420),
        ),
        "outreach.slow_down_on_quality_drop" => (
            "/api/ss/sending",
            json!({"slowDownOnQualityDrop": false}),
            json!(false),
        ),
        "outreach.require_list_approval" => (
            "/api/ss/sending",
            json!({"requireListApproval": true}),
            json!(true),
        ),
        "messaging.stop_words" => (
            "/api/ss/messages/settings/stop-words",
            json!({"stopWords": ["Unsubscribe me"]}),
            json!("Unsubscribe me"),
        ),
        other => panic!("{other} has no dedicated request in this test"),
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn every_phase_two_key_has_exactly_one_writer() {
    let t = Harness::new().await;
    let generic = t.app.as_admin(&t.app.owner_admin);
    let mut checked = 0;
    for def in settings_p2::defs() {
        let key = def.key;
        // The generic single-key route: does it write this key?
        let r = generic
            .put(
                &format!("/api/ss/settings/{key}"),
                json!({"value": def.default}),
            )
            .await;
        let generic_writes = match r.status() {
            200 => true,
            403 => false,
            other => panic!("{key}: the generic route answered {other}: {}", r.text()),
        };
        // A dedicated route of this branch.
        let dedicated_writes = serves(key);
        assert!(
            generic_writes != dedicated_writes,
            "{key}: generic route writes it = {generic_writes}, a dedicated route writes it = {dedicated_writes}; \
             exactly one must"
        );
        if dedicated_writes {
            let (path, body, shows) = dedicated_request(key);
            let r = t.admin.put(path, body).await;
            assert_eq!(r.status(), 200, "{key}: {}", r.text());
            let stored = t.setting(key).await;
            if key == "messaging.stop_words" {
                assert!(
                    stored
                        .as_str()
                        .is_some_and(|s| s.contains("Unsubscribe me")),
                    "{key}: {stored}"
                );
            } else {
                assert_eq!(stored, shows, "{key}");
            }
        } else {
            // The generic route keeps the area's permission: roles without it are refused.
            for role in [Role::RunTheDay, Role::SeeMoney] {
                let other = t.app.admin(role).await;
                let denied = t
                    .app
                    .as_admin(&other)
                    .put(
                        &format!("/api/ss/settings/{key}"),
                        json!({"value": def.default}),
                    )
                    .await;
                assert_eq!(denied.status(), 403, "{key} for {role:?}");
            }
        }
        checked += 1;
    }
    assert_eq!(checked, settings_p2::defs().len());
    // The dedicated routes serve exactly the keys settings_messaging lists.
    for key in settings_messaging::SERVED_KEYS {
        assert!(settings_p2::defs().iter().any(|d| d.key == key), "{key}");
    }
}

// ---- saves that meet each other -----------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_saves_of_the_window_cannot_store_it_inverted() {
    let t = Harness::new().await;
    // Each save is fine on its own against the saved window (08:00 to 18:00); together they would
    // leave the window starting at 17:00 and ending at 09:00.
    for round in 0..8 {
        let (a, b) = tokio::join!(
            t.admin
                .put("/api/ss/sending", json!({"windowStart": "17:00"})),
            t.admin
                .put("/api/ss/sending", json!({"windowEnd": "09:00"})),
        );
        let (start, end) = (
            t.setting("outreach.send_start").await,
            t.setting("outreach.send_end").await,
        );
        assert!(
            start.as_str() < end.as_str(),
            "round {round}: stored {start} to {end} (statuses {} and {})",
            a.status(),
            b.status()
        );
        let mut statuses = [a.status(), b.status()];
        statuses.sort_unstable();
        assert_eq!(statuses, [200, 422], "round {round}: one save, one refusal");
        // Back to the full window for the next round.
        assert_eq!(
            t.admin
                .put(
                    "/api/ss/sending",
                    json!({"windowStart": "08:00", "windowEnd": "18:00"})
                )
                .await
                .status(),
            200
        );
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn fifty_stop_words_of_forty_letters_fit() {
    let t = Harness::new().await;
    // Fifty different words of forty letters each: 2,049 characters with the line breaks.
    let words: Vec<String> = (0..50)
        .map(|i| {
            // Forty letters that differ from every other word: the word's number in two letters,
            // then filler.
            let (hi, lo) = (
                char::from(b'a' + (i / 26) as u8),
                char::from(b'a' + (i % 26) as u8),
            );
            format!("{hi}{lo}{}", "x".repeat(38))
        })
        .collect();
    assert_eq!(words.iter().map(|w| w.len() + 1).sum::<usize>() - 1, 2049);
    let r = t
        .admin
        .put(
            "/api/ss/messages/settings/stop-words",
            json!({"stopWords": words}),
        )
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(r.json()["stopWords"].as_array().map(Vec::len), Some(50));
    // The registry accepts the same list for every other writer too.
    let joined = words.join("\n");
    assert!(settings_p2::check("messaging.stop_words", &json!(joined)).is_ok());
    // Fifty-one is too many, and a forty-first letter is too long.
    let mut fifty_one = words.clone();
    fifty_one.push("zzzzzzzz".to_owned());
    let r = t
        .admin
        .put(
            "/api/ss/messages/settings/stop-words",
            json!({"stopWords": fifty_one}),
        )
        .await;
    assert_eq!(r.status(), 422, "{}", r.text());
    let r = t
        .admin
        .put(
            "/api/ss/messages/settings/stop-words",
            json!({"stopWords": ["a".repeat(41)]}),
        )
        .await;
    assert_eq!(r.status(), 422, "{}", r.text());
}
