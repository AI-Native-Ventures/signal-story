//! Proofs for laptop takeover: the pure rules, the tick, the heartbeat reply and the fence.
//!
//! The pure rules are tested without a database. The tick, the reply and the fence run against a
//! throwaway Postgres (`#[ignore = "requires Postgres"]`, in `postgres_tests`): run them with
//! `BUZZ_TEST_DATABASE_URL` set and `--run-ignored all`. Time is a fixed clock, so no test waits.

use chrono::{DateTime, Duration, TimeZone, Utc};
use uuid::Uuid;

use super::decide::{
    decide_takeover, AgentFacts, Change, ComputerFacts, Move, Reason, Rules, State,
};

const AGENTS: [&str; 7] = [
    "scout",
    "designer",
    "publisher",
    "messenger",
    "support",
    "success",
    "bookkeeper",
];

fn t0() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 10, 10, 0, 0)
        .single()
        .expect("a fixed time")
}

fn rules() -> Rules {
    Rules::from_settings(10, 2, 5, 30)
}

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

const OFFICE: u128 = 1;
const LAPTOP: u128 = 2;
const SPARE: u128 = 3;

/// A computer that heartbeated `silent` ago, came online `online_for` ago and passed an AI test
/// `ai_age` ago (`None`: it never passed one).
fn computer(
    n: u128,
    silent: Duration,
    online_for: Duration,
    ai_age: Option<Duration>,
) -> ComputerFacts {
    ComputerFacts {
        id: id(n),
        last_heartbeat_at: t0() - silent,
        online_since: Some(t0() - online_for),
        ai_ok_at: ai_age.map(|a| t0() - a),
        running_job: false,
    }
}

/// All seven agents on `on`, at `generation`, placed `placed_ago` ago.
fn agents_on(on: u128, generation: i64, placed_ago: Duration) -> Vec<AgentFacts> {
    AGENTS
        .iter()
        .map(|a| AgentFacts {
            agent: (*a).to_owned(),
            off: false,
            computer: id(on),
            generation,
            placed_at: t0() - placed_ago,
        })
        .collect()
}

fn mv(change: Option<Change>) -> Move {
    match change {
        Some(Change::Move(m)) => m,
        other => panic!("expected a move, got {other:?}"),
    }
}

#[test]
fn takeover_when_the_placed_computer_is_silent_and_a_standby_is_ready() {
    let state = State {
        home: Some(id(OFFICE)),
        agents: agents_on(OFFICE, 1, Duration::days(3)),
        computers: vec![
            computer(OFFICE, Duration::minutes(11), Duration::hours(9), None),
            computer(
                LAPTOP,
                Duration::seconds(10),
                Duration::hours(1),
                Some(Duration::minutes(5)),
            ),
        ],
    };
    let m = mv(decide_takeover(&state, t0(), &rules()));
    assert_eq!(m.reason, Reason::Takeover);
    assert_eq!(m.to, id(LAPTOP));
    assert_eq!(m.from, id(OFFICE));
    assert_eq!(m.agents.len(), 7);
    assert!(m.agents.iter().all(|(_, generation)| *generation == 2));
}

#[test]
fn silence_must_be_longer_than_the_setting() {
    let ready = |silent: Duration| State {
        home: Some(id(OFFICE)),
        agents: agents_on(OFFICE, 1, Duration::days(3)),
        computers: vec![
            computer(OFFICE, silent, Duration::hours(9), None),
            computer(
                LAPTOP,
                Duration::seconds(10),
                Duration::hours(1),
                Some(Duration::minutes(5)),
            ),
        ],
    };
    assert_eq!(
        decide_takeover(&ready(Duration::minutes(9)), t0(), &rules()),
        None
    );
    // Exactly the setting is not "more than": the rule needs 10 minutes and one second.
    assert_eq!(
        decide_takeover(&ready(Duration::minutes(10)), t0(), &rules()),
        None
    );
    assert!(decide_takeover(&ready(Duration::seconds(601)), t0(), &rules()).is_some());
}

#[test]
fn a_standby_needs_a_fresh_passing_ai_test_and_a_live_heartbeat() {
    let with = |laptop: ComputerFacts| State {
        home: Some(id(OFFICE)),
        agents: agents_on(OFFICE, 1, Duration::days(3)),
        computers: vec![
            computer(OFFICE, Duration::minutes(11), Duration::hours(9), None),
            laptop,
        ],
    };
    let blocked = Some(Change::Blocked { placed: id(OFFICE) });
    // Never passed a test.
    let never = computer(LAPTOP, Duration::seconds(10), Duration::hours(1), None);
    assert_eq!(decide_takeover(&with(never), t0(), &rules()), blocked);
    // The last pass is 61 minutes old.
    let old = computer(
        LAPTOP,
        Duration::seconds(10),
        Duration::hours(1),
        Some(Duration::minutes(61)),
    );
    assert_eq!(decide_takeover(&with(old), t0(), &rules()), blocked);
    // 59 minutes old is fine.
    let fresh = computer(
        LAPTOP,
        Duration::seconds(10),
        Duration::hours(1),
        Some(Duration::minutes(59)),
    );
    assert!(matches!(
        decide_takeover(&with(fresh), t0(), &rules()),
        Some(Change::Move(_))
    ));
    // Passed a test but is itself offline (91 seconds is more than three 30 second beats).
    let offline = computer(
        LAPTOP,
        Duration::seconds(91),
        Duration::hours(1),
        Some(Duration::minutes(5)),
    );
    assert_eq!(decide_takeover(&with(offline), t0(), &rules()), blocked);
}

#[test]
fn the_most_recently_tested_standby_wins_and_the_choice_is_stable() {
    let state = State {
        home: Some(id(OFFICE)),
        agents: agents_on(OFFICE, 1, Duration::days(3)),
        computers: vec![
            computer(OFFICE, Duration::minutes(11), Duration::hours(9), None),
            computer(
                SPARE,
                Duration::seconds(10),
                Duration::hours(1),
                Some(Duration::minutes(30)),
            ),
            computer(
                LAPTOP,
                Duration::seconds(10),
                Duration::hours(1),
                Some(Duration::minutes(2)),
            ),
        ],
    };
    assert_eq!(mv(decide_takeover(&state, t0(), &rules())).to, id(LAPTOP));
    let mut reversed = state.clone();
    reversed.computers.reverse();
    assert_eq!(
        decide_takeover(&state, t0(), &rules()),
        decide_takeover(&reversed, t0(), &rules())
    );
}

#[test]
fn agents_that_are_off_never_move_and_the_rest_do() {
    let mut agents = agents_on(OFFICE, 1, Duration::days(3));
    agents[0].off = true;
    let state = State {
        home: Some(id(OFFICE)),
        agents,
        computers: vec![
            computer(OFFICE, Duration::minutes(11), Duration::hours(9), None),
            computer(
                LAPTOP,
                Duration::seconds(10),
                Duration::hours(1),
                Some(Duration::minutes(5)),
            ),
        ],
    };
    let m = mv(decide_takeover(&state, t0(), &rules()));
    assert_eq!(m.agents.len(), 6);
    assert!(m.agents.iter().all(|(agent, _)| agent != "scout"));
}

#[test]
fn all_agents_off_means_nothing_moves_and_no_home_means_nothing_moves() {
    let mut agents = agents_on(OFFICE, 1, Duration::days(3));
    agents.iter_mut().for_each(|a| a.off = true);
    let mut state = State {
        home: Some(id(OFFICE)),
        agents,
        computers: vec![computer(
            OFFICE,
            Duration::minutes(11),
            Duration::hours(9),
            None,
        )],
    };
    assert_eq!(decide_takeover(&state, t0(), &rules()), None);
    state.home = None;
    state.agents = agents_on(OFFICE, 1, Duration::days(3));
    assert_eq!(decide_takeover(&state, t0(), &rules()), None);
}

