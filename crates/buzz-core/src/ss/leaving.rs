//! Cancel and hand-over rules. Pure: no clock reads, no database. Callers pass dates.
//!
//! Cycle math lives in `ss-billing` (ruling R41). The one place it leaks in here is
//! [`cancel_effective_on`], which takes the cycle day as the brief fixes it; callers that already
//! hold the next cycle date from `ss-billing` should prefer that date.

use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::Africa::Johannesburg;

/// One of the three things that hand a bought website over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandoverStep {
    /// The website address now belongs to the client.
    AddressMoved,
    /// The website itself is moved.
    SiteMoved,
    /// Files and logins were sent.
    FilesSent,
}

/// The last day of the given month.
fn last_day_of_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(ny, nm, 1)
        .and_then(|first| first.pred_opt())
        .map_or(28, |last| last.day())
}

/// The day of `year`-`month` a cycle day falls on (a month too short for it uses its last day).
fn cycle_date(year: i32, month: u32, cycle_day: u32) -> Option<NaiveDate> {
    let day = cycle_day.clamp(1, 31).min(last_day_of_month(year, month));
    NaiveDate::from_ymd_opt(year, month, day)
}

/// The date a cancel takes effect: the next cycle day on or after `requested_on`, so the client
/// keeps what they paid for. `cycle_day` is the day of the month (clamped to 1 to 31; a month
/// without that day uses its last day). A request on the cycle day itself ends that day.
pub fn cancel_effective_on(requested_on: NaiveDate, cycle_day: u32) -> NaiveDate {
    let (year, month) = (requested_on.year(), requested_on.month());
    if let Some(this_month) = cycle_date(year, month, cycle_day) {
        if this_month >= requested_on {
            return this_month;
        }
    }
    let (ny, nm) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    cycle_date(ny, nm, cycle_day).unwrap_or(requested_on)
}

/// The moment the website comes down: 00:00 Johannesburg on the day after `effective_on`
/// (the effective day is the client's last day). Johannesburg has no daylight saving, so that is
/// 22:00 UTC on `effective_on`.
pub fn takedown_at(effective_on: NaiveDate) -> DateTime<Utc> {
    let next_day = effective_on
        .checked_add_days(Days::new(1))
        .unwrap_or(effective_on);
    let midnight = next_day.and_time(NaiveTime::MIN);
    Johannesburg
        .from_local_datetime(&midnight)
        .earliest()
        .map_or_else(|| midnight.and_utc(), |t| t.with_timezone(&Utc))
}

/// The date the address move is due: `working_days` working days after `paid_on`, skipping
/// Saturdays and Sundays. Public holidays are not modelled, so a holiday counts as a working day.
/// With 0 working days the due date is `paid_on` itself.
pub fn address_due_by(paid_on: NaiveDate, working_days: u32) -> NaiveDate {
    let mut date = paid_on;
    let mut left = working_days;
    while left > 0 {
        let Some(next) = date.checked_add_days(Days::new(1)) else {
            break;
        };
        date = next;
        if !matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
            left -= 1;
        }
    }
    date
}

