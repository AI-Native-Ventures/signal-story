//! The stand-in engine: one tick every 60 seconds.
//!
//! A tick does three things, in this order, each in its own savepoint so one failing item never
//! blocks the others:
//!
//! 1. The daily list: at its deadline (08:00 Johannesburg by default) a list nobody approved goes
//!    out if nothing changed, the setting says send and a stand-in is named. Otherwise the run is
//!    held and the reason is kept (`held_changed`, `held_setting`, `held_no_stand_in`).
//! 2. The week's posts: the same, on the deadline weekday (Sunday) from the deadline minute (20:00).
//! 3. Hand-over: approvals the owner has not touched for `people.stand_in_after_minutes` are handed
//!    to the named stand-in. Money never is (`ss_p6_rules::standin::handoff`). A hand-over is an
//!    assignment, not a lock: the owner can still decide the approval.
//!
//! Exactly-once. The whole tick holds `pg_try_advisory_xact_lock(hashtext('ss_standin'))`, so only
//! one machine runs it at a time (the loser returns at once with `locked_out`). On top of that the
//! unique key `(kind, due_on)` of `ss_stand_in_runs` is claimed in the same transaction as the
//! approval: two ticks that both got past the lock still produce one approval. An admin approving at
//! the same instant either wins (the port reports `AlreadyDecided`, the claim is rolled back and the
//! rule does nothing) or loses (the approval is already made and the admin gets 409 from their own
//! route).
//!
//! Errors. A failing item rolls back its savepoint, so nothing half-done is kept and the approval is
//! still open on the next tick (that is the retry). The other items still run, and the tick then
//! returns [`TickError::Items`] so the caller sees the failure instead of a quiet success.
//!
//! A day a person already approved is recorded as a `person_approved` run, so the rest of that day
//! costs no more reads. A hand-over stays "open" only while the owning phase says the approval is
//! still open: each tick closes the ones a person decided by hand.
//!
//! Cost shape (per tick): one advisory lock, seven setting reads by primary key, one run lookup per
//! rule that is due (two at most, by the unique key), one read of open approvals older than the
//! hand-over age from the port (it skips the ones already handed over; under 500 rows), and one
//! read of the handed-over approvals not yet closed (at most 1,000, by the partial index) with one
//! port call and one set-based update. Before a deadline, and after a day has its run, the tick does
//! not call the port for the list or the posts at all.
//!
//! The loop backs off a tick that keeps failing (1, 2, 4, 8 then 16 minutes) and keeps one open
//! `ss_alerts` row (with one `standin.failing` activity line) from [`ALERT_AFTER`] failures in a row
//! on, not one error a minute. The database holds one open alert whatever the number of machines,
//! and the first success closes it.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Duration as ChronoDuration, NaiveDate, Utc};
use serde_json::json;
use sqlx::{Acquire, PgConnection, PgPool};
use ss_p6_rules::standin::{
    self as rule, Category, Day, Decision, HoldReason, ListState, PostsState,
};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use buzz_core::ss::clock::Clock;
use buzz_db::ss_p6::standin as store;

use super::validate::named_stand_in;
use super::{ACTION_AUTO_APPROVED, ACTION_FAILING, ACTION_HANDED_OFF};
use crate::ss::activity::{self, ActivityError, Actor, Entry, Target};

/// How often a machine ticks.
pub const TICK: Duration = Duration::from_secs(60);

/// The reason recorded on every approval a rule makes.
pub const REASON: &str = "stand_in_rule";

/// Failures in a row before the alert is opened.
pub const ALERT_AFTER: u32 = 3;
/// The longest the loop waits after repeated failures, in doublings of [`TICK`] (2^4 = 16 minutes).
const MAX_BACKOFF_DOUBLINGS: u32 = 4;
/// The `ss_alerts` kind and target of the one open alert for a tick that keeps failing.
pub const ALERT_KIND: &str = "standin_failing";
/// See [`ALERT_KIND`].
pub const ALERT_TARGET: &str = "tick";
/// How many handed-over approvals a tick checks against the owning phase.
pub const SWEEP_LIMIT: i64 = 1_000;

