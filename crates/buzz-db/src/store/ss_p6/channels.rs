//! Signal Story Phase 6 channels: `ss_channels`, `ss_channel_agents`, `ss_channel_post_rules`
//! and `ss_channel_admin_prefs` (migration 1500).
//!
//! Every function takes a connection so the caller owns the transaction: a new channel, its
//! agents, its post rules, the creator's notify choice and the activity line commit or roll back
//! together.
//!
//! Cost shape (7 channels at launch, 30 at most):
//! * [`LIST_SQL`] is one statement: the channels (tens of rows) left-joined to one grouped pass
//!   over `ss_channel_agents` (at most 7 x 30 rows), the post rules and this admin's pref (both
//!   by primary key). No query per channel. [`get`] is the same select for one slug, built from
//!   the same text.
//! * [`lock_registry`] takes one transaction-scoped advisory lock, so two creates run one after
//!   the other and the position they read is the position they write.
//! * [`agent_may_post`] is one primary key probe on `ss_channel_agents` joined to
//!   `ss_channels`.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

/// The notify choice an admin has until they pick another. The one place this default is written:
/// the SQL below takes it as a parameter and the create route reads it from here.
pub const DEFAULT_NOTIFY: &str = "named";

/// Whether agents post on an event when nothing says otherwise. The one place this default is
/// written (see [`DEFAULT_NOTIFY`]).
pub const DEFAULT_POST_WHEN: bool = true;

/// The notify choices, as the table allows them.
pub const NOTIFY_CHOICES: [&str; 3] = ["named", "every_thread", "never"];

/// A key for the registry lock: stable, and not used by any other lock in the relay.
const REGISTRY_LOCK_KEY: i64 = 0x5353_4348_414e; // "SSCHAN"

/// The one select of a channel as the screens read it, followed by `$tail` (a WHERE clause). The
/// parameters are the same for every statement built from it: `$1` the agent order, `$2` the
/// asking admin, `$3` the default post rule (a bool), `$4` the default notify choice. A channel
/// is joined to one grouped pass over `ss_channel_agents` (at most 7 x 30 rows), its post rules
/// and this admin's pref (both by primary key), so there is no query per channel.
macro_rules! channel_select {
    ($tail:literal) => {
        concat!(
            "WITH members AS ( \
                 SELECT channel_slug, \
                        array_agg(agent_slug ORDER BY array_position($1::text[], agent_slug), agent_slug) AS agents \
                 FROM ss_channel_agents \
                 GROUP BY channel_slug \
             ) \
             SELECT c.slug, c.name, c.purpose, c.is_default, c.position, c.created_by, c.created_at, \
                    c.archived_at, \
                    COALESCE(m.agents, ARRAY[]::text[]) AS agents, \
                    COALESCE(r.on_start, $3) AS on_start, \
                    COALESCE(r.on_needs_person, $3) AS on_needs_person, \
                    COALESCE(r.on_finished, $3) AS on_finished, \
                    COALESCE(p.notify, $4) AS notify \
             FROM ss_channels c \
             LEFT JOIN members m ON m.channel_slug = c.slug \
             LEFT JOIN ss_channel_post_rules r ON r.channel_slug = c.slug \
             LEFT JOIN ss_channel_admin_prefs p ON p.channel_slug = c.slug AND p.admin_id = $2 ",
            $tail
        )
    };
}

/// The channels that are not archived, in board order. Parameters as in [`channel_select`].
pub const LIST_SQL: &str = channel_select!("WHERE c.archived_at IS NULL ORDER BY c.position");

/// One channel, archived or not (`$5` is the slug). Parameters as in [`channel_select`].
const GET_SQL: &str = channel_select!("WHERE c.slug = $5");

/// One channel as the screens read it.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ChannelRow {
    /// The channel's address, for example `going-live`. Threads point at this text.
    pub slug: String,
    /// The name as typed.
    pub name: String,
    /// What the channel is for.
    pub purpose: String,
    /// One of the seven default channels (never archived).
    pub is_default: bool,
    /// Board order, 1 first.
    pub position: i32,
    /// The admin who made it (none for the seeded seven).
    pub created_by: Option<Uuid>,
    /// When it was made.
    pub created_at: DateTime<Utc>,
    /// When it was archived, if it was.
    pub archived_at: Option<DateTime<Utc>>,
    /// The agents in the channel, in the order the caller asked for.
    pub agents: Vec<String>,
    /// Agents post when work starts.
    pub on_start: bool,
    /// Agents post when something needs a person.
    pub on_needs_person: bool,
    /// Agents post when work is finished.
    pub on_finished: bool,
    /// The asking admin's notify choice: `named`, `every_thread` or `never`.
    pub notify: String,
}

