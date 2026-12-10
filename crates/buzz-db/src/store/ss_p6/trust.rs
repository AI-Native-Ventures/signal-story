//! Earned trust: the `ss_approval_types`, `ss_trust`, `ss_trust_ledger` and `ss_approval_seen`
//! tables (migration 1502).
//!
//! Every function takes a connection so the caller owns the transaction: the relay changes a mode,
//! writes the ledger row and the activity line in one transaction.
//!
//! Cost shape: the keyed reads and writes touch one row by primary key or by the resolved-once
//! index. [`fold`] is the only read that touches many rows: it is one grouped query over the
//! `(approval_type, decided_at DESC)` index for the window, about 12,000 rows a month (120,000 at
//! ten times), and it never reads the rest of the ledger.

use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

/// One of the 13 kinds of ask.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct ApprovalTypeRow {
    /// The stored key, for example `daily_list_send`.
    pub key: String,
    /// The board's wording.
    pub label: String,
    /// True for the five kinds that always stay with an admin.
    pub always_admin: bool,
    /// Order on the Autonomy board, from 1.
    pub position: i32,
    /// The agent that asks, when one does.
    pub agent_slug: Option<String>,
}

/// The 13 kinds in board order.
pub async fn list_types(conn: &mut PgConnection) -> Result<Vec<ApprovalTypeRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT key, label, always_admin, position, agent_slug \
         FROM ss_approval_types ORDER BY position",
    )
    .fetch_all(&mut *conn)
    .await
}

/// One kind by key.
pub async fn type_by_key(
    conn: &mut PgConnection,
    key: &str,
) -> Result<Option<ApprovalTypeRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT key, label, always_admin, position, agent_slug \
         FROM ss_approval_types WHERE key = $1",
    )
    .bind(key)
    .fetch_optional(&mut *conn)
    .await
}

/// A kind's mode and when it was set.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct ModeRow {
    /// The kind.
    pub approval_type: String,
    /// `ask`, `spot_check` or `trusted`.
    pub mode: String,
    /// When the mode was last set.
    pub since: DateTime<Utc>,
}

/// Every trustable kind's mode (eight rows).
pub async fn modes(conn: &mut PgConnection) -> Result<Vec<ModeRow>, sqlx::Error> {
    sqlx::query_as("SELECT approval_type, mode, since FROM ss_trust")
        .fetch_all(&mut *conn)
        .await
}

/// A kind's mode, locked until the transaction ends. `None` when the kind has no trust row (an
/// always-admin kind, or an unknown key).
pub async fn mode_for_update(
    conn: &mut PgConnection,
    key: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT mode FROM ss_trust WHERE approval_type = $1 FOR UPDATE")
        .bind(key)
        .fetch_optional(&mut *conn)
        .await
}

/// A kind's mode under a share lock: waits for a withdrawal that is in flight (it holds the row for
/// update) and keeps the mode from changing until the transaction ends.
pub async fn mode_for_share(
    conn: &mut PgConnection,
    key: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT mode FROM ss_trust WHERE approval_type = $1 FOR SHARE")
        .bind(key)
        .fetch_optional(&mut *conn)
        .await
}

/// A kind's mode without a lock.
pub async fn mode_of(conn: &mut PgConnection, key: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT mode FROM ss_trust WHERE approval_type = $1")
        .bind(key)
        .fetch_optional(&mut *conn)
        .await
}

/// Set a kind's mode. The kind must have a trust row (the database refuses one for an always-admin
/// kind); returns how many rows changed.
pub async fn set_mode(
    conn: &mut PgConnection,
    key: &str,
    mode: &str,
    at: DateTime<Utc>,
    changed_by: Option<Uuid>,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_trust SET mode = $2, since = $3, changed_by = $4 WHERE approval_type = $1",
    )
    .bind(key)
    .bind(mode)
    .bind(at)
    .bind(changed_by)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected())
}

