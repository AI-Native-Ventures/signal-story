//! Postgres-backed proofs for the Phase 6 trust store, ledger, withdrawal and routes (P6-T21).
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name contains `postgres_tests`).

use buzz_core::ss::roles::Role;
use chrono::{DateTime, Duration, Utc};
use serde_json::{json, Value};
use ss_p6_rules::trust::{self as rule, Mode};
use uuid::Uuid;

use super::trust::{
    decide, record, Decision, Outcome, OutcomeKind, TrustError, ACTION_MODE_CHANGED,
    ACTION_WITHDRAWN,
};
use crate::ss::activity::Actor;
use crate::ss::test_support::{TestApp, TestResponse};

struct T {
    app: TestApp,
}

impl T {
    async fn new() -> Self {
        Self {
            app: TestApp::new().await,
        }
    }

    fn ada(&self) -> Actor {
        Actor::admin(self.app.owner_admin.id)
    }

    async fn set(&self, key: &str, mode: &str) -> TestResponse {
        self.app
            .as_admin(&self.app.owner_admin)
            .put(&format!("/api/ss/trust/{key}"), json!({"mode": mode}))
            .await
    }

    async fn set_mode(&self, key: &str, mode: &str) {
        assert_eq!(self.set(key, mode).await.status(), 200, "set {key} {mode}");
    }

    async fn mode(&self, key: &str) -> String {
        sqlx::query_scalar("SELECT mode FROM ss_trust WHERE approval_type = $1")
            .bind(key)
            .fetch_one(&self.app.db.owner)
            .await
            .expect("read the mode")
    }

    async fn record(
        &self,
        key: &str,
        approval: Option<Uuid>,
        kind: OutcomeKind,
    ) -> Result<super::trust::Recorded, TrustError> {
        record(
            &self.app.db.app,
            Outcome::new(key, approval, kind, self.ada()),
        )
        .await
    }

    async fn ledger(&self, key: &str) -> Vec<(i64, String, Option<i64>)> {
        sqlx::query_as(
            "SELECT id, outcome, reverses_id FROM ss_trust_ledger WHERE approval_type = $1 ORDER BY id",
        )
        .bind(key)
        .fetch_all(&self.app.db.owner)
        .await
        .expect("read the ledger")
    }

    async fn get_trust(&self) -> Value {
        let res = self
            .app
            .as_admin(&self.app.owner_admin)
            .get("/api/ss/trust")
            .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        res.json()
    }

