//! Proofs for the Phase 3 settings catalogue as the relay serves it.
//!
//! The pure table (every key's default, kind and range) is tested beside the registry in
//! `buzz_core::ss::p3_settings`. Here: who may change which key, that a change is versioned and
//! logged, and that the registry files list nothing by accident.
//!
//! The Postgres tests sit in `postgres_tests` and are `#[ignore = "requires Postgres"]`; run them
//! with `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`.

use buzz_core::ss::p3_settings;
use buzz_core::ss::roles::{Permission, Role};

use crate::ss::settings::permission_for;

/// The permission each Phase 3 key asks for, as the settings brief states it.
const ASKS: [(&str, Permission); 8] = [
    (
        "plans.plan1.price_cents",
        Permission::ChangePricesCommission,
    ),
    ("billing.cycle_day", Permission::ChangePricesCommission),
    (
        "designer.tries_before_hold",
        Permission::ChangeAgentInstructions,
    ),
    (
        "support.answer_within_hours",
        Permission::ChangeAgentInstructions,
    ),
    (
        "computers.giveback_minutes",
        Permission::ConnectAccountsInviteAdmins,
    ),
    (
        "computers.lease_beats",
        Permission::ConnectAccountsInviteAdmins,
    ),
    (
        "payfast.card_enabled",
        Permission::ConnectAccountsInviteAdmins,
    ),
    (
        "payfast.debit_order_enabled",
        Permission::ConnectAccountsInviteAdmins,
    ),
];

fn asks(key: &str) -> Option<Permission> {
    permission_for(buzz_core::ss::settings::def(key).expect("a registered key"))
}

/// The three areas the brief names, key by key; and Phase 1's computers keys keep theirs.
#[test]
fn p3_settings_permissions_by_area() {
    for (key, permission) in ASKS {
        assert_eq!(asks(key), Some(permission), "{key}");
    }
    for key in [
        "computers.takeover_minutes",
        "computers.offline_alert_minutes",
        "computers.heartbeat_seconds",
    ] {
        assert_eq!(
            asks(key),
            Some(Permission::ChangeAgentInstructions),
            "{key}"
        );
    }
}

/// Every Phase 3 key is closed to a role that holds none of the three permissions it could ask
/// for, and open to Everything. A key with no permission would be closed to everyone, so every
/// key must have one.
#[test]
fn p3_settings_every_key_has_a_permission_and_run_the_day_holds_none() {
    for d in p3_settings::defs() {
        let permission = permission_for(d).unwrap_or_else(|| panic!("{} has no permission", d.key));
        assert!(Role::Everything.allows(permission), "{}", d.key);
        assert!(!Role::RunTheDay.allows(permission), "{}", d.key);
        assert!(!Role::SeeMoney.allows(permission), "{}", d.key);
    }
}

/// A worker name is the log label and the lock key, so two workers must never share one.
#[test]
fn p3_settings_worker_names_are_unique() {
    let workers = super::workers();
    let mut names: Vec<_> = workers.iter().map(|w| w.name).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), workers.len(), "two workers share a name");
}

mod postgres_tests {
    use axum::http::StatusCode;
    use buzz_core::ss::p3_settings;
    use buzz_core::ss::roles::Role;
    use serde_json::{json, Value};

    use crate::ss::activity::Actor;
    use crate::ss::settings;
    use crate::ss::test_support::{TestApp, TestClient};

    async fn put(client: &TestClient, key: &str, body: Value) -> (StatusCode, Value) {
        let r = client.put(&format!("/api/ss/settings/{key}"), body).await;
        (StatusCode::from_u16(r.status()).expect("status"), r.json())
    }

    async fn get(client: &TestClient, key: &str) -> (StatusCode, Value) {
        let r = client.get(&format!("/api/ss/settings/{key}")).await;
        (StatusCode::from_u16(r.status()).expect("status"), r.json())
    }

