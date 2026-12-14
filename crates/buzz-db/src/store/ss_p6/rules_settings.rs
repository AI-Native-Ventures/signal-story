//! Reading many settings at once, for the Rules and timers screen.
//!
//! Cost shape: one statement whatever the number of keys. For each key a primary key probe of
//! `ss_settings` (`key, version DESC LIMIT 1`), so the work is the number of keys (at most a few
//! dozen), never the number of versions the table has accumulated.

use serde_json::Value;
use sqlx::PgConnection;

/// The production statement of [`latest_many`] (binds: the key array). Exposed so a speed proof
/// can EXPLAIN this exact statement instead of a hand copied one.
pub const LATEST_MANY_SQL: &str = "SELECT k.key, l.version, l.value \
     FROM unnest($1::text[]) AS k (key) \
     CROSS JOIN LATERAL ( \
         SELECT version, value FROM ss_settings s \
         WHERE s.key = k.key ORDER BY s.version DESC LIMIT 1) l";

/// The newest `(key, version, value)` of every key in `keys` that has a stored row. A key with no
/// row is left out (its value is the setting's default, at version 1).
pub async fn latest_many(
    conn: &mut PgConnection,
    keys: &[String],
) -> Result<Vec<(String, i32, Value)>, sqlx::Error> {
    sqlx::query_as(LATEST_MANY_SQL)
        .bind(keys)
        .fetch_all(&mut *conn)
        .await
}
