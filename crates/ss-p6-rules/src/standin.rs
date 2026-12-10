//! Stand-in: who acts for the owner, and what is held for the owner (P6-T16).
//!
//! Board: admin/SettingsPeople, "When nobody approves in time". A named stand-in gets approvals the owner has
//! not touched for a while, the daily list goes at 08:00 if nothing changed ("Send it if nothing changed" or
//! "Hold it"), posts are scheduled on Sunday at 20:00 ("Schedule them" or "Hold them"), and "Money always waits
//! for You".
//!
//! Every function here is pure and fails closed: when the inputs do not clearly say a rule may act, the answer
//! is a hold or a wait, so a person decides. Nothing is approved when no stand-in is named. All day boundaries
//! are Africa/Johannesburg (UTC+2, no daylight saving). Time comes in as UTC seconds since the Unix epoch.

/// Africa/Johannesburg is a fixed UTC+2.
const JOHANNESBURG_OFFSET_SECS: i64 = 2 * 3_600;
const SECS_PER_DAY: i64 = 86_400;
const MINUTES_PER_DAY: i64 = 1_440;

/// Weekday number for Sunday (0 = Sunday, 1 = Monday, ... 6 = Saturday), the weekly posts deadline day.
pub const SUNDAY: u8 = 0;

/// What an admin can do. Mirrors the three roles on the People board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// "Everything".
    Everything,
    /// "Run the day, not money".
    RunTheDay,
    /// "See money only".
    SeeMoney,
}

/// Whether an admin with this role may be named as the stand-in. A stand-in must be able to approve, and a
/// "See money only" person cannot.
pub fn can_stand_in(role: Role) -> bool {
    match role {
        Role::Everything | Role::RunTheDay => true,
        Role::SeeMoney => false,
    }
}

/// The kind of thing waiting for approval. Money never leaves the owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    /// Anything that moves or commits money. Always waits for the owner.
    Money,
    /// Everything else.
    General,
}

/// Answer of [`handoff`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handoff {
    /// Hand the approval to the named stand-in.
    To,
    /// Keep it with the owner.
    Wait,
}

/// Whether an open approval is handed to the stand-in.
///
/// Hands off only when the approval is not money, a stand-in is named, `after_min` is a positive setting, and
/// the approval has waited strictly longer than `after_min` minutes. Exactly `after_min` still waits. A
/// negative age (a clock that ran backwards) and a setting of zero or less also wait.
pub fn handoff(
    approval_age_min: i64,
    after_min: i64,
    category: Category,
    stand_in_named: bool,
) -> Handoff {
    if category == Category::Money || !stand_in_named || after_min <= 0 {
        return Handoff::Wait;
    }
    if approval_age_min > after_min {
        Handoff::To
    } else {
        Handoff::Wait
    }
}

/// A calendar day in Johannesburg, as days since 1970-01-01.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day(pub i64);

impl Day {
    /// The Johannesburg day that contains this UTC instant.
    pub fn of(now_utc_secs: i64) -> Day {
        Day((now_utc_secs + JOHANNESBURG_OFFSET_SECS).div_euclid(SECS_PER_DAY))
    }

    /// A day from a calendar date, or `None` when the date does not exist.
    pub fn from_ymd(year: i64, month: u32, day: u32) -> Option<Day> {
        if !(1..=12).contains(&month) || day == 0 || i64::from(day) > days_in_month(year, month) {
            return None;
        }
        // Days from civil (proleptic Gregorian), after Howard Hinnant.
        let y = if month <= 2 { year - 1 } else { year };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(month);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        Some(Day(era * 146_097 + doe - 719_468))
    }

    /// 0 = Sunday ... 6 = Saturday. 1970-01-01 was a Thursday.
    pub fn weekday(self) -> u8 {
        // rem_euclid(7) is always 0..=6, so the cast cannot lose anything.
        (self.0 + 4).rem_euclid(7) as u8
    }
}

fn days_in_month(year: i64, month: u32) -> i64 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    }
}

/// Minute of the Johannesburg day, 0..=1439.
fn minute_of_day(now_utc_secs: i64) -> i64 {
    (now_utc_secs + JOHANNESBURG_OFFSET_SECS).rem_euclid(SECS_PER_DAY) / 60
}

/// Whether the deadline minute has been reached on the current Johannesburg day. A deadline outside 0..=1439
/// is never due.
fn minute_reached(now_utc_secs: i64, deadline_minute: i64) -> bool {
    (0..MINUTES_PER_DAY).contains(&deadline_minute)
        && minute_of_day(now_utc_secs) >= deadline_minute
}

/// Answer of [`daily_list_due`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    /// The deadline minute has been reached today (Johannesburg).
    Due,
    /// Not yet.
    NotDue,
}

