//! Postgres-backed proofs for the Phase 6 stand-in engine (P6-T24), against a fake port.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only` (the module name contains `postgres_tests`).
//!
//! Dates: 2026-12-10 is a Thursday, so 06:00 UTC is 08:00 in Johannesburg. 2026-12-13 is a Sunday,
//! so 18:00 UTC is 20:00 there.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use buzz_core::ss::clock::Clock;
use buzz_core::ss::roles::Role;
use chrono::{DateTime, Duration, NaiveDate, Utc};
use serde_json::{json, Value};
use sqlx::PgConnection;
use ss_p6_rules::standin::Category;
use uuid::Uuid;

use super::standin::{
    step, tick, ApproveOutcome, ApproveRequest, ListSnapshot, Next, OpenApproval, PostsSnapshot,
    StandInPort, Streak, TickError, TickReport,
};
use super::Wiring;
use crate::ss::activity::Actor;
use crate::ss::settings;
use crate::ss::test_support::{TestAdmin, TestApp, TestResponse};

fn at(text: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(text)
        .expect("a time")
        .with_timezone(&Utc)
}

struct FixedClock(Mutex<DateTime<Utc>>);

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().expect("clock")
    }
}

#[derive(Default)]
struct PortState {
    list: Option<(NaiveDate, ListSnapshot)>,
    posts: Vec<(NaiveDate, PostsSnapshot)>,
    open: Vec<OpenApproval>,
    approvals_made: Vec<Uuid>,
    fail_next_approve: bool,
    /// Every read of open approvals fails (a port that is down).
    fail_open: bool,
    /// How many approvals `open_approvals` returns at most (the real port's cap).
    open_limit: usize,
    /// How many times the list, and the posts, were read.
    list_reads: usize,
    posts_reads: usize,
    /// Run once, at the next `approve_as_system`, before it decides: a person approving in between.
    person_first: Option<Uuid>,
}

/// Stands in for the phases that own the list, the posts and the approvals. Deciding is atomic
/// under one lock, like the conditional update the real adapter makes.
#[derive(Clone, Default)]
struct FakePort(Arc<Mutex<PortState>>);

impl FakePort {
    fn new() -> Self {
        let port = Self::default();
        port.0.lock().unwrap().open_limit = 500;
        port
    }

    fn list_reads(&self) -> usize {
        self.0.lock().unwrap().list_reads
    }

    fn posts_reads(&self) -> usize {
        self.0.lock().unwrap().posts_reads
    }

    fn set_open_limit(&self, limit: usize) {
        self.0.lock().unwrap().open_limit = limit;
    }

    fn fail_open(&self, on: bool) {
        self.0.lock().unwrap().fail_open = on;
    }

    /// A person approves `id` between the tick reading the state and deciding.
    fn person_approves_during_the_next_tick(&self, id: Uuid) {
        self.0.lock().unwrap().person_first = Some(id);
    }

    fn approvals_made(&self) -> usize {
        self.0.lock().unwrap().approvals_made.len()
    }

    fn put_list(&self, date: &str, snapshot: ListSnapshot) {
        self.0.lock().unwrap().list = Some((date.parse().unwrap(), snapshot));
    }

    fn put_posts(&self, due_on: &str, snapshot: PostsSnapshot) {
        self.0
            .lock()
            .unwrap()
            .posts
            .push((due_on.parse().unwrap(), snapshot));
    }

    fn edit_list(&self, when: DateTime<Utc>) {
        if let Some((_, snap)) = self.0.lock().unwrap().list.as_mut() {
            snap.admin_edit_at = Some(when);
        }
    }

    fn open(&self, kind: &str, category: Category, opened_at: DateTime<Utc>) -> Uuid {
        let id = Uuid::new_v4();
        self.0.lock().unwrap().open.push(OpenApproval {
            id,
            kind: kind.to_owned(),
            category,
            opened_at,
        });
        id
    }

    /// A person approves an approval: 200 the first time, 409 after.
    fn person_approves(&self, id: Uuid) -> u16 {
        let mut state = self.0.lock().unwrap();
        if state.approvals_made.contains(&id) {
            return 409;
        }
        state.approvals_made.push(id);
        state.open.retain(|a| a.id != id);
        for (_, snap) in state.list.iter_mut() {
            if snap.approval_id == id {
                snap.approved = true;
            }
        }
        for (_, snap) in state.posts.iter_mut() {
            if snap.approval_id == id {
                snap.approved = true;
            }
        }
        200
    }
}

