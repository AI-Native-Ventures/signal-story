//! Leads: the list, one lead and adding one, against a real database through the real routes.

use std::collections::HashSet;
use std::sync::atomic::{AtomicI64, Ordering};

use buzz_core::ss::roles::Role;
use serde_json::{json, Value};
use uuid::Uuid;

use super::test_support::{TestApp, TestClient, TestDb, TestResponse};

/// Numbers for seeded rows: every seeding call takes a fresh block, so two never collide.
/// The 271 prefix keeps every seeded number canonical for `ss_stop_list` (migration 1130:
/// the digit after 27 is not zero), so a seeded lead's number can be copied there.
static NEXT_NUMBER: AtomicI64 = AtomicI64::new(1);

/// Insert `n` businesses straight into the table (as owner) in one statement.
async fn seed(db: &TestDb, stage: &str, n: i64, entrepreneur: bool, accepted: bool) {
    let base = NEXT_NUMBER.fetch_add(n, Ordering::SeqCst);
    sqlx::query(
        "INSERT INTO ss_businesses \
             (name, wa_id, dedupe_key, source, stage, accepted_at, entrepreneur_id, location, \
              last_activity_at) \
         SELECT 'Seed ' || ($1 + g), '271' || lpad(($1 + g)::text, 8, '0'), \
                'seed-t19-' || ($1 + g), 'scout', $2, \
                CASE WHEN $4 THEN now() END, \
                CASE WHEN $3 THEN gen_random_uuid() END, 'Soweto', \
                now() - ($1 + g) * interval '1 second' \
         FROM generate_series(1, $5::bigint) g",
    )
    .bind(base)
    .bind(stage)
    .bind(entrepreneur)
    .bind(accepted)
    .bind(n)
    .execute(&db.owner)
    .await
    .expect("seed businesses");
}

#[derive(Debug, PartialEq, Eq)]
struct Counts {
    all: i64,
    not_contacted: i64,
    offer_sent: i64,
    said_build_it: i64,
    preview_sent: i64,
    with_entrepreneur: i64,
    paying: i64,
    lost: i64,
}

struct Page {
    rows: Vec<Value>,
    /// All zero when the answer carried no counts (a page after the first).
    counts: Counts,
    /// Whether the answer carried counts at all: the first page does, a page asked for with a
    /// cursor does not.
    counted: bool,
    next: Option<String>,
}

impl Page {
    fn parse(body: &Value) -> Page {
        let c = &body["counts"];
        let counted = !c.is_null();
        let n = |k: &str| {
            if !counted {
                return 0;
            }
            c[k].as_i64()
                .unwrap_or_else(|| panic!("count {k} in {body}"))
        };
        Page {
            counted,
            rows: body["rows"].as_array().expect("rows").clone(),
            counts: Counts {
                all: n("all"),
                not_contacted: n("notContacted"),
                offer_sent: n("offerSent"),
                said_build_it: n("saidBuildIt"),
                preview_sent: n("previewSent"),
                with_entrepreneur: n("withEntrepreneur"),
                paying: n("paying"),
                lost: n("lost"),
            },
            next: body["next"].as_str().map(str::to_owned),
        }
    }

    fn ids(&self) -> Vec<String> {
        self.rows
            .iter()
            .map(|r| r["id"].as_str().expect("row id").to_owned())
            .collect()
    }
}

struct T {
    app: TestApp,
    client: TestClient,
}

impl T {
    async fn new() -> Self {
        let app = TestApp::new().await;
        let client = app.as_admin(&app.owner_admin.clone());
        Self { app, client }
    }

    async fn get(&self, query: &str) -> TestResponse {
        self.client.get(&format!("/api/ss/leads{query}")).await
    }

    async fn page(&self, query: &str) -> Page {
        let r = self.get(query).await;
        assert_eq!(r.status(), 200, "{}", r.text());
        Page::parse(&r.json())
    }

    async fn leads(&self) -> Page {
        self.page("").await
    }

    async fn add_lead_raw(&self, name: &str, number: &str) -> TestResponse {
        self.client
            .post(
                "/api/ss/leads",
                json!({
                    "name": name, "contactName": "Vusi", "waNumber": number,
                    "industry": "upholstery", "location": "Soweto",
                }),
            )
            .await
    }

