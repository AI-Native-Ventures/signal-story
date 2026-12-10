//! Postgres-backed proofs for Signal Story admins, roles and permissions.
//!
//! Each test names the guard it depends on; removing that guard makes the test fail.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (module name contains `postgres_tests`), and the Rust lane
//! skips them. Run locally with `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`.
//! Every request goes through the real device lookup as the restricted `ss_app` role.

use std::time::Duration;

use buzz_core::ss::roles::{Permission, Role};
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use super::admins::{bootstrap_first_admin, BootstrapError, AGENT_SEED};
use super::test_support::{TestAdmin, TestApp, TestDb};

async fn role_of(t: &TestApp, id: Uuid) -> String {
    sqlx::query_scalar("SELECT role FROM ss_admins WHERE id = $1")
        .bind(id)
        .fetch_one(&t.db.owner)
        .await
        .expect("admin exists")
}

async fn active_everything_count(t: &TestApp) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM ss_admins WHERE role = 'everything' AND status = 'active'",
    )
    .fetch_one(&t.db.owner)
    .await
    .expect("count")
}

fn admin_url(id: Uuid) -> String {
    format!("/api/ss/admins/{id}")
}

// ---- the brief's three tests ----------------------------------------------------------------

/// Guard: `require` runs on the server for the role-change route.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn permissions_are_checked_on_the_server() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    let res = t
        .as_admin(&thabo)
        .patch(
            &format!("/api/ss/admins/{}", t.owner_admin.id),
            json!({"role": "see_money"}),
        )
        .await;
    assert_eq!(res.status(), 403);
    assert_eq!(res.json()["error"], "not_allowed");
    assert_eq!(role_of(&t, t.owner_admin.id).await, "everything");
    assert_eq!(t.db.activity_count().await, 0);
}

/// Guard: the last-Everything check in `change_admin`.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn last_everything_admin_cannot_demote_themself() {
    let t = TestApp::new().await; // owner_admin is the only Everything admin
    let res = t
        .as_admin(&t.owner_admin)
        .patch(
            &format!("/api/ss/admins/{}", t.owner_admin.id),
            json!({"role": "run_the_day"}),
        )
        .await;
    assert_eq!(res.status(), 409);
    assert_eq!(res.json()["error"], "last_everything_admin");
    assert_eq!(role_of(&t, t.owner_admin.id).await, "everything");
    assert_eq!(t.db.activity_count().await, 0);
}

/// Guard: the activity line is written in the same transaction as the change.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn role_change_is_logged() {
    let t = TestApp::new().await;
    let second = t.admin(Role::Everything).await;
    let thabo = t.admin(Role::RunTheDay).await;
    let res = t
        .as_admin(&second)
        .patch(&admin_url(thabo.id), json!({"role": "see_money"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.json());
    assert_eq!(res.json()["role"], "see_money");
    assert_eq!(role_of(&t, thabo.id).await, "see_money");
    let log = t.db.last_activity().await;
    assert_eq!(log.action, "admin.role_changed");
    assert_eq!(
        log.details,
        json!({"from": "run_the_day", "to": "see_money"})
    );
    assert_eq!(log.actor_kind, "person");
    assert_eq!(log.actor_id, Some(second.id.to_string()));
}

// ---- who is asking comes from the sign-in, never the request --------------------------------

/// Guard: the `CurrentAdmin` extractor fails closed without a signed-in device.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn every_route_is_401_without_a_signed_in_admin() {
    let t = TestApp::new().await;
    let anon = t.anonymous();
    let target = admin_url(t.owner_admin.id);
    assert_eq!(anon.get("/api/ss/admins").await.status(), 401);
    assert_eq!(anon.get("/api/ss/roles").await.status(), 401);
    assert_eq!(anon.get("/api/ss/me").await.status(), 401);
    assert_eq!(
        anon.patch("/api/ss/me", json!({"name": "X"}))
            .await
            .status(),
        401
    );
    assert_eq!(
        anon.patch(&target, json!({"role": "see_money"}))
            .await
            .status(),
        401
    );
    // A device key nobody registered is nobody.
    let stranger = TestAdmin {
        device: "f".repeat(64),
        ..t.owner_admin.clone()
    };
    assert_eq!(t.as_admin(&stranger).get("/api/ss/me").await.status(), 401);
    assert_eq!(role_of(&t, t.owner_admin.id).await, "everything");
}

/// Guard: the acting admin is the signing device's admin. An admin id or role in the body of
/// `PATCH /api/ss/me` is refused (unknown field) and never applied.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn me_ignores_who_the_body_says_you_are() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    for body in [
        json!({"role": "everything"}),
        json!({"id": t.owner_admin.id, "name": "Not me"}),
        json!({"adminId": t.owner_admin.id, "name": "Not me"}),
        json!({"name": "Fine", "status": "removed"}),
    ] {
        let res = t.as_admin(&thabo).patch("/api/ss/me", body).await;
        assert_eq!(res.status(), 400, "{}", res.json());
    }
    assert_eq!(role_of(&t, thabo.id).await, "run_the_day");
    let res = t
        .as_admin(&thabo)
        .patch("/api/ss/me?id=other", json!({"name": "Thabo"}))
        .await;
    assert_eq!(res.status(), 200);
    let names: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, name FROM ss_admins")
        .fetch_all(&t.db.owner)
        .await
        .unwrap();
    for (id, name) in names {
        assert_eq!(
            name == "Thabo",
            id == thabo.id,
            "only the signed-in admin changed"
        );
    }
}

