//! Postgres-backed proofs for the inbox read model and its projector (Task 19).
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name ends in `postgres_tests`). The projector runs as
//! the restricted `ss_app` role, the way the deployed relay does.

use std::time::{Duration, Instant};

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use sqlx::FromRow;
use uuid::Uuid;

use crate::ss::p6::inbox::projector::{run_batch, ProjectorError};
use crate::ss::p6::inbox::source::{ask_id, thread_id, FakeSource};
use crate::ss::p6::inbox::{InboxSource, SourceError, SourceEvent, ThreadMeta, With};
use crate::ss::test_support::TestDb;

fn at(minutes: i64) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 1, 8, 0, 0).unwrap() + chrono::Duration::minutes(minutes)
}

fn meta(n: i64) -> ThreadMeta {
    ThreadMeta {
        thread_id: thread_id(n),
        channel_slug: "previews".to_owned(),
        business_id: None,
        title: format!("Thread {n}"),
        with: Some(With::SignalStory),
    }
}

#[derive(Debug, FromRow, PartialEq)]
struct Row {
    channel_slug: String,
    state: String,
    ask_id: Option<Uuid>,
    ask_kind: Option<String>,
    waiting_since: Option<DateTime<Utc>>,
    last_author: String,
    last_preview: String,
    last_at: DateTime<Utc>,
    resolved_at: Option<DateTime<Utc>>,
    resolved_by: Option<String>,
}

async fn row(t: &TestDb, n: i64) -> Row {
    sqlx::query_as(
        "SELECT channel_slug, state, ask_id, ask_kind, waiting_since, last_author, last_preview, \
                last_at, resolved_at, resolved_by \
         FROM ss_inbox_threads WHERE thread_id = $1",
    )
    .bind(thread_id(n))
    .fetch_one(&t.owner)
    .await
    .expect("the thread has an inbox row")
}

async fn inbox_rows(t: &TestDb) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM ss_inbox_threads")
        .fetch_one(&t.owner)
        .await
        .unwrap()
}

async fn checkpoint(t: &TestDb) -> i64 {
    sqlx::query_scalar("SELECT COALESCE(max(last_seq), 0) FROM ss_inbox_checkpoint")
        .fetch_one(&t.owner)
        .await
        .unwrap()
}

/// One hash of every row, in thread order: two inboxes with the same digest hold the same rows.
async fn inbox_digest(t: &TestDb) -> String {
    sqlx::query_scalar(
        "SELECT COALESCE(md5(string_agg(row_to_json(x)::text, '|' ORDER BY thread_id)), '') \
         FROM ss_inbox_threads x",
    )
    .fetch_one(&t.owner)
    .await
    .unwrap()
}

async fn reset_checkpoint(t: &TestDb, seq: i64) {
    sqlx::query("UPDATE ss_inbox_checkpoint SET last_seq = $1")
        .bind(seq)
        .execute(&t.owner)
        .await
        .unwrap();
}

