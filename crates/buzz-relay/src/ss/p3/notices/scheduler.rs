//! The notices scheduler: every 60 seconds one relay machine sends what is due.
//!
//! A tick, in order:
//!
//! 1. Take the session advisory lock `pg_try_advisory_lock(hashtext('ss_notices'))`. A machine that
//!    does not get it returns at once with `ran: false`, so two machines never send one notice
//!    twice. The lock is released at the end, by dropping the guard if the tick is cancelled, and
//!    by Postgres when the machine dies.
//! 2. Read the four notice rules (a handful of one-row reads).
//! 3. **Statement 1, claim.** One statement that (a) marks `failed` / `interrupted` any row a dead
//!    tick left `sending` for ten minutes, (b) claims up to [`MAX_PER_TICK`] due rows, soonest first
//!    (`FOR UPDATE SKIP LOCKED`, a range scan of `ss_notices_due_idx` that stops at the limit),
//!    sets them `sending` and mints each one's link token in the database, storing only its
//!    sha256, and (c) returns them together with sent notices the Messages thread has not been told
//!    about yet.
//! 4. **Statement 2, history.** One query for the last two days of sent notices of every person in
//!    the batch (`person_key = ANY(...)` over `ss_notices_person_sent_idx`), never one per notice.
//! 5. Ask [`NoticeFacts`] about the whole batch at once, then run `ss_notices::decide` for each row
//!    in order. A person with two due notices has the first counted as sent while the second is
//!    decided, so the cap and the wait after an unopened notice hold inside one tick.
//! 6. Hand each `SendNow` row to the [`NoticeSender`] (eight at a time, each bounded by a timeout
//!    and by `catch_unwind`), and tell the [`NoticeIndex`] about each one that went.
//! 7. **Statement 3, outcomes.** One `UPDATE ... FROM unnest(...)` writes every row's new state:
//!    sent, deferred with its time and reason, skipped with its reason, failed, or back to pending
//!    with a retry time.
//!
//! A tick therefore runs three statements on `ss_notices` whatever the number of due notices (plus
//! one set-based answer from the facts port, the rules, and the lock). A claimed row is never sent a
//! second time by the scheduler: if the relay dies mid-tick the row stays `sending` and is marked
//! failed (`interrupted`) after ten minutes, visibly, rather than sent twice.
//!
//! Failure paths (nothing is dropped): if anything fails before a send, the claimed rows go back to
//! `pending` with the attempt uncounted and the error is returned; if the outcome write fails after
//! sends, it is retried twice before the error is returned, and the rows stay visible as `sending`.
//!
//! Cost shape at 10 times launch (50,000 notices, 500 due): statement 1 is a range scan of the due
//! index for 500 rows plus 500 row updates; statement 2 is 500 index probes, each a handful of rows;
//! statement 3 is 500 row updates by primary key. Measured numbers are in the task report.

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use futures_util::FutureExt;
use serde_json::Value;
use sqlx::pool::PoolConnection;
use sqlx::{PgPool, Postgres};
use ss_notices::templates::render_body;
use ss_notices::{decide_with_why, template_for, Ctx, Decision, DeferWhy, NoticeRules, Sent};
use uuid::Uuid;

use super::{
    defer_reason, link_for, load_rules, parse_kind, skip_reason_key, Facts, FactsProbe,
    IndexedNotice, NoticeDeps, NoticeId, RulesError, SendOutcome, SendRequest,
};

/// How often a machine looks for work.
pub const TICK: Duration = Duration::from_secs(60);
/// The most due notices one tick claims. A larger backlog is finished by the next ticks.
pub const MAX_PER_TICK: i64 = 1_000;
/// The most already-sent notices one tick tells the Messages thread about again.
pub const MAX_REINDEX_PER_TICK: i64 = 200;
/// How far back the history looks. The longest rule is the daily cap, which counts one
/// Johannesburg day, so two days always covers it.
pub(crate) const HISTORY_DAYS: i64 = 2;
/// A claimed row older than this was left by a tick that died.
pub(crate) const STALE_CLAIM_MINUTES: i32 = 10;
/// How many sends (and index calls) run at once.
const SEND_PARALLEL: usize = 8;
/// How many times the outcome write is tried.
const WRITE_TRIES: u32 = 3;
/// The most real send attempts one notice gets. A `Retry` answer at this attempt becomes a failure
/// (`attempts_exhausted`): the scheduler enforces the limit, it does not rely on the sender to.
pub const MAX_SEND_ATTEMPTS: i32 = 5;
/// How many times the Messages thread is asked to index one sent notice before it is left alone
/// (the row stays visible, unindexed). The same number is written in `CLAIM_SQL` and in the
/// `ss_notices_unindexed_idx` predicate, so the reindex lookup is an index range scan.
pub const MAX_INDEX_ATTEMPTS: i32 = 5;

/// The time an outside part may take before the tick stops waiting for it. The tick holds the
/// advisory lock and claimed rows while it waits, so every call out is bounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    /// One send. A send that times out is failed, never retried (it may have gone).
    pub send: Duration,
    /// The facts call for the whole batch. On a timeout the claimed rows are released, uncounted.
    pub facts: Duration,
    /// One index call. On a timeout the notice stays unindexed and a later tick tries again. The
    /// reindex of old rows also stops after three times this, in total.
    pub index: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            send: Duration::from_secs(60),
            facts: Duration::from_secs(30),
            index: Duration::from_secs(30),
        }
    }
}

