//! Signal Story admin invites: the `ss_admin_invites` table.
//!
//! One row per invited address (the email is unique), so inviting someone again replaces the
//! row's token and expiry. Only a keyed hash of the token is stored. An invite lives 7 days by
//! default (the inviting admin may pick 1 to 30) and is single use: [`spend`] sets `accepted_at` in the same statement that checks it.
//!
//! Every function takes a connection so the caller owns the transaction: spending an invite, the
//! new admin row, the device row and the activity line commit or roll back together.
//!
//! Cost shape: a handful of invites a year. Every statement is one probe on a unique index
//! (`token_hash` or `email`), so the cost does not grow with the table (measured at 100,000 rows
//! in `crates/buzz-relay/src/ss/invites_postgres_tests.rs`).

use chrono::{DateTime, Duration, Utc};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

/// How long an invite works when the inviting admin does not say.
pub const INVITE_DAYS: i64 = 7;

/// The most days an invite may work for.
pub const MAX_INVITE_DAYS: i64 = 30;
/// The fewest days an invite may work for.
pub const MIN_INVITE_DAYS: i64 = 1;

/// The least time between two mails to one address.
pub const RESEND_GAP_SECS: i64 = 30;

/// An invite that was just spent.
#[derive(Debug, Clone, FromRow)]
pub struct SpentInvite {
    /// The invite's id.
    pub id: Uuid,
    /// The invited address (lower case).
    pub email: String,
    /// The role the new admin gets.
    pub role: String,
    /// The admin who sent it.
    pub invited_by: Uuid,
    /// The name the inviting admin typed (`None` only for an invite made before migration 1008).
    pub name: Option<String>,
}

/// What the accept screen shows about a pending invite.
#[derive(Debug, Clone, FromRow)]
pub struct InvitePreview {
    /// The invited address.
    pub email: String,
    /// The role they would get.
    pub role: String,
    /// The name of the admin who sent it.
    pub inviter_name: String,
    /// The role of the admin who sent it, as stored now (the caller decides if it may still invite).
    pub inviter_role: String,
    /// The name the inviting admin typed for the new person.
    pub name: Option<String>,
    /// When it stops working.
    pub expires_at: DateTime<Utc>,
}

/// Make or replace the invite for `email`. Returns the invite id, or `None` when a mail went to
/// this address less than [`RESEND_GAP_SECS`] ago (the row is left as it was).
///
/// The row's `created_at` is the time of the last mail, so the gap needs no second column.
#[allow(clippy::too_many_arguments)]
pub async fn upsert(
    conn: &mut PgConnection,
    email: &str,
    role: &str,
    name: &str,
    token_hash: &[u8],
    invited_by: Uuid,
    now: DateTime<Utc>,
    days: i64,
) -> Result<Option<(Uuid, DateTime<Utc>)>, sqlx::Error> {
    let expires_at = now + Duration::days(days);
    let row: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO ss_admin_invites (email, role, token_hash, invited_by, expires_at, created_at, name) \
         VALUES ($1, $2, $3, $4, $5, $6, $8) \
         ON CONFLICT (email) DO UPDATE \
            SET role = EXCLUDED.role, name = EXCLUDED.name, token_hash = EXCLUDED.token_hash, \
                invited_by = EXCLUDED.invited_by, expires_at = EXCLUDED.expires_at, \
                accepted_at = NULL, created_at = EXCLUDED.created_at \
            WHERE ss_admin_invites.created_at <= $6 - make_interval(secs => $7) \
         RETURNING id",
    )
    .bind(email)
    .bind(role)
    .bind(token_hash)
    .bind(invited_by)
    .bind(expires_at)
    .bind(now)
    .bind(RESEND_GAP_SECS as f64)
    .bind(name)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|id| (id, expires_at)))
}

/// Open the resend gap again for the invite `id` whose token hash is `token_hash`: used when the
/// mail for it could not be sent, so the admin can send it again at once. Does nothing when the
/// invite was replaced meanwhile (another token).
pub async fn reopen_resend(
    conn: &mut PgConnection,
    id: Uuid,
    token_hash: &[u8],
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_admin_invites SET created_at = $3 - make_interval(secs => $4) \
         WHERE id = $1 AND token_hash = $2",
    )
    .bind(id)
    .bind(token_hash)
    .bind(now)
    .bind(RESEND_GAP_SECS as f64)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Spend the invite with this token hash: set `accepted_at` when it is unspent and not expired
/// at `now`, and return it. `None` when there is no such invite, it was used or it expired.
/// One statement, so two accepts at once cannot both get it.
pub async fn spend(
    conn: &mut PgConnection,
    token_hash: &[u8],
    now: DateTime<Utc>,
) -> Result<Option<SpentInvite>, sqlx::Error> {
    sqlx::query_as(
        "UPDATE ss_admin_invites SET accepted_at = $2 \
         WHERE token_hash = $1 AND accepted_at IS NULL AND expires_at > $2 \
         RETURNING id, email, role, invited_by, name",
    )
    .bind(token_hash)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await
}

/// The pending (unspent, unexpired) invite with this token hash, with the name of who sent it.
/// Two index probes (the invite by hash, the inviter by primary key). It changes nothing.
pub async fn preview(
    conn: &mut PgConnection,
    token_hash: &[u8],
    now: DateTime<Utc>,
) -> Result<Option<InvitePreview>, sqlx::Error> {
    sqlx::query_as(
        "SELECT i.email, i.role, a.name AS inviter_name, a.role AS inviter_role, i.name, i.expires_at \
         FROM ss_admin_invites i JOIN ss_admins a ON a.id = i.invited_by \
         WHERE i.token_hash = $1 AND i.accepted_at IS NULL AND i.expires_at > $2 \
           AND a.status = 'active'",
    )
    .bind(token_hash)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await
}
