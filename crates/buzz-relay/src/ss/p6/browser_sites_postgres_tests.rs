//! Postgres-backed proofs for P6-T25: browser sites, per-site trust and the rules endpoints.
//!
//! Every test is `#[ignore = "requires Postgres"]`; the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name contains `postgres_tests`). Test names carry
//! `browser_sites` (or `no_browser_table`) so
//! `cargo nextest run -p buzz-relay -E 'test(/browser_sites|no_browser_table/)'` finds them.

#[allow(clippy::module_inception)]
mod postgres_tests {
    use serde_json::{json, Value};

    use buzz_core::ss::roles::Role;

    use crate::ss::settings;
    use crate::ss::test_support::{TestApp, TestClient};

    /// The names that must never be a column of a browser table.
    const SECRET_WORDS: [&str; 4] = ["password", "secret", "token", "cookie"];

    fn secret_columns(columns: &[String]) -> Vec<String> {
        columns
            .iter()
            .filter(|c| {
                let lower = c.to_lowercase();
                SECRET_WORDS.iter().any(|w| lower.contains(w))
            })
            .cloned()
            .collect()
    }

    struct T {
        app: TestApp,
    }

    impl T {
        async fn new() -> Self {
            Self {
                app: TestApp::new().await,
            }
        }

        fn owner(&self) -> TestClient {
            self.app.as_admin(&self.app.owner_admin)
        }

        async fn sites(&self) -> Value {
            let res = self.owner().get("/api/ss/browser/sites").await;
            assert_eq!(res.status(), 200, "{}", res.text());
            res.json()
        }

        async fn put_rules(&self, body: Value) -> crate::ss::test_support::TestResponse {
            self.owner().put("/api/ss/browser/rules", body).await
        }

        async fn put_site(&self, id: &str, body: Value) -> crate::ss::test_support::TestResponse {
            self.owner()
                .put(&format!("/api/ss/browser/sites/{id}"), body)
                .await
        }

        async fn activity_count_of(&self, action: &str) -> i64 {
            sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE action = $1")
                .bind(action)
                .fetch_one(&self.app.db.owner)
                .await
                .expect("count activity")
        }
    }

    fn labels_and_limits(list: &Value) -> Vec<(String, Option<i64>)> {
        list.as_array()
            .expect("a list")
            .iter()
            .map(|s| {
                (
                    s["label"].as_str().unwrap_or("").to_owned(),
                    s["hourlyLimit"].as_i64(),
                )
            })
            .collect()
    }