const DAILY_LIST: &str = "daily_list";
const POSTS: &str = "posts";

/// An open approval older than the hand-over age, as the owning phase reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenApproval {
    /// The approval's id.
    pub id: Uuid,
    /// The ask kind, for the activity line (for example `daily_list_send`).
    pub kind: String,
    /// Money never goes to the stand-in.
    pub category: Category,
    /// When it was opened.
    pub opened_at: DateTime<Utc>,
}

/// Today's daily list as the owning phase reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListSnapshot {
    /// The approval that sends the list.
    pub approval_id: Uuid,
    /// A person already approved it.
    pub approved: bool,
    /// When the agent wrote it.
    pub written_at: DateTime<Utc>,
    /// The latest admin edit, if any.
    pub admin_edit_at: Option<DateTime<Utc>>,
    /// The latest stop-list change that touched it, if any.
    pub stop_list_change_at: Option<DateTime<Utc>>,
    /// The latest client change that touched it, if any.
    pub client_change_at: Option<DateTime<Utc>>,
}

/// The week's posts as the owning phase reports them. Same fields as the list.
pub type PostsSnapshot = ListSnapshot;

/// What the engine asks the port to approve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApproveRequest {
    /// `daily_list` or `posts`.
    pub kind: &'static str,
    /// The approval to decide.
    pub approval_id: Uuid,
    /// The day it was due.
    pub due_on: NaiveDate,
    /// Always [`REASON`].
    pub reason: &'static str,
}

/// What approving did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApproveOutcome {
    /// This call approved it.
    Approved,
    /// A person (or another rule) had already decided it: nothing was changed.
    AlreadyDecided,
}

/// What the engine needs from the phases that own the daily list, the posts and the approvals.
///
/// Every call gets the tick's connection, so the real adapter reads and writes inside the tick's
/// transaction and an approval commits (or rolls back) with its run row and activity line.
/// `approve_as_system` must decide the approval only if it is still open (a conditional update), and
/// the approval it makes still goes through test mode like any other.
#[async_trait]
pub trait StandInPort: Send + Sync {
    /// Open approvals opened at or before `opened_before`, oldest first, under 500 rows, leaving out
    /// every approval that already has a row in `ss_approval_stand_in` (the adapter can join the
    /// table on the tick's connection). Without that, more than 500 handed-over approvals would hide
    /// the newer ones and hand-over would stall.
    async fn open_approvals(
        &self,
        conn: &mut PgConnection,
        opened_before: DateTime<Utc>,
    ) -> anyhow::Result<Vec<OpenApproval>>;

    /// Which of these approvals are still open. One set-based read: the ids a person or a rule has
    /// decided since are left out of the answer.
    async fn still_open(
        &self,
        conn: &mut PgConnection,
        approval_ids: &[Uuid],
    ) -> anyhow::Result<Vec<Uuid>>;

    /// The daily list for the Johannesburg day `date`, if there is one.
    async fn list_state(
        &self,
        conn: &mut PgConnection,
        date: NaiveDate,
    ) -> anyhow::Result<Option<ListSnapshot>>;

    /// The posts due on the Johannesburg day `due_on`, if there are any.
    async fn posts_state(
        &self,
        conn: &mut PgConnection,
        due_on: NaiveDate,
    ) -> anyhow::Result<Option<PostsSnapshot>>;

    /// Approve as the system, only if still open.
    async fn approve_as_system(
        &self,
        conn: &mut PgConnection,
        request: ApproveRequest,
    ) -> anyhow::Result<ApproveOutcome>;
}

/// What one tick did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TickReport {
    /// Another machine held the lock; this tick did nothing.
    pub locked_out: bool,
    /// Rules that approved on their own.
    pub auto_approved: u32,
    /// Rules that held, with the reason recorded.
    pub held: u32,
    /// Approvals handed to the stand-in.
    pub handed_off: u32,
    /// Rules that found their run already taken, or an approval already decided.
    pub skipped: u32,
}

