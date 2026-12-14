//! Postgres backed proofs for earnings and statements (`earnings.rs`): the hand worked gate
//! numbers through the real routes, the frozen month, the pay date, and one property test that the
//! engine and the statement agree for every client.
//!
//! Run locally with `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`.

use std::collections::BTreeMap;

use axum::http::Method;
use buzz_db::ss_entrepreneurs::cover_evidence::{note_for, CoverKind};
use serde_json::{json, Value};
use uuid::Uuid;

use super::clients_postgres_tests::{at, day, paying, plan, seed_ten_times, support_item, Harness};
use super::earnings;
use super::ports::BusinessBilling;

/// The board's month: Nandi P. holds Corner Bakery (yes and payment, R500) and Nomsa Beauty (all
/// three steps and the supporter, R1,500 plus the R500 support add-on). Nandi is on a break from 8
/// to 21 December (14 days). Thabo M. covers: two days at Corner Bakery and one at Nomsa Beauty.
struct Gate {
    h: Harness,
    nandi: Uuid,
    thabo: Uuid,
    nandi_token: String,
    thabo_token: String,
    bakery: Uuid,
    nomsa: Uuid,
}

async fn gate() -> Gate {
    let h = Harness::new().await;
    let nandi = h.person("Nandi P.", "+27735550119", "active").await;
    let thabo = h.person("Thabo M.", "+27735550118", "active").await;
    let nandi_token = h.session(nandi).await;
    let thabo_token = h.session(thabo).await;
    let bakery = h.business("Corner Bakery", Some("27835550132")).await;
    let nomsa = h.business("Nomsa Beauty", Some("27835550127")).await;
    h.credit(bakery, "got_yes", Some(nandi)).await;
    h.credit(bakery, "got_payment", Some(nandi)).await;
    for step in ["brought_in", "got_yes", "got_payment"] {
        h.credit(nomsa, step, Some(nandi)).await;
    }
    h.assignment(nomsa, Some(nandi), "primary", None, at(2026, 11, 20))
        .await;
    h.addon(nomsa, "person_support", 50_000).await;
    sqlx::query(
        "INSERT INTO ss_absence_events (entrepreneur_id, kind, at, until) \
         VALUES ($1, 'break_start', '2026-12-08', '2026-12-22')",
    )
    .bind(nandi)
    .execute(&h.db.owner)
    .await
    .expect("insert the break");
    {
        let mut conn = h.db.owner.acquire().await.unwrap();
        for (d, business) in [(9, bakery), (10, bakery), (11, nomsa)] {
            note_for(
                &mut conn,
                day(2026, 12, d),
                business,
                thabo,
                nandi,
                CoverKind::Call,
                Uuid::new_v4(),
            )
            .await
            .unwrap()
            .expect("a cover day");
        }
    }
    h.billing(vec![
        paying(bakery, 50_000),
        BusinessBilling {
            business_id: nomsa,
            payments_in_month: vec![day(2026, 12, 5)],
            items: vec![
                plan(150_000, day(2026, 11, 1)),
                support_item(50_000, day(2026, 11, 20)),
            ],
            joined_on: day(2026, 11, 1),
        },
    ]);
    Gate {
        h,
        nandi,
        thabo,
        nandi_token,
        thabo_token,
        bakery,
        nomsa,
    }
}

/// The five figures of an earnings answer.
fn figures(body: &Value) -> [i64; 5] {
    [
        body["commissionCents"].as_i64().unwrap(),
        body["supportCents"].as_i64().unwrap(),
        body["coverCents"].as_i64().unwrap(),
        body["adjustmentCents"].as_i64().unwrap(),
        body["totalCents"].as_i64().unwrap(),
    ]
}

