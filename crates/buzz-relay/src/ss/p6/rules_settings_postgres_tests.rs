//! Postgres-backed proofs for the Rules and timers batch, through the real routes and tables.
//!
//! The registry of allowed keys is built in each test from keys that exist on every build of this
//! phase (the Phase 1, 3 and 5 keys), so the all-or-nothing, version and permission behaviour is
//! proved here without waiting for the Phase 2 keys. The window check (`outreach.send_start` and
//! `outreach.send_end`) is bound to the two business text keys for the same reason; the standard
//! registry's wiring of the real keys is checked in `registry.rs`, and the final test below runs the
//! plan's own scenario through the standard registry once Phase 2's keys are registered.
//!
//! Each test names the guard it depends on; removing that guard makes the test fail.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name ends in `postgres_tests`).

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::extract::{Request, State};
use axum::http::Method;
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::Router;
use buzz_core::ss::roles::{Permission, Role};
use buzz_core::ss::settings as registry_of_settings;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::rules_settings::api;
use super::rules_settings::{RulesRegistry, RulesState};
use crate::ss::permission::load_current_admin;
use crate::ss::settings;
use crate::ss::test_support::{TestAdmin, TestApp};

const DEVICE: &str = "x-test-device";

async fn sign_in(State(pool): State<sqlx::PgPool>, mut request: Request, next: Next) -> Response {
    let device = request
        .headers()
        .get(DEVICE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    if let Some(device) = device {
        if let Ok(Some(admin)) = load_current_admin(&pool, &device).await {
            request.extensions_mut().insert(admin);
        }
    }
    next.run(request).await
}

/// The test registry: three base keys, and a window over two text keys that stand in for
/// `outreach.send_start` and `outreach.send_end`. It holds no permission: what each key asks for is
/// `batch_permission_for` (the one registry), exactly as in production.
fn test_registry() -> RulesRegistry {
    RulesRegistry::empty()
        .allow("computers.takeover_minutes")
        .allow("connections.check_interval_minutes")
        .allow("calls.max_tries")
        .allow_sending_window("business.trading_name", "business.company")
}

struct Rig {
    app: TestApp,
    router: Router,
}

impl Rig {
    async fn new(registry: RulesRegistry) -> Self {
        Self::with_state(registry, Permission::ChangeAgentInstructions).await
    }

    async fn with_state(registry: RulesRegistry, batch_permission: Permission) -> Self {
        Self::with_key_permission(
            registry,
            batch_permission,
            crate::ss::settings::batch_permission_for,
        )
        .await
    }

    async fn with_key_permission(
        registry: RulesRegistry,
        batch_permission: Permission,
        key_permission: fn(&buzz_core::ss::settings::SettingDef) -> Option<Permission>,
    ) -> Self {
        let app = TestApp::new().await;
        let router = api::router(RulesState {
            pool: app.db.app.clone(),
            registry: Arc::new(registry),
            batch_permission,
            key_permission,
        })
        .layer(middleware::from_fn_with_state(app.db.app.clone(), sign_in));
        Self { app, router }
    }

    async fn send(
        &self,
        who: Option<&TestAdmin>,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> (u16, Value) {
        let mut request = Request::builder().method(method).uri(uri);
        if let Some(admin) = who {
            request = request.header(DEVICE, &admin.device);
        }
        let body = match body {
            Some(value) => {
                request = request.header("content-type", "application/json");
                Body::from(value.to_string())
            }
            None => Body::empty(),
        };
        let response = self
            .router
            .clone()
            .oneshot(request.body(body).expect("build the request"))
            .await
            .expect("the router answers");
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("read the body");
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    async fn batch_as(&self, who: Option<&TestAdmin>, changes: Value) -> (u16, Value) {
        self.send(
            who,
            Method::POST,
            "/api/ss/rules/settings/batch",
            Some(json!({ "changes": changes })),
        )
        .await
    }

    async fn batch(&self, changes: Value) -> (u16, Value) {
        self.batch_as(Some(&self.app.owner_admin), changes).await
    }

    async fn value(&self, key: &str) -> Value {
        settings::get(&self.app.db.app, key)
            .await
            .expect("read a setting")
    }

    async fn version(&self, key: &str) -> i32 {
        settings::get_versioned(&self.app.db.app, key)
            .await
            .expect("read a setting")
            .0
    }

    async fn changed_lines(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = 'setting.changed'")
            .fetch_one(&self.app.db.owner)
            .await
            .expect("count the lines")
    }
}

/// Guard: all or nothing. The second change is out of range, so the first is not saved and no
/// line is written; the error names the bad key and only that key.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_batch_is_all_or_nothing() {
    let rig = Rig::new(test_registry()).await;
    let (status, body) = rig
        .batch(json!([
            {"key": "computers.takeover_minutes", "value": 48, "expectedVersion": 1},
            {"key": "calls.max_tries", "value": 99, "expectedVersion": 1},
        ]))
        .await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["errors"].as_array().unwrap().len(), 1);
    assert_eq!(body["errors"][0]["key"], "calls.max_tries");
    assert_eq!(body["errors"][0]["code"], "out_of_range");
    assert_eq!(body["errors"][0]["min"], 1);
    assert_eq!(body["errors"][0]["max"], 10);
    assert_eq!(rig.value("computers.takeover_minutes").await, json!(10));
    assert_eq!(rig.version("computers.takeover_minutes").await, 1);
    assert_eq!(rig.app.db.activity_count().await, 0);

    // Every bad key gets its own error, in the order sent.
    let (status, body) = rig
        .batch(json!([
            {"key": "calls.max_tries", "value": 0, "expectedVersion": 1},
            {"key": "computers.takeover_minutes", "value": "ten", "expectedVersion": 1},
            {"key": "connections.check_interval_minutes", "value": 20, "expectedVersion": 1},
        ]))
        .await;
    assert_eq!(status, 422);
    let keys: Vec<_> = body["errors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["key"].clone())
        .collect();
    assert_eq!(
        keys,
        vec![
            json!("calls.max_tries"),
            json!("computers.takeover_minutes")
        ]
    );
    assert_eq!(body["errors"][1]["code"], "wrong_type");
    assert_eq!(rig.app.db.activity_count().await, 0);

    // Good values are saved together.
    let (status, body) = rig
        .batch(json!([
            {"key": "computers.takeover_minutes", "value": 48, "expectedVersion": 1},
            {"key": "calls.max_tries", "value": 5, "expectedVersion": 1},
        ]))
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body,
        json!({"changes": [
            {"key": "computers.takeover_minutes", "value": 48, "version": 2},
            {"key": "calls.max_tries", "value": 5, "version": 2},
        ]})
    );
    assert_eq!(rig.value("computers.takeover_minutes").await, json!(48));
    assert_eq!(rig.value("calls.max_tries").await, json!(5));
}

/// Guard: one `setting.changed` line per changed key, written in key order with `from` and `to`.
/// That they are all in one transaction is proved by the next test, where a stale key that sorts
/// last undoes the keys applied before it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_one_activity_row_per_changed_key() {
    let rig = Rig::new(test_registry()).await;
    let (status, body) = rig
        .batch(json!([
            {"key": "connections.check_interval_minutes", "value": 30, "expectedVersion": 1},
            {"key": "computers.takeover_minutes", "value": 20, "expectedVersion": 1},
            {"key": "calls.max_tries", "value": 4, "expectedVersion": 1},
        ]))
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(rig.changed_lines().await, 3);
    let details: Vec<Value> = sqlx::query_scalar(
        "SELECT detail FROM audit_log WHERE action = 'setting.changed' ORDER BY id",
    )
    .fetch_all(&rig.app.db.owner)
    .await
    .unwrap();
    // Applied in key order, and each line carries from and to.
    assert_eq!(
        details,
        vec![
            json!({"key": "calls.max_tries", "from": 3, "to": 4}),
            json!({"key": "computers.takeover_minutes", "from": 10, "to": 20}),
            json!({"key": "connections.check_interval_minutes", "from": 15, "to": 30}),
        ]
    );
}

