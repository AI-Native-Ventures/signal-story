//! Postgres backed proofs for chat with owners (`chat.rs`): who may chat and when that ends, the
//! number filter both ways, cover evidence, the quick actions, the limits and the plans of the
//! access queries at ten times the size.
//!
//! The harness is the one of `calls_postgres_tests.rs`: the real router over a fresh database, the
//! recording fake ports and a clock the test moves.
//!
//! Run with `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`:
//! `cargo nextest run -p buzz-relay -E 'test(/chat/)' --run-ignored all`.

use axum::http::Method;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use uuid::Uuid;

use super::calls_postgres_tests::Harness;
use super::ports::{NeedsCall, PayLinkCall, ThreadMessage, ThreadsCall};

fn chat(business: Uuid) -> String {
    format!("/api/ss/team/chats/{business}")
}

fn messages(business: Uuid) -> String {
    format!("/api/ss/team/chats/{business}/messages")
}

fn quick(business: Uuid) -> String {
    format!("/api/ss/team/chats/{business}/quick")
}

fn owner_says(n: u128, text: &str, at: DateTime<Utc>) -> ThreadMessage {
    ThreadMessage {
        id: Uuid::from_u128(n),
        from_owner: true,
        text: text.to_owned(),
        at,
    }
}

impl Harness {
    /// Nandi calls Corner Bakery and records `result`. Returns the business, her token and her id.
    async fn recorded(&self, result: &str) -> (Uuid, String, Uuid) {
        let nandi = self.person("Nandi P.", "active").await;
        let bakery = self.bakery().await;
        let call = self.call_for(bakery).await;
        let token = self.token(nandi).await;
        let mut body = json!({"result": result});
        if result == "wants_change" {
            body["note"] = json!("new hours");
        }
        let said = self
            .post(&token, &format!("/api/ss/team/calls/{call}/result"), body)
            .await;
        assert_eq!(said.status, 200, "{}", said.text);
        (bakery, token, nandi)
    }

    async fn assign(&self, business: Uuid, person: Uuid, kind: &str, covers_for: Option<Uuid>) {
        sqlx::query(
            "INSERT INTO ss_support_assignments (business_id, entrepreneur_id, kind, covers_for, from_at) \
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(business)
        .bind(person)
        .bind(kind)
        .bind(covers_for)
        .bind(self.now() - Duration::days(1))
        .execute(&self.db.owner)
        .await
        .expect("assignment");
    }

    async fn question_days(&self, person: Uuid) -> i64 {
        self.count(
            "SELECT count(*) FROM ss_cover_days WHERE cover_entrepreneur_id = $1 AND kind = 'question'",
            person,
        )
        .await
    }
}

/// Guard: `may_chat` ends seven days after the call was recorded, on the request, and not before.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_access_after_will_pay_for_7_days() {
    let h = Harness::new().await;
    let (bakery, token, _) = h.recorded("will_pay").await;
    h.fakes
        .threads
        .set_messages(bakery, vec![owner_says(1, "ok, send it", h.now())]);

    h.clock.advance(Duration::days(7));
    let day7 = h.get(&token, &chat(bakery)).await;
    assert_eq!(day7.status, 200, "{}", day7.text);
    assert_eq!(day7.body["messages"][0]["text"], "ok, send it");
    assert_eq!(day7.body["mayChat"], true);

    h.clock.advance(Duration::days(1));
    let day8 = h.get(&token, &chat(bakery)).await;
    assert_eq!((day8.status, day8.error()), (404, "not_found"));
    let said = h
        .post(&token, &messages(bakery), json!({"text": "hello"}))
        .await;
    assert_eq!(said.status, 404);
    let tapped = h
        .post(&token, &quick(bakery), json!({"kind": "ask_photos"}))
        .await;
    assert_eq!(tapped.status, 404);
    let posts = h
        .fakes
        .threads
        .calls
        .calls()
        .into_iter()
        .filter(|c| matches!(c, ThreadsCall::Post { .. }))
        .count();
    assert_eq!(posts, 0, "nothing was posted after the access ended");
}

/// Guard: `wants_change` opens the same seven days.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_access_after_wants_change_for_7_days() {
    let h = Harness::new().await;
    let (bakery, token, _) = h.recorded("wants_change").await;
    h.clock.advance(Duration::days(6));
    assert_eq!(h.get(&token, &chat(bakery)).await.status, 200);
    h.clock.advance(Duration::days(2));
    assert_eq!(h.get(&token, &chat(bakery)).await.status, 404);
}