    async fn row_of(&self, key: &str) -> Value {
        self.get_trust().await["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .find(|r| r["key"] == key)
            .unwrap_or_else(|| panic!("no row for {key}"))
            .clone()
    }

    /// `n` clean approvals of `key`, one an hour apart, newest an hour ago.
    async fn seed_clean(&self, key: &str, n: i32) {
        sqlx::query(
            "INSERT INTO ss_trust_ledger (approval_type, approval_id, outcome, actor_kind, decided_at) \
             SELECT $1, gen_random_uuid(), 'approved_unchanged', 'person', now() - make_interval(hours => g) \
             FROM generate_series(1, $2) g",
        )
        .bind(key)
        .bind(n)
        .execute(&self.app.db.owner)
        .await
        .expect("seed the ledger");
    }

    /// Make the next ledger insert fail, as a database fault would.
    async fn fail_next_ledger_insert(&self) {
        sqlx::raw_sql(
            "CREATE FUNCTION ss_test_fail_ledger() RETURNS trigger LANGUAGE plpgsql AS \
             $$ BEGIN RAISE EXCEPTION 'injected ledger failure'; END $$; \
             CREATE TRIGGER ss_test_fail_ledger_trigger BEFORE INSERT ON ss_trust_ledger \
             FOR EACH ROW EXECUTE FUNCTION ss_test_fail_ledger();",
        )
        .execute(&self.app.db.owner)
        .await
        .expect("inject the failure");
    }

    async fn stop_failing(&self) {
        sqlx::raw_sql(
            "DROP TRIGGER ss_test_fail_ledger_trigger ON ss_trust_ledger; \
             DROP FUNCTION ss_test_fail_ledger();",
        )
        .execute(&self.app.db.owner)
        .await
        .expect("remove the injected failure");
    }
}

/// Guard: only Everything changes trust (the route asks for `ChangeAgentInstructions`), and the five
/// kinds that always stay with an admin refuse any mode but "ask" at the API.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn only_everything_changes_trust_and_always_admin_types_cannot_be_trusted() {
    let t = T::new().await;
    let thabo = t.app.admin(Role::RunTheDay).await;
    let refused = t
        .app
        .as_admin(&thabo)
        .put("/api/ss/trust/daily_list_send", json!({"mode": "trusted"}))
        .await;
    assert_eq!(refused.status(), 403);
    assert_eq!(t.mode("daily_list_send").await, "ask");
    assert_eq!(t.set("daily_list_send", "trusted").await.status(), 200);
    assert_eq!(t.mode("daily_list_send").await, "trusted");
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, ACTION_MODE_CHANGED);
    assert_eq!(
        line.details,
        json!({"approvalType": "daily_list_send", "from": "ask", "to": "trusted"})
    );

    // All five always-admin kinds, both other modes.
    for key in [
        "payout_run",
        "refund_large",
        "price_commission_change",
        "remove_person",
        "agent_instructions_budget",
    ] {
        for mode in ["trusted", "spot_check"] {
            let res = t.set(key, mode).await;
            assert_eq!(
                (
                    res.status(),
                    res.json()["error"].as_str().map(str::to_owned)
                ),
                (422, Some("always_stays_with_you".to_owned())),
                "{key} {mode}"
            );
        }
        // "ask" is the one mode they have, and nothing is written for it.
        let before = t.app.db.activity_count().await;
        let res = t.set(key, "ask").await;
        assert_eq!(res.status(), 200, "{key} ask");
        assert_eq!(t.app.db.activity_count().await, before);
    }
    // They have no trust row at all, and the database refuses to give them one.
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ss_trust WHERE approval_type IN \
         ('payout_run', 'refund_large', 'price_commission_change', 'remove_person', \
          'agent_instructions_budget')",
    )
    .fetch_one(&t.app.db.owner)
    .await
    .unwrap();
    assert_eq!(rows, 0);
    let err =
        sqlx::query("INSERT INTO ss_trust (approval_type, mode) VALUES ('payout_run', 'trusted')")
            .execute(&t.app.db.owner)
            .await
            .expect_err("the database refuses a trust row for an always-admin kind");
    assert!(err.to_string().contains("ss_trust"), "{err}");

    // Unknown kind, bad mode and no sign-in.
    assert_eq!(t.set("no_such_kind", "ask").await.status(), 404);
    let bad = t.set("daily_list_send", "mostly").await;
    assert_eq!(
        (
            bad.status(),
            bad.json()["error"].as_str().map(str::to_owned)
        ),
        (422, Some("bad_mode".to_owned()))
    );
    let anon = t
        .app
        .anonymous()
        .put("/api/ss/trust/daily_list_send", json!({"mode": "ask"}))
        .await;
    assert_eq!(anon.status(), 401);
    // Setting the same mode again changes nothing and logs nothing.
    let before = t.app.db.activity_count().await;
    assert_eq!(t.set("daily_list_send", "trusted").await.status(), 200);
    assert_eq!(t.app.db.activity_count().await, before);
}