/// Guard: a version that moved gives 409 naming the key, and nothing is changed. The stale key
/// sorts last, so the keys before it were already written inside the transaction and must be
/// undone with it: without the one transaction, `computers.takeover_minutes` would stay at 60.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_a_moved_version_gives_409_and_changes_nothing() {
    let rig = Rig::new(test_registry()).await;
    // Another admin saves connections.check_interval_minutes first.
    let (status, _) = rig
        .batch(json!([{"key": "connections.check_interval_minutes", "value": 30, "expectedVersion": 1}]))
        .await;
    assert_eq!(status, 200);
    let lines = rig.changed_lines().await;

    let (status, body) = rig
        .batch(json!([
            {"key": "calls.max_tries", "value": 8, "expectedVersion": 1},
            {"key": "computers.takeover_minutes", "value": 60, "expectedVersion": 1},
            {"key": "connections.check_interval_minutes", "value": 45, "expectedVersion": 1},
        ]))
        .await;
    assert_eq!(status, 409, "{body}");
    assert_eq!(body["error"], "stale_version");
    assert_eq!(body["key"], "connections.check_interval_minutes");
    assert_eq!(body["version"], 2);
    assert_eq!(body["value"], 30);
    assert_eq!(rig.value("calls.max_tries").await, json!(3));
    assert_eq!(rig.value("computers.takeover_minutes").await, json!(10));
    assert_eq!(
        rig.value("connections.check_interval_minutes").await,
        json!(30)
    );
    assert_eq!(rig.version("computers.takeover_minutes").await, 1);
    assert_eq!(rig.changed_lines().await, lines);

    // The same batch with the version it moved to goes through.
    let (status, _) = rig
        .batch(json!([
            {"key": "calls.max_tries", "value": 8, "expectedVersion": 1},
            {"key": "computers.takeover_minutes", "value": 60, "expectedVersion": 1},
            {"key": "connections.check_interval_minutes", "value": 45, "expectedVersion": 2},
        ]))
        .await;
    assert_eq!(status, 200);
}