/// Guard: once the business pays and nobody supports it, access ends on the same request, no
/// sweep needed; and an unrelated outcome (not interested) never opened a chat.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_access_ends_when_the_business_pays() {
    let h = Harness::new().await;
    let (bakery, token, _) = h.recorded("will_pay").await;
    assert_eq!(h.get(&token, &chat(bakery)).await.status, 200);
    sqlx::query("UPDATE ss_businesses SET stage = 'paying' WHERE id = $1")
        .bind(bakery)
        .execute(&h.db.owner)
        .await
        .expect("paying");
    let now_paying = h.get(&token, &chat(bakery)).await;
    assert_eq!((now_paying.status, now_paying.error()), (404, "not_found"));

    // A "not interested" call never opens the chat.
    let nandi = h.person("Zinhle F.", "active").await;
    let salon = h.other_business("Nomsa Beauty").await;
    let call = h.call_for(salon).await;
    let other = h.token(nandi).await;
    // The call went to whoever was free first; find the owner of it.
    let holder: Uuid = sqlx::query_scalar("SELECT entrepreneur_id FROM ss_calls WHERE id = $1")
        .bind(call)
        .fetch_one(&h.db.owner)
        .await
        .expect("holder");
    let holder_token = if holder == nandi {
        other
    } else {
        token.clone()
    };
    let lost = h
        .post(
            &holder_token,
            &format!("/api/ss/team/calls/{call}/result"),
            json!({"result": "not_interested"}),
        )
        .await;
    assert_eq!(lost.status, 200, "{}", lost.text);
    assert_eq!(h.get(&holder_token, &chat(salon)).await.status, 404);
}

/// Guard: somebody else's open call (or a business with no call of theirs) is a 404 and a
/// stranger cannot post.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_another_persons_open_call_is_a_404() {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "active").await;
    let thabo = h.person("Thabo M.", "active").await;
    let bakery = h.bakery().await;
    let call = h.call_for(bakery).await;
    let holder: Uuid = sqlx::query_scalar("SELECT entrepreneur_id FROM ss_calls WHERE id = $1")
        .bind(call)
        .fetch_one(&h.db.owner)
        .await
        .expect("holder");
    let (mine, theirs) = if holder == nandi {
        (nandi, thabo)
    } else {
        (thabo, nandi)
    };
    let mine = h.token(mine).await;
    let theirs = h.token(theirs).await;

    // The open call is theirs: they may chat before ringing.
    assert_eq!(h.get(&mine, &chat(bakery)).await.status, 200);
    let stranger = h.get(&theirs, &chat(bakery)).await;
    assert_eq!((stranger.status, stranger.error()), (404, "not_found"));
    assert_eq!(
        h.post(&theirs, &messages(bakery), json!({"text": "hi"}))
            .await
            .status,
        404
    );
    assert_eq!(
        h.post(&theirs, &quick(bakery), json!({"kind": "pass"}))
            .await
            .status,
        404
    );
    assert_eq!(
        h.get(&mine, &chat(Uuid::new_v4())).await.status,
        404,
        "an unknown business"
    );
    assert!(h.fakes.needs.calls.is_empty());
}

/// Guard: people who are not on trial or active cannot use chat at all.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_needs_a_person_who_can_take_calls() {
    let h = Harness::new().await;
    let waiting = h.person("Wanda W.", "waiting").await;
    let token = h.token(waiting).await;
    let bakery = h.bakery().await;
    let refused = h.get(&token, &chat(bakery)).await;
    assert_eq!((refused.status, refused.error()), (403, "not_yet"));
    let nobody = h.send(Method::GET, &chat(bakery), None, None).await;
    assert_eq!(nobody.status, 401);
}

/// Guard: a primary keeps access with no call; a cover person too, and each cover message writes
/// one "question" evidence row a day; the person who stopped covering is out.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_supporter_and_cover_keep_access() {
    let h = Harness::new().await;
    let primary = h.person("Lerato K.", "active").await;
    let cover = h.person("Sipho N.", "active").await;
    let bakery = h.bakery().await;
    h.assign(bakery, primary, "primary", None).await;
    h.assign(bakery, cover, "cover", Some(primary)).await;
    let primary_token = h.token(primary).await;
    let cover_token = h.token(cover).await;

    assert_eq!(h.get(&primary_token, &chat(bakery)).await.status, 200);
    assert_eq!(h.get(&cover_token, &chat(bakery)).await.status, 200);

    // The primary's words are not cover evidence.
    let by_primary = h
        .post(
            &primary_token,
            &messages(bakery),
            json!({"text": "Morning"}),
        )
        .await;
    assert_eq!(by_primary.status, 201, "{}", by_primary.text);
    assert_eq!(h.question_days(primary).await, 0);

    // Two cover messages on one day are one evidence row; the next day a second.
    for text in ["Hello from cover", "Anything else?"] {
        let said = h
            .post(&cover_token, &messages(bakery), json!({"text": text}))
            .await;
        assert_eq!(said.status, 201, "{}", said.text);
    }
    assert_eq!(h.question_days(cover).await, 1);
    h.clock.advance(Duration::days(1));
    let next_day = h
        .post(&cover_token, &messages(bakery), json!({"text": "Next day"}))
        .await;
    assert_eq!(next_day.status, 201, "{}", next_day.text);
    assert_eq!(h.question_days(cover).await, 2);

    // The cover ends: the same token is now a stranger.
    sqlx::query("UPDATE ss_support_assignments SET to_at = $2 WHERE entrepreneur_id = $1 AND kind = 'cover'")
        .bind(cover)
        .bind(h.now())
        .execute(&h.db.owner)
        .await
        .expect("end cover");
    let ex = h.get(&cover_token, &chat(bakery)).await;
    assert_eq!((ex.status, ex.error()), (404, "not_found"));
    assert_eq!(
        h.post(
            &cover_token,
            &messages(bakery),
            json!({"text": "still here"})
        )
        .await
        .status,
        404
    );
    assert_eq!(
        h.question_days(cover).await,
        2,
        "no evidence after the cover ended"
    );
    assert_eq!(h.get(&primary_token, &chat(bakery)).await.status, 200);
}