#[async_trait]
impl StandInPort for FakePort {
    async fn open_approvals(
        &self,
        conn: &mut PgConnection,
        opened_before: DateTime<Utc>,
    ) -> anyhow::Result<Vec<OpenApproval>> {
        // The contract: leave out what is already handed over, then cap.
        let handed: Vec<Uuid> = sqlx::query_scalar("SELECT approval_id FROM ss_approval_stand_in")
            .fetch_all(&mut *conn)
            .await?;
        let state = self.0.lock().unwrap();
        if state.fail_open {
            anyhow::bail!("the approvals could not be read");
        }
        Ok(state
            .open
            .iter()
            .filter(|a| a.opened_at <= opened_before && !handed.contains(&a.id))
            .take(state.open_limit)
            .cloned()
            .collect())
    }

    async fn still_open(
        &self,
        _conn: &mut PgConnection,
        approval_ids: &[Uuid],
    ) -> anyhow::Result<Vec<Uuid>> {
        let state = self.0.lock().unwrap();
        Ok(approval_ids
            .iter()
            .copied()
            .filter(|id| state.open.iter().any(|a| a.id == *id))
            .collect())
    }

    async fn list_state(
        &self,
        _conn: &mut PgConnection,
        date: NaiveDate,
    ) -> anyhow::Result<Option<ListSnapshot>> {
        self.0.lock().unwrap().list_reads += 1;
        Ok(self
            .0
            .lock()
            .unwrap()
            .list
            .iter()
            .find(|(d, _)| *d == date)
            .map(|(_, s)| s.clone()))
    }

    async fn posts_state(
        &self,
        _conn: &mut PgConnection,
        due_on: NaiveDate,
    ) -> anyhow::Result<Option<PostsSnapshot>> {
        self.0.lock().unwrap().posts_reads += 1;
        Ok(self
            .0
            .lock()
            .unwrap()
            .posts
            .iter()
            .find(|(d, _)| *d == due_on)
            .map(|(_, s)| s.clone()))
    }

    async fn approve_as_system(
        &self,
        _conn: &mut PgConnection,
        request: ApproveRequest,
    ) -> anyhow::Result<ApproveOutcome> {
        let interleaved = self.0.lock().unwrap().person_first.take();
        if let Some(id) = interleaved {
            self.person_approves(id);
        }
        let mut state = self.0.lock().unwrap();
        if state.fail_next_approve {
            state.fail_next_approve = false;
            anyhow::bail!("the approval could not be made");
        }
        assert_eq!(request.reason, "stand_in_rule");
        if state.approvals_made.contains(&request.approval_id) {
            return Ok(ApproveOutcome::AlreadyDecided);
        }
        state.approvals_made.push(request.approval_id);
        for (_, snap) in state.list.iter_mut() {
            if snap.approval_id == request.approval_id {
                snap.approved = true;
            }
        }
        for (_, snap) in state.posts.iter_mut() {
            if snap.approval_id == request.approval_id {
                snap.approved = true;
            }
        }
        Ok(ApproveOutcome::Approved)
    }
}

struct S {
    app: TestApp,
    port: FakePort,
    clock: Arc<FixedClock>,
    list_approval: Uuid,
}

impl S {
    async fn with_clock(now: &str) -> Self {
        let port = FakePort::new();
        let app = TestApp::with_wiring(
            Wiring::system().with_standin_port(Arc::new(port.clone()) as Arc<dyn StandInPort>),
        )
        .await;
        let list_approval = Uuid::new_v4();
        port.put_list(
            "2026-12-10",
            ListSnapshot {
                approval_id: list_approval,
                approved: false,
                written_at: at("2026-12-09T14:00:00Z"),
                admin_edit_at: None,
                stop_list_change_at: None,
                client_change_at: None,
            },
        );
        Self {
            app,
            port,
            clock: Arc::new(FixedClock(Mutex::new(at(now)))),
            list_approval,
        }
    }

    fn set_clock(&self, now: &str) {
        *self.clock.0.lock().unwrap() = at(now);
    }

    async fn with_stand_in(self, role: Role) -> (Self, TestAdmin) {
        let naledi = self.app.admin(role).await;
        self.name_stand_in(&naledi).await;
        (self, naledi)
    }

    async fn name_stand_in(&self, who: &TestAdmin) {
        settings::set_in_tx(
            &self.app.db.app,
            "people.stand_in_admin_id",
            json!(who.id.to_string()),
            Actor::admin(self.app.owner_admin.id),
        )
        .await
        .expect("name the stand-in");
    }

    async fn tick(&self) -> TickReport {
        self.try_tick().await.expect("the tick")
    }

    async fn try_tick(&self) -> Result<TickReport, TickError> {
        tick(&self.app.db.app, &self.port, self.clock.as_ref()).await
    }