/// Guard: two batches at once on the same key make one change and one 409, never two silent
/// overwrites.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_two_batches_at_once_make_one_change() {
    let rig = Rig::new(test_registry()).await;
    let one = rig.batch(json!([{"key": "calls.max_tries", "value": 4, "expectedVersion": 1}]));
    let two = rig.batch(json!([{"key": "calls.max_tries", "value": 7, "expectedVersion": 1}]));
    let (a, b) = tokio::join!(one, two);
    let mut statuses = [a.0, b.0];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409], "{a:?} {b:?}");
    assert_eq!(rig.version("calls.max_tries").await, 2);
    assert_eq!(rig.changed_lines().await, 1);
}

/// Guard: a key that is not in the registry is refused even when it is a real setting, and so is
/// one nobody registered. Neither changes anything.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_a_key_nobody_registered_is_refused() {
    let rig = Rig::new(test_registry()).await;
    for key in [
        "people.stand_in_admin_id",
        "trust.approvals_to_earn",
        "plans.plan1.price_cents",
        "nothing.like_it",
    ] {
        let (status, body) = rig
            .batch(json!([{"key": key, "value": 1, "expectedVersion": 1}]))
            .await;
        assert_eq!(status, 422, "{key}: {body}");
        assert_eq!(body["errors"][0]["key"], key);
        assert_eq!(body["errors"][0]["code"], "key_not_allowed");
    }
    // A real setting beside an allowed one: the whole batch is refused.
    let (status, _) = rig
        .batch(json!([
            {"key": "computers.takeover_minutes", "value": 30, "expectedVersion": 1},
            {"key": "trust.approvals_to_earn", "value": 5, "expectedVersion": 1},
        ]))
        .await;
    assert_eq!(status, 422);
    assert_eq!(rig.value("computers.takeover_minutes").await, json!(10));
    assert_eq!(rig.app.db.activity_count().await, 0);

    // An allowed pattern whose key nobody registered is refused as an unknown setting.
    let rig = Rig::new(RulesRegistry::empty().allow("ghost.")).await;
    let (status, body) = rig
        .batch(json!([{"key": "ghost.key", "value": 1, "expectedVersion": 1}]))
        .await;
    assert_eq!(status, 422);
    assert_eq!(body["errors"][0]["code"], "unknown_setting");
}

/// Guard: sending hours may only narrow 08:00 to 18:00, and the start must come before the end,
/// including against the end already stored when only one is sent.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_sending_hours_may_only_narrow_08_to_18() {
    let rig = Rig::new(test_registry()).await;
    let start = "business.trading_name";
    let end = "business.company";
    for (key, value, code) in [
        (start, "07:00", "outside_sending_hours"),
        (end, "18:30", "outside_sending_hours"),
        (start, "9am", "bad_time"),
        (start, "", "bad_time"),
    ] {
        let (status, body) = rig
            .batch(json!([{"key": key, "value": value, "expectedVersion": 1}]))
            .await;
        assert_eq!(status, 422, "{key} {value}: {body}");
        assert_eq!(body["errors"][0]["code"], code, "{key} {value}");
    }
    // Start at or after the end, both in the batch.
    for (a, b) in [("17:00", "09:00"), ("09:00", "09:00")] {
        let (status, body) = rig
            .batch(json!([
                {"key": start, "value": a, "expectedVersion": 1},
                {"key": end, "value": b, "expectedVersion": 1},
            ]))
            .await;
        assert_eq!(status, 422, "{a} {b}: {body}");
        assert_eq!(body["errors"][0]["code"], "window_order");
    }
    assert_eq!(rig.app.db.activity_count().await, 0);

    let (status, body) = rig
        .batch(json!([
            {"key": start, "value": "09:00", "expectedVersion": 1},
            {"key": end, "value": "17:00", "expectedVersion": 1},
        ]))
        .await;
    assert_eq!(status, 200, "{body}");
    // Only the end is sent: it is checked against the stored start, and the other way round.
    let (status, body) = rig
        .batch(json!([{"key": end, "value": "08:30", "expectedVersion": 2}]))
        .await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["errors"][0]["code"], "window_order");
    let (status, body) = rig
        .batch(json!([{"key": start, "value": "17:30", "expectedVersion": 2}]))
        .await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["errors"][0]["code"], "window_order");
    assert_eq!(rig.value(start).await, json!("09:00"));
    let (status, _) = rig
        .batch(json!([{"key": end, "value": "18:00", "expectedVersion": 2}]))
        .await;
    assert_eq!(status, 200);
}

