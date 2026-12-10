//! Signal Story admins: the `ss_admins`, `ss_admin_devices` and `ss_agents` tables.
//!
//! Every function takes a connection so the caller owns the transaction: a role change, the
//! last-Everything-admin check and its activity line commit or roll back together.
//!
//! Cost shape (the admin table holds a handful of rows, a few devices each):
//! * [`device_admin`], run on every signed-in request: two primary key lookups
//!   (`ss_admin_devices.pubkey`, then `ss_admins.id`), no scan.
//! * [`list_with_last_in`]: one query. The newest device per admin comes from one pass over
//!   `ss_admin_devices` (`DISTINCT ON (admin_id)`), joined to the admins by equality.
//! * [`lock_everything`]: reads the partial index `ss_admins_active_everything`, at most a few
//!   rows, locked in id order so two writers never deadlock.
//!
//! Email is stored lower case (the table refuses anything else). `insert` lower-cases what it is
//! given; callers that look an address up must lower-case it first.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

/// One admin as stored.
#[derive(Debug, Clone, FromRow)]
pub struct AdminRow {
    /// The admin's id.
    pub id: Uuid,
    /// Sign-in email (case-insensitive in the table).
    pub email: String,
    /// Display name.
    pub name: String,
    /// Cell number, when given.
    pub cell: Option<String>,
    /// The profile photo. Not set through the API yet (no media table keyed by UUID exists).
    pub photo_media_id: Option<Uuid>,
    /// `everything`, `run_the_day` or `see_money`.
    pub role: String,
    /// `active` or `removed`.
    pub status: String,
    /// Which notices reach this admin.
    pub notify: Value,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
}

/// One admin with when and where they were last in.
#[derive(Debug, Clone, FromRow)]
pub struct AdminListRow {
    /// The admin.
    #[sqlx(flatten)]
    pub admin: AdminRow,
    /// The newest `last_seen_at` over the admin's devices.
    pub last_seen_at: Option<DateTime<Utc>>,
    /// The city of that newest device.
    pub last_city: Option<String>,
}

/// The admin a signing device belongs to.
#[derive(Debug, Clone, FromRow)]
pub struct DeviceAdmin {
    /// The admin's id.
    pub admin_id: Uuid,
    /// Their role as stored right now.
    pub role: String,
}

const ADMIN_COLUMNS: &str = "id, email, name, cell, photo_media_id, role, status, \
                             notify, created_at";

/// The active admin who owns a live (not signed out) device key, with their role right now.
/// One indexed lookup; a removed admin or a signed-out device gives `None`.
pub async fn device_admin(
    conn: &mut PgConnection,
    device_pubkey: &str,
) -> Result<Option<DeviceAdmin>, sqlx::Error> {
    sqlx::query_as(
        "SELECT a.id AS admin_id, a.role \
         FROM ss_admin_devices d JOIN ss_admins a ON a.id = d.admin_id \
         WHERE d.pubkey = $1 AND d.revoked_at IS NULL AND a.status = 'active'",
    )
    .bind(device_pubkey)
    .fetch_optional(&mut *conn)
    .await
}

/// One admin by id (any status).
pub async fn get(conn: &mut PgConnection, id: Uuid) -> Result<Option<AdminRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ADMIN_COLUMNS} FROM ss_admins WHERE id = $1"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// Every active admin, newest sign-in first, each with the last time and city they were in.
/// One query: no per-admin lookups.
pub async fn list_with_last_in(conn: &mut PgConnection) -> Result<Vec<AdminListRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT a.id, a.email, a.name, a.cell, a.photo_media_id, a.role, a.status, \
                a.notify, a.created_at, d.last_seen_at, d.last_city \
         FROM ss_admins a \
         LEFT JOIN ( \
             SELECT DISTINCT ON (admin_id) admin_id, last_seen_at, last_city \
             FROM ss_admin_devices \
             ORDER BY admin_id, last_seen_at DESC \
         ) d ON d.admin_id = a.id \
         WHERE a.status = 'active' \
         ORDER BY d.last_seen_at DESC NULLS LAST, a.created_at, a.id",
    )
    .fetch_all(&mut *conn)
    .await
}

/// Lock every active Everything admin (in id order) until the transaction ends and return their
/// ids. Two changes that could each leave nobody with the Everything role therefore run one
/// after the other, and the second one sees the first one's result.
pub async fn lock_everything(conn: &mut PgConnection) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM ss_admins WHERE role = 'everything' AND status = 'active' \
         ORDER BY id FOR UPDATE",
    )
    .fetch_all(&mut *conn)
    .await
}