/// Why a tick failed.
#[derive(Debug, thiserror::Error)]
pub enum TickError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// An activity line could not be written.
    #[error("activity log error: {0}")]
    Activity(#[from] ActivityError),
    /// One or more items failed and were rolled back; they are tried again on the next tick.
    #[error("{failed} item(s) failed and will be retried, first: {first}")]
    Items {
        /// How many failed.
        failed: usize,
        /// The first failure, in words.
        first: String,
    },
}

struct Config {
    daily_deadline: i64,
    daily_send: bool,
    posts_day: i64,
    posts_deadline: i64,
    posts_schedule: bool,
    after_minutes: i64,
}

async fn load_config(conn: &mut PgConnection) -> Result<Config, sqlx::Error> {
    use crate::ss::p6::trust::setting_value as get;
    let int = |v: serde_json::Value| v.as_i64().unwrap_or(-1);
    let flag = |v: serde_json::Value| v.as_bool().unwrap_or(false);
    Ok(Config {
        daily_deadline: int(get(&mut *conn, "stand_in.daily_list_deadline_minute").await?),
        daily_send: flag(get(&mut *conn, "stand_in.daily_list_send").await?),
        posts_day: int(get(&mut *conn, "stand_in.posts_deadline_day").await?),
        posts_deadline: int(get(&mut *conn, "stand_in.posts_deadline_minute").await?),
        posts_schedule: flag(get(&mut *conn, "stand_in.posts_schedule").await?),
        after_minutes: int(get(&mut *conn, "people.stand_in_after_minutes").await?),
    })
}

fn to_date(day: Day) -> Option<NaiveDate> {
    NaiveDate::from_num_days_from_ce_opt(i32::try_from(day.0 + 719_163).ok()?)
}

fn outcome_for(reason: HoldReason) -> &'static str {
    match reason {
        HoldReason::Changed => "held_changed",
        HoldReason::Setting => "held_setting",
        HoldReason::NoStandIn => "held_no_stand_in",
    }
}

fn changed(snapshot: &ListSnapshot) -> bool {
    let secs = |t: Option<DateTime<Utc>>| t.map(|t| t.timestamp());
    rule::changed_since_written(
        snapshot.written_at.timestamp(),
        secs(snapshot.admin_edit_at),
        secs(snapshot.stop_list_change_at),
        secs(snapshot.client_change_at),
    )
}

/// What one rule item ended as.
enum Item {
    Acted,
    Held,
    /// A person had approved it already; the day is recorded so it is not looked at again.
    Settled,
    Skipped,
}

/// Apply a decision for the list or the posts inside the caller's savepoint. Returns `Item::Skipped`
/// when the savepoint must be rolled back (the run was taken, or a person decided first).
async fn apply(
    conn: &mut PgConnection,
    port: &dyn StandInPort,
    kind: &'static str,
    due_on: NaiveDate,
    approval_id: Uuid,
    decision: Decision,
    now: DateTime<Utc>,
) -> anyhow::Result<(Item, bool)> {
    match decision {
        Decision::Send | Decision::Schedule => {
            if !store::claim_run(conn, kind, due_on, "auto_approved", now).await? {
                return Ok((Item::Skipped, true));
            }
            let outcome = port
                .approve_as_system(
                    conn,
                    ApproveRequest {
                        kind,
                        approval_id,
                        due_on,
                        reason: REASON,
                    },
                )
                .await?;
            if outcome == ApproveOutcome::AlreadyDecided {
                // A person got there first: undo the claim and leave the approval alone.
                return Ok((Item::Skipped, true));
            }
            store::mark_auto_resolved(conn, approval_id, now).await?;
            activity::record(
                conn,
                Entry {
                    actor: Actor::system(),
                    action: ACTION_AUTO_APPROVED,
                    target: Target::new(kind, due_on),
                    details: json!({"kind": kind, "dueOn": due_on.to_string(), "reason": REASON}),
                },
            )
            .await?;
            Ok((Item::Acted, false))
        }
        Decision::Hold(reason) => {
            if store::claim_run(conn, kind, due_on, outcome_for(reason), now).await? {
                Ok((Item::Held, false))
            } else {
                Ok((Item::Skipped, true))
            }
        }
        Decision::NothingWaiting => {
            // A person got there before the rule. Remember it for the day (the claim is the same unique
            // key), so the tick stops reading the list or the posts. A lost claim means another tick
            // recorded the day: nothing to keep.
            if store::claim_run(conn, kind, due_on, "person_approved", now).await? {
                Ok((Item::Settled, false))
            } else {
                Ok((Item::Skipped, true))
            }
        }
        Decision::NotDue => Ok((Item::Skipped, false)),
    }
}