/// Guard: the number filter, both ways. What the owner wrote reaches the person with numbers
/// hidden; what the person writes reaches the thread with numbers hidden; ordinary text and
/// money stay.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_numbers_are_hidden_both_ways() {
    let h = Harness::new().await;
    let (bakery, token, nandi) = h.recorded("will_pay").await;
    h.fakes.threads.set_messages(
        bakery,
        vec![
            owner_says(1, "My other cell is 072 555 0199, R1,500 is fine", h.now()),
            owner_says(2, "Or +27 82 555 0171 / 0027825550171", h.now()),
        ],
    );

    let page = h.get(&token, &chat(bakery)).await;
    assert_eq!(page.status, 200, "{}", page.text);
    assert_eq!(
        page.body["messages"][0]["text"],
        "My other cell is [number hidden], R1,500 is fine"
    );
    assert_eq!(
        page.body["messages"][1]["text"],
        "Or [number hidden] / [number hidden]"
    );
    assert!(!page.text.contains("5550199") && !page.text.contains("5550171"));

    let said = h
        .post(
            &token,
            &messages(bakery),
            json!({"text": "Ring me on 073 555 0123 please, it is R500"}),
        )
        .await;
    assert_eq!(said.status, 201, "{}", said.text);
    assert_eq!(
        said.body["text"],
        "Ring me on [number hidden] please, it is R500"
    );
    let posted: Vec<String> = h
        .fakes
        .threads
        .calls
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            ThreadsCall::Post {
                entrepreneur_id,
                text,
                ..
            } if entrepreneur_id == nandi => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(
        posted,
        vec!["Ring me on [number hidden] please, it is R500".to_owned()]
    );
}

/// Guard: pages are the newest 30, oldest first, and `before` walks back; a message that is not
/// in the thread is a 422.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_pages_are_thirty_messages_and_before_walks_back() {
    let h = Harness::new().await;
    let (bakery, token, _) = h.recorded("will_pay").await;
    let thread: Vec<ThreadMessage> = (1..=65)
        .map(|n| {
            owner_says(
                n,
                &format!("message {n}"),
                h.now() + Duration::seconds(n as i64),
            )
        })
        .collect();
    h.fakes.threads.set_messages(bakery, thread);

    let newest = h.get(&token, &chat(bakery)).await;
    let list = newest.body["messages"].as_array().expect("messages");
    assert_eq!(list.len(), 30);
    assert_eq!(list[0]["text"], "message 36");
    assert_eq!(list[29]["text"], "message 65");
    assert_eq!(newest.body["hasMore"], true);

    let before = list[0]["id"].as_str().expect("id");
    let older = h
        .get(&token, &format!("{}?before={before}", chat(bakery)))
        .await;
    let list = older.body["messages"].as_array().expect("messages");
    assert_eq!(
        (list[0]["text"].clone(), list[29]["text"].clone()),
        (json!("message 6"), json!("message 35"))
    );
    assert_eq!(older.body["hasMore"], true);

    let before = list[0]["id"].as_str().expect("id");
    let oldest = h
        .get(&token, &format!("{}?before={before}", chat(bakery)))
        .await;
    assert_eq!(
        oldest.body["messages"].as_array().expect("messages").len(),
        5
    );
    assert_eq!(oldest.body["hasMore"], false);

    let lost = h
        .get(
            &token,
            &format!("{}?before={}", chat(bakery), Uuid::new_v4()),
        )
        .await;
    assert_eq!((lost.status, lost.error()), (422, "bad_cursor"));
}

