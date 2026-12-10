//! Budgets and schedules: the counters behind `admit` (P6-T22).
//!
//! Tables: `ss_agent_schedules`, `ss_agent_usage_daily`, `ss_agent_usage_client_daily` (migration
//! 1503) and the cap on `ss_agents.daily_job_cap`. Every function takes a connection so the caller
//! owns the transaction.
//!
//! Cost shape: [`agent_context`] is one primary key read of `ss_agents` joined to its schedule row. Each counter bump is one primary key upsert.
//! [`budget_rows`] is one grouped pass over at most 31 x 7 usage rows (a primary key range on `day`).

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

/// Everything `admit` needs to know about one agent, read in one statement.
#[derive(Debug, Clone, FromRow)]
pub struct AgentContext {
    /// The agent's daily cap now.
    pub daily_job_cap: i32,
    /// Window kind: `weekdays`, `every_day`, `day_and_night`, `on_trigger` or `weekly`.
    pub kind: String,
    /// Day of the week for a weekly window (0 = Sunday).
    pub weekday: Option<i16>,
    /// First minute of the window, after midnight Johannesburg time.
    pub from_minute: Option<i16>,
    /// First minute after the window; `None` for a weekly window means the end of the day.
    pub to_minute: Option<i16>,
    /// The On switch.
    pub is_on: bool,
}

/// Is an agent on? ONE function decides, for the page and for `admit` alike. A missing schedule
/// row means Off (fail closed: no spend without a schedule).
pub fn is_on(schedule_is_on: Option<bool>) -> bool {
    schedule_is_on == Some(true)
}

/// Read the agent and its schedule in one statement. `None` when the agent has no row (the
/// bootstrap never ran) or no schedule row. The budget settings are read by the caller through
/// `settings::get`, so an unknown key is an error and never a silent default.
pub async fn agent_context(
    conn: &mut PgConnection,
    agent: &str,
) -> Result<Option<AgentContext>, sqlx::Error> {
    sqlx::query_as(
        "SELECT a.daily_job_cap, s.kind, s.weekday, s.from_minute, s.to_minute, s.is_on \
         FROM ss_agents a JOIN ss_agent_schedules s ON s.agent = a.slug \
         WHERE a.slug = $1",
    )
    .bind(agent)
    .fetch_optional(&mut *conn)
    .await
}

/// The two counters after one attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bumped {
    /// The client's count after this job, or `None` when the client was at its limit.
    pub client: Option<i32>,
    /// The agent's count after this job, or `None` when it was not counted (the client was at its
    /// limit, or the agent is at its cap and set to pause).
    pub agent: Option<i32>,
    /// The agent's cap as THIS statement saw it (the one its `WHERE` compared with), so the
    /// crossings the caller decides use the same cap as the count. `None` for an unknown agent.
    pub cap: Option<i32>,
}

/// Count one job for a client and for an agent on `day`, in ONE statement.
///
/// The client row is taken first, then the agent row: every caller takes them in that order, so two
/// callers cannot deadlock, and the agent row lock (the hot one: every job of the agent queues on
/// it) is held only from this statement to the caller's commit. The agent counter runs only if the
/// client counter did (it selects from it), and only while the agent is under its LIVE cap (read
/// inside the statement, so a cap changed a moment ago is honoured) unless `pause` is false
/// ("Keeps going"). The row lock plus the `WHERE` re-checked on the newest row version after a wait
/// is what makes fifty claims for ten slots admit exactly ten.
///
/// When the client counted and the agent did not (at its cap), the client count is given back
/// before returning, so a refusal leaves no trace on either counter.
pub async fn bump_both(
    conn: &mut PgConnection,
    day: NaiveDate,
    agent: &str,
    business_id: Uuid,
    per_client: i32,
    pause: bool,
) -> Result<Bumped, sqlx::Error> {
    let (client, agent_jobs, cap): (Option<i32>, Option<i32>, Option<i32>) = sqlx::query_as(
        "WITH c AS ( \
             INSERT INTO ss_agent_usage_client_daily AS cd (day, business_id, jobs) \
             SELECT $1, $2, 1 WHERE $3 > 0 \
             ON CONFLICT (day, business_id) DO UPDATE SET jobs = cd.jobs + 1 WHERE cd.jobs < $3 \
             RETURNING jobs), \
         a AS ( \
             INSERT INTO ss_agent_usage_daily AS u (day, agent, jobs) \
             SELECT $1, ag.slug, 1 FROM ss_agents ag, c \
              WHERE ag.slug = $4 AND ($5 = false OR ag.daily_job_cap > 0) \
             ON CONFLICT (day, agent) DO UPDATE SET jobs = u.jobs + 1 \
                 WHERE $5 = false OR u.jobs < (SELECT daily_job_cap FROM ss_agents WHERE slug = $4) \
             RETURNING jobs) \
         SELECT (SELECT jobs FROM c), (SELECT jobs FROM a), \
                (SELECT daily_job_cap FROM ss_agents WHERE slug = $4)",
    )
    .bind(day)
    .bind(business_id)
    .bind(per_client)
    .bind(agent)
    .bind(pause)
    .fetch_one(&mut *conn)
    .await?;
    if client.is_some() && agent_jobs.is_none() {
        sqlx::query(
            "UPDATE ss_agent_usage_client_daily SET jobs = jobs - 1 \
             WHERE day = $1 AND business_id = $2 AND jobs > 0",
        )
        .bind(day)
        .bind(business_id)
        .execute(&mut *conn)
        .await?;
    }
    Ok(Bumped {
        client,
        agent: agent_jobs,
        cap,
    })
}