/// Guard: more than 40 changes are refused before any key is looked at; an empty batch, a repeated
/// key and a body that is not understood are refused too.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_forty_one_keys_are_refused() {
    let rig = Rig::new(test_registry()).await;
    let many = |n: usize| -> Value {
        Value::Array(
            (0..n)
                .map(
                    |i| json!({"key": format!("computers.k{i}"), "value": 1, "expectedVersion": 1}),
                )
                .collect(),
        )
    };
    let (status, body) = rig.batch(many(41)).await;
    assert_eq!(
        (status, body["error"].clone()),
        (422, json!("too_many_changes"))
    );
    // 40 are looked at (and refused here because those keys are not allowed).
    let (status, body) = rig.batch(many(40)).await;
    assert_eq!((status, body["error"].clone()), (422, json!("invalid")));
    assert_eq!(body["errors"].as_array().unwrap().len(), 40);

    let (status, body) = rig.batch(json!([])).await;
    assert_eq!((status, body["error"].clone()), (422, json!("empty_batch")));
    let (status, body) = rig
        .batch(json!([
            {"key": "calls.max_tries", "value": 4, "expectedVersion": 1},
            {"key": "calls.max_tries", "value": 5, "expectedVersion": 1},
        ]))
        .await;
    assert_eq!(status, 422);
    assert_eq!(body["errors"][0]["code"], "duplicate_key");
    // A missing expectedVersion is not a save: the screen must say which version it loaded.
    let (status, _) = rig
        .send(
            Some(&rig.app.owner_admin),
            Method::POST,
            "/api/ss/rules/settings/batch",
            Some(json!({"changes": [{"key": "calls.max_tries", "value": 4}]})),
        )
        .await;
    assert_eq!(status, 400);
    let (status, _) = rig
        .send(
            Some(&rig.app.owner_admin),
            Method::POST,
            "/api/ss/rules/settings/batch",
            Some(json!({"nope": []})),
        )
        .await;
    assert_eq!(status, 400);
    assert_eq!(rig.app.db.activity_count().await, 0);
}

/// Guard: the batch needs `ChangeAgentInstructions`, and each key needs its owner's permission as
/// well. No role holds only one of the two today, so the second half is proved with a registry
/// that asks for a permission the role lacks.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_permission_needed_and_each_key_asks_its_own() {
    let rig = Rig::new(test_registry()).await;
    let run_the_day = rig.app.admin(Role::RunTheDay).await;
    let see_money = rig.app.admin(Role::SeeMoney).await;
    let change = json!([{"key": "calls.max_tries", "value": 4, "expectedVersion": 1}]);
    assert_eq!(
        rig.batch_as(Some(&run_the_day), change.clone()).await.0,
        403
    );
    assert_eq!(rig.batch_as(Some(&see_money), change.clone()).await.0, 403);
    assert_eq!(rig.batch_as(None, change.clone()).await.0, 401);
    assert_eq!(rig.value("calls.max_tries").await, json!(3));

    // A key whose registry permission the role lacks refuses the whole batch with the key. No
    // stored role holds the batch permission without the key's, so the batch permission is lowered
    // for this router: Run the day then reaches the batch, and is refused by the key's own check.
    let rig = Rig::with_state(test_registry(), Permission::SeeHomePipelineNeeds).await;
    let run_the_day = rig.app.admin(Role::RunTheDay).await;
    let (status, body) = rig
        .batch_as(
            Some(&run_the_day),
            json!([
                {"key": "computers.takeover_minutes", "value": 30, "expectedVersion": 1},
                {"key": "calls.max_tries", "value": 4, "expectedVersion": 1},
            ]),
        )
        .await;
    // Keys are checked in the order sent: the first one the role lacks is named.
    assert_eq!(
        (status, body["error"].clone(), body["key"].clone()),
        (
            403,
            json!("not_allowed"),
            json!("computers.takeover_minutes")
        )
    );
    assert_eq!(rig.value("computers.takeover_minutes").await, json!(10));
    assert_eq!(rig.app.db.activity_count().await, 0);
}

