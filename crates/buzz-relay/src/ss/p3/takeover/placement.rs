//! Where the agents run: the placement table, the current placement of each agent and the
//! statements that read and write it.
//!
//! An agent that has never moved has no row: it is placed on its home computer
//! (`ss_agents.home_computer_id`) at generation 1. A move inserts one row per agent with that
//! agent's next generation, so the current placement is the row with the highest generation, or
//! the implied one. [`home_for`] answers "which computer may claim this agent's jobs, and at
//! which generation": it replaces Phase 2's one function `claim_allowed` (the queue hooks task
//! reads it).
//!
//! Cost shape (7 agents; a move is rare, so the history stays small): every read of the current
//! placements is seven primary key probes `(agent, generation DESC) LIMIT 1`, driven by the seven
//! `ss_agents` rows. Nothing scans the history.

use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgExecutor};
use uuid::Uuid;

use buzz_core::ss::settings as registry;

use crate::ss::connections::ai_account::CLOCK_AHEAD_SECONDS;

use super::decide::{AgentFacts, ComputerFacts, Move, State};

/// The alert a takeover that cannot happen raises.
pub const BLOCKED_ALERT: &str = "takeover_blocked";

/// The advisory lock key text: `pg_try_advisory_xact_lock(hashtext('ss_takeover'))`.
pub const LOCK_KEY: &str = "ss_takeover";

/// The agents in the order the Computer board lists them (the order the heartbeat reply uses).
pub fn agent_order() -> Vec<String> {
    crate::ss::computers::AGENT_ORDER
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
}

/// The settings the takeover tick reads, in the order [`Settings::from_json`] expects.
pub const SETTING_KEYS: [&str; 5] = [
    "computers.takeover_minutes",
    "computers.giveback_minutes",
    "computers.min_dwell_minutes",
    "computers.lease_beats",
    "computers.heartbeat_seconds",
];

/// The in-force value of each takeover setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// `computers.takeover_minutes`.
    pub takeover_minutes: i64,
    /// `computers.giveback_minutes`.
    pub giveback_minutes: i64,
    /// `computers.min_dwell_minutes`.
    pub min_dwell_minutes: i64,
    /// `computers.lease_beats`.
    pub lease_beats: i64,
    /// `computers.heartbeat_seconds`.
    pub heartbeat_seconds: i64,
}

impl Settings {
    fn from_json(map: &Value) -> Self {
        let get = |key: &str| {
            map.get(key)
                .and_then(Value::as_i64)
                .or_else(|| registry::def(key).and_then(|d| d.default.as_i64()))
                .unwrap_or(0)
        };
        Self {
            takeover_minutes: get(SETTING_KEYS[0]),
            giveback_minutes: get(SETTING_KEYS[1]),
            min_dwell_minutes: get(SETTING_KEYS[2]),
            lease_beats: get(SETTING_KEYS[3]),
            heartbeat_seconds: get(SETTING_KEYS[4]),
        }
    }

    /// How long a lease lasts: `lease_beats` heartbeats.
    pub fn lease(&self) -> Duration {
        Duration::seconds(self.lease_beats.saturating_mul(self.heartbeat_seconds))
    }
}

/// The lock of a tick, taken in its OWN statement before the state read. Under READ COMMITTED a
/// statement's snapshot is taken when it starts, so a read that shared this statement could be
/// older than the lock and miss a placement the previous holder committed a moment before. The
/// transaction-scoped form is released by the commit or rollback, so a crashed machine cannot
/// leave it held.
pub const LOCK_SQL: &str = "SELECT pg_try_advisory_xact_lock(hashtext('ss_takeover'))";