/// Guard: no one can raise their own role. A Run the day admin has no permission to change
/// roles at all, so naming themself gets 403 and the role stays.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_admin_cannot_raise_their_own_role() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    let money = t.admin(Role::SeeMoney).await;
    for (who, to) in [
        (&thabo, "everything"),
        (&money, "everything"),
        (&money, "run_the_day"),
    ] {
        let res = t
            .as_admin(who)
            .patch(&admin_url(who.id), json!({"role": to}))
            .await;
        assert_eq!(res.status(), 403);
        assert_eq!(res.json()["error"], "not_allowed");
    }
    assert_eq!(role_of(&t, thabo.id).await, "run_the_day");
    assert_eq!(role_of(&t, money.id).await, "see_money");
    assert_eq!(t.db.activity_count().await, 0);
}

/// Guard: the role is read from the database on every request, so a demotion bites at once.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_demoted_admin_loses_the_permission_on_the_next_request() {
    let t = TestApp::new().await;
    let second = t.admin(Role::Everything).await;
    assert_eq!(
        t.as_admin(&second).get("/api/ss/admins").await.status(),
        200
    );
    let res = t
        .as_admin(&t.owner_admin)
        .patch(&admin_url(second.id), json!({"role": "run_the_day"}))
        .await;
    assert_eq!(res.status(), 200);
    assert_eq!(
        t.as_admin(&second).get("/api/ss/admins").await.status(),
        403
    );
    let res = t
        .as_admin(&second)
        .patch(&admin_url(t.owner_admin.id), json!({"role": "see_money"}))
        .await;
    assert_eq!(res.status(), 403);
    assert_eq!(role_of(&t, t.owner_admin.id).await, "everything");
}

/// Guard: the acting admin is re-read under the lock inside the change. A stale role in the
/// request (the sign-in layer read "everything" a moment ago) cannot carry a change through.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_role_that_went_stale_during_the_request_cannot_change_roles() {
    let t = TestApp::new().await;
    let second = t.admin(Role::Everything).await;
    let thabo = t.admin(Role::RunTheDay).await;
    // Demote `second` directly in the database, as a concurrent request would have.
    sqlx::query("UPDATE ss_admins SET role = 'see_money' WHERE id = $1")
        .bind(second.id)
        .execute(&t.db.owner)
        .await
        .unwrap();
    let state = t.db.app.clone();
    let stale = super::permission::CurrentAdmin {
        id: second.id,
        role: Role::Everything,
        device_pubkey: second.device.clone(),
    };
    let change = super::admins::change_for_test(&state, &stale, thabo.id, Role::SeeMoney).await;
    assert_eq!(change.unwrap_err().code, "not_allowed");
    assert_eq!(role_of(&t, thabo.id).await, "run_the_day");
}

// ---- the last Everything admin --------------------------------------------------------------

/// Guard: removal is held to the same last-Everything rule as demotion.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn last_everything_admin_cannot_be_removed() {
    let t = TestApp::new().await;
    let res = t
        .as_admin(&t.owner_admin)
        .patch(&admin_url(t.owner_admin.id), json!({"status": "removed"}))
        .await;
    assert_eq!(res.status(), 409);
    assert_eq!(res.json()["error"], "last_everything_admin");
    // Still signed in and still active.
    assert_eq!(
        t.as_admin(&t.owner_admin).get("/api/ss/me").await.status(),
        200
    );
}

/// A removed admin keeps their row, loses every device and gets 401 from then on.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn removing_an_admin_signs_them_out() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::Everything).await;
    let res = t
        .as_admin(&t.owner_admin)
        .patch(&admin_url(thabo.id), json!({"status": "removed"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.json());
    let log = t.db.last_activity().await;
    assert_eq!(log.action, "admin.removed");
    assert_eq!(log.details, json!({"agents": []}));
    assert_eq!(log.actor_id, Some(t.owner_admin.id.to_string()));
    assert_eq!(t.as_admin(&thabo).get("/api/ss/me").await.status(), 401);
    let listed = t
        .as_admin(&t.owner_admin)
        .get("/api/ss/admins")
        .await
        .json();
    assert_eq!(listed["admins"].as_array().unwrap().len(), 1);
    // Removing someone twice is a 404, not a second line in the log.
    let before = t.db.activity_count().await;
    let again = t
        .as_admin(&t.owner_admin)
        .patch(&admin_url(thabo.id), json!({"status": "removed"}))
        .await;
    assert_eq!(again.status(), 404);
    assert_eq!(t.db.activity_count().await, before);
}

/// Guard: `SELECT ... FOR UPDATE` on the Everything admins. A demotion that started before
/// another one committed waits for it, then sees the result: here the other change left her as
/// the last Everything admin, so her own demotion is refused with 409. Without the lock she
/// would have counted two Everything admins and left nobody.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_demotion_waits_for_a_competing_one_and_then_sees_its_result() {
    let t = TestApp::new().await;
    let second = t.admin(Role::Everything).await;

    // A competing change holds the Everything rows and has demoted `second`, not yet committed.
    let mut competing = t.db.owner.begin().await.unwrap();
    sqlx::query("SELECT id FROM ss_admins WHERE role = 'everything' ORDER BY id FOR UPDATE")
        .fetch_all(&mut *competing)
        .await
        .unwrap();
    sqlx::query("UPDATE ss_admins SET role = 'run_the_day' WHERE id = $1")
        .bind(second.id)
        .execute(&mut *competing)
        .await
        .unwrap();

    let client = t.as_admin(&t.owner_admin);
    let url = admin_url(t.owner_admin.id);
    let request =
        tokio::spawn(async move { client.patch(&url, json!({"role": "see_money"})).await });
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(
        !request.is_finished(),
        "the demotion must wait for the competing change"
    );

    competing.commit().await.unwrap();
    let res = request.await.unwrap();
    assert_eq!(res.status(), 409, "{}", res.json());
    assert_eq!(res.json()["error"], "last_everything_admin");
    assert_eq!(role_of(&t, t.owner_admin.id).await, "everything");
}