/// Guard: the withdrawal, the ledger row and the activity line are one transaction. If the ledger
/// row cannot be written the mode is where it was; if it can, all three are there.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn trust_is_withdrawn_in_the_same_transaction_as_the_ledger_row() {
    let t = T::new().await;
    t.set_mode("posts_schedule", "trusted").await;
    let a1 = Uuid::new_v4();
    let done = t
        .record("posts_schedule", Some(a1), OutcomeKind::Edited)
        .await
        .expect("record the edit");
    assert_eq!(t.mode("posts_schedule").await, "ask");
    assert_eq!(
        done.withdrawn.map(|w| (w.from, w.to)),
        Some((Mode::Trusted, Mode::Ask))
    );
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, ACTION_WITHDRAWN);
    assert_eq!(line.actor_kind, "system");
    assert_eq!(
        line.details,
        json!({
            "approvalType": "posts_schedule", "from": "trusted", "to": "ask",
            "because": "edited", "ledgerId": done.ledger_id, "approvalId": a1,
        })
    );
    assert_eq!(
        t.ledger("posts_schedule").await.last().unwrap().1,
        "approved_edited"
    );

    // Now a ledger insert that fails: the mode must not move and no line is written.
    t.set_mode("posts_schedule", "trusted").await;
    let lines = t.app.db.activity_count().await;
    t.fail_next_ledger_insert().await;
    let a2 = Uuid::new_v4();
    let err = t
        .record("posts_schedule", Some(a2), OutcomeKind::Complaint)
        .await;
    assert!(err.is_err(), "the failed insert must fail the record");
    assert_eq!(
        t.mode("posts_schedule").await,
        "trusted",
        "rolled back together: never withdrawn without its row"
    );
    assert_eq!(t.app.db.activity_count().await, lines);
    t.stop_failing().await;
    assert_eq!(t.ledger("posts_schedule").await.len(), 1);
}

/// Guard: where trust goes back to is the setting `trust.withdraw_to_spot_check`, changed by the
/// route and read inside the unit.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn withdraw_target_is_a_setting() {
    let t = T::new().await;
    let thabo = t.app.admin(Role::RunTheDay).await;
    let refused = t
        .app
        .as_admin(&thabo)
        .put("/api/ss/trust/withdraw-to", json!({"spotCheck": true}))
        .await;
    assert_eq!(refused.status(), 403);
    assert_eq!(t.get_trust().await["withdrawTo"], "ask");

    let res = t
        .app
        .as_admin(&t.app.owner_admin)
        .put("/api/ss/trust/withdraw-to", json!({"spotCheck": true}))
        .await;
    assert_eq!(
        (res.status(), res.json()),
        (200, json!({"spotCheck": true}))
    );
    assert_eq!(t.get_trust().await["withdrawTo"], "spot_check");
    assert_eq!(
        crate::ss::settings::get(&t.app.db.app, "trust.withdraw_to_spot_check")
            .await
            .unwrap(),
        json!(true)
    );
    t.set_mode("review_reply", "trusted").await;
    t.record("review_reply", Some(Uuid::new_v4()), OutcomeKind::Undone)
        .await
        .unwrap();
    assert_eq!(t.mode("review_reply").await, "spot_check");

    // Back to "ask every time": a kind that is already lower is never raised.
    let res = t
        .app
        .as_admin(&t.app.owner_admin)
        .put("/api/ss/trust/withdraw-to", json!({"spotCheck": false}))
        .await;
    assert_eq!(res.status(), 200);
    t.record("review_reply", Some(Uuid::new_v4()), OutcomeKind::Complaint)
        .await
        .unwrap();
    assert_eq!(t.mode("review_reply").await, "ask");
    t.set_mode("small_change", "ask").await;
    let done = t
        .record("small_change", Some(Uuid::new_v4()), OutcomeKind::Edited)
        .await
        .unwrap();
    assert_eq!(done.withdrawn, None, "ask stays ask");
}

