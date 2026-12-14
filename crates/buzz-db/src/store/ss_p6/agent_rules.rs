//! Phase 6 agent rules: versions of an agent's instructions, what it may do and its limits.
//!
//! Cost shape (7 agents, under 40 rows each): [`screen`] is one statement of four index range
//! scans of at most 40 rows each. [`insert_version`] is one insert, [`set_levels`] and
//! [`set_limits`] one upsert each however many keys. Nothing scans a table.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

/// How many saved versions the screen lists.
pub const RECENT_CHANGES: i64 = 20;

/// Everything the rules screen reads, from one statement.
#[derive(Debug, Clone, PartialEq, sqlx::FromRow)]
pub struct Stored {
    /// The newest saved version, `0` when nothing was ever saved.
    pub version: i32,
    /// Its items (a JSON array of text), empty when nothing was ever saved.
    pub items: Value,
    /// The last [`RECENT_CHANGES`] versions, newest first: `{version, note, changedBy, changedByName, at}`.
    pub changes: Value,
    /// Stored levels as `{action_key: level}`.
    pub levels: Value,
    /// Stored limits as `{key: value}`.
    pub limits: Value,
}

/// Read the rules screen's data for one agent.
pub async fn screen(conn: &mut PgConnection, slug: &str) -> Result<Stored, sqlx::Error> {
    sqlx::query_as(
        "SELECT \
           COALESCE((SELECT version FROM ss_agent_instructions \
                     WHERE agent_slug = $1 ORDER BY version DESC LIMIT 1), 0) AS version, \
           COALESCE((SELECT items FROM ss_agent_instructions \
                     WHERE agent_slug = $1 ORDER BY version DESC LIMIT 1), '[]'::jsonb) AS items, \
           COALESCE((SELECT jsonb_agg(jsonb_build_object( \
                         'version', c.version, 'note', c.note, 'changedBy', c.changed_by, \
                         'changedByName', a.name, 'at', c.created_at) ORDER BY c.version DESC) \
                     FROM (SELECT version, note, changed_by, created_at \
                           FROM ss_agent_instructions WHERE agent_slug = $1 \
                           ORDER BY version DESC LIMIT $2) c \
                     LEFT JOIN ss_admins a ON a.id = c.changed_by), '[]'::jsonb) AS changes, \
           COALESCE((SELECT jsonb_object_agg(action_key, level) FROM ss_agent_permissions \
                     WHERE agent_slug = $1), '{}'::jsonb) AS levels, \
           COALESCE((SELECT jsonb_object_agg(key, value) FROM ss_agent_limits \
                     WHERE agent_slug = $1), '{}'::jsonb) AS limits",
    )
    .bind(slug)
    .bind(RECENT_CHANGES)
    .fetch_one(&mut *conn)
    .await
}

/// Serialize writers of one agent's rules until the surrounding transaction ends. Must run inside
/// a transaction. Two saves at once then run one after the other, and the second sees the first.
pub async fn lock(conn: &mut PgConnection, slug: &str) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('ss_agent_rules:' || $1, 0))")
        .bind(slug)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// The newest `(version, items)`, or `None` when nothing was ever saved.
pub async fn latest(
    conn: &mut PgConnection,
    slug: &str,
) -> Result<Option<(i32, Value)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT version, items FROM ss_agent_instructions \
         WHERE agent_slug = $1 ORDER BY version DESC LIMIT 1",
    )
    .bind(slug)
    .fetch_optional(&mut *conn)
    .await
}

/// Append one version. The caller holds [`lock`] and has checked the items.
pub async fn insert_version(
    conn: &mut PgConnection,
    slug: &str,
    version: i32,
    items: &Value,
    note: &str,
    changed_by: Option<Uuid>,
    at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_agent_instructions (agent_slug, version, items, note, changed_by, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(slug)
    .bind(version)
    .bind(items)
    .bind(note)
    .bind(changed_by)
    .bind(at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Stored levels of one agent, as `(action_key, level)`.
pub async fn levels(
    conn: &mut PgConnection,
    slug: &str,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as("SELECT action_key, level FROM ss_agent_permissions WHERE agent_slug = $1")
        .bind(slug)
        .fetch_all(&mut *conn)
        .await
}

/// Stored limits of one agent, as `(key, value)`.
pub async fn limits(
    conn: &mut PgConnection,
    slug: &str,
) -> Result<Vec<(String, Value)>, sqlx::Error> {
    sqlx::query_as("SELECT key, value FROM ss_agent_limits WHERE agent_slug = $1")
        .bind(slug)
        .fetch_all(&mut *conn)
        .await
}

/// Set several levels in one statement.
pub async fn set_levels(
    conn: &mut PgConnection,
    slug: &str,
    keys: &[String],
    levels: &[String],
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_agent_permissions (agent_slug, action_key, level) \
         SELECT $1, k, l FROM unnest($2::text[], $3::text[]) AS t (k, l) \
         ON CONFLICT (agent_slug, action_key) DO UPDATE SET level = EXCLUDED.level",
    )
    .bind(slug)
    .bind(keys)
    .bind(levels)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Set several limits in one statement.
pub async fn set_limits(
    conn: &mut PgConnection,
    slug: &str,
    keys: &[String],
    values: &[Value],
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_agent_limits (agent_slug, key, value) \
         SELECT $1, k, v FROM unnest($2::text[], $3::jsonb[]) AS t (k, v) \
         ON CONFLICT (agent_slug, key) DO UPDATE SET value = EXCLUDED.value",
    )
    .bind(slug)
    .bind(keys)
    .bind(values)
    .execute(&mut *conn)
    .await?;
    Ok(())
}