    /// A second relay machine: the same database and port, its own clock set to the same time.
    fn second_machine(&self) -> S2<'_> {
        S2 {
            s: self,
            clock: FixedClock(Mutex::new(*self.clock.0.lock().unwrap())),
        }
    }

    async fn run(&self, kind: &str) -> Option<String> {
        sqlx::query_scalar(
            "SELECT outcome FROM ss_stand_in_runs WHERE kind = $1 ORDER BY id DESC LIMIT 1",
        )
        .bind(kind)
        .fetch_optional(&self.app.db.owner)
        .await
        .unwrap()
    }

    async fn runs(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM ss_stand_in_runs")
            .fetch_one(&self.app.db.owner)
            .await
            .unwrap()
    }

    async fn handoffs(&self) -> Vec<(Uuid, Uuid)> {
        sqlx::query_as(
            "SELECT approval_id, stand_in_admin_id FROM ss_approval_stand_in ORDER BY handed_at",
        )
        .fetch_all(&self.app.db.owner)
        .await
        .unwrap()
    }

    async fn put_setting(&self, key: &str, value: Value) -> TestResponse {
        self.app
            .as_admin(&self.app.owner_admin)
            .put(&format!("/api/ss/settings/{key}"), json!({"value": value}))
            .await
    }
}

/// Guard: an untouched list goes at 08:00 exactly once, however many ticks and machines.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn untouched_list_goes_at_0800_exactly_once() {
    let (t, _naledi) = S::with_clock("2026-12-10T05:59:59Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    assert_eq!(t.tick().await.auto_approved, 0);
    assert_eq!(t.runs().await, 0, "before the deadline nothing is recorded");
    t.set_clock("2026-12-10T06:00:00Z");
    assert_eq!(t.tick().await.auto_approved, 1);
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, "standin.auto_approved");
    assert_eq!(line.actor_kind, "system");
    assert_eq!(
        line.details,
        json!({"kind": "daily_list", "dueOn": "2026-12-10", "reason": "stand_in_rule"})
    );
    assert_eq!(t.run("daily_list").await.as_deref(), Some("auto_approved"));
    assert_eq!(t.tick().await.auto_approved, 0);
    // Two machines tick at the same moment, after the day already has its run: neither approves.
    let other = t.second_machine();
    let (a, b) = tokio::join!(t.try_tick(), other.try_tick());
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(a.auto_approved + b.auto_approved, 0);
    assert_eq!(t.port.approvals_made(), 1);
    assert_eq!(t.runs().await, 1);
}

/// Guard: two ticks racing at the deadline make one approval, whether the advisory lock or the run
/// key stops the second.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn two_ticks_at_once_make_one_approval() {
    let (t, _naledi) = S::with_clock("2026-12-10T06:00:00Z")
        .await
        .with_stand_in(Role::Everything)
        .await;
    let (a, b) = tokio::join!(t.try_tick(), t.try_tick());
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!(a.auto_approved + b.auto_approved, 1);
    assert_eq!(t.port.approvals_made(), 1);
    assert_eq!(t.runs().await, 1);
}

/// Guard: while another machine holds the lock a tick does nothing at all.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_tick_does_nothing_while_another_machine_holds_the_lock() {
    let (t, _naledi) = S::with_clock("2026-12-10T06:00:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    let mut other = t.app.db.owner.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(hashtext('ss_standin'))")
        .execute(&mut *other)
        .await
        .unwrap();
    let report = t.tick().await;
    assert!(report.locked_out);
    assert_eq!(report.auto_approved, 0);
    assert_eq!(t.port.approvals_made(), 0);
    sqlx::query("SELECT pg_advisory_unlock(hashtext('ss_standin'))")
        .execute(&mut *other)
        .await
        .unwrap();
    drop(other);
    assert_eq!(t.tick().await.auto_approved, 1);
}

/// Guard: an admin and the rule at the same instant make one approval, and the admin sees 200 or 409.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn admin_approving_at_the_same_instant_wins_cleanly() {
    for _ in 0..5 {
        let (t, _naledi) = S::with_clock("2026-12-10T06:00:00Z")
            .await
            .with_stand_in(Role::RunTheDay)
            .await;
        let port = t.port.clone();
        let id = t.list_approval;
        let admin = tokio::task::spawn_blocking(move || port.person_approves(id));
        let report = t.try_tick().await.unwrap();
        let status = admin.await.unwrap();
        assert_eq!(t.port.approvals_made(), 1);
        assert!(status == 200 || status == 409, "{status}");
        // Exactly one of them made it.
        assert_eq!(
            (status == 200, report.auto_approved == 1),
            (status == 200, status != 200),
            "the admin and the rule cannot both win"
        );
    }
}

/// Guard: a list touched after it was written is held and says why.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn changed_list_is_held_and_says_why() {
    let (t, _naledi) = S::with_clock("2026-12-10T05:30:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    t.port.edit_list(at("2026-12-10T05:30:00Z"));
    t.set_clock("2026-12-10T06:00:00Z");
    let report = t.tick().await;
    assert_eq!((report.auto_approved, report.held), (0, 1));
    assert_eq!(t.run("daily_list").await.as_deref(), Some("held_changed"));
    assert_eq!(t.port.approvals_made(), 0);
    // A held run is final for that day: later ticks do not revisit it.
    assert_eq!(t.tick().await, TickReport::default());
    assert_eq!(t.runs().await, 1);
}

