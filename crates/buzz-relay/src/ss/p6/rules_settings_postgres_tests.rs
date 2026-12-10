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

/// The test registry: three base keys with their owners' permissions, and a window over two text
/// keys that stand in for `outreach.send_start` and `outreach.send_end`.
fn test_registry() -> RulesRegistry {
    RulesRegistry::empty()
        .allow(
            "computers.takeover_minutes",
            Permission::ChangeAgentInstructions,
        )
        .allow(
            "connections.check_interval_minutes",
            Permission::ChangeAgentInstructions,
        )
        .allow("calls.max_tries", Permission::ChangePricesCommission)
        .allow_sending_window(
            "business.trading_name",
            "business.company",
            Permission::ChangeAgentInstructions,
        )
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
        let app = TestApp::new().await;
        let router = api::router(RulesState {
            pool: app.db.app.clone(),
            registry: Arc::new(registry),
            batch_permission,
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
    let rig =
        Rig::new(RulesRegistry::empty().allow("ghost.", Permission::ChangeAgentInstructions)).await;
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

    // A key whose owner asks for a permission the role lacks refuses the whole batch with the key.
    // No stored role holds the batch permission without the key's, so the batch permission is
    // lowered for this router: Run the day may then reach the batch, and is still refused for the
    // key that asks for more.
    let registry = RulesRegistry::empty()
        .allow(
            "computers.takeover_minutes",
            Permission::SeeHomePipelineNeeds,
        )
        .allow("calls.max_tries", Permission::ChangePricesCommission);
    let rig = Rig::with_state(registry, Permission::SeeHomePipelineNeeds).await;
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
    assert_eq!(
        (status, body["error"].clone(), body["key"].clone()),
        (403, json!("not_allowed"), json!("calls.max_tries"))
    );
    assert_eq!(rig.value("computers.takeover_minutes").await, json!(10));
    assert_eq!(rig.app.db.activity_count().await, 0);
    // The key that asks only for what Run the day holds is saved by it.
    let (status, body) = rig
        .batch_as(
            Some(&run_the_day),
            json!([{"key": "computers.takeover_minutes", "value": 30, "expectedVersion": 1}]),
        )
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
/// `outreach.ignored_hours` with a bad `calls.max_tries` saves nothing, and 07:00 is refused as a
/// sending hour. It needs the Phase 2 keys, so it does its work only once they are registered (on
/// a build without them it returns at once, and `registry.rs` and the tests above carry the proof).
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
    assert_eq!(status, 422, "{body}");
    let (status, body) = rig
        .batch(json!([{"key": "outreach.send_start", "value": "09:00", "expectedVersion": 1}]))
        .await;
    assert_eq!(status, 200, "{body}");
}
