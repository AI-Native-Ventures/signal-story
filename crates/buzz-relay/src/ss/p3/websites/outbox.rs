//! The website outbox: publishing work that must happen, survive a crash and be retried.
//!
//! Each row says "do `kind` for this version of this website": `commit_version` (push the files to
//! the repository), `publish_live` (upload to the host), `live_check` (look that the site answers)
//! and `payment_paid` (the first payment arrived, start going live). The same work for the same
//! version is queued once ([`enqueue`]). A worker takes due rows with [`claim`] (`FOR UPDATE SKIP
//! LOCKED`, so two workers never take the same row), does the work and ends each row with
//! [`complete`] or [`fail`].
//!
//! A failed run is retried after 1 minute, 5 minutes, 30 minutes, 2 hours and 6 hours. On the
//! fifth failure one alert is raised for the row (`ss_alerts`, kind `website_outbox_stuck`, target
//! the row id: at most one is open at a time) and the row keeps being retried every 6 hours until
//! it works or a person looks at it. A worker that dies while holding a row loses its claim after
//! [`CLAIM_LEASE_SECS`]; the next claim counts that as a failed run, so a row that kills its worker
//! cannot loop without reaching the alert. When the row finally works, its alert is cleared.
//!
//! Cost shape: enqueue is one probe of the unique `(website_id, kind, version_id)` index. The claim
//! reads only `ss_website_outbox_due_idx`, which holds queued and running rows and nothing else, so
//! it costs the same with 100,000 finished rows as with none (measured in the task report).
//! Complete and fail are by primary key; the alert is one insert or one probe of the open-alert
//! index.

use buzz_db::ss_previews::{self as db, OutboxRow};
use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

/// Seconds to wait after the 1st, 2nd, 3rd, 4th and 5th failure: 1 minute, 5 minutes, 30 minutes,
/// 2 hours, 6 hours. After the fifth the last delay repeats.
pub const BACKOFF_SECS: [i64; 5] = [60, 300, 1_800, 7_200, 21_600];

/// The failure after which one alert is raised.
pub const ALERT_AFTER_FAILURES: i32 = 5;

/// How long a claimed row stays claimed before another worker may take it, in seconds.
pub const CLAIM_LEASE_SECS: i64 = 600;

/// The `ss_alerts.kind` of a row that keeps failing.
pub const ALERT_KIND: &str = "website_outbox_stuck";

/// What the publisher has to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutboxKind {
    /// Commit a version's files to the website repository.
    CommitVersion,
    /// Publish a version to the host.
    PublishLive,
    /// Check that the live site answers.
    LiveCheck,
    /// The first payment arrived: start going live.
    PaymentPaid,
}

impl OutboxKind {
    /// The value stored in `ss_website_outbox.kind`.
    pub fn as_str(self) -> &'static str {
        match self {
            OutboxKind::CommitVersion => "commit_version",
            OutboxKind::PublishLive => "publish_live",
            OutboxKind::LiveCheck => "live_check",
            OutboxKind::PaymentPaid => "payment_paid",
        }
    }

    /// Parse a stored kind.
    pub fn parse(text: &str) -> Option<Self> {
        [
            OutboxKind::CommitVersion,
            OutboxKind::PublishLive,
            OutboxKind::LiveCheck,
            OutboxKind::PaymentPaid,
        ]
        .into_iter()
        .find(|k| k.as_str() == text)
    }
}

/// Where a row is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutboxState {
    /// Waiting for its time.
    Queued,
    /// A worker has it.
    Running,
    /// Done.
    Done,
}

impl OutboxState {
    fn parse(text: &str) -> Option<Self> {
        match text {
            "queued" => Some(OutboxState::Queued),
            "running" => Some(OutboxState::Running),
            "done" => Some(OutboxState::Done),
            _ => None,
        }
    }
}

/// Why an outbox call failed.
#[derive(Debug, thiserror::Error)]
pub enum OutboxError {
    /// The database failed.
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    /// A row holds a value the code does not know (the table checks them, so this is a bug).
    #[error("unexpected outbox row: {0}")]
    BadRow(String),
}

/// One row of work, with its enums parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutboxItem {
    /// The row id.
    pub id: Uuid,
    /// The website.
    pub website_id: Uuid,
    /// What to do.
    pub kind: OutboxKind,
    /// The version it is about.
    pub version_id: Uuid,
    /// Where the row is.
    pub state: OutboxState,
    /// How many runs failed so far.
    pub attempts: i32,
    /// When it may run next (while running: when the claim runs out).
    pub next_at: DateTime<Utc>,
    /// The code of the last failure.
    pub last_error_code: Option<String>,
}

impl TryFrom<OutboxRow> for OutboxItem {
    type Error = OutboxError;

    fn try_from(row: OutboxRow) -> Result<Self, OutboxError> {
        let kind = OutboxKind::parse(&row.kind)
            .ok_or_else(|| OutboxError::BadRow(format!("kind {:?}", row.kind)))?;
        let state = OutboxState::parse(&row.state)
            .ok_or_else(|| OutboxError::BadRow(format!("state {:?}", row.state)))?;
        Ok(OutboxItem {
            id: row.id,
            website_id: row.website_id,
            kind,
            version_id: row.version_id,
            state,
            attempts: row.attempts,
            next_at: row.next_at,
            last_error_code: row.last_error_code,
        })
    }
}