/// Guard: the pay link goes once however fast it is tapped (two taps in five seconds: one message,
/// one port call), and again once the gap has passed.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_quick_send_link_once() {
    let h = Harness::new().await;
    let (bakery, token, nandi) = h.recorded("will_pay").await;
    let before = h.fakes.pay_link.calls.len();

    let first = h
        .post(&token, &quick(bakery), json!({"kind": "send_link"}))
        .await;
    assert_eq!(first.status, 200, "{}", first.text);
    h.clock.advance(Duration::seconds(3));
    let second = h
        .post(&token, &quick(bakery), json!({"kind": "send_link"}))
        .await;
    assert_eq!(second.status, 200);
    assert_eq!(second.body["duplicate"], true);

    let sends = h.fakes.pay_link.calls.calls();
    assert_eq!(sends.len() - before, 1, "one port call");
    assert_eq!(
        sends.last(),
        Some(&PayLinkCall {
            business_id: bakery,
            by_entrepreneur: nandi
        })
    );
    let posts = h
        .fakes
        .threads
        .calls
        .calls()
        .into_iter()
        .filter(|c| matches!(c, ThreadsCall::Post { .. }))
        .count();
    assert_eq!(posts, 1, "one message");

    h.clock.advance(Duration::seconds(3));
    let third = h
        .post(&token, &quick(bakery), json!({"kind": "send_link"}))
        .await;
    assert_eq!(third.status, 200);
    assert_eq!(
        h.fakes.pay_link.calls.len() - before,
        2,
        "after the gap it goes again"
    );
}

/// Guard: a failing link service is a 503, nothing is said in the chat, and the tap is not used
/// up: retrying inside the gap sends the link and says the message, and only then is a further
/// tap a repeat.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_quick_send_link_failure_posts_nothing() {
    let h = Harness::new().await;
    let (bakery, token, _) = h.recorded("will_pay").await;
    let before = h.fakes.pay_link.calls.len();
    h.fakes.pay_link.calls.fail_with("down");
    let down = h
        .post(&token, &quick(bakery), json!({"kind": "send_link"}))
        .await;
    assert_eq!((down.status, down.error()), (503, "try_again"));
    assert!(!h
        .fakes
        .threads
        .calls
        .calls()
        .iter()
        .any(|c| matches!(c, ThreadsCall::Post { .. })));

    // The retry, inside the five second gap: it really goes out this time.
    h.fakes.pay_link.calls.recover();
    h.clock.advance(Duration::seconds(2));
    let retried = h
        .post(&token, &quick(bakery), json!({"kind": "send_link"}))
        .await;
    assert_eq!(retried.status, 200, "{}", retried.text);
    assert_ne!(retried.body["duplicate"], true, "the retry is not a repeat");
    let posts = h
        .fakes
        .threads
        .calls
        .calls()
        .into_iter()
        .filter(|c| matches!(c, ThreadsCall::Post { .. }))
        .count();
    assert_eq!(posts, 1, "the retry said the message");
    // The fake records the refused call too: one refused, one sent.
    assert_eq!(h.fakes.pay_link.calls.len() - before, 2);

    // Now the tap is spent: an immediate third tap does nothing.
    let third = h
        .post(&token, &quick(bakery), json!({"kind": "send_link"}))
        .await;
    assert_eq!(third.body["duplicate"], true);
    assert_eq!(h.fakes.pay_link.calls.len() - before, 2);
}

/// Guard: a failing pass is a 503 and the tap is not used up either: retrying inside the gap
/// raises the Needs item, and only then is a further tap a repeat.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_quick_pass_failure_can_be_retried() {
    let h = Harness::new().await;
    let (bakery, token, _) = h.recorded("will_pay").await;
    let before = h.fakes.needs.calls.len();
    h.fakes.needs.calls.fail_with("down");
    let down = h
        .post(&token, &quick(bakery), json!({"kind": "pass"}))
        .await;
    assert_eq!((down.status, down.error()), (503, "try_again"));

    h.fakes.needs.calls.recover();
    h.clock.advance(Duration::seconds(2));
    let retried = h
        .post(&token, &quick(bakery), json!({"kind": "pass"}))
        .await;
    assert_eq!(retried.status, 200, "{}", retried.text);
    assert_ne!(retried.body["duplicate"], true, "the retry is not a repeat");
    // The fake records the refused call too: one refused, one raised.
    assert_eq!(h.fakes.needs.calls.len() - before, 2);

    let third = h
        .post(&token, &quick(bakery), json!({"kind": "pass"}))
        .await;
    assert_eq!(third.body["duplicate"], true);
    assert_eq!(h.fakes.needs.calls.len() - before, 2);
}