/// Is the agent at or over its live cap today? Read only on the rare path where the client limit
/// refused a job, to report the agent's cap first when both are hit (the rules crate's order).
pub async fn agent_at_cap(
    conn: &mut PgConnection,
    day: NaiveDate,
    agent: &str,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT coalesce((SELECT jobs FROM ss_agent_usage_daily WHERE day = $1 AND agent = $2), 0) \
                >= (SELECT daily_job_cap FROM ss_agents WHERE slug = $2)",
    )
    .bind(day)
    .bind(agent)
    .fetch_one(&mut *conn)
    .await
}

/// Which one-time mark of a usage row to set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// The warn line was crossed.
    Warned,
    /// The cap was reached and the agent paused.
    Capped,
    /// A job ran over the cap because the agent keeps going.
    OverCap,
}

/// Set a one-time mark and say whether this call set it (`true`) or it was already set.
pub async fn set_mark(
    conn: &mut PgConnection,
    day: NaiveDate,
    agent: &str,
    mark: Mark,
    at: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let sql = match mark {
        Mark::Warned => {
            "UPDATE ss_agent_usage_daily SET warned_at = $3 \
             WHERE day = $1 AND agent = $2 AND warned_at IS NULL"
        }
        Mark::Capped => {
            "UPDATE ss_agent_usage_daily SET capped_at = $3 \
             WHERE day = $1 AND agent = $2 AND capped_at IS NULL"
        }
        Mark::OverCap => {
            "UPDATE ss_agent_usage_daily SET over_cap_at = $3 \
             WHERE day = $1 AND agent = $2 AND over_cap_at IS NULL"
        }
    };
    Ok(sqlx::query(sql)
        .bind(day)
        .bind(agent)
        .bind(at)
        .execute(&mut *conn)
        .await?
        .rows_affected()
        == 1)
}