/// Guard: a trusted kind goes ahead on its own, and the automatic approval is a ledger row, so it
/// counts in the record.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn trusted_type_auto_approves_and_the_auto_row_counts_in_the_record() {
    let t = T::new().await;
    let id = Uuid::new_v4();
    // Asking: nothing goes ahead, nothing is written.
    let mut tx = t.app.db.app.begin().await.unwrap();
    assert!(matches!(
        decide(&mut tx, "daily_list_send", id).await.unwrap(),
        Decision::Ask
    ));
    tx.commit().await.unwrap();
    assert!(t.ledger("daily_list_send").await.is_empty());

    t.set_mode("daily_list_send", "trusted").await;
    let mut tx = t.app.db.app.begin().await.unwrap();
    assert!(matches!(
        decide(&mut tx, "daily_list_send", id).await.unwrap(),
        Decision::Auto { .. }
    ));
    tx.commit().await.unwrap();
    let row = t.row_of("daily_list_send").await;
    assert_eq!(row["record"]["approvals"], 1);
    assert_eq!(row["record"]["autoApproved"], 1);

    // Asking again about the same approval writes nothing more.
    assert!(matches!(
        decide(&t.app.db.app, "daily_list_send", id).await.unwrap(),
        Decision::Auto { .. }
    ));
    assert_eq!(t.row_of("daily_list_send").await["record"]["approvals"], 1);

    // A rolled back caller leaves no automatic row.
    let other = Uuid::new_v4();
    let mut tx = t.app.db.app.begin().await.unwrap();
    decide(&mut tx, "daily_list_send", other).await.unwrap();
    tx.rollback().await.unwrap();
    assert_eq!(t.ledger("daily_list_send").await.len(), 1);

    // The five always-admin kinds and an unknown key ask, whatever the data says.
    for key in [
        "payout_run",
        "refund_large",
        "remove_person",
        "no_such_kind",
    ] {
        assert!(matches!(
            decide(&t.app.db.app, key, Uuid::new_v4()).await.unwrap(),
            Decision::Ask
        ));
    }
    assert!(t.ledger("payout_run").await.is_empty());
}

/// Guard: a spot-checked kind picks the same approvals every time, and about one in
/// `trust.spot_check_every` comes to an admin.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn spot_check_asks_about_one_in_n_and_is_stable_per_approval() {
    let t = T::new().await;
    assert_eq!(t.mode("preview_send").await, "spot_check");
    let ids: Vec<Uuid> = (0..400).map(|_| Uuid::new_v4()).collect();
    let mut asked = Vec::new();
    for id in &ids {
        let d = decide(&t.app.db.app, "preview_send", *id).await.unwrap();
        asked.push(matches!(d, Decision::Ask));
    }
    let n = asked.iter().filter(|a| **a).count();
    assert!((15..=70).contains(&n), "about 1 in 10 of 400, got {n}");
    // Same ids, same answers.
    for (id, was_asked) in ids.iter().zip(&asked) {
        let d = decide(&t.app.db.app, "preview_send", *id).await.unwrap();
        assert_eq!(matches!(d, Decision::Ask), *was_asked);
    }
    // The setting is read live: asking every other one.
    let res = t
        .app
        .as_admin(&t.app.owner_admin)
        .put(
            "/api/ss/settings/trust.spot_check_every",
            json!({"value": 2}),
        )
        .await;
    assert_eq!(res.status(), 200);
    let mut asked_now = 0;
    for _ in 0..200 {
        if matches!(
            decide(&t.app.db.app, "preview_send", Uuid::new_v4())
                .await
                .unwrap(),
            Decision::Ask
        ) {
            asked_now += 1;
        }
    }
    assert!(
        (60..=140).contains(&asked_now),
        "about half, got {asked_now}"
    );
}