/// The hand worked numbers of the gate table: Nandi P. loses 14 of 30 days to the break, so
/// R100 becomes R53.33 and R600 becomes R320, the support R200 becomes R106.67; Thabo M. earns a
/// day of what Nandi would have earned on that client for each day he covered.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn gate_scenario_matches_the_hand_worked_numbers() {
    let g = gate().await;
    let nandi =
        g.h.get("/api/ss/team/earnings?month=2026-12", &g.nandi_token)
            .await;
    assert_eq!(nandi.status, 200, "{:?}", nandi.body);
    // commission 5333 + 32000 = 37333, support 10667, no cover.
    assert_eq!(figures(&nandi.body), [37_333, 10_667, 0, 0, 48_000]);
    assert_eq!(nandi.body["month"], "2026-12");
    assert_eq!(nandi.body["payDate"], "2026-12-31");
    assert_eq!(nandi.body["state"], "open");
    assert_eq!(nandi.body["frozen"], false);
    let lines: Vec<(String, i64)> = nandi.body["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            (
                format!(
                    "{} {}",
                    l["kind"].as_str().unwrap(),
                    l["name"].as_str().unwrap()
                ),
                l["cents"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        lines,
        [
            ("commission Corner Bakery".to_owned(), 5_333),
            ("commission Nomsa Beauty".to_owned(), 32_000),
            ("support Nomsa Beauty".to_owned(), 10_667),
        ]
    );
    // The working is printed on the line: 14 of 30 days absent.
    assert_eq!(nandi.body["lines"][0]["basis"]["absentDays"], 14);
    assert_eq!(nandi.body["lines"][0]["basis"]["monthDays"], 30);

    // Thabo M. covers: Corner Bakery 2 x 333, Nomsa Beauty 1 x 2667.
    let thabo =
        g.h.get("/api/ss/team/earnings?month=2026-12", &g.thabo_token)
            .await;
    assert_eq!(thabo.status, 200, "{:?}", thabo.body);
    assert_eq!(thabo.body["coverCents"], 3_333);
    let cover: BTreeMap<String, i64> = thabo.body["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            (
                l["name"].as_str().unwrap().to_owned(),
                l["cents"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        cover,
        BTreeMap::from([
            ("Corner Bakery".to_owned(), 666),
            ("Nomsa Beauty".to_owned(), 2_667),
        ])
    );
    assert_eq!(thabo.body["lines"][0]["coversForName"], "Nandi P.");
    // Everybody together: 37333 + 10667 + 3333 = 51333.
    assert_eq!(
        nandi.body["totalCents"].as_i64().unwrap() + thabo.body["totalCents"].as_i64().unwrap(),
        51_333
    );
    // The per client list adds up to the card.
    let clients =
        g.h.get(
            "/api/ss/team/earnings/clients?month=2026-12",
            &g.nandi_token,
        )
        .await;
    assert_eq!(clients.status, 200, "{:?}", clients.body);
    assert_eq!(clients.body["count"], 2);
    let rows = clients.body["clients"].as_array().unwrap();
    assert_eq!(rows[0]["name"], "Nomsa Beauty");
    assert_eq!(rows[0]["totalCents"], 42_667);
    assert_eq!(rows[1]["name"], "Corner Bakery");
    assert_eq!(rows[1]["totalCents"], 5_333);
    let _ = (g.bakery, g.nomsa);
}

/// The Support pay tile is support plus cover: Thabo M. covers and supports nobody himself.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn support_pay_tile_includes_cover() {
    let g = gate().await;
    let thabo =
        g.h.get("/api/ss/team/earnings?month=2026-12", &g.thabo_token)
            .await;
    assert_eq!(thabo.status, 200, "{:?}", thabo.body);
    assert_eq!(thabo.body["supportCents"], 3_333);
    assert_eq!(thabo.body["coverCents"], 3_333);
    assert_eq!(thabo.body["commissionCents"], 0);
    assert_eq!(thabo.body["totalCents"], 3_333);
    let clients =
        g.h.get(
            "/api/ss/team/earnings/clients?month=2026-12",
            &g.thabo_token,
        )
        .await;
    let rows = clients.body["clients"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["supportCents"], 2_667);
    assert_eq!(rows[0]["coverCents"], 2_667);
    assert_eq!(rows[0]["commissionCents"], 0);
    // Nandi's tile has no cover in it.
    let nandi =
        g.h.get("/api/ss/team/earnings?month=2026-12", &g.nandi_token)
            .await;
    assert_eq!(
        (
            nandi.body["supportCents"].clone(),
            nandi.body["coverCents"].clone()
        ),
        (json!(10_667), json!(0))
    );
}