/// Whether today's deadline minute (for example 480 for 08:00) has been reached in Johannesburg. This is the
/// clock only; whether a list exists for today is [`daily_list_decision`]'s job.
pub fn daily_list_due(now_utc_secs: i64, deadline_minute: i64) -> Due {
    if minute_reached(now_utc_secs, deadline_minute) {
        Due::Due
    } else {
        Due::NotDue
    }
}

/// Why a rule held instead of acting. The reason is recorded so the owner can see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldReason {
    /// The agent's list or posts were touched after they were written.
    Changed,
    /// The owner chose "Hold it" or "Hold them".
    Setting,
    /// Nobody is named as the stand-in, so nothing is approved on its own.
    NoStandIn,
}

/// What the rule decides for the daily list or the weekly posts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Approve and send the daily list.
    Send,
    /// Approve and schedule the posts.
    Schedule,
    /// Leave it for a person, for this reason.
    Hold(HoldReason),
    /// Already approved by a person: nothing to do.
    NothingWaiting,
    /// Not the time (or not the day) for a rule to act.
    NotDue,
}

/// The daily list as the rule sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListState {
    /// A person already approved it.
    pub approved: bool,
    /// An admin edit, a stop-list change or a client change touched it after the agent wrote it. See
    /// [`changed_since_written`].
    pub changed_since_written: bool,
    /// The Johannesburg day the list is for.
    pub written_for: Day,
}

/// The weekly posts as the rule sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostsState {
    /// A person already approved them.
    pub approved: bool,
    /// Touched after the agent wrote them. See [`changed_since_written`].
    pub changed_since_written: bool,
    /// The Johannesburg day the posts are due, the deadline weekday of that week (Sunday).
    pub due_on: Day,
}

/// "Nothing changed" means no admin edit, no stop-list change and no client change touched the list or posts
/// at or after the moment the agent wrote them. All times are UTC seconds. A touch in the very same second
/// counts as a change (fail closed).
pub fn changed_since_written(
    written_at: i64,
    admin_edit_at: Option<i64>,
    stop_list_change_at: Option<i64>,
    client_change_at: Option<i64>,
) -> bool {
    [admin_edit_at, stop_list_change_at, client_change_at]
        .into_iter()
        .flatten()
        .any(|touched| touched >= written_at)
}

/// The shared tail of both rules, once the clock says it is the day and the minute.
fn act_or_hold(changed: bool, setting_on: bool, stand_in_named: bool, act: Decision) -> Decision {
    if !setting_on {
        Decision::Hold(HoldReason::Setting)
    } else if !stand_in_named {
        Decision::Hold(HoldReason::NoStandIn)
    } else if changed {
        Decision::Hold(HoldReason::Changed)
    } else {
        act
    }
}

/// Whether the daily list goes on its own at the deadline minute (480 is 08:00).
///
/// A list already approved is `NothingWaiting`. Otherwise it is only ever acted on during its own Johannesburg
/// day, from the deadline minute on: before that, and on any other day (an older or a future list), the answer
/// is `NotDue`, so a stale list is never sent by a rule. When due, the holds are checked in a fixed order:
/// the owner's setting, then nobody named, then changed. Only then is the answer `Send`.
pub fn daily_list_decision(
    state: &ListState,
    now_utc_secs: i64,
    deadline_minute: i64,
    setting_send: bool,
    stand_in_named: bool,
) -> Decision {
    if state.approved {
        return Decision::NothingWaiting;
    }
    if Day::of(now_utc_secs) != state.written_for
        || daily_list_due(now_utc_secs, deadline_minute) == Due::NotDue
    {
        return Decision::NotDue;
    }
    act_or_hold(
        state.changed_since_written,
        setting_send,
        stand_in_named,
        Decision::Send,
    )
}

/// Whether the weekly posts are scheduled on their own at the weekly deadline (Sunday, minute 1200 is 20:00).
///
/// `deadline_weekday` is 0 for Sunday (see [`SUNDAY`]). Posts are only acted on on their own due day, and only
/// when that day really is the deadline weekday, from the deadline minute on. Any other day, a weekday outside
/// 0..=6 or an earlier minute is `NotDue`. Holds follow the same order as the daily list; the last step is
/// `Schedule`.
pub fn posts_decision(
    state: &PostsState,
    now_utc_secs: i64,
    deadline_weekday: u8,
    deadline_minute: i64,
    setting_schedule: bool,
    stand_in_named: bool,
) -> Decision {
    if state.approved {
        return Decision::NothingWaiting;
    }
    let today = Day::of(now_utc_secs);
    if deadline_weekday > 6
        || today != state.due_on
        || today.weekday() != deadline_weekday
        || !minute_reached(now_utc_secs, deadline_minute)
    {
        return Decision::NotDue;
    }
    act_or_hold(
        state.changed_since_written,
        setting_schedule,
        stand_in_named,
        Decision::Schedule,
    )
}
