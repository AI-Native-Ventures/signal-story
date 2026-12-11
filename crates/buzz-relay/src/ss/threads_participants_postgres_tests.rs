//! Postgres-backed proofs for the participants of a thread (P2-T25): who is on it, what the index
//! keeps up, and what migration 1140 backfills.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only`. Run locally with `BUZZ_TEST_DATABASE_URL` set and
//! `--run-ignored all`.

use sqlx::PgPool;
use uuid::Uuid;

use super::messages_index::{IndexMsg, SenderKind};
use super::threads::{self, add_participant, remove_participant, ParticipantKind};
use super::threads_postgres_tests::{business, ids, inbound, index, outbound, Harness};

// ---- the flag follows the rows -------------------------------------------------------------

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

// ---- the index keeps the participants table ------------------------------------------------

async fn participants(pool: &PgPool, biz: Uuid) -> Vec<(String, String, bool)> {
    sqlx::query_as(
        "SELECT p.participant_kind, p.participant_id, p.removed_at IS NOT NULL \
         FROM ss_thread_participants p JOIN ss_threads t ON t.id = p.thread_id \
         WHERE t.business_id = $1 ORDER BY 1, 2",
    )
    .bind(biz)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn last_heard(pool: &PgPool, biz: Uuid) -> chrono::DateTime<chrono::Utc> {
    sqlx::query_scalar("SELECT last_heard_at FROM ss_threads WHERE business_id = $1")
        .bind(biz)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn from_agent(business: Uuid, slug: &str, body: &str) -> IndexMsg {
    let mut msg = outbound(business, SenderKind::Agent, body);
    msg.sender_id = Some(slug.to_owned());
    msg
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_agent_gets_a_participant_row_on_first_work() {
    let t = Harness::new().await;
    let biz = business(t.pool(), "Agents Work Here", Some("27825550134")).await;
    // The owner writes first: nobody has worked on the thread yet.
    index(t.pool(), inbound(biz, "Hello")).await;
    assert!(participants(t.pool(), biz).await.is_empty());
    // The messenger answers: one agent row. A second answer changes nothing.
    index(t.pool(), from_agent(biz, "messenger", "Hi")).await;
    index(t.pool(), from_agent(biz, "messenger", "Hi again")).await;
    // Another agent works the same thread.
    index(t.pool(), from_agent(biz, "success", "Welcome")).await;
    assert_eq!(
        participants(t.pool(), biz).await,
        vec![
            ("agent".to_owned(), "messenger".to_owned(), false),
            ("agent".to_owned(), "success".to_owned(), false),
        ]
    );
    // An agent message with no slug, an admin and the system add nobody.
    index(t.pool(), outbound(biz, SenderKind::Agent, "No slug")).await;
    index(t.pool(), outbound(biz, SenderKind::Admin, "From a person")).await;
    index(t.pool(), outbound(biz, SenderKind::System, "A receipt")).await;
    assert_eq!(participants(t.pool(), biz).await.len(), 2);
    // A message indexed before (a replayed webhook) is a no-op for participants too.
    let id = Uuid::new_v4();
    let mut once = from_agent(biz, "scout", "Replay me");
    once.whatsapp_message_id = Some(id);
    index(t.pool(), once.clone()).await;
    let again = index(t.pool(), once).await;
    assert!(!again.created);
    assert_eq!(participants(t.pool(), biz).await.len(), 3);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_entrepreneur_is_never_added_by_indexing() {
    let t = Harness::new().await;
    let biz = business(t.pool(), "Not Yours Yet", Some("27825550135")).await;
    let entrepreneur = Uuid::new_v4();
    // An entrepreneur writes (even one who was never assigned): the message is indexed and the
    // thread answered, but the participant row, which grants access, is not made.
    let mut msg = outbound(biz, SenderKind::Entrepreneur, "Hello from me");
    msg.sender_id = Some(entrepreneur.to_string());
    index(t.pool(), msg).await;
    assert!(participants(t.pool(), biz).await.is_empty());
    let flagged: bool =
        sqlx::query_scalar("SELECT with_entrepreneur FROM ss_threads WHERE business_id = $1")
            .bind(biz)
            .fetch_one(t.pool())
            .await
            .unwrap();
    assert!(!flagged);
    // So the same entrepreneur still cannot read the thread: no row, no access, 404.
    let r = t.as_entrepreneur(entrepreneur, biz).await;
    assert_eq!(r.status(), 404, "{}", r.text());
    // An agent's row never opens the thread to an entrepreneur either.
    index(t.pool(), from_agent(biz, "messenger", "Hi")).await;
    let r = t.as_entrepreneur(entrepreneur, biz).await;
    assert_eq!(r.status(), 404, "{}", r.text());
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_agent_taken_off_a_thread_stays_off() {
    let t = Harness::new().await;
    let biz = business(t.pool(), "Taken Off", Some("27825550136")).await;
    index(t.pool(), from_agent(biz, "messenger", "Hi")).await;
    let mut tx = t.pool().begin().await.unwrap();
    assert!(
        remove_participant(&mut tx, biz, ParticipantKind::Agent, "messenger")
            .await
            .unwrap()
    );
    tx.commit().await.unwrap();
    // The agent works again: indexing does not undo a removal.
    index(t.pool(), from_agent(biz, "messenger", "Back again")).await;
    assert_eq!(
        participants(t.pool(), biz).await,
        vec![("agent".to_owned(), "messenger".to_owned(), true)]
    );
}

// ---- migration 1140 backfills the threads that exist -----------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn migration_1140_backfills_existing_threads() {
    let t = Harness::new().await;
    let owner = &t.app.db.owner;
    // Three threads: the owner wrote 5 days ago and we answered since; the owner never wrote; an
    // entrepreneur is on one.
    let talked = business(t.pool(), "Talked", Some("27825550137")).await;
    let silent = business(t.pool(), "Silent", Some("27825550138")).await;
    let with_e = business(t.pool(), "With Entrepreneur", Some("27825550139")).await;
    index(t.pool(), inbound(talked, "Hello")).await;
    index(t.pool(), outbound(talked, SenderKind::Agent, "Reply")).await;
    index(t.pool(), outbound(silent, SenderKind::Agent, "Offer")).await;
    index(t.pool(), outbound(with_e, SenderKind::Agent, "Offer")).await;
    let mut tx = t.pool().begin().await.unwrap();
    add_participant(&mut tx, with_e, ParticipantKind::Entrepreneur, "e1", None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Make the rows look like they did before the migration: five days old messages, the new
    // columns holding what the column defaults gave them.
    sqlx::query("UPDATE ss_messages SET created_at = created_at - interval '5 days'")
        .execute(owner)
        .await
        .unwrap();
    sqlx::query("UPDATE ss_threads SET created_at = now() - interval '6 days'")
        .execute(owner)
        .await
        .unwrap();
    sqlx::query("UPDATE ss_threads SET last_heard_at = now(), with_entrepreneur = false")
        .execute(owner)
        .await
        .unwrap();

    // Run the backfill statements of the migration file itself.
    let migration = include_str!("../../../../migrations/1140_ss_threads_tabs.sql");
    let from = migration
        .find("UPDATE ss_threads SET last_heard_at = created_at;")
        .expect("the backfill is in the migration");
    let to = migration
        .find("CREATE INDEX ss_threads_with_entrepreneur_idx")
        .expect("the indexes follow the backfill");
    sqlx::raw_sql(sqlx::AssertSqlSafe(migration[from..to].to_owned()))
        .execute(owner)
        .await
        .expect("the backfill runs");

    let now = chrono::Utc::now();
    // The owner's last word was 5 days ago.
    let age = now - last_heard(owner, talked).await;
    assert!(
        age > chrono::Duration::days(4) && age < chrono::Duration::days(6),
        "{age}"
    );
    // The silent owner's thread dates from when it began, 6 days ago, not from the migration.
    let age = now - last_heard(owner, silent).await;
    assert!(
        age > chrono::Duration::days(5) && age < chrono::Duration::days(7),
        "{age}"
    );
    let flags: Vec<(Uuid, bool)> =
        sqlx::query_as("SELECT business_id, with_entrepreneur FROM ss_threads ORDER BY 2, 1")
            .fetch_all(owner)
            .await
            .unwrap();
    assert_eq!(flags.iter().filter(|(_, f)| *f).count(), 1);
    assert!(flags.contains(&(with_e, true)));
    // With the real cutoff, the two old threads are Quiet and the entrepreneur's is not.
    let quiet = t.tab("quiet").await;
    let quiet_ids = ids(&quiet);
    assert!(quiet_ids.contains(&talked.to_string()), "{quiet}");
    assert!(quiet_ids.contains(&silent.to_string()), "{quiet}");
    assert!(!quiet_ids.contains(&with_e.to_string()), "{quiet}");
}