/// Guard: one registry. For every key the batch accepts, in the test registry and in the standard
/// one, what it asks for is `permission_for` (Phase 5 keys: their own batch route's permission),
/// never a second table. Each role is refused exactly when it lacks that permission, and a key with
/// no permission anywhere is closed to everyone.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_each_key_asks_what_the_one_registry_says() {
    // The keys of both registries that exist on this build.
    let standard = RulesRegistry::standard();
    let tests = test_registry();
    let mut accepted: Vec<&buzz_core::ss::settings::SettingDef> = Vec::new();
    for def in registry_of_settings::defs() {
        if tests.rule_for(def.key).is_some() || standard.rule_for(def.key).is_some() {
            accepted.push(def);
        }
    }
    assert!(accepted.len() >= 5, "{}", accepted.len());
    for def in &accepted {
        // The same answer as the single-key route, except for a Phase 5 key (which that route
        // closes because Phase 5 saves it through its own batch).
        let single = crate::ss::settings::permission_for(def);
        let phase_5 = crate::ss::entrepreneurs::settings::def(def.key).is_some();
        match (single, phase_5) {
            (Some(p), false) => assert_eq!(
                crate::ss::settings::batch_permission_for(def),
                Some(p),
                "{}",
                def.key
            ),
            (None, true) => assert_eq!(
                crate::ss::settings::batch_permission_for(def),
                Some(crate::ss::entrepreneurs::settings_batch::PERMISSION),
                "{}",
                def.key
            ),
            (None, false) => assert_eq!(
                crate::ss::settings::batch_permission_for(def),
                None,
                "{}",
                def.key
            ),
            (Some(_), true) => panic!("{} is Phase 5 and has a single-key permission", def.key),
        }
    }

    // Through the route, for every role: refused exactly when the role lacks the permission.
    let rig = Rig::with_state(test_registry(), Permission::SeeHomePipelineNeeds).await;
    for role in [Role::RunTheDay, Role::Everything] {
        let admin = rig.app.admin(role).await;
        for key in [
            "computers.takeover_minutes",
            "connections.check_interval_minutes",
            "calls.max_tries",
            "business.trading_name",
        ] {
            let def = registry_of_settings::def(key).unwrap();
            let allowed =
                crate::ss::settings::batch_permission_for(def).is_some_and(|p| role.allows(p));
            let value = if key.starts_with("business.") {
                json!("09:00")
            } else {
                json!(5)
            };
            let (status, body) = rig
                .batch_as(
                    Some(&admin),
                    json!([{"key": key, "value": value, "expectedVersion": 1}]),
                )
                .await;
            if allowed {
                assert_ne!(status, 403, "{role:?} {key}: {body}");
            } else {
                assert_eq!(
                    (status, body["error"].clone(), body["key"].clone()),
                    (403, json!("not_allowed"), json!(key)),
                    "{role:?} {key}"
                );
            }
        }
    }
    // The connections key asks for the connections permission, not the agents' one, as the
    // single-key route says (the old second table had it the other way round).
    assert_eq!(
        crate::ss::settings::batch_permission_for(
            registry_of_settings::def("connections.check_interval_minutes").unwrap()
        ),
        Some(Permission::ConnectAccountsInviteAdmins)
    );
    // The outreach keys ask for ChangeAgentInstructions once Phase 2 registers them (the
    // `outreach` area of `permission_for`); the unit test in `settings.rs` checks that without them.
    for key in [
        "outreach.ignored_hours",
        "outreach.send_start",
        "outreach.send_end",
    ] {
        if let Some(def) = registry_of_settings::def(key) {
            // A key the sending routes write (`settings_messaging::serves`) is closed here too
            // (ruling R162: one writer per key).
            let expected = if crate::ss::settings_messaging::serves(key) {
                None
            } else {
                Some(Permission::ChangeAgentInstructions)
            };
            assert_eq!(
                crate::ss::settings::batch_permission_for(def),
                expected,
                "{key}"
            );
        }
    }
}

/// Guard: the production wiring of the Rules batch, through the production router (`TestApp`'s
/// `p6::routes`, not a `Rig`). The owner saves `calls.max_tries` (a Phase 5 key: no single-key
/// answer, ChangePricesCommission through `batch_permission_for`) and gets 200; wiring
/// `permission_for` as the key answer instead refuses it. `RunTheDay` is refused by the route's own
/// permission (the `key` is not in the body), so the older `batch_permission` field is still
/// ChangeAgentInstructions: lowered, that role would pass the route and be refused on the key
/// instead (a body with the `key`). The state's fields are also checked by pointer: the key answer
/// is `batch_permission_for` and nothing looser. No real role or registered key shows a key
/// with no answer through the production router (every registered key has one), so that case is
/// proved with a swapped answer in the test above.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_production_router_asks_the_one_registry_per_key() {
    let t = TestApp::new().await;
    let owner = t.as_admin(&t.owner_admin);
    let r = owner
        .post(
            "/api/ss/rules/settings/batch",
            json!({"changes": [{"key": "calls.max_tries", "value": 5, "expectedVersion": 1}]}),
        )
        .await;
    assert_eq!(r.status(), 200, "{}", r.text());
    assert_eq!(
        settings::get(&t.db.app, "calls.max_tries").await.unwrap(),
        json!(5)
    );

    // A role without the batch's own permission is refused at the route, before any key.
    let run_the_day = t.admin(Role::RunTheDay).await;
    let r = t
        .as_admin(&run_the_day)
        .post(
            "/api/ss/rules/settings/batch",
            json!({"changes": [{"key": "calls.max_tries", "value": 6, "expectedVersion": 2}]}),
        )
        .await;
    assert_eq!(r.status(), 403, "{}", r.text());
    assert!(r.json()["key"].is_null(), "{}", r.text());
    assert_eq!(
        settings::get(&t.db.app, "calls.max_tries").await.unwrap(),
        json!(5)
    );

    // What the production state holds.
    let state = RulesState::production(t.db.app.clone());
    assert!(std::ptr::fn_addr_eq(
        state.key_permission,
        crate::ss::settings::batch_permission_for
            as fn(&buzz_core::ss::settings::SettingDef) -> Option<Permission>
    ));
    assert_eq!(state.batch_permission, api::PERMISSION);
    assert_eq!(api::PERMISSION, Permission::ChangeAgentInstructions);
}