/// Freeze a person's lines into an approved run the way Task 37's approval will: the lines are
/// stored while the run is a draft, then the run is approved (the database refuses a change after).
async fn approve_run(
    g: &Harness,
    month: &str,
    pay_date: &str,
    lines: &[(Uuid, &str, Option<Uuid>, i64, Value)],
) -> Uuid {
    let run: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_payout_runs (month, pay_date, total_cents) \
         VALUES ($1::date, $2::date, $3) RETURNING id",
    )
    .bind(format!("{month}-01"))
    .bind(pay_date)
    .bind(lines.iter().map(|l| l.3).sum::<i64>())
    .fetch_one(&g.db.owner)
    .await
    .expect("insert the run");
    for (person, kind, business, cents, basis) in lines {
        sqlx::query(
            "INSERT INTO ss_payout_lines (run_id, entrepreneur_id, kind, business_id, cents, basis) \
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(run)
        .bind(person)
        .bind(kind)
        .bind(business)
        .bind(cents)
        .bind(basis)
        .execute(&g.db.owner)
        .await
        .expect("insert the line");
    }
    // The approver must be a real admin row: `ss_payout_runs.approved_by` references
    // `ss_admins`, and the harness stand-in id is a bare uuid until a row carries it.
    sqlx::query(
        "INSERT INTO ss_admins (id, email, name, role) \
         VALUES ($1, 'ada@example.test', 'Ada', 'everything') \
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(g.db.owner_admin)
    .execute(&g.db.owner)
    .await
    .expect("insert the approving admin");
    sqlx::query(
        "UPDATE ss_payout_runs SET state = 'approved', approved_by = $2, approved_at = now(), \
         lines_hash = decode(repeat('ab', 32), 'hex') WHERE id = $1",
    )
    .bind(run)
    .bind(g.db.owner_admin)
    .execute(&g.db.owner)
    .await
    .expect("approve the run");
    run
}

/// A month with an approved run reads the run's stored lines. Changing a rate afterwards moves the
/// open month (the engine reads the setting) and leaves the approved one exactly as it was.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn approved_month_is_frozen() {
    let g = gate().await;
    let uri = "/api/ss/team/earnings?month=2026-12";
    let before = g.h.get(uri, &g.nandi_token).await;
    assert_eq!(before.status, 200);
    assert_eq!(figures(&before.body)[4], 48_000);

    // A draft run is not frozen: it stores nothing the statement reads yet.
    let draft: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_payout_runs (month, pay_date) VALUES ('2026-12-01', '2026-12-31') RETURNING id",
    )
    .fetch_one(&g.h.db.owner)
    .await
    .unwrap();
    assert_eq!(g.h.get(uri, &g.nandi_token).await.body["frozen"], false);
    sqlx::query("DELETE FROM ss_payout_runs WHERE id = $1")
        .bind(draft)
        .execute(&g.h.db.owner)
        .await
        .unwrap();

    // Approve the run with the lines the engine just showed.
    let stored: Vec<(Uuid, &str, Option<Uuid>, i64, Value)> = before.body["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            let kind = match l["kind"].as_str().unwrap() {
                "commission" => "commission",
                "support" => "support",
                _ => "cover",
            };
            (
                g.nandi,
                kind,
                l["businessId"]
                    .as_str()
                    .map(|id| Uuid::parse_str(id).unwrap()),
                l["cents"].as_i64().unwrap(),
                l["basis"].clone(),
            )
        })
        .collect();
    approve_run(&g.h, "2026-12", "2026-12-30", &stored).await;

    // Give November a payment of its own in the fake facts, so the open November month has
    // streams the rate change can move (the fake otherwise carries only December's payment
    // date, which the engine filters out of November, leaving nothing to move).
    g.h.billing(vec![
        BusinessBilling {
            business_id: g.bakery,
            payments_in_month: vec![day(2026, 11, 5), day(2026, 12, 5)],
            items: vec![plan(50_000, day(2026, 11, 1))],
            joined_on: day(2026, 11, 1),
        },
        BusinessBilling {
            business_id: g.nomsa,
            payments_in_month: vec![day(2026, 11, 5), day(2026, 12, 5)],
            items: vec![
                plan(150_000, day(2026, 11, 1)),
                support_item(50_000, day(2026, 11, 20)),
            ],
            joined_on: day(2026, 11, 1),
        },
    ]);
    let november_before =
        g.h.get("/api/ss/team/earnings?month=2026-11", &g.nandi_token)
            .await;
    assert_eq!(november_before.status, 200, "{:?}", november_before.body);
    let november_before = figures(&november_before.body);

    // Change the rate of the payment step from 10 to 20 percent.
    g.h.setting("commission.step_bps.got_payment", json!(2000))
        .await;
    let after = g.h.get(uri, &g.nandi_token).await;
    assert_eq!(after.status, 200, "{:?}", after.body);
    assert_eq!(after.body["frozen"], true);
    assert_eq!(after.body["state"], "approved");
    assert_eq!(
        after.body["payDate"], "2026-12-30",
        "the run's pay date, not the setting's"
    );
    assert_eq!(figures(&after.body), figures(&before.body));
    assert_eq!(after.body["lines"], before.body["lines"]);

    // The engine does read the setting: an open month moves with it.
    let november =
        g.h.get("/api/ss/team/earnings?month=2026-11", &g.nandi_token)
            .await;
    assert_eq!(november.status, 200);
    assert_eq!(november.body["frozen"], false);
    // The open month moves by the payment step's extra 10 percent of both plans
    // (R500 and R1,500), while its support figure does not move.
    assert_eq!(
        figures(&november.body)[0] - november_before[0],
        20_000,
        "open month commission before {november_before:?}, after {:?}",
        figures(&november.body)
    );
    assert_eq!(figures(&november.body)[1], november_before[1]);
    // The statements list shows the frozen month once, as approved, with the stored total.
    let list = g.h.get("/api/ss/team/statements", &g.nandi_token).await;
    assert_eq!(list.status, 200, "{:?}", list.body);
    assert_eq!(
        list.body["statements"],
        json!([{"month": "2026-12", "payDate": "2026-12-30", "state": "approved", "totalCents": 48_000}])
    );
    // The detail of one statement is the same frozen figures.
    let detail =
        g.h.get("/api/ss/team/statements/2026-12", &g.nandi_token)
            .await;
    assert_eq!(detail.body["frozen"], true);
    assert_eq!(figures(&detail.body), figures(&before.body));
    // A person with no lines in the run sees an empty statement, not someone else's.
    let thabo = g.h.get(uri, &g.thabo_token).await;
    assert_eq!(thabo.body["frozen"], true);
    assert_eq!(figures(&thabo.body), [0, 0, 0, 0, 0]);
    // And in the statements list his frozen month is a zero-line approved row, never the
    // live month relabelled open.
    let thabo_list = g.h.get("/api/ss/team/statements", &g.thabo_token).await;
    assert_eq!(thabo_list.status, 200, "{:?}", thabo_list.body);
    assert_eq!(
        thabo_list.body["statements"],
        json!([{"month": "2026-12", "payDate": "2026-12-30", "state": "approved", "totalCents": 0}])
    );
}