/// A channel to insert. The slug is already worked out from the name.
#[derive(Debug, Clone)]
pub struct NewChannel<'a> {
    /// The address.
    pub slug: &'a str,
    /// The name as typed (trimmed).
    pub name: &'a str,
    /// What it is for.
    pub purpose: &'a str,
    /// The admin who makes it.
    pub created_by: Uuid,
}

/// How [`insert`] ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inserted {
    /// The channel was made.
    Made,
    /// The slug or the name (in any case) is already a channel's, archived or not.
    NameTaken,
}

/// Take the registry lock until the transaction ends. Call it first in any transaction that
/// creates a channel, so the next free position is read and written under the lock.
pub async fn lock_registry(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(REGISTRY_LOCK_KEY)
        .execute(conn)
        .await?;
    Ok(())
}

/// The channels that are not archived, in board order. `agent_order` is how each channel's agents
/// are sorted; `admin_id` picks whose notify choice comes back.
pub async fn list(
    conn: &mut PgConnection,
    admin_id: Uuid,
    agent_order: &[String],
) -> Result<Vec<ChannelRow>, sqlx::Error> {
    sqlx::query_as(LIST_SQL)
        .bind(agent_order)
        .bind(admin_id)
        .bind(DEFAULT_POST_WHEN)
        .bind(DEFAULT_NOTIFY)
        .fetch_all(conn)
        .await
}

/// One channel by slug, archived or not.
pub async fn get(
    conn: &mut PgConnection,
    slug: &str,
    admin_id: Uuid,
    agent_order: &[String],
) -> Result<Option<ChannelRow>, sqlx::Error> {
    sqlx::query_as(GET_SQL)
        .bind(agent_order)
        .bind(admin_id)
        .bind(DEFAULT_POST_WHEN)
        .bind(DEFAULT_NOTIFY)
        .bind(slug)
        .fetch_optional(conn)
        .await
}

/// Lock one channel row and say whether it is archived and whether it is a default.
/// `None` when there is no such channel.
pub async fn lock_one(
    conn: &mut PgConnection,
    slug: &str,
) -> Result<Option<(bool, bool)>, sqlx::Error> {
    let row: Option<(bool, bool)> = sqlx::query_as(
        "SELECT is_default, archived_at IS NOT NULL FROM ss_channels WHERE slug = $1 FOR UPDATE",
    )
    .bind(slug)
    .fetch_optional(conn)
    .await?;
    Ok(row)
}

/// `name` as Unicode compatibility-decomposed text (NFKD), so "Cafe" with an accent can be turned
/// into an address by dropping the accent marks. Postgres does it, so no new crate is needed.
pub async fn normalize_name(conn: &mut PgConnection, name: &str) -> Result<String, sqlx::Error> {
    sqlx::query_scalar("SELECT normalize($1, NFKD)")
        .bind(name)
        .fetch_one(conn)
        .await
}

/// The next free board position. Call under [`lock_registry`].
pub async fn next_position(conn: &mut PgConnection) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar("SELECT COALESCE(MAX(position), 0) + 1 FROM ss_channels")
        .fetch_one(conn)
        .await
}

/// Make the channel at `position`, a custom one (never a default). The conflict clause covers the
/// primary key (slug) and the case-blind name index, so a taken name is an answer, not an error.
/// Call under [`lock_registry`].
pub async fn insert(
    conn: &mut PgConnection,
    channel: &NewChannel<'_>,
    position: i32,
) -> Result<Inserted, sqlx::Error> {
    let made = sqlx::query(
        "INSERT INTO ss_channels (slug, name, purpose, is_default, position, created_by) \
         VALUES ($1, $2, $3, false, $4, $5) \
         ON CONFLICT DO NOTHING",
    )
    .bind(channel.slug)
    .bind(channel.name)
    .bind(channel.purpose)
    .bind(position)
    .bind(channel.created_by)
    .execute(conn)
    .await?
    .rows_affected();
    Ok(if made == 1 {
        Inserted::Made
    } else {
        Inserted::NameTaken
    })
}