/// Guard: the owner's "Hold it" setting holds the list with its own reason.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_hold_setting_holds_the_list() {
    let (t, _naledi) = S::with_clock("2026-12-10T06:00:00Z")
        .await
        .with_stand_in(Role::Everything)
        .await;
    assert_eq!(
        t.put_setting("stand_in.daily_list_send", json!(false))
            .await
            .status(),
        200
    );
    t.tick().await;
    assert_eq!(t.run("daily_list").await.as_deref(), Some("held_setting"));
    assert_eq!(t.port.approvals_made(), 0);
}

/// Guard: money never goes to the stand-in, and with nobody named nothing is approved on its own.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn money_waits_and_nobody_named_means_hold() {
    let (t, naledi) = S::with_clock("2026-12-10T03:00:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    let now = at("2026-12-10T03:00:00Z");
    t.port
        .open("payout_run", Category::Money, now - Duration::days(10));
    let general = t
        .port
        .open("review_reply", Category::General, now - Duration::days(10));
    t.tick().await;
    let handed = t.handoffs().await;
    assert_eq!(
        handed,
        vec![(general, naledi.id)],
        "only the non-money approval is handed over"
    );

    let t = S::with_clock("2026-12-10T06:00:00Z").await; // nobody named
    t.port.open(
        "review_reply",
        Category::General,
        at("2026-11-01T00:00:00Z"),
    );
    t.tick().await;
    assert_eq!(
        t.run("daily_list").await.as_deref(),
        Some("held_no_stand_in")
    );
    assert!(
        t.handoffs().await.is_empty(),
        "nobody named, nothing handed over"
    );
    assert_eq!(t.port.approvals_made(), 0);
}

/// Guard: an approval is handed over only after the minutes setting, the owner can still decide it,
/// and it is handed over once.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn handoff_after_the_minutes_setting() {
    let (t, naledi) = S::with_clock("2026-12-10T03:00:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    assert_eq!(
        t.put_setting("people.stand_in_after_minutes", json!(120))
            .await
            .status(),
        200
    );
    let now = at("2026-12-10T03:00:00Z");
    let id = t.port.open(
        "review_reply",
        Category::General,
        now - Duration::minutes(119),
    );
    t.tick().await;
    assert!(t.handoffs().await.is_empty());
    t.set_clock("2026-12-10T03:02:00Z"); // two minutes later: 121 minutes old
    let report = t.tick().await;
    assert_eq!(report.handed_off, 1);
    assert_eq!(t.handoffs().await, vec![(id, naledi.id)]);
    assert_eq!(t.app.db.last_activity().await.action, "standin.handed_off");
    // Once only.
    assert_eq!(t.tick().await.handed_off, 0);
    assert_eq!(t.handoffs().await.len(), 1);
    // The owner can still decide it.
    assert_eq!(t.port.person_approves(id), 200);
}

/// Guard: a See money only admin cannot be named, nor can a removed one or a stranger; clearing is
/// fine; only an admin who may connect accounts and invite admins may change it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn see_money_admin_cannot_be_stand_in() {
    let t = S::with_clock("2026-12-10T06:00:00Z").await;
    let accountant = t.app.admin(Role::SeeMoney).await;
    let res = t
        .put_setting("people.stand_in_admin_id", json!(accountant.id.to_string()))
        .await;
    assert_eq!(
        (
            res.status(),
            res.json()["error"].as_str().map(str::to_owned)
        ),
        (422, Some("stand_in_cannot_approve".to_owned()))
    );
    let lines = t.app.db.activity_count().await;
    for bad in [json!(Uuid::new_v4().to_string()), json!("not an id")] {
        let res = t.put_setting("people.stand_in_admin_id", bad).await;
        assert_eq!(res.status(), 422);
        assert_eq!(res.json()["error"], "stand_in_cannot_approve");
    }
    assert_eq!(
        t.app.db.activity_count().await,
        lines,
        "a refusal writes nothing"
    );
    assert_eq!(
        settings::get(&t.app.db.app, "people.stand_in_admin_id")
            .await
            .unwrap(),
        json!("")
    );

    // Run the day and Everything are fine.
    for role in [Role::RunTheDay, Role::Everything] {
        let ok = t.app.admin(role).await;
        let res = t
            .put_setting("people.stand_in_admin_id", json!(ok.id.to_string()))
            .await;
        assert_eq!(res.status(), 200, "{role:?}: {}", res.text());
    }
    // A removed admin is refused.
    let gone = t.app.admin(Role::RunTheDay).await;
    sqlx::query("UPDATE ss_admins SET status = 'removed' WHERE id = $1")
        .bind(gone.id)
        .execute(&t.app.db.owner)
        .await
        .unwrap();
    let res = t
        .put_setting("people.stand_in_admin_id", json!(gone.id.to_string()))
        .await;
    assert_eq!(res.status(), 422);
    // Nobody is a valid answer.
    assert_eq!(
        t.put_setting("people.stand_in_admin_id", json!(""))
            .await
            .status(),
        200
    );
    // A role that may not change who stands in is refused before the value is looked at.
    let thabo = t.app.admin(Role::RunTheDay).await;
    let res = t
        .app
        .as_admin(&thabo)
        .put(
            "/api/ss/settings/people.stand_in_admin_id",
            json!({"value": thabo.id.to_string()}),
        )
        .await;
    assert_eq!(res.status(), 403);
}