/// Run one tick as of `clock.now()`.
pub async fn tick(
    pool: &PgPool,
    port: &dyn StandInPort,
    clock: &dyn Clock,
) -> Result<TickReport, TickError> {
    let now = clock.now();
    let now_secs = now.timestamp();
    let mut tx = pool.begin().await?;
    let got: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtext('ss_standin'))")
        .fetch_one(&mut *tx)
        .await?;
    let mut report = TickReport::default();
    if !got {
        report.locked_out = true;
        return Ok(report);
    }
    let cfg = load_config(&mut tx).await?;
    let stand_in = named_stand_in(&mut tx).await?;
    let named = stand_in.is_some();
    let today = Day::of(now_secs);
    let mut failures: Vec<String> = Vec::new();

    // 1. The daily list. Not before its deadline minute, and nothing if today already has a run.
    if rule::daily_list_due(now_secs, cfg.daily_deadline) == rule::Due::Due {
        if let Some(due_on) = to_date(today) {
            let mut sp = tx.begin().await?;
            let result: anyhow::Result<(Item, bool)> = async {
                if store::run_for(&mut sp, DAILY_LIST, due_on).await?.is_some() {
                    return Ok((Item::Skipped, false));
                }
                let Some(snap) = port.list_state(&mut sp, due_on).await? else {
                    return Ok((Item::Skipped, false));
                };
                let state = ListState {
                    approved: snap.approved,
                    changed_since_written: changed(&snap),
                    written_for: today,
                };
                let decision = rule::daily_list_decision(
                    &state,
                    now_secs,
                    cfg.daily_deadline,
                    cfg.daily_send,
                    named,
                );
                apply(
                    &mut sp,
                    port,
                    DAILY_LIST,
                    due_on,
                    snap.approval_id,
                    decision,
                    now,
                )
                .await
            }
            .await;
            settle(sp, result, &mut report, &mut failures).await?;
        }
    }

    // 2. The posts, on the deadline weekday from the deadline minute.
    let weekday_ok = u8::try_from(cfg.posts_day).is_ok_and(|d| d <= 6 && today.weekday() == d);
    // The same "has the deadline minute been reached today (Johannesburg)" rule as the daily list.
    let minute_ok = rule::daily_list_due(now_secs, cfg.posts_deadline) == rule::Due::Due;
    if weekday_ok && minute_ok {
        if let (Some(due_on), Ok(weekday)) = (to_date(today), u8::try_from(cfg.posts_day)) {
            let mut sp = tx.begin().await?;
            let result: anyhow::Result<(Item, bool)> = async {
                if store::run_for(&mut sp, POSTS, due_on).await?.is_some() {
                    return Ok((Item::Skipped, false));
                }
                let Some(snap) = port.posts_state(&mut sp, due_on).await? else {
                    return Ok((Item::Skipped, false));
                };
                let state = PostsState {
                    approved: snap.approved,
                    changed_since_written: changed(&snap),
                    due_on: today,
                };
                let decision = rule::posts_decision(
                    &state,
                    now_secs,
                    weekday,
                    cfg.posts_deadline,
                    cfg.posts_schedule,
                    named,
                );
                apply(
                    &mut sp,
                    port,
                    POSTS,
                    due_on,
                    snap.approval_id,
                    decision,
                    now,
                )
                .await
            }
            .await;
            settle(sp, result, &mut report, &mut failures).await?;
        }
    }

    // 3. Hand-over of approvals the owner has not touched.
    if let Some((stand_in_id, _)) = stand_in {
        if cfg.after_minutes > 0 {
            let mut sp = tx.begin().await?;
            let result: anyhow::Result<u32> = async {
                let cutoff = now - ChronoDuration::minutes(cfg.after_minutes);
                let open = port.open_approvals(&mut sp, cutoff).await?;
                let due: Vec<&OpenApproval> = open
                    .iter()
                    .filter(|a| {
                        let age = (now - a.opened_at).num_minutes();
                        rule::handoff(age, cfg.after_minutes, a.category, true) == rule::Handoff::To
                    })
                    .collect();
                if due.is_empty() {
                    return Ok(0);
                }
                let ids: Vec<Uuid> = due.iter().map(|a| a.id).collect();
                let fresh = store::hand_off(&mut sp, &ids, stand_in_id, now).await?;
                for approval in due.iter().filter(|a| fresh.contains(&a.id)) {
                    activity::record(
                        &mut sp,
                        Entry {
                            actor: Actor::system(),
                            action: ACTION_HANDED_OFF,
                            target: Target::new("approval", approval.id),
                            details: json!({
                                "approvalId": approval.id,
                                "kind": approval.kind,
                                "standIn": stand_in_id,
                            }),
                        },
                    )
                    .await?;
                }
                Ok(u32::try_from(fresh.len()).unwrap_or(u32::MAX))
            }
            .await;
            match result {
                Ok(n) => {
                    sp.commit().await?;
                    report.handed_off += n;
                }
                Err(e) => {
                    sp.rollback().await?;
                    failures.push(format!("hand-over: {e}"));
                }
            }
        }
    }

    // 4. Close the hand-overs a person or a rule has decided since, so "open" means open.
    {
        let mut sp = tx.begin().await?;
        let result: anyhow::Result<u64> = async {
            let handed = store::open_handoff_ids(&mut sp, SWEEP_LIMIT).await?;
            if handed.is_empty() {
                return Ok(0);
            }
            let open = port.still_open(&mut sp, &handed).await?;
            let closed: Vec<Uuid> = handed
                .iter()
                .copied()
                .filter(|id| !open.contains(id))
                .collect();
            if closed.is_empty() {
                return Ok(0);
            }
            Ok(store::close_handoffs(&mut sp, &closed, now).await?)
        }
        .await;
        match result {
            Ok(_) => sp.commit().await?,
            Err(e) => {
                sp.rollback().await?;
                failures.push(format!("closing hand-overs: {e}"));
            }
        }
    }

    tx.commit().await?;
    if let Some(first) = failures.first() {
        return Err(TickError::Items {
            failed: failures.len(),
            first: first.clone(),
        });
    }
    Ok(report)
}