/// What a key with no answer in the one registry looks like: nothing for `calls.max_tries`.
fn no_answer(_: &buzz_core::ss::settings::SettingDef) -> Option<Permission> {
    None
}

/// Guard: a key that the one registry gives no permission is closed to everyone, the owner
/// included, even though it is registered and allowed on this screen. The same key with its real
/// answer (`calls.max_tries` asks ChangePricesCommission through `batch_permission_for`, the Phase 5
/// batch route's permission) is saved by the owner.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_a_key_with_no_answer_is_refused_for_every_role_the_owner_included() {
    let def = registry_of_settings::def("calls.max_tries").unwrap();
    assert_eq!(
        crate::ss::settings::batch_permission_for(def),
        Some(Permission::ChangePricesCommission)
    );
    let rig =
        Rig::with_key_permission(test_registry(), Permission::SeeHomePipelineNeeds, no_answer)
            .await;
    for role in [Role::Everything, Role::RunTheDay] {
        let admin = rig.app.admin(role).await;
        let (status, body) = rig
            .batch_as(
                Some(&admin),
                json!([{"key": "calls.max_tries", "value": 5, "expectedVersion": 1}]),
            )
            .await;
        assert_eq!(
            (status, body["error"].clone(), body["key"].clone()),
            (403, json!("not_allowed"), json!("calls.max_tries")),
            "{role:?}"
        );
    }
    let (status, _) = rig
        .batch(json!([{"key": "calls.max_tries", "value": 5, "expectedVersion": 1}]))
        .await;
    assert_eq!(status, 403, "the owner");
    assert_eq!(rig.value("calls.max_tries").await, json!(3));
    assert_eq!(rig.app.db.activity_count().await, 0);

    // With the real answer the owner saves it.
    let rig = Rig::new(test_registry()).await;
    let (status, body) = rig
        .batch(json!([{"key": "calls.max_tries", "value": 5, "expectedVersion": 1}]))
        .await;
    assert_eq!(status, 200, "{body}");
}

/// Guard: reading lists the allowed keys that are registered, each with its value, version, kind
/// and range, and an unsaved key shows its start value as version 1.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_read_lists_value_version_kind_and_range() {
    let rig = Rig::new(test_registry()).await;
    let (status, _) = rig
        .batch(json!([{"key": "calls.max_tries", "value": 6, "expectedVersion": 1}]))
        .await;
    assert_eq!(status, 200);
    let (status, body) = rig
        .send(
            Some(&rig.app.owner_admin),
            Method::GET,
            "/api/ss/rules/settings",
            None,
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let rows = body["settings"].as_array().unwrap();
    let row = |key: &str| {
        rows.iter()
            .find(|r| r["key"] == key)
            .unwrap_or_else(|| panic!("{key}"))
            .clone()
    };
    assert_eq!(
        row("calls.max_tries"),
        json!({"key": "calls.max_tries", "value": 6, "version": 2, "default": 3,
               "kind": "int", "min": 1, "max": 10})
    );
    assert_eq!(row("computers.takeover_minutes")["value"], 10);
    assert_eq!(row("computers.takeover_minutes")["version"], 1);
    assert_eq!(row("business.trading_name")["kind"], "text");
    // Only the allowed keys are listed.
    let keys: Vec<&str> = rows.iter().map(|r| r["key"].as_str().unwrap()).collect();
    assert!(!keys.contains(&"trust.approvals_to_earn"), "{keys:?}");
    assert_eq!(rows.len(), 5);
    // Reading needs a sign-in and nothing more.
    let see_money = rig.app.admin(Role::SeeMoney).await;
    assert_eq!(
        rig.send(
            Some(&see_money),
            Method::GET,
            "/api/ss/rules/settings",
            None
        )
        .await
        .0,
        200
    );
    assert_eq!(
        rig.send(None, Method::GET, "/api/ss/rules/settings", None)
            .await
            .0,
        401
    );
}

