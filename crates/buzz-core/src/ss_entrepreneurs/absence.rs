//! Absence days and absence-adjusted streams.
//!
//! An absence is a run of whole Johannesburg calendar days on which an entrepreneur does not
//! work: a break (from its first day to the day before `until`), a pause (until the day of the
//! resume), or after they leave (from the day they left, when the leave rule is `stops`).
//! The append-only events are the only input; days are counted from them, never stored.
//!
//! Every window is half open: it holds `start` and every day before `end`. The day a person
//! resumes, or the `until` day of a break, is a working day. Time of day never matters, only
//! the Johannesburg calendar day of the event.
//!
//! Pure: no clock, no database, no floating point.

use std::cmp::{max, min};

use chrono::{DateTime, Datelike, Months, NaiveDate, Utc};
use chrono_tz::Africa::Johannesburg;

use super::cents::{div_half_up, div_half_up_wide};

/// Setting `entrepreneurs.leave_commission`: what happens to the commission after someone leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeaveRule {
    /// Their commission stops: every day from the day they left is an absent day (`stops`).
    Stops,
    /// Their commission carries on: leaving adds no absent days (`carries_on`).
    CarriesOn,
}

/// What happened. Variants are in tie-break order: when two events share the same instant they
/// are applied in this order, so the same events always give the same days.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// Back from a break or a pause: that day is a working day.
    Resume,
    /// A break from this day, back on `until` (a Johannesburg date, a working day). A break
    /// with no return date yet ("until I say") uses `until = NaiveDate::MAX`, not a pause.
    BreakStart {
        /// The first day back at work.
        until: NaiveDate,
    },
    /// Paused from this day, until a [`Kind::Resume`].
    PauseStart,
    /// Left for good, from this day. Later events are ignored.
    Left,
}

/// One append-only absence event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Event {
    /// When it was recorded. Its Johannesburg calendar day is the day it counts from.
    pub at: DateTime<Utc>,
    /// What happened.
    pub kind: Kind,
}

/// A run of absent days: `start` and every day before `end` (`end` is the first day back).
/// An absence with no end yet uses [`NaiveDate::MAX`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Window {
    /// First absent day.
    pub start: NaiveDate,
    /// First day that is not absent.
    pub end: NaiveDate,
}

impl Window {
    /// Is this day inside the window?
    pub fn contains(&self, day: NaiveDate) -> bool {
        self.start <= day && day < self.end
    }
}

fn johannesburg_day(at: DateTime<Utc>) -> NaiveDate {
    at.with_timezone(&Johannesburg).date_naive()
}

/// The absent windows the events describe, in date order, never overlapping or touching.
///
/// A break ends at its `until` day or at the first resume or leave, whichever comes first. A
/// pause ends at the first resume or leave after it, and has no end until then. A resume closes
/// everything open. Leaving closes everything open and, under [`LeaveRule::Stops`], starts an
/// absence with no end; under [`LeaveRule::CarriesOn`] it adds nothing (a break or pause that
/// was open still counts up to the day they left, like absence anywhere else). Events after
/// leaving are ignored. Input order does not matter.
pub fn windows(events: &[Event], leave_rule: LeaveRule) -> Vec<Window> {
    let mut sorted: Vec<Event> = events.to_vec();
    sorted.sort_unstable();

    let mut found: Vec<Window> = Vec::new();
    // Open absences: (first day, last day it can reach). A pause reaches NaiveDate::MAX.
    let mut open: Vec<(NaiveDate, NaiveDate)> = Vec::new();

    for event in &sorted {
        let day = johannesburg_day(event.at);
        match event.kind {
            Kind::Resume => close_all(&mut open, &mut found, day),
            Kind::BreakStart { until } => open.push((day, until)),
            Kind::PauseStart => open.push((day, NaiveDate::MAX)),
            Kind::Left => {
                close_all(&mut open, &mut found, day);
                if leave_rule == LeaveRule::Stops {
                    open.push((day, NaiveDate::MAX));
                }
                break;
            }
        }
    }
    for (start, reach) in open {
        found.push(Window { start, end: reach });
    }

    found.retain(|window| window.start < window.end);
    found.sort_unstable();
    let mut merged: Vec<Window> = Vec::with_capacity(found.len());
    for window in found {
        match merged.last_mut() {
            Some(last) if window.start <= last.end => last.end = max(last.end, window.end),
            _ => merged.push(window),
        }
    }
    merged
}