/// Why a tick failed.
#[derive(Debug, thiserror::Error)]
pub enum TickError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// The notice rules could not be read.
    #[error(transparent)]
    Rules(#[from] RulesError),
    /// An outside part (the facts) could not answer.
    #[error("{0}")]
    Port(String),
}

/// What one tick did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TickReport {
    /// This machine held the lock and did the work. `false`: another machine had it.
    pub ran: bool,
    /// Due notices claimed.
    pub claimed: usize,
    /// Notices the sender took.
    pub sent: usize,
    /// Notices put back to wait, with a time and a reason.
    pub deferred: usize,
    /// Notices skipped, with a reason.
    pub skipped: usize,
    /// Notices the sender asked to try again later.
    pub retried: usize,
    /// Notices that failed for good.
    pub failed: usize,
    /// Notices the Messages thread was told about.
    pub indexed: usize,
}

/// The session advisory lock, held on one pooled connection.
struct LeaderLock {
    conn: Option<PoolConnection<Postgres>>,
}

impl LeaderLock {
    /// Take the lock, or `None` when another session holds it.
    async fn try_acquire(pool: &PgPool) -> Result<Option<Self>, sqlx::Error> {
        let mut conn = pool.acquire().await?;
        let got: Result<bool, sqlx::Error> =
            sqlx::query_scalar("SELECT pg_try_advisory_lock(hashtext('ss_notices'))")
                .fetch_one(&mut *conn)
                .await;
        match got {
            Ok(true) => Ok(Some(Self { conn: Some(conn) })),
            Ok(false) => Ok(None),
            Err(e) => {
                // Whether the lock was taken is unknown: close the session rather than pool it.
                drop(conn.detach());
                Err(e)
            }
        }
    }

    /// Release the lock and give the connection back.
    async fn release(mut self) {
        let Some(mut conn) = self.conn.take() else {
            return;
        };
        let unlocked: Result<bool, sqlx::Error> =
            sqlx::query_scalar("SELECT pg_advisory_unlock(hashtext('ss_notices'))")
                .fetch_one(&mut *conn)
                .await;
        if !matches!(unlocked, Ok(true)) {
            // The lock may still be held: closing the session frees it.
            drop(conn.detach());
        }
    }
}

impl Drop for LeaderLock {
    fn drop(&mut self) {
        // Only reached when `release` did not run (the tick was cancelled or panicked).
        if let Some(conn) = self.conn.take() {
            drop(conn.detach());
        }
    }
}

/// One sent notice read for the history: person, kind, sent time, opened time.
type HistoryRow = (String, String, DateTime<Utc>, Option<DateTime<Utc>>);

/// A row the claim statement returned.
#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct Claimed {
    pub id: Uuid,
    pub person_key: String,
    pub business_id: Option<Uuid>,
    pub kind: String,
    pub vars: Value,
    pub supersede_key: String,
    pub send_after: DateTime<Utc>,
    pub attempts: i32,
    /// The link token, minted by the claim. Empty for a row that only needs indexing.
    pub token: Option<String>,
    pub sent_at: Option<DateTime<Utc>>,
    /// `send` for a due notice, `index` for a sent notice the thread has not been told about.
    pub work: String,
}

/// The one claim statement (see the module docs).
pub(crate) const CLAIM_SQL: &str = "\
WITH reaped AS ( \
    UPDATE ss_notices \
       SET state = 'failed', skip_reason = 'interrupted', \
           last_error = 'the relay stopped while this notice was being sent', updated_at = now() \
     WHERE state = 'sending' AND claimed_at < now() - make_interval(mins => $3) \
    RETURNING id \
), due AS ( \
    SELECT id FROM ss_notices \
     WHERE state IN ('pending', 'deferred') AND send_after <= $1 \
     ORDER BY send_after, id \
     LIMIT $2 \
       FOR UPDATE SKIP LOCKED \
), minted AS ( \
    SELECT id, translate(rtrim(encode(decode(replace( \
               gen_random_uuid()::text || gen_random_uuid()::text, '-', ''), 'hex'), 'base64'), '='), \
               '+/', '-_') AS token \
      FROM due \
), claimed AS ( \
    UPDATE ss_notices n \
       SET state = 'sending', claimed_at = now(), attempts = n.attempts + 1, \
           link_token_hash = sha256(convert_to(m.token, 'UTF8')), updated_at = now() \
      FROM minted m \
     WHERE n.id = m.id AND n.state IN ('pending', 'deferred') \
    RETURNING n.id, n.person_key, n.business_id, n.kind, n.vars, n.supersede_key, n.send_after, \
              n.attempts, m.token, n.sent_at, 'send'::text AS work \
) \
SELECT id, person_key, business_id, kind, vars, supersede_key, send_after, attempts, token, sent_at, work \
  FROM claimed \
UNION ALL \
(SELECT id, person_key, business_id, kind, vars, supersede_key, send_after, attempts, NULL::text, sent_at, \
        'index'::text \
   FROM ss_notices \
  WHERE state = 'sent' AND indexed_at IS NULL AND index_attempts < 5 \
  ORDER BY index_attempts, sent_at, id \
  LIMIT $4)";