/// Guard: the plan's own scenario through the standard registry: 48 hours for
/// `outreach.ignored_hours` with a bad `calls.max_tries` saves nothing, and the batch is
/// closed to `outreach.send_start` (R162: the sending routes write it). It needs the Phase 2
/// keys, so it does its work only once they are registered (on
/// a build without them it returns at once). It cannot run its real branch before then: a key
/// the batch saves must be in the one settings registry (`buzz_core::ss::settings`), and no test
/// can add a key there. What it would prove is carried meanwhile by `registry.rs` (the standard
/// registry's wiring), by the window tests above (two registered text keys stand in for the two
/// ends), and by the `outreach` unit test in `ss/settings.rs` (the area's permission).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_the_standard_registry_with_the_phase_2_keys() {
    if registry_of_settings::def("outreach.ignored_hours").is_none()
        || registry_of_settings::def("outreach.send_start").is_none()
    {
        eprintln!("skipped: outreach.* is not registered on this build");
        return;
    }
    let rig = Rig::new(RulesRegistry::standard()).await;
    let (status, body) = rig
        .batch(json!([
            {"key": "outreach.ignored_hours", "value": 48, "expectedVersion": 1},
            {"key": "calls.max_tries", "value": 99, "expectedVersion": 1},
        ]))
        .await;
    assert_eq!(status, 422, "{body}");
    assert_eq!(body["errors"][0]["key"], "calls.max_tries");
    assert_eq!(rig.value("outreach.ignored_hours").await, json!(72));
    let (status, body) = rig
        .batch(json!([{"key": "outreach.send_start", "value": "07:00", "expectedVersion": 1}]))
        .await;
    assert_eq!(status, 403, "{body}");
    let (status, body) = rig
        .batch(json!([{"key": "outreach.send_start", "value": "09:00", "expectedVersion": 1}]))
        .await;
    assert_eq!(status, 403, "{body}");
}

/// Wait until `n` backends are waiting for an advisory lock. A poll on a condition, not a guess at
/// a delay: it returns the moment the count is reached and fails the test after 30 seconds.
async fn wait_for_lock_waiters(db: &sqlx::PgPool, n: i64) {
    let started = std::time::Instant::now();
    loop {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
             WHERE datname = current_database() AND wait_event_type = 'Lock' \
               AND wait_event = 'advisory'",
        )
        .fetch_one(db)
        .await
        .expect("count the waiters");
        if waiting >= n {
            return;
        }
        assert!(
            started.elapsed() < std::time::Duration::from_secs(30),
            "only {waiting} of {n} batches reached a lock"
        );
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
}

/// Guard: the order of a sending window holds under two batches at once. One batch saves only the
/// start, the other only the end; each is valid against what is stored, and together they would
/// leave the start after the end. The test holds both window locks itself, so both batches are in
/// flight before either can go on, then lets them go. The window locks make the second batch read
/// the first one's value and be refused (`window_order`): exactly one 200, one 422, and the stored
/// start is before the stored end. Without the locks both return 200.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_two_batches_on_the_two_window_ends_never_leave_start_after_end() {
    let rig = Rig::new(test_registry()).await;
    let start = "business.trading_name";
    let end = "business.company";
    let (status, body) = rig
        .batch(json!([
            {"key": start, "value": "09:00", "expectedVersion": 1},
            {"key": end, "value": "17:00", "expectedVersion": 1},
        ]))
        .await;
    assert_eq!(status, 200, "{body}");

    // Hold both window keys, in sorted order, in a transaction of our own.
    let mut hold = rig.app.db.app.begin().await.expect("begin");
    crate::ss::settings::lock_keys(&mut hold, &[end, start])
        .await
        .expect("hold the window locks");
    let only_start = rig.batch(json!([{"key": start, "value": "16:00", "expectedVersion": 2}]));
    let only_end = rig.batch(json!([{"key": end, "value": "15:00", "expectedVersion": 2}]));
    let release = async {
        // Both batches have begun and stand at a lock: neither can have finished.
        wait_for_lock_waiters(&rig.app.db.owner, 2).await;
        hold.commit().await.expect("release the window locks");
    };
    let (a, b, ()) = tokio::join!(only_start, only_end, release);

    let mut statuses = [a.0, b.0];
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 422], "{a:?} {b:?}");
    let refused = if a.0 == 422 { &a.1 } else { &b.1 };
    assert_eq!(refused["errors"][0]["code"], "window_order", "{refused}");
    let start_now = rig.value(start).await;
    let end_now = rig.value(end).await;
    let minutes =
        |v: &Value| super::rules_settings::registry::minutes_of(v.as_str().unwrap()).unwrap();
    assert!(
        minutes(&start_now) < minutes(&end_now),
        "start {start_now} is not before end {end_now}"
    );
}

/// 40 registered settings the owner may change here, each with a valid new value.
fn forty_changes() -> Vec<(&'static str, Value)> {
    use buzz_core::ss::settings::SettingKind;
    let mut out = Vec::new();
    for def in registry_of_settings::defs() {
        if out.len() == 40 {
            break;
        }
        if crate::ss::settings::batch_permission_for(def).is_none() {
            continue;
        }
        let new = match def.kind {
            SettingKind::Int { min, .. } if def.default != json!(min) => json!(min),
            SettingKind::Int { min, .. } => json!(min + 1),
            SettingKind::Bool => json!(!def.default.as_bool().unwrap_or(false)),
            SettingKind::Cents => json!(def.default.as_i64().unwrap_or(0) + 1),
            SettingKind::Text { .. } => json!("x"),
            SettingKind::Choice { allowed, .. } => {
                match allowed.iter().find(|a| json!(a) != def.default) {
                    Some(word) => json!(word),
                    None => continue,
                }
            }
        };
        out.push((def.key, new));
    }
    out
}

