//! Postgres-backed proofs for how WhatsApp Business is connected (R152): no key here, and
//! `config.connection_id` names one of Colony's WhatsApp connections.
//!
//! All of these are `#[ignore = "requires Postgres"]`; run locally with `BUZZ_TEST_DATABASE_URL`
//! set and `--run-ignored all`.

use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::ss::test_support::TestApp;

/// One Colony WhatsApp connection (the table a link is checked against).
async fn colony_connection(pool: &PgPool) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO whatsapp_connections \
             (community_id, id, phone_number_id, waba_id, kek_id, sealed_token, token_nonce, \
              sealed_app_secret, app_secret_nonce, verify_token_hash, created_by) \
         VALUES ($1, $2, 'pn-' || $2::text, 'waba-1', 'kek', '\\x00', decode(repeat('00', 12), 'hex'), \
                 '\\x00', decode(repeat('00', 12), 'hex'), decode(repeat('00', 32), 'hex'), \
                 decode(repeat('00', 32), 'hex'))",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(id)
    .execute(pool)
    .await
    .expect("insert the connection");
    id
}

async fn lines(t: &TestApp, action: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
        .bind(action)
        .fetch_one(&t.db.owner)
        .await
        .expect("count the activity lines")
}

async fn row(t: &TestApp) -> Value {
    let list = t
        .as_admin(&t.owner_admin)
        .get("/api/ss/connections")
        .await
        .json();
    list["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|r| r["kind"] == "whatsapp_business")
        .expect("the WhatsApp row")
        .clone()
}

/// Guard: the kind is reached without a key. A save of only a connection id connects it, the row
/// shows no key ending, the badge mode is `linked_to_colony`, the id is kept in the config, and
/// one activity line is written. Without the no-key mode this save is refused with `key_required`.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn whatsapp_connects_with_a_connection_id_and_no_key() {
    let t = TestApp::new().await;
    let colony = colony_connection(&t.db.owner).await;
    let answer = t
        .as_admin(&t.owner_admin)
        .post(
            "/api/ss/connections/whatsapp_business",
            json!({"config": {"connection_id": colony.to_string()}}),
        )
        .await;
    assert_eq!(answer.status(), 200, "{}", answer.text());
    let whatsapp = row(&t).await;
    assert_eq!(whatsapp["mode"], "linked_to_colony");
    assert_ne!(whatsapp["status"], "not_connected");
    assert_eq!(whatsapp["secretLast4"], Value::Null);
    let stored: (Option<Vec<u8>>, Value) = sqlx::query_as(
        "SELECT sealed_secret, config FROM ss_connections WHERE kind = 'whatsapp_business'",
    )
    .fetch_one(&t.db.owner)
    .await
    .expect("the row");
    assert!(stored.0.is_none(), "no key is stored for WhatsApp");
    assert_eq!(stored.1["connection_id"], colony.to_string());
    assert_eq!(lines(&t, "connection.connected").await, 1);
}

/// Guard: a key, a missing id, a malformed id and an id Colony does not know are all refused, and
/// nothing is stored or logged. Without `check_whatsapp_link` the row could point at nothing.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn whatsapp_refuses_a_key_a_missing_id_and_an_unknown_connection() {
    let t = TestApp::new().await;
    let unknown = Uuid::new_v4().to_string();
    let cases = [
        (
            json!({"secret": "a-key-that-is-not-used"}),
            400,
            "secret_not_used",
        ),
        (json!({}), 400, "connection_required"),
        (json!({"config": {}}), 400, "connection_required"),
        (
            json!({"config": {"connection_id": "not-a-uuid"}}),
            400,
            "connection_required",
        ),
        (
            json!({"config": {"connection_id": 7}}),
            400,
            "connection_required",
        ),
        (
            json!({"config": {"connection_id": unknown}}),
            422,
            "connection_not_found",
        ),
    ];
    for (body, status, code) in cases {
        let answer = t
            .as_admin(&t.owner_admin)
            .post("/api/ss/connections/whatsapp_business", body.clone())
            .await;
        assert_eq!(answer.status(), status, "{body}: {}", answer.text());
        assert_eq!(answer.json()["error"], code, "{body}");
    }
    assert_eq!(row(&t).await["status"], "not_connected");
    assert_eq!(lines(&t, "connection.connected").await, 0);
}

/// A saved link survives a save with no config, and a new id replaces it (one number is linked at a time).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_saved_link_can_be_kept_with_a_config_less_save_and_changed_to_another_number() {
    let t = TestApp::new().await;
    let first = colony_connection(&t.db.owner).await;
    let second = colony_connection(&t.db.owner).await;
    for id in [first, second] {
        let answer = t
            .as_admin(&t.owner_admin)
            .post(
                "/api/ss/connections/whatsapp_business",
                json!({"config": {"connection_id": id.to_string()}}),
            )
            .await;
        assert_eq!(answer.status(), 200, "{}", answer.text());
    }
    let kept: Value =
        sqlx::query_scalar("SELECT config FROM ss_connections WHERE kind = 'whatsapp_business'")
            .fetch_one(&t.db.owner)
            .await
            .expect("config");
    assert_eq!(kept["connection_id"], second.to_string());
    // A save with no body config keeps the saved id and is accepted because it still names a known number.
    let answer = t
        .as_admin(&t.owner_admin)
        .post("/api/ss/connections/whatsapp_business", json!({}))
        .await;
    assert_eq!(answer.status(), 200, "{}", answer.text());
}