/// Statement 2: the last days of sent notices of every person in the batch.
pub(crate) const HISTORY_SQL: &str = "\
SELECT person_key, kind, sent_at, opened_at FROM ss_notices \
 WHERE person_key = ANY($1) AND state = 'sent' AND sent_at >= $2";

/// Statement 3: every outcome at once. A claim that ended without a real send attempt (held back,
/// skipped or failed by the rules) gives its attempt back; a failed index call is counted.
pub(crate) const WRITE_SQL: &str = "\
UPDATE ss_notices n SET \
     state = u.state, \
     send_after = coalesce(u.send_after, n.send_after), \
     sent_at = CASE WHEN u.state = 'sent' THEN coalesce(n.sent_at, u.sent_at) END, \
     skip_reason = u.skip_reason, \
     defer_reason = u.defer_reason, \
     last_error = u.last_error, \
     provider_ref = coalesce(u.provider_ref, n.provider_ref), \
     indexed_at = coalesce(n.indexed_at, u.indexed_at), \
     attempts = CASE WHEN u.give_back THEN greatest(n.attempts - 1, 0) ELSE n.attempts END, \
     index_attempts = n.index_attempts + CASE WHEN u.index_failed THEN 1 ELSE 0 END, \
     updated_at = now() \
 FROM unnest($1::uuid[], $2::text[], $3::timestamptz[], $4::timestamptz[], $5::text[], \
             $6::text[], $7::text[], $8::text[], $9::timestamptz[], $10::bool[], $11::bool[]) \
      AS u(id, state, send_after, sent_at, skip_reason, defer_reason, last_error, \
           provider_ref, indexed_at, give_back, index_failed) \
 WHERE n.id = u.id AND n.state IN ('sending', 'sent')";

/// Claim the due rows (and find sent rows still to be indexed). Statement 1 of a tick.
pub(crate) async fn claim(
    pool: &PgPool,
    now: DateTime<Utc>,
    limit: i64,
) -> Result<Vec<Claimed>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    let mut rows: Vec<Claimed> = sqlx::query_as(CLAIM_SQL)
        .bind(now)
        .bind(limit)
        .bind(STALE_CLAIM_MINUTES)
        .bind(MAX_REINDEX_PER_TICK)
        .fetch_all(&mut *conn)
        .await?;
    // The update returns rows in any order: the plan walks them soonest first.
    rows.sort_by_key(|r| (r.send_after, r.id));
    Ok(rows)
}

/// Put claimed rows back, uncounted, after a failure before anything was sent.
async fn release(pool: &PgPool, ids: &[Uuid]) {
    let mut conn = match pool.acquire().await {
        Ok(conn) => conn,
        Err(error) => {
            tracing::error!(%error, rows = ids.len(), "could not release claimed notices");
            return;
        }
    };
    let result = sqlx::query(
        "UPDATE ss_notices SET state = 'pending', attempts = greatest(attempts - 1, 0), \
                updated_at = now() \
          WHERE id = ANY($1) AND state = 'sending'",
    )
    .bind(ids)
    .execute(&mut *conn)
    .await;
    if let Err(error) = result {
        // The rows stay `sending`; the ten minute rule marks them failed, visibly.
        tracing::error!(%error, rows = ids.len(), "could not release claimed notices");
    }
}

/// What the plan says to do with one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Action {
    /// Send it.
    Send,
    /// Hold it back until `until`.
    Defer {
        until: DateTime<Utc>,
        reason: &'static str,
    },
    /// Never send it.
    Skip(&'static str),
    /// Fail it (the row cannot be sent by this build).
    Fail(&'static str),
}

/// The stored name of a deferral reason, which `decide_with_why` returns with the time.
fn defer_reason_key(why: DeferWhy) -> &'static str {
    match why {
        DeferWhy::DailyCap => defer_reason::DAILY_CAP,
        DeferWhy::WaitingForEarlier => defer_reason::WAITING_FOR_EARLIER,
        DeferWhy::QuietHours => defer_reason::QUIET_HOURS,
    }
}