/// Guard: Pass raises one Needs item about the business, once for a double tap, and says nothing
/// to the owner.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_pass_raises_one_needs_item() {
    let h = Harness::new().await;
    let (bakery, token, _) = h.recorded("will_pay").await;
    for _ in 0..2 {
        let passed = h
            .post(&token, &quick(bakery), json!({"kind": "pass"}))
            .await;
        assert_eq!(passed.status, 200, "{}", passed.text);
        h.clock.advance(Duration::seconds(1));
    }
    let raised: Vec<NeedsCall> = h.fakes.needs.calls.calls();
    assert_eq!(raised.len(), 1, "{raised:?}");
    assert!(matches!(
        &raised[0],
        NeedsCall::Raise { kind, subject_id, .. } if kind == "entrepreneur_pass" && *subject_id == bakery
    ));
    assert!(!h
        .fakes
        .threads
        .calls
        .calls()
        .iter()
        .any(|c| matches!(c, ThreadsCall::Post { .. })));
}

/// Guard: Ask for photos says one message; an unknown kind is a 422 and uses no tap.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_quick_ask_photos_and_unknown_kind() {
    let h = Harness::new().await;
    let (bakery, token, _) = h.recorded("will_pay").await;
    let bad = h
        .post(&token, &quick(bakery), json!({"kind": "dance"}))
        .await;
    assert_eq!((bad.status, bad.error()), (422, "bad_kind"));
    let photos = h
        .post(&token, &quick(bakery), json!({"kind": "ask_photos"}))
        .await;
    assert_eq!(photos.status, 200, "{}", photos.text);
    let junk = h
        .post(&token, &quick(bakery), json!({"kind": "pass", "x": 1}))
        .await;
    assert_eq!(junk.status, 400);
    let posted: Vec<String> = h
        .fakes
        .threads
        .calls
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            ThreadsCall::Post { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(posted.len(), 1);
    assert!(posted[0].contains("photos"));
}

/// Guard: Offer more is for clients the person looks after, names the add-on, uses the part month
/// price and the monthly price from the settings, and refuses an unknown add-on.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_quick_offer_more_uses_the_part_month_price() {
    let h = Harness::new().await;
    let lerato = h.person("Lerato K.", "active").await;
    let bakery = h.bakery().await;
    let token = h.token(lerato).await;
    // Wednesday 9 December 2026: the rest of the month costs less.
    h.fakes.part_month.set(
        50_000,
        chrono::NaiveDate::from_ymd_opt(2026, 12, 9).expect("date"),
        26_667,
    );
    // Not their client yet (their own open call lets them chat, but not offer).
    h.quiet(&[(bakery, h.now() - Duration::hours(72))]);
    h.sweep().await;
    let early = h
        .post(
            &token,
            &quick(bakery),
            json!({"kind": "offer_more", "addon": "posting"}),
        )
        .await;
    assert_eq!((early.status, early.error()), (403, "not_your_client"));

    h.assign(bakery, lerato, "primary", None).await;
    let no_addon = h
        .post(&token, &quick(bakery), json!({"kind": "offer_more"}))
        .await;
    assert_eq!((no_addon.status, no_addon.error()), (422, "unknown_addon"));
    let unknown = h
        .post(
            &token,
            &quick(bakery),
            json!({"kind": "offer_more", "addon": "yacht"}),
        )
        .await;
    assert_eq!((unknown.status, unknown.error()), (422, "unknown_addon"));

    let offered = h
        .post(
            &token,
            &quick(bakery),
            json!({"kind": "offer_more", "addon": "posting"}),
        )
        .await;
    assert_eq!(offered.status, 200, "{}", offered.text);
    assert_eq!(offered.body["firstCents"], 26_667);
    assert_eq!(offered.body["thenCents"], 50_000);
    let text = h
        .fakes
        .threads
        .calls
        .calls()
        .into_iter()
        .find_map(|c| match c {
            ThreadsCall::Post { text, .. } => Some(text),
            _ => None,
        })
        .expect("a message");
    assert!(text.contains("R266.67") && text.contains("R500"), "{text}");
}