/// Raise an alert at `at` (one open per kind and target; a second raise is a no-op).
pub async fn raise_alert(
    conn: &mut PgConnection,
    kind: &str,
    target: &str,
    detail: &Value,
    at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_alerts (kind, target, detail, created_at) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (kind, target) WHERE cleared_at IS NULL DO NOTHING",
    )
    .bind(kind)
    .bind(target)
    .bind(detail)
    .bind(at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Clear the open budget alerts of one agent (its cap was raised), at `at`.
pub async fn clear_agent_alerts(
    conn: &mut PgConnection,
    agent: &str,
    at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_alerts SET cleared_at = $2 \
         WHERE kind IN ('agent_near_cap', 'agent_capped') AND target = $1 AND cleared_at IS NULL",
    )
    .bind(agent)
    .bind(at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Clear every open budget alert raised for a Johannesburg day before `today` (an alert says what
/// day it is about, as `YYYY-MM-DD` in its detail), whichever agent it belongs to. A Sunday-only
/// agent, or one switched off, therefore does not keep a stale alert open for days.
pub async fn clear_alerts_before(
    conn: &mut PgConnection,
    today: NaiveDate,
    at: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    Ok(sqlx::query(
        "UPDATE ss_alerts SET cleared_at = $2 \
         WHERE kind IN ('agent_near_cap', 'agent_capped') AND cleared_at IS NULL \
           AND detail ->> 'day' < $1",
    )
    .bind(today.to_string())
    .bind(at)
    .execute(&mut *conn)
    .await?
    .rows_affected())
}

/// One agent as the AgentsControl page shows it.
#[derive(Debug, Clone, FromRow)]
pub struct BudgetRow {
    /// Agent slug.
    pub slug: String,
    /// The daily cap.
    pub daily_job_cap: i32,
    /// The On switch of the schedule row; `None` when the agent has no schedule row (read it with
    /// [`is_on`], which treats that as Off).
    pub schedule_is_on: Option<bool>,
    /// The "Works" text as drawn on the board.
    pub label: Option<String>,
    /// Window kind.
    pub kind: Option<String>,
    /// Name of the agent's home computer.
    pub home_computer_name: Option<String>,
    /// Jobs admitted today.
    pub jobs_today: i32,
    /// When it hit its cap today.
    pub capped_at: Option<DateTime<Utc>>,
    /// Jobs admitted this month so far.
    pub jobs_month: i64,
    /// Days this month it stopped at its cap.
    pub capped_days: i64,
}

/// The agents with today's and this month's usage, in one grouped statement. `today` and
/// `month_start` are Johannesburg days.
pub async fn budget_rows(
    conn: &mut PgConnection,
    today: NaiveDate,
    month_start: NaiveDate,
) -> Result<Vec<BudgetRow>, sqlx::Error> {
    sqlx::query_as(
        "WITH month AS ( \
             SELECT agent, sum(jobs)::bigint AS jobs, \
                    count(*) FILTER (WHERE capped_at IS NOT NULL) AS capped_days \
             FROM ss_agent_usage_daily WHERE day BETWEEN $2 AND $1 GROUP BY agent) \
         SELECT a.slug, a.daily_job_cap, s.is_on AS schedule_is_on, s.label, s.kind, \
                c.name AS home_computer_name, coalesce(u.jobs, 0) AS jobs_today, u.capped_at, \
                coalesce(m.jobs, 0)::bigint AS jobs_month, \
                coalesce(m.capped_days, 0)::bigint AS capped_days \
         FROM ss_agents a \
         LEFT JOIN ss_agent_schedules s ON s.agent = a.slug \
         LEFT JOIN ss_computers c ON c.id = a.home_computer_id \
         LEFT JOIN ss_agent_usage_daily u ON u.day = $1 AND u.agent = a.slug \
         LEFT JOIN month m ON m.agent = a.slug",
    )
    .bind(today)
    .bind(month_start)
    .fetch_all(&mut *conn)
    .await
}

/// An agent's cap and switch as they were before a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetBefore {
    /// The cap.
    pub daily_job_cap: i32,
    /// The On switch.
    pub is_on: bool,
}

/// Change an agent's cap and On switch. Locks the agent row first, so two changes at once run one
/// after the other and each reports the state it replaced. `None` when the agent or its schedule
/// row does not exist.
pub async fn change_budget(
    conn: &mut PgConnection,
    agent: &str,
    daily_job_cap: i32,
    is_on: bool,
) -> Result<Option<BudgetBefore>, sqlx::Error> {
    let before: Option<(i32, bool)> = sqlx::query_as(
        "SELECT a.daily_job_cap, s.is_on FROM ss_agents a \
         JOIN ss_agent_schedules s ON s.agent = a.slug WHERE a.slug = $1 FOR UPDATE OF a, s",
    )
    .bind(agent)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((cap, on)) = before else {
        return Ok(None);
    };
    sqlx::query("UPDATE ss_agents SET daily_job_cap = $2 WHERE slug = $1")
        .bind(agent)
        .bind(daily_job_cap)
        .execute(&mut *conn)
        .await?;
    sqlx::query("UPDATE ss_agent_schedules SET is_on = $2 WHERE agent = $1")
        .bind(agent)
        .bind(is_on)
        .execute(&mut *conn)
        .await?;
    Ok(Some(BudgetBefore {
        daily_job_cap: cap,
        is_on: on,
    }))
}