#[test]
fn giveback_needs_two_idle_minutes_online_or_ten_and_five_minutes_on_the_laptop() {
    let state = |placed_ago: Duration, online_for: Duration, job: bool| {
        let mut office = computer(OFFICE, Duration::seconds(5), online_for, None);
        office.running_job = job;
        State {
            home: Some(id(OFFICE)),
            agents: agents_on(LAPTOP, 2, placed_ago),
            computers: vec![
                office,
                computer(
                    LAPTOP,
                    Duration::seconds(5),
                    Duration::hours(1),
                    Some(Duration::minutes(5)),
                ),
            ],
        }
    };
    let go = |s: State| decide_takeover(&s, t0(), &rules());
    // Back 1 minute, placement 2 minutes old: no.
    assert_eq!(
        go(state(Duration::minutes(2), Duration::minutes(1), false)),
        None
    );
    // Online 3 minutes idle but the placement is 4 minutes old: the flap guard holds it.
    assert_eq!(
        go(state(Duration::minutes(4), Duration::minutes(3), false)),
        None
    );
    // Placement 6 minutes old, office online 3 minutes idle: give back, generation 3.
    let m = mv(go(state(Duration::minutes(6), Duration::minutes(3), false)));
    assert_eq!(m.reason, Reason::Giveback);
    assert_eq!(m.to, id(OFFICE));
    assert_eq!(m.agents.len(), 7);
    assert!(m.agents.iter().all(|(_, generation)| *generation == 3));
    // Online 3 minutes but running a job: wait.
    assert_eq!(
        go(state(Duration::minutes(6), Duration::minutes(3), true)),
        None
    );
    // Online 10 minutes: go back whatever it is running.
    assert!(go(state(Duration::minutes(6), Duration::minutes(10), true)).is_some());
    // Exactly two minutes idle counts.
    assert!(go(state(Duration::minutes(6), Duration::minutes(2), false)).is_some());
}

#[test]
fn a_home_computer_that_is_not_online_gets_nothing_back() {
    let state = State {
        home: Some(id(OFFICE)),
        agents: agents_on(LAPTOP, 2, Duration::minutes(30)),
        computers: vec![
            // Its last beat is 2 minutes old: offline (three 30 second beats), though not yet
            // silent for takeover.
            computer(OFFICE, Duration::minutes(2), Duration::minutes(30), None),
            computer(
                LAPTOP,
                Duration::seconds(5),
                Duration::hours(1),
                Some(Duration::minutes(5)),
            ),
        ],
    };
    assert_eq!(decide_takeover(&state, t0(), &rules()), None);
}

#[test]
fn an_agent_switched_back_on_catches_up_with_the_others() {
    let mut agents = agents_on(LAPTOP, 2, Duration::minutes(30));
    agents[0] = AgentFacts {
        agent: "scout".to_owned(),
        off: false,
        computer: id(OFFICE),
        generation: 1,
        placed_at: DateTime::<Utc>::UNIX_EPOCH,
    };
    let state = State {
        home: Some(id(OFFICE)),
        agents,
        computers: vec![
            computer(OFFICE, Duration::minutes(30), Duration::hours(9), None),
            computer(
                LAPTOP,
                Duration::seconds(5),
                Duration::hours(1),
                Some(Duration::minutes(5)),
            ),
        ],
    };
    let m = mv(decide_takeover(&state, t0(), &rules()));
    assert_eq!(m.to, id(LAPTOP));
    assert_eq!(m.agents, vec![("scout".to_owned(), 2)]);
}

#[test]
fn the_reasons_name_their_activity_actions() {
    assert_eq!(Reason::Takeover.action(), "agents.took_over");
    assert_eq!(Reason::Giveback.action(), "agents.gave_back");
    assert!(crate::ss::activity::ACTIONS.contains(&Reason::Takeover.action()));
    assert!(crate::ss::activity::ACTIONS.contains(&Reason::Giveback.action()));
}

/// Every Phase 3 worker is started from `p3::workers()` by one generic loop in `main.rs`, so the
/// takeover worker must be listed there, ticking every 60 seconds.
#[test]
fn the_takeover_worker_is_registered_every_60_seconds() {
    let workers = crate::ss::p3::workers();
    let worker = workers
        .iter()
        .find(|w| w.name == "takeover.tick")
        .expect("the takeover worker is in the registry");
    assert_eq!(worker.every, std::time::Duration::from_secs(60));
}

/// The silent laptop holds the agents, nobody stands by, and the office is back online but not
/// ready: nothing is raised and nothing moves yet. Once the office is not online, or is the
/// placed one, the alert is raised as before.
#[test]
fn no_blocked_alert_while_the_home_computer_is_coming_back() {
    let state = |office_silent: Duration| State {
        home: Some(id(OFFICE)),
        agents: agents_on(LAPTOP, 2, Duration::minutes(30)),
        computers: vec![
            computer(OFFICE, office_silent, Duration::minutes(1), None),
            computer(LAPTOP, Duration::minutes(11), Duration::hours(1), None),
        ],
    };
    // Online one minute (last beat 5 seconds ago): wait, no alert.
    assert_eq!(
        decide_takeover(&state(Duration::seconds(5)), t0(), &rules()),
        None
    );
    // Its last beat is 2 minutes old (offline): nobody can take the agents, so the alert.
    assert_eq!(
        decide_takeover(&state(Duration::minutes(2)), t0(), &rules()),
        Some(Change::Blocked { placed: id(LAPTOP) })
    );
}

/// A passing test dated in the future, within the clock-ahead tolerance, counts as run now,
/// never as newer than a test run now.
#[test]
fn a_future_dated_ai_test_is_treated_as_now() {
    let state = State {
        home: Some(id(OFFICE)),
        agents: agents_on(OFFICE, 1, Duration::days(3)),
        computers: vec![
            computer(OFFICE, Duration::minutes(11), Duration::hours(9), None),
            // The spare claims a test 299 seconds ahead (within tolerance: `ai_age` is
            // subtracted from t0, so a negative age is a future time); the laptop really
            // tested just now.
            computer(
                SPARE,
                Duration::seconds(10),
                Duration::hours(1),
                Some(Duration::seconds(-299)),
            ),
            computer(
                LAPTOP,
                Duration::seconds(10),
                Duration::hours(1),
                Some(Duration::zero()),
            ),
        ],
    };
    // Both count as "now": the tie goes to the lower id (the laptop), not to the wrong clock.
    assert_eq!(mv(decide_takeover(&state, t0(), &rules())).to, id(LAPTOP));
}

/// A report dated beyond the 300 second clock-ahead tolerance is not a takeover target at
/// all: without this, `LEAST(checked_at, now)` would keep it "just tested" at every tick
/// until the stated date passes. One second inside the tolerance still counts (as now).
#[test]
fn a_report_dated_more_than_300_seconds_ahead_is_not_a_takeover_target() {
    let with_ai_age = |ai_age: Duration| State {
        home: Some(id(OFFICE)),
        agents: agents_on(OFFICE, 1, Duration::days(3)),
        computers: vec![
            computer(OFFICE, Duration::minutes(11), Duration::hours(9), None),
            // `ai_age` is subtracted from t0, so a negative age is a future test time.
            computer(
                LAPTOP,
                Duration::seconds(10),
                Duration::hours(1),
                Some(ai_age),
            ),
        ],
    };
    let blocked = Some(Change::Blocked { placed: id(OFFICE) });
    // Thirty days ahead (a computer with a wrong clock): refused.
    assert_eq!(
        decide_takeover(&with_ai_age(Duration::days(-30)), t0(), &rules()),
        blocked
    );
    // One second beyond the tolerance: refused.
    assert_eq!(
        decide_takeover(&with_ai_age(Duration::seconds(-301)), t0(), &rules()),
        blocked
    );
    // One second inside the tolerance: still a takeover target.
    assert_eq!(
        mv(decide_takeover(
            &with_ai_age(Duration::seconds(-299)),
            t0(),
            &rules()
        ))
        .to,
        id(LAPTOP)
    );
}

