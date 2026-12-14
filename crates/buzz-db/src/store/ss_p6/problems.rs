//! Agent problems (P6-T23): the table `ss_agent_problems` (migration 1504).
//!
//! An agent has a problem while something it needs is not working: an outside account that needs
//! attention (an open `connection_needs_attention` alert) or a browser site that is signed out. The
//! rows are derived: [`sync`] makes the open rows equal the causes that exist right now, in one
//! statement, so it can run every minute on every relay machine.
//!
//! Cost shape: the causes are at most 15 open connection alerts and the browser sites (tens of
//! rows) unnested by `used_by`; the open problems are under 20 rows (partial unique index). One
//! statement does the whole sync, and one grouped count of queued jobs (the partial queued index,
//! only for agents that have a problem) refreshes `waiting_count`. History is never read here.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

/// One problem as stored.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct ProblemRow {
    /// The problem's id.
    pub id: Uuid,
    /// The agent that has stopped.
    pub agent_slug: String,
    /// `connection` or `browser_site`.
    pub reason: String,
    /// The connection kind or the site id.
    pub source: String,
    /// When the problem was first seen.
    pub since: DateTime<Utc>,
    /// When the cause was gone; `None` while the agent is stopped.
    pub cleared_at: Option<DateTime<Utc>>,
    /// The notice is hidden until then.
    pub snoozed_until: Option<DateTime<Utc>>,
    /// Queued jobs of the agent that wait because of it.
    pub waiting_count: i32,
}

const COLUMNS: &str =
    "id, agent_slug, reason, source, since, cleared_at, snoozed_until, waiting_count";

/// What one [`sync`] changed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Synced {
    /// Problems opened by this call: (agent, reason, source).
    pub raised: Vec<(String, String, String)>,
    /// Problems cleared by this call: (agent, reason, source).
    pub cleared: Vec<(String, String, String)>,
}

/// The production statement of [`sync`] (binds: now, the connection kinds, the connection
/// agents). Exposed so a speed proof can EXPLAIN this exact statement instead of a hand copied
/// one.
pub const SYNC_SQL: &str = "WITH desired AS ( \
         SELECT m.agent AS agent_slug, 'connection'::text AS reason, a.target AS source \
           FROM ss_alerts a \
           JOIN unnest($2::text[], $3::text[]) AS m(kind, agent) ON m.kind = a.target \
          WHERE a.kind = 'connection_needs_attention' AND a.cleared_at IS NULL \
         UNION \
         SELECT u.agent, 'browser_site', s.id \
           FROM ss_browser_sites s, unnest(s.used_by) AS u(agent) \
          WHERE s.needs_sign_in AND s.sign_in IN ('needs_attention', 'not_signed_in') \
     ), \
     raised AS ( \
         INSERT INTO ss_agent_problems (agent_slug, reason, source, since) \
         SELECT agent_slug, reason, source, $1 FROM desired \
         ON CONFLICT (agent_slug, reason, source) WHERE cleared_at IS NULL DO NOTHING \
         RETURNING agent_slug, reason, source \
     ), \
     cleared AS ( \
         UPDATE ss_agent_problems p SET cleared_at = GREATEST($1, p.since) \
          WHERE p.cleared_at IS NULL AND NOT EXISTS ( \
              SELECT 1 FROM desired d WHERE d.agent_slug = p.agent_slug \
                 AND d.reason = p.reason AND d.source = p.source) \
         RETURNING agent_slug, reason, source \
     ) \
     SELECT agent_slug, reason, source, true FROM raised \
     UNION ALL SELECT agent_slug, reason, source, false FROM cleared \
     ORDER BY 1, 2, 3";