/// Commit or roll back one item's savepoint and count what it did.
async fn settle(
    sp: sqlx::Transaction<'_, sqlx::Postgres>,
    result: anyhow::Result<(Item, bool)>,
    report: &mut TickReport,
    failures: &mut Vec<String>,
) -> Result<(), sqlx::Error> {
    match result {
        Ok((item, rollback)) => {
            if rollback {
                sp.rollback().await?;
            } else {
                sp.commit().await?;
            }
            match item {
                Item::Acted => report.auto_approved += 1,
                Item::Held => report.held += 1,
                Item::Settled => report.skipped += 1,
                Item::Skipped if rollback => report.skipped += 1,
                Item::Skipped => {}
            }
        }
        Err(e) => {
            sp.rollback().await?;
            failures.push(e.to_string());
        }
    }
    Ok(())
}

/// How the loop paces itself: a tick that keeps failing is retried less and less often (the backoff
/// lives in memory, per machine). From [`ALERT_AFTER`] failures in a row it keeps one alert open in
/// `ss_alerts`; the database allows one open alert per kind and target, so any number of machines
/// raise one alert. A success starts over and closes the alert.
#[derive(Debug, Default)]
pub struct Streak {
    failures: u32,
    /// True once a success has checked for an alert left open by an earlier run of this loop (a
    /// restart forgets the streak, not the alert).
    synced: bool,
}

/// What the loop does after a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Next {
    /// How long to wait before the next tick.
    pub wait: Duration,
    /// Make sure the alert is open (from the [`ALERT_AFTER`]th failure in a row on; raising it again
    /// is a no-op).
    pub alert: bool,
    /// Close the alert: the tick worked after a run of failures, or it is the first success of this
    /// loop.
    pub clear: bool,
}