/// Decide every due row, in order. `history` is each person's recent notices; a row decided
/// `SendNow` is added to its person's history so the next row for that person sees it.
pub(crate) fn plan(
    rules: &NoticeRules,
    rows: &[&Claimed],
    facts: &HashMap<NoticeId, Facts>,
    history: &mut HashMap<String, Vec<Sent>>,
    now_for: &dyn Fn(Option<Uuid>) -> DateTime<Utc>,
) -> Vec<(Uuid, Action)> {
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(kind) = parse_kind(&row.kind) else {
            out.push((row.id, Action::Fail("unknown_kind")));
            continue;
        };
        let Some(f) = facts.get(&row.id) else {
            // The caller checked every row has facts; a row without them is failed, not guessed.
            out.push((row.id, Action::Fail("no_facts")));
            continue;
        };
        let now = now_for(row.business_id);
        let sent_recently = history.entry(row.person_key.clone()).or_default();
        let ctx = Ctx {
            now,
            kind,
            consent: f.consent,
            on_stop_list: f.on_stop_list,
            test_mode: f.test_mode,
            template_approved: f.template_approved,
            already_seen: f.already_seen,
            sent_recently,
        };
        match decide_with_why(rules, &ctx) {
            (Decision::SendNow, _) => {
                sent_recently.push(Sent {
                    kind,
                    at: now,
                    opened_at: None,
                });
                out.push((row.id, Action::Send));
            }
            (Decision::DeferUntil(until), why) => {
                // `decide_with_why` names a reason for every deferral; the quiet hours reason is
                // the safe answer for a build where it did not.
                let reason = why.map_or(defer_reason::QUIET_HOURS, defer_reason_key);
                out.push((row.id, Action::Defer { until, reason }));
            }
            (Decision::Skip(reason), _) => {
                out.push((row.id, Action::Skip(skip_reason_key(reason))));
            }
        }
    }
    out
}

/// One row's outcome, ready to write.
#[derive(Debug, Clone, Default)]
struct Outcome {
    id: Uuid,
    state: &'static str,
    send_after: Option<DateTime<Utc>>,
    sent_at: Option<DateTime<Utc>>,
    skip_reason: Option<String>,
    defer_reason: Option<String>,
    last_error: Option<String>,
    provider_ref: Option<String>,
    indexed_at: Option<DateTime<Utc>>,
    /// The claim ended without a real send attempt (held back, skipped or failed by the rules, or
    /// released unsent), so its attempt is given back.
    give_back: bool,
    /// The Messages thread could not be told about this sent notice this time.
    index_failed: bool,
}

/// Statement 3: write every outcome at once. Only rows this tick holds (`sending`) or only needs
/// to mark indexed (`sent`) are touched.
async fn write_outcomes(pool: &PgPool, outcomes: &[Outcome]) -> Result<u64, sqlx::Error> {
    let ids: Vec<Uuid> = outcomes.iter().map(|o| o.id).collect();
    let states: Vec<String> = outcomes.iter().map(|o| o.state.to_owned()).collect();
    let send_after: Vec<Option<DateTime<Utc>>> = outcomes.iter().map(|o| o.send_after).collect();
    let sent_at: Vec<Option<DateTime<Utc>>> = outcomes.iter().map(|o| o.sent_at).collect();
    let skip_reason: Vec<Option<String>> = outcomes.iter().map(|o| o.skip_reason.clone()).collect();
    let defer_reason: Vec<Option<String>> =
        outcomes.iter().map(|o| o.defer_reason.clone()).collect();
    let last_error: Vec<Option<String>> = outcomes.iter().map(|o| o.last_error.clone()).collect();
    let provider_ref: Vec<Option<String>> =
        outcomes.iter().map(|o| o.provider_ref.clone()).collect();
    let indexed_at: Vec<Option<DateTime<Utc>>> = outcomes.iter().map(|o| o.indexed_at).collect();
    let give_back: Vec<bool> = outcomes.iter().map(|o| o.give_back).collect();
    let index_failed: Vec<bool> = outcomes.iter().map(|o| o.index_failed).collect();
    let mut conn = pool.acquire().await?;
    let result = sqlx::query(WRITE_SQL)
        .bind(ids)
        .bind(states)
        .bind(send_after)
        .bind(sent_at)
        .bind(skip_reason)
        .bind(defer_reason)
        .bind(last_error)
        .bind(provider_ref)
        .bind(indexed_at)
        .bind(give_back)
        .bind(index_failed)
        .execute(&mut *conn)
        .await?;
    Ok(result.rows_affected())
}