/// Guard: a stand-in who is demoted after being named stops acting at the next tick.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_stand_in_who_loses_the_role_no_longer_acts() {
    let (t, naledi) = S::with_clock("2026-12-10T06:00:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    sqlx::query("UPDATE ss_admins SET role = 'see_money' WHERE id = $1")
        .bind(naledi.id)
        .execute(&t.app.db.owner)
        .await
        .unwrap();
    t.tick().await;
    assert_eq!(
        t.run("daily_list").await.as_deref(),
        Some("held_no_stand_in")
    );
    assert_eq!(t.port.approvals_made(), 0);
}

/// Guard: posts are scheduled on Sunday at 20:00 once, not on Monday, and again the next Sunday.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn sunday_posts_at_2000() {
    let (t, _naledi) = S::with_clock("2026-12-13T17:59:59Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    let posts = Uuid::new_v4();
    t.port.put_posts(
        "2026-12-13",
        PostsSnapshot {
            approval_id: posts,
            approved: false,
            written_at: at("2026-12-12T10:00:00Z"),
            admin_edit_at: None,
            stop_list_change_at: None,
            client_change_at: None,
        },
    );
    assert_eq!(t.tick().await.auto_approved, 0);
    t.set_clock("2026-12-13T18:00:00Z");
    assert_eq!(t.tick().await.auto_approved, 1);
    assert_eq!(t.run("posts").await.as_deref(), Some("auto_approved"));
    assert_eq!(
        t.app.db.last_activity().await.details,
        json!({"kind": "posts", "dueOn": "2026-12-13", "reason": "stand_in_rule"})
    );
    assert_eq!(t.tick().await.auto_approved, 0);
    // Monday: nothing, even with posts waiting.
    let monday = Uuid::new_v4();
    t.port.put_posts(
        "2026-12-14",
        PostsSnapshot {
            approval_id: monday,
            approved: false,
            written_at: at("2026-12-13T19:00:00Z"),
            admin_edit_at: None,
            stop_list_change_at: None,
            client_change_at: None,
        },
    );
    t.set_clock("2026-12-14T18:00:00Z");
    assert_eq!(t.tick().await.auto_approved, 0);
    assert_eq!(t.port.approvals_made(), 1);
    // The next Sunday is a new run.
    let next = Uuid::new_v4();
    t.port.put_posts(
        "2026-12-20",
        PostsSnapshot {
            approval_id: next,
            approved: false,
            written_at: at("2026-12-19T10:00:00Z"),
            admin_edit_at: None,
            stop_list_change_at: None,
            client_change_at: None,
        },
    );
    t.set_clock("2026-12-20T18:05:00Z");
    assert_eq!(t.tick().await.auto_approved, 1);
    assert_eq!(t.port.approvals_made(), 2);
    assert_eq!(t.runs().await, 2);
}

/// Guard: a failing approval is rolled back whole (no run row, no line), the tick says so, and the
/// next tick is the retry.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failed_approval_is_rolled_back_and_retried() {
    let (t, _naledi) = S::with_clock("2026-12-10T06:00:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    t.port.0.lock().unwrap().fail_next_approve = true;
    let lines = t.app.db.activity_count().await;
    let err = t.try_tick().await.expect_err("the failure is reported");
    assert!(matches!(err, TickError::Items { failed: 1, .. }), "{err:?}");
    assert_eq!(t.runs().await, 0);
    assert_eq!(t.app.db.activity_count().await, lines);
    assert_eq!(t.port.approvals_made(), 0);
    assert_eq!(t.tick().await.auto_approved, 1);
    assert_eq!(t.port.approvals_made(), 1);
}