    /// Every Phase 3 key reads as its default at version 1 before anyone changes it, over HTTP,
    /// with no migration needed.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn p3_settings_defaults_read_as_version_one() {
        let t = TestApp::new().await;
        let client = t.as_admin(&t.owner_admin);
        for d in p3_settings::defs() {
            let (status, body) = get(&client, d.key).await;
            assert_eq!(status, StatusCode::OK, "{}", d.key);
            assert_eq!(
                body,
                json!({"key": d.key, "value": d.default, "version": 1}),
                "{}",
                d.key
            );
        }
    }

    /// Guard: `permission_for` over HTTP. A Run the day admin (and a See money admin) gets 403
    /// `not_allowed` on every Phase 3 key, nothing changes and nothing is logged; Everything is
    /// let through.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn p3_settings_run_the_day_is_refused_on_every_key() {
        let t = TestApp::new().await;
        for role in [Role::RunTheDay, Role::SeeMoney] {
            let admin = t.admin(role).await;
            let client = t.as_admin(&admin);
            for d in p3_settings::defs() {
                let (status, body) = put(&client, d.key, json!({"value": d.default})).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{role:?} {}", d.key);
                assert_eq!(body["error"], "not_allowed", "{role:?} {}", d.key);
            }
        }
        assert_eq!(t.db.activity_count().await, 0, "a refusal logs nothing");
        for d in p3_settings::defs() {
            let (version, value) = settings::get_versioned(&t.db.app, d.key).await.unwrap();
            assert_eq!((version, value), (1, d.default.clone()), "{}", d.key);
        }

        let owner = t.as_admin(&t.owner_admin);
        for (key, value) in [
            ("plans.plan1.price_cents", json!(55_000)),
            ("billing.cycle_day", json!(20)),
            ("designer.tries_before_hold", json!(4)),
            ("support.answer_within_hours", json!(6)),
            ("computers.lease_beats", json!(4)),
            ("payfast.debit_order_enabled", json!(true)),
        ] {
            let (status, body) = put(&owner, key, json!({"value": value})).await;
            assert_eq!(status, StatusCode::OK, "{key}: {body}");
            assert_eq!(body["version"], 2, "{key}");
        }
    }

    /// Each change writes `setting.changed` with `{key, from, to}` and bumps the version.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn p3_settings_changes_are_logged_and_versioned() {
        let t = TestApp::new().await;
        let client = t.as_admin(&t.owner_admin);

        let (status, body) = put(&client, "billing.cycle_day", json!({"value": 20})).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            json!({"key": "billing.cycle_day", "value": 20, "version": 2})
        );
        let line = t.db.last_activity().await;
        assert_eq!(line.action, "setting.changed");
        assert_eq!(
            line.details,
            json!({"key": "billing.cycle_day", "from": 25, "to": 20})
        );
        assert_eq!(line.actor_kind, "person");
        assert_eq!(line.actor_id, Some(t.owner_admin.id.to_string()));
        assert_eq!(line.target_kind, "setting");
        assert_eq!(line.target_id, "billing.cycle_day");

        let (status, body) = put(&client, "billing.cycle_day", json!({"value": 21})).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["version"], 3);
        let line = t.db.last_activity().await;
        assert_eq!(
            line.details,
            json!({"key": "billing.cycle_day", "from": 20, "to": 21})
        );
        assert_eq!(t.db.activity_count().await, 2);

        let (_, now) = get(&client, "billing.cycle_day").await;
        assert_eq!(now["value"], 21);
        assert_eq!(now["version"], 3);

        // A change made inside the caller's own transaction (how later tasks change money
        // settings next to their own writes) is logged the same way.
        let mut tx = t.db.app.begin().await.unwrap();
        let v = settings::set_in_tx(
            &mut *tx,
            "plans.buyout_cents",
            json!(450_000),
            Actor::admin(t.owner_admin.id),
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        assert_eq!(v, 2);
        assert_eq!(
            t.db.last_activity().await.details,
            json!({"key": "plans.buyout_cents", "from": 500_000, "to": 450_000})
        );
    }

    /// Out of range over HTTP: the two examples the plan names, plus a bad word and a bad type.
    /// Nothing is stored and nothing is logged for a refusal.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn p3_settings_out_of_range_is_refused_and_stores_nothing() {
        let t = TestApp::new().await;
        let client = t.as_admin(&t.owner_admin);

        let (status, body) = put(&client, "billing.cycle_day", json!({"value": 29})).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["code"], "out_of_range");
        assert_eq!(
            (body["min"].as_i64(), body["max"].as_i64()),
            (Some(1), Some(28))
        );
        let (status, _) = put(&client, "billing.cycle_day", json!({"value": 28})).await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = put(&client, "billing.month_days", json!({"value": 31})).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["code"], "out_of_range");

        let (status, body) = put(&client, "preview.confirm_method", json!({"value": "sms"})).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["code"], "wrong_type");
        let (status, _) = put(
            &client,
            "preview.confirm_method",
            json!({"value": "whatsapp_only"}),
        )
        .await;
        assert_eq!(status, StatusCode::OK);

        let (status, body) = put(&client, "plans.plan2.price_cents", json!({"value": -1})).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["code"], "out_of_range");
        let (status, body) = put(&client, "payfast.card_enabled", json!({"value": "yes"})).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["code"], "wrong_type");

        // Only the two accepted changes were logged.
        assert_eq!(t.db.activity_count().await, 2);
        for key in [
            "billing.month_days",
            "plans.plan2.price_cents",
            "payfast.card_enabled",
        ] {
            let (version, _) = settings::get_versioned(&t.db.app, key).await.unwrap();
            assert_eq!(version, 1, "{key} stayed at its default");
        }
    }

    /// Keys another phase owns are not in this catalogue: Phase 2's notices keys are unknown
    /// here until Phase 2 registers them, and Phase 3 does not shadow them.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn p3_settings_second_notice_key_is_the_only_notices_key() {
        let t = TestApp::new().await;
        let client = t.as_admin(&t.owner_admin);
        let (status, body) = get(&client, "notices.second_after_minutes").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["value"], 120);
        let notices: Vec<_> = p3_settings::defs()
            .iter()
            .filter(|d| d.key.starts_with("notices."))
            .map(|d| d.key)
            .collect();
        assert_eq!(notices, ["notices.second_after_minutes"]);
    }
}