mod postgres_tests {
    use std::sync::Arc;

    use axum::body::{to_bytes, Body};
    use axum::extract::{Request, State};
    use axum::http::Method;
    use axum::middleware::{self, Next};
    use axum::response::{IntoResponse, Response};
    use axum::routing::post;
    use axum::{Json, Router};
    use buzz_core::ss::clock::Clock;
    use buzz_core::ss::roles::Role;
    use chrono::{DateTime, Duration, Utc};
    use serde::Deserialize;
    use serde_json::{json, Value};
    use sqlx::PgPool;
    use tower::ServiceExt;
    use uuid::Uuid;

    use crate::ss::p3::takeover::api::{check_fence, FenceError};
    use crate::ss::p3::takeover::decide::Reason;
    use crate::ss::p3::takeover::placement;
    use crate::ss::p3::takeover::scheduler::{tick, Outcome};
    use crate::ss::permission::ApiError;
    use crate::ss::test_support::{TestAdmin, TestApp};

    use super::{t0, AGENTS};

    /// A clock that says one fixed time.
    struct FixedClock(DateTime<Utc>);

    impl Clock for FixedClock {
        fn now(&self) -> DateTime<Utc> {
            self.0
        }
    }

    /// The database, an office computer (the agents' home) and a laptop that stands by.
    struct Env {
        app: TestApp,
        office: Uuid,
        laptop: Uuid,
        office_admin: TestAdmin,
        laptop_admin: TestAdmin,
    }

    impl Env {
        fn pool(&self) -> &PgPool {
            &self.app.db.app
        }

        fn owner(&self) -> &PgPool {
            &self.app.db.owner
        }

        /// A migrated database with the seven agents, an office computer that is their home and
        /// a laptop, both heartbeating now (relative to the fixed clock) with a passing AI test
        /// on the laptop.
        async fn new() -> Self {
            let app = TestApp::new().await;
            let office_admin = app.owner_admin.clone();
            let laptop_admin = app.admin(Role::Everything).await;
            let mut conn = app.db.owner.acquire().await.expect("acquire");
            for (slug, cap) in crate::ss::admins::AGENT_SEED {
                buzz_db::ss_admins::insert_agent(&mut conn, slug, office_admin.id, cap)
                    .await
                    .expect("seed the agents");
            }
            drop(conn);
            let office = Self::add_computer(&app, &office_admin, "Office Mac mini").await;
            let laptop = Self::add_computer(&app, &laptop_admin, "Laptop").await;
            let env = Self {
                app,
                office,
                laptop,
                office_admin,
                laptop_admin,
            };
            sqlx::query("UPDATE ss_agents SET home_computer_id = $1")
                .bind(office)
                .execute(env.owner())
                .await
                .expect("give the agents a home");
            env.heartbeat(office, Duration::seconds(5)).await;
            env.heartbeat(laptop, Duration::seconds(5)).await;
            env.ai(laptop, true, Duration::minutes(5)).await;
            env
        }

        async fn add_computer(app: &TestApp, admin: &TestAdmin, name: &str) -> Uuid {
            sqlx::query_scalar(
                "INSERT INTO ss_computers (device_pubkey, name, platform, app_version, linked_by) \
                 VALUES ($1, $2, 'macos', '0.1.0', $3) RETURNING id",
            )
            .bind(&admin.device)
            .bind(name)
            .bind(admin.id)
            .fetch_one(&app.db.owner)
            .await
            .expect("link a computer")
        }

        /// The computer's last heartbeat was `ago` before the fixed time; it has been online for
        /// `online_for` (the presence row).
        async fn heartbeat(&self, computer: Uuid, ago: Duration) {
            sqlx::query("UPDATE ss_computers SET last_heartbeat_at = $2 WHERE id = $1")
                .bind(computer)
                .bind(t0() - ago)
                .execute(self.owner())
                .await
                .expect("set the heartbeat");
            self.online_for(computer, Duration::hours(1)).await;
        }

        async fn online_for(&self, computer: Uuid, online_for: Duration) {
            sqlx::query(
                "INSERT INTO ss_computer_presence (computer_id, seen_at, online_since) \
                 VALUES ($1, $2, $3) \
                 ON CONFLICT (computer_id) DO UPDATE \
                    SET seen_at = EXCLUDED.seen_at, online_since = EXCLUDED.online_since",
            )
            .bind(computer)
            .bind(t0())
            .bind(t0() - online_for)
            .execute(self.owner())
            .await
            .expect("set the presence");
        }

        async fn ai(&self, computer: Uuid, ok: bool, age: Duration) {
            sqlx::query(
                "INSERT INTO ss_computer_ai_status \
                     (computer_id, runner, signed_in, test_ok, checked_at, detail) \
                 VALUES ($1, 'claude_code', true, $2, $3, $4) \
                 ON CONFLICT (computer_id) DO UPDATE SET test_ok = EXCLUDED.test_ok, \
                    checked_at = EXCLUDED.checked_at, detail = EXCLUDED.detail",
            )
            .bind(computer)
            .bind(ok)
            .bind(t0() - age)
            .bind(if ok { "ok" } else { "test_failed" })
            .execute(self.owner())
            .await
            .expect("set the AI status");
        }

        async fn set_setting(&self, key: &str, value: i64) {
            sqlx::query(
                "INSERT INTO ss_settings (key, version, value) \
                 SELECT $1, COALESCE(max(version), 0) + 1, to_jsonb($2::bigint) \
                 FROM ss_settings WHERE key = $1",
            )
            .bind(key)
            .bind(value)
            .execute(self.owner())
            .await
            .expect("change a setting");
        }

        async fn tick(&self) -> Outcome {
            tick(self.pool(), &FixedClock(t0()))
                .await
                .expect("the tick runs")
        }

        /// `(agent, generation, computer, reason)` of every placement row, oldest first.
        async fn rows(&self) -> Vec<(String, i64, Uuid, String)> {
            sqlx::query_as(
                "SELECT agent, generation, computer_id, reason FROM ss_agent_placements \
                 ORDER BY generation, agent",
            )
            .fetch_all(self.owner())
            .await
            .expect("read placements")
        }

        async fn alerts(&self) -> Vec<(String, bool)> {
            sqlx::query_as(
                "SELECT target, cleared_at IS NOT NULL FROM ss_alerts \
                 WHERE kind = 'takeover_blocked' ORDER BY created_at, id",
            )
            .fetch_all(self.owner())
            .await
            .expect("read alerts")
        }

        async fn activity(&self, action: &str) -> Vec<Value> {
            sqlx::query_scalar("SELECT detail FROM audit_log WHERE action = $1 ORDER BY seq")
                .bind(action)
                .fetch_all(self.owner())
                .await
                .expect("read activity")
        }

