use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use serde::Serialize;

use crate::BillingRules;

/// One billing cycle. Both ends are inclusive: it starts the day after a cycle
/// day and ends on the next one (26th to 25th with the standard rules).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Cycle {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

impl Cycle {
    /// Days in the cycle, both ends counted (28 to 31).
    pub fn days(&self) -> u32 {
        let n = (self.end - self.start).num_days() + 1;
        u32::try_from(n).unwrap_or(0)
    }
}

/// The cycle that contains `d`, or `None` when it falls outside chrono's
/// calendar range. The non-panicking form of [`cycle_containing`], for dates
/// that come from outside.
pub fn try_cycle_containing(rules: &BillingRules, d: NaiveDate) -> Option<Cycle> {
    let cycle_day = rules.cycle_day();
    let this_month = d.with_day(cycle_day)?;
    let end = if d.day() <= cycle_day {
        this_month
    } else {
        this_month.checked_add_months(Months::new(1))?
    };
    let start = end.checked_sub_months(Months::new(1))?.succ_opt()?;
    Some(Cycle { start, end })
}

/// The cycle that contains `d`. A date on the cycle day is the last day of its
/// cycle.
///
/// # Panics
/// Only at the very edge of chrono's calendar (year 262143 or -262143), where
/// the cycle cannot be built. No real date gets there. It panics rather than
/// return a made-up cycle, because Phase 4 loops on these functions and a fake
/// value would never advance. Untrusted dates (a request, a stored row) must go
/// through [`quote`](crate::quote), which returns `DateOutOfRange` instead.
pub fn cycle_containing(rules: &BillingRules, d: NaiveDate) -> Cycle {
    match try_cycle_containing(rules, d) {
        Some(cycle) => cycle,
        None => panic!("ss-billing: no billing cycle for {d}, it is at the edge of the calendar"),
    }
}

/// The first cycle day strictly after `after`: the date the next charge falls
/// on. Guarantee: `next_charge_on(x) > x`, always, so a loop that advances by
/// it always terminates.
///
/// # Panics
/// Only at the very edge of chrono's calendar, as for [`cycle_containing`].
/// Dates that come from outside (a request, a stored row) must go through
/// [`quote`](crate::quote), which returns `DateOutOfRange` instead of panicking.
pub fn next_charge_on(rules: &BillingRules, after: NaiveDate) -> NaiveDate {
    let next = after
        .succ_opt()
        .and_then(|day| try_cycle_containing(rules, day));
    match next {
        Some(cycle) => cycle.end,
        None => {
            panic!("ss-billing: no next charge after {after}, it is at the edge of the calendar")
        }
    }
}

/// Days left on `on`, counting `on` itself and the cycle day, capped at
/// `rules.month_days()`. On the 25th it is 1; on the 8th of December it is 18;
/// on 26 Dec the real 31 days are capped at 30.
///
/// # Panics
/// Only at the edge of chrono's calendar, as for [`cycle_containing`].
pub fn days_left(rules: &BillingRules, on: NaiveDate) -> u32 {
    match try_days_left(rules, on) {
        Some(days) => days,
        None => panic!("ss-billing: no billing cycle for {on}, it is at the edge of the calendar"),
    }
}

/// [`days_left`] without the panic: `None` when `on` is outside chrono's
/// calendar range. Result-returning callers use this form.
pub(crate) fn try_days_left(rules: &BillingRules, on: NaiveDate) -> Option<u32> {
    let cycle = try_cycle_containing(rules, on)?;
    let raw = u32::try_from((cycle.end - on).num_days() + 1).ok()?;
    Some(raw.min(rules.month_days()))
}

/// The business date (Africa/Johannesburg, UTC+2, no daylight saving) of an
/// instant. The only date helper; the clock itself belongs to ClockPort.
pub fn johannesburg_date(at: DateTime<Utc>) -> NaiveDate {
    at.with_timezone(&chrono_tz::Africa::Johannesburg)
        .date_naive()
}