/// Change a role. The caller has already checked who may do it and the last-Everything rule.
pub async fn set_role(conn: &mut PgConnection, id: Uuid, role: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE ss_admins SET role = $2 WHERE id = $1")
        .bind(id)
        .bind(role)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Mark an admin removed and sign out every device they have. The caller has already checked
/// the last-Everything rule.
pub async fn set_removed(conn: &mut PgConnection, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE ss_admins SET status = 'removed' WHERE id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "UPDATE ss_admin_devices SET revoked_at = now() WHERE admin_id = $1 AND revoked_at IS NULL",
    )
    .bind(id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Hand every agent `from` owns to `to` and return the slugs moved, sorted. The caller runs it in
/// the same transaction as the removal of `from`, so the agents never point at a removed admin.
/// Cost: one update over `ss_agents`, which holds seven rows.
pub async fn transfer_agents(
    conn: &mut PgConnection,
    from: Uuid,
    to: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE ss_agents SET owner_admin_id = $2 WHERE owner_admin_id = $1 RETURNING slug",
    )
    .bind(from)
    .bind(to)
    .fetch_all(&mut *conn)
    .await
    .map(|mut slugs: Vec<String>| {
        slugs.sort();
        slugs
    })
}

/// The profile fields an admin may change about themself. `None` leaves a field alone;
/// `Some(None)` clears an optional one.
#[derive(Debug, Clone, Default)]
pub struct ProfileUpdate {
    /// New display name.
    pub name: Option<String>,
    /// New cell number (`Some(None)` clears it).
    pub cell: Option<Option<String>>,
    /// New notice preferences.
    pub notify: Option<Value>,
}

/// Apply a profile update to one admin and return the row as it is now.
pub async fn update_profile(
    conn: &mut PgConnection,
    id: Uuid,
    update: &ProfileUpdate,
) -> Result<Option<AdminRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE ss_admins SET \
            name = CASE WHEN $2 THEN $3 ELSE name END, \
            cell = CASE WHEN $4 THEN $5 ELSE cell END, \
            notify = CASE WHEN $6 THEN $7 ELSE notify END \
         WHERE id = $1 AND status = 'active' \
         RETURNING {ADMIN_COLUMNS}"
    )))
    .bind(id)
    .bind(update.name.is_some())
    .bind(update.name.clone().unwrap_or_default())
    .bind(update.cell.is_some())
    .bind(update.cell.clone().flatten())
    .bind(update.notify.is_some())
    .bind(update.notify.clone().unwrap_or(Value::Null))
    .fetch_optional(&mut *conn)
    .await
}

/// Serialize first-admin bootstraps until the transaction ends, so two runs of the command
/// cannot both see an empty table.
pub async fn lock_bootstrap(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('ss_admins:bootstrap', 0))")
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Whether any admin row exists (of any status).
pub async fn any_admin(conn: &mut PgConnection) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ss_admins)")
        .fetch_one(&mut *conn)
        .await
}

/// Insert an admin and return their id. Fails on a duplicate email (unique violation).
pub async fn insert(
    conn: &mut PgConnection,
    email: &str,
    name: &str,
    role: &str,
    created_by: Option<Uuid>,
) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_admins (email, name, role, created_by) \
         VALUES (lower($1), $2, $3, $4) RETURNING id",
    )
    .bind(email)
    .bind(name)
    .bind(role)
    .bind(created_by)
    .fetch_one(&mut *conn)
    .await
}

/// Insert one agent row owned by `owner`, at its defaults (runs on the mac, claude_code, not
/// started).
pub async fn insert_agent(
    conn: &mut PgConnection,
    slug: &str,
    owner: Uuid,
    daily_job_cap: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO ss_agents (slug, owner_admin_id, daily_job_cap) VALUES ($1, $2, $3)")
        .bind(slug)
        .bind(owner)
        .bind(daily_job_cap)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

// ---- sign-in: admin by email, device keys ------------------------------------------------------

/// The active admin with this email, in any letter case. One lookup on the unique index.
/// Callers must run it for every well-formed address, known or not, so the cost does not tell
/// the two apart.
pub async fn active_by_email(
    conn: &mut PgConnection,
    email: &str,
) -> Result<Option<AdminRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ADMIN_COLUMNS} FROM ss_admins WHERE email = lower($1) AND status = 'active'"
    )))
    .bind(email)
    .fetch_optional(&mut *conn)
    .await
}

/// What the table says about one device key.
#[derive(Debug, Clone, FromRow)]
pub struct DeviceState {
    /// The admin the key was registered to.
    pub admin_id: Uuid,
    /// That admin's role right now.
    pub role: String,
    /// `active` or `removed`.
    pub admin_status: String,
    /// Whether the device was signed out.
    pub revoked: bool,
}

/// The state of a device key, signed out or not. Two primary key lookups. `None` when the key
/// was never registered.
pub async fn device_state(
    conn: &mut PgConnection,
    device_pubkey: &str,
) -> Result<Option<DeviceState>, sqlx::Error> {
    sqlx::query_as(
        "SELECT a.id AS admin_id, a.role, a.status AS admin_status, \
                d.revoked_at IS NOT NULL AS revoked \
         FROM ss_admin_devices d JOIN ss_admins a ON a.id = d.admin_id \
         WHERE d.pubkey = $1",
    )
    .bind(device_pubkey)
    .fetch_optional(&mut *conn)
    .await
}