    async fn add_lead(&self, name: &str, number: &str) -> Value {
        let r = self.add_lead_raw(name, number).await;
        assert_eq!(r.status(), 201, "{}", r.text());
        r.json()
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn tabs_partition_all() {
    let t = T::new().await;
    // The Leads board's numbers: 32 / 890 / 31 / 53 / 14 / 42 / 58, 1,120 in all.
    seed(&t.app.db, "not_contacted", 32, false, true).await;
    seed(&t.app.db, "offer_sent", 890, false, true).await;
    seed(&t.app.db, "said_build_it", 31, false, true).await;
    // Preview sent holds the leads that opened the preview and have not paid.
    seed(&t.app.db, "preview_sent", 40, false, true).await;
    seed(&t.app.db, "opened_not_paying", 13, false, true).await;
    // With an entrepreneur: spread over the stages that are not Paying or Lost.
    seed(&t.app.db, "offer_sent", 5, true, true).await;
    seed(&t.app.db, "preview_sent", 5, true, true).await;
    seed(&t.app.db, "opened_not_paying", 4, true, true).await;
    // Paying and Lost count there whether or not an entrepreneur has them.
    seed(&t.app.db, "paying", 40, false, true).await;
    seed(&t.app.db, "paying", 2, true, true).await;
    seed(&t.app.db, "lost", 50, false, true).await;
    seed(&t.app.db, "lost", 8, true, true).await;

    let c = t.leads().await.counts;
    assert_eq!(
        c,
        Counts {
            all: 1120,
            not_contacted: 32,
            offer_sent: 890,
            said_build_it: 31,
            preview_sent: 53,
            with_entrepreneur: 14,
            paying: 42,
            lost: 58,
        }
    );
    assert_eq!(
        c.all,
        c.not_contacted
            + c.offer_sent
            + c.said_build_it
            + c.preview_sent
            + c.with_entrepreneur
            + c.paying
            + c.lost
    );
    // Each tab lists exactly as many leads as it counts.
    for (tab, want) in [
        ("notContacted", 32),
        ("offerSent", 890),
        ("saidBuildIt", 31),
        ("previewSent", 53),
        ("withEntrepreneur", 14),
        ("paying", 42),
        ("lost", 58),
        ("all", 1120),
    ] {
        let mut total = 0;
        let mut by_stage: std::collections::BTreeMap<String, i64> = Default::default();
        let mut cursor = String::new();
        loop {
            let page = t
                .page(&format!("?stage={tab}&limit=200&cursor={cursor}"))
                .await;
            // Only the first page counts; the pages after it carry no counts.
            assert_eq!(page.counted, cursor.is_empty(), "{tab}");
            total += page.rows.len();
            for row in &page.rows {
                let stage = row["stage"].as_str().unwrap().to_owned();
                if tab != "all" {
                    assert_eq!(stage, tab, "{row}");
                }
                *by_stage.entry(stage).or_default() += 1;
            }
            match page.next {
                Some(next) => cursor = next,
                None => break,
            }
        }
        assert_eq!(total, want, "{tab} lists as many as it counts");
        if tab == "all" {
            // The all tab holds each lead once, under the tab it counts in.
            let want_by_stage: std::collections::BTreeMap<String, i64> = [
                ("notContacted", 32),
                ("offerSent", 890),
                ("saidBuildIt", 31),
                ("previewSent", 53),
                ("withEntrepreneur", 14),
                ("paying", 42),
                ("lost", 58),
            ]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), v))
            .collect();
            assert_eq!(by_stage, want_by_stage);
        }
    }
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn duplicate_numbers_collide_in_any_format() {
    let t = T::new().await;
    let first = t.add_lead("Sunrise Upholstery", "079 555 0176").await;
    for n in ["+27 79 555 0176", "0795550176", "27795550176"] {
        let r = t.add_lead_raw("Other Name", n).await;
        assert_eq!(
            (r.status(), r.json()["error"].as_str()),
            (409, Some("lead_exists")),
            "{n}: {}",
            r.text()
        );
        assert_eq!(r.json()["existingId"], first["id"], "{n}");
    }
    // The same name and place with another number is the same business too.
    let r = t
        .add_lead_raw(" sunrise  UPHOLSTERY ", "082 555 0144")
        .await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (409, Some("lead_exists"))
    );
    assert_eq!(r.json()["existingId"], first["id"]);
    // And only one lead exists.
    assert_eq!(t.leads().await.counts.all, 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn with_entrepreneur_tab() {
    let t = T::new().await;
    seed(&t.app.db, "offer_sent", 1, true, true).await;
    seed(&t.app.db, "offer_sent", 2, false, true).await;
    let c = t.leads().await.counts;
    assert_eq!((c.with_entrepreneur, c.offer_sent, c.all), (1, 2, 3));
    let under_offer = t.page("?stage=offerSent").await;
    let with = t.page("?stage=withEntrepreneur").await;
    assert_eq!(under_offer.rows.len(), 2);
    assert_eq!(with.rows.len(), 1);
    assert_eq!(with.rows[0]["stage"], "withEntrepreneur");
    assert_eq!(with.rows[0]["pipelineStage"], "offer_sent");
    let overlap: HashSet<_> = under_offer
        .ids()
        .into_iter()
        .filter(|id| with.ids().contains(id))
        .collect();
    assert!(overlap.is_empty());
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn see_money_admin_cannot_add() {
    let t = T::new().await;
    let see_money = t.app.admin(Role::SeeMoney).await;
    let client = t.app.as_admin(&see_money);
    let r = client
        .post(
            "/api/ss/leads",
            json!({"name": "N", "contactName": "V", "waNumber": "0795550176",
                   "industry": "i", "location": "l"}),
        )
        .await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (403, Some("not_allowed"))
    );
    // See money has no SeeHomePipelineNeeds either: it cannot read.
    let lead = t.add_lead("Sunrise", "079 555 0176").await;
    for uri in [
        "/api/ss/leads".to_owned(),
        format!("/api/ss/leads/{}", lead["id"].as_str().unwrap()),
    ] {
        let r = client.get(&uri).await;
        assert_eq!(
            (r.status(), r.json()["error"].as_str()),
            (403, Some("not_allowed")),
            "{uri}"
        );
    }
    // Nothing was added by the refused call.
    assert_eq!(t.leads().await.counts.all, 1);
    // Run the day reads and adds; nobody signed in gets 401.
    let run = t.app.admin(Role::RunTheDay).await;
    let run_client = t.app.as_admin(&run);
    assert_eq!(run_client.get("/api/ss/leads").await.status(), 200);
    let r = run_client
        .post(
            "/api/ss/leads",
            json!({"name": "Second", "contactName": "V", "waNumber": "082 555 0144",
                   "industry": "i", "location": "l"}),
        )
        .await;
    assert_eq!(r.status(), 201, "{}", r.text());
    assert_eq!(t.app.anonymous().get("/api/ss/leads").await.status(), 401);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn keyset_never_repeats() {
    let t = T::new().await;
    // Five leads with exactly the same last_activity_at.
    sqlx::query(
        "INSERT INTO ss_businesses (name, wa_id, dedupe_key, source, accepted_at, last_activity_at) \
         SELECT 'Same ' || g, '27800000' || lpad(g::text, 3, '0'), 'same-' || g, 'manual', now(), \
                '2026-12-01T10:00:00Z' \
         FROM generate_series(1, 5) g",
    )
    .execute(&t.app.db.owner)
    .await
    .expect("seed five equal leads");
    let mut seen = Vec::new();
    let mut cursor = String::new();
    let mut pages = 0;
    loop {
        let page = t.page(&format!("?limit=2&cursor={cursor}")).await;
        pages += 1;
        assert!(page.rows.len() <= 2);
        seen.extend(page.ids());
        match page.next {
            Some(next) => cursor = next,
            None => break,
        }
        assert!(pages < 10, "the pages never end");
    }
    assert_eq!(pages, 3);
    assert_eq!(seen.len(), 5, "{seen:?}");
    assert_eq!(
        seen.iter().collect::<HashSet<_>>().len(),
        5,
        "a row repeated: {seen:?}"
    );
    // Newest first, ties broken by id descending, so the order is the same on every call.
    let mut sorted = seen.clone();
    sorted.sort_by(|a, b| b.cmp(a));
    assert_eq!(seen, sorted);
    // A cursor that is not one is refused.
    let r = t.get("?cursor=nope").await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (400, Some("bad_cursor"))
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn prospects_hidden() {
    let t = T::new().await;
    seed(&t.app.db, "not_contacted", 3, false, true).await;
    seed(&t.app.db, "not_contacted", 4, false, false).await;
    seed(&t.app.db, "offer_sent", 2, true, false).await;
    let page = t.leads().await;
    assert_eq!(page.rows.len(), 3);
    assert_eq!(page.counts.all, 3);
    assert_eq!(page.counts.not_contacted, 3);
    assert_eq!(page.counts.with_entrepreneur, 0);
    for (tab, want) in [("notContacted", 3), ("withEntrepreneur", 0), ("all", 3)] {
        let page = t.page(&format!("?stage={tab}")).await;
        assert_eq!(page.rows.len(), want, "{tab}");
    }
    // By id a prospect is not found either.
    let prospect: Uuid =
        sqlx::query_scalar("SELECT id FROM ss_businesses WHERE accepted_at IS NULL LIMIT 1")
            .fetch_one(&t.app.db.owner)
            .await
            .expect("a prospect");
    let r = t.client.get(&format!("/api/ss/leads/{prospect}")).await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (404, Some("not_found"))
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn adding_a_lead_writes_its_history_and_activity() {
    let t = T::new().await;
    let lead = t.add_lead("Sunrise Upholstery", "+27 79 555 0176").await;
    assert_eq!(lead["name"], "Sunrise Upholstery");
    assert_eq!(lead["phone"], "079 555 0176");
    assert_eq!(lead["stage"], "notContacted");
    assert_eq!(lead["source"], "manual");
    let id: Uuid = lead["id"].as_str().unwrap().parse().unwrap();
    let (wa_id, accepted_by): (String, Option<Uuid>) =
        sqlx::query_as("SELECT wa_id, accepted_by FROM ss_businesses WHERE id = $1")
            .bind(id)
            .fetch_one(&t.app.db.owner)
            .await
            .expect("the row");
    assert_eq!(wa_id, "27795550176");
    assert_eq!(accepted_by, Some(t.app.owner_admin.id));
    // One stage history line: it entered Not contacted, by hand.
    let events: Vec<(Option<String>, String, String, String)> = sqlx::query_as(
        "SELECT from_stage, to_stage, actor_kind, evidence_kind FROM ss_stage_events WHERE business_id = $1",
    )
    .bind(id)
    .fetch_all(&t.app.db.owner)
    .await
    .expect("events");
    assert_eq!(
        events,
        vec![(
            None,
            "not_contacted".into(),
            "admin".into(),
            "manual".into()
        )]
    );
    // One activity line, by the admin, and no phone number in it.
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, "lead.added");
    assert_eq!(
        line.actor_id.as_deref(),
        Some(t.app.owner_admin.id.to_string().as_str())
    );
    assert_eq!(line.target_id, id.to_string());
    assert!(!line.details.to_string().contains("795550176"));
    // The detail route shows it, with its history.
    let r = t.client.get(&format!("/api/ss/leads/{id}")).await;
    assert_eq!(r.status(), 200);
    assert_eq!(r.json()["stageHistory"][0]["to"], "not_contacted");
    assert_eq!(r.json()["whatsapp"], Value::Null);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn adding_a_lead_that_is_still_a_prospect_accepts_it() {
    let t = T::new().await;
    sqlx::query(
        "INSERT INTO ss_businesses (name, contact_name, dedupe_key, area_key, source, location) \
         VALUES ('Bravo Upholstery', 'Existing Contact', 'bravo upholstery|soweto', 'soweto', 'scout', 'Soweto')",
    )
    .execute(&t.app.db.owner)
    .await
    .expect("a prospect");
    assert_eq!(t.leads().await.counts.all, 0);
    let lead = t.add_lead("bravo  upholstery", "071 555 0133").await;
    assert_eq!(lead["name"], "Bravo Upholstery");
    // Nothing the scout knew was overwritten; what it did not know was filled in.
    assert_eq!(lead["contactName"], "Existing Contact");
    assert_eq!(lead["phone"], "071 555 0133");
    assert_eq!(t.leads().await.counts.all, 1);
    // Asking again is now a duplicate.
    let r = t.add_lead_raw("Bravo Upholstery", "071 555 0133").await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (409, Some("lead_exists"))
    );
    assert_eq!(t.app.db.last_activity().await.details["promoted"], true);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_promoted_prospect_is_at_the_top_of_the_list() {
    let t = T::new().await;
    // A lead with activity a minute ago, and a prospect found a month ago.
    sqlx::query(
        "INSERT INTO ss_businesses (name, dedupe_key, area_key, source, location, accepted_at, last_activity_at) \
         VALUES ('Recent lead', 'recent lead|soweto', 'soweto', 'scout', 'Soweto', now(), now() - interval '1 minute')",
    )
    .execute(&t.app.db.owner)
    .await
    .expect("a recent lead");
    sqlx::query(
        "INSERT INTO ss_businesses (name, dedupe_key, area_key, source, location, last_activity_at) \
         VALUES ('Old prospect', 'old prospect|soweto', 'soweto', 'scout', 'Soweto', now() - interval '30 days')",
    )
    .execute(&t.app.db.owner)
    .await
    .expect("an old prospect");
    let lead = t.add_lead("Old prospect", "071 555 0188").await;
    let page = t.leads().await;
    assert_eq!(
        page.rows[0]["id"], lead["id"],
        "the lead just taken on is first"
    );
    assert_eq!(page.rows.len(), 2);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn business_flags_follow_the_messages_and_a_rebuild_agrees() {
    let t = T::new().await;
    let db = &t.app.db;
    seed(db, "offer_sent", 4, false, true).await;
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM ss_businesses ORDER BY wa_id")
        .fetch_all(&db.owner)
        .await
        .expect("ids");
    // 0: out only, 1: in only, 2: both, 3: a thread with no message (and no flag).
    let mut threads = Vec::new();
    for id in &ids {
        let thread: Uuid =
            sqlx::query_scalar("INSERT INTO ss_threads (business_id) VALUES ($1) RETURNING id")
                .bind(id)
                .fetch_one(&db.owner)
                .await
                .expect("thread");
        threads.push(thread);
    }
    for (i, directions) in [
        (0, vec!["out"]),
        (1, vec!["in"]),
        (2, vec!["out", "in", "out"]),
    ] {
        for d in directions {
            sqlx::query(
                "INSERT INTO ss_messages (thread_id, business_id, direction, channel, sender_kind, body) \
                 VALUES ($1, $2, $3, 'whatsapp', 'agent', 'hi')",
            )
            .bind(threads[i])
            .bind(ids[i])
            .bind(d)
            .execute(&db.owner)
            .await
            .expect("message");
        }
    }
    let flags = || async {
        sqlx::query_as::<_, (Uuid, bool, bool)>(
            "SELECT id, wa_has_inbound, wa_has_outbound FROM ss_businesses \
             WHERE id = ANY($1) ORDER BY id",
        )
        .bind(&ids)
        .fetch_all(&db.owner)
        .await
        .expect("flags")
    };
    let mut want: Vec<(Uuid, bool, bool)> = ids
        .iter()
        .copied()
        .zip([(false, true), (true, false), (true, true), (false, false)])
        .map(|(id, (i, o))| (id, i, o))
        .collect();
    want.sort_by_key(|(id, _, _)| *id);
    assert_eq!(flags().await, want);
    // A rebuild from the messages changes nothing ...
    let changed: i64 = sqlx::query_scalar("SELECT ss_businesses_rebuild_wa_flags()")
        .fetch_one(&db.owner)
        .await
        .expect("rebuild");
    assert_eq!(changed, 0);
    // ... and repairs flags that were cleared by hand.
    sqlx::query("UPDATE ss_businesses SET wa_has_inbound = false, wa_has_outbound = false")
        .execute(&db.owner)
        .await
        .expect("clear");
    let changed: i64 = sqlx::query_scalar("SELECT ss_businesses_rebuild_wa_flags()")
        .fetch_one(&db.owner)
        .await
        .expect("rebuild");
    assert_eq!(changed, 3);
    assert_eq!(flags().await, want);
    // The filter reads the flags: replied is the two with an inbound message; sent is the one
    // that was written to and never answered (replied wins over sent).
    assert_eq!(t.page("?whatsapp=replied").await.rows.len(), 2);
    assert_eq!(t.page("?whatsapp=sent").await.rows.len(), 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_prospect_with_a_number_someone_else_holds_is_a_duplicate() {
    let t = T::new().await;
    let first = t.add_lead("Holder", "079 555 0176").await;
    sqlx::query(
        "INSERT INTO ss_businesses (name, dedupe_key, area_key, source, location) \
         VALUES ('Scout Found', 'scout found|soweto', 'soweto', 'scout', 'Soweto')",
    )
    .execute(&t.app.db.owner)
    .await
    .expect("a prospect");
    let r = t.add_lead_raw("Scout Found", "0795550176").await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (409, Some("lead_exists"))
    );
    assert_eq!(r.json()["existingId"], first["id"]);
    let accepted: i64 =
        sqlx::query_scalar("SELECT count(*) FROM ss_businesses WHERE accepted_at IS NOT NULL")
            .fetch_one(&t.app.db.owner)
            .await
            .expect("count");
    assert_eq!(accepted, 1, "the prospect was not accepted");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_admins_adding_the_same_number_at_once_make_one_lead() {
    let t = T::new().await;
    let other = t.app.admin(Role::RunTheDay).await;
    let other_client = t.app.as_admin(&other);
    let body = |name: &str| {
        json!({"name": name, "contactName": "V", "waNumber": "079 555 0176",
               "industry": "i", "location": "Soweto"})
    };
    let (a, b) = tokio::join!(
        t.client.post("/api/ss/leads", body("First Name")),
        other_client.post("/api/ss/leads", body("Second Name")),
    );
    let mut statuses = [a.status(), b.status()];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 409], "{} / {}", a.text(), b.text());
    assert_eq!(t.leads().await.counts.all, 1);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_bad_body_is_refused_and_nothing_is_added() {
    let t = T::new().await;
    for (body, status, code) in [
        (
            json!({"name": "", "contactName": "V", "waNumber": "0795550176", "industry": "i", "location": "l"}),
            422,
            "name_required",
        ),
        (
            json!({"name": "N", "contactName": "V", "waNumber": "12", "industry": "i", "location": "l"}),
            422,
            "invalid_number",
        ),
        (
            json!({"name": "N", "contactName": "V", "waNumber": "0795550176", "industry": "i", "location": "l", "stage": "paying"}),
            400,
            "bad_body",
        ),
        (json!({"name": "N"}), 400, "bad_body"),
    ] {
        let r = t.client.post("/api/ss/leads", body.clone()).await;
        assert_eq!(
            (r.status(), r.json()["error"].as_str()),
            (status, Some(code)),
            "{body}"
        );
    }
    assert_eq!(t.leads().await.counts.all, 0);
    assert_eq!(t.app.db.activity_count().await, 0);
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn filters_narrow_rows_and_counts_together() {
    let t = T::new().await;
    let campaign: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_campaigns (name, location, target, budget_cents, created_by) \
         VALUES ('Upholstery', 'Soweto', 10, 0, $1) RETURNING id",
    )
    .bind(t.app.owner_admin.id)
    .fetch_one(&t.app.db.owner)
    .await
    .expect("a campaign");
    seed(&t.app.db, "offer_sent", 3, false, true).await;
    seed(&t.app.db, "lost", 2, false, true).await;
    sqlx::query("UPDATE ss_businesses SET campaign_id = $1 WHERE stage = 'lost'")
        .bind(campaign)
        .execute(&t.app.db.owner)
        .await
        .expect("tag the lost ones");
    sqlx::query("UPDATE ss_businesses SET location = 'Tembisa' WHERE stage = 'offer_sent'")
        .execute(&t.app.db.owner)
        .await
        .expect("move the offers");
    let by_campaign = t.page(&format!("?campaign={campaign}")).await;
    assert_eq!(
        (
            by_campaign.rows.len(),
            by_campaign.counts.all,
            by_campaign.counts.lost
        ),
        (2, 2, 2)
    );
    let by_place = t.page("?location=tembisa").await;
    assert_eq!(
        (
            by_place.rows.len(),
            by_place.counts.all,
            by_place.counts.offer_sent
        ),
        (3, 3, 3)
    );
    let both = t
        .page(&format!("?campaign={campaign}&location=Tembisa"))
        .await;
    assert_eq!(both.rows.len(), 0);
    let r = t.get("?campaign=nope").await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (400, Some("bad_campaign"))
    );
    let r = t.get("?stage=nope").await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (400, Some("bad_stage"))
    );
    let r = t.get("?whatsapp=nope").await;
    assert_eq!(
        (r.status(), r.json()["error"].as_str()),
        (400, Some("bad_whatsapp"))
    );
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn whatsapp_words_and_their_filter() {
    let t = T::new().await;
    let db = &t.app.db;
    seed(db, "offer_sent", 6, false, true).await;
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM ss_businesses ORDER BY wa_id")
        .fetch_all(&db.owner)
        .await
        .expect("ids");
    // 0: opted out (and also replied: opted out wins), 1: replied, 2: in a batch, 3: sent,
    // 4: sent and in a batch (in a batch wins), 5: nothing.
    sqlx::query(
        "INSERT INTO ss_stop_list (wa_id, business_id, reason_kind, source, added_by_kind) \
         SELECT wa_id, id, 'stop_word', 'inbound', 'system' FROM ss_businesses WHERE id = $1",
    )
    .bind(ids[0])
    .execute(&db.owner)
    .await
    .expect("stop list");
    for (i, id) in ids.iter().enumerate().take(5) {
        let thread: Uuid =
            sqlx::query_scalar("INSERT INTO ss_threads (business_id) VALUES ($1) RETURNING id")
                .bind(id)
                .fetch_one(&db.owner)
                .await
                .expect("thread");
        let directions: &[&str] = match i {
            0 | 1 => &["out", "in"],
            _ => &["out"],
        };
        for d in directions {
            sqlx::query(
                "INSERT INTO ss_messages (thread_id, business_id, direction, channel, sender_kind, body) \
                 VALUES ($1, $2, $3, 'whatsapp', 'agent', 'hello')",
            )
            .bind(thread)
            .bind(id)
            .bind(d)
            .execute(&db.owner)
            .await
            .expect("message");
        }
    }
    let list: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_daily_lists (send_date, whatsapp_connection_id, template_name, status) \
         VALUES (current_date, gen_random_uuid(), 'first_offer', 'needs_ok') RETURNING id",
    )
    .fetch_one(&db.owner)
    .await
    .expect("list");
    for (position, id) in [(1, ids[2]), (2, ids[4])] {
        sqlx::query(
            "INSERT INTO ss_daily_list_items (list_id, business_id, position, display_name, state) \
             VALUES ($1, $2, $3, 'X', 'kept')",
        )
        .bind(list)
        .bind(id)
        .bind(position)
        .execute(&db.owner)
        .await
        .expect("item");
    }
    let word_of = |page: &Page, id: Uuid| -> Option<String> {
        page.rows
            .iter()
            .find(|r| r["id"] == id.to_string())
            .unwrap_or_else(|| panic!("{id} is on the page"))["whatsapp"]
            .as_str()
            .map(str::to_owned)
    };
    let all = t.leads().await;
    let shown: Vec<Option<String>> = ids.iter().map(|id| word_of(&all, *id)).collect();
    assert_eq!(
        shown,
        vec![
            Some("optedOut".to_owned()),
            Some("replied".to_owned()),
            Some("inBatch".to_owned()),
            Some("sent".to_owned()),
            Some("inBatch".to_owned()),
            None
        ]
    );
    for (filter, want) in [
        ("optedOut", vec!["optedOut"]),
        ("replied", vec!["replied"]),
        ("inBatch", vec!["inBatch", "inBatch"]),
        ("sent", vec!["sent"]),
    ] {
        let page = t.page(&format!("?whatsapp={filter}")).await;
        let got: Vec<String> = page
            .rows
            .iter()
            .map(|r| r["whatsapp"].as_str().expect("a word").to_owned())
            .collect();
        assert_eq!(got, want, "{filter}");
        // The counts follow the filter.
        assert_eq!(page.counts.all, want.len() as i64, "{filter}");
    }
    // Taking a number off the stop list changes its word.
    sqlx::query("UPDATE ss_stop_list SET removed_at = now() WHERE business_id = $1")
        .bind(ids[0])
        .execute(&db.owner)
        .await
        .expect("remove from the stop list");
    let r = t.client.get(&format!("/api/ss/leads/{}", ids[0])).await;
    assert_eq!(r.json()["whatsapp"], "replied");
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn upsert_prospect_finds_the_business_that_is_there() {
    use buzz_db::ss_businesses::{upsert_prospect, ProspectIn, Source};
    let db = TestDb::new().await;
    let mut conn = db.app.acquire().await.expect("connection");
    let mut one = ProspectIn::new("Corner Bakery", Source::Scout);
    one.location = Some("Tembisa".to_owned());
    one.google_place_id = Some("place-1".to_owned());
    one.wa_id = Some("27825550144".to_owned());
    let made = upsert_prospect(&mut conn, &one).await.expect("insert");
    assert!(made.created && !made.accepted);
    // The same Google place, another name and number.
    let mut by_place = ProspectIn::new("Different Name", Source::Scout);
    by_place.google_place_id = Some("place-1".to_owned());
    let found = upsert_prospect(&mut conn, &by_place)
        .await
        .expect("find by place");
    assert_eq!((found.id, found.created), (made.id, false));
    // The same number.
    let mut by_number = ProspectIn::new("Another", Source::Manual);
    by_number.wa_id = Some("27825550144".to_owned());
    assert_eq!(
        upsert_prospect(&mut conn, &by_number)
            .await
            .expect("by number")
            .id,
        made.id
    );
    // The same name and place, written differently.
    let mut by_name = ProspectIn::new("  corner   BAKERY ", Source::Scout);
    by_name.location = Some("TEMBISA".to_owned());
    assert_eq!(
        upsert_prospect(&mut conn, &by_name)
            .await
            .expect("by name")
            .id,
        made.id
    );
    // A different place is a different business.
    let mut elsewhere = ProspectIn::new("Corner Bakery", Source::Scout);
    elsewhere.location = Some("Soweto".to_owned());
    let other = upsert_prospect(&mut conn, &elsewhere)
        .await
        .expect("elsewhere");
    assert!(other.created && other.id != made.id);
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM ss_businesses")
        .fetch_one(&mut *conn)
        .await
        .expect("count");
    assert_eq!(rows, 2);
}

// ---- speed at ten times launch size -----------------------------------------------------------

/// Execution time in milliseconds from an EXPLAIN ANALYZE plan.
pub(super) fn execution_ms(plan: &str) -> f64 {
    plan.lines()
        .find_map(|line| line.trim().strip_prefix("Execution Time: "))
        .and_then(|rest| rest.trim_end_matches(" ms").parse::<f64>().ok())
        .unwrap_or_else(|| panic!("no execution time in plan:\n{plan}"))
}

/// 500,000 businesses spread the way a working pipeline is, 2,000,000 stage events, 3,000,000
/// messages in 200,000 threads, 100,000 stop list rows, 1,000 campaigns of 500, 50 places and
/// 3 percent of the leads with an entrepreneur.
pub(super) async fn seed_at_ten_times_launch(db: &TestDb) {
    let started = std::time::Instant::now();
    db.seed_leads(500_000).await;
    sqlx::raw_sql(
        "INSERT INTO ss_campaigns (name, location, target, budget_cents, created_by) \
         SELECT 'Spread ' || g, 'Seedville', 500, 0, gen_random_uuid() FROM generate_series(1, 1000) g; \
         CREATE TEMP TABLE spread AS SELECT id, row_number() OVER (ORDER BY id) AS rn FROM ss_campaigns \
             WHERE name LIKE 'Spread %'; \
         UPDATE ss_businesses b SET campaign_id = s.id, location = 'Place ' || (x.h % 50), \
                entrepreneur_id = CASE WHEN x.h % 33 = 0 AND b.stage NOT IN ('paying', 'lost') \
                                       AND b.accepted_at IS NOT NULL THEN gen_random_uuid() END \
         FROM (SELECT id, abs(hashtext(id::text)) AS h FROM ss_businesses) x \
         JOIN spread s ON s.rn = 1 + x.h % 1000 \
         WHERE b.id = x.id; \
         DROP TABLE spread;",
    )
    .execute(&db.owner)
    .await
    .expect("spread campaigns, places and entrepreneurs");
    // The triggers would run 2,000,000 and 3,000,000 times: switch them off for the load and run
    // the rebuild functions afterwards (which also measures them at scale).
    sqlx::raw_sql(
        "ALTER TABLE ss_stage_events DISABLE TRIGGER ss_stage_events_rollup; \
         ALTER TABLE ss_messages DISABLE TRIGGER ss_messages_wa_flags",
    )
    .execute(&db.owner)
    .await
    .expect("triggers off");
    db.seed_stage_events(2_000_000).await;
    db.seed_messages(200_000, 3_000_000).await;
    let t = std::time::Instant::now();
    sqlx::query("SELECT ss_stage_rollup_rebuild()")
        .execute(&db.owner)
        .await
        .expect("rebuild the rollup");
    eprintln!("rollup rebuilt from 2,000,000 events in {:?}", t.elapsed());
    let t = std::time::Instant::now();
    sqlx::query("SELECT ss_businesses_rebuild_wa_flags()")
        .execute(&db.owner)
        .await
        .expect("rebuild the thread flags");
    eprintln!(
        "thread flags rebuilt from 3,000,000 messages in {:?}",
        t.elapsed()
    );
    sqlx::raw_sql(
        "ALTER TABLE ss_stage_events ENABLE TRIGGER ss_stage_events_rollup; \
         ALTER TABLE ss_messages ENABLE TRIGGER ss_messages_wa_flags",
    )
    .execute(&db.owner)
    .await
    .expect("triggers on");
    db.seed_stop_list(100_000).await;
    sqlx::raw_sql("VACUUM (ANALYZE) ss_stage_rollup")
        .execute(&db.owner)
        .await
        .expect("vacuum the rollup");
    sqlx::raw_sql("VACUUM (ANALYZE) ss_businesses")
        .execute(&db.owner)
        .await
        .expect("vacuum");
    eprintln!("seeded in {:?}", started.elapsed());
}

/// Print a plan and return its execution time.
fn report(name: &str, lines: Vec<String>) -> f64 {
    let plan = lines.join("\n");
    let ms = execution_ms(&plan);
    eprintln!("---- {name}: {ms} ms\n{plan}\n");
    ms
}

#[tokio::test]
#[ignore = "requires Postgres"]
async fn leads_explain_at_500k() {
    use buzz_db::ss_businesses::{self, LeadFilter, Tab, Whatsapp};
    let db = TestDb::new().await;
    seed_at_ten_times_launch(&db).await;
    let campaign: Uuid = sqlx::query_scalar(
        "SELECT campaign_id FROM ss_businesses WHERE campaign_id IS NOT NULL LIMIT 1",
    )
    .fetch_one(&db.owner)
    .await
    .expect("a campaign");
    let none = LeadFilter::default();
    let by_campaign = LeadFilter {
        campaign: Some(campaign),
        ..Default::default()
    };
    let by_place = LeadFilter {
        location: Some("place 7".into()),
        ..Default::default()
    };
    let whatsapp = |w| LeadFilter {
        whatsapp: Some(w),
        ..Default::default()
    };
    let mut summary: Vec<(String, f64)> = Vec::new();
    let mut conn = db.app.acquire().await.expect("connection");
    let cases: Vec<(&str, Tab, LeadFilter)> = vec![
        ("list all, unfiltered", Tab::All, none.clone()),
        ("list offerSent", Tab::OfferSent, none.clone()),
        (
            "list previewSent (two stages)",
            Tab::PreviewSent,
            none.clone(),
        ),
        ("list withEntrepreneur", Tab::WithEntrepreneur, none.clone()),
        ("list paying", Tab::Paying, none.clone()),
        ("list all, by campaign", Tab::All, by_campaign.clone()),
        (
            "list offerSent, by campaign",
            Tab::OfferSent,
            by_campaign.clone(),
        ),
        ("list all, by location", Tab::All, by_place.clone()),
        (
            "list notContacted, by location",
            Tab::NotContacted,
            by_place.clone(),
        ),
        (
            "list all, whatsapp replied",
            Tab::All,
            whatsapp(Whatsapp::Replied),
        ),
        (
            "list all, whatsapp inBatch",
            Tab::All,
            whatsapp(Whatsapp::InBatch),
        ),
        (
            "list all, whatsapp optedOut",
            Tab::All,
            whatsapp(Whatsapp::OptedOut),
        ),
        (
            "list all, whatsapp sent",
            Tab::All,
            whatsapp(Whatsapp::Sent),
        ),
    ];
    for (name, tab, filter) in cases {
        // The first run warms the cache; the second is the one that counts.
        let _ = ss_businesses::explain_list_leads(&mut conn, tab, &filter, None, 50).await;
        let lines = ss_businesses::explain_list_leads(&mut conn, tab, &filter, None, 50)
            .await
            .expect("explain");
        summary.push((name.to_owned(), report(name, lines)));
    }
    // The second page of a list: the cursor is the last row of the first page.
    for (name, tab, filter) in [
        ("page 2 all, unfiltered", Tab::All, none.clone()),
        ("page 2 offerSent", Tab::OfferSent, none.clone()),
        ("page 2 all, by location", Tab::All, by_place.clone()),
        (
            "page 2 all, whatsapp replied",
            Tab::All,
            whatsapp(Whatsapp::Replied),
        ),
        (
            "page 2 all, whatsapp inBatch",
            Tab::All,
            whatsapp(Whatsapp::InBatch),
        ),
    ] {
        let first = ss_businesses::list_leads(&mut conn, tab, &filter, None, 50)
            .await
            .expect("first page");
        let Some(last) = first.get(49) else {
            eprintln!(
                "---- {name}: the first page holds only {} rows, no second page",
                first.len()
            );
            continue;
        };
        let after = || ss_businesses::After {
            last_activity_at: last.last_activity_at,
            id: last.id,
        };
        let _ = ss_businesses::explain_list_leads(&mut conn, tab, &filter, Some(after()), 50).await;
        let lines = ss_businesses::explain_list_leads(&mut conn, tab, &filter, Some(after()), 50)
            .await
            .expect("explain");
        summary.push((name.to_owned(), report(name, lines)));
    }
    for (name, filter) in [
        ("counts, unfiltered", none.clone()),
        ("counts, by campaign", by_campaign.clone()),
        ("counts, by location", by_place.clone()),
        ("counts, whatsapp replied", whatsapp(Whatsapp::Replied)),
        ("counts, whatsapp inBatch", whatsapp(Whatsapp::InBatch)),
        ("counts, whatsapp sent", whatsapp(Whatsapp::Sent)),
        ("counts, whatsapp optedOut", whatsapp(Whatsapp::OptedOut)),
    ] {
        let _ = ss_businesses::explain_lead_counts(&mut conn, &filter).await;
        let lines = ss_businesses::explain_lead_counts(&mut conn, &filter)
            .await
            .expect("explain");
        summary.push((name.to_owned(), report(name, lines)));
    }
    eprintln!("\nSUMMARY (ms)");
    for (name, ms) in &summary {
        eprintln!("{ms:9.2}  {name}");
    }
}