/// The pay date is the last day of the month by default and follows `payouts.day`; who is asking
/// is always the session, never a parameter; a month in the future or a bad month is refused.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn pay_date_follows_the_setting_and_the_session_decides_who() {
    let g = gate().await;
    let december = g.h.get("/api/ss/team/earnings", &g.nandi_token).await;
    assert_eq!(december.body["month"], "2026-12");
    assert_eq!(december.body["payDate"], "2026-12-31");
    let february =
        g.h.get("/api/ss/team/earnings?month=2026-02", &g.nandi_token)
            .await;
    assert_eq!(february.body["payDate"], "2026-02-28");
    g.h.setting("payouts.day", json!(25)).await;
    let moved =
        g.h.get("/api/ss/team/earnings?month=2026-12", &g.nandi_token)
            .await;
    assert_eq!(moved.body["payDate"], "2026-12-25");

    // Asking for somebody else's figures with a parameter changes nothing.
    let sneaky =
        g.h.get(
            &format!(
                "/api/ss/team/earnings?month=2026-12&entrepreneurId={}",
                g.thabo
            ),
            &g.nandi_token,
        )
        .await;
    assert_eq!(sneaky.body["totalCents"], 48_000);
    // No session, no figures.
    let anonymous =
        g.h.send(Method::GET, "/api/ss/team/earnings", None, None)
            .await;
    assert_eq!(anonymous.status, 401);
    for bad in ["2027-01", "2026-13", "december", "2026-1"] {
        let answer =
            g.h.get(
                &format!("/api/ss/team/earnings?month={bad}"),
                &g.nandi_token,
            )
            .await;
        assert_eq!(
            (answer.status, answer.error()),
            (422, "invalid_month"),
            "{bad}"
        );
    }
    // A person who has not joined yet is refused, as everywhere else.
    let joining = g.h.person("Sipho N.", "+27735550199", "approved").await;
    let token = g.h.session(joining).await;
    assert_eq!(g.h.get("/api/ss/team/earnings", &token).await.status, 403);
    assert_eq!(g.h.get("/api/ss/team/statements", &token).await.status, 403);
}

