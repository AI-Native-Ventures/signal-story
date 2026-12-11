//! Postgres-backed proofs for the one canonical stop list number (ruling R160, fix round 1).
//!
//! Every way people write one number must land on the same entry and block the sender; text that is
//! not a full international number is refused with 422 and plain SQL cannot store it either.

use serde_json::json;
use uuid::Uuid;

use super::stop_list::{self, contains_any};
use super::stop_list_postgres_tests::{
    add_now, adding, business, colony_connection, colony_contact, colony_outbound, sender_claims,
    Harness,
};

/// The number every spelling below is.
const REAL: &str = "27825550144";

/// Every spelling the review found, and the other ways people write the same number.
const SPELLINGS: [&str; 16] = [
    "+27 (0)82 555 0144",
    "+27 082 555 0144",
    "0027 (0)82 555 0144",
    "270825550144",
    "+27 82 555 0144",
    "0027825550144",
    "082-555-0144",
    "082/555/0144",
    "082.555.0144",
    "(082) 555 0144",
    "0825550144",
    "+27825550144",
    "27825550144",
    "27 82 555 0144",
    "  +27\u{a0}82\u{a0}555\u{a0}0144  ",
    "+27\u{2013}82\u{2013}555\u{2013}0144",
];

#[tokio::test]
#[ignore = "requires Postgres"]
async fn every_spelling_of_one_number_blocks_the_real_number() {
    let t = Harness::new().await;
    let admin = t.app.owner_admin.id;
    let connection = colony_connection(&t.app.db.owner).await;
    colony_contact(&t.app.db.owner, REAL).await;
    for spelling in SPELLINGS {
        // Control: with no entry the sender claims a ready message for the real number.
        let control = colony_outbound(&t.app.db.owner, REAL, "ready").await;
        assert!(
            sender_claims(t.pool(), control, connection).await,
            "control before {spelling:?}: nothing is on the list"
        );
        // The entry, added the way the spelling is written.
        let (id, created) = add_now(t.pool(), adding(spelling, "Stop", admin)).await;
        assert!(created, "{spelling:?}");
        let stored: String = sqlx::query_scalar("SELECT wa_id FROM ss_stop_list WHERE id = $1")
            .bind(id)
            .fetch_one(t.pool())
            .await
            .unwrap();
        assert_eq!(stored, REAL, "{spelling:?} is stored as the real number");
        // The write-through trigger put the real number into Colony's suppressions and the sender's
        // own final claim refuses it.
        let suppressed: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM whatsapp_suppressions \
             WHERE identity_value = $1 AND scope = 'opt_out' AND undone_at IS NULL",
        )
        .bind(REAL)
        .fetch_one(t.pool())
        .await
        .unwrap();
        assert_eq!(suppressed, 1, "{spelling:?}");
        let blocked = colony_outbound(&t.app.db.owner, REAL, "ready").await;
        assert!(
            !sender_claims(t.pool(), blocked, connection).await,
            "{spelling:?} is on the list and the final claim must refuse the real number"
        );
        // contains_any answers for this spelling and for every other one.
        let mut conn = t.pool().acquire().await.unwrap();
        let asked: Vec<&str> = SPELLINGS.iter().copied().chain([REAL]).collect();
        let found = contains_any(&mut conn, &asked).await.unwrap();
        for written in &asked {
            assert!(
                found.contains(*written),
                "{written:?} must be found after adding {spelling:?}"
            );
        }
        drop(conn);
        // A second add in any other spelling is the same entry.
        let (again, created_again) = add_now(t.pool(), adding(REAL, "Stop", admin)).await;
        assert!(!created_again);
        assert_eq!(again, id);
        // Take it off again so the next spelling starts clean.
        let mut tx = t.pool().begin().await.unwrap();
        stop_list::remove_in_tx(&mut tx, id, admin, "Next spelling")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let after = {
            let mut conn = t.pool().acquire().await.unwrap();
            contains_any(&mut conn, &[spelling]).await.unwrap()
        };
        assert!(after.is_empty(), "{spelling:?} removed: {after:?}");
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn what_is_not_a_full_number_is_refused_with_422() {
    let t = Harness::new().await;
    for bad in [
        "825550144",
        "82 555 0144",
        "(0)82 555 0144",
        "0",
        "12345",
        "08255501440",
        "2782555014",
        "270 0825550144",
        "+27 82 555 014x",
        "hello",
        "",
    ] {
        let response = t
            .admin
            .post("/api/ss/stop-list", json!({"number": bad, "said": "Stop"}))
            .await;
        assert_eq!(response.status(), 422, "{bad:?}: {}", response.text());
        assert_eq!(response.json()["error"], "bad_number", "{bad:?}");
    }
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_stop_list")
        .fetch_one(t.pool())
        .await
        .unwrap();
    assert_eq!(rows, 0, "a refused number writes nothing");
    // A good spelling still works through the route.
    let ok = t
        .admin
        .post(
            "/api/ss/stop-list",
            json!({"number": "+27 (0)82 555 0144", "said": "Stop"}),
        )
        .await;
    assert_eq!(ok.status(), 201, "{}", ok.text());
    assert_eq!(ok.json()["endingDigits"], "0144");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn plain_sql_cannot_store_a_bad_spelling() {
    let t = Harness::new().await;
    for (bad, pool_is_owner) in [
        ("270825550144", true),
        ("825550144", true),
        ("0825550144", false),
        ("+27825550144", false),
        ("27825550144 ", false),
        ("2782555014", true),
        ("278255501444", false),
        ("27 825550144", true),
        ("0044791112345", false),
        ("1234567890123456", true),
    ] {
        let pool = if pool_is_owner {
            &t.app.db.owner
        } else {
            &t.app.db.app
        };
        let refused = sqlx::query(
            "INSERT INTO ss_stop_list (wa_id, said, reason_kind, source, added_by_kind) \
             VALUES ($1, 'Stop', 'manual', 'owner', 'owner')",
        )
        .bind(bad)
        .execute(pool)
        .await
        .expect_err(bad);
        let message = refused.to_string();
        assert!(
            message.contains("ss_stop_list_wa_id_check"),
            "{bad:?} must be refused by the canonical number check, got: {message}"
        );
    }
    // The canonical spellings go in.
    for good in [REAL, "447911123456", "14155552671", "27111111111"] {
        sqlx::query(
            "INSERT INTO ss_stop_list (wa_id, said, reason_kind, source, added_by_kind) \
             VALUES ($1, 'Stop', 'manual', 'owner', 'owner')",
        )
        .bind(good)
        .execute(&t.app.db.app)
        .await
        .unwrap_or_else(|e| panic!("{good}: {e}"));
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_number_in_the_removal_reason_never_reaches_the_activity_log() {
    let t = Harness::new().await;
    let admin = t.app.owner_admin.id;
    let (id, _) = add_now(t.pool(), adding("0825550144", "Stop", admin)).await;
    let mut tx = t.pool().begin().await.unwrap();
    stop_list::remove_in_tx(
        &mut tx,
        id,
        admin,
        "Owner rang from 082 555 0144 and asked us to start again",
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, "stop_list.removed");
    let details = line.details.to_string();
    assert!(!details.contains("555 0144"), "{details}");
    assert!(!details.contains("5550144"), "{details}");
    assert!(details.contains("[number hidden]"), "{details}");
    // The raw reason stays in the row for the admin who typed it.
    let kept: String = sqlx::query_scalar("SELECT remove_reason FROM ss_stop_list WHERE id = $1")
        .bind(id)
        .fetch_one(t.pool())
        .await
        .unwrap();
    assert!(kept.contains("082 555 0144"), "{kept}");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn plain_sql_flags_the_thread_too() {
    let t = Harness::new().await;
    let biz = business(t.pool(), "Flag Test", Some(REAL)).await;
    let mut tx = t.pool().begin().await.unwrap();
    super::messages_index::index_in_tx(
        &mut tx,
        super::messages_index::IndexMsg {
            business: biz,
            direction: super::messages_index::Direction::In,
            channel: super::messages_index::Channel::Whatsapp,
            sender_kind: super::messages_index::SenderKind::Owner,
            sender_id: None,
            body: "Hello".into(),
            whatsapp_message_id: None,
            nostr_event_id: None,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let flagged = || async {
        sqlx::query_scalar::<_, bool>(
            "SELECT flagged_by_stop FROM ss_threads WHERE business_id = $1",
        )
        .bind(biz)
        .fetch_one(t.pool())
        .await
        .unwrap()
    };
    assert!(!flagged().await);
    // A plain insert with no business id: the thread is found by the business's number.
    let entry: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_stop_list (wa_id, said, reason_kind, source, added_by_kind) \
         VALUES ($1, 'Stop', 'manual', 'owner', 'owner') RETURNING id",
    )
    .bind(REAL)
    .fetch_one(&t.app.db.owner)
    .await
    .unwrap();
    assert!(flagged().await, "set by the trigger, not by the relay");
    // Plain SQL removal clears it again.
    sqlx::query(
        "UPDATE ss_stop_list SET removed_at = now(), removed_by = $2, remove_reason = 'ok' \
         WHERE id = $1",
    )
    .bind(entry)
    .bind(t.app.owner_admin.id)
    .execute(&t.app.db.owner)
    .await
    .unwrap();
    assert!(!flagged().await);
}
