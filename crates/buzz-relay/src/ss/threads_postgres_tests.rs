//! Postgres-backed proofs for threads, the messages index and the Messages API (P2-T25).
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only`. Run locally with `BUZZ_TEST_DATABASE_URL` set and
//! `--run-ignored all`. `threads_explain_at_scale` seeds a small database by default and the
//! full ten-times size (300,000 threads, 3,000,000 messages) when `SS_SCALE=full`.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use buzz_core::ss::clock::{Clock, OffsetClock, SystemClock, TestClockAllowed};
use buzz_core::ss::roles::Role;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use super::messages_index::{
    index_in_tx, Channel, Direction, IndexError, IndexMsg, SenderKind, MAX_BODY_CHARS,
};
use super::permission::ApiError;
use super::test_support::{TestApp, TestClient, TestDb};
use super::threads::{
    self, add_participant, remove_participant, set_needs_you, ParticipantKind, ThreadKey, Viewer,
};

// ---- helpers -------------------------------------------------------------------------------

/// A business with a number, as the pipeline would hold it.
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

fn inbound(business: Uuid, body: &str) -> IndexMsg {
    IndexMsg {
        business,
        direction: Direction::In,
        channel: Channel::Whatsapp,
        sender_kind: SenderKind::Owner,
        sender_id: None,
        body: body.to_owned(),
        whatsapp_message_id: None,
        nostr_event_id: None,
    }
}

fn outbound(business: Uuid, kind: SenderKind, body: &str) -> IndexMsg {
    IndexMsg {
        business,
        direction: Direction::Out,
        channel: Channel::Whatsapp,
        sender_kind: kind,
        sender_id: None,
        body: body.to_owned(),
        whatsapp_message_id: None,
        nostr_event_id: None,
    }
}

async fn index(pool: &PgPool, msg: IndexMsg) -> super::messages_index::Indexed {
    let mut tx = pool.begin().await.expect("begin");
    let done = index_in_tx(&mut tx, msg).await.expect("index the message");
    tx.commit().await.expect("commit");
    done
}

/// The test route Phase 5's chat will be: an entrepreneur reading one business's thread.
async fn entrepreneur_view(
    State(pool): State<PgPool>,
    Path((entrepreneur, business)): Path<(Uuid, Uuid)>,
) -> Response {
    match threads::view_thread(
        &pool,
        &Viewer::Entrepreneur(entrepreneur),
        ThreadKey::Business(business),
        None,
        None,
    )
    .await
    {
        Ok(Some(view)) => Json(view).into_response(),
        Ok(None) => ApiError::not_found().into_response(),
        Err(_) => ApiError::internal().into_response(),
    }
}

fn router(db: &TestDb, clock: Arc<dyn Clock>) -> Router {
    threads::router(db.app.clone(), clock).merge(
        Router::new()
            .route(
                "/test/entrepreneur/{entrepreneur}/business/{business}",
                get(entrepreneur_view),
            )
            .with_state(db.app.clone()),
    )
}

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
        let extra = router(&app.db, clock);
        let admin = app.as_admin_with(&app.owner_admin, extra);
        Self { app, admin }
    }

    fn pool(&self) -> &PgPool {
        &self.app.db.app
    }

    async fn as_entrepreneur(
        &self,
        entrepreneur: Uuid,
        business: Uuid,
    ) -> crate::ss::test_support::TestResponse {
        self.admin
            .get(&format!(
                "/test/entrepreneur/{entrepreneur}/business/{business}"
            ))
            .await
    }

    async fn tab(&self, tab: &str) -> Value {
        let r = self.admin.get(&format!("/api/ss/threads?tab={tab}")).await;
        assert_eq!(r.status(), 200, "{}", r.text());
        r.json()
    }
}

fn ids(page: &Value) -> Vec<String> {
    page["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|r| r["businessId"].as_str().expect("businessId").to_owned())
        .collect()
}

// ---- the number never reaches an entrepreneur ----------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn entrepreneur_never_sees_owner_number() {
    let t = Harness::new().await;
    let biz = business(t.pool(), "Dlamini Upholstery", Some("27825550142")).await;
    let thabo = Uuid::new_v4();
    index(
        t.pool(),
        inbound(biz, "Call me on 082 555 0142 or 0825550142"),
    )
    .await;
    let mut tx = t.pool().begin().await.unwrap();
    add_participant(
        &mut tx,
        biz,
        ParticipantKind::Entrepreneur,
        &thabo.to_string(),
        None,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let r = t.as_entrepreneur(thabo, biz).await;
    assert_eq!(r.status(), 200, "{}", r.text());
    let v = r.json();
    assert_eq!(
        v["messages"][0]["body"],
        "Call me on [number hidden] or [number hidden]"
    );
    assert!(
        !v.to_string().contains("0825550142") && v["waId"].is_null(),
        "{v}"
    );
    assert!(!v.to_string().contains("27825550142"), "{v}");

    // The same thread, read by an admin, carries the number and the raw words.
    let list = t.tab("entrepreneurs").await;
    let thread_id = list["rows"][0]["id"].as_str().expect("a thread").to_owned();
    let admin = t.admin.get(&format!("/api/ss/threads/{thread_id}")).await;
    assert_eq!(admin.status(), 200);
    assert_eq!(admin.json()["waId"], "27825550142");
    assert_eq!(
        admin.json()["messages"][0]["body"],
        "Call me on 082 555 0142 or 0825550142"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn entrepreneur_without_a_participant_row_gets_404() {
    let t = Harness::new().await;
    let biz = business(t.pool(), "Dlamini Upholstery", Some("27825550142")).await;
    let thabo = Uuid::new_v4();
    let other = Uuid::new_v4();
    // No thread at all: the same answer as a thread they may not see.
    assert_eq!(t.as_entrepreneur(thabo, biz).await.status(), 404);
    index(t.pool(), inbound(biz, "Hello 0825550142")).await;
    assert_eq!(t.as_entrepreneur(thabo, biz).await.status(), 404, "not 403");
    assert_eq!(t.as_entrepreneur(thabo, Uuid::new_v4()).await.status(), 404);

    let mut tx = t.pool().begin().await.unwrap();
    add_participant(
        &mut tx,
        biz,
        ParticipantKind::Entrepreneur,
        &other.to_string(),
        None,
    )
    .await
    .unwrap();
    add_participant(&mut tx, biz, ParticipantKind::Agent, "messenger", None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        t.as_entrepreneur(thabo, biz).await.status(),
        404,
        "another entrepreneur's row, or an agent's, is not theirs"
    );
    assert_eq!(t.as_entrepreneur(other, biz).await.status(), 200);

    // Removing the row takes the access away again; adding it back gives it back.
    let mut tx = t.pool().begin().await.unwrap();
    assert!(remove_participant(
        &mut tx,
        biz,
        ParticipantKind::Entrepreneur,
        &other.to_string()
    )
    .await
    .unwrap());
    tx.commit().await.unwrap();
    assert_eq!(t.as_entrepreneur(other, biz).await.status(), 404);
    let mut tx = t.pool().begin().await.unwrap();
    assert!(add_participant(
        &mut tx,
        biz,
        ParticipantKind::Entrepreneur,
        &other.to_string(),
        None
    )
    .await
    .unwrap());
    tx.commit().await.unwrap();
    assert_eq!(t.as_entrepreneur(other, biz).await.status(), 200);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_client_reads_only_their_own_thread_without_agent_notes() {
    let t = Harness::new().await;
    let mine = business(t.pool(), "Mine", Some("27825550101")).await;
    let theirs = business(t.pool(), "Theirs", Some("27825550102")).await;
    index(t.pool(), inbound(mine, "Hi")).await;
    index(t.pool(), inbound(theirs, "Other")).await;
    sqlx::query("UPDATE ss_messages SET intent = 'wants_call', summary = 'wants a call' WHERE business_id = $1")
        .bind(mine)
        .execute(&t.app.db.owner)
        .await
        .unwrap();
    let view = threads::view_thread(
        t.pool(),
        &Viewer::Client(mine),
        ThreadKey::Business(mine),
        None,
        None,
    )
    .await
    .unwrap()
    .expect("their own thread");
    assert_eq!(view["messages"][0]["body"], "Hi");
    assert!(view["messages"][0]["intent"].is_null());
    assert!(view["waId"].is_null());
    assert!(threads::view_thread(
        t.pool(),
        &Viewer::Client(mine),
        ThreadKey::Business(theirs),
        None,
        None
    )
    .await
    .unwrap()
    .is_none());
}

// ---- the index keeps the thread in step ----------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn index_makes_the_thread_once_and_keeps_its_flags() {
    let t = Harness::new().await;
    let biz = business(t.pool(), "Flags", Some("27825550111")).await;
    let first = index(t.pool(), outbound(biz, SenderKind::Agent, "Offer")).await;
    assert!(first.created);
    let flags = |pool: PgPool| async move {
        sqlx::query_as::<_, (bool, bool)>(
            "SELECT unanswered, needs_you FROM ss_threads WHERE business_id = $1",
        )
        .bind(biz)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    assert_eq!(
        flags(t.pool().clone()).await,
        (false, false),
        "we spoke first"
    );

    let reply = index(t.pool(), inbound(biz, "Tell me more")).await;
    assert_eq!(reply.thread_id, first.thread_id, "one thread per business");
    assert_eq!(
        flags(t.pool().clone()).await,
        (true, false),
        "the owner wrote"
    );
    set_needs_you(&mut t.pool().acquire().await.unwrap(), biz, true)
        .await
        .unwrap();
    assert_eq!(flags(t.pool().clone()).await, (true, true));

    // A notice and an owner message answer nothing, and a system line is no reply.
    let mut notice = outbound(biz, SenderKind::System, "Your site is ready");
    notice.channel = Channel::Notice;
    index(t.pool(), notice).await;
    assert_eq!(flags(t.pool().clone()).await, (true, true));
    // An agent's reply answers it but a person still has to act.
    index(t.pool(), outbound(biz, SenderKind::Agent, "On it")).await;
    assert_eq!(flags(t.pool().clone()).await, (false, true));
    // The owner writes again; then an admin replies: out of Needs you.
    index(t.pool(), inbound(biz, "Hello??")).await;
    assert_eq!(flags(t.pool().clone()).await, (true, true));
    index(
        t.pool(),
        outbound(biz, SenderKind::Admin, "Sorry, here now"),
    )
    .await;
    assert_eq!(flags(t.pool().clone()).await, (false, false));

    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_threads WHERE business_id = $1")
        .bind(biz)
        .fetch_one(t.pool())
        .await
        .unwrap();
    assert_eq!(count, 1);
    // last_message_at is the newest message's time.
    let (last, newest): (chrono::DateTime<chrono::Utc>, chrono::DateTime<chrono::Utc>) =
        sqlx::query_as(
            "SELECT t.last_message_at, (SELECT max(created_at) FROM ss_messages WHERE thread_id = t.id) \
             FROM ss_threads t WHERE t.business_id = $1",
        )
        .bind(biz)
        .fetch_one(t.pool())
        .await
        .unwrap();
    assert_eq!(last, newest);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn indexing_a_message_twice_changes_nothing() {
    let t = Harness::new().await;
    let biz = business(t.pool(), "Twice", Some("27825550112")).await;
    let wa = Uuid::new_v4();
    let mut msg = inbound(biz, "Hello");
    msg.whatsapp_message_id = Some(wa);
    msg.nostr_event_id = Some("e".repeat(64));
    let first = index(t.pool(), msg.clone()).await;
    assert!(first.created);
    // The sender answers; then the same inbound is replayed.
    index(t.pool(), outbound(biz, SenderKind::Agent, "Hi there")).await;
    let again = index(t.pool(), msg.clone()).await;
    assert!(!again.created);
    assert_eq!(again.message_id, first.message_id);
    let (messages, unanswered): (i64, bool) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM ss_messages WHERE business_id = $1), t.unanswered \
         FROM ss_threads t WHERE t.business_id = $1",
    )
    .bind(biz)
    .fetch_one(t.pool())
    .await
    .unwrap();
    assert_eq!(messages, 2);
    assert!(!unanswered, "the replay did not reopen the thread");
    // The same Nostr event with another WhatsApp id is the same message too.
    let mut by_event = msg;
    by_event.whatsapp_message_id = Some(Uuid::new_v4());
    assert!(!index(t.pool(), by_event).await.created);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn index_refuses_what_does_not_fit_together() {
    let t = Harness::new().await;
    let mut tx = t.pool().begin().await.unwrap();
    let nobody = index_in_tx(&mut tx, inbound(Uuid::new_v4(), "Hi")).await;
    assert!(
        matches!(nobody, Err(IndexError::UnknownBusiness)),
        "{nobody:?}"
    );
    drop(tx);
    let biz = business(t.pool(), "Odd", None).await;
    let mut tx = t.pool().begin().await.unwrap();
    let mut wrong = outbound(biz, SenderKind::Owner, "Hi");
    wrong.direction = Direction::In;
    wrong.sender_kind = SenderKind::Admin;
    assert!(matches!(
        index_in_tx(&mut tx, wrong).await,
        Err(IndexError::Incoherent(_))
    ));
    let mut long = inbound(biz, "x");
    long.body = "x".repeat(MAX_BODY_CHARS + 1);
    assert!(matches!(
        index_in_tx(&mut tx, long).await,
        Err(IndexError::BodyTooLong)
    ));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_with_entrepreneur_flag_follows_the_participant_rows() {
    let t = Harness::new().await;
    let biz = business(t.pool(), "Flag", None).await;
    let (a, b) = (Uuid::new_v4().to_string(), Uuid::new_v4().to_string());
    let flag = || async {
        sqlx::query_scalar::<_, bool>(
            "SELECT with_entrepreneur FROM ss_threads WHERE business_id = $1",
        )
        .bind(biz)
        .fetch_one(t.pool())
        .await
        .unwrap()
    };
    let mut tx = t.pool().begin().await.unwrap();
    // The thread is made by the first participant.
    assert!(
        add_participant(&mut tx, biz, ParticipantKind::Agent, "messenger", None)
            .await
            .unwrap()
    );
    tx.commit().await.unwrap();
    assert!(!flag().await, "an agent is not an entrepreneur");
    let mut tx = t.pool().begin().await.unwrap();
    assert!(add_participant(
        &mut tx,
        biz,
        ParticipantKind::Entrepreneur,
        &a,
        Some("an admin")
    )
    .await
    .unwrap());
    assert!(
        !add_participant(&mut tx, biz, ParticipantKind::Entrepreneur, &a, None)
            .await
            .unwrap(),
        "adding an active participant again changes nothing"
    );
    add_participant(&mut tx, biz, ParticipantKind::Entrepreneur, &b, None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(flag().await);
    let mut tx = t.pool().begin().await.unwrap();
    remove_participant(&mut tx, biz, ParticipantKind::Entrepreneur, &a)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(flag().await, "the other entrepreneur is still on it");
    let mut tx = t.pool().begin().await.unwrap();
    assert!(
        remove_participant(&mut tx, biz, ParticipantKind::Entrepreneur, &b)
            .await
            .unwrap()
    );
    assert!(
        !remove_participant(&mut tx, biz, ParticipantKind::Entrepreneur, &b)
            .await
            .unwrap(),
        "removing twice removes once"
    );
    tx.commit().await.unwrap();
    assert!(!flag().await);
    // A bad id and an unknown business are refused.
    let mut tx = t.pool().begin().await.unwrap();
    assert!(matches!(
        add_participant(&mut tx, biz, ParticipantKind::Agent, "", None).await,
        Err(threads::ThreadError::BadParticipant)
    ));
    drop(tx);
    let mut tx = t.pool().begin().await.unwrap();
    assert!(matches!(
        add_participant(
            &mut tx,
            Uuid::new_v4(),
            ParticipantKind::Agent,
            "scout",
            None
        )
        .await,
        Err(threads::ThreadError::UnknownBusiness)
    ));
}

// ---- the tabs ------------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn tabs_partition() {
    let t = Harness::new().await;
    let pool = t.pool();
    let needs = business(pool, "Needs", Some("27825550121")).await;
    let agents = business(pool, "Agents", Some("27825550122")).await;
    let ent = business(pool, "Ent", Some("27825550123")).await;
    let quiet = business(pool, "Quiet", Some("27825550124")).await;
    let both = business(pool, "NeedsAndEnt", Some("27825550125")).await;
    for b in [needs, agents, ent, quiet, both] {
        index(pool, inbound(b, "Hi")).await;
    }
    let mut tx = pool.begin().await.unwrap();
    set_needs_you(&mut tx, needs, true).await.unwrap();
    set_needs_you(&mut tx, both, true).await.unwrap();
    add_participant(&mut tx, ent, ParticipantKind::Entrepreneur, "e1", None)
        .await
        .unwrap();
    add_participant(&mut tx, both, ParticipantKind::Entrepreneur, "e1", None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    sqlx::query(
        "UPDATE ss_threads SET last_heard_at = now() - interval '4 days' WHERE business_id = $1",
    )
    .bind(quiet)
    .execute(&t.app.db.owner)
    .await
    .unwrap();

    let mut seen: Vec<String> = Vec::new();
    for (tab, want) in [
        ("needs_you", vec![needs, both]),
        ("agents", vec![agents]),
        ("entrepreneurs", vec![ent]),
        ("quiet", vec![quiet]),
    ] {
        let page = t.tab(tab).await;
        let mut got = ids(&page);
        got.sort();
        let mut want: Vec<String> = want.iter().map(Uuid::to_string).collect();
        want.sort();
        assert_eq!(got, want, "{tab}");
        seen.extend(got);
    }
    // Every thread is in exactly one tab, and the counts say so.
    seen.sort();
    seen.dedup();
    assert_eq!(seen.len(), 5);
    let counts = t.tab("agents").await["counts"].clone();
    assert_eq!(
        counts,
        json!({"needsYou": 2, "agents": 1, "entrepreneurs": 1, "quiet": 1})
    );
    let total: i64 = counts
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_i64().unwrap())
        .sum();
    let threads: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_threads")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(total, threads);

    // A thread leaves Needs you when an admin replies (and lands in the tab it belongs to).
    index(pool, outbound(needs, SenderKind::Admin, "Here now")).await;
    let after = t.tab("needs_you").await;
    assert_eq!(ids(&after), vec![both.to_string()]);
    assert_eq!(
        after["counts"],
        json!({"needsYou": 1, "agents": 2, "entrepreneurs": 1, "quiet": 1})
    );
    assert!(ids(&t.tab("agents").await).contains(&needs.to_string()));
    // An agent's reply does not take a thread out of Needs you.
    index(pool, outbound(both, SenderKind::Agent, "Noted")).await;
    assert_eq!(ids(&t.tab("needs_you").await), vec![both.to_string()]);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn quiet_uses_the_clock() {
    let allowed = TestClockAllowed::check(Some("dev"), Some("1"))
        .expect("allowed on dev")
        .expect("requested");
    // The clock runs 71 hours ahead: not quiet yet. 73 hours: quiet.
    for (hours, quiet_now) in [(0_i64, false), (71, false), (73, true)] {
        let clock: Arc<dyn Clock> = Arc::new(OffsetClock::new(allowed, hours * 3600));
        let t = Harness::with_clock(clock).await;
        let silent = business(t.pool(), "Silent", Some("27825550131")).await;
        index(t.pool(), outbound(silent, SenderKind::Agent, "Offer")).await;
        let page = t.tab("quiet").await;
        assert_eq!(
            ids(&page).contains(&silent.to_string()),
            quiet_now,
            "{hours} hours ahead: {page}"
        );
        assert_eq!(page["counts"]["quiet"], i64::from(quiet_now));
        assert_eq!(page["counts"]["agents"], i64::from(!quiet_now));
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn quiet_counts_from_the_owners_last_word_not_our_last_message() {
    let allowed = TestClockAllowed::check(Some("canary"), Some("1"))
        .unwrap()
        .unwrap();
    let t = Harness::with_clock(Arc::new(OffsetClock::new(allowed, 73 * 3600))).await;
    let biz = business(t.pool(), "Talked", Some("27825550132")).await;
    index(t.pool(), inbound(biz, "Hello")).await;
    // We keep writing, the owner does not: still quiet by the owner's silence.
    index(t.pool(), outbound(biz, SenderKind::Agent, "Reply")).await;
    index(t.pool(), outbound(biz, SenderKind::Agent, "Follow up")).await;
    assert_eq!(ids(&t.tab("quiet").await), vec![biz.to_string()]);
    // The owner writes again: heard from now, so no longer quiet (the clock is 73 hours ahead of
    // the message, which is the time the database stamped, so it is quiet by that clock again;
    // check the stored time moved instead).
    let before: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT last_heard_at FROM ss_threads WHERE business_id = $1")
            .bind(biz)
            .fetch_one(t.pool())
            .await
            .unwrap();
    index(t.pool(), inbound(biz, "Still here")).await;
    let after: chrono::DateTime<chrono::Utc> =
        sqlx::query_scalar("SELECT last_heard_at FROM ss_threads WHERE business_id = $1")
            .bind(biz)
            .fetch_one(t.pool())
            .await
            .unwrap();
    assert!(after > before);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_quiet_hours_come_from_the_setting_when_it_exists() {
    let t = Harness::new().await;
    // Until the settings registry holds the key (P2-T30) the default is used; when it does, a
    // stored value wins. Either way a number of hours comes back.
    let hours = threads::quiet_after_hours(t.pool()).await.unwrap();
    assert!((1..=720).contains(&hours), "{hours}");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn keyset_five_at_one_instant() {
    let t = Harness::new().await;
    let pool = t.pool();
    let mut made: Vec<String> = Vec::new();
    for i in 0..5 {
        let b = business(pool, &format!("Same instant {i}"), None).await;
        index(pool, inbound(b, &format!("Message {i}"))).await;
        made.push(b.to_string());
    }
    // Five threads, one instant; and five messages in one thread, one instant.
    sqlx::query("UPDATE ss_threads SET last_message_at = '2026-12-01T10:00:00Z'")
        .execute(&t.app.db.owner)
        .await
        .unwrap();
    let one = business(pool, "One thread", None).await;
    for i in 0..5 {
        index(pool, inbound(one, &format!("Same {i}"))).await;
    }
    sqlx::query(
        "UPDATE ss_messages SET created_at = '2026-12-01T10:00:00Z' WHERE business_id = $1",
    )
    .bind(one)
    .execute(&t.app.db.owner)
    .await
    .unwrap();

    // Threads, pages of two: never repeat, never skip.
    let mut got: Vec<String> = Vec::new();
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let uri = match &cursor {
            Some(c) => format!("/api/ss/threads?tab=agents&limit=2&cursor={c}"),
            None => "/api/ss/threads?tab=agents&limit=2".to_owned(),
        };
        let r = t.admin.get(&uri).await;
        assert_eq!(r.status(), 200, "{}", r.text());
        let page = r.json();
        let page_ids: Vec<String> = ids(&page)
            .into_iter()
            .filter(|id| made.contains(id))
            .collect();
        assert!(page["rows"].as_array().unwrap().len() <= 2);
        got.extend(page_ids);
        pages += 1;
        match page["nextCursor"].as_str() {
            Some(next) => cursor = Some(next.to_owned()),
            None => break,
        }
        assert!(pages < 10, "the pages never end");
    }
    assert_eq!(got.len(), 5, "no repeats: {got:?}");
    let mut sorted = got.clone();
    sorted.sort();
    let mut want = made.clone();
    want.sort();
    assert_eq!(sorted, want, "no skips");

    // Messages of one thread, pages of two.
    let thread_id: Uuid = sqlx::query_scalar("SELECT id FROM ss_threads WHERE business_id = $1")
        .bind(one)
        .fetch_one(pool)
        .await
        .unwrap();
    let mut bodies: Vec<String> = Vec::new();
    let mut before: Option<String> = None;
    for _ in 0..10 {
        let uri = match &before {
            Some(b) => format!("/api/ss/threads/{thread_id}?limit=2&before={b}"),
            None => format!("/api/ss/threads/{thread_id}?limit=2"),
        };
        let page = t.admin.get(&uri).await.json();
        for m in page["messages"].as_array().unwrap() {
            bodies.push(m["body"].as_str().unwrap().to_owned());
        }
        match page["nextBefore"].as_str() {
            Some(b) => before = Some(b.to_owned()),
            None => break,
        }
    }
    bodies.sort();
    assert_eq!(
        bodies,
        vec!["Same 0", "Same 1", "Same 2", "Same 3", "Same 4"],
        "five messages at one instant, two per page: none repeated, none skipped"
    );
}

// ---- the routes ----------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn list_page_info_and_filters() {
    let t = Harness::new().await;
    let pool = t.pool();
    let campaign: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_campaigns (name, location, target, budget_cents, created_by) \
         VALUES ('Furniture', 'Soweto', 100, 0, $1) RETURNING id",
    )
    .bind(t.app.owner_admin.id)
    .fetch_one(&t.app.db.owner)
    .await
    .unwrap();
    let in_campaign = business(pool, "In campaign", Some("27825550141")).await;
    let outside = business(pool, "Outside", Some("27825550142")).await;
    sqlx::query("UPDATE ss_businesses SET campaign_id = $1 WHERE id = $2")
        .bind(campaign)
        .bind(in_campaign)
        .execute(&t.app.db.owner)
        .await
        .unwrap();
    index(pool, inbound(in_campaign, "Line one\n\n  line   two")).await;
    index(pool, inbound(outside, "Elsewhere")).await;

    let all = t.tab("agents").await;
    assert_eq!(all["rows"].as_array().unwrap().len(), 2);
    let filtered = t
        .admin
        .get(&format!("/api/ss/threads?tab=agents&campaign={campaign}"))
        .await
        .json();
    assert_eq!(ids(&filtered), vec![in_campaign.to_string()]);
    assert_eq!(
        filtered["counts"]["agents"], 1,
        "counts follow the campaign"
    );
    assert_eq!(filtered["rows"][0]["preview"], "Line one line two");
    assert_eq!(filtered["rows"][0]["business"], "In campaign");
    assert_eq!(filtered["rows"][0]["unanswered"], true);

    let thread_id = filtered["rows"][0]["id"].as_str().unwrap().to_owned();
    let info = t
        .admin
        .get(&format!("/api/ss/threads/{thread_id}/info"))
        .await;
    assert_eq!(info.status(), 200);
    let info = info.json();
    assert_eq!(info["business"], "In campaign");
    assert_eq!(info["campaign"]["name"], "Furniture");
    assert_eq!(info["waId"], "27825550141");
    assert_eq!(info["participants"], json!([]));

    // Bad input is a plain 400 or 404, never a 500.
    assert_eq!(t.admin.get("/api/ss/threads?tab=nope").await.status(), 400);
    assert_eq!(
        t.admin.get("/api/ss/threads?campaign=x").await.status(),
        400
    );
    assert_eq!(t.admin.get("/api/ss/threads?cursor=x").await.status(), 400);
    assert_eq!(t.admin.get("/api/ss/threads/not-an-id").await.status(), 404);
    assert_eq!(
        t.admin
            .get(&format!("/api/ss/threads/{}", Uuid::new_v4()))
            .await
            .status(),
        404
    );
    assert_eq!(
        t.admin
            .get(&format!("/api/ss/threads/{}/info", Uuid::new_v4()))
            .await
            .status(),
        404
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn only_roles_that_see_the_pipeline_read_threads() {
    let t = Harness::new().await;
    let biz = business(t.pool(), "Guarded", Some("27825550151")).await;
    index(t.pool(), inbound(biz, "Hi")).await;
    let thread_id: Uuid = sqlx::query_scalar("SELECT id FROM ss_threads")
        .fetch_one(t.pool())
        .await
        .unwrap();
    let urls = [
        "/api/ss/threads".to_owned(),
        format!("/api/ss/threads/{thread_id}"),
        format!("/api/ss/threads/{thread_id}/info"),
    ];
    for (role, status) in [(Role::RunTheDay, 200), (Role::SeeMoney, 403)] {
        let admin = t.app.admin(role).await;
        let extra = router(&t.app.db, Arc::new(SystemClock));
        let client = t.app.as_admin_with(&admin, extra);
        for url in &urls {
            assert_eq!(client.get(url).await.status(), status, "{role:?} {url}");
        }
    }
    // No sign-in at all: 401.
    let stranger = t
        .app
        .anonymous_with(router(&t.app.db, Arc::new(SystemClock)));
    for url in &urls {
        assert_eq!(stranger.get(url).await.status(), 401, "{url}");
    }
}

// ---- cost ----------------------------------------------------------------------------------

fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

/// EXPLAIN (ANALYZE, BUFFERS) a statement three times (cache warm) and return the last time.
async fn explain(pool: &PgPool, name: &str, statement: &str, limit_ms: f64) -> f64 {
    let mut plan = String::new();
    for _ in 0..3 {
        let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {statement}"
        )))
        .fetch_all(pool)
        .await
        .expect("explain");
        plan = lines.join("\n");
    }
    eprintln!("---- {name}\n{plan}\n");
    let ms = execution_ms(&plan);
    assert!(ms < limit_ms, "{name} took {ms} ms:\n{plan}");
    ms
}

/// Best of three wall-clock timings of an async call, in milliseconds.
macro_rules! best_of_three_ms {
    ($call:expr) => {{
        let mut best = f64::MAX;
        for _ in 0..3 {
            let started = std::time::Instant::now();
            let _ = $call.await;
            best = best.min(started.elapsed().as_secs_f64() * 1000.0);
        }
        best
    }};
}

/// (threads, messages): ten times launch with `SS_SCALE=full`, a small database otherwise.
fn scale() -> (i64, i64) {
    if std::env::var("SS_SCALE").as_deref() == Ok("full") {
        (300_000, 3_000_000)
    } else {
        (3_000, 30_000)
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn threads_explain_at_scale() {
    let db = TestDb::new().await;
    let (n_threads, n_messages) = scale();
    let leads = db.seed_leads(n_threads).await;
    let seeded = db.seed_messages(n_threads, n_messages).await;
    eprintln!(
        "seeded {} businesses in {:?}, {} messages in {:?}",
        leads.rows, leads.elapsed, seeded.rows, seeded.elapsed
    );
    // The seeder leaves every thread "heard now" and none with an entrepreneur: spread them like
    // a working inbox (about half quiet, 2% with an entrepreneur).
    sqlx::query(
        "UPDATE ss_threads SET \
             last_heard_at = last_message_at - (abs(hashtext(id::text)) % 200) * interval '1 hour', \
             with_entrepreneur = abs(hashtext(id::text)) % 50 = 1",
    )
    .execute(&db.owner)
    .await
    .unwrap();
    sqlx::query("ANALYZE ss_threads")
        .execute(&db.owner)
        .await
        .unwrap();

    let cutoff = chrono::Utc::now() - chrono::Duration::hours(72);
    let pool = &db.app;
    let mut list_ms = Vec::new();
    for tab in threads::Tab::ALL {
        let ms = best_of_three_ms!(threads::list_tab(pool, tab, cutoff, None, None, 50));
        eprintln!("list first page, tab {}: {ms:.2} ms", tab.as_str());
        list_ms.push(ms);
    }
    let counts_ms = best_of_three_ms!(threads::tab_counts(pool, cutoff, None));
    let counts = threads::tab_counts(pool, cutoff, None).await.unwrap();
    eprintln!("tab counts {counts:?}: {counts_ms:.2} ms");
    assert_eq!(
        counts.iter().sum::<i64>(),
        n_threads,
        "the tabs partition the threads"
    );

    // A deep page: the cursor of the 50th row.
    let (_, next) = threads::list_tab(pool, threads::Tab::Agents, cutoff, None, None, 50)
        .await
        .unwrap();
    let deep_ms = best_of_three_ms!(threads::list_tab(
        pool,
        threads::Tab::Agents,
        cutoff,
        None,
        next,
        50
    ));
    eprintln!("list second page: {deep_ms:.2} ms");

    // One thread, newest page, as an admin reads it.
    let thread_id: Uuid =
        sqlx::query_scalar("SELECT id FROM ss_threads ORDER BY last_message_at DESC LIMIT 1")
            .fetch_one(&db.owner)
            .await
            .unwrap();
    let page_ms = best_of_three_ms!(threads::view_thread(
        pool,
        &Viewer::Admin,
        ThreadKey::Id(thread_id),
        None,
        None
    ));
    eprintln!("thread page (admin): {page_ms:.2} ms");
    {
        let mut conn = pool.acquire().await.unwrap();
        let loaded_ms =
            best_of_three_ms!(threads::load_thread(&mut conn, ThreadKey::Id(thread_id)));
        let messages_ms = best_of_three_ms!(threads::load_messages(&mut conn, thread_id, None, 30));
        let acquire_ms = best_of_three_ms!(pool.acquire());
        eprintln!(
            "thread page parts: load_thread {loaded_ms:.2} ms, load_messages {messages_ms:.2} ms, acquire {acquire_ms:.2} ms"
        );
    }
    explain(
        pool,
        "thread header",
        &format!(
            "SELECT t.id, b.name, c.name FROM ss_threads t JOIN ss_businesses b ON b.id = t.business_id \
             LEFT JOIN ss_campaigns c ON c.id = b.campaign_id WHERE t.id = '{thread_id}'"
        ),
        30.0,
    )
    .await;
    explain(
        pool,
        "thread participants",
        &format!("SELECT participant_kind, participant_id FROM ss_thread_participants WHERE thread_id = '{thread_id}'"),
        30.0,
    )
    .await;
    explain(
        pool,
        "list second page, Agents",
        "SELECT t.id, b.name, m.body FROM ss_threads t JOIN ss_businesses b ON b.id = t.business_id \
         LEFT JOIN LATERAL (SELECT body FROM ss_messages WHERE thread_id = t.id \
                            ORDER BY created_at DESC, id DESC LIMIT 1) m ON true \
         WHERE NOT t.needs_you AND NOT t.with_entrepreneur \
           AND t.last_heard_at > now() - interval '72 hours' \
           AND (t.last_message_at, t.id) < (now() - interval '2 days', '00000000-0000-0000-0000-000000000000') \
         ORDER BY t.last_message_at DESC, t.id DESC LIMIT 51",
        100.0,
    )
    .await;

    // The plans behind those numbers.
    explain(
        pool,
        "thread page messages",
        &format!(
            "SELECT id, direction, body, created_at FROM ss_messages WHERE thread_id = '{thread_id}' \
             ORDER BY created_at DESC, id DESC LIMIT 31"
        ),
        30.0,
    )
    .await;
    explain(
        pool,
        "list first page, Needs you",
        "SELECT t.id, b.name, m.body FROM ss_threads t JOIN ss_businesses b ON b.id = t.business_id \
         LEFT JOIN LATERAL (SELECT body FROM ss_messages WHERE thread_id = t.id \
                            ORDER BY created_at DESC, id DESC LIMIT 1) m ON true \
         WHERE t.needs_you ORDER BY t.last_message_at DESC, t.id DESC LIMIT 51",
        100.0,
    )
    .await;
    explain(
        pool,
        "list first page, Agents",
        "SELECT t.id, b.name, m.body FROM ss_threads t JOIN ss_businesses b ON b.id = t.business_id \
         LEFT JOIN LATERAL (SELECT body FROM ss_messages WHERE thread_id = t.id \
                            ORDER BY created_at DESC, id DESC LIMIT 1) m ON true \
         WHERE NOT t.needs_you AND NOT t.with_entrepreneur \
           AND t.last_heard_at > now() - interval '72 hours' \
         ORDER BY t.last_message_at DESC, t.id DESC LIMIT 51",
        100.0,
    )
    .await;
    explain(
        pool,
        "tab counts, one grouped query",
        "SELECT count(*) FILTER (WHERE needs_you), \
                count(*) FILTER (WHERE NOT needs_you AND with_entrepreneur), \
                count(*) FILTER (WHERE NOT needs_you AND NOT with_entrepreneur \
                                 AND last_heard_at <= now() - interval '72 hours'), \
                count(*) FILTER (WHERE NOT needs_you AND NOT with_entrepreneur \
                                 AND last_heard_at > now() - interval '72 hours') \
         FROM ss_threads",
        200.0,
    )
    .await;

    eprintln!(
        "TIMES at {n_threads} threads / {n_messages} messages: list {list_ms:.1?} ms, \
         second page {deep_ms:.2} ms, counts {counts_ms:.2} ms, thread page {page_ms:.2} ms"
    );
    for ms in &list_ms {
        assert!(*ms < 100.0, "a list page took {ms} ms");
    }
    assert!(page_ms < 30.0, "the thread page took {page_ms} ms");
    assert!(counts_ms < 200.0, "the counts took {counts_ms} ms");
}