/// Whether all three hand-over steps are done, in any order; a repeated step adds nothing.
pub fn handover_done(steps: &[HandoverStep]) -> bool {
    [
        HandoverStep::AddressMoved,
        HandoverStep::SiteMoved,
        HandoverStep::FilesSent,
    ]
    .iter()
    .all(|needed| steps.contains(needed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Datelike, TimeZone, Weekday};

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn cancel_ends_at_the_end_of_the_cycle() {
        assert_eq!(cancel_effective_on(d(2026, 12, 8), 25), d(2026, 12, 25));
        assert_eq!(
            takedown_at(d(2026, 12, 25)),
            Utc.with_ymd_and_hms(2026, 12, 25, 22, 0, 0).unwrap()
        );
    }

    #[test]
    fn cancel_day_boundaries() {
        // Day before, on and after the cycle day.
        assert_eq!(cancel_effective_on(d(2026, 12, 24), 25), d(2026, 12, 25));
        assert_eq!(cancel_effective_on(d(2026, 12, 25), 25), d(2026, 12, 25));
        assert_eq!(cancel_effective_on(d(2026, 12, 26), 25), d(2027, 1, 25));
        // First of the month, and across a year end.
        assert_eq!(cancel_effective_on(d(2026, 12, 1), 25), d(2026, 12, 25));
        assert_eq!(cancel_effective_on(d(2026, 12, 31), 25), d(2027, 1, 25));
    }

    #[test]
    fn cancel_with_a_cycle_day_the_month_lacks_lands_on_its_last_day() {
        assert_eq!(cancel_effective_on(d(2027, 2, 1), 31), d(2027, 2, 28));
        assert_eq!(cancel_effective_on(d(2028, 2, 1), 30), d(2028, 2, 29));
        assert_eq!(cancel_effective_on(d(2027, 1, 31), 31), d(2027, 1, 31));
        assert_eq!(cancel_effective_on(d(2027, 2, 1), 29), d(2027, 2, 28));
        // Past the short month's last day, the next month's own day is used.
        assert_eq!(cancel_effective_on(d(2027, 3, 1), 31), d(2027, 3, 31));
    }

    #[test]
    fn cancel_with_a_cycle_day_outside_1_to_31_is_clamped_not_a_panic() {
        assert_eq!(cancel_effective_on(d(2026, 12, 8), 0), d(2027, 1, 1));
        assert_eq!(cancel_effective_on(d(2026, 12, 8), 99), d(2026, 12, 31));
    }

    #[test]
    fn takedown_is_midnight_johannesburg_after_the_last_day() {
        // 26 Dec 00:00 in Johannesburg (UTC+2, no daylight saving) is 25 Dec 22:00 UTC.
        // Day before, on and after.
        assert_eq!(
            takedown_at(d(2026, 12, 24)),
            Utc.with_ymd_and_hms(2026, 12, 24, 22, 0, 0).unwrap()
        );
        assert_eq!(
            takedown_at(d(2026, 12, 26)),
            Utc.with_ymd_and_hms(2026, 12, 26, 22, 0, 0).unwrap()
        );
        // Month, year and leap-day ends.
        assert_eq!(
            takedown_at(d(2026, 12, 31)),
            Utc.with_ymd_and_hms(2026, 12, 31, 22, 0, 0).unwrap()
        );
        assert_eq!(
            takedown_at(d(2028, 2, 29)),
            Utc.with_ymd_and_hms(2028, 2, 29, 22, 0, 0).unwrap()
        );
    }

    #[test]
    fn address_move_is_due_in_3_working_days() {
        assert_eq!(d(2026, 12, 8).weekday(), Weekday::Tue);
        assert_eq!(address_due_by(d(2026, 12, 8), 3), d(2026, 12, 11));
        assert_eq!(d(2026, 12, 11).weekday(), Weekday::Fri);
        assert_eq!(address_due_by(d(2026, 12, 11), 3), d(2026, 12, 16));
    }

    #[test]
    fn address_due_date_skips_weekends_for_every_weekday() {
        // Mon 7 Dec to Sun 13 Dec, 3 working days each.
        let table = [
            (d(2026, 12, 7), d(2026, 12, 10)),  // Mon -> Thu
            (d(2026, 12, 8), d(2026, 12, 11)),  // Tue -> Fri
            (d(2026, 12, 9), d(2026, 12, 14)),  // Wed -> Mon
            (d(2026, 12, 10), d(2026, 12, 15)), // Thu -> Tue
            (d(2026, 12, 11), d(2026, 12, 16)), // Fri -> Wed
            (d(2026, 12, 12), d(2026, 12, 16)), // Sat -> Wed
            (d(2026, 12, 13), d(2026, 12, 16)), // Sun -> Wed
        ];
        for (paid, due) in table {
            assert_eq!(address_due_by(paid, 3), due, "paid {paid}");
            assert!(!matches!(due.weekday(), Weekday::Sat | Weekday::Sun));
        }
    }

    #[test]
    fn address_due_date_other_counts() {
        assert_eq!(address_due_by(d(2026, 12, 8), 0), d(2026, 12, 8));
        assert_eq!(address_due_by(d(2026, 12, 8), 1), d(2026, 12, 9));
        assert_eq!(address_due_by(d(2026, 12, 11), 1), d(2026, 12, 14));
        assert_eq!(address_due_by(d(2026, 12, 8), 5), d(2026, 12, 15));
        assert_eq!(address_due_by(d(2026, 12, 30), 3), d(2027, 1, 4));
    }

    #[test]
    fn bought_website_is_handed_over_only_when_all_three_are_done() {
        use HandoverStep::*;
        assert!(!handover_done(&[]));
        assert!(!handover_done(&[AddressMoved]));
        assert!(!handover_done(&[AddressMoved, SiteMoved]));
        assert!(handover_done(&[AddressMoved, SiteMoved, FilesSent]));
    }

    #[test]
    fn hand_over_steps_count_in_any_order_and_repeats_add_nothing() {
        use HandoverStep::*;
        assert!(handover_done(&[FilesSent, AddressMoved, SiteMoved]));
        assert!(handover_done(&[
            SiteMoved,
            FilesSent,
            AddressMoved,
            SiteMoved
        ]));
        assert!(!handover_done(&[FilesSent, FilesSent, FilesSent]));
        assert!(!handover_done(&[
            AddressMoved,
            AddressMoved,
            SiteMoved,
            SiteMoved
        ]));
        assert!(!handover_done(&[SiteMoved, FilesSent]));
        assert!(!handover_done(&[AddressMoved, FilesSent]));
    }
}