/// Two Everything admins demote each other at the same instant, several times over: exactly one
/// change succeeds each round and someone always keeps the role.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_admins_demoting_each_other_never_leave_nobody() {
    for _ in 0..6 {
        let t = TestApp::new().await;
        let second = t.admin(Role::Everything).await;
        let a = t.as_admin(&t.owner_admin);
        let b = t.as_admin(&second);
        let (url_a, url_b) = (admin_url(t.owner_admin.id), admin_url(second.id));
        let first =
            tokio::spawn(async move { a.patch(&url_b, json!({"role": "see_money"})).await });
        let other =
            tokio::spawn(async move { b.patch(&url_a, json!({"role": "see_money"})).await });
        let (first, other) = (first.await.unwrap(), other.await.unwrap());
        let ok = [first.status(), other.status()]
            .iter()
            .filter(|s| **s == 200)
            .count();
        assert_eq!(ok, 1, "{} and {}", first.status(), other.status());
        assert_eq!(active_everything_count(&t).await, 1);
    }
}

/// Both admins demote themself at once: one goes through, the other is refused.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_admins_demoting_themselves_never_leave_nobody() {
    for _ in 0..6 {
        let t = TestApp::new().await;
        let second = t.admin(Role::Everything).await;
        let a = t.as_admin(&t.owner_admin);
        let b = t.as_admin(&second);
        let (url_a, url_b) = (admin_url(t.owner_admin.id), admin_url(second.id));
        let first =
            tokio::spawn(async move { a.patch(&url_a, json!({"role": "run_the_day"})).await });
        let other =
            tokio::spawn(async move { b.patch(&url_b, json!({"role": "run_the_day"})).await });
        let (first, other) = (first.await.unwrap(), other.await.unwrap());
        let ok = [first.status(), other.status()]
            .iter()
            .filter(|s| **s == 200)
            .count();
        assert_eq!(ok, 1, "{} and {}", first.status(), other.status());
        assert_eq!(active_everything_count(&t).await, 1);
    }
}

async fn give_agents(t: &TestApp, owner: Uuid, slugs: &[&str]) {
    for slug in slugs {
        sqlx::query(
            "INSERT INTO ss_agents (slug, owner_admin_id, daily_job_cap) VALUES ($1, $2, 10)",
        )
        .bind(slug)
        .bind(owner)
        .execute(&t.db.owner)
        .await
        .unwrap();
    }
}

async fn agent_owners(t: &TestApp) -> Vec<(String, Uuid)> {
    sqlx::query_as("SELECT slug, owner_admin_id FROM ss_agents ORDER BY slug")
        .fetch_all(&t.db.owner)
        .await
        .unwrap()
}

/// Ruling R70: the agents of a removed admin move to the admin who removed them, in the same
/// transaction, and the activity line lists the slugs. Agents owned by others do not move.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn removing_an_admin_moves_their_agents_to_the_remover() {
    let t = TestApp::new().await;
    let second = t.admin(Role::Everything).await;
    let third = t.admin(Role::Everything).await;
    give_agents(&t, second.id, &["scout", "publisher", "designer"]).await;
    give_agents(&t, third.id, &["support"]).await;

    let res = t
        .as_admin(&t.owner_admin)
        .patch(&admin_url(second.id), json!({"status": "removed"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.json());

    let owners = agent_owners(&t).await;
    assert_eq!(
        owners,
        vec![
            ("designer".to_owned(), t.owner_admin.id),
            ("publisher".to_owned(), t.owner_admin.id),
            ("scout".to_owned(), t.owner_admin.id),
            ("support".to_owned(), third.id),
        ]
    );
    let log = t.db.last_activity().await;
    assert_eq!(log.action, "admin.removed");
    assert_eq!(
        log.details,
        json!({"agents": ["designer", "publisher", "scout"]})
    );
    assert_eq!(log.actor_id, Some(t.owner_admin.id.to_string()));
}

/// An Everything admin removing themself hands their agents to another active Everything admin.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn removing_yourself_hands_your_agents_to_another_everything_admin() {
    let t = TestApp::new().await;
    let second = t.admin(Role::Everything).await;
    give_agents(&t, second.id, &["scout", "messenger"]).await;
    let res = t
        .as_admin(&second)
        .patch(&admin_url(second.id), json!({"status": "removed"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.json());
    assert_eq!(
        agent_owners(&t).await,
        vec![
            ("messenger".to_owned(), t.owner_admin.id),
            ("scout".to_owned(), t.owner_admin.id),
        ]
    );
    assert_eq!(
        t.db.last_activity().await.details,
        json!({"agents": ["messenger", "scout"]})
    );
}

/// Guard: one transaction. When the activity line cannot be written (a trigger refuses it,
/// standing in for any failure after the agents moved), the removal, the sign-out and the agent
/// move all roll back together.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failure_mid_removal_leaves_admin_devices_and_agents_unchanged() {
    let t = TestApp::new().await;
    let second = t.admin(Role::Everything).await;
    give_agents(&t, second.id, &["scout", "publisher"]).await;
    sqlx::raw_sql(
        "CREATE FUNCTION refuse_removed_line() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN IF NEW.action = 'admin.removed' THEN RAISE EXCEPTION 'injected failure'; END IF; \
         RETURN NEW; END $$; \
         CREATE TRIGGER refuse_removed_line BEFORE INSERT ON audit_log \
         FOR EACH ROW EXECUTE FUNCTION refuse_removed_line();",
    )
    .execute(&t.db.owner)
    .await
    .unwrap();

    let res = t
        .as_admin(&t.owner_admin)
        .patch(&admin_url(second.id), json!({"status": "removed"}))
        .await;
    assert_eq!(res.status(), 500);

    let status: String = sqlx::query_scalar("SELECT status FROM ss_admins WHERE id = $1")
        .bind(second.id)
        .fetch_one(&t.db.owner)
        .await
        .unwrap();
    assert_eq!(status, "active");
    assert_eq!(t.as_admin(&second).get("/api/ss/me").await.status(), 200);
    assert_eq!(
        agent_owners(&t).await,
        vec![
            ("publisher".to_owned(), second.id),
            ("scout".to_owned(), second.id),
        ]
    );
    assert_eq!(t.db.activity_count().await, 0);
}

// ---- the other routes -----------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn role_change_input_is_checked() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    let c = t.as_admin(&t.owner_admin);
    assert_eq!(
        c.patch(&admin_url(thabo.id), json!({"role": "owner"}))
            .await
            .status(),
        400
    );
    assert_eq!(c.patch(&admin_url(thabo.id), json!({})).await.status(), 400);
    assert_eq!(
        c.patch(
            &admin_url(thabo.id),
            json!({"role": "see_money", "status": "removed"})
        )
        .await
        .status(),
        400
    );
    assert_eq!(
        c.patch(&admin_url(thabo.id), json!({"status": "active"}))
            .await
            .status(),
        400
    );
    assert_eq!(
        c.patch(
            &admin_url(thabo.id),
            json!({"role": "see_money", "email": "x@example.test"})
        )
        .await
        .status(),
        400
    );
    assert_eq!(
        c.patch_raw(&admin_url(thabo.id), "not json").await.status(),
        400
    );
    assert_eq!(
        c.patch("/api/ss/admins/not-a-uuid", json!({"role": "see_money"}))
            .await
            .status(),
        404
    );
    assert_eq!(
        c.patch(&admin_url(Uuid::new_v4()), json!({"role": "see_money"}))
            .await
            .status(),
        404
    );
    // Same role again: 200, and nothing is logged.
    assert_eq!(
        c.patch(&admin_url(thabo.id), json!({"role": "run_the_day"}))
            .await
            .status(),
        200
    );
    assert_eq!(t.db.activity_count().await, 0);
    assert_eq!(role_of(&t, thabo.id).await, "run_the_day");
}