/// Register a device key for an admin, or bring a signed-out key of the same admin back.
/// Returns `false` (and changes nothing) when the key already belongs to another admin.
pub async fn register_device(
    conn: &mut PgConnection,
    pubkey: &str,
    admin_id: Uuid,
    name: &str,
    platform: &str,
    city: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let row: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO ss_admin_devices (pubkey, admin_id, name, platform, last_city) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (pubkey) DO UPDATE \
            SET name = EXCLUDED.name, platform = EXCLUDED.platform, last_seen_at = now(), \
                last_city = EXCLUDED.last_city, revoked_at = NULL \
            WHERE ss_admin_devices.admin_id = EXCLUDED.admin_id \
         RETURNING admin_id",
    )
    .bind(pubkey)
    .bind(admin_id)
    .bind(name)
    .bind(platform)
    .bind(city)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.is_some())
}

/// Note that a live device was just used. Writes at most once a minute per device, so the cost of
/// a busy app is one primary key probe that finds nothing to change.
pub async fn touch_device(
    conn: &mut PgConnection,
    pubkey: &str,
    city: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_admin_devices \
         SET last_seen_at = now(), last_city = COALESCE($2, last_city) \
         WHERE pubkey = $1 AND revoked_at IS NULL AND last_seen_at < now() - interval '60 seconds'",
    )
    .bind(pubkey)
    .bind(city)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// One live device of an admin.
#[derive(Debug, Clone, FromRow)]
pub struct DeviceRow {
    /// The device key (64 hex characters).
    pub pubkey: String,
    /// What the person called this computer.
    pub name: String,
    /// `macos` or `windows`.
    pub platform: String,
    /// When it last made a request.
    pub last_seen_at: DateTime<Utc>,
    /// Where it last was, when the edge told us.
    pub last_city: Option<String>,
}

/// The admin's devices that are still signed in, newest use first. Uses the
/// `ss_admin_devices_admin_live` partial index.
pub async fn live_devices(
    conn: &mut PgConnection,
    admin_id: Uuid,
) -> Result<Vec<DeviceRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT pubkey, name, platform, last_seen_at, last_city \
         FROM ss_admin_devices WHERE admin_id = $1 AND revoked_at IS NULL \
         ORDER BY last_seen_at DESC, pubkey",
    )
    .bind(admin_id)
    .fetch_all(&mut *conn)
    .await
}

/// Sign out one of the admin's own devices. `false` when the admin has no such live device.
pub async fn revoke_device(
    conn: &mut PgConnection,
    admin_id: Uuid,
    pubkey: &str,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_admin_devices SET revoked_at = now() \
         WHERE pubkey = $1 AND admin_id = $2 AND revoked_at IS NULL",
    )
    .bind(pubkey)
    .bind(admin_id)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Sign out every live device of the admin and return their keys.
pub async fn revoke_all_devices(
    conn: &mut PgConnection,
    admin_id: Uuid,
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE ss_admin_devices SET revoked_at = now() \
         WHERE admin_id = $1 AND revoked_at IS NULL RETURNING pubkey",
    )
    .bind(admin_id)
    .fetch_all(&mut *conn)
    .await
}

// ---- invites -----------------------------------------------------------------------------------

/// The status (`active` or `removed`) of the admin with this email, in any letter case. One lookup
/// on the unique index. `None` when nobody with that address was ever an admin.
pub async fn status_by_email(
    conn: &mut PgConnection,
    email: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT status FROM ss_admins WHERE email = lower($1)")
        .bind(email)
        .fetch_optional(&mut *conn)
        .await
}

/// Make the admin an accepted invite describes, and return their id. A person who was removed
/// earlier comes back (same row, new role, name and cell). `None` when that address belongs to an
/// admin who is active now; nothing is changed then. One statement on the unique email index.
pub async fn insert_invited(
    conn: &mut PgConnection,
    email: &str,
    name: &str,
    cell: Option<&str>,
    role: &str,
    created_by: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_admins (email, name, cell, role, created_by) \
         VALUES (lower($1), $2, $3, $4, $5) \
         ON CONFLICT (email) DO UPDATE \
            SET status = 'active', name = EXCLUDED.name, cell = EXCLUDED.cell, \
                role = EXCLUDED.role, created_by = EXCLUDED.created_by \
            WHERE ss_admins.status = 'removed' \
         RETURNING id",
    )
    .bind(email)
    .bind(name)
    .bind(cell)
    .bind(role)
    .bind(created_by)
    .fetch_optional(&mut *conn)
    .await
}
