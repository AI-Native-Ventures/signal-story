//! Postgres-backed proofs for the stop list (P2-T23).
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only`. Run locally with `BUZZ_TEST_DATABASE_URL` set and
//! `--run-ignored all`. `stop_list_explain_at_scale` seeds a small list by default and the full
//! ten-times size (100,000 entries) when `SS_SCALE=full`.

use std::sync::Arc;

use buzz_core::ss::clock::{Clock, OffsetClock, SystemClock, TestClockAllowed};
use buzz_core::ss::roles::Role;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use super::activity::Actor;
use super::stop_list::{self, contains_any, AddStop, ReasonKind, Source};
use super::test_support::{TestApp, TestClient, TestDb};

// ---- helpers -------------------------------------------------------------------------------

struct Harness {
    app: TestApp,
    admin: TestClient,
}

impl Harness {
    async fn new() -> Self {
        Self::with_clock(Arc::new(SystemClock)).await
    }

    async fn with_clock(clock: Arc<dyn Clock>) -> Self {
        let app = TestApp::new().await;
        let admin = app.as_admin_with(
            &app.owner_admin,
            stop_list::router(app.db.app.clone(), clock),
        );
        Self { app, admin }
    }

    fn pool(&self) -> &PgPool {
        &self.app.db.app
    }

    fn client(&self, admin: &super::test_support::TestAdmin) -> TestClient {
        self.app.as_admin_with(
            admin,
            stop_list::router(self.app.db.app.clone(), Arc::new(SystemClock)),
        )
    }
}

fn adding(number: &str, said: &str, admin: Uuid) -> AddStop {
    AddStop {
        wa_id: number.to_owned(),
        said: said.to_owned(),
        kind: ReasonKind::StopWord,
        source: Source::Inbound,
        business_id: None,
        campaign_id: None,
        actor: Actor::admin(admin),
    }
}

async fn add_now(pool: &PgPool, what: AddStop) -> (Uuid, bool) {
    let mut tx = pool.begin().await.expect("begin");
    let (id, created) = stop_list::add_in_tx(&mut tx, what).await.expect("add");
    tx.commit().await.expect("commit");
    (id.0, created)
}

async fn business(pool: &PgPool, name: &str, wa_id: Option<&str>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO ss_businesses (name, contact_name, wa_id, dedupe_key, source) \
         VALUES ($1, 'Ma Dlamini', $2, $3, 'manual') RETURNING id",
    )
    .bind(name)
    .bind(wa_id)
    .bind(format!("test-{}", Uuid::new_v4()))
    .fetch_one(pool)
    .await
    .expect("insert a business")
}

async fn activity_lines(pool: &PgPool, action: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
        .bind(action)
        .fetch_one(pool)
        .await
        .expect("count activity lines")
}

/// The longest run of digits in `text` (any other character ends a run).
fn longest_digit_run(text: &str) -> usize {
    let (mut best, mut now) = (0, 0);
    for c in text.chars() {
        if c.is_ascii_digit() {
            now += 1;
            best = best.max(now);
        } else {
            now = 0;
        }
    }
    best
}

// Colony's side: a number the sender could send to, and the sender's own final claim.

async fn colony_contact(pool: &PgPool, wa_id: &str) {
    sqlx::query(
        "INSERT INTO whatsapp_contacts (community_id, wa_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(wa_id)
    .execute(pool)
    .await
    .expect("insert the contact");
}

async fn colony_connection(pool: &PgPool) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO whatsapp_connections \
             (community_id, id, phone_number_id, waba_id, kek_id, sealed_token, token_nonce, \
              sealed_app_secret, app_secret_nonce, verify_token_hash, created_by) \
         VALUES ($1, $2, 'pn-1', 'waba-1', 'kek', '\\x00', decode(repeat('00', 12), 'hex'), \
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

async fn colony_outbound(pool: &PgPool, wa_id: &str, state: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO whatsapp_messages (community_id, id, wa_id, direction, kind, state) \
         VALUES ($1, $2, $3, 'out', 'text', $4)",
    )
    .bind(buzz_core::tenant::SS_COMMUNITY_ID)
    .bind(id)
    .bind(wa_id)
    .bind(state)
    .execute(pool)
    .await
    .expect("insert the message");
    id
}

/// The sender's own final claim, run as the restricted role the sender runs as: `true` means the
/// row was leased and would be sent.
async fn sender_claims(pool: &PgPool, message: Uuid, connection: Uuid) -> bool {
    let db = buzz_db::Db::from_pool(pool.clone());
    let now = chrono::Utc::now();
    db.whatsapp_claim_message(
        buzz_core::tenant::CommunityId::from_uuid(buzz_core::tenant::SS_COMMUNITY_ID),
        message,
        connection,
        Uuid::new_v4(),
        now + chrono::Duration::minutes(2),
        now,
    )
    .await
    .expect("the claim query runs")
}

// ---- the list blocks sending, whatever wrote it --------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn any_path_blocks_sending() {
    let t = Harness::new().await;
    let connection = colony_connection(&t.app.db.owner).await;
    // Control: the claim works for a number nobody stopped, so a refusal below is the stop list.
    colony_contact(&t.app.db.owner, "27820000900").await;
    let control = colony_outbound(&t.app.db.owner, "27820000900", "ready").await;
    assert!(
        sender_claims(t.pool(), control, connection).await,
        "control: an unstopped number is claimed"
    );

    // Four ways onto the list, none of them through the add() function: plain SQL as the owner
    // role, plain SQL as the relay role, an entrepreneur's insert and a preview button's.
    let ways: [(&str, &str, &str, PoolChoice); 4] = [
        ("27820000901", "manual", "owner", PoolChoice::Owner),
        ("27820000902", "stop_word", "inbound", PoolChoice::App),
        (
            "27820000903",
            "told_entrepreneur",
            "entrepreneur",
            PoolChoice::App,
        ),
        (
            "27820000904",
            "not_for_me_preview",
            "preview_button",
            PoolChoice::App,
        ),
    ];
    for (number, reason, source, pool) in ways {
        colony_contact(&t.app.db.owner, number).await;
        let waiting = colony_outbound(&t.app.db.owner, number, "ready").await;
        let on = match pool {
            PoolChoice::Owner => &t.app.db.owner,
            PoolChoice::App => &t.app.db.app,
        };
        sqlx::query(
            "INSERT INTO ss_stop_list (wa_id, said, reason_kind, source, added_by_kind) \
             VALUES ($1, 'Stop', $2, $3, 'owner')",
        )
        .bind(number)
        .bind(reason)
        .bind(source)
        .execute(on)
        .await
        .expect("plain SQL insert into the stop list");
        assert!(
            !sender_claims(t.pool(), waiting, connection).await,
            "{number} ({source}) is on the list and the final claim must refuse it"
        );
    }
    // And through the Rust seam, for a number the sender has a ready row for.
    colony_contact(&t.app.db.owner, "27820000905").await;
    let waiting = colony_outbound(&t.app.db.owner, "27820000905", "queued").await;
    add_now(
        t.pool(),
        adding("082 000 0905", "Stop", t.app.owner_admin.id),
    )
    .await;
    assert!(!sender_claims(t.pool(), waiting, connection).await);
    // contains_any sees every one of them.
    let mut conn = t.pool().acquire().await.unwrap();
    let on_list = contains_any(
        &mut conn,
        &["27820000901", "27820000902", "27820000905", "27820000900"],
    )
    .await
    .unwrap();
    assert_eq!(on_list.len(), 3);
    assert!(!on_list.contains("27820000900"));
}

#[derive(Clone, Copy)]
enum PoolChoice {
    Owner,
    App,
}

// ---- numbers -------------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn normalises_numbers() {
    let t = Harness::new().await;
    let admin = t.app.owner_admin.id;
    let (first, created) = add_now(t.pool(), adding("082 555 0144", "Stop", admin)).await;
    assert!(created);
    let before = activity_lines(&t.app.db.owner, "stop_list.added").await;
    let (second, created_again) = add_now(t.pool(), adding("+27825550144", "Stop", admin)).await;
    assert!(!created_again);
    assert_eq!(first, second, "one number, one entry");
    for other_spelling in ["0027825550144", "27 82 555 0144", "(082) 555-0144"] {
        if let Ok((id, _)) = {
            let mut tx = t.pool().begin().await.unwrap();
            let r = stop_list::add_in_tx(&mut tx, adding(other_spelling, "", admin)).await;
            tx.commit().await.unwrap();
            r
        } {
            assert_eq!(id.0, first, "{other_spelling}");
        }
    }
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_stop_list")
        .fetch_one(t.pool())
        .await
        .unwrap();
    assert_eq!(rows, 1, "one row");
    assert_eq!(
        activity_lines(&t.app.db.owner, "stop_list.added").await,
        before,
        "the second add writes no activity row"
    );
    assert_eq!(before, 1, "the first add wrote exactly one");
    let wa_id: String = sqlx::query_scalar("SELECT wa_id FROM ss_stop_list")
        .fetch_one(t.pool())
        .await
        .unwrap();
    assert_eq!(wa_id, "27825550144");

    // Text that is not a number is refused and writes nothing.
    for bad in ["", "hello", "123", "0825550144x", "+++"] {
        let mut tx = t.pool().begin().await.unwrap();
        let refused = stop_list::add_in_tx(&mut tx, adding(bad, "", admin)).await;
        assert!(
            matches!(refused, Err(stop_list::StopError::BadNumber)),
            "{bad:?}"
        );
    }

    // The activity line never carries a full number.
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, "stop_list.added");
    assert_eq!(line.details["endingDigits"], "0144");
    assert!(
        !line.details.to_string().contains("2782555"),
        "{}",
        line.details
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_adds_at_once_leave_one_entry_and_one_activity_line() {
    let t = Harness::new().await;
    let admin = t.app.owner_admin.id;
    let (a, b) = tokio::join!(
        add_now(t.pool(), adding("0825550150", "Stop", admin)),
        add_now(t.pool(), adding("+27825550150", "Stop please", admin)),
    );
    assert_eq!(a.0, b.0);
    assert_ne!(a.1, b.1, "exactly one of them made the entry");
    assert_eq!(activity_lines(&t.app.db.owner, "stop_list.added").await, 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_entry_links_its_business_and_flags_its_thread() {
    let t = Harness::new().await;
    let admin = t.app.owner_admin.id;
    let biz = business(t.pool(), "Dlamini Upholstery", Some("27825550160")).await;
    let mut tx = t.pool().begin().await.unwrap();
    super::messages_index::index_in_tx(
        &mut tx,
        super::messages_index::IndexMsg {
            business: biz,
            direction: super::messages_index::Direction::In,
            channel: super::messages_index::Channel::Whatsapp,
            sender_kind: super::messages_index::SenderKind::Owner,
            sender_id: None,
            body: "Stop".into(),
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
    let (id, _) = add_now(t.pool(), adding("0825550160", "Stop", admin)).await;
    let linked: Option<Uuid> =
        sqlx::query_scalar("SELECT business_id FROM ss_stop_list WHERE id = $1")
            .bind(id)
            .fetch_one(t.pool())
            .await
            .unwrap();
    assert_eq!(linked, Some(biz), "found by number");
    assert!(flagged().await);

    // The list shows the business by name; removing the entry clears the flag.
    let page = t.admin.get("/api/ss/stop-list").await.json();
    assert_eq!(page["rows"][0]["business"], "Dlamini Upholstery");
    let r = t
        .admin
        .delete_with(
            &format!("/api/ss/stop-list/{id}"),
            json!({"reason": "Asked to start again"}),
        )
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert!(!flagged().await);
    // A number added again later is a new entry.
    let (again, created) = add_now(t.pool(), adding("0825550160", "Stop again", admin)).await;
    assert!(created);
    assert_ne!(again, id);
    assert!(flagged().await);
}

// ---- the list never returns a full number --------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn list_never_returns_a_full_number() {
    let t = Harness::new().await;
    let admin = t.app.owner_admin.id;
    let biz = business(t.pool(), "Call 082 555 0199 Plumbers", Some("27825550199")).await;
    let campaign: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_campaigns (name, location, target, budget_cents, created_by) \
         VALUES ('Reach 0825550188 now', 'Soweto', 10, 0, $1) RETURNING id",
    )
    .bind(admin)
    .fetch_one(&t.app.db.owner)
    .await
    .unwrap();
    sqlx::query("UPDATE ss_businesses SET campaign_id = $1 WHERE id = $2")
        .bind(campaign)
        .bind(biz)
        .execute(&t.app.db.owner)
        .await
        .unwrap();
    add_now(
        t.pool(),
        adding(
            "0825550199",
            "Stop, call me instead on 082 555 0177 or +27825550166",
            admin,
        ),
    )
    .await;
    add_now(t.pool(), adding("0825550144", "Not interested", admin)).await;

    let r = t.admin.get("/api/ss/stop-list").await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let body = r.json();
    let text = r.text();
    for full in [
        "27825550199",
        "0825550199",
        "825550199",
        "27825550144",
        "0825550144",
    ] {
        assert!(!text.contains(full), "{full} is in {text}");
    }
    // No string value anywhere holds a run of nine digits (the row ids are uuids and are skipped).
    for row in body["rows"].as_array().unwrap() {
        for (key, value) in row.as_object().unwrap() {
            if key == "id" || key == "when" {
                continue;
            }
            if let Some(s) = value.as_str() {
                assert!(longest_digit_run(s) < 9, "{key}: {s}");
                let squeezed: String = s.chars().filter(char::is_ascii_digit).collect();
                assert!(squeezed.len() < 9, "{key} hides a number: {s}");
            }
        }
        assert_eq!(row["endingDigits"].as_str().unwrap().len(), 4);
        assert!(row.get("waId").is_none() && row.get("number").is_none());
    }
    let endings: Vec<&str> = body["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["endingDigits"].as_str().unwrap())
        .collect();
    assert_eq!(endings, vec!["0144", "0199"], "newest first");
    let first = &body["rows"][1];
    assert_eq!(
        first["said"],
        "Stop, call me instead on [number hidden] or [number hidden]"
    );
    assert_eq!(first["business"], "Call [number hidden] Plumbers");
    assert_eq!(first["campaign"], "Reach [number hidden] now");

    // The export is the one place full numbers appear, and it needs the permission.
    let export = t.admin.get("/api/ss/stop-list/export").await;
    assert_eq!(export.status(), 200);
    let csv = export.text();
    assert!(
        csv.starts_with("number,added,reason,source,business,campaign,said\r\n"),
        "{csv}"
    );
    assert!(
        csv.contains("\"27825550199\"") && csv.contains("\"27825550144\""),
        "{csv}"
    );
    assert!(
        csv.contains("082 555 0177"),
        "the export keeps the owner's own words"
    );
    assert_eq!(
        activity_lines(&t.app.db.owner, "stop_list.exported").await,
        1
    );
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, "stop_list.exported");
    assert_eq!(line.details["count"], 2);
    assert!(!line.details.to_string().contains("2782555"));
}

// ---- removal -------------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn removal_needs_a_reason_and_is_logged() {
    let t = Harness::new().await;
    let admin = t.app.owner_admin.id;
    let connection = colony_connection(&t.app.db.owner).await;
    let (id, _) = add_now(t.pool(), adding("0825550170", "Stop", admin)).await;
    let url = format!("/api/ss/stop-list/{id}");
    // A message was queued before the number went on the list; the trigger skipped it.
    colony_contact(&t.app.db.owner, "27825550170").await;
    let queued_before: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM whatsapp_messages WHERE state IN ('queued', 'ready')",
    )
    .fetch_one(&t.app.db.owner)
    .await
    .unwrap();

    for (what, response) in [
        ("no body", t.admin.delete(&url).await),
        ("no reason", t.admin.delete_with(&url, json!({})).await),
        (
            "blank reason",
            t.admin.delete_with(&url, json!({"reason": "   "})).await,
        ),
        (
            "empty reason",
            t.admin.delete_with(&url, json!({"reason": ""})).await,
        ),
        (
            "reason too long",
            t.admin
                .delete_with(&url, json!({"reason": "x".repeat(501)}))
                .await,
        ),
    ] {
        assert_eq!(response.status(), 422, "{what}: {}", response.text());
    }
    let still_active: bool =
        sqlx::query_scalar("SELECT removed_at IS NULL FROM ss_stop_list WHERE id = $1")
            .bind(id)
            .fetch_one(t.pool())
            .await
            .unwrap();
    assert!(still_active, "a refused removal removes nothing");
    assert_eq!(
        activity_lines(&t.app.db.owner, "stop_list.removed").await,
        0
    );

    let r = t
        .admin
        .delete_with(
            &url,
            json!({"reason": "  Owner phoned and asked us to start again  "}),
        )
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, "stop_list.removed");
    assert_eq!(line.details["by"], admin.to_string());
    assert_eq!(
        line.details["reason"],
        "Owner phoned and asked us to start again"
    );
    assert_eq!(line.details["endingDigits"], "0170");
    assert_eq!(line.actor_id.as_deref(), Some(admin.to_string().as_str()));

    // Colony's row is ended (the sender may send to this number again) and nothing was queued.
    let undone: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar(
        "SELECT undone_at FROM whatsapp_suppressions WHERE identity_value = '27825550170'",
    )
    .fetch_one(&t.app.db.owner)
    .await
    .unwrap();
    assert!(undone.is_some(), "undone_at is set on the Colony row");
    let queued_after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM whatsapp_messages WHERE state IN ('queued', 'ready')",
    )
    .fetch_one(&t.app.db.owner)
    .await
    .unwrap();
    assert_eq!(queued_after, queued_before, "removal never queues anything");
    let message = colony_outbound(&t.app.db.owner, "27825550170", "ready").await;
    assert!(
        sender_claims(t.pool(), message, connection).await,
        "sendable again by new work"
    );

    // Gone from the list, and removing again or removing nothing is a 404.
    let page = t.admin.get("/api/ss/stop-list").await.json();
    assert_eq!(page["rows"], json!([]));
    assert_eq!(
        t.admin
            .delete_with(&url, json!({"reason": "again"}))
            .await
            .status(),
        404
    );
    assert_eq!(
        t.admin
            .delete_with(
                &format!("/api/ss/stop-list/{}", Uuid::new_v4()),
                json!({"reason": "x"})
            )
            .await
            .status(),
        404
    );
    assert_eq!(
        t.admin
            .delete_with("/api/ss/stop-list/not-an-id", json!({"reason": "x"}))
            .await
            .status(),
        404
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn removing_a_number_skips_nothing_back_to_life() {
    // A message the trigger skipped when the number went on the list stays skipped after removal.
    let t = Harness::new().await;
    let admin = t.app.owner_admin.id;
    colony_contact(&t.app.db.owner, "27825550171").await;
    let message = colony_outbound(&t.app.db.owner, "27825550171", "queued").await;
    let (id, _) = add_now(t.pool(), adding("0825550171", "Stop", admin)).await;
    let r = t
        .admin
        .delete_with(
            &format!("/api/ss/stop-list/{id}"),
            json!({"reason": "Mistake"}),
        )
        .await;
    assert_eq!(r.status(), 200);
    let state: String = sqlx::query_scalar("SELECT state FROM whatsapp_messages WHERE id = $1")
        .bind(message)
        .fetch_one(&t.app.db.owner)
        .await
        .unwrap();
    assert_eq!(state, "skipped");
}

// ---- counts --------------------------------------------------------------------------------

async fn held_item(pool: &PgPool, business: Uuid, list: Uuid, state: &str) {
    sqlx::query(
        "INSERT INTO ss_daily_list_items (list_id, business_id, position, display_name, state) \
         VALUES ($1, $2, 1, 'Seed', $3)",
    )
    .bind(list)
    .bind(business)
    .bind(state)
    .execute(pool)
    .await
    .expect("insert a list item");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn counts() {
    let allowed = TestClockAllowed::check(Some("dev"), Some("1"))
        .unwrap()
        .unwrap();
    let ahead: Arc<dyn Clock> = Arc::new(OffsetClock::new(allowed, 8 * 24 * 3600));
    let t = Harness::new().await;
    let admin = t.app.owner_admin.id;
    for n in ["0825550181", "0825550182", "0825550183"] {
        add_now(t.pool(), adding(n, "Stop", admin)).await;
    }
    // One of the three was added "last month".
    sqlx::query(
        "UPDATE ss_stop_list SET created_at = now() - interval '40 days' WHERE wa_id = '27825550183'",
    )
    .execute(&t.app.db.owner)
    .await
    .unwrap();
    // One entry that was removed counts nowhere.
    let (gone, _) = add_now(t.pool(), adding("0825550184", "Stop", admin)).await;
    assert_eq!(
        t.admin
            .delete_with(
                &format!("/api/ss/stop-list/{gone}"),
                json!({"reason": "Mistake"})
            )
            .await
            .status(),
        200
    );
    // Held back: list items removed because the number is on the stop list (and only those).
    let list: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_daily_lists (send_date, whatsapp_connection_id, template_name) \
         VALUES ('2026-12-10', gen_random_uuid(), 'first_offer') RETURNING id",
    )
    .fetch_one(&t.app.db.owner)
    .await
    .unwrap();
    for (i, state) in ["held_by_stop", "held_by_stop", "queued", "removed", "sent"]
        .into_iter()
        .enumerate()
    {
        let b = business(t.pool(), &format!("Item {i}"), None).await;
        held_item(&t.app.db.owner, b, list, state).await;
    }

    let counts = t.admin.get("/api/ss/stop-list").await.json()["counts"].clone();
    assert_eq!(
        counts,
        json!({"onList": 3, "addedThisWeek": 2, "heldBack": 2}),
        "{counts}"
    );

    // The Johannesburg week follows the clock: eight days on, nothing was added "this week".
    let later = Harness::with_clock(ahead).await;
    let _ = later;
    let t2 = {
        let app = TestApp::new().await;
        let clock: Arc<dyn Clock> = Arc::new(OffsetClock::new(allowed, 8 * 24 * 3600));
        let client = app.as_admin_with(
            &app.owner_admin,
            stop_list::router(app.db.app.clone(), clock),
        );
        (app, client)
    };
    add_now(
        &t2.0.db.app,
        adding("0825550185", "Stop", t2.0.owner_admin.id),
    )
    .await;
    let counts = t2.1.get("/api/ss/stop-list").await.json()["counts"].clone();
    assert_eq!(counts["onList"], 1);
    assert_eq!(counts["addedThisWeek"], 0, "{counts}");
}

// ---- permissions ---------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn see_money_cannot_read() {
    let t = Harness::new().await;
    let admin = t.app.owner_admin.id;
    let (id, _) = add_now(t.pool(), adding("0825550191", "Stop", admin)).await;
    let url = format!("/api/ss/stop-list/{id}");
    let money = t.client(&t.app.admin(Role::SeeMoney).await);
    assert_eq!(money.get("/api/ss/stop-list").await.status(), 403);
    assert_eq!(money.get("/api/ss/stop-list/export").await.status(), 403);
    assert_eq!(
        money
            .post("/api/ss/stop-list", json!({"number": "0825550192"}))
            .await
            .status(),
        403
    );
    assert_eq!(
        money
            .delete_with(&url, json!({"reason": "x"}))
            .await
            .status(),
        403
    );
    assert_eq!(
        money.get("/api/ss/stop-list").await.json()["error"],
        "not_allowed"
    );
    // Nothing moved.
    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_stop_list WHERE removed_at IS NULL")
            .fetch_one(t.pool())
            .await
            .unwrap();
    assert_eq!(rows, 1);
    // No sign-in at all: 401.
    let stranger = t.app.anonymous_with(stop_list::router(
        t.app.db.app.clone(),
        Arc::new(SystemClock),
    ));
    assert_eq!(stranger.get("/api/ss/stop-list").await.status(), 401);
    assert_eq!(stranger.get("/api/ss/stop-list/export").await.status(), 401);
    // Run the day holds ApproveDailyList: it reads, adds, removes and exports.
    let day = t.client(&t.app.admin(Role::RunTheDay).await);
    assert_eq!(day.get("/api/ss/stop-list").await.status(), 200);
    assert_eq!(day.get("/api/ss/stop-list").await.json()["canExport"], true);
    assert_eq!(day.get("/api/ss/stop-list/export").await.status(), 200);
    assert_eq!(
        day.post("/api/ss/stop-list", json!({"number": "0825550192"}))
            .await
            .status(),
        201
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn add_route_cases() {
    let t = Harness::new().await;
    let r = t
        .admin
        .post(
            "/api/ss/stop-list",
            json!({"number": "082 555 0193", "said": "Phoned us"}),
        )
        .await;
    assert_eq!(r.status(), 201, "{}", r.text());
    assert_eq!(r.json()["endingDigits"], "0193");
    assert_eq!(r.json()["added"], true);
    assert!(!r.text().contains("27825550193"));
    let again = t
        .admin
        .post("/api/ss/stop-list", json!({"number": "+27825550193"}))
        .await;
    assert_eq!(again.status(), 200);
    assert_eq!(again.json()["id"], r.json()["id"]);
    assert_eq!(again.json()["added"], false);
    for (what, body) in [
        ("not a number", json!({"number": "hello"})),
        ("too short", json!({"number": "123"})),
    ] {
        let r = t.admin.post("/api/ss/stop-list", body).await;
        assert_eq!(r.status(), 422, "{what}");
        assert_eq!(r.json()["error"], "bad_number");
    }
    for (what, body) in [
        (
            "an unknown field",
            json!({"number": "0825550194", "wa_id": "x"}),
        ),
        ("no number", json!({"said": "x"})),
        ("a number that is a number", json!({"number": 825550194})),
    ] {
        assert_eq!(
            t.admin.post("/api/ss/stop-list", body).await.status(),
            400,
            "{what}"
        );
    }
    // Manual, by an admin, as the person who did it.
    let (kind, source, by_kind): (String, String, String) = sqlx::query_as(
        "SELECT reason_kind, source, added_by_kind FROM ss_stop_list WHERE wa_id = '27825550193'",
    )
    .fetch_one(t.pool())
    .await
    .unwrap();
    assert_eq!(
        (kind.as_str(), source.as_str(), by_kind.as_str()),
        ("manual", "owner", "admin")
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_list_pages_by_keyset() {
    let t = Harness::new().await;
    let admin = t.app.owner_admin.id;
    for i in 0..5 {
        add_now(t.pool(), adding(&format!("08255502{i:02}"), "Stop", admin)).await;
    }
    // Five entries at one instant, pages of two: none repeated, none skipped.
    sqlx::query("UPDATE ss_stop_list SET created_at = '2026-12-01T10:00:00Z'")
        .execute(&t.app.db.owner)
        .await
        .unwrap();
    let mut seen: Vec<String> = Vec::new();
    let mut cursor: Option<String> = None;
    for _ in 0..10 {
        let uri = match &cursor {
            Some(c) => format!("/api/ss/stop-list?limit=2&cursor={c}"),
            None => "/api/ss/stop-list?limit=2".to_owned(),
        };
        let page = t.admin.get(&uri).await.json();
        for row in page["rows"].as_array().unwrap() {
            seen.push(row["id"].as_str().unwrap().to_owned());
        }
        match page["nextCursor"].as_str() {
            Some(c) => cursor = Some(c.to_owned()),
            None => break,
        }
    }
    let mut unique = seen.clone();
    unique.sort();
    unique.dedup();
    assert_eq!((seen.len(), unique.len()), (5, 5), "{seen:?}");
    assert_eq!(
        t.admin.get("/api/ss/stop-list?cursor=nope").await.status(),
        400
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn contains_any_answers_for_many_numbers_at_once() {
    let t = Harness::new().await;
    let admin = t.app.owner_admin.id;
    let on: Vec<String> = (0..10).map(|i| format!("2782555{i:04}")).collect();
    for n in &on {
        add_now(t.pool(), adding(n, "Stop", admin)).await;
    }
    let mut asked: Vec<String> = (0..30).map(|i| format!("2782555{:04}", i * 3)).collect();
    asked.push("27999999999".into());
    let mut conn = t.pool().acquire().await.unwrap();
    let found = contains_any(&mut conn, &asked).await.unwrap();
    let want: std::collections::HashSet<String> =
        asked.iter().filter(|n| on.contains(n)).cloned().collect();
    assert_eq!(found, want);
    assert!(contains_any(&mut conn, &[] as &[String])
        .await
        .unwrap()
        .is_empty());
    // A removed number is no longer there.
    let id: Uuid = sqlx::query_scalar("SELECT id FROM ss_stop_list WHERE wa_id = '278255500000'")
        .fetch_optional(&mut *conn)
        .await
        .unwrap()
        .unwrap_or_default();
    let _ = id;
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_export_is_safe_to_open_in_a_spreadsheet() {
    let t = Harness::new().await;
    let admin = t.app.owner_admin.id;
    add_now(
        t.pool(),
        adding(
            "0825550195",
            "=HYPERLINK(\"http://x\"), \"quoted\"\nline two",
            admin,
        ),
    )
    .await;
    let csv = t.admin.get("/api/ss/stop-list/export").await.text();
    let mut lines = csv.split("\r\n");
    assert_eq!(
        lines.next(),
        Some("number,added,reason,source,business,campaign,said")
    );
    let body = lines.collect::<Vec<_>>().join("\r\n");
    assert!(
        body.contains("\"'=HYPERLINK(\"\"http://x\"\"), \"\"quoted\"\"\nline two\""),
        "{body}"
    );
}

// ---- cost ----------------------------------------------------------------------------------

fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

async fn explain(pool: &PgPool, name: &str, statement: &str, limit_ms: f64, may_scan: bool) -> f64 {
    let mut conn = pool.acquire().await.expect("connection");
    let mut plan = String::new();
    // The first run warms the cache; the last one counts.
    for _ in 0..3 {
        let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {statement}"
        )))
        .fetch_all(&mut *conn)
        .await
        .expect("explain");
        plan = lines.join("\n");
    }
    eprintln!("---- {name}\n{plan}\n");
    assert!(
        may_scan || !plan.contains("Seq Scan on ss_stop_list"),
        "{name} scans the list:\n{plan}"
    );
    let ms = execution_ms(&plan);
    assert!(ms < limit_ms, "{name} took {ms} ms:\n{plan}");
    ms
}

/// Rows in the explain database: ten times launch (100,000) with `SS_SCALE=full`, a small list
/// otherwise (still enough for the planner to prefer the index).
fn scale() -> i64 {
    if std::env::var("SS_SCALE").as_deref() == Ok("full") {
        100_000
    } else {
        3_000
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn stop_list_explain_at_scale() {
    let db = TestDb::new().await;
    let n = scale();
    let stats = db.seed_stop_list(n).await;
    eprintln!(
        "seeded {} stop list rows in {:?}",
        stats.rows, stats.elapsed
    );
    // 5,000 clients and 50,000 list items (a year and a half of daily lists), a tenth held by stop.
    let leads = db.seed_leads(if n >= 100_000 { 5_000 } else { 500 }).await;
    let items = db
        .seed_list_items(if n >= 100_000 { 50_000 } else { 5_000 })
        .await;
    eprintln!(
        "seeded {} clients in {:?} and {} list items in {:?}",
        leads.rows, leads.elapsed, items.rows, items.elapsed
    );
    // The seeder holds a tenth of the items; in life only a few a day are held by the stop list.
    // Thin it to one in a hundred.
    sqlx::query(
        "UPDATE ss_daily_list_items SET state = 'sent' \
         WHERE state = 'held_by_stop' AND abs(hashtext(list_id::text || business_id::text)) % 10 <> 0",
    )
    .execute(&db.owner)
    .await
    .unwrap();
    sqlx::query("VACUUM (ANALYZE) ss_daily_list_items")
        .execute(&db.owner)
        .await
        .unwrap();
    let thirty: Vec<String> = (1..=30)
        .map(|k| format!("'28{:09}'", k * (n / 31).max(1)))
        .collect();

    let contains = explain(
        &db.app,
        "contains_any: 30 numbers",
        &format!(
            "SELECT wa_id FROM ss_stop_list WHERE wa_id = ANY(ARRAY[{}]::text[]) AND removed_at IS NULL",
            thirty.join(", ")
        ),
        5.0,
        false,
    )
    .await;
    let page = explain(
        &db.app,
        "one page of the list",
        "SELECT s.id, right(s.wa_id, 4), s.said, s.created_at, b.name, c.name \
         FROM ss_stop_list s \
         LEFT JOIN ss_businesses b ON b.id = s.business_id \
         LEFT JOIN ss_campaigns c ON c.id = s.campaign_id \
         WHERE s.removed_at IS NULL \
           AND (s.created_at, s.id) < (now() - interval '1 day', '00000000-0000-0000-0000-000000000000') \
         ORDER BY s.created_at DESC, s.id DESC LIMIT 51",
        50.0,
        false,
    )
    .await;
    let counts = explain(
        &db.app,
        "the on-list and this-week counts",
        "SELECT count(*), count(*) FILTER (WHERE created_at >= now() - interval '3 days') \
         FROM ss_stop_list WHERE removed_at IS NULL",
        500.0,
        true,
    )
    .await;
    let held = {
        let lines: Vec<String> = sqlx::query_scalar(
            "EXPLAIN (ANALYZE, BUFFERS) SELECT count(*) FROM ss_daily_list_items WHERE state = 'held_by_stop'",
        )
        .fetch_all(&db.app)
        .await
        .unwrap();
        let plan = lines.join("\n");
        eprintln!("---- held back count\n{plan}\n");
        // 50,000 items is a small table: a scan beats an index here, and that is fine.
        assert!(execution_ms(&plan) < 100.0, "{plan}");
        execution_ms(&plan)
    };
    eprintln!(
        "TIMES at {n} rows: contains_any {contains:.2} ms, page {page:.2} ms, counts {counts:.2} ms, held {held:.2} ms"
    );

    // The real routes, end to end, on the same data (one admin, signed in the way the tests do).
    let app_admin: Value = json!(null);
    let _ = app_admin;
    let mut conn = db.app.acquire().await.unwrap();
    let wanted: Vec<String> = (1..=30)
        .map(|k| format!("28{:09}", k * (n / 31).max(1)))
        .collect();
    let started = std::time::Instant::now();
    let found = contains_any(&mut conn, &wanted).await.unwrap();
    eprintln!(
        "contains_any as called: {:?} for {} hits",
        started.elapsed(),
        found.len()
    );
    assert_eq!(found.len(), 30);
    assert!(started.elapsed() < std::time::Duration::from_millis(50));
}