/// Execution time in milliseconds from an EXPLAIN ANALYZE plan.
fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

async fn plan_of(db: &sqlx::PgPool, statement: &str) -> String {
    // Run twice to warm the cache; the third plan is the one that counts.
    for _ in 0..2 {
        sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {statement}"
        )))
        .fetch_all(db)
        .await
        .expect("explain");
    }
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(format!(
        "EXPLAIN (ANALYZE, BUFFERS) {statement}"
    )))
    .fetch_all(db)
    .await
    .expect("explain")
    .join("\n")
}

/// Cost shape: the screen is one statement of N primary key probes of `ss_settings`; a batch of 40
/// keys is, for each key, a lock, a probe, an insert and an activity line in one transaction.
/// Measured with `ss_settings` seeded by this test to 169,960 rows: the 40 keys with versions 2 to
/// 500 (40 x 499 = 19,960) and 150,000 rows of other keys (the live table has hundreds of rows, so
/// this is hundreds of times its size): the read must probe by key, never scan the table,
/// and the read and the 40-key save must each finish well under a second. Run with `--nocapture`
/// to print the plans and times.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn rules_settings_read_and_a_forty_key_batch_at_hundreds_of_times_the_size() {
    let changes = forty_changes();
    assert_eq!(
        changes.len(),
        40,
        "the registry has 40 keys the owner may change"
    );
    let mut registry = RulesRegistry::empty();
    for (key, _) in &changes {
        registry = registry.allow(key);
    }
    let rig = Rig::new(registry).await;
    let db = &rig.app.db.owner;

    // 500 versions of each of the 40 keys, then 150,000 rows of other keys.
    for (key, _) in &changes {
        let def = registry_of_settings::def(key).unwrap();
        sqlx::query(
            "INSERT INTO ss_settings (key, version, value) \
             SELECT $1, v, $2 FROM generate_series(2, 500) v",
        )
        .bind(key)
        .bind(&def.default)
        .execute(db)
        .await
        .expect("seed versions");
    }
    sqlx::query(
        "INSERT INTO ss_settings (key, version, value) \
         SELECT 'noise.k' || (g % 500), g / 500 + 1, to_jsonb(g) \
         FROM generate_series(1, 150000) g",
    )
    .execute(db)
    .await
    .expect("seed noise");
    sqlx::raw_sql("ANALYZE ss_settings;")
        .execute(db)
        .await
        .unwrap();

    // The read statement, as the screen runs it (40 keys, and the 5 of a small registry).
    for n in [5_usize, 40] {
        let keys = changes
            .iter()
            .take(n)
            .map(|(k, _)| format!("'{k}'"))
            .collect::<Vec<_>>()
            .join(",");
        let plan = plan_of(
            db,
            &format!(
                "SELECT k.key, l.version, l.value \
                 FROM unnest(ARRAY[{keys}]::text[]) AS k (key) \
                 CROSS JOIN LATERAL ( \
                     SELECT version, value FROM ss_settings s \
                     WHERE s.key = k.key ORDER BY s.version DESC LIMIT 1) l"
            ),
        )
        .await;
        eprintln!("---- rules read, {n} keys\n{plan}\n");
        assert!(!plan.contains("Seq Scan on ss_settings"), "{plan}");
        let time_bar = crate::ss::perf_bar::time_bar_ms(50.0);
        assert!(execution_ms(&plan) < time_bar, "{plan} (bar {time_bar} ms)");
    }

    // The routes over the same data.
    let started = std::time::Instant::now();
    let (status, body) = rig
        .send(
            Some(&rig.app.owner_admin),
            Method::GET,
            "/api/ss/rules/settings",
            None,
        )
        .await;
    let read = started.elapsed();
    assert_eq!(status, 200);
    assert_eq!(body["settings"].as_array().unwrap().len(), 40);
    eprintln!("---- GET /api/ss/rules/settings, 40 keys: {read:?}");
    let time_bar = crate::ss::perf_bar::time_bar_ms(500.0);
    assert!(
        read.as_secs_f64() * 1000.0 < time_bar,
        "{read:?} (bar {time_bar} ms)"
    );

    let mut batch = Vec::new();
    for (key, value) in &changes {
        let (version, _) = settings::get_versioned(&rig.app.db.app, key).await.unwrap();
        batch.push(json!({"key": key, "value": value, "expectedVersion": version}));
    }
    let started = std::time::Instant::now();
    let (status, body) = rig.batch(Value::Array(batch)).await;
    let save = started.elapsed();
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["changes"].as_array().unwrap().len(), 40);
    eprintln!("---- POST /api/ss/rules/settings/batch, 40 keys: {save:?}");
    let time_bar = crate::ss::perf_bar::time_bar_ms(1000.0);
    assert!(
        save.as_secs_f64() * 1000.0 < time_bar,
        "{save:?} (bar {time_bar} ms)"
    );
    assert_eq!(rig.changed_lines().await, 40);
}