/// Whether a channel (archived or not) already has this address.
pub async fn slug_exists(conn: &mut PgConnection, slug: &str) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ss_channels WHERE slug = $1)")
        .bind(slug)
        .fetch_one(conn)
        .await
}

/// Whether another channel already has this address or this name (in any case).
pub async fn name_or_slug_taken(
    conn: &mut PgConnection,
    slug: &str,
    name: &str,
    except_slug: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ss_channels \
                        WHERE slug <> $3 AND (slug = $1 OR lower(btrim(name)) = lower(btrim($2))))",
    )
    .bind(slug)
    .bind(name)
    .bind(except_slug)
    .fetch_one(conn)
    .await
}

/// Change the name and purpose of a channel. `None` leaves a field as it is.
pub async fn update_details(
    conn: &mut PgConnection,
    slug: &str,
    name: Option<&str>,
    purpose: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_channels SET name = COALESCE($2, name), purpose = COALESCE($3, purpose) \
         WHERE slug = $1",
    )
    .bind(slug)
    .bind(name)
    .bind(purpose)
    .execute(conn)
    .await?;
    Ok(())
}

/// Put `agents` in the channel. Only inserts: it is what a new channel needs, and what
/// [`replace_agents`] does after it has removed the ones that left.
pub async fn add_agents(
    conn: &mut PgConnection,
    slug: &str,
    agents: &[String],
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_channel_agents (channel_slug, agent_slug) \
         SELECT $1, a FROM unnest($2::text[]) AS a \
         ON CONFLICT DO NOTHING",
    )
    .bind(slug)
    .bind(agents)
    .execute(conn)
    .await?;
    Ok(())
}

/// Make `agents` the whole membership of an existing channel: one delete of the ones that left
/// and one insert of the ones that came, both set based.
pub async fn replace_agents(
    conn: &mut PgConnection,
    slug: &str,
    agents: &[String],
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM ss_channel_agents WHERE channel_slug = $1 AND agent_slug <> ALL($2)")
        .bind(slug)
        .bind(agents)
        .execute(&mut *conn)
        .await?;
    add_agents(conn, slug, agents).await
}

/// Set when agents post in the channel.
pub async fn set_post_rules(
    conn: &mut PgConnection,
    slug: &str,
    on_start: bool,
    on_needs_person: bool,
    on_finished: bool,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_channel_post_rules (channel_slug, on_start, on_needs_person, on_finished) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (channel_slug) DO UPDATE \
             SET on_start = EXCLUDED.on_start, \
                 on_needs_person = EXCLUDED.on_needs_person, \
                 on_finished = EXCLUDED.on_finished",
    )
    .bind(slug)
    .bind(on_start)
    .bind(on_needs_person)
    .bind(on_finished)
    .execute(conn)
    .await?;
    Ok(())
}

/// Set one admin's notify choice for a channel.
pub async fn set_notify(
    conn: &mut PgConnection,
    slug: &str,
    admin_id: Uuid,
    notify: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_channel_admin_prefs (channel_slug, admin_id, notify) \
         VALUES ($1, $2, $3) \
         ON CONFLICT (channel_slug, admin_id) DO UPDATE SET notify = EXCLUDED.notify, updated_at = now()",
    )
    .bind(slug)
    .bind(admin_id)
    .bind(notify)
    .execute(conn)
    .await?;
    Ok(())
}

/// Archive a channel and return its name. `None` when it was archived already (nothing changes
/// then) or does not exist.
pub async fn archive(conn: &mut PgConnection, slug: &str) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE ss_channels SET archived_at = now() \
         WHERE slug = $1 AND archived_at IS NULL RETURNING name",
    )
    .bind(slug)
    .fetch_optional(conn)
    .await
}

/// Whether `agent` is a member of the channel `slug` and the channel is not archived.
pub async fn agent_may_post(
    conn: &mut PgConnection,
    agent: &str,
    slug: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS ( \
             SELECT 1 FROM ss_channel_agents a \
             JOIN ss_channels c ON c.slug = a.channel_slug \
             WHERE a.agent_slug = $1 AND a.channel_slug = $2 AND c.archived_at IS NULL)",
    )
    .bind(agent)
    .bind(slug)
    .fetch_one(conn)
    .await
}