/// Guard: offer more accepts every add-on code on the board, names it and charges its setting
/// price; only a code that is not on the board is a 422.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_quick_offer_more_for_every_addon_on_the_board() {
    let h = Harness::new().await;
    let lerato = h.person("Lerato K.", "active").await;
    let bakery = h.bakery().await;
    let token = h.token(lerato).await;
    h.assign(bakery, lerato, "primary", None).await;

    // (code, owner name, price in cents in force): settings defaults (Phase 4 price keys).
    for (code, label, price) in [
        ("posting", "We post for you", 50_000),
        ("google_care", "Google care", 30_000),
        ("whatsapp_assistant", "WhatsApp assistant", 50_000),
        ("menu_orders", "Menu and WhatsApp orders", 50_000),
        ("person_support", "A person for support", 50_000),
        ("ads", "Ads run for you", 0),
    ] {
        // Past the tap gap so each offer is a first tap, not a repeat of the last.
        h.clock.advance(Duration::seconds(6));
        let offered = h
            .post(
                &token,
                &quick(bakery),
                json!({"kind": "offer_more", "addon": code}),
            )
            .await;
        assert_eq!(offered.status, 200, "{code}: {}", offered.text);
        assert_eq!(offered.body["thenCents"], price, "{code}");
        assert_eq!(
            offered.body["firstCents"], price,
            "{code}: before the cycle"
        );
        let text = h
            .fakes
            .threads
            .calls
            .calls()
            .into_iter()
            .filter_map(|c| match c {
                ThreadsCall::Post {
                    entrepreneur_id,
                    text,
                    ..
                } if entrepreneur_id == lerato => Some(text),
                _ => None,
            })
            .next_back()
            .unwrap_or_else(|| panic!("{code}: a message was posted"));
        assert!(
            text.contains(label) && text.contains(&super::chat::rands(price)),
            "{code}: {text}"
        );
    }

    h.clock.advance(Duration::seconds(6));
    let unknown = h
        .post(
            &token,
            &quick(bakery),
            json!({"kind": "offer_more", "addon": "yacht"}),
        )
        .await;
    assert_eq!(
        (unknown.status, unknown.error()),
        (422, "unknown_addon"),
        "only a code off the board is refused"
    );
}

/// Guard: a quick action that says something in the chat makes the person a participant of the
/// thread first (a supporter who gained access by assignment may not be one yet), so the real
/// thread port is never asked to post for a stranger to the thread.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_quick_adds_supporter_to_thread_before_saying() {
    let h = Harness::new().await;
    let lerato = h.person("Lerato K.", "active").await;
    let bakery = h.bakery().await;
    let token = h.token(lerato).await;
    h.assign(bakery, lerato, "primary", None).await;
    let before = h.fakes.threads.calls.calls().len();

    let asked = h
        .post(&token, &quick(bakery), json!({"kind": "ask_photos"}))
        .await;
    assert_eq!(asked.status, 200, "{}", asked.text);

    let calls = h.fakes.threads.calls.calls();
    let added = calls[before..]
        .iter()
        .position(|c| matches!(c, ThreadsCall::AddParticipant { entrepreneur_id, .. } if *entrepreneur_id == lerato))
        .unwrap_or_else(|| panic!("the supporter was made a participant: {calls:?}"));
    let posted = calls[before..]
        .iter()
        .position(|c| matches!(c, ThreadsCall::Post { .. }))
        .expect("a message was posted");
    assert!(added < posted, "participant first, then the message");
}

/// Guard: the 31st message in a minute is a 429, a minute later it goes through, and 1,000
/// characters is the longest, empty is refused; none of the refused ones reach the thread.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_rate_limit() {
    let h = Harness::new().await;
    let (bakery, token, _) = h.recorded("will_pay").await;
    for n in 0..30 {
        let said = h
            .post(
                &token,
                &messages(bakery),
                json!({"text": format!("message {n}")}),
            )
            .await;
        assert_eq!(said.status, 201, "message {n}: {}", said.text);
    }
    let slow = h
        .post(&token, &messages(bakery), json!({"text": "one too many"}))
        .await;
    assert_eq!((slow.status, slow.error()), (429, "slow_down"));
    assert!(slow.body["retryAfterSeconds"].as_i64().unwrap_or(0) >= 1);

    h.clock.advance(Duration::seconds(61));
    let later = h
        .post(&token, &messages(bakery), json!({"text": "ok now"}))
        .await;
    assert_eq!(later.status, 201, "{}", later.text);

    h.clock.advance(Duration::seconds(61));
    let longest = h
        .post(
            &token,
            &messages(bakery),
            json!({"text": "a".repeat(1_000)}),
        )
        .await;
    assert_eq!(longest.status, 201, "{}", longest.text);
    let too_long = h
        .post(
            &token,
            &messages(bakery),
            json!({"text": "a".repeat(1_001)}),
        )
        .await;
    assert_eq!((too_long.status, too_long.error()), (422, "too_long"));
    let empty = h
        .post(&token, &messages(bakery), json!({"text": "   "}))
        .await;
    assert_eq!((empty.status, empty.error()), (422, "empty"));
    let bad = h
        .post(&token, &messages(bakery), json!({"words": "x"}))
        .await;
    assert_eq!(bad.status, 400);

    let posts = h
        .fakes
        .threads
        .calls
        .calls()
        .into_iter()
        .filter(|c| matches!(c, ThreadsCall::Post { .. }))
        .count();
    assert_eq!(
        posts, 32,
        "30 + 1 + 1 reached the thread, no refused one did"
    );
}