/// The template values stored on a row, as text.
fn values_of(vars: &Value) -> Vec<String> {
    vars.as_array()
        .map(|a| {
            a.iter()
                .map(|v| v.as_str().unwrap_or_default().to_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// One relay machine's scheduler.
#[derive(Clone)]
pub struct Scheduler {
    pool: PgPool,
    deps: Arc<NoticeDeps>,
    timeouts: Timeouts,
}

impl Scheduler {
    /// A scheduler over the app pool and its parts, with the default [`Timeouts`].
    pub fn new(pool: PgPool, deps: Arc<NoticeDeps>) -> Self {
        Self {
            pool,
            deps,
            timeouts: Timeouts::default(),
        }
    }

    /// The same scheduler with other time limits on the outside parts (tests use short ones).
    #[must_use]
    pub fn with_timeouts(mut self, timeouts: Timeouts) -> Self {
        self.timeouts = timeouts;
        self
    }

    /// One tick: take the lock, send what is due, release the lock.
    pub async fn tick(&self) -> Result<TickReport, TickError> {
        let Some(lock) = LeaderLock::try_acquire(&self.pool).await? else {
            return Ok(TickReport::default());
        };
        let result = self.run().await;
        lock.release().await;
        result.map(|mut report| {
            report.ran = true;
            report
        })
    }

    fn now_for(&self, business: Option<Uuid>) -> DateTime<Utc> {
        match business {
            Some(b) => self.deps.clock.now_for(b),
            None => self.deps.clock.now(),
        }
    }

    async fn run(&self) -> Result<TickReport, TickError> {
        let now = self.deps.clock.now();
        let rules = {
            let mut conn = self.pool.acquire().await?;
            load_rules(&mut conn).await?
        };

        let batch = claim(&self.pool, now, MAX_PER_TICK).await?;
        let mut report = TickReport::default();
        if batch.is_empty() {
            return Ok(report);
        }
        let batch_len = batch.len();
        let (due, reindex): (Vec<Claimed>, Vec<Claimed>) =
            batch.into_iter().partition(|r| r.work == "send");
        report.claimed = due.len();

        // Everything up to the first send can fail and be undone: nothing has left the building.
        let planned = match self.decide_all(&rules, now, &due).await {
            Ok(planned) => planned,
            Err(error) => {
                let ids: Vec<Uuid> = due.iter().map(|r| r.id).collect();
                release(&self.pool, &ids).await;
                return Err(error);
            }
        };

        let mut outcomes: Vec<Outcome> = Vec::with_capacity(batch_len);
        let mut to_send: Vec<(Uuid, Option<Uuid>, SendRequest)> = Vec::new();
        let by_id: HashMap<Uuid, usize> = due.iter().enumerate().map(|(i, r)| (r.id, i)).collect();
        for (id, action) in planned {
            let Some(row) = by_id.get(&id).map(|i| &due[*i]) else {
                continue;
            };
            match action {
                Action::Send => match self.request_for(row) {
                    Some(request) => to_send.push((id, row.business_id, request)),
                    None => {
                        report.failed += 1;
                        outcomes.push(Outcome {
                            id,
                            state: "failed",
                            skip_reason: Some("unknown_kind".into()),
                            last_error: Some("this build cannot send that kind of notice".into()),
                            give_back: true,
                            ..Outcome::default()
                        });
                    }
                },
                Action::Defer { until, reason } => {
                    report.deferred += 1;
                    outcomes.push(Outcome {
                        id,
                        state: "deferred",
                        send_after: Some(until),
                        defer_reason: Some(reason.to_owned()),
                        give_back: true,
                        ..Outcome::default()
                    });
                }
                Action::Skip(reason) => {
                    report.skipped += 1;
                    outcomes.push(Outcome {
                        id,
                        state: "skipped",
                        skip_reason: Some(reason.to_owned()),
                        give_back: true,
                        ..Outcome::default()
                    });
                }
                Action::Fail(reason) => {
                    report.failed += 1;
                    outcomes.push(Outcome {
                        id,
                        state: "failed",
                        skip_reason: Some(reason.to_owned()),
                        give_back: true,
                        ..Outcome::default()
                    });
                }
            }
        }

        for (outcome, kind) in self.send_all(to_send).await {
            match kind {
                SentKind::Sent => report.sent += 1,
                SentKind::Retried => report.retried += 1,
                SentKind::Skipped => report.skipped += 1,
                SentKind::Failed => report.failed += 1,
            }
            if outcome.indexed_at.is_some() {
                report.indexed += 1;
            }
            outcomes.push(outcome);
        }

        // Sent notices the thread was not told about on an earlier tick.
        for outcome in self.reindex_all(&reindex).await {
            if outcome.indexed_at.is_some() {
                report.indexed += 1;
            }
            outcomes.push(outcome);
        }

        self.write_with_retries(&outcomes).await?;
        Ok(report)
    }

    /// Statement 2 and the facts, then the decisions.
    async fn decide_all(
        &self,
        rules: &NoticeRules,
        now: DateTime<Utc>,
        due: &[Claimed],
    ) -> Result<Vec<(Uuid, Action)>, TickError> {
        if due.is_empty() {
            return Ok(Vec::new());
        }
        let mut people: Vec<String> = due.iter().map(|r| r.person_key.clone()).collect();
        people.sort_unstable();
        people.dedup();
        let since = now - ChronoDuration::days(HISTORY_DAYS);
        let mut conn = self.pool.acquire().await?;
        let rows: Vec<HistoryRow> = sqlx::query_as(HISTORY_SQL)
            .bind(&people)
            .bind(since)
            .fetch_all(&mut *conn)
            .await?;
        drop(conn);
        let mut history: HashMap<String, Vec<Sent>> = HashMap::new();
        for (person, kind, at, opened_at) in rows {
            match parse_kind(&kind) {
                Some(kind) => history.entry(person).or_default().push(Sent {
                    kind,
                    at,
                    opened_at,
                }),
                None => tracing::warn!(kind, "a sent notice of an unknown kind is not counted"),
            }
        }

        let probes: Vec<FactsProbe> = due
            .iter()
            .filter_map(|r| {
                Some(FactsProbe {
                    notice: r.id,
                    person_key: r.person_key.clone(),
                    business_id: r.business_id,
                    kind: parse_kind(&r.kind)?,
                    supersede_key: r.supersede_key.clone(),
                })
            })
            .collect();
        // Bounded: this tick holds the advisory lock and the claimed rows while it waits.
        let facts = tokio::time::timeout(self.timeouts.facts, self.deps.facts.facts(&probes))
            .await
            .map_err(|_| TickError::Port("the facts source did not answer in time".to_owned()))?
            .map_err(TickError::Port)?;
        if let Some(missing) = probes.iter().find(|p| !facts.contains_key(&p.notice)) {
            return Err(TickError::Port(format!(
                "the facts source gave no answer for notice {}",
                missing.notice
            )));
        }
        let clock = Arc::clone(&self.deps.clock);
        let now_for = move |business: Option<Uuid>| match business {
            Some(b) => clock.now_for(b),
            None => clock.now(),
        };
        let refs: Vec<&Claimed> = due.iter().collect();
        Ok(plan(rules, &refs, &facts, &mut history, &now_for))
    }

    /// The request for a row, with the token its claim minted.
    fn request_for(&self, row: &Claimed) -> Option<SendRequest> {
        let kind = parse_kind(&row.kind)?;
        let template = template_for(kind)?;
        let token = row.token.clone()?;
        Some(SendRequest {
            notice: row.id,
            person_key: row.person_key.clone(),
            business_id: row.business_id,
            kind,
            template: template.name,
            vars: values_of(&row.vars),
            link: link_for(&self.deps.portal_host, &token),
            token,
            attempt: row.attempts,
        })
    }

    /// Send up to [`SEND_PARALLEL`] at a time. Each send is bounded in time and survives a panic in
    /// the sender; a send that times out or panics is failed, never retried (it may have gone).
    ///
    /// If every send of a chunk timed out the sender is not answering: the notices not yet handed
    /// to it go back to `pending` uncounted instead of each waiting out its own timeout while this
    /// tick holds the lock.
    async fn send_all(
        &self,
        to_send: Vec<(Uuid, Option<Uuid>, SendRequest)>,
    ) -> Vec<(Outcome, SentKind)> {
        let mut done = Vec::with_capacity(to_send.len());
        let mut waiting = to_send.into_iter();
        loop {
            let chunk: Vec<_> = waiting.by_ref().take(SEND_PARALLEL).collect();
            if chunk.is_empty() {
                break;
            }
            let mut sends = Vec::with_capacity(chunk.len());
            for (id, business, request) in chunk {
                sends.push(self.send_one(id, business, request));
            }
            let results = futures_util::future::join_all(sends).await;
            let all_timed_out = results.iter().all(|(_, _, timed_out)| *timed_out);
            done.extend(
                results
                    .into_iter()
                    .map(|(outcome, kind, _)| (outcome, kind)),
            );
            if all_timed_out {
                for (id, _, _) in waiting.by_ref() {
                    done.push((
                        Outcome {
                            id,
                            state: "pending",
                            last_error: Some(
                                "the sender was not answering; held for the next tick".to_owned(),
                            ),
                            give_back: true,
                            ..Outcome::default()
                        },
                        SentKind::Retried,
                    ));
                }
                break;
            }
        }
        done
    }

    /// One send. The last value is `true` when the sender did not answer in time.
    async fn send_one(
        &self,
        id: Uuid,
        business: Option<Uuid>,
        request: SendRequest,
    ) -> (Outcome, SentKind, bool) {
        let sent = tokio::time::timeout(
            self.timeouts.send,
            AssertUnwindSafe(self.deps.sender.send(&request)).catch_unwind(),
        )
        .await;
        let timed_out = sent.is_err();
        let outcome = match sent {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(_)) => SendOutcome::Fail {
                reason: "sender_panicked".into(),
                error: "the sender stopped with an internal error".into(),
            },
            Err(_) => SendOutcome::Fail {
                reason: "send_timed_out".into(),
                error: "the sender did not answer in time; the notice may or may not have gone"
                    .into(),
            },
        };
        let now = self.now_for(business);
        let (done, kind) = match outcome {
            SendOutcome::Sent { provider_ref } => {
                let mut done = Outcome {
                    id,
                    state: "sent",
                    sent_at: Some(now),
                    provider_ref,
                    ..Outcome::default()
                };
                if self.index_sent(&request, now).await == IndexResult::Done {
                    done.indexed_at = Some(now);
                } else {
                    done.index_failed = true;
                }
                (done, SentKind::Sent)
            }
            SendOutcome::Retry { error, .. } if request.attempt >= MAX_SEND_ATTEMPTS => (
                // The scheduler enforces the attempt limit; it does not rely on the sender to.
                Outcome {
                    id,
                    state: "failed",
                    skip_reason: Some("attempts_exhausted".to_owned()),
                    last_error: Some(truncate(&error)),
                    ..Outcome::default()
                },
                SentKind::Failed,
            ),
            SendOutcome::Retry { after, error } => {
                let wait =
                    ChronoDuration::from_std(after).unwrap_or_else(|_| ChronoDuration::minutes(5));
                (
                    Outcome {
                        id,
                        state: "pending",
                        send_after: Some(now + wait),
                        last_error: Some(truncate(&error)),
                        ..Outcome::default()
                    },
                    SentKind::Retried,
                )
            }
            SendOutcome::Skip { reason } => (
                Outcome {
                    id,
                    state: "skipped",
                    skip_reason: Some(truncate_reason(&reason)),
                    ..Outcome::default()
                },
                SentKind::Skipped,
            ),
            SendOutcome::Fail { reason, error } => (
                Outcome {
                    id,
                    state: "failed",
                    skip_reason: Some(truncate_reason(&reason)),
                    last_error: Some(truncate(&error)),
                    ..Outcome::default()
                },
                SentKind::Failed,
            ),
        };
        (done, kind, timed_out)
    }

    /// Tell the Messages thread a notice went out, bounded by the index timeout. Anything but
    /// [`IndexResult::Done`] leaves the row unindexed, and a later tick tries again (up to
    /// [`MAX_INDEX_ATTEMPTS`] times).
    async fn index_sent(&self, request: &SendRequest, sent_at: DateTime<Utc>) -> IndexResult {
        let Some(template) = template_for(request.kind) else {
            return IndexResult::Failed;
        };
        let body = {
            let values: Vec<&str> = request.vars.iter().map(String::as_str).collect();
            render_body(template, &values).unwrap_or_else(|_| template.body.to_owned())
        };
        let notice = IndexedNotice {
            notice: request.notice,
            business_id: request.business_id,
            person_key: request.person_key.clone(),
            kind: request.kind,
            template: template.name,
            body,
            sent_at,
        };
        match tokio::time::timeout(self.timeouts.index, self.deps.index.index_notice(&notice)).await
        {
            Ok(Ok(())) => IndexResult::Done,
            Ok(Err(error)) => {
                tracing::warn!(notice = %request.notice, %error, "could not index a sent notice, will retry");
                IndexResult::Failed
            }
            Err(_) => {
                tracing::warn!(notice = %request.notice, "the Messages index did not answer in time, will retry");
                IndexResult::TimedOut
            }
        }
    }

    /// Index a sent notice read back from the ledger.
    async fn index_row(&self, row: &Claimed) -> IndexResult {
        let (Some(kind), Some(sent_at)) = (parse_kind(&row.kind), row.sent_at) else {
            return IndexResult::Failed;
        };
        let Some(template) = template_for(kind) else {
            return IndexResult::Failed;
        };
        let request = SendRequest {
            notice: row.id,
            person_key: row.person_key.clone(),
            business_id: row.business_id,
            kind,
            template: template.name,
            vars: values_of(&row.vars),
            token: String::new(),
            link: String::new(),
            attempt: row.attempts,
        };
        self.index_sent(&request, sent_at).await
    }

    /// Tell the Messages thread about sent notices it missed on an earlier tick, [`SEND_PARALLEL`]
    /// at a time. It stops when a whole chunk timed out (the index is not answering) or after three
    /// index timeouts in total, so a hung index cannot hold this tick. Every row tried gets an
    /// outcome: indexed, or a counted failure (so a row that never indexes is left alone after
    /// [`MAX_INDEX_ATTEMPTS`] and cannot starve newer ones).
    async fn reindex_all(&self, rows: &[Claimed]) -> Vec<Outcome> {
        let mut outcomes = Vec::with_capacity(rows.len());
        let started = tokio::time::Instant::now();
        let budget = self.timeouts.index * 3;
        for chunk in rows.chunks(SEND_PARALLEL) {
            if started.elapsed() >= budget {
                break;
            }
            let mut calls = Vec::with_capacity(chunk.len());
            for row in chunk {
                calls.push(self.index_row(row));
            }
            let results = futures_util::future::join_all(calls).await;
            let all_timed_out = results.iter().all(|r| *r == IndexResult::TimedOut);
            for (row, result) in chunk.iter().zip(results) {
                outcomes.push(Outcome {
                    id: row.id,
                    state: "sent",
                    sent_at: row.sent_at,
                    indexed_at: (result == IndexResult::Done)
                        .then(|| self.now_for(row.business_id)),
                    index_failed: result != IndexResult::Done,
                    ..Outcome::default()
                });
            }
            if all_timed_out {
                break;
            }
        }
        outcomes
    }

    /// Statement 3, tried [`WRITE_TRIES`] times: the sends already happened, so losing the record
    /// would leave sent notices looking stuck.
    async fn write_with_retries(&self, outcomes: &[Outcome]) -> Result<(), TickError> {
        if outcomes.is_empty() {
            return Ok(());
        }
        let mut last = None;
        for attempt in 1..=WRITE_TRIES {
            match write_outcomes(&self.pool, outcomes).await {
                Ok(_) => return Ok(()),
                Err(error) => {
                    tracing::error!(%error, attempt, rows = outcomes.len(), "could not write notice outcomes");
                    last = Some(error);
                    tokio::time::sleep(Duration::from_millis(200 * u64::from(attempt))).await;
                }
            }
        }
        Err(TickError::Database(last.unwrap_or(sqlx::Error::PoolClosed)))
    }
}

/// How one call to the Messages index ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IndexResult {
    Done,
    Failed,
    TimedOut,
}

/// How a send ended, for the tick report.
enum SentKind {
    Sent,
    Retried,
    Skipped,
    Failed,
}

fn truncate(text: &str) -> String {
    text.chars().take(500).collect()
}

fn truncate_reason(text: &str) -> String {
    let reason: String = text.chars().take(64).collect();
    if reason.is_empty() {
        "unknown".to_owned()
    } else {
        reason
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveTime;
    use ss_notices::NoticeKind;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().expect("test instant")
    }

    fn row(id: u128, person: &str, kind: &str) -> Claimed {
        Claimed {
            id: Uuid::from_u128(id),
            person_key: person.into(),
            business_id: None,
            kind: kind.into(),
            vars: serde_json::json!([]),
            supersede_key: format!("k{id}"),
            send_after: at("2026-12-10T08:00:00Z"),
            attempts: 1,
            token: Some("t".repeat(43)),
            sent_at: None,
            work: "send".into(),
        }
    }

    fn open_facts() -> Facts {
        Facts {
            consent: true,
            on_stop_list: false,
            test_mode: false,
            template_approved: true,
            already_seen: false,
        }
    }

    fn facts_for(rows: &[&Claimed]) -> HashMap<NoticeId, Facts> {
        rows.iter().map(|r| (r.id, open_facts())).collect()
    }

    #[test]
    fn a_second_notice_for_one_person_waits_for_the_first_inside_one_tick() {
        let rules = NoticeRules::default();
        let first = row(1, "27825550142", "preview_ready");
        let second = row(2, "27825550142", "new_message");
        let rows = [&first, &second];
        let now = at("2026-12-10T08:00:00Z"); // 10:00 in Johannesburg
        let plan = plan(
            &rules,
            &rows,
            &facts_for(&rows),
            &mut HashMap::new(),
            &|_| now,
        );
        assert_eq!(plan[0].1, Action::Send);
        assert_eq!(
            plan[1].1,
            Action::Defer {
                until: now + ChronoDuration::minutes(120),
                reason: defer_reason::WAITING_FOR_EARLIER
            }
        );
    }

    #[test]
    fn people_do_not_share_history() {
        let rules = NoticeRules::default();
        let a = row(1, "27825550142", "preview_ready");
        let b = row(2, "27825550143", "preview_ready");
        let rows = [&a, &b];
        let now = at("2026-12-10T08:00:00Z");
        let plan = plan(
            &rules,
            &rows,
            &facts_for(&rows),
            &mut HashMap::new(),
            &|_| now,
        );
        assert_eq!(plan[0].1, Action::Send);
        assert_eq!(plan[1].1, Action::Send);
    }

    #[test]
    fn quiet_hours_and_daily_cap_name_their_reason() {
        let rules = NoticeRules::default();
        // 17:30 UTC is 19:30 in Johannesburg: quiet.
        let late = at("2026-12-10T17:30:00Z");
        let r = row(1, "27825550142", "preview_ready");
        let rows = [&r];
        let planned = plan(
            &rules,
            &rows,
            &facts_for(&rows),
            &mut HashMap::new(),
            &|_| late,
        );
        assert_eq!(
            planned[0].1,
            Action::Defer {
                until: at("2026-12-11T06:00:00Z"),
                reason: defer_reason::QUIET_HOURS
            }
        );

        // Two already sent today and a critical third: waits for tomorrow, and says it is the cap.
        let noon = at("2026-12-10T10:00:00Z");
        let mut history = HashMap::new();
        history.insert(
            "27825550142".to_owned(),
            vec![
                Sent {
                    kind: NoticeKind::NewMessage,
                    at: at("2026-12-10T06:00:00Z"),
                    opened_at: Some(at("2026-12-10T06:05:00Z")),
                },
                Sent {
                    kind: NoticeKind::NewMessage,
                    at: at("2026-12-10T08:00:00Z"),
                    opened_at: Some(at("2026-12-10T08:05:00Z")),
                },
            ],
        );
        let planned = plan(&rules, &rows, &facts_for(&rows), &mut history, &|_| noon);
        assert_eq!(
            planned[0].1,
            Action::Defer {
                until: at("2026-12-11T06:00:00Z"),
                reason: defer_reason::DAILY_CAP
            }
        );
    }

    #[test]
    fn skips_name_the_decide_reason() {
        let rules = NoticeRules::default();
        let r = row(1, "27825550142", "preview_ready");
        let rows = [&r];
        let now = at("2026-12-10T08:00:00Z");
        let mut facts = facts_for(&rows);
        facts.get_mut(&r.id).unwrap().on_stop_list = true;
        let planned = plan(&rules, &rows, &facts, &mut HashMap::new(), &|_| now);
        assert_eq!(planned[0].1, Action::Skip("stop_list"));
    }

    #[test]
    fn a_row_of_an_unknown_kind_is_failed_not_guessed() {
        let rules = NoticeRules::default();
        let r = row(1, "27825550142", "carrier_pigeon");
        let rows = [&r];
        let now = at("2026-12-10T08:00:00Z");
        let planned = plan(
            &rules,
            &rows,
            &facts_for(&rows),
            &mut HashMap::new(),
            &|_| now,
        );
        assert_eq!(planned[0].1, Action::Fail("unknown_kind"));
    }

    #[test]
    fn default_rules_are_what_the_reason_helper_assumes() {
        let rules = NoticeRules::default();
        assert_eq!(rules.max_per_day, 2);
        assert_eq!(rules.quiet_to, NaiveTime::from_hms_opt(8, 0, 0).unwrap());
    }
}