/// Guard: the People screen's status, and who may read it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn status_for_the_people_screen() {
    let (t, naledi) = S::with_clock("2026-12-10T06:00:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    t.tick().await;
    let res = t
        .app
        .as_admin(&t.app.owner_admin)
        .get("/api/ss/standin")
        .await;
    assert_eq!(res.status(), 200, "{}", res.text());
    let body = res.json();
    assert_eq!(body["standIn"]["id"], json!(naledi.id));
    assert_eq!(body["standIn"]["canApprove"], true);
    assert_eq!(body["moneyWaits"], true);
    assert_eq!(body["afterMinutes"], 120);
    assert_eq!(
        body["dailyList"],
        json!({"deadlineMinute": 480, "send": true})
    );
    assert_eq!(
        body["posts"],
        json!({"deadlineDay": 0, "deadlineMinute": 1200, "schedule": true})
    );
    assert_eq!(body["runs"][0]["outcome"], "auto_approved");
    assert_eq!(body["runs"][0]["kind"], "daily_list");
    let thabo = t.app.admin(Role::RunTheDay).await;
    assert_eq!(
        t.app.as_admin(&thabo).get("/api/ss/standin").await.status(),
        403
    );
    assert_eq!(t.app.anonymous().get("/api/ss/standin").await.status(), 401);
}

/// Guard: a day's run is claimed once. The unique key `(kind, due_on)` is the last line of defence
/// when the lock and the run lookup both let a second tick through.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_day_is_claimed_once() {
    let t = TestApp::new().await;
    let day: NaiveDate = "2026-12-10".parse().unwrap();
    let mut conn = t.db.app.acquire().await.unwrap();
    let first = buzz_db::ss_p6::standin::claim_run(
        &mut conn,
        "daily_list",
        day,
        "auto_approved",
        at("2026-12-10T06:00:00Z"),
    )
    .await
    .unwrap();
    let again = buzz_db::ss_p6::standin::claim_run(
        &mut conn,
        "daily_list",
        day,
        "held_changed",
        at("2026-12-10T06:01:00Z"),
    )
    .await
    .unwrap();
    let other_kind = buzz_db::ss_p6::standin::claim_run(
        &mut conn,
        "posts",
        day,
        "auto_approved",
        at("2026-12-10T06:00:00Z"),
    )
    .await
    .unwrap();
    assert_eq!((first, again, other_kind), (true, false, true));
    drop(conn);
    let kept: String = sqlx::query_scalar(
        "SELECT outcome FROM ss_stand_in_runs WHERE kind = 'daily_list' AND due_on = $1",
    )
    .bind(day)
    .fetch_one(&t.db.owner)
    .await
    .unwrap();
    assert_eq!(kept, "auto_approved", "the second claim changed nothing");
}

impl S {
    /// What the People screen says is still open among the approvals handed to the stand-in.
    async fn open_handed_over(&self) -> i64 {
        let res = self
            .app
            .as_admin(&self.app.owner_admin)
            .get("/api/ss/standin")
            .await;
        assert_eq!(res.status(), 200, "{}", res.text());
        res.json()["handedOver"]["open"].as_i64().expect("a count")
    }
}

/// Guard: the handed-over count falls when a person decides a handed-over approval by hand.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn handed_over_count_falls_when_a_person_decides_one() {
    let (t, _naledi) = S::with_clock("2026-12-10T03:00:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    let now = at("2026-12-10T03:00:00Z");
    let ids: Vec<Uuid> = (0..3)
        .map(|_| {
            t.port.open(
                "review_reply",
                Category::General,
                now - Duration::minutes(300),
            )
        })
        .collect();
    assert_eq!(t.tick().await.handed_off, 3);
    assert_eq!(t.open_handed_over().await, 3);
    assert_eq!(t.port.person_approves(ids[0]), 200);
    assert_eq!(t.open_handed_over().await, 2);
    // A tick notices too (the row is closed), and nothing is handed over twice.
    let closed = || async {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM ss_approval_stand_in WHERE closed_at IS NOT NULL",
        )
        .fetch_one(&t.app.db.owner)
        .await
        .unwrap()
    };
    assert_eq!(closed().await, 0);
    assert_eq!(t.tick().await.handed_off, 0);
    assert_eq!(closed().await, 1);
    assert_eq!(t.open_handed_over().await, 2);
    assert_eq!(t.port.person_approves(ids[1]), 200);
    assert_eq!(t.port.person_approves(ids[2]), 200);
    assert_eq!(t.open_handed_over().await, 0);
}

/// A second machine ticking against the same database.
struct S2<'a> {
    s: &'a S,
    clock: FixedClock,
}

impl S2<'_> {
    async fn try_tick(&self) -> Result<TickReport, TickError> {
        tick(&self.s.app.db.app, &self.s.port, &self.clock).await
    }
}

/// Guard: a person approves the list after the tick read it and before the tick decides: the rule
/// loses cleanly (nothing approved twice, no run kept), and the next tick records the day as taken.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_person_approving_between_the_read_and_the_decision_wins() {
    let (t, _naledi) = S::with_clock("2026-12-10T06:00:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    let lines = t.app.db.activity_count().await;
    t.port.person_approves_during_the_next_tick(t.list_approval);
    let report = t.tick().await;
    assert_eq!((report.auto_approved, report.skipped), (0, 1));
    assert_eq!(t.port.approvals_made(), 1, "only the person's approval");
    assert_eq!(t.runs().await, 0, "the lost claim was rolled back");
    assert_eq!(
        t.app.db.activity_count().await,
        lines,
        "the rule wrote no line"
    );
    // The next tick sees it approved and keeps the day as person_approved.
    let report = t.tick().await;
    assert_eq!((report.auto_approved, report.skipped), (0, 1));
    assert_eq!(
        t.run("daily_list").await.as_deref(),
        Some("person_approved")
    );
    assert_eq!(t.port.approvals_made(), 1);
}