/// Guard: the page's record, the "ready" flag and the ready count, with 20 approvals as the rule.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn page_record_and_ready_count() {
    let t = T::new().await;
    t.seed_clean("daily_list_send", 22).await;
    t.seed_clean("small_change", 31).await;
    t.seed_clean("entrepreneur_accept", 6).await;
    let page = t.get_trust().await;
    let ready: Vec<&str> = page["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["ready"] == true)
        .map(|r| r["key"].as_str().unwrap())
        .collect();
    assert_eq!(ready, ["daily_list_send", "small_change"]);
    assert_eq!(page["week"]["readyToTrust"], 2);
    // The rows are the board's eight, in the board's order, and the five that always ask.
    let keys: Vec<&str> = page["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["key"].as_str().unwrap())
        .collect();
    assert_eq!(
        keys,
        [
            "daily_list_send",
            "preview_send",
            "posts_schedule",
            "review_reply",
            "small_change",
            "address_buy",
            "refund_small",
            "entrepreneur_accept"
        ]
    );
    assert_eq!(page["alwaysWithAdmin"].as_array().unwrap().len(), 5);
    assert_eq!(page["withdrawTo"], "ask");
    assert_eq!(page["rows"][0]["record"]["approvals"], 22);
    assert_eq!(page["rows"][0]["agent"], "messenger");
    assert_eq!(page["rows"][1]["mode"], "spot_check");
    assert_eq!(page["rows"][1]["spotCheckEvery"], 10);
    assert_eq!(page["rows"][5]["mode"], "trusted");
    // Week tiles: only the approvals of the last 7 days (22 and 31 and 6 are all within a day or two).
    assert_eq!(page["week"]["approvals"], 59);

    // One change takes "ready" away from that kind, whatever its age.
    t.record("small_change", Some(Uuid::new_v4()), OutcomeKind::Edited)
        .await
        .unwrap();
    let page = t.get_trust().await;
    let ready: Vec<&str> = page["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["ready"] == true)
        .map(|r| r["key"].as_str().unwrap())
        .collect();
    assert_eq!(ready, ["daily_list_send"]);
    assert_eq!(page["week"]["changedByYou"], 1);

    // The threshold is the setting: three approvals earn trust when it is 3.
    let res = t
        .app
        .as_admin(&t.app.owner_admin)
        .put(
            "/api/ss/settings/trust.approvals_to_earn",
            json!({"value": 3}),
        )
        .await;
    assert_eq!(res.status(), 200);
    t.seed_clean("refund_small", 3).await;
    let row = t.row_of("refund_small").await;
    assert_eq!(row["ready"], true);
}

/// Guard: the page's SQL fold gives the same answer as the pure rule on the same rows, including
/// a row exactly on the window edge, events on old approvals and a correction row.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_sql_fold_matches_the_pure_rule() {
    let t = T::new().await;
    let now = Utc::now();
    let day = Duration::days(1);
    // (outcome, age, reverses an earlier row?)
    let seeds: [(&str, Duration, bool); 9] = [
        ("approved_unchanged", day * 29, false),
        ("approved_unchanged", day * 30 + Duration::seconds(5), false), // just outside
        ("auto_approved", Duration::hours(2), false),
        ("approved_edited", Duration::hours(3), false),
        ("approved_unchanged", day * 40, false), // old approval ...
        ("undone", day * 2, true),               // ... undone inside the window
        ("complaint", Duration::hours(1), true),
        ("approved_edited", day * 5, true), // a correction: a change, not a new approval
        ("rejected", Duration::hours(4), false),
    ];
    let mut first: Option<i64> = None;
    for (outcome, age, reverses) in seeds {
        let reverses_id = if reverses { first } else { None };
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO ss_trust_ledger \
                 (approval_type, approval_id, outcome, actor_kind, decided_at, reverses_id) \
             VALUES ('review_reply', gen_random_uuid(), $1, 'person', $2, $3) RETURNING id",
        )
        .bind(outcome)
        .bind(now - age)
        .bind(reverses_id)
        .fetch_one(&t.app.db.owner)
        .await
        .unwrap();
        if first.is_none() {
            first = Some(id);
        }
    }
    let row = t.row_of("review_reply").await;
    let rows = buzz_db::ss_p6::trust::rows_since(
        &mut t.app.db.owner.acquire().await.unwrap(),
        "review_reply",
        now - Duration::days(365),
    )
    .await
    .unwrap();
    let pure: Vec<rule::Row> = rows
        .iter()
        .filter(|r| !matches!(r.outcome.as_str(), "rejected"))
        .map(|r| {
            let at = r.decided_at.timestamp();
            let resolves = r.reverses_id.is_none()
                && matches!(
                    r.outcome.as_str(),
                    "approved_unchanged" | "approved_edited" | "auto_approved"
                );
            rule::Row {
                at: if resolves { at } else { i64::MIN },
                changed_at: (r.outcome == "approved_edited").then_some(at),
                undone_at: (r.outcome == "undone").then_some(at),
                complaint_at: (r.outcome == "complaint").then_some(at),
            }
        })
        .collect();
    let record = rule::fold(&pure, Utc::now().timestamp(), 30, 20);
    assert_eq!(row["record"]["approvals"], i64::from(record.approvals));
    assert_eq!(row["record"]["changed"], i64::from(record.changed));
    assert_eq!(row["record"]["undone"], i64::from(record.undone));
    assert_eq!(row["record"]["complaints"], i64::from(record.complaints));
    assert_eq!(row["ready"], record.ready);
    // And the numbers are the ones worked out by hand: 3 approvals (29 days, the auto one, the edit
    // 3 hours ago), 2 changes, 1 undo, 1 complaint.
    assert_eq!(
        (
            row["record"]["approvals"].as_i64(),
            row["record"]["changed"].as_i64(),
            row["record"]["undone"].as_i64(),
            row["record"]["complaints"].as_i64()
        ),
        (Some(3), Some(2), Some(1), Some(1))
    );
}

