//! `admit`: may this agent run one more job for this client right now?
//!
//! Called once per claimed job, inside the claiming transaction. The decision order is fixed:
//! the agent exists and is On, the clock is inside its window, then the two counters.
//!
//! The counters are the only part that must be exact under a race, so they are one atomic
//! statement (see `buzz_db::ss_p6::budgets::bump_both`): `INSERT ... ON CONFLICT DO UPDATE ...
//! WHERE jobs < cap RETURNING jobs`, once for the client and once for the agent. Fifty claims for
//! ten slots therefore admit exactly ten. The client row is locked first and the agent row second
//! for every caller, so two admits cannot deadlock, and the hot agent row is held only from the
//! statement to the caller's commit. A refusal leaves no trace on either counter.
//!
//! Call it as late as possible before the claim commits: the hot agent row is held from the
//! counter statement until the caller's commit, so every job of the same agent queues behind it.
//!
//! Cost shape: one primary key read (agent and schedule), three primary key probes of
//! `ss_settings` (through `settings::get_conn`), then one statement with two primary key upserts. On the
//! crossings of a day (warn, cap, first job over the cap) one more mark update, one alert insert and
//! one activity line, written last. Never a scan.

use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc, Weekday};
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use buzz_db::ss_p6::budgets::{self as store, Mark};
use ss_p6_rules::budgets::{day_key, in_window, warn_crossed, Hm, Window};

use crate::ss::activity::{self, ActivityError, Actor, Entry, Target};
use crate::ss::settings::{self, SettingError};

/// Why a job was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denied {
    /// The agent's daily cap is used up and it is set to pause.
    AtCap,
    /// This client already has its jobs for the day.
    ClientCap,
    /// The agent is outside its work window.
    OutsideWindow,
    /// The agent's On switch is off.
    AgentOff,
    /// The agent has no row (it was never set up), so nothing runs.
    NotSetUp,
}

impl Denied {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Denied::AtCap => "at_cap",
            Denied::ClientCap => "client_cap",
            Denied::OutsideWindow => "outside_window",
            Denied::AgentOff => "agent_off",
            Denied::NotSetUp => "not_set_up",
        }
    }
}

/// The answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admit {
    /// Run it. The counters were bumped in the caller's transaction.
    Yes,
    /// Do not run it now. `not_before` is the earliest instant a retry can succeed (the next
    /// Johannesburg midnight for a cap, the next window opening for a closed window), or `None`
    /// when no clock time helps (off, not set up, or waiting for a trigger).
    Deny {
        /// Why.
        reason: Denied,
        /// When to try again.
        not_before: Option<DateTime<Utc>>,
    },
}

impl Admit {
    /// Was the job admitted?
    pub fn is_yes(&self) -> bool {
        matches!(self, Admit::Yes)
    }

    /// When a refused job may try again.
    pub fn not_before(&self) -> Option<DateTime<Utc>> {
        match self {
            Admit::Yes => None,
            Admit::Deny { not_before, .. } => *not_before,
        }
    }

    /// Why a job was refused.
    pub fn reason(&self) -> Option<Denied> {
        match self {
            Admit::Yes => None,
            Admit::Deny { reason, .. } => Some(*reason),
        }
    }
}