/// Guard: a person approved first: the day is kept as `person_approved` and the rest of the day does
/// not read the list again.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_day_a_person_approved_costs_no_more_reads() {
    let (t, _naledi) = S::with_clock("2026-12-10T06:00:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    assert_eq!(t.port.person_approves(t.list_approval), 200);
    t.tick().await;
    assert_eq!(
        t.run("daily_list").await.as_deref(),
        Some("person_approved")
    );
    let reads = t.port.list_reads();
    assert_eq!(reads, 1);
    for minute in 1..=5 {
        t.set_clock(&format!("2026-12-10T06:0{minute}:00Z"));
        assert_eq!(t.tick().await, TickReport::default());
    }
    assert_eq!(t.port.list_reads(), reads, "no more reads for the day");
    assert_eq!(t.port.approvals_made(), 1);
}

/// Guard: the posts are due from the shared deadline rule: not a minute early, on the right weekday,
/// and a week a person approved is not read again.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn posts_follow_the_shared_deadline_and_a_taken_day_is_not_read_again() {
    // 2026-12-13 is a Sunday. 17:59 UTC is 19:59 in Johannesburg.
    let (t, _naledi) = S::with_clock("2026-12-13T17:59:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    let posts = Uuid::new_v4();
    t.port.put_posts(
        "2026-12-13",
        ListSnapshot {
            approval_id: posts,
            approved: false,
            written_at: at("2026-12-12T10:00:00Z"),
            admin_edit_at: None,
            stop_list_change_at: None,
            client_change_at: None,
        },
    );
    t.tick().await;
    assert_eq!(t.port.posts_reads(), 0, "a minute early: not read at all");
    assert_eq!(t.runs().await, 0);
    t.port.person_approves(posts);
    t.set_clock("2026-12-13T18:00:00Z");
    t.tick().await;
    assert_eq!(t.run("posts").await.as_deref(), Some("person_approved"));
    let reads = t.port.posts_reads();
    assert_eq!(reads, 1);
    t.set_clock("2026-12-13T19:00:00Z");
    t.tick().await;
    assert_eq!(t.port.posts_reads(), reads);
}

/// Guard: more than the port's cap of handed-over approvals cannot hide a newer one.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn old_handed_over_approvals_cannot_stall_the_hand_over() {
    let (t, _naledi) = S::with_clock("2026-12-10T03:00:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    t.port.set_open_limit(2);
    let now = at("2026-12-10T03:00:00Z");
    let old: Vec<Uuid> = (0..2)
        .map(|n| {
            t.port.open(
                "review_reply",
                Category::General,
                now - Duration::minutes(600 - n),
            )
        })
        .collect();
    assert_eq!(t.tick().await.handed_off, 2);
    let newer = t.port.open(
        "review_reply",
        Category::General,
        now - Duration::minutes(300),
    );
    // The two old ones are still open and are the oldest: before the fix they filled the cap.
    assert_eq!(t.tick().await.handed_off, 1);
    let handed: Vec<Uuid> = t.handoffs().await.into_iter().map(|(id, _)| id).collect();
    assert!(handed.contains(&newer));
    assert!(old.iter().all(|id| handed.contains(id)));
}

/// How many alerts for the failing tick are open, and how many there are in all.
async fn failing_alerts(t: &S) -> (i64, i64) {
    sqlx::query_as(
        "SELECT count(*) FILTER (WHERE cleared_at IS NULL), count(*) FROM ss_alerts \
         WHERE kind = 'standin_failing' AND target = 'tick'",
    )
    .fetch_one(&t.app.db.owner)
    .await
    .unwrap()
}