impl Streak {
    /// How many ticks in a row have failed.
    pub fn failures(&self) -> u32 {
        self.failures
    }

    /// Note how a tick ended and say what to do next.
    pub fn record(&mut self, ok: bool) -> Next {
        if ok {
            let clear = self.failures >= ALERT_AFTER || !self.synced;
            self.failures = 0;
            self.synced = true;
            return Next {
                wait: TICK,
                alert: false,
                clear,
            };
        }
        self.failures = self.failures.saturating_add(1);
        let doublings = (self.failures - 1).min(MAX_BACKOFF_DOUBLINGS);
        Next {
            wait: TICK * 2_u32.pow(doublings),
            alert: self.failures >= ALERT_AFTER,
            clear: false,
        }
    }
}

/// Keep the one open alert for a tick that keeps failing. The insert is guarded by the partial unique
/// index on `ss_alerts`, so only the machine that opens the alert writes the activity line. A
/// failure to write it is logged; the next tick still runs.
async fn raise_alert(pool: &PgPool, clock: &dyn Clock, failures: u32, first: &str) {
    let first: String = first.chars().take(300).collect();
    let result: Result<(), TickError> = async {
        let mut tx = pool.begin().await?;
        let opened = sqlx::query(
            "INSERT INTO ss_alerts (kind, target, detail, created_at) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (kind, target) WHERE cleared_at IS NULL DO NOTHING",
        )
        .bind(ALERT_KIND)
        .bind(ALERT_TARGET)
        .bind(json!({"failures": failures, "first": first}))
        .bind(clock.now())
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if opened == 1 {
            activity::record(
                &mut tx,
                Entry {
                    actor: Actor::system(),
                    action: ACTION_FAILING,
                    target: Target::new("standin", "tick"),
                    details: json!({"failures": failures, "first": first}),
                },
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
    .await;
    if let Err(error) = result {
        tracing::error!(%error, "could not record that the stand-in keeps failing");
    }
}

/// Close the open alert, if there is one: one probe of `ss_alerts_one_open`.
async fn clear_alert(pool: &PgPool, clock: &dyn Clock) {
    let result = sqlx::query(
        "UPDATE ss_alerts SET cleared_at = $3 \
         WHERE kind = $1 AND target = $2 AND cleared_at IS NULL",
    )
    .bind(ALERT_KIND)
    .bind(ALERT_TARGET)
    .bind(clock.now())
    .execute(pool)
    .await;
    if let Err(error) = result {
        tracing::error!(%error, "could not close the stand-in alert");
    }
}

/// One turn of the loop: tick, pace, alert. Returns how long to wait before the next turn.
pub async fn step(
    pool: &PgPool,
    port: &dyn StandInPort,
    clock: &dyn Clock,
    streak: &mut Streak,
) -> Duration {
    match tick(pool, port, clock).await {
        Ok(_) => {
            let next = streak.record(true);
            if next.clear {
                clear_alert(pool, clock).await;
            }
            next.wait
        }
        Err(error) => {
            let next = streak.record(false);
            if streak.failures() == 1 {
                tracing::warn!(%error, "stand-in tick failed; the open items are retried");
            } else {
                tracing::debug!(%error, failures = streak.failures(), "stand-in tick failed again");
            }
            if next.alert {
                tracing::error!(%error, failures = streak.failures(), "stand-in tick keeps failing");
                raise_alert(pool, clock, streak.failures(), &error.to_string()).await;
            }
            next.wait
        }
    }
}

/// Tick every minute until `cancel` fires. A failed tick is retried (the items it could not finish
/// are still open), less and less often while it keeps failing, with one alert line.
pub async fn run(
    pool: PgPool,
    port: Arc<dyn StandInPort>,
    clock: Arc<dyn Clock>,
    cancel: CancellationToken,
) {
    let mut streak = Streak::default();
    loop {
        let wait = step(&pool, port.as_ref(), clock.as_ref(), &mut streak).await;
        tokio::select! {
            () = cancel.cancelled() => return,
            () = tokio::time::sleep(wait) => {}
        }
    }
}