/// Guard: `GET /api/ss/roles` is built from `Role::allows`, not a second table.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn roles_endpoint_is_the_matrix() {
    let t = TestApp::new().await;
    let money = t.admin(Role::SeeMoney).await;
    let body = t.as_admin(&money).get("/api/ss/roles").await.json();
    assert_eq!(body["permissions"].as_array().unwrap().len(), 9);
    let roles = body["roles"].as_array().unwrap();
    assert_eq!(roles.len(), 3);
    for entry in roles {
        let role = Role::parse(entry["role"].as_str().unwrap()).unwrap();
        for p in Permission::ALL {
            assert_eq!(
                entry["allows"][p.as_str()],
                json!(role.allows(p)),
                "{role:?} {p:?}"
            );
        }
    }
}

/// Guard: the list is one query and shows the newest device's time and city per admin.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn admins_list_shows_last_in_and_needs_the_invite_permission() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    assert_eq!(t.as_admin(&thabo).get("/api/ss/admins").await.status(), 403);

    // thabo has a second, newer device in Cape Town; owner_admin has never been seen in a city.
    sqlx::query("UPDATE ss_admin_devices SET last_seen_at = '2026-12-01T08:00:00Z', last_city = 'Durban' WHERE admin_id = $1")
        .bind(thabo.id)
        .execute(&t.db.owner)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform, last_seen_at, last_city) \
         VALUES ($1, $2, 'Second laptop', 'windows', '2026-12-05T09:30:00Z', 'Cape Town')",
    )
    .bind("a".repeat(64))
    .bind(thabo.id)
    .execute(&t.db.owner)
    .await
    .unwrap();

    let body = t
        .as_admin(&t.owner_admin)
        .get("/api/ss/admins")
        .await
        .json();
    let admins = body["admins"].as_array().unwrap();
    assert_eq!(admins.len(), 2);
    let found = admins.iter().find(|a| a["id"] == json!(thabo.id)).unwrap();
    assert_eq!(found["lastIn"]["city"], "Cape Town");
    assert_eq!(found["lastIn"]["at"], "2026-12-05T09:30:00Z");
    assert_eq!(found["role"], "run_the_day");
    // The list never carries a secret or a device key.
    assert!(!body.to_string().contains(&thabo.device));
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn me_reads_and_changes_the_own_profile() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    let c = t.as_admin(&thabo);
    let me = c.get("/api/ss/me").await.json();
    assert_eq!(me["id"], json!(thabo.id));
    assert_eq!(me["email"], json!(thabo.email));
    assert_eq!(me["role"], json!(thabo.role.as_str()));
    assert_eq!(me["permissions"].as_array().unwrap().len(), 4);

    let res = c
        .patch(
            "/api/ss/me",
            json!({"name": "  Thabo  ", "cell": "+27 82 000 0000", "notify": {"needs_a_person": true, "daily_list": false}}),
        )
        .await;
    assert_eq!(res.status(), 200, "{}", res.json());
    let body = res.json();
    assert_eq!(body["name"], "Thabo");
    assert_eq!(body["cell"], "+27 82 000 0000");
    assert_eq!(
        body["notify"],
        json!({"needs_a_person": true, "daily_list": false})
    );
    let log = t.db.last_activity().await;
    assert_eq!(log.action, "admin.profile_changed");
    assert_eq!(log.details, json!({"fields": ["name", "cell", "notify"]}));
    assert_eq!(log.actor_id, Some(thabo.id.to_string()));
    // The log carries field names, never the values.
    assert!(!log.details.to_string().contains("Thabo"));

    // Absent fields stay; null clears an optional one.
    let res = c.patch("/api/ss/me", json!({"cell": null})).await;
    assert_eq!(res.status(), 200);
    let body = res.json();
    assert_eq!(body["name"], "Thabo");
    assert_eq!(body["cell"], json!(null));
    assert_eq!(
        body["notify"],
        json!({"needs_a_person": true, "daily_list": false})
    );
    assert_eq!(role_of(&t, thabo.id).await, "run_the_day");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn me_refuses_bad_values_and_stores_nothing() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    let c = t.as_admin(&thabo);
    let long_name = "x".repeat(101);
    for body in [
        json!({}),
        json!({"name": "   "}),
        json!({"name": long_name}),
        json!({"cell": "call me"}),
        json!({"cell": "1".repeat(33)}),
        json!({"notify": "yes"}),
        json!({"notify": {"daily_list": "on"}}),
        // No media table keyed by UUID exists yet, so the photo cannot be set through the API.
        json!({"photoMediaId": Uuid::new_v4()}),
        json!({"photoMediaId": null}),
        json!({"name": 5}),
    ] {
        let res = c.patch("/api/ss/me", body.clone()).await;
        assert_eq!(res.status(), 400, "{body}");
    }
    assert_eq!(t.db.activity_count().await, 0);
    let me = c.get("/api/ss/me").await.json();
    assert_eq!(me["name"], "Test admin");
}

