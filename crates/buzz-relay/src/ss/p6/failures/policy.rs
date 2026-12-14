//! What happens when a job fails: retry twice (60 seconds, then 300), then a person is told.
//!
//! [`decide`] is the pure rule. [`on_job_failed`] applies it for one failed run: on a retry it says
//! when the job may run again; on the last failure it raises ONE "Needs a person" item (or only
//! records a skip, per the setting) and writes ONE `ss_alerts` row, in the caller's transaction, so
//! the job's failure, the item and the alert commit or roll back together.
//!
//! Cost shape: three setting probes (primary key reads), one history probe over this job's alert
//! rows (one target), one upsert of the alert row through the partial unique index
//! `ss_alerts_one_open` and, on the first Final only, one ask and one activity line. Nothing scans.

use chrono::{DateTime, Duration, Utc};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use super::{agent_actor, AskPort, FailureError, JobFailedAsk};
use crate::ss::activity::{self, Entry, Target};
use crate::ss::settings;

/// The settings this policy reads (registered in `buzz_core::ss::p6::settings`).
const RETRIES_KEY: &str = "failures.retries";
const THEN_NEEDS_PERSON_KEY: &str = "failures.then_needs_person";
const ALERT_WHATSAPP_KEY: &str = "failures.alert_whatsapp";

/// The alert kind a job that failed for good raises (one open alert for each job).
pub const JOB_FAILED_ALERT: &str = "job_failed";

/// The wait before each retry: after the first failed run 60 seconds, after the second 300. A
/// third retry or more (the setting allows up to five) waits 300 seconds again.
pub const RETRY_DELAYS_SECONDS: [i64; 2] = [60, 300];

/// A job that just failed, as much of it as this policy needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedJob {
    /// The job's id.
    pub id: Uuid,
    /// The agent that ran it.
    pub agent_slug: String,
    /// The job type.
    pub job_type: String,
    /// The business it is about.
    pub business_id: Option<Uuid>,
    /// Why the run failed (a short code, never free text from a page).
    pub code: String,
}

impl FailedJob {
    /// A failed job from its queue row and the code of the failed run.
    pub fn from_row(row: &buzz_db::ss_agent_jobs::JobRow, code: &str) -> Self {
        Self {
            id: row.id,
            agent_slug: row.agent_slug.clone(),
            job_type: row.job_type.clone(),
            business_id: row.business_id,
            code: code.to_owned(),
        }
    }
}

/// What to do with a failed run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// Run it again, not before this time.
    Retry {
        /// The earliest the job may be claimed again.
        not_before: DateTime<Utc>,
    },
    /// No more runs. A person has been told (or the failure was skipped, per the setting).
    Final,
}

/// The wait before the retry that follows failed run number `attempt` (counted from 1).
pub fn retry_delay(attempt: u32) -> Duration {
    let index = usize::try_from(attempt.max(1) - 1).unwrap_or(usize::MAX);
    let seconds = RETRY_DELAYS_SECONDS
        .get(index)
        .copied()
        .unwrap_or(RETRY_DELAYS_SECONDS[RETRY_DELAYS_SECONDS.len() - 1]);
    Duration::seconds(seconds)
}

/// The rule: failed run number `attempt` (from 1) is retried while it is no more than `retries`.
pub fn decide(attempt: u32, retries: u32, now: DateTime<Utc>) -> Failure {
    if attempt.max(1) <= retries {
        Failure::Retry {
            not_before: now + retry_delay(attempt),
        }
    } else {
        Failure::Final
    }
}