/// Everything that can happen to a thread, for twenty threads, in an order a real source would
/// give it: messages, an ask opening and resolving, a move, a second ask, and (for every fourth
/// thread) a late resolution of the first ask after the second opened.
fn lifecycle() -> Vec<SourceEvent> {
    let mut events = Vec::new();
    let mut seq = 0;
    let mut push = |make: &dyn Fn(i64) -> SourceEvent| {
        seq += 1;
        events.push(make(seq));
    };
    for n in 1..=20 {
        let minute = n * 10;
        push(&|seq| SourceEvent::MessagePosted {
            seq,
            thread: meta(n),
            author: "client".to_owned(),
            text: format!("Hello from {n}"),
            at: at(minute),
        });
        push(&|seq| SourceEvent::AskOpened {
            seq,
            thread: meta(n),
            ask_id: ask_id(n),
            ask_kind: "daily_list".to_owned(),
            author: "agent:scout".to_owned(),
            text: format!("Approve {n}"),
            at: at(minute + 1),
        });
        push(&|seq| SourceEvent::MessagePosted {
            seq,
            thread: meta(n),
            author: "agent:support".to_owned(),
            text: format!("Still waiting on {n}"),
            at: at(minute + 2),
        });
        push(&|seq| SourceEvent::AskResolved {
            seq,
            thread_id: thread_id(n),
            ask_id: ask_id(n),
            resolved_by: "person:ada".to_owned(),
            at: at(minute + 3),
        });
        push(&|seq| SourceEvent::ThreadMoved {
            seq,
            thread_id: thread_id(n),
            channel_slug: "money".to_owned(),
        });
        if n % 2 == 0 {
            push(&|seq| SourceEvent::AskOpened {
                seq,
                thread: meta(n),
                ask_id: ask_id(1000 + n),
                ask_kind: "refund".to_owned(),
                author: "agent:bookkeeper".to_owned(),
                text: format!("Refund {n}"),
                at: at(minute + 4),
            });
        }
        if n % 4 == 0 {
            // A late, repeated resolution of the first ask: the second ask must stay open.
            push(&|seq| SourceEvent::AskResolved {
                seq,
                thread_id: thread_id(n),
                ask_id: ask_id(n),
                resolved_by: "system".to_owned(),
                at: at(minute + 5),
            });
        }
    }
    events
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn replay_is_idempotent() {
    let t = TestDb::new().await;
    let src = FakeSource::with(100);
    run_batch(&t.app, &src, 500).await.unwrap();
    let a = inbox_digest(&t).await;
    assert_eq!(inbox_rows(&t).await, 100);
    reset_checkpoint(&t, 0).await;
    assert_eq!(run_batch(&t.app, &src, 500).await.unwrap(), 100);
    assert_eq!(inbox_digest(&t).await, a);
    assert_eq!(checkpoint(&t).await, 100);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn replay_of_a_full_history_gives_the_same_rows_in_one_batch_or_many() {
    let t = TestDb::new().await;
    let src = FakeSource::from_events(lifecycle());
    let total = i64::try_from(lifecycle().len()).unwrap();
    run_batch(&t.app, &src, 500).await.unwrap();
    let whole = inbox_digest(&t).await;

    // The end state is what the history says: even threads wait on their refund, odd ones are
    // done, and every one is in `money`.
    let odd = row(&t, 3).await;
    assert_eq!(
        (
            odd.state.as_str(),
            odd.channel_slug.as_str(),
            odd.resolved_by.as_deref()
        ),
        ("quiet", "money", Some("person:ada"))
    );
    assert_eq!(odd.resolved_at, Some(at(33)));
    let even = row(&t, 4).await;
    assert_eq!(
        (
            even.state.as_str(),
            even.ask_kind.as_deref(),
            even.resolved_at
        ),
        ("waiting", Some("refund"), None)
    );
    assert_eq!(even.ask_id, Some(ask_id(1004)));
    assert_eq!(even.waiting_since, Some(at(44)));

    // Replay on top of the finished table, then again in small batches from nothing.
    reset_checkpoint(&t, 0).await;
    run_batch(&t.app, &src, 500).await.unwrap();
    assert_eq!(inbox_digest(&t).await, whole);

    sqlx::query("TRUNCATE ss_inbox_threads, ss_inbox_follows, ss_inbox_checkpoint")
        .execute(&t.owner)
        .await
        .unwrap();
    let mut applied = 0;
    loop {
        let n = run_batch(&t.app, &src, 7).await.unwrap();
        if n == 0 {
            break;
        }
        assert!(n <= 7);
        applied += n as i64;
    }
    assert_eq!(applied, total);
    assert_eq!(inbox_digest(&t).await, whole);
    assert_eq!(checkpoint(&t).await, total);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn crash_mid_batch_loses_nothing_and_skips_nothing() {
    let t = TestDb::new().await;
    let src = FakeSource::with(100).fail_at(57);
    let err = run_batch(&t.app, &src, 500).await.unwrap_err();
    assert!(
        matches!(err, ProjectorError::BadEvent { seq: 57, .. }),
        "{err}"
    );
    // Events 1 to 56 were applied inside the batch and rolled back with the checkpoint.
    assert_eq!((inbox_rows(&t).await, checkpoint(&t).await), (0, 0));
    let src = FakeSource::with(100);
    assert_eq!(run_batch(&t.app, &src, 500).await.unwrap(), 100);
    assert_eq!((inbox_rows(&t).await, checkpoint(&t).await), (100, 100));
}

/// Fault injection after the rows are written: the checkpoint name is too long for its column, so
/// the last statement of the batch fails. The rows written before it must go too.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failure_after_the_rows_are_written_takes_the_rows_back_too() {
    let t = TestDb::new().await;
    let src = FakeSource::with(100).named(&"n".repeat(100));
    let err = run_batch(&t.app, &src, 500).await.unwrap_err();
    assert!(matches!(err, ProjectorError::Database(_)), "{err}");
    assert_eq!((inbox_rows(&t).await, checkpoint(&t).await), (0, 0));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_nul_character_in_a_message_does_not_stop_the_inbox() {
    let t = TestDb::new().await;
    let event = SourceEvent::MessagePosted {
        seq: 1,
        thread: meta(1),
        author: "cli\0ent".to_owned(),
        text: "hel\0lo".to_owned(),
        at: at(0),
    };
    assert_eq!(
        run_batch(&t.app, &FakeSource::from_events(vec![event]), 500)
            .await
            .unwrap(),
        1
    );
    let r = row(&t, 1).await;
    assert_eq!(
        (r.last_author.as_str(), r.last_preview.as_str()),
        ("client", "hello")
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_crash_after_some_batches_resumes_from_the_last_good_checkpoint() {
    let t = TestDb::new().await;
    let broken = FakeSource::with(100).fail_at(57);
    // Batches of 30: events 1 to 30 and 31 to 60. The second one contains event 57.
    assert_eq!(run_batch(&t.app, &broken, 30).await.unwrap(), 30);
    assert!(run_batch(&t.app, &broken, 30).await.is_err());
    assert_eq!((inbox_rows(&t).await, checkpoint(&t).await), (30, 30));
    let fixed = FakeSource::with(100);
    assert_eq!(run_batch(&t.app, &fixed, 500).await.unwrap(), 70);
    assert_eq!((inbox_rows(&t).await, checkpoint(&t).await), (100, 100));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn ask_open_then_resolved_moves_waiting_to_done_today() {
    let t = TestDb::new().await;
    let opened = SourceEvent::AskOpened {
        seq: 1,
        thread: meta(1),
        ask_id: ask_id(1),
        ask_kind: "daily_list".to_owned(),
        author: "agent:scout".to_owned(),
        text: "Approve today's list".to_owned(),
        at: at(0),
    };
    run_batch(&t.app, &FakeSource::from_events(vec![opened.clone()]), 500)
        .await
        .unwrap();
    let r = row(&t, 1).await;
    assert_eq!(r.state, "waiting");
    assert_eq!(r.waiting_since, Some(at(0)));
    assert_eq!(
        (r.ask_id, r.ask_kind.as_deref()),
        (Some(ask_id(1)), Some("daily_list"))
    );
    assert_eq!((r.resolved_at, r.resolved_by), (None, None));
    assert_eq!(
        (r.last_author.as_str(), r.last_preview.as_str()),
        ("agent:scout", "Approve today's list")
    );

    let resolved = SourceEvent::AskResolved {
        seq: 2,
        thread_id: thread_id(1),
        ask_id: ask_id(1),
        resolved_by: "person:ada".to_owned(),
        at: at(5),
    };
    run_batch(
        &t.app,
        &FakeSource::from_events(vec![opened, resolved]),
        500,
    )
    .await
    .unwrap();
    let r = row(&t, 1).await;
    assert_eq!(r.state, "quiet");
    assert_eq!(r.waiting_since, None);
    assert_eq!(r.resolved_at, Some(at(5)));
    assert_eq!(r.resolved_by.as_deref(), Some("person:ada"));
    // It is in done today: the resolved index finds it.
    let done: Vec<Uuid> = sqlx::query_scalar(
        "SELECT thread_id FROM ss_inbox_threads \
         WHERE resolved_at >= $1 AND resolved_at < $2 ORDER BY resolved_at DESC, thread_id DESC",
    )
    .bind(at(0))
    .bind(at(60 * 24))
    .fetch_all(&t.owner)
    .await
    .unwrap();
    assert_eq!(done, vec![thread_id(1)]);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_first_resolution_wins_and_a_stale_one_changes_nothing() {
    let t = TestDb::new().await;
    let open = |seq, ask, minute| SourceEvent::AskOpened {
        seq,
        thread: meta(1),
        ask_id: ask_id(ask),
        ask_kind: "daily_list".to_owned(),
        author: "agent:scout".to_owned(),
        text: format!("Ask {ask}"),
        at: at(minute),
    };
    let resolve = |seq, ask, by: &str, minute| SourceEvent::AskResolved {
        seq,
        thread_id: thread_id(1),
        ask_id: ask_id(ask),
        resolved_by: by.to_owned(),
        at: at(minute),
    };
    let events = vec![
        open(1, 1, 0),
        resolve(2, 1, "person:ada", 5),
        // A second resolution of the same ask (two admins, a retry): the first stays.
        resolve(3, 1, "system", 6),
        open(4, 2, 10),
        // A late resolution of the first ask while the second is open: nothing happens.
        resolve(5, 1, "system", 11),
    ];
    run_batch(&t.app, &FakeSource::from_events(events.clone()), 500)
        .await
        .unwrap();
    let r = row(&t, 1).await;
    assert_eq!(
        (r.state.as_str(), r.ask_id, r.waiting_since),
        ("waiting", Some(ask_id(2)), Some(at(10)))
    );
    assert_eq!((r.resolved_at, r.resolved_by), (None, None));

    // The same thread, history cut after the first two events: the first resolver is kept.
    let t2 = TestDb::new().await;
    run_batch(&t2.app, &FakeSource::from_events(events[..3].to_vec()), 500)
        .await
        .unwrap();
    let r = row(&t2, 1).await;
    assert_eq!(
        (r.resolved_by.as_deref(), r.resolved_at),
        (Some("person:ada"), Some(at(5)))
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_older_message_never_overwrites_a_newer_preview() {
    let t = TestDb::new().await;
    let message = |seq, minute, text: &str| SourceEvent::MessagePosted {
        seq,
        thread: meta(1),
        author: "client".to_owned(),
        text: text.to_owned(),
        at: at(minute),
    };
    run_batch(
        &t.app,
        &FakeSource::from_events(vec![
            message(1, 10, "newest"),
            message(2, 5, "older arrives late"),
        ]),
        500,
    )
    .await
    .unwrap();
    let r = row(&t, 1).await;
    assert_eq!((r.last_preview.as_str(), r.last_at), ("newest", at(10)));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_moved_thread_changes_channel_and_an_unknown_one_is_left_alone() {
    let t = TestDb::new().await;
    let events = vec![
        SourceEvent::MessagePosted {
            seq: 1,
            thread: meta(1),
            author: "client".to_owned(),
            text: "hi".to_owned(),
            at: at(0),
        },
        SourceEvent::ThreadMoved {
            seq: 2,
            thread_id: thread_id(1),
            channel_slug: "money".to_owned(),
        },
        SourceEvent::ThreadMoved {
            seq: 3,
            thread_id: thread_id(99),
            channel_slug: "money".to_owned(),
        },
    ];
    assert_eq!(
        run_batch(&t.app, &FakeSource::from_events(events), 500)
            .await
            .unwrap(),
        3
    );
    assert_eq!(row(&t, 1).await.channel_slug, "money");
    assert_eq!(inbox_rows(&t).await, 1);
    assert_eq!(checkpoint(&t).await, 3);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn preview_is_160_chars_cut_on_a_character_boundary() {
    let t = TestDb::new().await;
    let message = |seq, thread: i64, text: String| SourceEvent::MessagePosted {
        seq,
        thread: meta(thread),
        author: "client".to_owned(),
        text,
        at: at(seq),
    };
    let events = vec![
        message(1, 1, "é".repeat(200)),
        // Four-byte characters: a cut at a byte count would split one.
        message(2, 2, "😀".repeat(200)),
        message(3, 3, "line one\n\n   line two\tend".to_owned()),
        message(4, 4, "x".repeat(160)),
    ];
    run_batch(&t.app, &FakeSource::from_events(events), 500)
        .await
        .unwrap();
    assert_eq!(row(&t, 1).await.last_preview, "é".repeat(160));
    assert_eq!(row(&t, 2).await.last_preview, "😀".repeat(160));
    assert_eq!(row(&t, 3).await.last_preview, "line one line two end");
    assert_eq!(row(&t, 4).await.last_preview, "x".repeat(160));
    // The column agrees: 161 characters cannot be stored.
    let too_long = sqlx::query(
        "UPDATE ss_inbox_threads SET last_preview = repeat('é', 161) WHERE thread_id = $1",
    )
    .bind(thread_id(1))
    .execute(&t.owner)
    .await;
    assert!(too_long.is_err());
}

/// The source waits before it answers, so a second projector that starts meanwhile finds the lock taken.
struct SlowSource(FakeSource);

#[async_trait]
impl InboxSource for SlowSource {
    async fn events_since(&self, seq: i64, limit: usize) -> Result<Vec<SourceEvent>, SourceError> {
        tokio::time::sleep(Duration::from_millis(400)).await;
        self.0.events_since(seq, limit).await
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_projector_instances_apply_each_event_once() {
    let t = TestDb::new().await;
    let src = SlowSource(FakeSource::with(100));
    let (a, b) = tokio::join!(run_batch(&t.app, &src, 500), run_batch(&t.app, &src, 500));
    let mut applied = [a.unwrap(), b.unwrap()];
    applied.sort_unstable();
    // One ran; the other found the lock held and did nothing.
    assert_eq!(applied, [0, 100]);
    assert_eq!((inbox_rows(&t).await, checkpoint(&t).await), (100, 100));
    // Run again after both finished: nothing new.
    assert_eq!(run_batch(&t.app, &src, 500).await.unwrap(), 0);
    assert_eq!(inbox_rows(&t).await, 100);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn each_named_source_keeps_its_own_checkpoint() {
    let t = TestDb::new().await;
    run_batch(&t.app, &FakeSource::with(10), 500).await.unwrap();
    run_batch(&t.app, &FakeSource::with(20).named("other"), 500)
        .await
        .unwrap();
    let marks: Vec<(String, i64)> =
        sqlx::query_as("SELECT source, last_seq FROM ss_inbox_checkpoint ORDER BY source")
            .fetch_all(&t.owner)
            .await
            .unwrap();
    assert_eq!(
        marks,
        vec![("main".to_owned(), 10), ("other".to_owned(), 20)]
    );
}

/// A source that lies about its order or its size is refused, and the batch is rolled back.
struct Scripted(Vec<SourceEvent>);

#[async_trait]
impl InboxSource for Scripted {
    async fn events_since(&self, _: i64, _: usize) -> Result<Vec<SourceEvent>, SourceError> {
        Ok(self.0.clone())
    }
}

struct Failing;

#[async_trait]
impl InboxSource for Failing {
    async fn events_since(&self, _: i64, _: usize) -> Result<Vec<SourceEvent>, SourceError> {
        Err(SourceError("the threads database is down".to_owned()))
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_source_that_breaks_its_contract_or_fails_changes_nothing() {
    let t = TestDb::new().await;
    let events = FakeSource::with(10).events_since(0, 10).await.unwrap();

    // Out of order: seq 5 comes after seq 6.
    let mut shuffled = events.clone();
    shuffled.swap(4, 5);
    let err = run_batch(&t.app, &Scripted(shuffled), 500)
        .await
        .unwrap_err();
    assert!(matches!(err, ProjectorError::BadSource { .. }), "{err}");
    // A repeated seq.
    let mut repeated = events.clone();
    repeated[3] = repeated[2].clone();
    assert!(matches!(
        run_batch(&t.app, &Scripted(repeated), 500)
            .await
            .unwrap_err(),
        ProjectorError::BadSource { .. }
    ));
    // More than was asked for.
    assert!(matches!(
        run_batch(&t.app, &Scripted(events.clone()), 5)
            .await
            .unwrap_err(),
        ProjectorError::BadSource { .. }
    ));
    // The source itself fails.
    assert!(matches!(
        run_batch(&t.app, &Failing, 500).await.unwrap_err(),
        ProjectorError::Source(_)
    ));
    assert_eq!((inbox_rows(&t).await, checkpoint(&t).await), (0, 0));
    // A limit of zero reads nothing.
    assert_eq!(
        run_batch(&t.app, &FakeSource::with(10), 0).await.unwrap(),
        0
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_table_itself_refuses_a_waiting_row_that_is_not_waiting_for_anything() {
    let t = TestDb::new().await;
    let insert = |state: &'static str,
                  since: &'static str,
                  ask: &'static str,
                  resolved: &'static str| {
        let t = &t;
        async move {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "INSERT INTO ss_inbox_threads (thread_id, channel_slug, title, state, waiting_since, ask_id, \
                     resolved_at, last_author, last_preview, last_at) \
                 VALUES (gen_random_uuid(), 'today', 't', '{state}', {since}, {ask}, {resolved}, 'a', '', now())"
            )))
            .execute(&t.owner)
            .await
        }
    };
    let ask = "gen_random_uuid()";
    assert!(insert("waiting", "now()", ask, "NULL").await.is_ok());
    assert!(insert("quiet", "NULL", "NULL", "now()").await.is_ok());
    assert!(
        insert("waiting", "NULL", ask, "NULL").await.is_err(),
        "waiting needs a since"
    );
    assert!(
        insert("quiet", "now()", "NULL", "NULL").await.is_err(),
        "quiet has no since"
    );
    assert!(
        insert("waiting", "now()", "NULL", "NULL").await.is_err(),
        "waiting needs an ask"
    );
    assert!(
        insert("waiting", "now()", ask, "now()").await.is_err(),
        "waiting is not resolved"
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_app_role_cannot_delete_threads_or_the_checkpoint() {
    let t = TestDb::new().await;
    run_batch(&t.app, &FakeSource::with(5), 500).await.unwrap();
    for table in ["ss_inbox_threads", "ss_inbox_checkpoint"] {
        let res = sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
            .execute(&t.app)
            .await;
        assert!(res.is_err(), "{table}");
    }
    assert_eq!(inbox_rows(&t).await, 5);
}

/// The speed rules at ten times the size: 100,000 inbox rows with 500 waiting, then a replay of
/// 5,000 events. Run with `--nocapture` to print the plans and the times.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn inbox_projector_speed_at_ten_times_the_size() {
    let t = TestDb::new().await;
    sqlx::raw_sql(
        "INSERT INTO ss_inbox_threads \
             (thread_id, channel_slug, business_id, title, state, ask_id, ask_kind, waiting_since, \
              last_author, last_preview, last_at, resolved_at, resolved_by) \
         SELECT gen_random_uuid(), \
                (ARRAY['today','outreach','previews','going-live','posts','money','entrepreneurs'])[1 + g % 7], \
                gen_random_uuid(), 'Thread ' || g, \
                CASE WHEN g <= 500 THEN 'waiting' ELSE 'quiet' END, \
                CASE WHEN g <= 500 THEN gen_random_uuid() END, \
                CASE WHEN g <= 500 THEN 'daily_list' END, \
                CASE WHEN g <= 500 THEN now() - (g || ' minutes')::interval END, \
                'agent:scout', repeat('x', 160), now() - (g || ' seconds')::interval, \
                CASE WHEN g > 500 AND g % 2 = 0 \
                     THEN now() - ((g % 2000) || ' minutes')::interval END, \
                CASE WHEN g > 500 AND g % 2 = 0 THEN 'person:ada' END \
         FROM generate_series(1, 100000) g; \
         ANALYZE ss_inbox_threads;",
    )
    .execute(&t.owner)
    .await
    .expect("seed 100,000 inbox rows");

    async fn plan(t: &TestDb, name: &str, statement: &str) -> (String, f64) {
        let mut last = (String::new(), 0.0);
        for _ in 0..3 {
            let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                "EXPLAIN (ANALYZE, BUFFERS) {statement}"
            )))
            .fetch_all(&t.owner)
            .await
            .expect("explain");
            let plan = lines.join("\n");
            let ms = plan
                .lines()
                .find_map(|l| l.trim().strip_prefix("Execution Time: "))
                .and_then(|r| r.trim_end_matches(" ms").parse::<f64>().ok())
                .expect("an execution time");
            last = (plan, ms);
        }
        eprintln!("---- {name}: {} ms\n{}\n", last.1, last.0);
        last
    }

    let (waiting_plan, waiting_ms) = plan(
        &t,
        "waiting page of 50",
        "SELECT thread_id, channel_slug, title, ask_kind, waiting_since, last_author, last_preview, last_at \
         FROM ss_inbox_threads WHERE state = 'waiting' ORDER BY waiting_since, thread_id LIMIT 50",
    )
    .await;
    assert!(
        waiting_plan.contains("ss_inbox_threads_waiting_idx"),
        "{waiting_plan}"
    );
    assert!(!waiting_plan.contains("Seq Scan"), "{waiting_plan}");

    let (done_plan, done_ms) = plan(
        &t,
        "done today page of 50",
        "SELECT thread_id, channel_slug, title, resolved_at, resolved_by, last_preview \
         FROM ss_inbox_threads \
         WHERE resolved_at >= now() - interval '1 day' AND resolved_at < now() \
         ORDER BY resolved_at DESC, thread_id DESC LIMIT 50",
    )
    .await;
    assert!(
        done_plan.contains("ss_inbox_threads_resolved_idx"),
        "{done_plan}"
    );
    assert!(!done_plan.contains("Seq Scan"), "{done_plan}");

    let (feed_plan, feed_ms) = plan(
        &t,
        "channel feed page of 50",
        "SELECT thread_id, title, last_author, last_preview, last_at, state FROM ss_inbox_threads \
         WHERE channel_slug = 'previews' ORDER BY last_at DESC, thread_id DESC LIMIT 50",
    )
    .await;
    assert!(
        feed_plan.contains("ss_inbox_threads_channel_idx"),
        "{feed_plan}"
    );
    assert!(!feed_plan.contains("Seq Scan"), "{feed_plan}");

    // The numbers the brief names (the exact times are in the printed plans).
    assert!(waiting_ms < 10.0, "waiting page took {waiting_ms} ms");
    assert!(done_ms < 20.0, "done today page took {done_ms} ms");
    assert!(feed_ms < 20.0, "channel feed page took {feed_ms} ms");

    // Replay 5,000 events (ten batches of 500) on top of the big table.
    let src = FakeSource::with(5000);
    for (what, expected_rows) in [
        ("first run, 5,000 new threads", 105_000),
        ("replay, nothing changes", 105_000),
    ] {
        reset_checkpoint(&t, 0).await;
        let started = Instant::now();
        let mut applied = 0;
        loop {
            let n = run_batch(&t.app, &src, 500).await.expect("a batch");
            if n == 0 {
                break;
            }
            applied += n;
        }
        let took = started.elapsed();
        eprintln!("---- {what}: {applied} events in {} ms", took.as_millis());
        assert_eq!(applied, 5000);
        assert_eq!(inbox_rows(&t).await, expected_rows);
        assert!(took < Duration::from_secs(2), "{what} took {took:?}");
    }
}
