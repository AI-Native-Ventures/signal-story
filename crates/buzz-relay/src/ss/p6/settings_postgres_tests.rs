//! Postgres-backed proofs for the Phase 6 settings, through the real settings routes.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name contains `postgres_tests`).

use buzz_core::ss::p6::settings::p6_defs;
use buzz_core::ss::roles::Role;
use serde_json::json;

use crate::ss::settings;
use crate::ss::test_support::TestApp;

/// Guard: `permission_for` falls through to `p6_permission`. Without it a budget key has no
/// permission and nobody, not even Everything, can change it (and the 200 below fails).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn run_the_day_cannot_change_a_budget_setting() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    let res = t
        .as_admin(&thabo)
        .put(
            "/api/ss/settings/budgets.warn_percent",
            json!({"value": 70}),
        )
        .await;
    assert_eq!(
        (
            res.status(),
            res.json()["error"].as_str().map(str::to_owned)
        ),
        (403, Some("not_allowed".to_owned()))
    );
    // A refusal changes nothing and logs nothing.
    assert_eq!(t.db.activity_count().await, 0);
    assert_eq!(
        settings::get(&t.db.app, "budgets.warn_percent")
            .await
            .unwrap(),
        json!(80)
    );

    let res = t
        .as_admin(&t.owner_admin)
        .put(
            "/api/ss/settings/budgets.warn_percent",
            json!({"value": 70}),
        )
        .await;
    assert_eq!(res.status(), 200);
    assert_eq!(
        res.json(),
        json!({"key": "budgets.warn_percent", "value": 70, "version": 2})
    );
    assert_eq!(
        t.db.last_activity().await.details,
        json!({"key": "budgets.warn_percent", "from": 80, "to": 70})
    );
}

/// Guard: the stand-in and chat-language keys are closed to a role without
/// `ConnectAccountsInviteAdmins`, and open to Everything.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn run_the_day_and_see_money_cannot_change_stand_in_or_language() {
    let t = TestApp::new().await;
    for role in [Role::RunTheDay, Role::SeeMoney] {
        let admin = t.admin(role).await;
        for (key, value) in [
            ("stand_in.daily_list_send", json!(false)),
            ("stand_in.posts_deadline_minute", json!(600)),
            ("messages.read_english_with_original", json!(false)),
            ("trust.approvals_to_earn", json!(5)),
            ("browser.address_cap_cents", json!(50_000)),
            ("failures.retries", json!(3)),
        ] {
            let res = t
                .as_admin(&admin)
                .put(
                    &format!("/api/ss/settings/{key}"),
                    json!({ "value": value }),
                )
                .await;
            assert_eq!(res.status(), 403, "{role:?} {key}");
        }
    }
    assert_eq!(t.db.activity_count().await, 0);
    let res = t
        .as_admin(&t.owner_admin)
        .put(
            "/api/ss/settings/stand_in.daily_list_send",
            json!({"value": false}),
        )
        .await;
    assert_eq!(res.status(), 200);
}

/// Guard: the `Int` ranges registered for the new keys. A refused value stores nothing.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn out_of_range_is_refused() {
    let t = TestApp::new().await;
    let client = t.as_admin(&t.owner_admin);
    for (key, bad, min, max) in [
        ("failures.retries", 6, 0, 5),
        ("trust.spot_check_every", 1, 2, 100),
    ] {
        let res = client
            .put(&format!("/api/ss/settings/{key}"), json!({ "value": bad }))
            .await;
        assert_eq!(res.status(), 422, "{key}");
        let body = res.json();
        assert_eq!(body["code"], "out_of_range", "{key}");
        assert_eq!(
            (body["min"].as_i64(), body["max"].as_i64()),
            (Some(min), Some(max))
        );
    }
    let res = client
        .put("/api/ss/settings/failures.retries", json!({"value": "two"}))
        .await;
    assert_eq!(
        (res.status(), res.json()["code"].clone()),
        (422, json!("wrong_type"))
    );
    assert_eq!(t.db.activity_count().await, 0);
    assert_eq!(
        settings::get(&t.db.app, "failures.retries").await.unwrap(),
        json!(2)
    );
    // The edges of the range are allowed.
    for (key, ok) in [("failures.retries", 5), ("trust.spot_check_every", 2)] {
        let res = client
            .put(&format!("/api/ss/settings/{key}"), json!({ "value": ok }))
            .await;
        assert_eq!(res.status(), 200, "{key}");
    }
}

/// Guard: `DEFS` chains `p6_defs()`. Every Phase 6 key reads as its default at version 1 through
/// the real route, so a key missing from the registry would answer 404 here.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn every_p6_setting_reads_its_default_at_version_one() {
    let t = TestApp::new().await;
    let client = t.as_admin(&t.owner_admin);
    for def in p6_defs() {
        let res = client.get(&format!("/api/ss/settings/{}", def.key)).await;
        assert_eq!(res.status(), 200, "{}", def.key);
        assert_eq!(
            res.json(),
            json!({"key": def.key, "value": def.default, "version": 1}),
            "{}",
            def.key
        );
    }
}