// ---- the database itself, as ss_app ---------------------------------------------------------

/// Guard: the checks in migration 1004 and the grants in 1002. `ss_app` cannot store a role that
/// is not one of the three, cannot rename a table's shape, and cannot write an unknown agent.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_restricted_login_cannot_break_the_shape() {
    let t = TestApp::new().await;
    let err = sqlx::query("UPDATE ss_admins SET role = 'owner' WHERE id = $1")
        .bind(t.owner_admin.id)
        .execute(&t.db.app)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("ss_admins_role_check"), "{err}");
    let err = sqlx::query("ALTER TABLE ss_admins ADD COLUMN sneaky text")
        .execute(&t.db.app)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("must be owner"), "{err}");
    let err = sqlx::query(
        "INSERT INTO ss_agents (slug, owner_admin_id, daily_job_cap) VALUES ('wizard', $1, 1)",
    )
    .bind(t.owner_admin.id)
    .execute(&t.db.app)
    .await
    .unwrap_err();
    assert!(err.to_string().contains("ss_agents_slug_check"), "{err}");
    let err = sqlx::query("INSERT INTO ss_admins (email, name, role) VALUES ('ADA@example.test', 'Twin', 'see_money')")
        .execute(&t.db.app)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("ss_admins_email_check"), "{err}");
    // `insert` lower-cases, so the same address in another case is a duplicate, not a second row.
    let mut conn = t.db.app.acquire().await.unwrap();
    let err = buzz_db::ss_admins::insert(&mut conn, "ADA@Example.test", "Twin", "see_money", None)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("ss_admins_email_key"), "{err}");
}

// ---- first admin ----------------------------------------------------------------------------

/// Guard: `bootstrap_first_admin` only runs on an empty table and seeds the seven agents.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn bootstrap_creates_the_first_admin_and_seven_agents_once() {
    let t = TestDb::new().await;
    let id = bootstrap_first_admin(&t.app, " Ada@Example.TEST ", "Ada")
        .await
        .unwrap();

    let row = sqlx::query("SELECT email, name, role, status FROM ss_admins WHERE id = $1")
        .bind(id)
        .fetch_one(&t.owner)
        .await
        .unwrap();
    assert_eq!(row.get::<String, _>("email"), "ada@example.test");
    assert_eq!(row.get::<String, _>("role"), "everything");
    assert_eq!(row.get::<String, _>("status"), "active");

    type AgentRow = (String, Uuid, String, String, Option<String>, i32, String);
    let agents: Vec<AgentRow> = sqlx::query_as(
        "SELECT slug, owner_admin_id, runs_on, runner, model, daily_job_cap, status FROM ss_agents ORDER BY slug",
    )
    .fetch_all(&t.owner)
    .await
    .unwrap();
    assert_eq!(agents.len(), 7);
    for (slug, owner, runs_on, runner, model, cap, status) in &agents {
        assert_eq!(*owner, id);
        assert_eq!(
            (runs_on.as_str(), runner.as_str(), status.as_str()),
            ("mac", "claude_code", "not_started")
        );
        assert_eq!(*model, None);
        let expected = AGENT_SEED.iter().find(|(s, _)| s == slug).unwrap().1;
        assert_eq!(*cap, expected, "{slug}");
    }
    assert_eq!(agents.iter().map(|a| a.5).sum::<i32>(), 490);

    // A second run, with any email, is refused and changes nothing.
    let err = bootstrap_first_admin(&t.app, "grace@example.test", "Grace")
        .await
        .unwrap_err();
    assert!(matches!(err, BootstrapError::AlreadyExist), "{err:?}");
    let admins: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_admins")
        .fetch_one(&t.owner)
        .await
        .unwrap();
    assert_eq!(admins, 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn bootstrap_refuses_bad_input_and_stores_nothing() {
    let t = TestDb::new().await;
    for (email, name) in [
        ("nope", "Ada"),
        ("ada@example.test", "  "),
        ("ada@example.test", &"x".repeat(101)[..]),
        ("ada@example.test", "Ada\nBcc: x"),
    ] {
        let err = bootstrap_first_admin(&t.app, email, name)
            .await
            .unwrap_err();
        assert!(
            matches!(
                err,
                BootstrapError::InvalidEmail | BootstrapError::InvalidName
            ),
            "{err:?}"
        );
    }
    let admins: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_admins")
        .fetch_one(&t.owner)
        .await
        .unwrap();
    assert_eq!(admins, 0);
}

/// Guard: the advisory lock. Two runs at the same moment: one admin, one refusal.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_bootstraps_at_once_make_one_admin() {
    let t = TestDb::new().await;
    let (a, b) = (t.app.clone(), t.app.clone());
    let first =
        tokio::spawn(async move { bootstrap_first_admin(&a, "ada@example.test", "Ada").await });
    let second =
        tokio::spawn(async move { bootstrap_first_admin(&b, "grace@example.test", "Grace").await });
    let results = [first.await.unwrap(), second.await.unwrap()];
    assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
    assert_eq!(
        results
            .iter()
            .filter(|r| matches!(r, Err(BootstrapError::AlreadyExist)))
            .count(),
        1
    );
    let agents: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_agents")
        .fetch_one(&t.owner)
        .await
        .unwrap();
    assert_eq!(agents, 7);
}

