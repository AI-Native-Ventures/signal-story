//! Postgres-backed proofs for the Phase 6 channels registry (Task 18), through the real routes.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name ends in `postgres_tests`).

use buzz_core::ss::roles::Role;
use serde_json::{json, Value};

use crate::ss::p6::channels;
use crate::ss::test_support::TestApp;

const SEVEN: [&str; 7] = [
    "today",
    "outreach",
    "previews",
    "going-live",
    "posts",
    "money",
    "entrepreneurs",
];

fn slugs(list: &Value) -> Vec<String> {
    list.as_array()
        .expect("a list of channels")
        .iter()
        .map(|c| c["slug"].as_str().expect("a slug").to_owned())
        .collect()
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .expect("a list")
        .iter()
        .map(|v| v.as_str().expect("a string").to_owned())
        .collect()
}

async fn count(t: &TestApp, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(&t.db.owner)
        .await
        .expect("count rows")
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn seven_channels_in_board_order() {
    let t = TestApp::new().await;
    let res = t.as_admin(&t.owner_admin).get("/api/ss/channels").await;
    assert_eq!(res.status(), 200);
    let rows = res.json();
    assert_eq!(slugs(&rows), SEVEN);
    // The default agents, in the order the New channel board draws its chips.
    let agents: Vec<Vec<String>> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|c| strings(&c["agents"]))
        .collect();
    assert_eq!(
        agents,
        vec![
            vec![
                "designer",
                "publisher",
                "success",
                "bookkeeper",
                "scout",
                "messenger",
                "support"
            ],
            vec!["scout", "messenger"],
            vec!["designer", "scout", "support"],
            vec!["designer", "success"],
            vec!["publisher", "success"],
            vec!["bookkeeper", "support"],
            vec!["success", "support"],
        ]
    );
    // Every seeded channel is a default, posts on all three events and tells me when named.
    for c in rows.as_array().unwrap() {
        assert_eq!(c["isDefault"], true, "{c}");
        assert_eq!(
            c["postWhen"],
            json!({"start": true, "needsPerson": true, "finished": true})
        );
        assert_eq!(c["tellMe"], "named");
        assert_eq!(c["archivedAt"], Value::Null);
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn create_channel_sets_slug_agents_and_defaults() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    let res = t
        .as_admin(&thabo)
        .post(
            "/api/ss/channels",
            json!({"name": "Going live late", "purpose": "Late go-lives",
                   "agents": ["success", "designer"]}),
        )
        .await;
    assert_eq!(res.status(), 201);
    let body = res.json();
    assert_eq!(body["slug"], "going-live-late");
    assert_eq!(body["name"], "Going live late");
    assert_eq!(body["purpose"], "Late go-lives");
    assert_eq!(body["isDefault"], false);
    assert_eq!(body["position"], 8);
    assert_eq!(body["createdBy"], thabo.id.to_string());
    // Agents come back in board order, whatever order they were sent in.
    assert_eq!(body["agents"], json!(["designer", "success"]));
    assert_eq!(
        body["postWhen"],
        json!({"start": true, "needsPerson": true, "finished": true})
    );
    assert_eq!(body["tellMe"], "named");
    let line = t.db.last_activity().await;
    assert_eq!(line.action, "channel.created");
    assert_eq!(line.target_kind, "channel");
    assert_eq!(line.target_id, "going-live-late");
    assert_eq!(
        line.actor_id.as_deref(),
        Some(thabo.id.to_string().as_str())
    );

    // It is the eighth channel in the list.
    let list = t.as_admin(&thabo).get("/api/ss/channels").await.json();
    assert_eq!(
        slugs(&list).last().map(String::as_str),
        Some("going-live-late")
    );
    assert_eq!(slugs(&list).len(), 8);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn create_channel_takes_post_rules_and_tell_me() {
    let t = TestApp::new().await;
    let res = t
        .as_admin(&t.owner_admin)
        .post(
            "/api/ss/channels",
            json!({"name": "Café orders", "purpose": "",
                   "agents": ["support"],
                   "postWhen": {"start": false, "finished": false},
                   "tellMe": "every_thread"}),
        )
        .await;
    assert_eq!(res.status(), 201);
    let body = res.json();
    // The accent is dropped from the address, the name is kept as typed.
    assert_eq!(body["slug"], "cafe-orders");
    assert_eq!(body["name"], "Café orders");
    assert_eq!(
        body["postWhen"],
        json!({"start": false, "needsPerson": true, "finished": false})
    );
    assert_eq!(body["tellMe"], "every_thread");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn name_taken_see_money_refused_default_not_archivable() {
    let t = TestApp::new().await;
    let owner = t.as_admin(&t.owner_admin);
    let create = |name: &str| {
        let owner = owner.clone();
        let name = name.to_owned();
        async move {
            owner
                .post("/api/ss/channels", json!({"name": name, "agents": []}))
                .await
        }
    };
    let res = create("Previews").await;
    assert_eq!(
        (res.status(), res.json()["error"].clone()),
        (409, json!("name_taken"))
    );
    // Any case, and any name that makes the same address.
    for name in ["PREVIEWS", "  previews ", "Going live", "going_live"] {
        let res = create(name).await;
        assert_eq!(
            (res.status(), res.json()["error"].clone()),
            (409, json!("name_taken")),
            "{name}"
        );
    }
    // Nothing was written for any of the refusals.
    assert_eq!(count(&t, "ss_channels").await, 7);
    assert_eq!(t.db.activity_count().await, 0);

    let money = t.admin(Role::SeeMoney).await;
    let res = t
        .as_admin(&money)
        .post(
            "/api/ss/channels",
            json!({"name": "Anything", "agents": []}),
        )
        .await;
    assert_eq!(res.status(), 403);
    assert_eq!(count(&t, "ss_channels").await, 7);

    // Every one of the seven refuses to be archived, and nothing changes.
    for slug in SEVEN {
        let res = owner
            .post(&format!("/api/ss/channels/{slug}/archive"), json!({}))
            .await;
        assert_eq!(
            (res.status(), res.json()["error"].clone()),
            (409, json!("default_channel")),
            "{slug}"
        );
    }
    let list = owner.get("/api/ss/channels").await.json();
    assert_eq!(slugs(&list), SEVEN);
    assert_eq!(t.db.activity_count().await, 0);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn creating_refuses_bad_input_and_writes_nothing() {
    let t = TestApp::new().await;
    let owner = t.as_admin(&t.owner_admin);
    let cases = [
        (json!({"name": "", "agents": []}), "name_empty"),
        (json!({"name": "   ", "agents": []}), "name_empty"),
        (json!({"name": "???", "agents": []}), "name_empty"),
        (
            json!({"name": "x".repeat(61), "agents": []}),
            "name_too_long",
        ),
        (
            json!({"name": "Fine", "purpose": "p".repeat(281)}),
            "purpose_too_long",
        ),
        (
            json!({"name": "Fine", "agents": ["scout", "nobody"]}),
            "unknown_agent",
        ),
        (json!({"name": "Fine", "tellMe": "always"}), "bad_tell_me"),
        (json!({"name": "Fine", "surprise": true}), "bad_body"),
        (json!({"purpose": "no name"}), "bad_body"),
    ];
    for (body, code) in cases {
        let res = owner.post("/api/ss/channels", body.clone()).await;
        assert_eq!(
            (res.status(), res.json()["error"].clone()),
            (400, json!(code)),
            "{body}"
        );
    }
    assert_eq!(count(&t, "ss_channels").await, 7);
    assert_eq!(count(&t, "ss_channel_agents").await, 20);
    assert_eq!(count(&t, "ss_channel_post_rules").await, 7);
    assert_eq!(count(&t, "ss_channel_admin_prefs").await, 0);
    assert_eq!(t.db.activity_count().await, 0);
    // Not signed in.
    let res = t
        .anonymous()
        .post("/api/ss/channels", json!({"name": "Fine"}))
        .await;
    assert_eq!(res.status(), 401);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_admins_making_the_same_channel_at_once_make_one() {
    let t = TestApp::new().await;
    let a = t.as_admin(&t.owner_admin);
    let b = t.as_admin(&t.admin(Role::RunTheDay).await);
    let body = json!({"name": "Late go-lives", "agents": ["designer"]});
    let (x, y) = tokio::join!(
        a.post("/api/ss/channels", body.clone()),
        b.post("/api/ss/channels", body.clone())
    );
    let mut statuses = [x.status(), y.status()];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 409]);
    assert_eq!(count(&t, "ss_channels").await, 8);
    assert_eq!(t.db.activity_count().await, 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_different_channels_at_once_get_two_positions() {
    let t = TestApp::new().await;
    let a = t.as_admin(&t.owner_admin);
    let b = t.as_admin(&t.admin(Role::RunTheDay).await);
    let (x, y) = tokio::join!(
        a.post("/api/ss/channels", json!({"name": "First one"})),
        b.post("/api/ss/channels", json!({"name": "Second one"}))
    );
    assert_eq!((x.status(), y.status()), (201, 201));
    let mut positions = [
        x.json()["position"].as_i64().unwrap(),
        y.json()["position"].as_i64().unwrap(),
    ];
    positions.sort_unstable();
    assert_eq!(positions, [8, 9]);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn agent_may_post_only_where_it_is_a_member() {
    let t = TestApp::new().await;
    assert!(channels::agent_may_post(&t.db.app, "scout", "outreach")
        .await
        .unwrap());
    assert!(!channels::agent_may_post(&t.db.app, "scout", "money")
        .await
        .unwrap());
    // A channel that does not exist has no members.
    assert!(!channels::agent_may_post(&t.db.app, "scout", "nowhere")
        .await
        .unwrap());

    // Membership follows an edit...
    let owner = t.as_admin(&t.owner_admin);
    let res = owner
        .patch(
            "/api/ss/channels/money",
            json!({"agents": ["bookkeeper", "scout"]}),
        )
        .await;
    assert_eq!(res.status(), 200);
    assert!(channels::agent_may_post(&t.db.app, "scout", "money")
        .await
        .unwrap());
    assert!(!channels::agent_may_post(&t.db.app, "support", "money")
        .await
        .unwrap());

    // ...and an archived channel has no one who may post.
    let made = owner
        .post(
            "/api/ss/channels",
            json!({"name": "Temp", "agents": ["scout"]}),
        )
        .await;
    assert_eq!(made.status(), 201);
    assert!(channels::agent_may_post(&t.db.app, "scout", "temp")
        .await
        .unwrap());
    assert_eq!(
        owner
            .post("/api/ss/channels/temp/archive", json!({}))
            .await
            .status(),
        200
    );
    assert!(!channels::agent_may_post(&t.db.app, "scout", "temp")
        .await
        .unwrap());
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn changing_a_channel_changes_it_and_logs_what_changed() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    let c = t.as_admin(&thabo);
    let res = c
        .patch(
            "/api/ss/channels/outreach",
            json!({"agents": ["messenger", "scout", "support"],
                   "postWhen": {"finished": false},
                   "purpose": "Writing to new businesses."}),
        )
        .await;
    assert_eq!(res.status(), 200);
    let body = res.json();
    assert_eq!(body["agents"], json!(["scout", "messenger", "support"]));
    assert_eq!(
        body["postWhen"],
        json!({"start": true, "needsPerson": true, "finished": false})
    );
    assert_eq!(body["purpose"], "Writing to new businesses.");
    let line = t.db.last_activity().await;
    assert_eq!(line.action, "channel.changed");
    assert_eq!(line.target_id, "outreach");
    assert_eq!(
        line.details["fields"],
        json!(["purpose", "agents", "postWhen"])
    );

    // Sending the same thing again changes nothing and logs nothing.
    let lines = t.db.activity_count().await;
    let again = c
        .patch(
            "/api/ss/channels/outreach",
            json!({"agents": ["support", "scout", "messenger"], "postWhen": {"finished": false}}),
        )
        .await;
    assert_eq!(again.status(), 200);
    assert_eq!(t.db.activity_count().await, lines);

    // A rename keeps the address (threads point at it); a taken name is refused.
    let renamed = c
        .patch("/api/ss/channels/outreach", json!({"name": "Reaching out"}))
        .await;
    assert_eq!(renamed.status(), 200);
    assert_eq!(renamed.json()["slug"], "outreach");
    assert_eq!(renamed.json()["name"], "Reaching out");
    let clash = c
        .patch("/api/ss/channels/outreach", json!({"name": "Money"}))
        .await;
    assert_eq!(
        (clash.status(), clash.json()["error"].clone()),
        (409, json!("name_taken"))
    );
    let clash = c
        .patch("/api/ss/channels/outreach", json!({"name": "Going Live"}))
        .await;
    assert_eq!(clash.status(), 409);
    // Giving a channel its own name back in another case is not a clash with itself.
    let same = c
        .patch("/api/ss/channels/outreach", json!({"name": "REACHING OUT"}))
        .await;
    assert_eq!(same.status(), 200);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_refused_change_changes_nothing() {
    let t = TestApp::new().await;
    let owner = t.as_admin(&t.owner_admin);
    let before = owner.get("/api/ss/channels").await.json();
    let cases = [
        (json!({}), 400),
        (
            json!({"agents": ["scout", "nobody"], "purpose": "changed"}),
            400,
        ),
        (json!({"purpose": "p".repeat(281)}), 400),
        (json!({"tellMe": "sometimes"}), 400),
        (json!({"name": "Money", "purpose": "changed"}), 409),
    ];
    for (body, status) in cases {
        let res = owner.patch("/api/ss/channels/previews", body.clone()).await;
        assert_eq!(res.status(), status, "{body}");
    }
    assert_eq!(owner.get("/api/ss/channels").await.json(), before);
    assert_eq!(t.db.activity_count().await, 0);
    let res = owner
        .patch("/api/ss/channels/nowhere", json!({"purpose": "x"}))
        .await;
    assert_eq!(res.status(), 404);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn tell_me_is_each_admins_own_and_needs_no_channel_permission() {
    let t = TestApp::new().await;
    let thabo = t.admin(Role::RunTheDay).await;
    let money = t.admin(Role::SeeMoney).await;
    let owner = t.as_admin(&t.owner_admin);
    let c = t.as_admin(&thabo);

    let res = c
        .patch("/api/ss/channels/previews", json!({"tellMe": "never"}))
        .await;
    assert_eq!(res.status(), 200);
    assert_eq!(res.json()["tellMe"], "never");
    // Nobody else sees it, and a choice about yourself is not an activity line.
    let mine = c.get("/api/ss/channels").await.json();
    let theirs = owner.get("/api/ss/channels").await.json();
    let tell = |list: &Value| {
        list.as_array()
            .unwrap()
            .iter()
            .find(|c| c["slug"] == "previews")
            .unwrap()["tellMe"]
            .clone()
    };
    assert_eq!(
        (tell(&mine), tell(&theirs)),
        (json!("never"), json!("named"))
    );
    assert_eq!(t.db.activity_count().await, 0);

    // The same choice can be changed again, and the other admin keeps theirs.
    owner
        .patch(
            "/api/ss/channels/previews",
            json!({"tellMe": "every_thread"}),
        )
        .await;
    let mine = c.get("/api/ss/channels").await.json();
    let theirs = owner.get("/api/ss/channels").await.json();
    assert_eq!(
        (tell(&mine), tell(&theirs)),
        (json!("never"), json!("every_thread"))
    );

    // See money cannot see the channels at all, so cannot set a choice either.
    let res = t
        .as_admin(&money)
        .patch("/api/ss/channels/previews", json!({"tellMe": "never"}))
        .await;
    assert_eq!(res.status(), 403);
    // Nor change the channel itself.
    let res = t
        .as_admin(&money)
        .patch("/api/ss/channels/previews", json!({"purpose": "x"}))
        .await;
    assert_eq!(res.status(), 403);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn archiving_a_custom_channel_hides_it_and_logs_once() {
    let t = TestApp::new().await;
    let owner = t.as_admin(&t.owner_admin);
    let made = owner
        .post(
            "/api/ss/channels",
            json!({"name": "Temp", "agents": ["scout"]}),
        )
        .await;
    assert_eq!(made.status(), 201);

    let res = owner.post("/api/ss/channels/temp/archive", json!({})).await;
    assert_eq!(res.status(), 200);
    assert!(res.json()["archivedAt"].is_string());
    let line = t.db.last_activity().await;
    assert_eq!(
        (line.action.as_str(), line.target_id.as_str()),
        ("channel.archived", "temp")
    );
    let list = owner.get("/api/ss/channels").await.json();
    assert_eq!(slugs(&list), SEVEN);

    // Again: the same answer, no second line.
    let lines = t.db.activity_count().await;
    let again = owner.post("/api/ss/channels/temp/archive", json!({})).await;
    assert_eq!(again.status(), 200);
    assert_eq!(t.db.activity_count().await, lines);

    // An archived channel cannot be edited, and its name stays taken.
    let res = owner
        .patch("/api/ss/channels/temp", json!({"purpose": "x"}))
        .await;
    assert_eq!(
        (res.status(), res.json()["error"].clone()),
        (409, json!("channel_archived"))
    );
    let res = owner
        .post("/api/ss/channels", json!({"name": "Temp"}))
        .await;
    assert_eq!(
        (res.status(), res.json()["error"].clone()),
        (409, json!("name_taken"))
    );
    let res = owner
        .post("/api/ss/channels/nowhere/archive", json!({}))
        .await;
    assert_eq!(res.status(), 404);

    // Run the day may archive; See money may not.
    let thabo = t.admin(Role::RunTheDay).await;
    let other = owner
        .post("/api/ss/channels", json!({"name": "Other"}))
        .await;
    assert_eq!(other.status(), 201);
    let money = t.admin(Role::SeeMoney).await;
    assert_eq!(
        t.as_admin(&money)
            .post("/api/ss/channels/other/archive", json!({}))
            .await
            .status(),
        403
    );
    assert_eq!(
        t.as_admin(&thabo)
            .post("/api/ss/channels/other/archive", json!({}))
            .await
            .status(),
        200
    );
}

/// The list statement at ten times the size (300 channels, 2,100 memberships): one plan, no
/// sequential scan of a big table, well under the 1 second a user call may take. Run with
/// `--nocapture` to print the plan.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn channels_list_plan_at_ten_times_the_size() {
    let t = TestApp::new().await;
    sqlx::raw_sql(
        "INSERT INTO ss_channels (slug, name, purpose, position) \
           SELECT 'c' || g, 'Channel ' || g, '', 7 + g FROM generate_series(1, 293) g; \
         INSERT INTO ss_channel_post_rules (channel_slug) \
           SELECT slug FROM ss_channels WHERE NOT is_default; \
         INSERT INTO ss_channel_agents (channel_slug, agent_slug) \
           SELECT c.slug, a FROM ss_channels c, \
             unnest(ARRAY['designer','publisher','success','bookkeeper','scout','messenger','support']) a \
           WHERE NOT c.is_default; \
         ANALYZE ss_channels; ANALYZE ss_channel_agents; ANALYZE ss_channel_post_rules;",
    )
    .execute(&t.db.owner)
    .await
    .expect("seed ten times the channels");
    let sql = format!(
        "EXPLAIN (ANALYZE, BUFFERS) {}",
        buzz_db::ss_p6::channels::LIST_SQL
            .replace(
                "$1::text[]",
                "ARRAY['designer','publisher','success','bookkeeper','scout','messenger','support']"
            )
            .replace("$2", &format!("'{}'::uuid", t.owner_admin.id))
            .replace("$3", "true")
            .replace("$4", "'named'")
    );
    let mut ms = 0.0;
    for _ in 0..3 {
        let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql.clone()))
            .fetch_all(&t.db.owner)
            .await
            .expect("explain the list");
        let plan = lines.join("\n");
        ms = plan
            .lines()
            .find_map(|l| l.trim().strip_prefix("Execution Time: "))
            .and_then(|r| r.trim_end_matches(" ms").parse::<f64>().ok())
            .expect("an execution time");
        eprintln!("---- channels list (300 channels)\n{plan}\n");
    }
    assert!(ms < 50.0, "the list took {ms} ms");
    // And the route returns all 300 channels.
    let list = t
        .as_admin(&t.owner_admin)
        .get("/api/ss/channels")
        .await
        .json();
    assert_eq!(slugs(&list).len(), 300);
}

// ---------------------------------------------------------------------------------------------
// The address (fix round 1, ruling R177)
// ---------------------------------------------------------------------------------------------

#[tokio::test]
#[ignore = "requires Postgres"]
async fn create_takes_the_slug_the_desktop_draft_sends() {
    let t = TestApp::new().await;
    let owner = t.as_admin(&t.owner_admin);
    // The desktop draft, as the form hands it over: name, slug, purpose, agents, postWhen, tellMe.
    let res = owner
        .post(
            "/api/ss/channels",
            json!({"name": "Late shift", "slug": "late-shift", "purpose": "Evenings",
                   "agents": ["support"],
                   "postWhen": {"start": true, "needsPerson": true, "finished": false},
                   "tellMe": "named"}),
        )
        .await;
    assert_eq!(res.status(), 201);
    assert_eq!(res.json()["slug"], "late-shift");
    assert_eq!(t.db.last_activity().await.target_id, "late-shift");

    // A sent slug is the address even when it is not the one the name would give.
    let res = owner
        .post(
            "/api/ss/channels",
            json!({"name": "Night work", "slug": "nights", "agents": []}),
        )
        .await;
    assert_eq!(res.status(), 201);
    assert_eq!(res.json()["slug"], "nights");

    // Left out, the server works it out from the name (the accent goes, the hyphen joins).
    let res = owner
        .post(
            "/api/ss/channels",
            json!({"name": "Café orders", "agents": []}),
        )
        .await;
    assert_eq!(res.status(), 201);
    assert_eq!(res.json()["slug"], "cafe-orders");
    assert_eq!(count(&t, "ss_channels").await, 10);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_slug_that_breaks_the_rule_or_is_taken_is_refused_and_writes_nothing() {
    let t = TestApp::new().await;
    let owner = t.as_admin(&t.owner_admin);
    for bad in [
        "",
        "Late-Shift",
        "late shift",
        "late--shift",
        "-late",
        "late-",
        "café",
        "late_shift",
        "a/b",
    ] {
        let res = owner
            .post(
                "/api/ss/channels",
                json!({"name": "Late shift", "slug": bad, "agents": []}),
            )
            .await;
        assert_eq!(
            (res.status(), res.json()["error"].clone()),
            (400, json!("bad_slug")),
            "{bad:?}"
        );
    }
    let too_long = owner
        .post(
            "/api/ss/channels",
            json!({"name": "Late shift", "slug": "a".repeat(65), "agents": []}),
        )
        .await;
    assert_eq!(
        (too_long.status(), too_long.json()["error"].clone()),
        (400, json!("bad_slug"))
    );
    // The address of one of the seven, under another name.
    let res = owner
        .post(
            "/api/ss/channels",
            json!({"name": "Something else", "slug": "money", "agents": []}),
        )
        .await;
    assert_eq!(
        (res.status(), res.json()["error"].clone()),
        (409, json!("slug_taken"))
    );
    // The address of an archived channel stays taken.
    let made = owner
        .post(
            "/api/ss/channels",
            json!({"name": "Old one", "slug": "old-one", "agents": []}),
        )
        .await;
    assert_eq!(made.status(), 201);
    assert_eq!(
        owner
            .post("/api/ss/channels/old-one/archive", json!({}))
            .await
            .status(),
        200
    );
    let res = owner
        .post(
            "/api/ss/channels",
            json!({"name": "Older one", "slug": "old-one", "agents": []}),
        )
        .await;
    assert_eq!(
        (res.status(), res.json()["error"].clone()),
        (409, json!("slug_taken"))
    );
    // Only the one created channel exists beside the seven, with its two activity lines.
    assert_eq!(count(&t, "ss_channels").await, 8);
    assert_eq!(t.db.activity_count().await, 2);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_creates_with_the_same_slug_make_one_channel() {
    let t = TestApp::new().await;
    let owner = t.as_admin(&t.owner_admin);
    let a = owner.post(
        "/api/ss/channels",
        json!({"name": "First name", "slug": "shared", "agents": []}),
    );
    let b = owner.post(
        "/api/ss/channels",
        json!({"name": "Second name", "slug": "shared", "agents": []}),
    );
    let (a, b) = tokio::join!(a, b);
    let mut statuses = [a.status(), b.status()];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 409]);
    assert_eq!(count(&t, "ss_channels").await, 8);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_list_and_one_channel_read_the_same_row() {
    use buzz_db::ss_p6::channels as store;
    let t = TestApp::new().await;
    let order: Vec<String> = channels::CHANNEL_AGENT_ORDER
        .iter()
        .map(|a| (*a).to_owned())
        .collect();
    // A pref that differs from the default, so the notify column is not just the fallback.
    let res = t
        .as_admin(&t.owner_admin)
        .patch("/api/ss/channels/money", json!({"tellMe": "never"}))
        .await;
    assert_eq!(res.status(), 200);
    let mut conn = t.db.owner.acquire().await.unwrap();
    let list = store::list(&mut conn, t.owner_admin.id, &order)
        .await
        .unwrap();
    assert_eq!(list.len(), 7);
    for row in &list {
        let one = store::get(&mut conn, &row.slug, t.owner_admin.id, &order)
            .await
            .unwrap();
        assert_eq!(one.as_ref(), Some(row), "{}", row.slug);
    }
    let money = list.iter().find(|r| r.slug == "money").unwrap();
    assert_eq!(money.notify, "never");
    // The defaults come from the one place: a channel with no pref says `named`, rules say true.
    let previews = list.iter().find(|r| r.slug == "previews").unwrap();
    assert_eq!(previews.notify, store::DEFAULT_NOTIFY);
    assert!(previews.on_start && previews.on_needs_person && previews.on_finished);
}