/// Apply the policy to one failed run of `job`. `attempt` is the number of the run that failed,
/// counted from 1. Idempotent for the last failure: a second call for the same job raises no second
/// item and no second activity line.
///
/// A failure of the ask port propagates (the caller rolls back and the job fails again next time):
/// nothing is swallowed.
pub async fn on_job_failed(
    conn: &mut PgConnection,
    asks: &dyn AskPort,
    now: DateTime<Utc>,
    job: &FailedJob,
    attempt: u32,
) -> Result<Failure, FailureError> {
    let retries = settings::get_conn(&mut *conn, RETRIES_KEY)
        .await?
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0);
    let failure = decide(attempt, retries, now);
    if matches!(failure, Failure::Retry { .. }) {
        return Ok(failure);
    }

    let then_needs_person = settings::get_conn(&mut *conn, THEN_NEEDS_PERSON_KEY)
        .await?
        .as_bool()
        .unwrap_or(true);
    let alert_whatsapp = settings::get_conn(&mut *conn, ALERT_WHATSAPP_KEY)
        .await?
        .as_bool()
        .unwrap_or(true);

    // The follow-up (the ask, or the skip line) is recorded exactly once per job, whichever
    // outcome the setting asked for at the time. The marker lives on the alert rows of this job
    // and is read over ALL of them, cleared ones included: clearing the alert does not let a
    // repeat raise a second ask, and flipping `then_needs_person` between calls does not stack
    // the other outcome on top of the one already recorded.
    let (history_asked, history_skipped): (bool, bool) = sqlx::query_as(
        "SELECT COALESCE(bool_or(jsonb_exists(detail, 'asked')), false), \
                COALESCE(bool_or(jsonb_exists(detail, 'skipped')), false) \
           FROM ss_alerts WHERE kind = $1 AND target = $2",
    )
    .bind(JOB_FAILED_ALERT)
    .bind(job.id.to_string())
    .fetch_one(&mut *conn)
    .await?;
    let already_done = history_asked || history_skipped;

    // One alert for the job. It may already be open (the job queue raises `job_failed` when the third
    // run fails): then only the WhatsApp flag is added. The row stays locked until the commit, so two
    // callers at once take turns and the second sees what the first marked. A fresh row after a
    // clear carries the history markers forward, so the open row alone also says it is done.
    let mut detail = json!({
        "agent": job.agent_slug,
        "jobType": job.job_type,
        "code": job.code,
        "notifyWhatsapp": alert_whatsapp,
    });
    if history_asked {
        detail["asked"] = json!(true);
    }
    if history_skipped {
        detail["skipped"] = json!(true);
    }
    let (alert_id, asked, skipped): (Uuid, bool, bool) = sqlx::query_as(
        "INSERT INTO ss_alerts (kind, target, detail, created_at) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (kind, target) WHERE cleared_at IS NULL DO UPDATE \
             SET detail = ss_alerts.detail || jsonb_build_object('notifyWhatsapp', $5::boolean) \
         RETURNING id, jsonb_exists(detail, 'asked'), jsonb_exists(detail, 'skipped')",
    )
    .bind(JOB_FAILED_ALERT)
    .bind(job.id.to_string())
    .bind(&detail)
    .bind(now)
    .bind(alert_whatsapp)
    .fetch_one(&mut *conn)
    .await?;
    // The history read above cannot see a concurrent caller's uncommitted row; the upsert could
    // wait for it and return its markers, so the two are combined. Either done marker, from
    // either source, settles the outcome: nothing more is recorded.
    let done = already_done || asked || skipped;

    if !done && then_needs_person {
        asks.raise_job_failed(
            &mut *conn,
            &JobFailedAsk {
                job_id: job.id,
                agent_slug: job.agent_slug.clone(),
                job_type: job.job_type.clone(),
                business_id: job.business_id,
                code: job.code.clone(),
            },
        )
        .await
        .map_err(FailureError::Ask)?;
        mark(&mut *conn, alert_id, "asked").await?;
    } else if !done {
        let actor = agent_actor(&mut *conn, &job.agent_slug).await?;
        activity::record(
            &mut *conn,
            Entry {
                actor,
                action: "job.skipped",
                target: Target::new("job", job.id),
                details: json!({
                    "jobType": job.job_type,
                    "code": job.code,
                    "attempts": attempt,
                }),
            },
        )
        .await?;
        mark(&mut *conn, alert_id, "skipped").await?;
    }
    Ok(Failure::Final)
}

/// Record on the alert that its follow-up (the ask, or the skip line) was done.
async fn mark(conn: &mut PgConnection, alert_id: Uuid, what: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_alerts SET detail = detail || jsonb_build_object($2::text, true) WHERE id = $1",
    )
    .bind(alert_id)
    .bind(what)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("an instant")
            .with_timezone(&Utc)
    }

    #[test]
    fn two_retries_then_final() {
        let now = at("2026-12-10T08:00:00Z");
        assert_eq!(
            decide(1, 2, now),
            Failure::Retry {
                not_before: at("2026-12-10T08:01:00Z")
            }
        );
        assert_eq!(
            decide(2, 2, now),
            Failure::Retry {
                not_before: at("2026-12-10T08:05:00Z")
            }
        );
        assert_eq!(decide(3, 2, now), Failure::Final);
    }

    #[test]
    fn no_retries_means_the_first_failure_is_final() {
        assert_eq!(decide(1, 0, at("2026-12-10T08:00:00Z")), Failure::Final);
    }

    #[test]
    fn later_retries_keep_the_longer_wait() {
        assert_eq!(retry_delay(3), Duration::seconds(300));
        assert_eq!(retry_delay(5), Duration::seconds(300));
        assert_eq!(retry_delay(0), Duration::seconds(60));
    }
}