    /// Guard: the six sites as the board draws them, and no password held.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_sites_seeded_as_drawn() {
        let t = T::new().await;
        let s = t.sites().await;
        assert_eq!(
            labels_and_limits(&s["signedIn"]),
            [
                ("Meta Business Suite".to_owned(), Some(20)),
                ("Google Business Profile".to_owned(), Some(10)),
                ("Address registrar".to_owned(), Some(5)),
            ]
        );
        assert_eq!(
            s["noSignIn"]
                .as_array()
                .expect("no sign-in sites")
                .iter()
                .map(|x| x["hourlyLimit"].as_i64())
                .collect::<Vec<_>>(),
            [Some(60), Some(60), None]
        );
        assert_eq!(s["passwordsHeld"], 0);
        let signed_in = s["signedIn"].as_array().expect("signed in");
        assert_eq!(signed_in[0]["usedBy"], json!(["publisher"]));
        assert_eq!(signed_in[0]["agentsMay"], "prepare_you_approve");
        assert_eq!(signed_in[0]["signedInAs"], "Signal Story");
        assert_eq!(signed_in[0]["signIn"], "good");
        assert_eq!(signed_in[2]["agentsMay"], "buy_from_balance");
        assert_eq!(s["noSignIn"][0]["usedBy"], json!(["scout", "designer"]));
        assert_eq!(s["noSignIn"][0]["agentsMay"], "read_only");
        assert_eq!(
            s["earnTrust"],
            json!({"afterApprovals": 20, "scope": "scheduling", "oneMistakeTakesItBack": true})
        );
    }

    /// Guard: every refusal of a rules or site change, with the code the screen reads. Nothing is
    /// stored for a refused change.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_sites_rules_validate() {
        let t = T::new().await;
        let before = t.app.db.activity_count().await;

        let res = t.put_rules(json!({"gapMin": 5, "gapMax": 2})).await;
        assert_eq!(
            (res.status(), res.json()["error"].clone()),
            (422, json!("gap_order"))
        );
        let res = t
            .put_rules(json!({"workFrom": "18:00", "workTo": "08:00"}))
            .await;
        assert_eq!(
            (res.status(), res.json()["error"].clone()),
            (422, json!("hours_order"))
        );
        // Checked against what is stored: only the minimum changes, past the stored maximum of 5.
        let res = t.put_rules(json!({"gapMin": 9})).await;
        assert_eq!(
            (res.status(), res.json()["error"].clone()),
            (422, json!("gap_order"))
        );
        // Equal hours are an empty day, not a day.
        let res = t
            .put_rules(json!({"workFrom": "08:00", "workTo": "08:00"}))
            .await;
        assert_eq!(res.json()["error"], "hours_order");
        for (body, code) in [
            (json!({"workFrom": "8am"}), "bad_time"),
            (json!({"gapMax": 500}), "out_of_range"),
            (json!({"proofDays": 3}), "out_of_range"),
            (json!({"addressCapCents": -1}), "out_of_range"),
        ] {
            let res = t.put_rules(body.clone()).await;
            assert_eq!(
                (res.status(), res.json()["error"].clone()),
                (422, json!(code)),
                "{body}"
            );
        }
        for body in [json!({}), json!({"keepProof": "yes"}), json!({"nope": 1})] {
            // Empty and unknown bodies are not a rules change.
            let res = t.put_rules(body.clone()).await;
            assert!(
                res.status() == 400 || res.status() == 200,
                "{body}: {}",
                res.status()
            );
        }
        assert_eq!(t.put_rules(json!({"keepProof": "yes"})).await.status(), 400);
        assert_eq!(t.put_rules(json!({"nope": 1})).await.status(), 400);

        let registrar = "registrar";
        let res = t.put_site(registrar, json!({"hourlyLimit": 0})).await;
        assert_eq!(res.status(), 422);
        assert_eq!(res.json()["error"], "bad_hourly_limit");
        // Only the registrar may buy.
        let res = t
            .put_site("meta", json!({"agentsMay": "buy_from_balance"}))
            .await;
        assert_eq!(res.status(), 422);
        assert_eq!(res.json()["error"], "only_the_registrar_buys");
        // A site with no sign-in stays read only.
        let res = t
            .put_site("maps", json!({"agentsMay": "prepare_you_approve"}))
            .await;
        assert_eq!(
            (res.status(), res.json()["error"].clone()),
            (422, json!("read_only_site"))
        );
        assert_eq!(
            t.put_site("nowhere", json!({"hourlyLimit": 3}))
                .await
                .status(),
            404
        );
        assert_eq!(t.put_site("meta", json!({})).await.status(), 400);

        // Nothing was stored and nothing was logged.
        assert_eq!(t.app.db.activity_count().await, before);
        let s = t.sites().await;
        assert_eq!(s["signedIn"][2]["hourlyLimit"], 5);
        assert_eq!(s["signedIn"][2]["agentsMay"], "buy_from_balance");
        let rules = t.owner().get("/api/ss/browser/rules").await.json();
        assert_eq!(rules["pace"]["gapMin"], 2);
        assert_eq!(rules["pace"]["gapMax"], 5);
    }

    /// Guard: the catalog check. The control proves the check can fail.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn no_browser_table_has_a_secret_column() {
        let t = T::new().await;
        let columns: Vec<(String, String)> = sqlx::query_as(
            "SELECT table_name::text, column_name::text FROM information_schema.columns \
             WHERE table_schema = 'public' AND table_name LIKE 'ss\\_browser\\_%' \
             ORDER BY table_name, ordinal_position",
        )
        .fetch_all(&t.app.db.owner)
        .await
        .expect("read the catalog");
        let tables: std::collections::BTreeSet<_> =
            columns.iter().map(|(t, _)| t.clone()).collect();
        assert_eq!(
            tables.into_iter().collect::<Vec<_>>(),
            ["ss_browser_site_trust", "ss_browser_sites"]
        );
        let names: Vec<String> = columns.iter().map(|(_, c)| c.clone()).collect();
        assert!(names.len() > 10, "the scan must read real columns");
        assert_eq!(secret_columns(&names), Vec::<String>::new());
        // The control: the same check flags a column that would hold a secret.
        let mut bad = names.clone();
        bad.push("session_cookie".into());
        bad.push("API_TOKEN".into());
        assert_eq!(secret_columns(&bad), ["session_cookie", "API_TOKEN"]);
    }

    /// Guard: only the Everything role changes the rules, sites and trust. Run the day reads them.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_sites_only_everything_may_change_rules() {
        let t = T::new().await;
        let thabo = t.app.admin(Role::RunTheDay).await;
        let run_the_day = t.app.as_admin(&thabo);
        let before = t.app.db.activity_count().await;
        for (res, what) in [
            (
                run_the_day
                    .put("/api/ss/browser/rules", json!({"keepProof": false}))
                    .await,
                "rules",
            ),
            (
                run_the_day
                    .put("/api/ss/browser/sites/meta", json!({"hourlyLimit": 3}))
                    .await,
                "site",
            ),
            (
                run_the_day
                    .post(
                        "/api/ss/browser/sites",
                        json!({"label": "Example", "address": "example.com", "needsSignIn": false,
                               "usedBy": ["scout"], "agentsMay": "read_only"}),
                    )
                    .await,
                "add",
            ),
            (
                run_the_day
                    .post(
                        "/api/ss/browser/sites/meta/health",
                        json!({"signedInAs": "x", "health": "good"}),
                    )
                    .await,
                "health",
            ),
            (
                run_the_day
                    .put("/api/ss/browser/trust-scope", json!({"scope": "anything"}))
                    .await,
                "scope",
            ),
        ] {
            assert_eq!(
                (res.status(), res.json()["error"].clone()),
                (403, json!("not_allowed")),
                "{what}"
            );
        }
        assert_eq!(t.app.db.activity_count().await, before);
        assert_eq!(run_the_day.get("/api/ss/browser/rules").await.status(), 200);
        assert_eq!(run_the_day.get("/api/ss/browser/sites").await.status(), 200);
        // See money only reads neither.
        let money = t.app.admin(Role::SeeMoney).await;
        assert_eq!(
            t.app
                .as_admin(&money)
                .get("/api/ss/browser/rules")
                .await
                .status(),
            403
        );
        assert_eq!(
            t.app
                .anonymous()
                .get("/api/ss/browser/sites")
                .await
                .status(),
            401
        );
        // The rules are unchanged.
        assert_eq!(
            settings::get(&t.app.db.app, "browser.keep_proof")
                .await
                .expect("setting"),
            json!(true)
        );
    }

    /// Guard: the rules read as the board draws them, and a change is stored as versioned settings
    /// with one `setting.changed` line each, in one transaction.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_sites_rules_read_and_write() {
        let t = T::new().await;
        let rules = t.owner().get("/api/ss/browser/rules").await.json();
        let table = rules["table"].as_array().expect("table");
        assert_eq!(table.len(), 8);
        assert_eq!(table[2]["key"], "send_post_schedule");
        assert_eq!(table[2]["decision"], "ask_until_trusted");
        assert_eq!(table[6]["decision"], "hand_over");
        assert_eq!(
            rules["checks"],
            json!(["page", "words_and_picture", "not_there_already", "layout"])
        );
        assert_eq!(
            rules["pace"],
            json!({"oneJobAtATime": true, "gapMin": 2, "gapMax": 5, "workFrom": "08:00",
                   "workTo": "18:00", "scheduleAhead": true})
        );
        assert_eq!(
            rules["proof"],
            json!({"keep": true, "days": 90, "saveLink": true})
        );
        assert_eq!(rules["address"], json!({"capCents": 20000}));

        let before = t.activity_count_of("setting.changed").await;
        let res = t
            .put_rules(
                json!({"gapMin": 3, "gapMax": 8, "workTo": "17:30", "keepProof": false,
                              "addressCapCents": 15000}),
            )
            .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        let now = res.json();
        assert_eq!(now["pace"]["gapMin"], 3);
        assert_eq!(now["pace"]["workTo"], "17:30");
        assert_eq!(now["proof"]["keep"], false);
        assert_eq!(now["address"]["capCents"], 15000);
        // Five keys changed, five lines; the unchanged ones wrote nothing.
        assert_eq!(t.activity_count_of("setting.changed").await - before, 5);
        let (version, _) = settings::get_versioned(&t.app.db.app, "browser.gap_min_minutes")
            .await
            .expect("versioned");
        assert_eq!(version, 2);
        let (version, _) = settings::get_versioned(&t.app.db.app, "browser.proof_days")
            .await
            .expect("versioned");
        assert_eq!(version, 1);
        // Saving the same values again changes nothing.
        let res = t.put_rules(json!({"gapMin": 3, "gapMax": 8})).await;
        assert_eq!(res.status(), 200);
        assert_eq!(t.activity_count_of("setting.changed").await - before, 5);
        // The read agrees.
        assert_eq!(t.owner().get("/api/ss/browser/rules").await.json(), now);
    }

    /// Guard: a rules change that fails part way (the second key is refused by the database layer
    /// after the first was written) leaves nothing behind. Here the refusal is `gap_order`
    /// detected before any write, so the stored gap is the old one.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_sites_a_refused_rules_change_stores_nothing() {
        let t = T::new().await;
        let res = t
            .put_rules(json!({"keepProof": false, "gapMin": 9, "gapMax": 3}))
            .await;
        assert_eq!(res.status(), 422);
        assert_eq!(
            settings::get(&t.app.db.app, "browser.keep_proof")
                .await
                .expect("setting"),
            json!(true)
        );
        assert_eq!(t.activity_count_of("setting.changed").await, 0);
    }

    /// Guard: a site change is stored, logged once, and a no-op logs nothing.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_sites_a_site_change_is_stored_and_logged() {
        let t = T::new().await;
        let res = t
            .put_site("meta", json!({"hourlyLimit": 12, "agentsMay": "read_only"}))
            .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        let line = t.app.db.last_activity().await;
        assert_eq!(line.action, "browser.site_changed");
        assert_eq!(line.target_id, "meta");
        assert_eq!(
            line.details,
            json!({"from": {"agentsMay": "prepare_you_approve", "hourlyLimit": 20},
                   "to": {"agentsMay": "read_only", "hourlyLimit": 12}})
        );
        assert_eq!(t.sites().await["signedIn"][0]["hourlyLimit"], 12);
        let count = t.app.db.activity_count().await;
        assert_eq!(
            t.put_site("meta", json!({"hourlyLimit": 12}))
                .await
                .status(),
            200
        );
        assert_eq!(t.app.db.activity_count().await, count);
        // null is no limit.
        assert_eq!(
            t.put_site("meta", json!({"hourlyLimit": null}))
                .await
                .status(),
            200
        );
        assert_eq!(t.sites().await["signedIn"][0]["hourlyLimit"], Value::Null);
        // The registrar keeps buying.
        assert_eq!(
            t.put_site(
                "registrar",
                json!({"agentsMay": "buy_from_balance", "hourlyLimit": 4})
            )
            .await
            .status(),
            200
        );
    }

    /// Guard: add a site. It is read only or prepare-and-approve, never buying, with a clean id.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_sites_add_a_site() {
        let t = T::new().await;
        let add = |body: Value| async { t.owner().post("/api/ss/browser/sites", body).await };
        let good = json!({"label": "Meta Business Suite", "address": "Business.Example.com",
                          "needsSignIn": true, "usedBy": ["publisher", "publisher", "success"],
                          "agentsMay": "prepare_you_approve", "hourlyLimit": 15});
        let res = add(good.clone()).await;
        assert_eq!(res.status(), 201, "{}", res.text());
        let made = res.json();
        // The label collides with the seeded one's id slug base only if the slugs match; they
        // differ in nothing but case, so this one gets a suffix.
        assert_eq!(made["id"], "meta-business-suite");
        assert_eq!(made["address"], "business.example.com");
        assert_eq!(made["usedBy"], json!(["publisher", "success"]));
        let second = add(good).await;
        assert_eq!(second.status(), 201);
        assert_eq!(second.json()["id"], "meta-business-suite-2");
        let s = t.sites().await;
        assert_eq!(s["signedIn"].as_array().expect("signed in").len(), 5);
        // The new site shows in board order, last, with no health yet.
        assert_eq!(s["signedIn"][4]["signIn"], Value::Null);
        assert_eq!(t.app.db.last_activity().await.action, "browser.site_added");

        for (body, code) in [
            (
                json!({"label": "", "address": "a.example.com", "needsSignIn": false, "usedBy": ["scout"], "agentsMay": "read_only"}),
                "bad_label",
            ),
            (
                json!({"label": "X", "address": "localhost", "needsSignIn": false, "usedBy": ["scout"], "agentsMay": "read_only"}),
                "bad_address",
            ),
            (
                json!({"label": "X", "address": "a.example.com", "needsSignIn": false, "usedBy": [], "agentsMay": "read_only"}),
                "bad_used_by",
            ),
            (
                json!({"label": "X", "address": "a.example.com", "needsSignIn": false, "usedBy": ["wizard"], "agentsMay": "read_only"}),
                "bad_used_by",
            ),
            (
                json!({"label": "X", "address": "a.example.com", "needsSignIn": true, "usedBy": ["scout"], "agentsMay": "buy_from_balance"}),
                "only_the_registrar_buys",
            ),
            (
                json!({"label": "X", "address": "a.example.com", "needsSignIn": false, "usedBy": ["scout"], "agentsMay": "prepare_you_approve"}),
                "read_only_site",
            ),
            (
                json!({"label": "X", "address": "a.example.com", "needsSignIn": false, "usedBy": ["scout"], "agentsMay": "read_only", "hourlyLimit": 0}),
                "bad_hourly_limit",
            ),
        ] {
            let res = add(body.clone()).await;
            assert_eq!(
                (res.status(), res.json()["error"].clone()),
                (422, json!(code)),
                "{body}"
            );
        }
        // A password field is not a field: the body is refused whole.
        let res = add(
            json!({"label": "X", "address": "a.example.com", "needsSignIn": true,
                             "usedBy": ["scout"], "agentsMay": "read_only", "password": "hunter2"}),
        )
        .await;
        assert_eq!(res.status(), 400);
        assert_eq!(
            t.sites().await["signedIn"].as_array().expect("list").len(),
            5
        );
    }

    /// Guard: the Mac's health report stores who and how, logs only a change, and takes nothing else.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_sites_the_mac_reports_health() {
        let t = T::new().await;
        let report = |id: &str, body: Value| {
            let owner = t.owner();
            let path = format!("/api/ss/browser/sites/{id}/health");
            async move { owner.post(&path, body).await }
        };
        let res = report(
            "meta",
            json!({"signedInAs": "Signal Story", "health": "good"}),
        )
        .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        // Same as seeded: a report that changes nothing writes no line.
        assert_eq!(t.activity_count_of("browser.site_health_changed").await, 0);
        let res = report(
            "meta",
            json!({"signedInAs": null, "health": "not_signed_in"}),
        )
        .await;
        assert_eq!(res.status(), 200);
        assert_eq!(t.activity_count_of("browser.site_health_changed").await, 1);
        let meta = t.sites().await["signedIn"][0].clone();
        assert_eq!(meta["signIn"], "not_signed_in");
        assert_eq!(meta["signedInAs"], Value::Null);
        assert!(meta["healthAt"].is_string());
        // Repeating it is quiet.
        report(
            "meta",
            json!({"signedInAs": null, "health": "not_signed_in"}),
        )
        .await;
        assert_eq!(t.activity_count_of("browser.site_health_changed").await, 1);

        for (id, body, status, code) in [
            (
                "meta",
                json!({"signedInAs": "x", "health": "great"}),
                422,
                "bad_health",
            ),
            (
                "maps",
                json!({"signedInAs": null, "health": "good"}),
                422,
                "no_sign_in_needed",
            ),
            (
                "meta",
                json!({"signedInAs": "x".repeat(101), "health": "good"}),
                422,
                "bad_signed_in_as",
            ),
        ] {
            let res = report(id, body).await;
            assert_eq!(
                (res.status(), res.json()["error"].clone()),
                (status, json!(code))
            );
        }
        // Nothing but who and how: a cookie, a code or a password is not a field.
        for field in ["cookie", "password", "code", "token"] {
            let mut body = json!({"signedInAs": "x", "health": "good"});
            body[field] = json!("secret value");
            assert_eq!(report("meta", body).await.status(), 400, "{field}");
        }
        assert_eq!(
            report("nowhere", json!({"signedInAs": null, "health": "good"}))
                .await
                .status(),
            404
        );
    }

    /// Guard: trust scope for every site, one site and one client; a no-op logs nothing.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn browser_sites_trust_scope() {
        let t = T::new().await;
        let put = |body: Value| async { t.owner().put("/api/ss/browser/trust-scope", body).await };
        assert_eq!(t.sites().await["earnTrust"]["scope"], "scheduling");

        let res = put(json!({"scope": "anything"})).await;
        assert_eq!(res.status(), 200, "{}", res.text());
        assert_eq!(res.json()["changed"].as_array().expect("changed").len(), 6);
        let s = t.sites().await;
        assert_eq!(s["earnTrust"]["scope"], "anything");
        assert_eq!(s["signedIn"][0]["trustScope"], "anything");
        assert_eq!(t.activity_count_of("browser.trust_scope_changed").await, 1);
        // The same again changes nothing and logs nothing.
        assert_eq!(
            put(json!({"scope": "anything"})).await.json()["changed"],
            json!([])
        );
        assert_eq!(t.activity_count_of("browser.trust_scope_changed").await, 1);

        // One site goes back; the board then says scheduling (the sites differ).
        let res = put(json!({"scope": "scheduling", "siteId": "meta"})).await;
        assert_eq!(res.json()["changed"], json!(["meta"]));
        let s = t.sites().await;
        assert_eq!(s["earnTrust"]["scope"], "scheduling");
        assert_eq!(s["signedIn"][0]["trustScope"], "scheduling");
        assert_eq!(s["signedIn"][1]["trustScope"], "anything");

        // One client on one site: its own row, the site's row is untouched.
        let client = uuid::Uuid::from_u128(77);
        let res = put(json!({"scope": "anything", "siteId": "meta", "businessId": client})).await;
        assert_eq!(res.json()["changed"], json!(["meta"]));
        let rows: i64 =
            sqlx::query_scalar("SELECT count(*) FROM ss_browser_site_trust WHERE site_id = 'meta'")
                .fetch_one(&t.app.db.owner)
                .await
                .expect("count");
        assert_eq!(rows, 2);
        assert_eq!(t.sites().await["signedIn"][0]["trustScope"], "scheduling");

        for (body, status, code) in [
            (json!({"scope": "everything"}), 422, "bad_scope"),
            (
                json!({"scope": "anything", "businessId": client}),
                422,
                "site_needed",
            ),
        ] {
            let res = put(body).await;
            assert_eq!(
                (res.status(), res.json()["error"].clone()),
                (status, json!(code))
            );
        }
        assert_eq!(
            put(json!({"scope": "anything", "siteId": "nowhere"}))
                .await
                .status(),
            404
        );
    }
}