/// Guard: `DefaultBodyLimit` on the admin router. A request body past 16 KiB is refused with 413
/// before it is read, and nothing changes.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_oversized_body_is_refused() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    let huge = format!(r#"{{"name": "{}"}}"#, "x".repeat(20 * 1024));
    let res = t.as_admin(&thabo).patch_raw("/api/ss/me", &huge).await;
    assert_eq!(res.status(), 413);
    let res = t
        .as_admin(&t.owner_admin)
        .patch_raw(&admin_url(thabo.id), &huge)
        .await;
    assert_eq!(res.status(), 413);
    assert_eq!(t.db.activity_count().await, 0);
    assert_eq!(
        t.as_admin(&thabo).get("/api/ss/me").await.json()["name"],
        "Test admin"
    );
}

/// Guard: the REVOKE DELETE in migration 1004. "Removed" is the only way out for an admin, so
/// the last-Everything rule cannot be walked around with a stray DELETE.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_restricted_login_cannot_delete_admins_devices_or_agents() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    for table in ["ss_admin_devices", "ss_agents", "ss_admins"] {
        let err = sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}")))
            .execute(&t.db.app)
            .await
            .unwrap_err();
        assert!(
            err.to_string().contains("permission denied"),
            "{table}: {err}"
        );
    }
    assert_eq!(t.as_admin(&thabo).get("/api/ss/me").await.status(), 200);
    // Reads, inserts and updates still work for the app.
    assert_eq!(
        t.as_admin(&t.owner_admin)
            .get("/api/ss/admins")
            .await
            .status(),
        200
    );
}

// ---- speed ----------------------------------------------------------------------------------

/// The per-request lookup is two index probes, at ten times the expected size. Prints the plan
/// and time for the PR.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_per_request_role_lookup_uses_indexes_at_ten_times_the_size() {
    let t = TestApp::new().await;
    // Expected: under 10 admins and 30 devices. Seed 1,000 admins and 5,000 devices.
    sqlx::query(
        "INSERT INTO ss_admins (email, name, role) \
         SELECT 'load' || g || '@example.test', 'Load ' || g, 'run_the_day' FROM generate_series(1, 1000) g",
    )
    .execute(&t.db.owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform) \
         SELECT md5(g::text) || md5((g * 7)::text), (SELECT id FROM ss_admins WHERE email = 'load' || (1 + g % 1000) || '@example.test'), 'Laptop', 'macos' \
         FROM generate_series(1, 5000) g",
    )
    .execute(&t.db.owner)
    .await
    .unwrap();
    sqlx::query("ANALYZE ss_admins")
        .execute(&t.db.owner)
        .await
        .unwrap();
    sqlx::query("ANALYZE ss_admin_devices")
        .execute(&t.db.owner)
        .await
        .unwrap();

    let pubkey = format!(
        "{}{}",
        "c4ca4238a0b923820dcc509a6f75849b", "8f14e45fceea167a5a36dedd4bea2543"
    );
    let plan: Vec<String> = sqlx::query_scalar(
        "EXPLAIN (ANALYZE, BUFFERS) SELECT a.id AS admin_id, a.role \
         FROM ss_admin_devices d JOIN ss_admins a ON a.id = d.admin_id \
         WHERE d.pubkey = $1 AND d.revoked_at IS NULL AND a.status = 'active'",
    )
    .bind(&pubkey)
    .fetch_all(&t.db.owner)
    .await
    .unwrap();
    let plan = plan.join("\n");
    println!("{plan}");
    assert!(!plan.contains("Seq Scan"), "{plan}");
    assert!(plan.contains("ss_admin_devices_pkey"), "{plan}");

    let list_plan: Vec<String> = sqlx::query_scalar(
        "EXPLAIN (ANALYZE, BUFFERS) SELECT a.id, d.last_seen_at, d.last_city FROM ss_admins a \
         LEFT JOIN (SELECT DISTINCT ON (admin_id) admin_id, last_seen_at, last_city FROM ss_admin_devices \
                    ORDER BY admin_id, last_seen_at DESC) d ON d.admin_id = a.id \
         WHERE a.status = 'active' ORDER BY d.last_seen_at DESC NULLS LAST, a.created_at, a.id",
    )
    .fetch_all(&t.db.owner)
    .await
    .unwrap();
    println!("{}", list_plan.join("\n"));

    // And through the real route, with the new size in place.
    let started = std::time::Instant::now();
    assert_eq!(
        t.as_admin(&t.owner_admin).get("/api/ss/me").await.status(),
        200
    );
    println!("GET /api/ss/me at 10x: {:?}", started.elapsed());
}