/// A small deterministic generator (SplitMix64): no dependency, the same numbers on every machine.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

/// 200 generated businesses over 8 people (two on a break, two covering): for every person and
/// every client, what the engine works out for the whole month, what the card and the per client
/// list show while the month is open, and what the statement shows once the month is approved are
/// the same cents. Fixed seed.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn engine_and_statement_agree_for_every_client() {
    let h = Harness::new().await;
    let mut rng = Rng(0x5167_6E61_6C53_746F);
    let mut people = Vec::new();
    let mut tokens = Vec::new();
    for n in 0..8 {
        let id = h
            .person(&format!("Person {n}"), &format!("+2773555{n:04}"), "active")
            .await;
        tokens.push(h.session(id).await);
        people.push(id);
    }
    // People 0 and 1 are on a break from 8 to 21 December, 2 and 3 cover for them.
    for person in &people[..2] {
        sqlx::query(
            "INSERT INTO ss_absence_events (entrepreneur_id, kind, at, until) \
             VALUES ($1, 'break_start', '2026-12-08', '2026-12-22')",
        )
        .bind(person)
        .execute(&h.db.owner)
        .await
        .unwrap();
    }
    let mut billing = Vec::new();
    let mut covered = 0;
    for n in 0..200 {
        let id = h.business(&format!("Generated {n:03}"), None).await;
        let plan_cents = [50_000, 150_000, 250_000][rng.below(3) as usize];
        let supported = rng.chance(40);
        let mut items = vec![plan(plan_cents, day(2026, 11, 1))];
        if supported {
            items.push(support_item(50_000, day(2026, 11, 20)));
            let supporter = people[rng.below(8) as usize];
            h.assignment(id, Some(supporter), "primary", None, at(2026, 11, 20))
                .await;
        }
        for step in ["brought_in", "got_yes", "got_payment"] {
            // Most steps are held by somebody, some by Signal Story, some not at all.
            match rng.below(10) {
                0 => {}
                1 => h.credit(id, step, None).await,
                _ => {
                    let holder = people[rng.below(8) as usize];
                    h.credit(id, step, Some(holder)).await;
                }
            }
        }
        // A client that holds a credit of an absent person and has a cover person gets cover days.
        let absent_holder: Option<Uuid> = sqlx::query_scalar(
            "SELECT entrepreneur_id FROM ss_step_credits WHERE business_id = $1 \
             AND entrepreneur_id = ANY($2) LIMIT 1",
        )
        .bind(id)
        .bind(&people[..2])
        .fetch_optional(&h.db.owner)
        .await
        .unwrap();
        if let Some(absent) = absent_holder {
            if covered < 30 {
                let mut conn = h.db.owner.acquire().await.unwrap();
                let cover_person = if absent == people[0] {
                    people[2]
                } else {
                    people[3]
                };
                let first = 9 + rng.below(6) as u32;
                for d in 0..=rng.below(2) as u32 {
                    note_for(
                        &mut conn,
                        day(2026, 12, first + d),
                        id,
                        cover_person,
                        absent,
                        CoverKind::Call,
                        Uuid::new_v4(),
                    )
                    .await
                    .unwrap();
                }
                covered += 1;
            }
        }
        billing.push(BusinessBilling {
            business_id: id,
            payments_in_month: if rng.chance(85) {
                vec![day(2026, 12, 1 + rng.below(20) as u32)]
            } else {
                Vec::new()
            },
            items,
            joined_on: day(2026, 11, 1),
        });
    }
    h.billing(billing);

    // The engine, all people at once: the draft builder's view.
    let (pay_date, engine) = {
        let mut conn = h.db.app.acquire().await.unwrap();
        earnings::month_all(&mut conn, h.state.ports.facts.as_ref(), day(2026, 12, 1))
            .await
            .expect("the whole month")
    };
    assert_eq!(pay_date, day(2026, 12, 31));
    let engine_total: i64 = engine.values().flatten().map(|l| l.cents).sum();
    assert!(engine_total > 0, "the generated month earns something");
    assert!(
        engine
            .values()
            .flatten()
            .any(|l| l.kind == earnings::LineKind::Cover),
        "the generated month has cover"
    );

    // While open: each person's card and per client list equal the engine's lines for them.
    let mut per_client: BTreeMap<(Uuid, Uuid), i64> = BTreeMap::new();
    for (person, lines) in &engine {
        for line in lines {
            *per_client.entry((*person, line.business_id)).or_insert(0) += line.cents;
        }
    }
    let check = |tokens: &Vec<String>, people: &Vec<Uuid>, stage: &'static str| {
        let engine = &engine;
        let per_client = &per_client;
        let h = &h;
        let tokens = tokens.clone();
        let people = people.clone();
        async move {
            for (n, person) in people.iter().enumerate() {
                let card = h
                    .get("/api/ss/team/earnings?month=2026-12", &tokens[n])
                    .await;
                assert_eq!(card.status, 200, "{stage}: {:?}", card.body);
                let mine: Vec<&earnings::Line> = engine
                    .get(person)
                    .map(|l| l.iter().collect())
                    .unwrap_or_default();
                let sum = |kind: earnings::LineKind| -> i64 {
                    mine.iter()
                        .filter(|l| l.kind == kind)
                        .map(|l| l.cents)
                        .sum()
                };
                assert_eq!(
                    card.body["commissionCents"],
                    sum(earnings::LineKind::Commission),
                    "{stage} person {n}"
                );
                assert_eq!(
                    card.body["supportCents"],
                    sum(earnings::LineKind::Support) + sum(earnings::LineKind::Cover),
                    "{stage} person {n}"
                );
                assert_eq!(
                    card.body["coverCents"],
                    sum(earnings::LineKind::Cover),
                    "{stage} person {n}"
                );
                assert_eq!(
                    card.body["totalCents"],
                    mine.iter().map(|l| l.cents).sum::<i64>(),
                    "{stage} person {n}"
                );
                // Per client, all pages.
                let mut shown: BTreeMap<Uuid, i64> = BTreeMap::new();
                let mut cursor = String::new();
                loop {
                    let page = h
                        .get(&format!("/api/ss/team/earnings/clients?month=2026-12&limit=20&cursor={cursor}"), &tokens[n])
                        .await;
                    assert_eq!(page.status, 200, "{stage}: {:?}", page.body);
                    for row in page.body["clients"].as_array().unwrap() {
                        let id = Uuid::parse_str(row["businessId"].as_str().unwrap()).unwrap();
                        assert!(
                            shown
                                .insert(id, row["totalCents"].as_i64().unwrap())
                                .is_none(),
                            "repeated client"
                        );
                    }
                    match page.body["nextCursor"].as_str() {
                        Some(next) => cursor = next.to_owned(),
                        None => break,
                    }
                }
                let expected: BTreeMap<Uuid, i64> = per_client
                    .iter()
                    .filter(|((p, _), _)| p == person)
                    .map(|((_, b), cents)| (*b, *cents))
                    .collect();
                assert_eq!(shown, expected, "{stage}: clients of person {n}");
            }
        }
    };
    check(&tokens, &people, "open").await;

    // Approve the run with the engine's lines for everybody, then read it back.
    let stored: Vec<(Uuid, &str, Option<Uuid>, i64, Value)> = engine
        .iter()
        .flat_map(|(person, lines)| {
            lines.iter().map(|l| {
                (
                    *person,
                    l.kind.as_str(),
                    Some(l.business_id),
                    l.cents,
                    l.basis.clone(),
                )
            })
        })
        .collect();
    approve_run(&h, "2026-12", "2026-12-31", &stored).await;
    // A rate changed after the approval moves nothing.
    h.setting("commission.step_bps.got_yes", json!(3000)).await;
    h.setting("support.pay_cents", json!(99_999)).await;
    check(&tokens, &people, "approved").await;
    eprintln!(
        "200 businesses, engine total {engine_total} cents, {} lines",
        stored.len()
    );
}