/// How long to wait after the `failures`-th failure (1 is the first), in seconds.
pub fn backoff_secs(failures: i32) -> i64 {
    let index = usize::try_from(failures.max(1) - 1).unwrap_or(0);
    BACKOFF_SECS
        .get(index)
        .or_else(|| BACKOFF_SECS.last())
        .copied()
        .unwrap_or(21_600)
}

/// Queue work once per `(website_id, kind, version_id)`. A second call returns the existing row
/// and `false`, whatever state that row is in (done work is not done again; use [`requeue`]).
pub async fn enqueue(
    conn: &mut PgConnection,
    website_id: Uuid,
    kind: OutboxKind,
    version_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(OutboxItem, bool), OutboxError> {
    let (row, created) =
        db::enqueue_outbox(conn, website_id, kind.as_str(), version_id, now).await?;
    Ok((OutboxItem::try_from(row)?, created))
}

/// Raise the one open alert of a row. `true` when it was newly raised.
async fn raise_alert(conn: &mut PgConnection, item: &OutboxItem) -> Result<bool, OutboxError> {
    let raised = sqlx::query(
        "INSERT INTO ss_alerts (kind, target, detail) VALUES ($1, $2, $3) ON CONFLICT DO NOTHING",
    )
    .bind(ALERT_KIND)
    .bind(item.id.to_string())
    .bind(json!({
        "outboxKind": item.kind.as_str(),
        "websiteId": item.website_id,
        "versionId": item.version_id,
        "attempts": item.attempts,
        "code": item.last_error_code,
    }))
    .execute(&mut *conn)
    .await?;
    Ok(raised.rows_affected() > 0)
}

/// Take up to `limit` due rows for a worker. Rows whose earlier claim ran out come back too, with
/// one more failed attempt, and raise their alert when that makes five.
pub async fn claim(
    conn: &mut PgConnection,
    now: DateTime<Utc>,
    limit: i64,
) -> Result<Vec<OutboxItem>, OutboxError> {
    let rows = db::claim_outbox(conn, now, limit, CLAIM_LEASE_SECS).await?;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let item = OutboxItem::try_from(row)?;
        if item.attempts >= ALERT_AFTER_FAILURES {
            raise_alert(conn, &item).await?;
        }
        items.push(item);
    }
    Ok(items)
}

/// A worker finished a row it holds. Clears the row's alert. `false` when the row is not running
/// (the claim ran out and someone else has it).
pub async fn complete(
    conn: &mut PgConnection,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, OutboxError> {
    if !db::complete_outbox(conn, id, now).await? {
        return Ok(false);
    }
    sqlx::query(
        "UPDATE ss_alerts SET cleared_at = $3 \
         WHERE kind = $1 AND target = $2 AND cleared_at IS NULL",
    )
    .bind(ALERT_KIND)
    .bind(id.to_string())
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(true)
}

/// What a failed run did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    /// The row after the failure.
    pub item: OutboxItem,
    /// True when this failure raised the row's alert (the fifth; never a second).
    pub alerted: bool,
}

/// A worker's run of a row it holds failed with `code` (a short code, never free text from a
/// stranger). The row is queued again after the backoff for its failure count, and the fifth
/// failure raises one alert. `None` when the row is not running.
pub async fn fail(
    conn: &mut PgConnection,
    id: Uuid,
    code: &str,
    now: DateTime<Utc>,
) -> Result<Option<Failed>, OutboxError> {
    let Some(row) = db::fail_outbox(conn, id, code, &BACKOFF_SECS, now).await? else {
        return Ok(None);
    };
    let item = OutboxItem::try_from(row)?;
    let alerted = if item.attempts >= ALERT_AFTER_FAILURES {
        raise_alert(conn, &item).await?
    } else {
        false
    };
    Ok(Some(Failed { item, alerted }))
}

/// Put a row back in the queue to run now, with its failures forgotten (an admin's "try again").
pub async fn requeue(
    conn: &mut PgConnection,
    id: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, OutboxError> {
    Ok(db::requeue_outbox(conn, id, now).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outbox_backoff_schedule() {
        let minutes: Vec<i64> = (1..=8).map(|n| backoff_secs(n) / 60).collect();
        // 1 minute, 5, 30, 2 hours, 6 hours, then 6 hours again.
        assert_eq!(minutes, vec![1, 5, 30, 120, 360, 360, 360, 360]);
        // Nonsense input never panics and never goes below the first step.
        assert_eq!(backoff_secs(0), 60);
        assert_eq!(backoff_secs(-4), 60);
    }

    #[test]
    fn kinds_round_trip() {
        for kind in [
            OutboxKind::CommitVersion,
            OutboxKind::PublishLive,
            OutboxKind::LiveCheck,
            OutboxKind::PaymentPaid,
        ] {
            assert_eq!(OutboxKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(OutboxKind::parse("publish"), None);
    }
}