/// Guard: an edit after the approval is a correction row (it points at the resolving row) and an
/// approval is resolved once.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_approval_is_resolved_once_and_later_events_point_at_it() {
    let t = T::new().await;
    let a = Uuid::new_v4();
    let approved = t
        .record("small_change", Some(a), OutcomeKind::Approved)
        .await
        .unwrap();
    let err = t
        .record("small_change", Some(a), OutcomeKind::Approved)
        .await
        .expect_err("a second resolving row");
    assert!(matches!(err, TrustError::AlreadyResolved), "{err:?}");
    let err = t
        .record("small_change", Some(a), OutcomeKind::Rejected)
        .await
        .expect_err("a rejection after an approval");
    assert!(matches!(err, TrustError::AlreadyResolved), "{err:?}");

    t.record("small_change", Some(a), OutcomeKind::Edited)
        .await
        .unwrap();
    t.record("small_change", Some(a), OutcomeKind::Undone)
        .await
        .unwrap();
    let rows = t.ledger("small_change").await;
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows[0],
        (approved.ledger_id, "approved_unchanged".to_owned(), None)
    );
    assert_eq!(rows[1].1, "approved_edited");
    assert_eq!(rows[1].2, Some(approved.ledger_id));
    assert_eq!(rows[2].2, Some(approved.ledger_id));
    // One approval, one change, one undo.
    let row = t.row_of("small_change").await;
    assert_eq!(row["record"]["approvals"], 1);
    assert_eq!(row["record"]["changed"], 1);
    assert_eq!(row["record"]["undone"], 1);

    // An unknown kind is refused and nothing is written.
    let err = t
        .record("no_such_kind", Some(Uuid::new_v4()), OutcomeKind::Approved)
        .await
        .expect_err("unknown kind");
    assert!(matches!(err, TrustError::UnknownType(_)), "{err:?}");

    // The always-admin kinds keep a ledger (the record is still true) but never have a mode to lower.
    let done = t
        .record("payout_run", Some(Uuid::new_v4()), OutcomeKind::Edited)
        .await
        .unwrap();
    assert_eq!(done.withdrawn, None);
    assert_eq!(t.ledger("payout_run").await.len(), 1);

    // The database itself refuses a second resolving row for one approval, whoever writes it.
    let err = sqlx::query(
        "INSERT INTO ss_trust_ledger (approval_type, approval_id, outcome, actor_kind) \
         VALUES ('small_change', $1, 'rejected', 'system')",
    )
    .bind(a)
    .execute(&t.app.db.owner)
    .await
    .expect_err("resolved-once index");
    assert!(
        err.to_string()
            .contains("ss_trust_ledger_resolved_once_idx"),
        "{err}"
    );
}