/// The month at ten times the expected size, measured: one person's card, per client list and
/// statements through the routes, and the whole month for everybody (the payout draft's input)
/// with 5,000 clients. User calls under a second, and the bulk month under a second too
/// (ruling R206: the payout draft bar is 1 s, not the bulk-upload 2 s).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn earnings_are_fast_at_ten_times() {
    let h = Harness::new().await;
    let (person, ids) = seed_ten_times(&h).await;
    let everybody: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM ss_businesses")
        .fetch_all(&h.db.owner)
        .await
        .unwrap();
    assert_eq!(everybody.len(), 5_000);
    h.billing(everybody.iter().map(|id| paying(*id, 150_000)).collect());
    let token = h.session(person).await;
    let bar = crate::ss::perf_bar::time_bar_ms(1000.0);
    for uri in [
        "/api/ss/team/earnings?month=2026-12",
        "/api/ss/team/earnings/clients?month=2026-12&limit=100",
        "/api/ss/team/statements",
    ] {
        let mut best = f64::MAX;
        for _ in 0..3 {
            let started = std::time::Instant::now();
            let answer = h.get(uri, &token).await;
            best = best.min(started.elapsed().as_secs_f64() * 1000.0);
            assert_eq!(answer.status, 200, "{uri}: {:?}", answer.body);
        }
        eprintln!("GET {uri} for {} clients: {best:.1} ms", ids.len());
        assert!(best < bar, "{uri} took {best} ms (bar {bar} ms)");
    }
    let bulk_bar = crate::ss::perf_bar::time_bar_ms(1000.0);
    let mut best = f64::MAX;
    for _ in 0..3 {
        let started = std::time::Instant::now();
        let mut conn = h.db.app.acquire().await.unwrap();
        let (_, lines) =
            earnings::month_all(&mut conn, h.state.ports.facts.as_ref(), day(2026, 12, 1))
                .await
                .unwrap();
        best = best.min(started.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(lines.len(), 200);
    }
    eprintln!("month_all for 5000 clients and 200 people: {best:.1} ms");
    assert!(
        best < bulk_bar,
        "the whole month took {best} ms (bar {bulk_bar} ms)"
    );
}
