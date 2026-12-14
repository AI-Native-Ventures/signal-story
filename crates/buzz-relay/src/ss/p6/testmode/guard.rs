//! The one guard every effect passes through while test mode exists.
//!
//! [`guard`] answers [`Guard::Proceed`] (do it for real) or [`Guard::Suppressed`] (do nothing, the
//! effect was recorded instead). It is suppressed when ANY of three things says so:
//!
//! * the global switch (`testmode.global`),
//! * the agent's own switch (`testmode.agent.<slug>`),
//! * the job's stamp, `ss_agent_jobs.test_mode_at_claim`, when the effect belongs to a job (see
//!   [`guard_for_job`]). The stamp is set when the job is claimed ([`stamp_claim`]) and never taken
//!   off, so switching test mode off in the middle of a job does not let half-test work go live;
//!   switching it ON in the middle blocks the next effect (the switches are read for every effect).
//!
//! The decision itself is Phase 2's `testmode::decide`; this module only adds where the answers
//! come from and what a suppression leaves behind: one `ss_test_effects` row and one
//! `test.suppressed` activity line, written in the caller's transaction, so what the activity log
//! filter shows is exactly what would have happened.
//!
//! The switches are read for every effect and never cached: a stale answer on another relay machine
//! would let one effect through after test mode was switched on, and an effect is rare (a few
//! hundred a day), so the cost is two primary key probes of `ss_settings`.
//!
//! Fail closed: when a switch or the job cannot be read the error propagates and the effect must
//! not run.

use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use buzz_core::ss::jobs::AgentSlug;
use buzz_core::ss::p2_runtime::{testmode_agent_key, TESTMODE_GLOBAL_KEY};
use buzz_core::ss::testmode::{decide, Decision};
use buzz_db::ss_p6::test_effects as store;

use super::effects::EffectKind;
use crate::ss::activity::{self, Entry, Target};
use crate::ss::p6::failures::agent_actor;
use crate::ss::settings::{self, SettingError};

/// The longest summary a suppressed effect records.
const MAX_SUMMARY_CHARS: usize = 200;

/// What the guard decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guard {
    /// Do it for real.
    Proceed,
    /// Do nothing: the effect was recorded as `ss_test_effects` row `id` instead.
    Suppressed {
        /// The row that records it.
        id: i64,
    },
}

impl Guard {
    /// True when the effect was suppressed.
    pub fn is_suppressed(self) -> bool {
        matches!(self, Guard::Suppressed { .. })
    }
}

/// Who is doing the effect and what it is, for the record.
#[derive(Debug, Clone)]
pub struct EffectCtx<'a> {
    /// The agent doing it.
    pub agent: AgentSlug,
    /// The job it belongs to, when it belongs to one.
    pub job_id: Option<Uuid>,
    /// The relay clock's now (never the system clock: the test clock moves it).
    pub now: DateTime<Utc>,
    /// One plain sentence of what would have happened, at most 200 characters. No secret, and not
    /// the text of a message.
    pub summary: &'a str,
    /// Typed facts about it (ids, amounts in cents). A JSON object.
    pub details: Value,
}

/// Why the guard could not answer.
#[derive(Debug, thiserror::Error)]
pub enum GuardError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// A switch could not be read.
    #[error("test mode setting error: {0}")]
    Setting(#[from] SettingError),
    /// The activity line could not be written.
    #[error("activity error: {0}")]
    Activity(#[from] activity::ActivityError),
    /// There is no such job.
    #[error("no such job")]
    NoSuchJob,
    /// The job belongs to another agent than the effect says.
    #[error("the job belongs to another agent")]
    WrongAgent,
}

/// The two switches: (global, this agent's).
pub async fn switches(
    conn: &mut PgConnection,
    agent: AgentSlug,
) -> Result<(bool, bool), SettingError> {
    let global = settings::get_conn(&mut *conn, TESTMODE_GLOBAL_KEY)
        .await?
        .as_bool()
        .unwrap_or(false);
    let agent_on = settings::get_conn(&mut *conn, testmode_agent_key(agent))
        .await?
        .as_bool()
        .unwrap_or(false);
    Ok((global, agent_on))
}

/// Ask whether `kind` may really happen. `stamped` is the job's test mode stamp (`false` for an
/// effect that belongs to no job).
async fn guard_with(
    conn: &mut PgConnection,
    kind: EffectKind,
    ctx: &EffectCtx<'_>,
    stamped: bool,
) -> Result<Guard, GuardError> {
    let (global, agent_on) = switches(&mut *conn, ctx.agent).await?;
    // The job's stamp counts as the agent's own switch having been on.
    if decide(global, agent_on || stamped, kind.effect()) == Decision::Run {
        return Ok(Guard::Proceed);
    }
    let summary: String = ctx.summary.chars().take(MAX_SUMMARY_CHARS).collect();
    let summary = if summary.trim().is_empty() {
        kind.as_str().replace('_', " ")
    } else {
        summary
    };
    let details = if ctx.details.is_object() {
        ctx.details.clone()
    } else {
        json!({})
    };
    let id = store::insert(
        &mut *conn,
        ctx.now,
        ctx.agent.as_str(),
        ctx.job_id,
        kind.as_str(),
        &summary,
        &details,
    )
    .await?;
    let actor = agent_actor(&mut *conn, ctx.agent.as_str()).await?;
    activity::record(
        &mut *conn,
        Entry {
            actor,
            action: "test.suppressed",
            target: Target::new("agent", ctx.agent.as_str()),
            details: json!({
                "effect": kind.as_str(),
                "effectId": id,
                "jobId": ctx.job_id,
                "summary": summary,
                "details": details,
                "byStamp": stamped && !global && !agent_on,
            }),
        },
    )
    .await?;
    Ok(Guard::Suppressed { id })
}

/// The guard for an effect that belongs to no job (a rule, a schedule, an admin's click). Reads the
/// global switch and the agent's switch.
pub async fn guard(
    conn: &mut PgConnection,
    kind: EffectKind,
    ctx: EffectCtx<'_>,
) -> Result<Guard, GuardError> {
    guard_with(conn, kind, &ctx, false).await
}

/// The guard for an effect of a job: the switches and the job's stamp. `ctx.job_id` is set from
/// `job_id`; the agent must be the job's own.
pub async fn guard_for_job(
    conn: &mut PgConnection,
    job_id: Uuid,
    kind: EffectKind,
    mut ctx: EffectCtx<'_>,
) -> Result<Guard, GuardError> {
    let (job_agent, stamped) = store::job_stamp(&mut *conn, job_id)
        .await?
        .ok_or(GuardError::NoSuchJob)?;
    if job_agent != ctx.agent.as_str() {
        return Err(GuardError::WrongAgent);
    }
    ctx.job_id = Some(job_id);
    guard_with(conn, kind, &ctx, stamped).await
}

/// Stamp a job that was just claimed: `true` when test mode is on for its agent right now (the
/// global switch or the agent's). The stamp only turns on. The job claim calls this in its own
/// transaction, so the stamp and the claim commit together.
pub async fn stamp_claim(
    conn: &mut PgConnection,
    job_id: Uuid,
    agent: AgentSlug,
) -> Result<bool, GuardError> {
    let (job_agent, _) = store::job_stamp(&mut *conn, job_id)
        .await?
        .ok_or(GuardError::NoSuchJob)?;
    if job_agent != agent.as_str() {
        return Err(GuardError::WrongAgent);
    }
    let (global, agent_on) = switches(&mut *conn, agent).await?;
    store::stamp_claim(&mut *conn, job_id, global || agent_on)
        .await?
        .ok_or(GuardError::NoSuchJob)
}