/// The one read of a tick: the whole state as one JSON document, read after [`LOCK_SQL`].
///
/// `$1` now, `$2` the setting keys, `$3` the default heartbeat seconds, `$4` the seconds an AI test
/// stays fresh, `$5` the clock-ahead tolerance in seconds (`CLOCK_AHEAD_SECONDS`, the same one
/// the AI account judge uses). The candidate list is cut at eight computers (most recently
/// tested first), whatever the table holds. A candidate whose AI test is dated more than `$5`
/// ahead of `$1` is refused, so a wrong clock cannot keep it fresh until the stated date
/// passes. Within that tolerance a future-dated test time is clamped to `$1`: it counts as
/// run now, never as newer than now.
pub const STATE_SQL: &str = "WITH cur AS ( \
         SELECT a.slug AS agent, a.status AS status, a.home_computer_id AS home, \
                COALESCE(p.computer_id, a.home_computer_id) AS computer, \
                COALESCE(p.generation, 1::bigint) AS generation, \
                COALESCE(p.changed_at, 'epoch'::timestamptz) AS placed_at \
         FROM ss_agents a \
         LEFT JOIN LATERAL ( \
             SELECT computer_id, generation, changed_at FROM ss_agent_placements \
             WHERE agent = a.slug ORDER BY generation DESC LIMIT 1 \
         ) p ON true \
         WHERE a.home_computer_id IS NOT NULL \
     ), hb AS ( \
         SELECT COALESCE((SELECT (value #>> '{}')::bigint FROM ss_settings \
                          WHERE key = 'computers.heartbeat_seconds' \
                          ORDER BY version DESC LIMIT 1), $3::bigint) AS seconds \
     ), cand AS ( \
         SELECT c.id FROM ss_computers c \
         JOIN ss_computer_ai_status ai ON ai.computer_id = c.id \
         CROSS JOIN hb \
         WHERE ai.test_ok AND ai.checked_at <= $1 + $5::bigint * interval '1 second' \
           AND LEAST(ai.checked_at, $1) > $1 - $4::bigint * interval '1 second' \
           AND c.last_heartbeat_at > $1 - (hb.seconds * 3) * interval '1 second' \
         ORDER BY LEAST(ai.checked_at, $1) DESC, c.id LIMIT 8 \
     ), rel AS ( \
         SELECT computer AS id FROM cur UNION SELECT home FROM cur UNION SELECT id FROM cand \
     ) \
     SELECT json_build_object( \
              'settings', (SELECT COALESCE(json_object_agg(k.key, s.value), '{}'::json) \
                           FROM unnest($2::text[]) AS k(key) \
                           JOIN LATERAL (SELECT value FROM ss_settings WHERE key = k.key \
                                         ORDER BY version DESC LIMIT 1) s ON true), \
              'agents', (SELECT COALESCE(json_agg(json_build_object( \
                              'agent', cur.agent, 'off', cur.status = 'off', 'home', cur.home, \
                              'computer', cur.computer, 'generation', cur.generation, \
                              'placed_at', cur.placed_at) ORDER BY cur.agent), '[]'::json) FROM cur), \
              'computers', (SELECT COALESCE(json_agg(json_build_object( \
                              'id', c.id, 'last_heartbeat_at', c.last_heartbeat_at, \
                              'online_since', pr.online_since, \
                              'ai_ok_at', CASE WHEN ai.test_ok THEN LEAST(ai.checked_at, $1) END, \
                              'running_job', EXISTS (SELECT 1 FROM ss_agent_jobs j \
                                  WHERE j.claimed_by_computer_id = c.id \
                                    AND j.status IN ('claimed', 'running')))), '[]'::json) \
                            FROM rel JOIN ss_computers c ON c.id = rel.id \
                            LEFT JOIN ss_computer_presence pr ON pr.computer_id = c.id \
                            LEFT JOIN ss_computer_ai_status ai ON ai.computer_id = c.id), \
              'blocked_open', EXISTS (SELECT 1 FROM ss_alerts WHERE kind = 'takeover_blocked' \
                                      AND cleared_at IS NULL) \
            ) AS state";

/// One agent as the state document carries it.
#[derive(Deserialize)]
struct AgentDoc {
    agent: String,
    off: bool,
    home: Uuid,
    computer: Uuid,
    generation: i64,
    placed_at: DateTime<Utc>,
}

/// One computer as the state document carries it.
#[derive(Deserialize)]
struct ComputerDoc {
    id: Uuid,
    last_heartbeat_at: DateTime<Utc>,
    online_since: Option<DateTime<Utc>>,
    ai_ok_at: Option<DateTime<Utc>>,
    running_job: bool,
}

#[derive(Deserialize)]
struct StateDoc {
    settings: Value,
    agents: Vec<AgentDoc>,
    computers: Vec<ComputerDoc>,
    blocked_open: bool,
}

/// What one tick read.
#[derive(Debug)]
pub struct Snapshot {
    /// The facts the pure rules decide on.
    pub state: State,
    /// The settings in force.
    pub settings: Settings,
    /// A `takeover_blocked` alert is open now.
    pub blocked_open: bool,
}