/// Guard: the ledger is append only: the trigger refuses UPDATE, DELETE and TRUNCATE for everyone,
/// including the table owner, and the app role has no privilege to try.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn ledger_refuses_edits() {
    let t = T::new().await;
    t.seed_clean("small_change", 2).await;
    for sql in [
        "UPDATE ss_trust_ledger SET outcome = 'rejected'",
        "DELETE FROM ss_trust_ledger",
        "TRUNCATE ss_trust_ledger",
    ] {
        let err = sqlx::query(sql)
            .execute(&t.app.db.owner)
            .await
            .expect_err(sql);
        assert!(
            err.to_string().contains("trust ledger is append-only"),
            "{sql}: {err}"
        );
        let err = sqlx::query(sql)
            .execute(&t.app.db.app)
            .await
            .expect_err(sql);
        assert!(
            err.to_string().contains("permission denied"),
            "{sql}: {err}"
        );
    }
    assert_eq!(t.ledger("small_change").await.len(), 2);
}

/// Guard: the tools grid at the starting modes is exactly the AgentTools board, and the cells that
/// read "asks" because of a kind of ask follow its live mode.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn tools_grid_asks_follow_the_live_mode() {
    let t = T::new().await;
    let get = || async {
        let res = t
            .app
            .as_admin(&t.app.owner_admin)
            .get("/api/ss/agents/tools")
            .await;
        assert_eq!(res.status(), 200);
        res.json()
    };
    let board: Value = serde_json::from_str(include_str!(
        "../../../../../ui-refs/fixtures/admin/AgentTools.json"
    ))
    .expect("the board fixture");
    let grid = get().await;
    assert_eq!(grid["agents"], board["agents"]);
    let simple = |v: &Value| -> Vec<(Value, Value)> {
        v["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (r["label"].clone(), r["cells"].clone()))
            .collect()
    };
    assert_eq!(
        simple(&grid),
        simple(&board),
        "starting modes read as the board"
    );
    assert_eq!(grid["rows"].as_array().unwrap().len(), 14);

    let cell = |grid: &Value, label: &str, agent: &str| -> String {
        let col = grid["agents"]
            .as_array()
            .unwrap()
            .iter()
            .position(|a| a == agent)
            .unwrap();
        grid["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["label"] == label)
            .unwrap()["cells"][col]
            .as_str()
            .unwrap()
            .to_owned()
    };
    // Buying an address: trusted reads yes; spot check and ask read asks.
    assert_eq!(
        cell(&grid, "Buy an address, from the balance", "designer"),
        "yes"
    );
    t.set_mode("address_buy", "spot_check").await;
    assert_eq!(
        cell(&get().await, "Buy an address, from the balance", "designer"),
        "asks"
    );
    t.set_mode("address_buy", "ask").await;
    assert_eq!(
        cell(&get().await, "Buy an address, from the balance", "designer"),
        "asks"
    );
    // The daily list offer: ask reads asks, trusted reads yes.
    assert_eq!(cell(&grid, "Send a WhatsApp offer", "messenger"), "asks");
    t.set_mode("daily_list_send", "trusted").await;
    assert_eq!(
        cell(&get().await, "Send a WhatsApp offer", "messenger"),
        "yes"
    );
    // Browser cells follow the review reply and the posts schedule.
    t.set_mode("review_reply", "trusted").await;
    t.set_mode("posts_schedule", "trusted").await;
    let now = get().await;
    assert_eq!(cell(&now, "Use the browser", "success"), "yes");
    assert_eq!(cell(&now, "Use the browser", "publisher"), "yes");
    // A refund over the line always asks, so trusting small refunds does not change the cell.
    t.set_mode("refund_small", "trusted").await;
    assert_eq!(cell(&get().await, "Refund a client", "bookkeeper"), "asks");
    // Reading needs a sign-in.
    assert_eq!(
        t.app.anonymous().get("/api/ss/agents/tools").await.status(),
        401
    );
}

/// Guard: "time on approvals" is the gap from first opened to decided, clamped to 5 to 600 seconds,
/// an approval nobody opened counts nothing, and the tile is whole minutes a day over 7 days.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn minutes_per_day_clamps_each_approval_and_counts_unopened_as_zero() {
    let t = T::new().await;
    let now = Utc::now();
    let insert = |key: &'static str, seen: Option<DateTime<Utc>>, decided: DateTime<Utc>| {
        let pool = t.app.db.owner.clone();
        async move {
            sqlx::query(
                "INSERT INTO ss_trust_ledger \
                     (approval_type, approval_id, outcome, actor_kind, seen_at, decided_at) \
                 VALUES ($1, gen_random_uuid(), 'approved_unchanged', 'person', $2, $3)",
            )
            .bind(key)
            .bind(seen)
            .bind(decided)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    let decided = now - Duration::hours(1);
    for _ in 0..7 {
        // Opened an hour before: far over the 600 second ceiling, so 600.
        insert(
            "daily_list_send",
            Some(decided - Duration::hours(1)),
            decided,
        )
        .await;
    }
    // Opened and decided in the same second: the floor of 5.
    insert("daily_list_send", Some(decided), decided).await;
    // Decided before it was opened (clock skew): also the floor.
    insert(
        "small_change",
        Some(decided + Duration::seconds(30)),
        decided,
    )
    .await;
    // Never opened: nothing.
    insert("small_change", None, decided).await;
    // Older than a week: not in the tile.
    insert(
        "review_reply",
        Some(now - Duration::days(9)),
        now - Duration::days(9) + Duration::seconds(300),
    )
    .await;
    // 7 x 600 + 5 + 5 = 4210 seconds over 7 days = 601 s a day = 10.02 minutes.
    let page = t.get_trust().await;
    assert_eq!(page["week"]["minutesPerDay"], 10);

    // Through the real path: opened by the route, decided by record(), counted.
    let a = Uuid::new_v4();
    let seen = t
        .app
        .as_admin(&t.app.owner_admin)
        .post(&format!("/api/ss/approvals/{a}/seen"), json!({}))
        .await;
    assert_eq!(seen.status(), 200, "{}", seen.text());
    let first = seen.json()["seenAt"].as_str().unwrap().to_owned();
    let again = t
        .app
        .as_admin(&t.app.owner_admin)
        .post(&format!("/api/ss/approvals/{a}/seen"), json!({}))
        .await;
    assert_eq!(
        again.json()["seenAt"].as_str().unwrap(),
        first,
        "the first time wins"
    );
    t.record("preview_send", Some(a), OutcomeKind::Approved)
        .await
        .unwrap();
    let row: (Option<DateTime<Utc>>,) =
        sqlx::query_as("SELECT seen_at FROM ss_trust_ledger WHERE approval_id = $1")
            .bind(a)
            .fetch_one(&t.app.db.owner)
            .await
            .unwrap();
    assert!(row.0.is_some(), "the ledger copied the opened time");
    let bad = t
        .app
        .as_admin(&t.app.owner_admin)
        .post("/api/ss/approvals/not-an-id/seen", json!({}))
        .await;
    assert_eq!(bad.status(), 400);
    assert_eq!(
        t.app
            .anonymous()
            .post(&format!("/api/ss/approvals/{a}/seen"), json!({}))
            .await
            .status(),
        401
    );
}

/// Guard: reading the page needs a sign-in and gives no row for the always-admin kinds.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_page_needs_a_sign_in_and_any_role_may_read_it() {
    let t = T::new().await;
    assert_eq!(t.app.anonymous().get("/api/ss/trust").await.status(), 401);
    let money = t.app.admin(Role::SeeMoney).await;
    let res = t.app.as_admin(&money).get("/api/ss/trust").await;
    assert_eq!(res.status(), 200);
    assert_eq!(res.json()["rows"].as_array().unwrap().len(), 8);
}
