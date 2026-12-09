//! Budgets and schedules: what an agent may spend and when it may run (P6-T15).
//!
//! Everything here is a pure function over plain values, and everything fails closed: over a cap or
//! outside its window a job never runs. Board: `ui-refs/html/admin/AgentsControl.html` ("How much they
//! ask", the "Works" column, "At a cap", "Warn me at", "When an agent fails").
//!
//! Times are Africa/Johannesburg, which is UTC+2 all year (South Africa has no daylight saving), so one
//! fixed two-hour offset is exact and no time zone database is needed. A window starts inclusive and ends
//! exclusive: 06:00:00 is in, 08:00:00 is out.

use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, Timelike, Utc, Weekday};

/// Hours Johannesburg is ahead of UTC.
const JOHANNESBURG_OFFSET_HOURS: i64 = 2;
const MINUTES_PER_DAY: u16 = 24 * 60;

/// A time of day in Johannesburg, to the minute.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hm(u16);

impl Hm {
    /// `hour` and `minute` as drawn on the board. Anything past 24:00 is clamped to 24:00 (end of day).
    pub const fn new(hour: u8, minute: u8) -> Self {
        let total = hour as u16 * 60 + minute as u16;
        if total > MINUTES_PER_DAY {
            Hm(MINUTES_PER_DAY)
        } else {
            Hm(total)
        }
    }
}

/// When an agent may work. Each variant is one wording of the board's "Works" column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// Monday to Friday, `from` inclusive to `to` exclusive ("Weekdays, 06:00 to 08:00").
    Weekdays { from: Hm, to: Hm },
    /// Every day, `from` inclusive to `to` exclusive ("Every day, 08:00 to 18:00").
    EveryDay { from: Hm, to: Hm },
    /// Always ("Day and night").
    DayAndNight,
    /// Only when something triggers it ("When an owner says Build it").
    OnTrigger,
    /// One day a week from `from`, until `to` or, when `to` is `None`, the end of that day
    /// ("Sundays, 18:00").
    Weekly {
        day: Weekday,
        from: Hm,
        to: Option<Hm>,
    },
}

/// Scout: weekdays 06:00 to 08:00.
pub const SCOUT: Window = Window::Weekdays {
    from: Hm::new(6, 0),
    to: Hm::new(8, 0),
};
/// Messenger: every day 08:00 to 18:00.
pub const MESSENGER: Window = Window::EveryDay {
    from: Hm::new(8, 0),
    to: Hm::new(18, 0),
};
/// Designer: on trigger.
pub const DESIGNER: Window = Window::OnTrigger;
/// Support: day and night.
pub const SUPPORT: Window = Window::DayAndNight;
/// Success: day and night.
pub const SUCCESS: Window = Window::DayAndNight;
/// Bookkeeper: day and night.
pub const BOOKKEEPER: Window = Window::DayAndNight;
/// Publisher: Sundays from 18:00 (to the end of Sunday).
pub const PUBLISHER: Window = Window::Weekly {
    day: Weekday::Sun,
    from: Hm::new(18, 0),
    to: None,
};

/// Johannesburg wall clock for a UTC instant.
fn local(now_utc: DateTime<Utc>) -> NaiveDateTime {
    let utc = now_utc.naive_utc();
    utc.checked_add_signed(Duration::hours(JOHANNESBURG_OFFSET_HOURS))
        .unwrap_or(utc)
}

/// Minutes since local midnight, whole minutes (seconds are dropped, so 07:59:59 is minute 479).
fn minute_of_day(t: NaiveDateTime) -> u16 {
    // 0..=1439, so the cast cannot truncate.
    (t.time().num_seconds_from_midnight() / 60) as u16
}

/// A timed window on the days `day_ok` allows. When `to` is before `from` the window crosses midnight and
/// belongs to the day it starts on. `from == to` is an empty window: it never runs.
fn in_timed(
    day_ok: impl Fn(Weekday) -> bool,
    from: u16,
    to: u16,
    wd: Weekday,
    minute: u16,
) -> bool {
    if from == to {
        false
    } else if from < to {
        day_ok(wd) && minute >= from && minute < to
    } else {
        (day_ok(wd) && minute >= from) || (day_ok(wd.pred()) && minute < to)
    }
}