/// Take the advisory lock (one statement), then read the state (a second statement, so its
/// snapshot is newer than the lock). `None`: another machine holds the lock, so this one does
/// nothing.
pub async fn lock_and_read(
    conn: &mut PgConnection,
    now: DateTime<Utc>,
    ai_fresh: Duration,
) -> Result<Option<Snapshot>, sqlx::Error> {
    let default_heartbeat = registry::def(SETTING_KEYS[4])
        .and_then(|d| d.default.as_i64())
        .unwrap_or(30);
    let keys: Vec<String> = SETTING_KEYS.iter().map(|k| (*k).to_owned()).collect();
    let locked: bool = sqlx::query_scalar(LOCK_SQL).fetch_one(&mut *conn).await?;
    if !locked {
        return Ok(None);
    }
    let doc: sqlx::types::Json<serde_json::Value> = sqlx::query_scalar(STATE_SQL)
        .bind(now)
        .bind(keys)
        .bind(default_heartbeat)
        .bind(ai_fresh.num_seconds())
        .bind(CLOCK_AHEAD_SECONDS as i64)
        .fetch_one(&mut *conn)
        .await?;
    let doc: StateDoc =
        serde_json::from_value(doc.0).map_err(|e| sqlx::Error::Decode(Box::new(e)))?;
    let home = doc.agents.first().map(|a| a.home);
    Ok(Some(Snapshot {
        settings: Settings::from_json(&doc.settings),
        blocked_open: doc.blocked_open,
        state: State {
            home,
            agents: doc
                .agents
                .into_iter()
                .map(|a| AgentFacts {
                    agent: a.agent,
                    off: a.off,
                    computer: a.computer,
                    generation: a.generation,
                    placed_at: a.placed_at,
                })
                .collect(),
            computers: doc
                .computers
                .into_iter()
                .map(|c| ComputerFacts {
                    id: c.id,
                    last_heartbeat_at: c.last_heartbeat_at,
                    online_since: c.online_since,
                    ai_ok_at: c.ai_ok_at,
                    running_job: c.running_job,
                })
                .collect(),
        },
    }))
}

/// Insert the new placements of a move and clear any open `takeover_blocked` alert, in one
/// statement. `$1` computer, `$2` lease end, `$3` reason, `$4` the time, `$5` agents, `$6` their
/// generations. Returns how many placement rows went in. A row that is already there (another
/// machine moved the same agent to the same generation) is not overwritten, so the count falls
/// short and the caller rolls back.
pub const MOVE_SQL: &str = "WITH ins AS ( \
         INSERT INTO ss_agent_placements (agent, generation, computer_id, lease_until, reason, changed_at) \
         SELECT m.agent, m.generation, $1, $2, $3, $4 \
         FROM unnest($5::text[], $6::bigint[]) AS m(agent, generation) \
         ON CONFLICT (agent, generation) DO NOTHING \
         RETURNING agent \
     ), clr AS ( \
         UPDATE ss_alerts SET cleared_at = $4 \
         WHERE kind = 'takeover_blocked' AND cleared_at IS NULL RETURNING id \
     ) \
     SELECT count(*) FROM ins";

/// Write a move's placements. Returns the number of rows inserted.
pub async fn write_move(
    conn: &mut PgConnection,
    change: &Move,
    now: DateTime<Utc>,
    lease: Duration,
) -> Result<usize, sqlx::Error> {
    let agents: Vec<String> = change.agents.iter().map(|(a, _)| a.clone()).collect();
    let generations: Vec<i64> = change.agents.iter().map(|(_, g)| *g).collect();
    let inserted: i64 = sqlx::query_scalar(MOVE_SQL)
        .bind(change.to)
        .bind(now + lease)
        .bind(change.reason.as_str())
        .bind(now)
        .bind(agents)
        .bind(generations)
        .fetch_one(&mut *conn)
        .await?;
    Ok(usize::try_from(inserted).unwrap_or(0))
}

/// Raise `takeover_blocked` (one open at most: the partial unique index makes a second raise a
/// no-op). `$1` the stuck computer, `$2` the detail.
pub const RAISE_BLOCKED_SQL: &str = "INSERT INTO ss_alerts (kind, target, detail) \
     VALUES ('takeover_blocked', $1, $2) \
     ON CONFLICT (kind, target) WHERE cleared_at IS NULL DO NOTHING";