/// One ledger row to append.
#[derive(Debug, Clone)]
pub struct NewLedgerRow<'a> {
    /// The kind of ask.
    pub approval_type: &'a str,
    /// The approval, when the owning phase has one.
    pub approval_id: Option<Uuid>,
    /// One of the ledger outcomes.
    pub outcome: &'a str,
    /// `person`, `agent` or `system`.
    pub actor_kind: &'a str,
    /// The admin id or agent slug; `None` for the system.
    pub actor_id: Option<&'a str>,
    /// When an admin first opened the approval.
    pub seen_at: Option<DateTime<Utc>>,
    /// When it was decided.
    pub decided_at: DateTime<Utc>,
    /// The row this one corrects.
    pub reverses_id: Option<i64>,
}

/// Append one ledger row and return its id. A second resolving row for the same approval hits the
/// resolved-once index and fails with a unique violation.
pub async fn insert_ledger(
    conn: &mut PgConnection,
    row: &NewLedgerRow<'_>,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_trust_ledger \
             (approval_type, approval_id, outcome, actor_kind, actor_id, seen_at, decided_at, reverses_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    )
    .bind(row.approval_type)
    .bind(row.approval_id)
    .bind(row.outcome)
    .bind(row.actor_kind)
    .bind(row.actor_id)
    .bind(row.seen_at)
    .bind(row.decided_at)
    .bind(row.reverses_id)
    .fetch_one(&mut *conn)
    .await
}

/// Append an automatic approval unless the approval was already resolved. `Some(id)` when a row was
/// written, `None` when the approval already had its resolving row.
pub async fn insert_auto_ledger(
    conn: &mut PgConnection,
    approval_type: &str,
    approval_id: Uuid,
    decided_at: DateTime<Utc>,
) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_trust_ledger (approval_type, approval_id, outcome, actor_kind, decided_at) \
         VALUES ($1, $2, 'auto_approved', 'system', $3) \
         ON CONFLICT (approval_id) \
             WHERE approval_id IS NOT NULL AND reverses_id IS NULL \
               AND outcome IN ('approved_unchanged', 'approved_edited', 'rejected', 'auto_approved') \
         DO NOTHING RETURNING id",
    )
    .bind(approval_type)
    .bind(approval_id)
    .bind(decided_at)
    .fetch_optional(&mut *conn)
    .await
}

/// The id of an approval's resolving row, if it has one.
pub async fn resolving_row(
    conn: &mut PgConnection,
    approval_id: Uuid,
) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM ss_trust_ledger \
         WHERE approval_id = $1 AND reverses_id IS NULL \
           AND outcome IN ('approved_unchanged', 'approved_edited', 'rejected', 'auto_approved')",
    )
    .bind(approval_id)
    .fetch_optional(&mut *conn)
    .await
}

/// When an admin first opened an approval.
pub async fn seen_at(
    conn: &mut PgConnection,
    approval_id: Uuid,
) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    sqlx::query_scalar("SELECT seen_at FROM ss_approval_seen WHERE approval_id = $1")
        .bind(approval_id)
        .fetch_optional(&mut *conn)
        .await
}

/// Note that an admin opened an approval. The first time wins: a later call changes nothing and
/// returns the first time.
pub async fn mark_seen(
    conn: &mut PgConnection,
    approval_id: Uuid,
    at: DateTime<Utc>,
    by: Uuid,
) -> Result<DateTime<Utc>, sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_approval_seen (approval_id, seen_at, seen_by) VALUES ($1, $2, $3) \
         ON CONFLICT (approval_id) DO NOTHING",
    )
    .bind(approval_id)
    .bind(at)
    .bind(by)
    .execute(&mut *conn)
    .await?;
    sqlx::query_scalar("SELECT seen_at FROM ss_approval_seen WHERE approval_id = $1")
        .bind(approval_id)
        .fetch_one(&mut *conn)
        .await
}

/// What the ledger says about one kind inside the window and inside the last week.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, sqlx::FromRow)]
pub struct TypeFold {
    /// Approvals in the window (an approval dated after `now` is not counted).
    pub approvals: i64,
    /// Of those, approved automatically.
    pub auto_approved: i64,
    /// Edits made in the window.
    pub changed: i64,
    /// Undos made in the window.
    pub undone: i64,
    /// Complaints made in the window.
    pub complaints: i64,
    /// Approvals in the last week.
    pub week_approvals: i64,
    /// Edits in the last week.
    pub week_changed: i64,
    /// Seconds spent on approvals decided in the last week, each clamped to 5 to 600.
    pub week_seconds: i64,
}