// ---- the activity log: one line per action, none for a failed one ---------------------------

/// Guard: every admin action records through `activity::record` in the change's transaction:
/// exactly one line, the right action, the acting admin as a person, target kind `admin` and the
/// changed admin's id as the target.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn each_admin_action_writes_exactly_one_activity_line() {
    let t = TestApp::new().await;
    let second = t.admin(Role::Everything).await;
    let thabo = t.admin(Role::RunTheDay).await;
    give_agents(&t, thabo.id, &["scout"]).await;
    assert_eq!(t.db.activity_count().await, 0);

    // Role change: the actor is the second admin, the target is thabo.
    let res = t
        .as_admin(&second)
        .patch(&admin_url(thabo.id), json!({"role": "see_money"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.json());
    assert_eq!(t.db.activity_count().await, 1);
    let line = t.db.last_activity().await;
    assert_eq!(line.action, "admin.role_changed");
    assert_eq!(line.actor_kind, "person");
    assert_eq!(line.actor_id, Some(second.id.to_string()));
    assert_eq!(line.target_kind, "admin");
    assert_eq!(line.target_id, thabo.id.to_string());
    assert_eq!(
        line.details,
        json!({"from": "run_the_day", "to": "see_money"})
    );

    // Changing to the role they already have is not a change: no line.
    let res = t
        .as_admin(&second)
        .patch(&admin_url(thabo.id), json!({"role": "see_money"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.json());
    assert_eq!(t.db.activity_count().await, 1);

    // Profile change: the actor and the target are both the signed-in admin.
    let res = t
        .as_admin(&thabo)
        .patch("/api/ss/me", json!({"cell": "+27 82 000 0000"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.json());
    assert_eq!(t.db.activity_count().await, 2);
    let line = t.db.last_activity().await;
    assert_eq!(line.action, "admin.profile_changed");
    assert_eq!(line.actor_kind, "person");
    assert_eq!(line.actor_id, Some(thabo.id.to_string()));
    assert_eq!(line.target_kind, "admin");
    assert_eq!(line.target_id, thabo.id.to_string());
    assert_eq!(line.details, json!({"fields": ["cell"]}));

    // Removal: the actor removes thabo, who owned scout; the line lists the agent moved.
    let res = t
        .as_admin(&second)
        .patch(&admin_url(thabo.id), json!({"status": "removed"}))
        .await;
    assert_eq!(res.status(), 200, "{}", res.json());
    assert_eq!(t.db.activity_count().await, 3);
    let line = t.db.last_activity().await;
    assert_eq!(line.action, "admin.removed");
    assert_eq!(line.actor_kind, "person");
    assert_eq!(line.actor_id, Some(second.id.to_string()));
    assert_eq!(line.target_kind, "admin");
    assert_eq!(line.target_id, thabo.id.to_string());
    assert_eq!(line.details, json!({"agents": ["scout"]}));
}

/// Guard: a refused action (no sign-in, no permission, last Everything admin, unknown admin,
/// bad input) writes no line. Nothing is logged for a change that did not happen.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_refused_admin_action_writes_no_activity_line() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    let owner = t.owner_admin.clone();
    let stranger = TestAdmin {
        device: "e".repeat(64),
        ..owner.clone()
    };
    let nobody = Uuid::new_v4();

    // 401: no signed-in device.
    let res = t
        .as_admin(&stranger)
        .patch(&admin_url(thabo.id), json!({"role": "see_money"}))
        .await;
    assert_eq!(res.status(), 401);
    let res = t
        .as_admin(&stranger)
        .patch("/api/ss/me", json!({"cell": "1"}))
        .await;
    assert_eq!(res.status(), 401);
    // 403: signed in, but not allowed to change roles or remove anyone.
    let res = t
        .as_admin(&thabo)
        .patch(&admin_url(owner.id), json!({"role": "see_money"}))
        .await;
    assert_eq!(res.status(), 403);
    let res = t
        .as_admin(&thabo)
        .patch(&admin_url(owner.id), json!({"status": "removed"}))
        .await;
    assert_eq!(res.status(), 403);
    // 409: the last Everything admin cannot demote or remove themself.
    let res = t
        .as_admin(&owner)
        .patch(&admin_url(owner.id), json!({"role": "run_the_day"}))
        .await;
    assert_eq!(res.status(), 409);
    let res = t
        .as_admin(&owner)
        .patch(&admin_url(owner.id), json!({"status": "removed"}))
        .await;
    assert_eq!(res.status(), 409);
    // 404: no such admin.
    let res = t
        .as_admin(&owner)
        .patch(&admin_url(nobody), json!({"role": "see_money"}))
        .await;
    assert_eq!(res.status(), 404);
    // 400: a body the route does not accept (a role on the profile route, an unknown role).
    let res = t
        .as_admin(&thabo)
        .patch("/api/ss/me", json!({"role": "everything"}))
        .await;
    assert_eq!(res.status(), 400);
    let res = t
        .as_admin(&owner)
        .patch(&admin_url(thabo.id), json!({"role": "owner"}))
        .await;
    assert_eq!(res.status(), 400);

    assert_eq!(t.db.activity_count().await, 0);
    assert_eq!(role_of(&t, thabo.id).await, "run_the_day");
    assert_eq!(role_of(&t, owner.id).await, "everything");
}

/// Guard: same transaction. When the activity line cannot be written (a trigger refuses it,
/// standing in for any failure after the change was made), a role change and a profile change
/// roll back too, and no line is left. (Removal has its own test above.)
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failed_activity_line_rolls_back_role_and_profile_changes() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    sqlx::raw_sql(
        "CREATE FUNCTION refuse_admin_lines() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN IF NEW.action LIKE 'admin.%' THEN RAISE EXCEPTION 'injected failure'; END IF; \
         RETURN NEW; END $$; \
         CREATE TRIGGER refuse_admin_lines BEFORE INSERT ON audit_log \
         FOR EACH ROW EXECUTE FUNCTION refuse_admin_lines();",
    )
    .execute(&t.db.owner)
    .await
    .unwrap();

    let res = t
        .as_admin(&t.owner_admin)
        .patch(&admin_url(thabo.id), json!({"role": "see_money"}))
        .await;
    assert_eq!(res.status(), 500);
    assert_eq!(role_of(&t, thabo.id).await, "run_the_day");

    let res = t
        .as_admin(&thabo)
        .patch(
            "/api/ss/me",
            json!({"name": "Changed", "cell": "+27 82 000 0000"}),
        )
        .await;
    assert_eq!(res.status(), 500);
    let row = sqlx::query("SELECT name, cell FROM ss_admins WHERE id = $1")
        .bind(thabo.id)
        .fetch_one(&t.db.owner)
        .await
        .unwrap();
    assert_ne!(row.get::<String, _>("name"), "Changed");
    assert_eq!(row.get::<Option<String>, _>("cell"), None);
    assert_eq!(t.db.activity_count().await, 0);
}

// ---- round 4: the activity route through real roles, and a failure after the line -----------

/// Guard: the activity route's permission check, reached through the real sign-in and role
/// lookup. Everything reads the log; Run the day, See money and an anonymous caller do not.
/// (Task 7's tests hand-build a session; this one proves the role to permission mapping.)
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_activity_route_is_for_everything_admins_only() {
    let t = TestApp::new().await;
    let run_the_day = t.admin(Role::RunTheDay).await;
    let see_money = t.admin(Role::SeeMoney).await;
    t.db.record_sample().await;
    let uri = "/api/ss/activity";

    let res = t.as_admin(&t.owner_admin).get(uri).await;
    assert_eq!(res.status(), 200, "{}", res.json());
    assert_eq!(res.json()["rows"].as_array().unwrap().len(), 1);

    for who in [&run_the_day, &see_money] {
        let res = t.as_admin(who).get(uri).await;
        assert_eq!(res.status(), 403, "{:?}: {}", who.role, res.json());
        assert_eq!(res.json()["code"], "forbidden");
    }
    assert_eq!(t.anonymous().get(uri).await.status(), 401);
}

/// Make every UPDATE of an admin fail at COMMIT, after the activity line was inserted. A line
/// written in the change's own transaction is rolled back with it; a line written anywhere else
/// would stay behind.
async fn fail_every_admin_update_at_commit(t: &TestApp) {
    sqlx::raw_sql(
        "CREATE FUNCTION fail_at_commit() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN RAISE EXCEPTION 'injected failure at commit'; END $$; \
         CREATE CONSTRAINT TRIGGER fail_at_commit AFTER UPDATE ON ss_admins \
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION fail_at_commit();",
    )
    .execute(&t.db.owner)
    .await
    .unwrap();
}

/// Guard: a role change is one transaction with its activity line (a failure at commit leaves
/// the old role and no line).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failure_after_the_line_rolls_back_a_role_change() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    fail_every_admin_update_at_commit(&t).await;
    let res = t
        .as_admin(&t.owner_admin)
        .patch(&admin_url(thabo.id), json!({"role": "see_money"}))
        .await;
    assert_eq!(res.status(), 500);
    assert_eq!(role_of(&t, thabo.id).await, "run_the_day");
    assert_eq!(t.db.activity_count().await, 0);
}

/// Guard: a removal is one transaction with its activity line and the agent move.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failure_after_the_line_rolls_back_a_removal() {
    let t = TestApp::new().await;
    let second = t.admin(Role::Everything).await;
    give_agents(&t, second.id, &["scout"]).await;
    fail_every_admin_update_at_commit(&t).await;
    let res = t
        .as_admin(&t.owner_admin)
        .patch(&admin_url(second.id), json!({"status": "removed"}))
        .await;
    assert_eq!(res.status(), 500);
    let status: String = sqlx::query_scalar("SELECT status FROM ss_admins WHERE id = $1")
        .bind(second.id)
        .fetch_one(&t.db.owner)
        .await
        .unwrap();
    assert_eq!(status, "active");
    assert_eq!(
        agent_owners(&t).await,
        vec![("scout".to_owned(), second.id)]
    );
    assert_eq!(t.as_admin(&second).get("/api/ss/me").await.status(), 200);
    assert_eq!(t.db.activity_count().await, 0);
}

/// Guard: a profile change is one transaction with its activity line.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failure_after_the_line_rolls_back_a_profile_change() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    fail_every_admin_update_at_commit(&t).await;
    let res = t
        .as_admin(&thabo)
        .patch("/api/ss/me", json!({"name": "Changed"}))
        .await;
    assert_eq!(res.status(), 500);
    let name: String = sqlx::query_scalar("SELECT name FROM ss_admins WHERE id = $1")
        .bind(thabo.id)
        .fetch_one(&t.db.owner)
        .await
        .unwrap();
    assert_ne!(name, "Changed");
    assert_eq!(t.db.activity_count().await, 0);
}