/// Why `admit` could not decide. The caller's transaction must not commit a claim after this.
#[derive(Debug, thiserror::Error)]
pub enum AdmitError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// The activity line for a crossing could not be written.
    #[error("activity log error: {0}")]
    Activity(#[from] ActivityError),
    /// A budget setting could not be read (an unknown key, or a stored value of the wrong kind).
    #[error("setting error: {0}")]
    Setting(#[from] SettingError),
}

/// Midnight Johannesburg after `now`, as a UTC instant (22:00 UTC the same or the next day).
pub fn next_midnight(now: DateTime<Utc>) -> DateTime<Utc> {
    local_midnight_utc(day_key(now) + Duration::days(1))
}

fn local_midnight_utc(day: NaiveDate) -> DateTime<Utc> {
    // Johannesburg is UTC+2 all year, so local midnight is 22:00 UTC the day before.
    Utc.from_utc_datetime(&day.and_hms_opt(0, 0, 0).unwrap_or_default()) - Duration::hours(2)
}

/// A whole-number setting. An unknown key or a value of the wrong kind is an error, never a 0.
async fn setting_i64(conn: &mut PgConnection, key: &str) -> Result<i64, AdmitError> {
    settings::get_conn(&mut *conn, key)
        .await?
        .as_i64()
        .ok_or_else(|| {
            AdmitError::Setting(SettingError::TypeMismatch {
                key: key.to_owned(),
                expected: "a whole number",
            })
        })
}

/// A true-or-false setting, with the same refusal as [`setting_i64`].
async fn setting_bool(conn: &mut PgConnection, key: &str) -> Result<bool, AdmitError> {
    settings::get_conn(&mut *conn, key)
        .await?
        .as_bool()
        .ok_or_else(|| {
            AdmitError::Setting(SettingError::TypeMismatch {
                key: key.to_owned(),
                expected: "true or false",
            })
        })
}

fn hm(minute: i16) -> Hm {
    let minute = u16::try_from(minute).unwrap_or(0);
    Hm::new(
        u8::try_from(minute / 60).unwrap_or(24),
        u8::try_from(minute % 60).unwrap_or(0),
    )
}

/// The rules-crate window a schedule row stands for. `None` for a row that does not make sense
/// (the table CHECK makes that unreachable, and `None` is treated as closed).
pub fn window_of(
    kind: &str,
    weekday: Option<i16>,
    from: Option<i16>,
    to: Option<i16>,
) -> Option<Window> {
    match kind {
        "day_and_night" => Some(Window::DayAndNight),
        "on_trigger" => Some(Window::OnTrigger),
        "weekdays" => Some(Window::Weekdays {
            from: hm(from?),
            to: hm(to?),
        }),
        "every_day" => Some(Window::EveryDay {
            from: hm(from?),
            to: hm(to?),
        }),
        "weekly" => Some(Window::Weekly {
            day: match weekday? {
                0 => Weekday::Sun,
                1 => Weekday::Mon,
                2 => Weekday::Tue,
                3 => Weekday::Wed,
                4 => Weekday::Thu,
                5 => Weekday::Fri,
                6 => Weekday::Sat,
                _ => return None,
            },
            from: hm(from?),
            to: to.map(hm),
        }),
        _ => None,
    }
}

/// The next instant after `now` at which `window` opens, looking at most eight days ahead.
/// The window opens at its `from` minute, so each day's candidate is checked with the rules
/// crate's own `in_window` (which knows weekdays and windows that cross midnight).
pub fn next_open(
    window: Window,
    from_minute: Option<i16>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    if matches!(window, Window::OnTrigger | Window::DayAndNight) {
        return None;
    }
    let from = i64::from(from_minute?);
    let today = day_key(now);
    for offset in 0..=8_i64 {
        let day = today.checked_add_signed(Duration::days(offset))?;
        let candidate = local_midnight_utc(day) + Duration::minutes(from);
        if candidate > now && in_window(window, candidate, false) {
            return Some(candidate);
        }
    }
    None
}

/// May `agent` run one more job for `business_id` at `now`? `triggered` is true when something
/// asked for the job (only an on-trigger agent such as the Designer reads it).
///
/// On `Admit::Yes` the counters were bumped inside the caller's transaction; the caller commits
/// the claim together with them. On `Admit::Deny` nothing was counted (the counters of a refused
/// job are given back).
pub async fn admit(
    conn: &mut PgConnection,
    agent: &str,
    business_id: Uuid,
    triggered: bool,
    now: DateTime<Utc>,
) -> Result<Admit, AdmitError> {
    let Some(ctx) = store::agent_context(conn, agent).await? else {
        return Ok(deny(Denied::NotSetUp, None));
    };
    if !store::is_on(Some(ctx.is_on)) {
        return Ok(deny(Denied::AgentOff, None));
    }
    let Some(window) = window_of(&ctx.kind, ctx.weekday, ctx.from_minute, ctx.to_minute) else {
        return Ok(deny(Denied::OutsideWindow, None));
    };
    if !in_window(window, now, triggered) {
        return Ok(deny(
            Denied::OutsideWindow,
            next_open(window, ctx.from_minute, now),
        ));
    }

    let pause = setting_bool(conn, "budgets.pause_at_cap").await?;
    let per_client = setting_i64(conn, "budgets.jobs_per_client_per_day").await?;
    // Read with the other two, before the counter statement takes the agent row: nothing inside
    // the lock but the counter and the writes that must go with it.
    let percent = u64::try_from(setting_i64(conn, "budgets.warn_percent").await?).unwrap_or(80);
    let day = day_key(now);

    // Both counters in one statement; a refusal by either leaves no trace of the other.
    let per_client = i32::try_from(per_client).unwrap_or(0);
    let bumped = store::bump_both(conn, day, agent, business_id, per_client, pause).await?;
    // The cap the statement itself compared with, so a cap changed a moment ago cannot make the
    // crossings below disagree with the count.
    let cap = bumped.cap.unwrap_or(ctx.daily_job_cap);
    let Some(after) = bumped.agent else {
        if bumped.client.is_some() {
            // The agent is at its cap (the client count was given back).
            note_capped_if_new(conn, agent, day, cap, now).await?;
            return Ok(deny(Denied::AtCap, Some(next_midnight(now))));
        }
        // The client is at its limit. The agent's cap is reported first when both are hit.
        if pause && store::agent_at_cap(conn, day, agent).await? {
            note_capped_if_new(conn, agent, day, cap, now).await?;
            return Ok(deny(Denied::AtCap, Some(next_midnight(now))));
        }
        return Ok(deny(Denied::ClientCap, Some(next_midnight(now))));
    };

    after_admit(conn, agent, day, after, cap, pause, percent, now).await?;
    Ok(Admit::Yes)
}

fn deny(reason: Denied, not_before: Option<DateTime<Utc>>) -> Admit {
    Admit::Deny { reason, not_before }
}

fn day_text(day: NaiveDate) -> String {
    format!("{:04}-{:02}-{:02}", day.year(), day.month(), day.day())
}

/// The crossings. Each is one step of an atomic counter, so exactly one admitted job sees it and
/// no mark has to be read to decide: the marks only record the time.
///
/// Order: the marks and alerts are written first and every activity line (which takes the
/// community chain lock) last, so a concurrent budget change, which takes the agent row, then the
/// alerts, then the chain, never meets this transaction the other way round.
///
/// Reaching the cap is a fact whatever `pause` says: `agent.capped` and `capped_at` are written
/// either way. Only the refusal of further jobs depends on `pause`.
#[allow(clippy::too_many_arguments)] // every input is read before the lock, see `admit`
async fn after_admit(
    conn: &mut PgConnection,
    agent: &str,
    day: NaiveDate,
    after: i32,
    cap: i32,
    pause: bool,
    percent: u64,
    now: DateTime<Utc>,
) -> Result<(), AdmitError> {
    let jobs = i64::from(after);
    let cap = i64::from(cap);
    let detail = json!({"jobs": after, "cap": cap, "day": day_text(day)});
    let mut lines: Vec<(&'static str, Value)> = Vec::new();

    if after == 1 {
        // The first job of this agent today: budget alerts of earlier days are over, for every
        // agent (a Sunday-only or switched-off agent never runs on the day after its alert).
        store::clear_alerts_before(conn, day, now).await?;
    }

    if warn_crossed(
        u64::try_from(jobs - 1).unwrap_or(0),
        u64::try_from(jobs).unwrap_or(0),
        u64::try_from(cap).unwrap_or(0),
        percent,
    ) {
        store::set_mark(conn, day, agent, Mark::Warned, now).await?;
        let mut warn = detail.clone();
        warn["percent"] = json!(percent);
        store::raise_alert(conn, "agent_near_cap", agent, &warn, now).await?;
        lines.push(("agent.near_cap", warn));
    }

    if jobs == cap {
        store::set_mark(conn, day, agent, Mark::Capped, now).await?;
        store::raise_alert(conn, "agent_capped", agent, &detail, now).await?;
        lines.push(("agent.capped", detail.clone()));
    } else if !pause && jobs > cap {
        // Keeps going past a cap that was lowered under today's count: note the cap once.
        if store::set_mark(conn, day, agent, Mark::Capped, now).await? {
            store::raise_alert(conn, "agent_capped", agent, &detail, now).await?;
            lines.push(("agent.capped", detail.clone()));
        }
    }
    if !pause && jobs > cap && store::set_mark(conn, day, agent, Mark::OverCap, now).await? {
        lines.push(("agent.over_cap", detail));
    }

    for (action, details) in lines {
        record(conn, action, agent, details).await?;
    }
    Ok(())
}

/// A refusal at the cap when the cap was lowered below today's count: the counter never crossed
/// the cap in front of anyone, so mark it here (once) and say so, the line last.
async fn note_capped_if_new(
    conn: &mut PgConnection,
    agent: &str,
    day: NaiveDate,
    cap: i32,
    now: DateTime<Utc>,
) -> Result<(), AdmitError> {
    if store::set_mark(conn, day, agent, Mark::Capped, now).await? {
        let detail = json!({"cap": cap, "day": day_text(day)});
        store::raise_alert(conn, "agent_capped", agent, &detail, now).await?;
        record(conn, "agent.capped", agent, detail).await?;
    }
    Ok(())
}

async fn record(
    conn: &mut PgConnection,
    action: &'static str,
    agent: &str,
    details: Value,
) -> Result<(), ActivityError> {
    activity::record(
        conn,
        Entry {
            actor: Actor::system(),
            action,
            target: Target::new("agent", agent),
            details,
        },
    )
    .await
    .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ss_p6_rules::budgets::{MESSENGER, PUBLISHER, SCOUT};

    fn utc(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("test instant")
            .with_timezone(&Utc)
    }

    #[test]
    fn midnight_is_22_utc() {
        assert_eq!(
            next_midnight(utc("2026-12-09T10:00:00Z")),
            utc("2026-12-09T22:00:00Z")
        );
        // Exactly at midnight Johannesburg the new day has begun, so the next one is a day later.
        assert_eq!(
            next_midnight(utc("2026-12-09T22:00:00Z")),
            utc("2026-12-10T22:00:00Z")
        );
        assert_eq!(
            next_midnight(utc("2026-12-09T21:59:59Z")),
            utc("2026-12-09T22:00:00Z")
        );
    }

    #[test]
    fn seeded_rows_map_to_the_rules_crate_windows() {
        assert_eq!(
            window_of("weekdays", None, Some(360), Some(480)),
            Some(SCOUT)
        );
        assert_eq!(
            window_of("every_day", None, Some(480), Some(1080)),
            Some(MESSENGER)
        );
        assert_eq!(
            window_of("weekly", Some(0), Some(1080), None),
            Some(PUBLISHER)
        );
        assert_eq!(
            window_of("on_trigger", None, None, None),
            Some(Window::OnTrigger)
        );
        assert_eq!(window_of("weekdays", None, None, Some(480)), None);
        assert_eq!(window_of("nonsense", None, None, None), None);
    }

    #[test]
    fn next_open_finds_the_next_window_start() {
        // Saturday 12:00 SAST: the Scout opens again Monday 06:00 SAST = 04:00 UTC.
        assert_eq!(
            next_open(SCOUT, Some(360), utc("2026-12-12T10:00:00Z")),
            Some(utc("2026-12-14T04:00:00Z"))
        );
        // Monday 09:00 SAST (after the window): Tuesday 06:00.
        assert_eq!(
            next_open(SCOUT, Some(360), utc("2026-12-14T07:00:00Z")),
            Some(utc("2026-12-15T04:00:00Z"))
        );
        // Monday 05:00 SAST (before the window): the same morning.
        assert_eq!(
            next_open(SCOUT, Some(360), utc("2026-12-14T03:00:00Z")),
            Some(utc("2026-12-14T04:00:00Z"))
        );
        // The Publisher opens on Sundays at 18:00 SAST = 16:00 UTC.
        assert_eq!(
            next_open(PUBLISHER, Some(1080), utc("2026-12-09T10:00:00Z")),
            Some(utc("2026-12-13T16:00:00Z"))
        );
        // Nothing to wait for with no window or only a trigger.
        assert_eq!(
            next_open(Window::DayAndNight, None, utc("2026-12-09T10:00:00Z")),
            None
        );
        assert_eq!(
            next_open(Window::OnTrigger, None, utc("2026-12-09T10:00:00Z")),
            None
        );
    }
}