/// A kind and what the ledger says about it.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct FoldRow {
    /// The kind.
    pub approval_type: String,
    /// Its counts.
    #[sqlx(flatten)]
    pub fold: TypeFold,
}

/// Fold the ledger for the given kinds in one grouped query.
///
/// `window_start` is `now` minus the window; a row exactly on it is inside. Approvals are counted by
/// their own time and must not be after `now`; edits, undos and complaints are counted by theirs and
/// a future one still counts (fail closed). A correction row (it has `reverses_id`) is never an
/// approval. Time on an approval is the gap between `seen_at` and `decided_at`, clamped to 5 to 600
/// seconds; an approval nobody opened counts nothing.
pub async fn fold(
    conn: &mut PgConnection,
    types: &[String],
    window_start: DateTime<Utc>,
    week_start: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Result<Vec<FoldRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT approval_type, \
            count(*) FILTER (WHERE reverses_id IS NULL AND decided_at <= $4 \
                AND outcome IN ('approved_unchanged', 'approved_edited', 'auto_approved'))::bigint AS approvals, \
            count(*) FILTER (WHERE reverses_id IS NULL AND decided_at <= $4 \
                AND outcome = 'auto_approved')::bigint AS auto_approved, \
            count(*) FILTER (WHERE outcome = 'approved_edited')::bigint AS changed, \
            count(*) FILTER (WHERE outcome = 'undone')::bigint AS undone, \
            count(*) FILTER (WHERE outcome = 'complaint')::bigint AS complaints, \
            count(*) FILTER (WHERE reverses_id IS NULL AND decided_at >= $3 AND decided_at <= $4 \
                AND outcome IN ('approved_unchanged', 'approved_edited', 'auto_approved'))::bigint AS week_approvals, \
            count(*) FILTER (WHERE decided_at >= $3 AND outcome = 'approved_edited')::bigint AS week_changed, \
            coalesce(sum(least(600, greatest(5, extract(epoch FROM decided_at - seen_at)))) \
                FILTER (WHERE seen_at IS NOT NULL AND reverses_id IS NULL AND decided_at >= $3 \
                    AND decided_at <= $4 \
                    AND outcome IN ('approved_unchanged', 'approved_edited', 'rejected')), 0)::bigint AS week_seconds \
         FROM ss_trust_ledger \
         WHERE approval_type = ANY($1) AND decided_at >= $2 \
         GROUP BY approval_type",
    )
    .bind(types)
    .bind(window_start)
    .bind(week_start)
    .bind(now)
    .fetch_all(&mut *conn)
    .await
}

/// One ledger row as a test or the ledger reads it.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct LedgerRow {
    /// Row id.
    pub id: i64,
    /// The kind.
    pub approval_type: String,
    /// The approval.
    pub approval_id: Option<Uuid>,
    /// The outcome.
    pub outcome: String,
    /// `person`, `agent` or `system`.
    pub actor_kind: String,
    /// The admin id or agent slug.
    pub actor_id: Option<String>,
    /// When an admin first opened the approval.
    pub seen_at: Option<DateTime<Utc>>,
    /// When it was decided.
    pub decided_at: DateTime<Utc>,
    /// The row this one corrects.
    pub reverses_id: Option<i64>,
}

/// The rows of one kind from `since` on, oldest first. The Autonomy page itself never reads rows
/// (it folds them in [`fold`]); this is for checks that compare the two.
pub async fn rows_since(
    conn: &mut PgConnection,
    key: &str,
    since: DateTime<Utc>,
) -> Result<Vec<LedgerRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, approval_type, approval_id, outcome, actor_kind, actor_id, seen_at, decided_at, \
                reverses_id \
         FROM ss_trust_ledger WHERE approval_type = $1 AND decided_at >= $2 \
         ORDER BY decided_at, id",
    )
    .bind(key)
    .bind(since)
    .fetch_all(&mut *conn)
    .await
}