fn close_all(open: &mut Vec<(NaiveDate, NaiveDate)>, found: &mut Vec<Window>, day: NaiveDate) {
    for (start, reach) in open.drain(..) {
        found.push(Window {
            start,
            end: min(reach, day),
        });
    }
}

/// The Johannesburg calendar month holding `day`: its first day and the first day of the next
/// month (half open, like [`Window`]).
pub fn month_range(day: NaiveDate) -> (NaiveDate, NaiveDate) {
    let first = day.with_day(1).unwrap_or(day);
    let next = first
        .checked_add_months(Months::new(1))
        .unwrap_or(NaiveDate::MAX);
    (first, next)
}

/// How many days of the calendar month holding `month_start` (normally its first day, a
/// Johannesburg date) fall inside the windows. Never more than the days of the month itself.
/// This is the real calendar count, not capped at the divisor: see [`absent_days`].
pub fn absent_days_in_month(windows: &[Window], month_start: NaiveDate) -> u32 {
    let (from, to) = month_range(month_start);
    let total: i64 = windows
        .iter()
        .map(|window| {
            let start = max(window.start, from);
            let end = min(window.end, to);
            (end - start).num_days().max(0)
        })
        .sum();
    u32::try_from(total).unwrap_or(u32::MAX)
}

/// Absent days in the month, from the events, capped at `month_days`.
///
/// `month_days` is the fixed divisor setting `billing.month_days` (30), never the calendar
/// length of the month: a 31-day month with every day absent is still 30. The caller (Task 35)
/// passes the setting.
pub fn absent_days(
    events: &[Event],
    month_start: NaiveDate,
    month_days: u32,
    leave_rule: LeaveRule,
) -> u32 {
    min(
        absent_days_in_month(&windows(events, leave_rule), month_start),
        month_days,
    )
}

/// A stream after absence: `stream * (month_days - min(absent, month_days)) / month_days`,
/// rounded half up once. `stream` is never negative: a reversal negates the stored cents, it
/// never calls this (see `div_half_up`). `absent == 0` returns the stream unchanged and `absent >= month_days`
/// returns 0. A zero `month_days` returns 0. `month_days` is the `billing.month_days` setting
/// (30), not the calendar length of the month.
pub fn reduce(stream: i64, absent: u32, month_days: u32) -> i64 {
    let worked = i128::from(month_days) - i128::from(min(absent, month_days));
    let wide = div_half_up_wide(i128::from(stream) * worked, i128::from(month_days));
    i64::try_from(wide).unwrap_or(if wide < 0 { i64::MIN } else { i64::MAX })
}

/// What a break of some days costs, for the Break screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreakPreview {
    /// The exact cents lost: the monthly amount minus what [`reduce`] leaves, so for one stream
    /// it adds up with the real payout. Over several streams each rounds on its own, so a sum
    /// of previews can differ from the preview of the sum by a few cents.
    pub less_cents: i64,
    /// `less_cents` rounded to the nearest R10 (half up), in cents.
    pub label_cents: i64,
    /// The words shown: "About R470", with a comma between thousands ("About R1,000",
    /// "About R12,500"). English only: a screen that needs French builds its own text from
    /// `label_cents`.
    pub label: String,
}

/// Preview a break of `days` days against a `monthly` amount (the person's whole monthly pay on
/// one or all clients). `days` is capped at `month_days`.
pub fn break_preview(monthly: i64, days: u32, month_days: u32) -> BreakPreview {
    let less_cents = monthly.saturating_sub(reduce(monthly, days, month_days));
    let label_cents = div_half_up(less_cents, 1_000).saturating_mul(1_000);
    BreakPreview {
        less_cents,
        label_cents,
        label: format!("About R{}", group_thousands(label_cents / 100)),
    }
}

/// Whole rand with a comma between thousands: 12500 becomes "12,500".
fn group_thousands(rand: i64) -> String {
    // Groups of three digits from the right, joined with commas. No `%` and no
    // `is_multiple_of`, so it builds on the declared rust-version (1.88) and passes clippy.
    let digits = rand.unsigned_abs().to_string().into_bytes();
    let mut groups: Vec<&str> = digits
        .rchunks(3)
        .map(|chunk| std::str::from_utf8(chunk).unwrap_or_default())
        .collect();
    groups.reverse();
    let grouped = groups.join(",");
    if rand < 0 {
        format!("-{grouped}")
    } else {
        grouped
    }
}

#[cfg(test)]
#[path = "absence_tests.rs"]
mod tests;