        /// Put the agents on the laptop at generation 2, `ago` before the fixed time.
        async fn place_on_laptop(&self, ago: Duration) {
            sqlx::query(
                "INSERT INTO ss_agent_placements \
                     (agent, generation, computer_id, lease_until, reason, changed_at) \
                 SELECT slug, 2, $1, $2, 'takeover', $2 FROM ss_agents",
            )
            .bind(self.laptop)
            .bind(t0() - ago)
            .execute(self.owner())
            .await
            .expect("place the agents on the laptop");
        }
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn office_offline_10_min_laptop_takes_over() {
        let t = Env::new().await;
        t.heartbeat(t.office, Duration::minutes(11)).await;
        assert_eq!(
            t.tick().await,
            Outcome::Moved {
                reason: Reason::Takeover,
                agents: 7
            }
        );
        let rows = t.rows().await;
        assert_eq!(rows.len(), 7);
        assert!(rows
            .iter()
            .all(|(_, g, c, r)| *g == 2 && *c == t.laptop && r == "takeover"));
        let mut names: Vec<&str> = rows.iter().map(|(a, ..)| a.as_str()).collect();
        names.sort_unstable();
        let mut want = AGENTS.to_vec();
        want.sort_unstable();
        assert_eq!(names, want);
        for agent in AGENTS {
            assert_eq!(
                placement::home_for(t.pool(), agent)
                    .await
                    .expect("home_for"),
                Some((t.laptop, 2)),
                "{agent}"
            );
        }
        // One activity line, by the system, naming where the agents went.
        let lines = t.activity("agents.took_over").await;
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["to"], json!(t.laptop));
        assert_eq!(lines[0]["from"], json!(t.office));
        // The lease on the rows is the first lease: three 30 second beats.
        let lease: i64 = sqlx::query_scalar(
            "SELECT DISTINCT extract(epoch FROM lease_until - changed_at)::bigint \
             FROM ss_agent_placements",
        )
        .fetch_one(t.owner())
        .await
        .expect("lease");
        assert_eq!(lease, 90);
        // The next tick has nothing to do: the laptop is alive, the office is still silent.
        assert_eq!(t.tick().await, Outcome::Idle);
        assert_eq!(t.rows().await.len(), 7);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn nine_minutes_no_takeover() {
        let t = Env::new().await;
        t.heartbeat(t.office, Duration::minutes(9)).await;
        assert_eq!(t.tick().await, Outcome::Idle);
        assert!(t.rows().await.is_empty());
        assert!(t.activity("agents.took_over").await.is_empty());
        for agent in AGENTS {
            assert_eq!(
                placement::home_for(t.pool(), agent)
                    .await
                    .expect("home_for"),
                Some((t.office, 1))
            );
        }
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn takeover_minutes_1_means_61_seconds() {
        let t = Env::new().await;
        t.set_setting("computers.takeover_minutes", 1).await;
        t.heartbeat(t.office, Duration::seconds(60)).await;
        assert_eq!(t.tick().await, Outcome::Idle);
        t.heartbeat(t.office, Duration::seconds(61)).await;
        assert!(matches!(t.tick().await, Outcome::Moved { .. }));
        assert_eq!(t.rows().await.len(), 7);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn no_ready_standby_one_alert() {
        let t = Env::new().await;
        t.heartbeat(t.office, Duration::minutes(11)).await;
        t.ai(t.laptop, false, Duration::minutes(1)).await;
        assert_eq!(t.tick().await, Outcome::Blocked { raised: true });
        assert_eq!(t.tick().await, Outcome::Blocked { raised: false });
        assert_eq!(t.tick().await, Outcome::Blocked { raised: false });
        assert_eq!(t.alerts().await, vec![(t.office.to_string(), false)]);
        assert!(t.rows().await.is_empty(), "nothing moves");
        assert!(t.activity("agents.took_over").await.is_empty());

        // The laptop passes its test: the takeover happens and the alert clears.
        t.ai(t.laptop, true, Duration::minutes(1)).await;
        assert!(matches!(t.tick().await, Outcome::Moved { .. }));
        assert_eq!(t.alerts().await, vec![(t.office.to_string(), true)]);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn blocked_alert_clears_when_the_office_comes_back() {
        let t = Env::new().await;
        t.heartbeat(t.office, Duration::minutes(11)).await;
        t.ai(t.laptop, false, Duration::minutes(1)).await;
        assert_eq!(t.tick().await, Outcome::Blocked { raised: true });
        t.heartbeat(t.office, Duration::seconds(5)).await;
        assert_eq!(t.tick().await, Outcome::Idle);
        assert_eq!(t.alerts().await, vec![(t.office.to_string(), true)]);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn giveback_rules_and_flap_guard() {
        let t = Env::new().await;
        // The agents are on the laptop, placed 2 minutes ago. The office came back 1 minute ago.
        t.place_on_laptop(Duration::minutes(2)).await;
        t.online_for(t.office, Duration::minutes(1)).await;
        assert_eq!(t.tick().await, Outcome::Idle);

        // Online 3 minutes idle, but the placement is only 4 minutes old: the flap guard waits.
        t.online_for(t.office, Duration::minutes(3)).await;
        sqlx::query("UPDATE ss_agent_placements SET changed_at = $1")
            .bind(t0() - Duration::minutes(4))
            .execute(t.owner())
            .await
            .expect("age the placement");
        assert_eq!(t.tick().await, Outcome::Idle);

        // Placement 6 minutes old, office online 3 minutes and idle: give back, generation 3.
        sqlx::query("UPDATE ss_agent_placements SET changed_at = $1")
            .bind(t0() - Duration::minutes(6))
            .execute(t.owner())
            .await
            .expect("age the placement");
        assert_eq!(
            t.tick().await,
            Outcome::Moved {
                reason: Reason::Giveback,
                agents: 7
            }
        );
        for agent in AGENTS {
            assert_eq!(
                placement::home_for(t.pool(), agent)
                    .await
                    .expect("home_for"),
                Some((t.office, 3)),
                "{agent}"
            );
        }
        let lines = t.activity("agents.gave_back").await;
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["to"], json!(t.office));
        assert_eq!(t.tick().await, Outcome::Idle);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn giveback_waits_for_a_running_job_but_only_ten_minutes() {
        let t = Env::new().await;
        t.place_on_laptop(Duration::minutes(30)).await;
        sqlx::query(
            "INSERT INTO ss_agent_jobs (agent_slug, job_type, origin_kind, origin_ref, dedupe_key, \
                 status, claimed_by_computer_id) \
             VALUES ('scout', 'noop', 'rule', 'x', 'k1', 'running', $1)",
        )
        .bind(t.office)
        .execute(t.owner())
        .await
        .expect("a running job");
        t.online_for(t.office, Duration::minutes(3)).await;
        assert_eq!(t.tick().await, Outcome::Idle);
        t.online_for(t.office, Duration::minutes(10)).await;
        assert!(matches!(
            t.tick().await,
            Outcome::Moved {
                reason: Reason::Giveback,
                ..
            }
        ));
    }

    // ---- the heartbeat reply -------------------------------------------------------------

    /// The computer routes behind a stand-in sign-in (the device key in a header), as the other
    /// Signal Story tests do it.
    fn router(pool: &PgPool) -> Router {
        async fn sign_in(State(pool): State<PgPool>, mut request: Request, next: Next) -> Response {
            let device = request
                .headers()
                .get("x-test-device")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            if let Some(device) = device {
                if let Ok(Some(admin)) =
                    crate::ss::permission::load_current_admin(&pool, &device).await
                {
                    request.extensions_mut().insert(admin);
                }
            }
            next.run(request).await
        }
        crate::ss::computers::router(pool.clone())
            .layer(middleware::from_fn_with_state(pool.clone(), sign_in))
    }

    async fn beat(env: &Env, computer: Uuid, admin: &TestAdmin) -> Value {
        let body = json!({
            "appVersion": "0.1.0",
            "buildsFolder": "~/SignalStory/builds",
            "buildsFolderBytes": 10,
        })
        .to_string();
        let request = Request::builder()
            .method(Method::POST)
            .uri(format!("/api/ss/computers/{computer}/heartbeat"))
            .header("x-test-device", &admin.device)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a request");
        let response = router(env.pool())
            .oneshot(request)
            .await
            .expect("the router answers");
        assert_eq!(response.status().as_u16(), 200);
        let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
        serde_json::from_slice(&bytes).expect("json")
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn heartbeat_reply_only_this_computer() {
        let t = Env::new().await;
        // Before any move the office holds all seven at generation 1 and the laptop holds none.
        let office = beat(&t, t.office, &t.office_admin).await;
        assert_eq!(office["placements"].as_array().expect("a list").len(), 7);
        let laptop = beat(&t, t.laptop, &t.laptop_admin).await;
        assert_eq!(laptop["placements"], json!([]));
        // The first entry is in the Computer board's order and has the four fields.
        let first = &office["placements"][0];
        assert_eq!(first["agent"], "scout");
        assert_eq!(first["generation"], 1);
        assert_eq!(first["run"], true);
        assert!(first["leaseUntil"].is_string());

        // After a takeover the laptop lists all seven at generation 2 and the office none.
        t.place_on_laptop(Duration::minutes(1)).await;
        let laptop = beat(&t, t.laptop, &t.laptop_admin).await;
        let list = laptop["placements"].as_array().expect("a list");
        assert_eq!(list.len(), 7);
        assert!(list.iter().all(|p| p["generation"] == 2));
        assert_eq!(
            beat(&t, t.office, &t.office_admin).await["placements"],
            json!([])
        );

        // An agent that is off is still listed (it stays placed) with run false.
        sqlx::query("UPDATE ss_agents SET status = 'off' WHERE slug = 'scout'")
            .execute(t.owner())
            .await
            .expect("turn an agent off");
        let laptop = beat(&t, t.laptop, &t.laptop_admin).await;
        let scout = laptop["placements"]
            .as_array()
            .expect("a list")
            .iter()
            .find(|p| p["agent"] == "scout")
            .expect("scout is listed")
            .clone();
        assert_eq!(scout["run"], false);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn lease_is_three_beats() {
        let t = Env::new().await;
        let before = Utc::now();
        let reply = beat(&t, t.office, &t.office_admin).await;
        let after = Utc::now();
        let lease: DateTime<Utc> = reply["placements"][0]["leaseUntil"]
            .as_str()
            .expect("a lease")
            .parse()
            .expect("a time");
        // 3 beats of 30 seconds: 90 seconds (the reply is cut to whole seconds).
        assert!(
            lease >= before + Duration::seconds(89),
            "{lease} vs {before}"
        );
        assert!(lease <= after + Duration::seconds(90), "{lease} vs {after}");

        // The two settings move it: 5 beats of 10 seconds is 50 seconds.
        t.set_setting("computers.lease_beats", 5).await;
        t.set_setting("computers.heartbeat_seconds", 10).await;
        let before = Utc::now();
        let reply = beat(&t, t.office, &t.office_admin).await;
        let lease: DateTime<Utc> = reply["placements"][0]["leaseUntil"]
            .as_str()
            .expect("a lease")
            .parse()
            .expect("a time");
        assert!(lease >= before + Duration::seconds(49));
        assert!(lease <= Utc::now() + Duration::seconds(50));
        assert_eq!(reply["heartbeatSeconds"], 10);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn heartbeat_notes_presence_and_restarts_after_a_gap() {
        let t = Env::new().await;
        sqlx::query("DELETE FROM ss_computer_presence WHERE computer_id = $1")
            .bind(t.office)
            .execute(t.owner())
            .await
            .expect("clear presence");
        beat(&t, t.office, &t.office_admin).await;
        let (since_a, seen_a): (DateTime<Utc>, DateTime<Utc>) = sqlx::query_as(
            "SELECT online_since, seen_at FROM ss_computer_presence WHERE computer_id = $1",
        )
        .bind(t.office)
        .fetch_one(t.owner())
        .await
        .expect("presence");
        assert_eq!(since_a, seen_a);

        // A second beat within three beats keeps "online since".
        sqlx::query(
            "UPDATE ss_computer_presence SET online_since = now() - interval '5 minutes', \
                 seen_at = now() - interval '30 seconds' WHERE computer_id = $1",
        )
        .bind(t.office)
        .execute(t.owner())
        .await
        .expect("age presence");
        beat(&t, t.office, &t.office_admin).await;
        let kept: bool = sqlx::query_scalar(
            "SELECT online_since < now() - interval '4 minutes' \
             FROM ss_computer_presence WHERE computer_id = $1",
        )
        .bind(t.office)
        .fetch_one(t.owner())
        .await
        .expect("presence");
        assert!(kept);

        // After a gap longer than three beats it starts again.
        sqlx::query(
            "UPDATE ss_computer_presence SET online_since = now() - interval '5 minutes', \
                 seen_at = now() - interval '100 seconds' WHERE computer_id = $1",
        )
        .bind(t.office)
        .execute(t.owner())
        .await
        .expect("age presence");
        beat(&t, t.office, &t.office_admin).await;
        let restarted: bool = sqlx::query_scalar(
            "SELECT online_since > now() - interval '1 minute' \
             FROM ss_computer_presence WHERE computer_id = $1",
        )
        .bind(t.office)
        .fetch_one(t.owner())
        .await
        .expect("presence");
        assert!(restarted);
    }

    // ---- the fence -----------------------------------------------------------------------

    #[derive(Deserialize)]
    struct Claim {
        agent: String,
        computer: Uuid,
        generation: i64,
    }

    /// Stand-ins for the claim and result routes the queue hooks task will write: each asks the
    /// fence before it does anything else, and answers its error unchanged.
    async fn guarded(pool: PgPool, Json(c): Json<Claim>) -> Response {
        match check_fence(&pool, &c.agent, c.computer, c.generation).await {
            Ok(()) => Json(json!({"ok": true})).into_response(),
            Err(e) => {
                let e: ApiError = e.into();
                (
                    e.status,
                    Json(json!({"error": e.code, "message": e.message})),
                )
                    .into_response()
            }
        }
    }

    async fn call(
        pool: &PgPool,
        route: &str,
        agent: &str,
        computer: Uuid,
        generation: i64,
    ) -> (u16, Value) {
        let app = Router::new()
            .route(
                "/claim",
                post({
                    let pool = pool.clone();
                    move |body| guarded(pool.clone(), body)
                }),
            )
            .route(
                "/result",
                post({
                    let pool = pool.clone();
                    move |body| guarded(pool.clone(), body)
                }),
            );
        let request = Request::builder()
            .method(Method::POST)
            .uri(route)
            .header("content-type", "application/json")
            .body(Body::from(
                json!({"agent": agent, "computer": computer, "generation": generation}).to_string(),
            ))
            .expect("a request");
        let response = app.oneshot(request).await.expect("answer");
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), 1 << 20).await.expect("body");
        (status, serde_json::from_slice(&bytes).expect("json"))
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn stale_generation_claim_and_result_409() {
        let t = Env::new().await;
        let pool = t.pool();
        for route in ["/claim", "/result"] {
            // Before any move: the office at generation 1 is the placed one.
            assert_eq!(call(pool, route, "scout", t.office, 1).await.0, 200);
            assert_eq!(call(pool, route, "scout", t.office, 2).await.0, 409);
            assert_eq!(call(pool, route, "scout", t.laptop, 1).await.0, 409);
        }
        // Takeover: the office never noticed and still presents generation 1.
        t.heartbeat(t.office, Duration::minutes(11)).await;
        assert!(matches!(t.tick().await, Outcome::Moved { .. }));
        for route in ["/claim", "/result"] {
            let (status, body) = call(pool, route, "scout", t.office, 1).await;
            assert_eq!(
                (status, body["error"].as_str()),
                (409, Some("stale_generation"))
            );
            assert_eq!(call(pool, route, "scout", t.laptop, 2).await.0, 200);
            // The laptop with the old generation, and the office with the new one, are refused.
            assert_eq!(call(pool, route, "scout", t.laptop, 1).await.0, 409);
            assert_eq!(call(pool, route, "scout", t.office, 2).await.0, 409);
        }
        // Give-back: now the laptop is the stale one.
        t.heartbeat(t.office, Duration::seconds(5)).await;
        t.online_for(t.office, Duration::minutes(3)).await;
        sqlx::query("UPDATE ss_agent_placements SET changed_at = $1")
            .bind(t0() - Duration::minutes(6))
            .execute(t.owner())
            .await
            .expect("age the placement");
        assert!(matches!(t.tick().await, Outcome::Moved { .. }));
        for route in ["/claim", "/result"] {
            assert_eq!(call(pool, route, "scout", t.laptop, 2).await.0, 409);
            assert_eq!(call(pool, route, "scout", t.office, 3).await.0, 200);
            assert_eq!(call(pool, route, "scout", t.office, 1).await.0, 409);
        }
        // The error type behind the 409.
        assert!(matches!(
            check_fence(pool, "scout", t.laptop, 2).await,
            Err(FenceError::Stale)
        ));
    }

    // ---- the tick ------------------------------------------------------------------------

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn two_ticks_one_change() {
        let t = Env::new().await;
        t.heartbeat(t.office, Duration::minutes(11)).await;

        // Another relay machine is inside its tick: this one sees the lock held and does nothing.
        let mut other = t.owner().begin().await.expect("begin");
        sqlx::query("SELECT pg_advisory_xact_lock(hashtext('ss_takeover'))")
            .execute(&mut *other)
            .await
            .expect("hold the lock");
        assert_eq!(t.tick().await, Outcome::Skipped);
        assert!(t.rows().await.is_empty());
        other.rollback().await.expect("release");

        // Two machines at the same moment: one change, seven rows, one activity line.
        let clock = FixedClock(t0());
        let (a, b) = tokio::join!(tick(t.pool(), &clock), tick(t.pool(), &clock));
        let outcomes = [a.expect("tick a"), b.expect("tick b")];
        let moved = outcomes
            .iter()
            .filter(|o| matches!(o, Outcome::Moved { .. }))
            .count();
        assert_eq!(moved, 1, "{outcomes:?}");
        assert!(outcomes
            .iter()
            .all(|o| matches!(o, Outcome::Moved { .. } | Outcome::Skipped | Outcome::Idle)));
        assert_eq!(t.rows().await.len(), 7);
        assert_eq!(t.activity("agents.took_over").await.len(), 1);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn off_agent_not_moved() {
        let t = Env::new().await;
        sqlx::query("UPDATE ss_agents SET status = 'off' WHERE slug = 'scout'")
            .execute(t.owner())
            .await
            .expect("turn scout off");
        t.heartbeat(t.office, Duration::minutes(11)).await;
        assert_eq!(
            t.tick().await,
            Outcome::Moved {
                reason: Reason::Takeover,
                agents: 6
            }
        );
        assert!(t.rows().await.iter().all(|(a, ..)| a != "scout"));
        assert_eq!(
            placement::home_for(t.pool(), "scout")
                .await
                .expect("home_for"),
            Some((t.office, 1))
        );
        assert_eq!(
            placement::home_for(t.pool(), "designer")
                .await
                .expect("home_for"),
            Some((t.laptop, 2))
        );

        // Switched back on, scout joins the others on the laptop (its own next generation).
        sqlx::query("UPDATE ss_agents SET status = 'idle' WHERE slug = 'scout'")
            .execute(t.owner())
            .await
            .expect("turn scout on");
        assert!(matches!(t.tick().await, Outcome::Moved { agents: 1, .. }));
        assert_eq!(
            placement::home_for(t.pool(), "scout")
                .await
                .expect("home_for"),
            Some((t.laptop, 2))
        );
        // Nothing moved between computers for the catch-up, so it is not a takeover: still one
        // `agents.took_over` line (the real one), and the placement row is there.
        assert_eq!(t.activity("agents.took_over").await.len(), 1);
        assert_eq!(t.activity("agents.gave_back").await.len(), 0);
        assert_eq!(t.rows().await.len(), 7);
    }

    /// Counts the statements sqlx logs while it is installed, and keeps their text.
    #[derive(Clone, Default)]
    struct Statements(Arc<std::sync::Mutex<Vec<String>>>);

    /// The text of one logged statement: sqlx puts it in `db.statement`, and the short `summary`
    /// is the fallback for statements it logs without the full text (the commit, for one).
    #[derive(Default)]
    struct Text {
        statement: String,
        summary: String,
    }

    impl Text {
        fn into_text(self) -> String {
            if self.statement.is_empty() {
                self.summary
            } else {
                self.statement
            }
        }
    }

    impl tracing::field::Visit for Text {
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            match field.name() {
                "db.statement" => self.statement = value.to_owned(),
                "summary" => self.summary = value.to_owned(),
                _ => {}
            }
        }
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            match field.name() {
                "db.statement" => self.statement = format!("{value:?}"),
                "summary" => self.summary = format!("{value:?}"),
                _ => {}
            }
        }
    }

    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Statements {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _: tracing_subscriber::layer::Context<'_, S>,
        ) {
            if event.metadata().target() == "sqlx::query" {
                let mut text = Text::default();
                event.record(&mut text);
                self.0.lock().expect("lock").push(text.into_text());
            }
        }
    }

    /// The computer's own clock cannot keep an AI test fresh for ever: a test time ahead of the
    /// server's is stored as stated, and placement clamps it to now within the clock-ahead
    /// tolerance (beyond that tolerance it is refused: the next test).
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn a_future_dated_ai_test_is_stored_as_stated_and_clamped_on_read() {
        let t = Env::new().await;
        let future = (Utc::now() + Duration::days(30)).to_rfc3339();
        let body = json!({
            "appVersion": "0.1.0",
            "buildsFolder": "~/SignalStory/builds",
            "buildsFolderBytes": 10,
            "ai": {
                "runner": "claude_code", "signedIn": true, "testOk": true,
                "checkedAt": future, "detail": "ok",
            },
        })
        .to_string();
        let request = Request::builder()
            .method(Method::POST)
            .uri(format!("/api/ss/computers/{}/heartbeat", t.laptop))
            .header("x-test-device", &t.laptop_admin.device)
            .header("content-type", "application/json")
            .body(Body::from(body))
            .expect("a request");
        let response = router(t.pool()).oneshot(request).await.expect("answer");
        assert_eq!(response.status().as_u16(), 200);
        let stored_in_the_future: bool = sqlx::query_scalar(
            "SELECT checked_at > now() FROM ss_computer_ai_status WHERE computer_id = $1",
        )
        .bind(t.laptop)
        .fetch_one(t.owner())
        .await
        .expect("read the AI status");
        assert!(
            stored_in_the_future,
            "a future-dated test is stored as the computer stated it; readers clamp it"
        );

        // A future-dated row within the tolerance is clamped when read: it counts as run
        // at the tick's time, not later.
        sqlx::query("UPDATE ss_computer_ai_status SET checked_at = $2 WHERE computer_id = $1")
            .bind(t.laptop)
            .bind(t0() + Duration::seconds(299))
            .execute(t.owner())
            .await
            .expect("future-date the row");
        let at: Option<DateTime<Utc>> = {
            let doc: sqlx::types::Json<Value> = sqlx::query_scalar(placement::STATE_SQL)
                .bind(t0())
                .bind(vec!["computers.takeover_minutes".to_owned()])
                .bind(30_i64)
                .bind(3600_i64)
                .bind(crate::ss::connections::ai_account::CLOCK_AHEAD_SECONDS as i64)
                .fetch_one(t.owner())
                .await
                .expect("read the state");
            doc.0["computers"]
                .as_array()
                .expect("computers")
                .iter()
                .find(|c| c["id"] == json!(t.laptop))
                .and_then(|c| c["ai_ok_at"].as_str())
                .map(|text| text.parse().expect("a time"))
        };
        assert_eq!(at, Some(t0()), "the read clamps the test time to now");
    }

    /// A report dated 30 days ahead is not a takeover candidate, even at a tick one second
    /// past the freshness window: without the placement refusal, `LEAST(checked_at, tick)`
    /// would equal the tick at every tick and keep the computer "just tested" until the
    /// stated date passes. The state read is asserted directly (not only the tick outcome)
    /// so removing the SQL condition fails this test even though the pure rules also refuse.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn a_report_dated_30_days_ahead_is_not_a_takeover_candidate() {
        let t = Env::new().await;
        // One second past the 60 minute freshness window.
        let tick_at = t0() + Duration::seconds(3601);
        // The office (home and placed) last beat 11 minutes before the tick: silent.
        sqlx::query("UPDATE ss_computers SET last_heartbeat_at = $2 WHERE id = $1")
            .bind(t.office)
            .bind(tick_at - Duration::minutes(11))
            .execute(t.owner())
            .await
            .expect("silence the office");
        // The laptop beat 5 seconds before the tick and has been online for an hour.
        sqlx::query("UPDATE ss_computers SET last_heartbeat_at = $2 WHERE id = $1")
            .bind(t.laptop)
            .bind(tick_at - Duration::seconds(5))
            .execute(t.owner())
            .await
            .expect("beat the laptop");
        sqlx::query(
            "INSERT INTO ss_computer_presence (computer_id, seen_at, online_since) \
             VALUES ($1, $2, $3) \
             ON CONFLICT (computer_id) DO UPDATE \
                SET seen_at = EXCLUDED.seen_at, online_since = EXCLUDED.online_since",
        )
        .bind(t.laptop)
        .bind(tick_at)
        .bind(tick_at - Duration::hours(1))
        .execute(t.owner())
        .await
        .expect("set the laptop presence");
        // The laptop's passing report is dated 30 days ahead of t0 (a wrong clock).
        sqlx::query(
            "UPDATE ss_computer_ai_status SET checked_at = $2, test_ok = true, \
                detail = 'ok' WHERE computer_id = $1",
        )
        .bind(t.laptop)
        .bind(t0() + Duration::days(30))
        .execute(t.owner())
        .await
        .expect("future-date the laptop report");

        // Placement must not list the laptop as a candidate at this tick.
        let in_state: bool = {
            let doc: sqlx::types::Json<Value> = sqlx::query_scalar(placement::STATE_SQL)
                .bind(tick_at)
                .bind(vec!["computers.takeover_minutes".to_owned()])
                .bind(30_i64)
                .bind(3600_i64)
                .bind(crate::ss::connections::ai_account::CLOCK_AHEAD_SECONDS as i64)
                .fetch_one(t.owner())
                .await
                .expect("read the state");
            doc.0["computers"]
                .as_array()
                .expect("computers")
                .iter()
                .any(|c| c["id"] == json!(t.laptop))
        };
        assert!(
            !in_state,
            "a report dated 30 days ahead must not make the laptop a takeover candidate"
        );

        // And the tick moves nothing: nobody is ready, so it raises the blocked alert.
        assert_eq!(
            tick(t.pool(), &FixedClock(tick_at))
                .await
                .expect("the tick runs"),
            Outcome::Blocked { raised: true }
        );
        assert!(t.rows().await.is_empty(), "nothing moves");
    }

    /// The laptop that holds the agents goes silent while the office is back online but not yet
    /// ready to take them: no standby, no alert (it would raise and clear itself).
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn no_blocked_alert_while_the_office_is_coming_back() {
        let t = Env::new().await;
        t.place_on_laptop(Duration::minutes(30)).await;
        t.heartbeat(t.laptop, Duration::minutes(11)).await;
        t.ai(t.laptop, false, Duration::minutes(1)).await;
        // The office is online but has been back only one minute.
        t.online_for(t.office, Duration::minutes(1)).await;
        assert_eq!(t.tick().await, Outcome::Idle);
        assert_eq!(t.tick().await, Outcome::Idle);
        assert!(t.alerts().await.is_empty(), "no alert may be raised");
        // Two minutes in, it takes the agents back.
        t.online_for(t.office, Duration::minutes(3)).await;
        assert!(matches!(
            t.tick().await,
            Outcome::Moved {
                reason: Reason::Giveback,
                ..
            }
        ));
        assert!(t.alerts().await.is_empty());
        // With the office really offline and no standby, the alert is still raised.
        sqlx::query("DELETE FROM ss_agent_placements")
            .execute(t.owner())
            .await
            .expect("reset");
        t.heartbeat(t.office, Duration::minutes(11)).await;
        assert_eq!(t.tick().await, Outcome::Blocked { raised: true });
    }

    /// Start counting the statements sqlx logs on this thread.
    fn count_statements() -> (Statements, tracing::subscriber::DefaultGuard) {
        use tracing_subscriber::layer::SubscriberExt;
        let counter = Statements::default();
        let guard =
            tracing::subscriber::set_default(tracing_subscriber::registry().with(counter.clone()));
        (counter, guard)
    }

    /// The true number of statements a tick sends, nothing subtracted: the advisory lock, the
    /// state read, the write, the shared activity writer (its chain lock, the chain head and the
    /// insert) and the commit, as sqlx logs them (the commit and the activity writer's lock are
    /// logged with no statement text).
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn tick_statement_totals() {
        let t = Env::new().await;

        // A quiet tick: lock, read, commit.
        let (counter, guard) = count_statements();
        assert_eq!(t.tick().await, Outcome::Idle);
        drop(guard);
        let quiet = counter.0.lock().expect("lock").clone();
        assert_eq!(quiet.len(), 3, "{quiet:?}");
        // The lock is its own first statement and the read, with a newer snapshot, is the second.
        assert!(quiet[0].contains("pg_try_advisory_xact_lock"), "{quiet:?}");
        assert!(!quiet[0].contains("json_build_object"), "{quiet:?}");
        assert!(quiet[1].contains("json_build_object"), "{quiet:?}");
        assert!(!quiet[1].contains("pg_try_advisory"), "{quiet:?}");

        // A tick that moves: lock, read, write, the activity writer's three, commit.
        t.heartbeat(t.office, Duration::minutes(11)).await;
        let (counter, guard) = count_statements();
        assert!(matches!(t.tick().await, Outcome::Moved { .. }));
        drop(guard);
        let moving = counter.0.lock().expect("lock").clone();
        assert_eq!(moving.len(), 7, "{moving:?}");
        assert!(
            moving[2].contains("INSERT INTO ss_agent_placements"),
            "{moving:?}"
        );
        assert!(moving[5].contains("INSERT INTO audit_log"), "{moving:?}");

        // A tick that raises the alert: lock, read, raise, commit. The next one: 3.
        t.ai(t.laptop, false, Duration::minutes(1)).await;
        sqlx::query("DELETE FROM ss_agent_placements")
            .execute(t.owner())
            .await
            .expect("reset");
        let (counter, guard) = count_statements();
        assert_eq!(t.tick().await, Outcome::Blocked { raised: true });
        drop(guard);
        assert_eq!(counter.0.lock().expect("lock").len(), 4);
        let (counter, guard) = count_statements();
        assert_eq!(t.tick().await, Outcome::Blocked { raised: false });
        drop(guard);
        assert_eq!(counter.0.lock().expect("lock").len(), 3);

        // The counter really counts: a plain query is seen.
        let (counter, guard) = count_statements();
        let _ = placement::home_for(t.pool(), "scout").await;
        drop(guard);
        assert_eq!(counter.0.lock().expect("lock").len(), 1);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn placements_cannot_be_edited_or_deleted_by_the_app_role() {
        let t = Env::new().await;
        t.place_on_laptop(Duration::minutes(1)).await;
        for sql in [
            "UPDATE ss_agent_placements SET reason = 'giveback'",
            "DELETE FROM ss_agent_placements",
            "TRUNCATE ss_agent_placements",
            "DELETE FROM ss_computer_presence",
        ] {
            let refused = sqlx::query(sql).execute(t.pool()).await;
            assert!(refused.is_err(), "{sql} must be refused for the app role");
        }
        assert_eq!(t.rows().await.len(), 7);
    }

    // ---- speed at ten times the expected size ---------------------------------------------

    /// The execution time in milliseconds out of an EXPLAIN ANALYZE plan.
    fn execution_ms(plan: &[String]) -> f64 {
        plan.iter()
            .find_map(|l| l.strip_prefix("Execution Time: "))
            .and_then(|l| l.strip_suffix(" ms"))
            .and_then(|l| l.parse::<f64>().ok())
            .expect("an execution time")
    }

    /// The takeover statements at ten times the size this install is expected to reach: 2,000
    /// computers, 1,000,000 jobs (20 of them claimed or running), 35,000 placement rows (5,000
    /// moves of seven agents) and 20,000 cleared alerts. Prints the measured times (run with
    /// `--nocapture`); each must stay far under the one second a user call may take.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn takeover_statements_at_ten_times_size() {
        let t = Env::new().await;
        sqlx::query(
            "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform) \
             SELECT 'e' || lpad(to_hex(g), 63, '0'), $1, 'Seed ' || g, 'macos' \
             FROM generate_series(1, 2000) g",
        )
        .bind(t.office_admin.id)
        .execute(t.owner())
        .await
        .expect("seed devices");
        sqlx::query(
            "INSERT INTO ss_computers (device_pubkey, name, platform, app_version, linked_by, \
                 last_heartbeat_at, created_at) \
             SELECT 'e' || lpad(to_hex(g), 63, '0'), 'Seed ' || g, 'macos', '0.1.0', $1, \
                    $2 - (g % 40) * interval '5 seconds', $2 - g * interval '1 minute' \
             FROM generate_series(1, 2000) g",
        )
        .bind(t.office_admin.id)
        .bind(t0())
        .execute(t.owner())
        .await
        .expect("seed computers");
        sqlx::query(
            "INSERT INTO ss_computer_ai_status (computer_id, runner, signed_in, test_ok, checked_at, detail) \
             SELECT id, 'claude_code', true, true, $1 - (random() * 3000) * interval '1 second', 'ok' \
             FROM ss_computers WHERE name LIKE 'Seed %'",
        )
        .bind(t0())
        .execute(t.owner())
        .await
        .expect("seed ai status");
        sqlx::query(
            "INSERT INTO ss_computer_presence (computer_id, seen_at, online_since) \
             SELECT id, last_heartbeat_at, last_heartbeat_at - interval '1 hour' \
             FROM ss_computers WHERE name LIKE 'Seed %'",
        )
        .execute(t.owner())
        .await
        .expect("seed presence");
        sqlx::query(
            "INSERT INTO ss_agent_jobs (agent_slug, job_type, origin_kind, origin_ref, dedupe_key, status, \
                 claimed_by_computer_id, created_at) \
             SELECT (ARRAY['scout','designer','publisher','messenger','support','success','bookkeeper'])[1 + g % 7], \
                    'noop', 'rule', 'seed', 'seed-' || g, \
                    CASE WHEN g <= 20 THEN 'running' ELSE 'done' END, \
                    CASE WHEN g <= 20 THEN $1 END, now() - g * interval '1 second' \
             FROM generate_series(1, 1000000) g",
        )
        .bind(t.office)
        .execute(t.owner())
        .await
        .expect("seed jobs");
        sqlx::query(
            "INSERT INTO ss_agent_placements (agent, generation, computer_id, lease_until, reason, changed_at) \
             SELECT a.slug, g, CASE WHEN g % 2 = 0 THEN $1::uuid ELSE $2::uuid END, now(), \
                    CASE WHEN g % 2 = 0 THEN 'takeover' ELSE 'giveback' END, \
                    now() - (5001 - g) * interval '1 hour' \
             FROM ss_agents a, generate_series(2, 5001) g",
        )
        .bind(t.laptop)
        .bind(t.office)
        .execute(t.owner())
        .await
        .expect("seed placements");
        sqlx::query(
            "INSERT INTO ss_alerts (kind, target, created_at, cleared_at) \
             SELECT 'takeover_blocked', 'seed-' || g, now(), now() FROM generate_series(1, 20000) g",
        )
        .execute(t.owner())
        .await
        .expect("seed alerts");
        sqlx::raw_sql("ANALYZE")
            .execute(t.owner())
            .await
            .expect("analyze");

        let keys: Vec<String> = placement::SETTING_KEYS
            .iter()
            .map(|k| (*k).to_owned())
            .collect();
        let plan: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {}",
            placement::STATE_SQL
        )))
        .bind(t0())
        .bind(keys)
        .bind(30_i64)
        .bind(3600_i64)
        .bind(crate::ss::connections::ai_account::CLOCK_AHEAD_SECONDS as i64)
        .fetch_all(t.owner())
        .await
        .expect("explain the state read");
        let state_ms = execution_ms(&plan);
        println!("takeover state read: {state_ms} ms\n{}", plan.join("\n"));

        let plan: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {}",
            placement::PRESENCE_SQL
        )))
        .bind(t.laptop)
        .bind(90_i64)
        .fetch_all(t.owner())
        .await
        .expect("explain the presence upsert");
        let presence_ms = execution_ms(&plan);
        println!(
            "heartbeat presence upsert: {presence_ms} ms\n{}",
            plan.join("\n")
        );

        let plan: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "EXPLAIN (ANALYZE, BUFFERS) {}",
            placement::REPLY_SQL
        )))
        .bind(t.laptop)
        .bind(30_i64)
        .bind(3_i64)
        .bind(placement::agent_order())
        .fetch_all(t.owner())
        .await
        .expect("explain the heartbeat reply");
        let reply_ms = execution_ms(&plan);
        println!("heartbeat reply: {reply_ms} ms\n{}", plan.join("\n"));

        // The whole tick as the worker runs it (read, decide, nothing to write), wall clock.
        let started = std::time::Instant::now();
        let outcome = t.tick().await;
        let tick_ms = started.elapsed().as_secs_f64() * 1000.0;
        println!("whole tick ({outcome:?}): {tick_ms} ms");
        let started = std::time::Instant::now();
        let home = placement::home_for(t.pool(), "scout")
            .await
            .expect("home_for");
        println!(
            "home_for: {} ms ({home:?})",
            started.elapsed().as_secs_f64() * 1000.0
        );

        let time_bar = crate::ss::perf_bar::time_bar_ms(250.0);
        assert!(
            state_ms < time_bar,
            "state read took {state_ms} ms (bar {time_bar} ms)"
        );
        let time_bar = crate::ss::perf_bar::time_bar_ms(50.0);
        assert!(
            presence_ms < time_bar,
            "presence upsert took {presence_ms} ms (bar {time_bar} ms)"
        );
        let time_bar = crate::ss::perf_bar::time_bar_ms(50.0);
        assert!(
            reply_ms < time_bar,
            "heartbeat reply took {reply_ms} ms (bar {time_bar} ms)"
        );
        let time_bar = crate::ss::perf_bar::time_bar_ms(1000.0);
        assert!(
            tick_ms < time_bar,
            "the tick took {tick_ms} ms (bar {time_bar} ms)"
        );
    }
}