/// The production statement of the waiting-count refresh (the second half of [`sync`]). Exposed
/// so a speed proof can EXPLAIN this exact statement instead of a hand copied one.
pub const REFRESH_WAITING_SQL: &str = "WITH open AS ( \
         SELECT id, agent_slug FROM ss_agent_problems WHERE cleared_at IS NULL \
     ), q AS ( \
         SELECT agent_slug, count(*)::int AS n FROM ss_agent_jobs \
          WHERE status = 'queued' AND agent_slug IN (SELECT agent_slug FROM open) \
          GROUP BY agent_slug \
     ) \
     UPDATE ss_agent_problems p SET waiting_count = COALESCE(q.n, 0) \
       FROM open o LEFT JOIN q ON q.agent_slug = o.agent_slug \
      WHERE p.id = o.id AND p.waiting_count IS DISTINCT FROM COALESCE(q.n, 0)";

/// The production statement of [`list_visible`] (binds: now). Exposed so a speed proof can
/// EXPLAIN this exact statement instead of a hand copied one.
pub fn list_visible_sql() -> String {
    format!(
        "SELECT {COLUMNS} FROM ss_agent_problems \
         WHERE cleared_at IS NULL AND (snoozed_until IS NULL OR snoozed_until <= $1) \
         ORDER BY since, id"
    )
}

/// Make the open problems equal the causes that exist now.
///
/// `connection_kinds[i]` is used by `connection_agents[i]` (parallel slices, so a connection used by
/// four agents is four entries). A connection with an open `connection_needs_attention` alert gives
/// each of its agents a problem; a browser site whose sign-in is `needs_attention` or
/// `not_signed_in` gives a problem to each agent in its `used_by`. A problem with no cause any more
/// is cleared at `now`; one that is still caused keeps its row, its `since` and its snooze. Two
/// syncs at once give the same rows (a lock and the unique index decide).
pub async fn sync(
    conn: &mut PgConnection,
    now: DateTime<Utc>,
    connection_kinds: &[&str],
    connection_agents: &[&str],
) -> Result<Synced, sqlx::Error> {
    debug_assert_eq!(connection_kinds.len(), connection_agents.len());
    let kinds: Vec<String> = connection_kinds.iter().map(|s| (*s).to_owned()).collect();
    let agents: Vec<String> = connection_agents.iter().map(|s| (*s).to_owned()).collect();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('ss_agent_problems_sync', 0))")
        .execute(&mut *conn)
        .await?;
    let rows: Vec<(String, String, String, bool)> = sqlx::query_as(SYNC_SQL)
        .bind(now)
        .bind(&kinds)
        .bind(&agents)
        .fetch_all(&mut *conn)
        .await?;
    let mut synced = Synced::default();
    for (agent, reason, source, was_raised) in rows {
        if was_raised {
            synced.raised.push((agent, reason, source));
        } else {
            synced.cleared.push((agent, reason, source));
        }
    }
    refresh_waiting(&mut *conn).await?;
    Ok(synced)
}

/// Set `waiting_count` of every open problem to the number of queued jobs its agent has. One
/// grouped count over the partial queued index for the agents that have a problem.
async fn refresh_waiting(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query(REFRESH_WAITING_SQL).execute(&mut *conn).await?;
    Ok(())
}

/// The open problems that are not snoozed at `now`, oldest first. Under 20 rows.
pub async fn list_visible(
    conn: &mut PgConnection,
    now: DateTime<Utc>,
) -> Result<Vec<ProblemRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(list_visible_sql()))
        .bind(now)
        .fetch_all(&mut *conn)
        .await
}

/// Hide an open problem's notice until `until`. `None` when there is no such open problem.
pub async fn snooze(
    conn: &mut PgConnection,
    id: Uuid,
    until: DateTime<Utc>,
) -> Result<Option<ProblemRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "UPDATE ss_agent_problems SET snoozed_until = $2 \
         WHERE id = $1 AND cleared_at IS NULL RETURNING {COLUMNS}"
    )))
    .bind(id)
    .bind(until)
    .fetch_optional(&mut *conn)
    .await
}

/// The agents that have an open problem, snoozed or not (a snooze hides the notice, not the stop).
pub async fn stopped_agents(conn: &mut PgConnection) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT agent_slug FROM ss_agent_problems WHERE cleared_at IS NULL ORDER BY 1",
    )
    .fetch_all(&mut *conn)
    .await
}