/// Raise the alert.
pub async fn raise_blocked(
    conn: &mut PgConnection,
    placed: Uuid,
    detail: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(RAISE_BLOCKED_SQL)
        .bind(placed.to_string())
        .bind(detail)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Clear the open `takeover_blocked` alert, if any. `$1` the time.
pub const CLEAR_BLOCKED_SQL: &str = "UPDATE ss_alerts SET cleared_at = $1 \
     WHERE kind = 'takeover_blocked' AND cleared_at IS NULL";

/// Clear the alert.
pub async fn clear_blocked(conn: &mut PgConnection, now: DateTime<Utc>) -> Result<(), sqlx::Error> {
    sqlx::query(CLEAR_BLOCKED_SQL)
        .bind(now)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Which computer an agent is placed on, and at which generation, or `None` when the agent has
/// no home computer (nothing is placed until the agents have a home). One statement, one primary
/// key probe on the agent and one range probe on its placements.
///
/// This is what the queue hooks task reads to replace Phase 2's `claim_allowed`: a computer may
/// claim the agent's jobs only when it is the placed one and presents the same generation.
pub async fn home_for<'e>(
    executor: impl PgExecutor<'e>,
    agent: &str,
) -> Result<Option<(Uuid, i64)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT COALESCE(p.computer_id, a.home_computer_id), COALESCE(p.generation, 1::bigint) \
         FROM ss_agents a \
         LEFT JOIN LATERAL ( \
             SELECT computer_id, generation FROM ss_agent_placements \
             WHERE agent = a.slug ORDER BY generation DESC LIMIT 1 \
         ) p ON true \
         WHERE a.slug = $1 AND a.home_computer_id IS NOT NULL",
    )
    .bind(agent)
    .fetch_optional(executor)
    .await
}

/// Record that this computer just sent a heartbeat: when the gap since the one before was longer
/// than three beats, "online since" starts again. One primary key upsert. `$2` is the online
/// window in seconds.
pub const PRESENCE_SQL: &str = "INSERT INTO ss_computer_presence (computer_id, seen_at, online_since) \
     VALUES ($1, now(), now()) \
     ON CONFLICT (computer_id) DO UPDATE SET \
        online_since = CASE WHEN ss_computer_presence.seen_at < now() - $2::bigint * interval '1 second' \
                            THEN now() ELSE ss_computer_presence.online_since END, \
        seen_at = now()";

/// The placements of one computer, for its heartbeat reply. `$1` the computer, `$2` heartbeat
/// seconds, `$3` the default lease beats, `$4` the agent order. Only this computer's agents are
/// listed; `run` is false for an agent whose status is `off`. The lease is `now()` plus
/// `computers.lease_beats` beats.
pub const REPLY_SQL: &str = "WITH s AS ( \
         SELECT COALESCE((SELECT (value #>> '{}')::bigint FROM ss_settings \
                          WHERE key = 'computers.lease_beats' ORDER BY version DESC LIMIT 1), \
                         $3::bigint) AS beats \
     ) \
     SELECT a.slug, (a.status <> 'off') AS run, COALESCE(p.generation, 1::bigint) AS generation, \
            now() + (s.beats * $2::bigint) * interval '1 second' AS lease_until \
     FROM ss_agents a CROSS JOIN s \
     LEFT JOIN LATERAL ( \
         SELECT computer_id, generation FROM ss_agent_placements \
         WHERE agent = a.slug ORDER BY generation DESC LIMIT 1 \
     ) p ON true \
     WHERE a.home_computer_id IS NOT NULL \
       AND COALESCE(p.computer_id, a.home_computer_id) = $1 \
     ORDER BY array_position($4::text[], a.slug)";

/// The placements a heartbeat reply lists: `[{ agent, run, generation, leaseUntil }]`.
pub async fn reply_for(
    conn: &mut PgConnection,
    computer: Uuid,
    heartbeat_seconds: i64,
) -> Result<Vec<Value>, sqlx::Error> {
    let default_beats = registry::def(SETTING_KEYS[3])
        .and_then(|d| d.default.as_i64())
        .unwrap_or(3);
    let rows: Vec<(String, bool, i64, DateTime<Utc>)> = sqlx::query_as(REPLY_SQL)
        .bind(computer)
        .bind(heartbeat_seconds)
        .bind(default_beats)
        .bind(agent_order())
        .fetch_all(&mut *conn)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(agent, run, generation, lease_until)| {
            json!({
                "agent": agent,
                "run": run,
                "generation": generation,
                "leaseUntil": lease_until.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
            })
        })
        .collect())
}

/// Note the heartbeat in the presence table.
pub async fn note_presence(
    conn: &mut PgConnection,
    computer: Uuid,
    heartbeat_seconds: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(PRESENCE_SQL)
        .bind(computer)
        .bind(heartbeat_seconds.saturating_mul(super::decide::ONLINE_BEATS))
        .execute(&mut *conn)
        .await?;
    Ok(())
}