/// Guard: `chat_access_sweep` removes people who no longer may chat, keeps people who still may,
/// and leaves owners and agents and non-person rows alone.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_access_sweep_removes_only_who_may_not_chat() {
    let h = Harness::new().await;
    let gone = h.person("Gone G.", "active").await;
    let supporter = h.person("Lerato K.", "active").await;
    let left = h.person("Left L.", "left").await;
    let bakery = h.bakery().await;
    h.assign(bakery, supporter, "primary", None).await;
    let thread: Uuid =
        sqlx::query_scalar("INSERT INTO ss_threads (business_id) VALUES ($1) RETURNING id")
            .bind(bakery)
            .fetch_one(&h.db.owner)
            .await
            .expect("thread");
    for (kind, id) in [
        ("entrepreneur", gone.to_string()),
        ("entrepreneur", supporter.to_string()),
        ("entrepreneur", left.to_string()),
        ("entrepreneur", "not-a-uuid".to_owned()),
        ("agent", gone.to_string()),
        ("client_owner", "27825550171".to_owned()),
    ] {
        sqlx::query(
            "INSERT INTO ss_thread_participants (thread_id, participant_kind, participant_id) \
             VALUES ($1, $2, $3)",
        )
        .bind(thread)
        .bind(kind)
        .bind(id)
        .execute(&h.db.owner)
        .await
        .expect("participant");
    }
    // `left` also has an assignment: a person who has left is out whatever they hold.
    h.assign(bakery, left, "cover", Some(supporter)).await;

    let removed = super::chat::access_sweep(&h.state).await.expect("sweep");
    assert_eq!(removed, 2);
    let mut calls: Vec<Uuid> = h
        .fakes
        .threads
        .calls
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            ThreadsCall::RemoveParticipant {
                business_id,
                entrepreneur_id,
            } if business_id == bakery => Some(entrepreneur_id),
            _ => None,
        })
        .collect();
    calls.sort();
    let mut want = vec![gone, left];
    want.sort();
    assert_eq!(calls, want);
}

/// Guard: the sweep ends access from an expired `will_pay` (past `calls.chat_days`) and from a
/// `will_pay` whose business now pays, and keeps access inside the seven days while unpaid.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_access_sweep_ends_expired_and_paying_access() {
    let h = Harness::new().await;
    let expired_person = h.person("Expired E.", "active").await;
    let recent_person = h.person("Recent R.", "active").await;
    let paying_person = h.person("Paying P.", "active").await;
    let expired_biz = h.other_business("Expired Bakery").await;
    let recent_biz = h.other_business("Recent Bakery").await;
    let paying_biz = h
        .business("Paying Bakery", "Ma Dlamini", "27825550199", "paying")
        .await;

    for (business, person, recorded_days_ago) in [
        (expired_biz, expired_person, 8),
        (recent_biz, recent_person, 1),
        (paying_biz, paying_person, 1),
    ] {
        let call: Uuid = sqlx::query_scalar(
            "INSERT INTO ss_calls (business_id, reason, entrepreneur_id, state, created_at, closed_at) \
             VALUES ($1, 'offer_ignored', $2, 'done', $3, $3) RETURNING id",
        )
        .bind(business)
        .bind(person)
        .bind(h.now() - Duration::days(recorded_days_ago))
        .fetch_one(&h.db.owner)
        .await
        .expect("call");
        sqlx::query(
            "INSERT INTO ss_call_attempts (call_id, business_id, entrepreneur_id, try_no, result, recorded_at) \
             VALUES ($1, $2, $3, 1, 'will_pay', $4)",
        )
        .bind(call)
        .bind(business)
        .bind(person)
        .bind(h.now() - Duration::days(recorded_days_ago))
        .execute(&h.db.owner)
        .await
        .expect("attempt");
        let thread: Uuid =
            sqlx::query_scalar("INSERT INTO ss_threads (business_id) VALUES ($1) RETURNING id")
                .bind(business)
                .fetch_one(&h.db.owner)
                .await
                .expect("thread");
        sqlx::query(
            "INSERT INTO ss_thread_participants (thread_id, participant_kind, participant_id) \
             VALUES ($1, 'entrepreneur', $2)",
        )
        .bind(thread)
        .bind(person.to_string())
        .execute(&h.db.owner)
        .await
        .expect("participant");
    }

    let removed = super::chat::access_sweep(&h.state).await.expect("sweep");
    assert_eq!(
        removed, 2,
        "expired and paying access end; recent access stays"
    );
    let mut gone: Vec<Uuid> = h
        .fakes
        .threads
        .calls
        .calls()
        .into_iter()
        .filter_map(|c| match c {
            ThreadsCall::RemoveParticipant {
                entrepreneur_id, ..
            } => Some(entrepreneur_id),
            _ => None,
        })
        .collect();
    gone.sort();
    let mut want = vec![expired_person, paying_person];
    want.sort();
    assert_eq!(gone, want);
}

// ---- speed ----------------------------------------------------------------------------------

fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

