//! The stand-in: `ss_approval_stand_in` and `ss_stand_in_runs` (migration 1505).
//!
//! Every function takes a connection so the caller owns the transaction: a tick claims a run, makes
//! the approval and writes the activity line in one transaction.
//!
//! Cost shape: a run is claimed, read or listed by its unique key `(kind, due_on)` or by the newest
//! few; the table gets two rows a day. Handing approvals over is one set-based insert of at most a
//! few hundred ids (`ON CONFLICT DO NOTHING` on the primary key).

use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

/// One run of a stand-in rule.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct RunRow {
    /// `daily_list` or `posts`.
    pub kind: String,
    /// The day the rule was due (Johannesburg calendar day).
    pub due_on: NaiveDate,
    /// `auto_approved`, `held_changed`, `held_setting`, `held_no_stand_in` or `person_approved`.
    pub outcome: String,
    /// When the run was decided.
    pub at: DateTime<Utc>,
}

/// Claim the run for `(kind, due_on)`. `true` when this caller won; `false` when another tick, on
/// this or another machine, already holds it. The unique key is the only thing that makes a rule act
/// once, so everything that follows a `true` belongs in the same transaction.
pub async fn claim_run(
    conn: &mut PgConnection,
    kind: &str,
    due_on: NaiveDate,
    outcome: &str,
    at: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO ss_stand_in_runs (kind, due_on, outcome, at) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (kind, due_on) DO NOTHING RETURNING id",
    )
    .bind(kind)
    .bind(due_on)
    .bind(outcome)
    .bind(at)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(id.is_some())
}

/// The run for `(kind, due_on)`, if there is one.
pub async fn run_for(
    conn: &mut PgConnection,
    kind: &str,
    due_on: NaiveDate,
) -> Result<Option<RunRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT kind, due_on, outcome, at FROM ss_stand_in_runs WHERE kind = $1 AND due_on = $2",
    )
    .bind(kind)
    .bind(due_on)
    .fetch_optional(&mut *conn)
    .await
}

/// The newest runs, newest first.
pub async fn recent_runs(conn: &mut PgConnection, limit: i64) -> Result<Vec<RunRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT kind, due_on, outcome, at FROM ss_stand_in_runs ORDER BY due_on DESC, id DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(&mut *conn)
    .await
}

/// Hand these approvals to the stand-in. Returns the ids that were newly handed over (an approval
/// already handed over, to anyone, is left as it is).
pub async fn hand_off(
    conn: &mut PgConnection,
    approval_ids: &[Uuid],
    stand_in: Uuid,
    at: DateTime<Utc>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_approval_stand_in (approval_id, stand_in_admin_id, handed_at) \
         SELECT id, $2, $3 FROM unnest($1::uuid[]) AS ids(id) \
         ON CONFLICT (approval_id) DO NOTHING RETURNING approval_id",
    )
    .bind(approval_ids)
    .bind(stand_in)
    .bind(at)
    .fetch_all(&mut *conn)
    .await
}

/// Note that a stand-in rule decided an approval that had been handed over (it is closed too).
pub async fn mark_auto_resolved(
    conn: &mut PgConnection,
    approval_id: Uuid,
    at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_approval_stand_in SET auto_resolved_at = $2, closed_at = coalesce(closed_at, $2) \
         WHERE approval_id = $1 AND auto_resolved_at IS NULL",
    )
    .bind(approval_id)
    .bind(at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// One approval handed to a stand-in.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct HandoffRow {
    /// The approval.
    pub approval_id: Uuid,
    /// Who it was handed to.
    pub stand_in_admin_id: Uuid,
    /// When.
    pub handed_at: DateTime<Utc>,
    /// When a rule decided it on its own, if one did.
    pub auto_resolved_at: Option<DateTime<Utc>>,
    /// When it stopped being open (decided by a rule or a person), if it has.
    pub closed_at: Option<DateTime<Utc>>,
}

/// Every hand-over, oldest first (small: a few hundred a year).
pub async fn handoffs(conn: &mut PgConnection) -> Result<Vec<HandoffRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT approval_id, stand_in_admin_id, handed_at, auto_resolved_at, closed_at \
         FROM ss_approval_stand_in ORDER BY handed_at, approval_id",
    )
    .fetch_all(&mut *conn)
    .await
}

/// The oldest handed-over approvals not yet known to be closed, at most `limit` (the partial index
/// on `handed_at` where `closed_at IS NULL`). The owning phase says which of them are still open.
pub async fn open_handoff_ids(
    conn: &mut PgConnection,
    limit: i64,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT approval_id FROM ss_approval_stand_in WHERE closed_at IS NULL \
         ORDER BY handed_at LIMIT $1",
    )
    .bind(limit)
    .fetch_all(&mut *conn)
    .await
}

/// Close these hand-overs: the approvals are no longer open. Set based; ids already closed are left
/// alone. Returns how many were closed.
pub async fn close_handoffs(
    conn: &mut PgConnection,
    approval_ids: &[Uuid],
    at: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_approval_stand_in SET closed_at = $2 \
         WHERE approval_id = ANY($1) AND closed_at IS NULL",
    )
    .bind(approval_ids)
    .bind(at)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected())
}

/// An admin as the stand-in check needs them.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct AdminRow {
    /// Their name.
    pub name: String,
    /// `everything`, `run_the_day` or `see_money`.
    pub role: String,
    /// `active` or `removed`.
    pub status: String,
}

/// An admin's name, role and status, locked against a change until the transaction ends so a
/// demotion cannot slip in between the check and the save.
pub async fn admin_for_share(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<AdminRow>, sqlx::Error> {
    sqlx::query_as("SELECT name, role, status FROM ss_admins WHERE id = $1 FOR SHARE")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await
}

/// An admin's name, role and status without a lock.
pub async fn admin(conn: &mut PgConnection, id: Uuid) -> Result<Option<AdminRow>, sqlx::Error> {
    sqlx::query_as("SELECT name, role, status FROM ss_admins WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await
}