fn is_weekday(d: Weekday) -> bool {
    !matches!(d, Weekday::Sat | Weekday::Sun)
}

/// May this agent work at `now_utc`? `triggered` is true when something asked for it (only
/// [`Window::OnTrigger`] reads it; a timed window never opens just because it was triggered).
pub fn in_window(window: Window, now_utc: DateTime<Utc>, triggered: bool) -> bool {
    let t = local(now_utc);
    let wd = t.weekday();
    let minute = minute_of_day(t);
    match window {
        Window::DayAndNight => true,
        Window::OnTrigger => triggered,
        Window::Weekdays { from, to } => in_timed(is_weekday, from.0, to.0, wd, minute),
        Window::EveryDay { from, to } => in_timed(|_| true, from.0, to.0, wd, minute),
        Window::Weekly { day, from, to } => in_timed(
            |d| d == day,
            from.0,
            to.map_or(MINUTES_PER_DAY, |h| h.0),
            wd,
            minute,
        ),
    }
}

/// The budget day this instant counts toward. The day rolls over at Johannesburg midnight, 22:00 UTC.
pub fn day_key(now_utc: DateTime<Utc>) -> NaiveDate {
    local(now_utc).date()
}

/// Why a job was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DenyReason {
    /// The agent's daily cap is used up and it is set to pause.
    AtCap,
    /// This client already has its per-client jobs for the day.
    ClientCap,
}

/// Decision for one more job.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admit {
    Yes,
    Deny(DenyReason),
}

/// May one more job run? `usage` and `cap` are today's jobs for the agent; `client_usage` and `per_client`
/// are today's jobs for this client ("6 a day").
///
/// The per-client cap always holds, whatever "At a cap" says; "Keeps going" lifts only the agent cap. A
/// zero cap is a full stop, so a mistyped 0 never opens the gate. When both caps are hit the agent cap is
/// reported.
pub fn admit(
    usage: u64,
    cap: u64,
    client_usage: u64,
    per_client: u64,
    pause_at_cap: bool,
) -> Admit {
    if pause_at_cap && usage >= cap {
        Admit::Deny(DenyReason::AtCap)
    } else if client_usage >= per_client {
        Admit::Deny(DenyReason::ClientCap)
    } else {
        Admit::Yes
    }
}

/// Did usage just cross the "Warn me at" line? True for exactly the one step that moves from below the line
/// to on or above it. The line is `percent` of `cap`, rounded up (cap 10 at 80% warns at 8; cap 7 warns at
/// 6). A zero cap or a zero percent never warns.
pub fn warn_crossed(before: u64, after: u64, cap: u64, percent: u64) -> bool {
    if cap == 0 || percent == 0 {
        return false;
    }
    // u128 so cap * percent cannot overflow.
    let line = (u128::from(cap) * u128::from(percent)).div_ceil(100);
    u128::from(before) < line && u128::from(after) >= line
}

/// What to do after a job failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// Try again after this many seconds.
    Retry { after_secs: u64 },
    /// No more tries: put it in Needs a person, skip it or tell the admin, per the "Then" setting.
    Final,
}

/// Wait before the retry that follows failed try number `attempt` (1 = the first try).
fn retry_delay_secs(attempt: u32) -> u64 {
    match attempt {
        0 | 1 => 60,
        2 => 300,
        _ => 900,
    }
}

/// `attempt` is the try that just failed (1 = the first try); `retries` is the "Try again N times" setting.
/// The first try plus `retries` more are allowed, so `retries` of 2 gives retries after failures 1 and 2 and
/// a final failure at 3. The waits are 60 s, then 300 s, then 900 s for any later retry.
pub fn after_failure(attempt: u32, retries: u32) -> Failure {
    // Try 0 does not exist; read it as the first try so "Try again 0 times" is final.
    let attempt = attempt.max(1);
    if attempt <= retries {
        Failure::Retry {
            after_secs: retry_delay_secs(attempt),
        }
    } else {
        Failure::Final
    }
}