/// Guard: a tick that keeps failing backs off, opens one alert after three in a row, and a success
/// closes it and starts over.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_tick_that_keeps_failing_backs_off_and_alerts_once() {
    let (t, _naledi) = S::with_clock("2026-12-10T03:00:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    t.port.fail_open(true);
    let mut streak = Streak::default();
    let mut waits = Vec::new();
    let before = t.app.db.activity_count().await;
    for _ in 0..5 {
        waits.push(step(&t.app.db.app, &t.port, t.clock.as_ref(), &mut streak).await);
    }
    let minutes: Vec<u64> = waits.iter().map(|w| w.as_secs() / 60).collect();
    assert_eq!(minutes, [1, 2, 4, 8, 16]);
    let lines = t.app.db.activity_count().await - before;
    assert_eq!(lines, 1, "one activity line for the whole run of failures");
    let line = t.app.db.last_activity().await;
    assert_eq!(line.action, "standin.failing");
    assert_eq!(line.actor_kind, "system");
    assert_eq!(line.details["failures"], 3);
    assert_eq!(
        failing_alerts(&t).await,
        (1, 1),
        "one open alert, not one per failure"
    );
    let (created, cleared): (DateTime<Utc>, Option<DateTime<Utc>>) = sqlx::query_as(
        "SELECT created_at, cleared_at FROM ss_alerts WHERE kind = 'standin_failing'",
    )
    .fetch_one(&t.app.db.owner)
    .await
    .unwrap();
    assert_eq!(
        created,
        t.clock.now(),
        "the alert is stamped by the injected clock"
    );
    assert!(cleared.is_none());
    // A success closes the alert and starts over; a later run of failures alerts again.
    t.port.fail_open(false);
    assert_eq!(
        step(&t.app.db.app, &t.port, t.clock.as_ref(), &mut streak).await,
        std::time::Duration::from_secs(60)
    );
    assert_eq!(streak.failures(), 0);
    assert_eq!(
        failing_alerts(&t).await,
        (0, 1),
        "the alert closes when the tick works again"
    );
    let cleared: Option<DateTime<Utc>> =
        sqlx::query_scalar("SELECT cleared_at FROM ss_alerts WHERE kind = 'standin_failing'")
            .fetch_one(&t.app.db.owner)
            .await
            .unwrap();
    assert_eq!(
        cleared,
        Some(t.clock.now()),
        "closed at the injected clock's time"
    );
    t.port.fail_open(true);
    for _ in 0..3 {
        step(&t.app.db.app, &t.port, t.clock.as_ref(), &mut streak).await;
    }
    assert_eq!(failing_alerts(&t).await, (1, 2));
}

/// Guard: several machines that all see the failure raise one alert (the database allows one open
/// alert), and the activity line is written only by the one that opened it.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn many_machines_failing_raise_one_alert() {
    let (t, _naledi) = S::with_clock("2026-12-10T03:00:00Z")
        .await
        .with_stand_in(Role::RunTheDay)
        .await;
    t.port.fail_open(true);
    let (mut a, mut b, mut c) = (Streak::default(), Streak::default(), Streak::default());
    let before = t.app.db.activity_count().await;
    for _ in 0..4 {
        step(&t.app.db.app, &t.port, t.clock.as_ref(), &mut a).await;
        step(&t.app.db.app, &t.port, t.clock.as_ref(), &mut b).await;
        step(&t.app.db.app, &t.port, t.clock.as_ref(), &mut c).await;
    }
    assert_eq!(
        failing_alerts(&t).await,
        (1, 1),
        "three machines, one alert"
    );
    assert_eq!(t.app.db.activity_count().await - before, 1);
    // One machine recovers and closes the alert; the two still failing open it again.
    t.port.fail_open(false);
    step(&t.app.db.app, &t.port, t.clock.as_ref(), &mut a).await;
    assert_eq!(failing_alerts(&t).await, (0, 1));
    t.port.fail_open(true);
    step(&t.app.db.app, &t.port, t.clock.as_ref(), &mut b).await;
    step(&t.app.db.app, &t.port, t.clock.as_ref(), &mut c).await;
    assert_eq!(
        failing_alerts(&t).await,
        (1, 2),
        "a machine still failing keeps an alert open"
    );
    // A restarted machine knows nothing of the streak: its first success still closes an alert.
    t.port.fail_open(false);
    let mut restarted = Streak::default();
    step(&t.app.db.app, &t.port, t.clock.as_ref(), &mut restarted).await;
    assert_eq!(failing_alerts(&t).await, (0, 2));
}

/// The pacing rule on its own: 1, 2, 4, 8, 16, 16 minutes, the alert from the third failure on.
#[test]
fn the_streak_backs_off_to_sixteen_minutes_and_alerts_from_the_third_failure() {
    let mut streak = Streak::default();
    let seen: Vec<(u64, bool)> = (0..7)
        .map(|_| {
            let Next { wait, alert, clear } = streak.record(false);
            assert!(!clear, "a failure never closes the alert");
            (wait.as_secs() / 60, alert)
        })
        .collect();
    assert_eq!(
        seen,
        [
            (1, false),
            (2, false),
            (4, true),
            (8, true),
            (16, true),
            (16, true),
            (16, true)
        ]
    );
    let ok = streak.record(true);
    assert_eq!((ok.wait.as_secs(), ok.alert, ok.clear), (60, false, true));
    assert_eq!(streak.failures(), 0);
    // After that, plain successes close nothing; a short run of failures (under three) closes nothing.
    assert!(!streak.record(true).clear);
    streak.record(false);
    streak.record(false);
    assert!(!streak.record(true).clear);
}