/// Speed: the access check (every read and write) and the sweep, at ten times the size: 5,000
/// businesses, 5,000 calls, 7,500 attempts, 5,000 thread participants and 5,000 support
/// assignments (the seeded assignments keep the planner on the assignment indexes, as at scale).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn chat_access_queries_are_indexed_at_ten_times_the_size() {
    let h = Harness::new().await;
    sqlx::raw_sql(
        "INSERT INTO ss_entrepreneurs (name, cell, status, area, work_days) \
         SELECT 'Person ' || g, '+2771' || lpad(g::text, 7, '0'), 'active', 'Tembisa', '{1,2,3,4,5,6,7}' \
         FROM generate_series(1, 500) g; \
         INSERT INTO ss_businesses (name, wa_id, dedupe_key, source, stage) \
         SELECT 'Business ' || g, '2782' || lpad(g::text, 7, '0'), 'chat-ten-' || g, 'manual', \
                CASE WHEN g % 10 = 0 THEN 'paying' ELSE 'offer_sent' END \
         FROM generate_series(1, 5000) g; \
         WITH p AS (SELECT id, row_number() OVER (ORDER BY name) rn FROM ss_entrepreneurs), \
              b AS (SELECT id, row_number() OVER (ORDER BY name) rn FROM ss_businesses) \
         INSERT INTO ss_calls (business_id, reason, entrepreneur_id, state, created_at, closed_at) \
         SELECT b.id, 'offer_ignored', p.id, CASE WHEN b.rn % 2 = 0 THEN 'to_call' ELSE 'done' END, \
                now() - b.rn * interval '1 minute', CASE WHEN b.rn % 2 = 1 THEN now() END \
         FROM b JOIN p ON p.rn = 1 + b.rn % 500; \
         INSERT INTO ss_call_attempts (call_id, business_id, entrepreneur_id, try_no, result, recorded_at) \
         SELECT c.id, c.business_id, c.entrepreneur_id, t, \
                CASE WHEN t = 3 THEN 'will_pay' ELSE 'no_answer' END, now() - t * interval '1 hour' \
         FROM ss_calls c, generate_series(1, 3) t WHERE c.state = 'done'; \
         INSERT INTO ss_threads (business_id) SELECT id FROM ss_businesses; \
         INSERT INTO ss_thread_participants (thread_id, participant_kind, participant_id) \
         SELECT t.id, 'entrepreneur', c.entrepreneur_id::text \
         FROM ss_threads t JOIN ss_calls c ON c.business_id = t.business_id; \
         INSERT INTO ss_support_assignments (business_id, entrepreneur_id, kind) \
         SELECT c.business_id, c.entrepreneur_id, 'primary' FROM ss_calls c; \
         ANALYZE;",
    )
    .execute(&h.db.owner)
    .await
    .expect("seed ten times the expected size");
    let (business, person): (Uuid, Uuid) = sqlx::query_as(
        "SELECT business_id, entrepreneur_id FROM ss_calls WHERE state = 'done' LIMIT 1",
    )
    .fetch_one(&h.db.owner)
    .await
    .expect("a call");
    let mut conn = h.db.owner.acquire().await.expect("conn");
    let cut = Utc::now() - Duration::days(7);

    let access_sql = format!("EXPLAIN (ANALYZE, BUFFERS) {}", super::chat::ACCESS_SQL);
    let mut plan = String::new();
    for _ in 0..2 {
        let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(access_sql.clone()))
            .bind(business)
            .bind(person)
            .bind(cut)
            .fetch_all(&mut *conn)
            .await
            .expect("explain access");
        plan = lines.join("\n");
    }
    eprintln!("---- access\n{plan}\n");
    assert!(!plan.contains("Seq Scan on ss_calls"), "{plan}");
    assert!(!plan.contains("Seq Scan on ss_call_attempts"), "{plan}");
    assert!(
        !plan.contains("Seq Scan on ss_support_assignments"),
        "{plan}"
    );
    let bar = crate::ss::perf_bar::time_bar_ms(10.0);
    assert!(
        execution_ms(&plan) < bar,
        "access took {} ms (bar {bar}):\n{plan}",
        execution_ms(&plan)
    );

    let sweep_sql = format!("EXPLAIN (ANALYZE, BUFFERS) {}", super::chat::SWEEP_SQL);
    let mut plan = String::new();
    for _ in 0..2 {
        let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sweep_sql.clone()))
            .bind(cut)
            .bind(2_000_i64)
            .fetch_all(&mut *conn)
            .await
            .expect("explain sweep");
        plan = lines.join("\n");
    }
    eprintln!("---- sweep\n{plan}\n");
    let bar = crate::ss::perf_bar::time_bar_ms(500.0);
    assert!(
        execution_ms(&plan) < bar,
        "sweep took {} ms (bar {bar}):\n{plan}",
        execution_ms(&plan)
    );
    let _: Value = Value::Null;
}
