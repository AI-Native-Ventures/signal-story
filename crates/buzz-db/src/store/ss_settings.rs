//! Signal Story typed settings: the versioned `ss_settings` table.
//!
//! One row per `(key, version)`. A change appends a row with the next version; nothing is
//! updated or deleted (the `ss_app` role has no UPDATE or DELETE on the table). The newest
//! version is the value in force.
//!
//! These functions take a connection so the caller owns the transaction: the relay changes a
//! setting and writes its activity line in the same transaction.
//!
//! Cost shape: every function touches one key, so one primary key (key, version) range scan
//! of at most one row (`ORDER BY version DESC LIMIT 1`) or one insert. The table holds one row
//! per change of a handful of keys: it stays in the hundreds of rows for the life of the product.

use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

/// The production statement of [`latest`] (binds: the key). Exposed so a speed proof can
/// EXPLAIN this exact statement instead of a hand copied one.
pub const LATEST_SQL: &str =
    "SELECT version, value FROM ss_settings WHERE key = $1 ORDER BY version DESC LIMIT 1";

/// The newest `(version, value)` of a setting, or `None` when the key has no row.
pub async fn latest(
    conn: &mut PgConnection,
    key: &str,
) -> Result<Option<(i32, Value)>, sqlx::Error> {
    let row: Option<(i32, Value)> = sqlx::query_as(LATEST_SQL)
        .bind(key)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(row)
}

/// Serialize writers of one key until the surrounding transaction ends.
///
/// Without it two concurrent changes read the same latest version and the second insert fails
/// on the primary key. The lock is per key, so different keys never wait on each other.
/// Must run inside a transaction: the lock is released at commit or rollback.
pub async fn lock_key(conn: &mut PgConnection, key: &str) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('ss_settings:' || $1, 0))")
        .bind(key)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Append one version. The caller has already validated `value` against the key's kind.
///
/// Do not call this from anywhere but `buzz_relay::ss::settings::set_checked` (reached through
/// `set_in_tx`): that is the only path that validates the value against its `SettingDef`, takes
/// the key lock and writes the activity line. A test in `buzz-relay` fails when any other file
/// calls it. The table itself has no CHECK on the value or on versions being contiguous.
pub async fn append(
    conn: &mut PgConnection,
    key: &str,
    version: i32,
    value: &Value,
    changed_by: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_settings (key, version, value, changed_by) VALUES ($1, $2, $3, $4)",
    )
    .bind(key)
    .bind(version)
    .bind(value)
    .bind(changed_by)
    .execute(&mut *conn)
    .await?;
    Ok(())
}
