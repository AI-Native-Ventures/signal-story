//! Cancel and hand-over rules. Pure: no clock reads, no database. Callers pass dates.
//!
//! The billing crate (ss-billing) owns the cycle dates (when a client is charged). The one place
//! a cycle date shows up here is [`cancel_effective_on`], which takes it from ss-billing; a
//! caller that already holds the next uncharged cycle date should pass that date.

use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::Africa::Johannesburg;
use ss_billing::{try_cycle_containing, BillingRules};

/// Why a cancel date could not be worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelError {
    /// The date is at the end of the calendar.
    DateOutOfRange,
}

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

/// The date a cancel takes effect: the next cycle day on or after `requested_on`, so the client
/// keeps what they paid for. The cycle day comes from `rules` (the caller's billing settings,
/// which only allow days 1 to 28, so every month has that day).
///
/// The caller decides what `requested_on` means. A request made before the cycle's charge has
/// run is passed as the day it was made (on the cycle day itself it ends that day, and that
/// cycle is not charged). A request made after the run already charged the client must be passed
/// as the date of the next cycle it has NOT charged yet (for example 25 Jan after the 25 Dec run
/// charged), so the cancel takes effect at the end of the following cycle. This function is pure
/// and cannot know whether today's run has charged.
pub fn cancel_effective_on(
    requested_on: NaiveDate,
    rules: &BillingRules,
) -> Result<NaiveDate, CancelError> {
    // The cycle definition lives in ss-billing: the cycle that contains the date ends on the
    // next cycle day on or after it.
    try_cycle_containing(rules, requested_on)
        .map(|cycle| cycle.end)
        .ok_or(CancelError::DateOutOfRange)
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

    fn rules_for(cycle_day: u32) -> BillingRules {
        BillingRules::new(cycle_day, 30, 100, 1).unwrap()
    }

    fn cancel(requested_on: NaiveDate, cycle_day: u32) -> NaiveDate {
        cancel_effective_on(requested_on, &rules_for(cycle_day)).unwrap()
    }

    #[test]
    fn cancel_ends_at_the_end_of_the_cycle() {
        assert_eq!(cancel(d(2026, 12, 8), 25), d(2026, 12, 25));
        assert_eq!(
            takedown_at(d(2026, 12, 25)),
            Utc.with_ymd_and_hms(2026, 12, 25, 22, 0, 0).unwrap()
        );
    }

    #[test]
    fn cancel_day_boundaries() {
        // Day before, on and after the cycle day.
        assert_eq!(cancel(d(2026, 12, 24), 25), d(2026, 12, 25));
        assert_eq!(cancel(d(2026, 12, 25), 25), d(2026, 12, 25));
        assert_eq!(cancel(d(2026, 12, 26), 25), d(2027, 1, 25));
        // First of the month, and across a year end.
        assert_eq!(cancel(d(2026, 12, 1), 25), d(2026, 12, 25));
        assert_eq!(cancel(d(2026, 12, 31), 25), d(2027, 1, 25));
    }

    #[test]
    fn cancel_after_the_run_charged_uses_the_next_uncharged_cycle_date() {
        // The 25 Dec run charged the client at 08:00 and they cancel at 14:00 the same day.
        // Passing the request day would end the plan that day and take the site down at once,
        // after charging for a month they do not get. The caller passes the next uncharged cycle
        // date instead, and the plan ends 25 Jan.
        let next_uncharged = d(2027, 1, 25);
        assert_eq!(cancel(next_uncharged, 25), d(2027, 1, 25));
        assert_eq!(
            takedown_at(cancel(next_uncharged, 25)),
            Utc.with_ymd_and_hms(2027, 1, 25, 22, 0, 0).unwrap()
        );
        // Before the run on the same day, the request day itself is passed and that cycle is not
        // charged: the plan ends 25 Dec.
        assert_eq!(cancel(d(2026, 12, 25), 25), d(2026, 12, 25));
    }

    #[test]
    fn cancel_with_a_late_cycle_day_lands_on_that_day_of_every_month() {
        // Day 28 exists in every month, February included.
        assert_eq!(cancel(d(2027, 2, 1), 28), d(2027, 2, 28));
        assert_eq!(cancel(d(2028, 2, 1), 28), d(2028, 2, 28));
        assert_eq!(cancel(d(2027, 2, 28), 28), d(2027, 2, 28));
        // Past the day, the next month's own day is used.
        assert_eq!(cancel(d(2027, 3, 1), 28), d(2027, 3, 28));
        assert_eq!(cancel(d(2027, 2, 1), 25), d(2027, 2, 25));
    }

    #[test]
    fn cancel_agrees_with_the_billing_crate_cycle() {
        // The caller's rules drive the date, not a built-in 25.
        for cycle_day in [10, 25] {
            let rules = rules_for(cycle_day);
            let mut day = d(2026, 11, 1);
            while day < d(2027, 4, 1) {
                assert_eq!(
                    cancel_effective_on(day, &rules),
                    Ok(ss_billing::cycle_containing(&rules, day).end),
                    "{day} with cycle day {cycle_day}"
                );
                day = day.succ_opt().unwrap();
            }
        }
        assert_eq!(cancel(d(2026, 12, 8), 10), d(2026, 12, 10));
        assert_eq!(cancel(d(2026, 12, 11), 10), d(2027, 1, 10));
    }

    #[test]
    fn cancel_at_the_end_of_the_calendar_is_an_error_not_a_panic() {
        assert_eq!(
            cancel_effective_on(NaiveDate::MAX, &BillingRules::standard()),
            Err(CancelError::DateOutOfRange)
        );
    }

    #[test]
    fn a_cycle_day_outside_1_to_28_cannot_be_a_billing_rule() {
        // Rules only allow days every month has, so a cancel date never needs a month-end clamp.
        for bad in [0, 29, 30, 31, 32, 99, u32::MAX] {
            assert!(
                BillingRules::new(bad, 30, 100, 1).is_err(),
                "cycle day {bad}"
            );
        }
        assert_eq!(cancel(d(2026, 12, 8), 1), d(2027, 1, 1));
        assert_eq!(cancel(d(2026, 12, 8), 28), d(2026, 12, 28));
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
