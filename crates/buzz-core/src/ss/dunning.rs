//! Failed-payment ladder. Pure: no clock reads, no database. Callers pass dates.

use chrono::{Days, NaiveDate};

/// The ladder, in days counted from the day the payment failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DunningRules {
    /// Days (from the failure) on which the payment is tried again.
    pub retry_days: Vec<u32>,
    /// Day a person calls the client.
    pub call_day: u32,
    /// Day the website is paused.
    pub pause_day: u32,
    /// Day the website is taken down.
    pub takedown_day: u32,
}

/// Why a set of rules was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RulesError {
    /// No retry days at all.
    NoRetries,
    /// A retry is on day 0 (the day it failed).
    RetryOnDayZero,
    /// Retry days are not strictly increasing.
    RetriesNotAscending,
    /// The call day is not the last retry day.
    CallDayNotLastRetry,
    /// The pause day is not after the call day.
    PauseNotAfterCall,
    /// The take-down day is not after the pause day.
    TakedownNotAfterPause,
}

/// Where a failing payment stands today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DunningStage {
    /// Still trying again; `next_retry_on` is the date of the next try (it can be in the past
    /// when the engine is late, and then the try is due now).
    Retrying {
        /// The date of the next retry.
        next_retry_on: NaiveDate,
    },
    /// Every retry failed: a person calls.
    BeingCalled,
    /// The website is paused.
    Paused,
    /// The website is taken down (never deleted).
    TakenDown,
}

impl DunningRules {
    /// The ladder from the brief: retries on days 1, 3, 7; call on 7; pause on 14; take down on 30.
    pub fn standard() -> Self {
        Self {
            retry_days: vec![1, 3, 7],
            call_day: 7,
            pause_day: 14,
            takedown_day: 30,
        }
    }

    /// Checks the rules are in order: retries strictly increasing from day 1, the call on the
    /// last retry day, then pause, then take down, each strictly later than the one before.
    pub fn validate(&self) -> Result<(), RulesError> {
        let last = *self.retry_days.last().ok_or(RulesError::NoRetries)?;
        if self.retry_days[0] == 0 {
            return Err(RulesError::RetryOnDayZero);
        }
        if self.retry_days.windows(2).any(|w| w[0] >= w[1]) {
            return Err(RulesError::RetriesNotAscending);
        }
        if self.call_day != last {
            return Err(RulesError::CallDayNotLastRetry);
        }
        if self.pause_day <= self.call_day {
            return Err(RulesError::PauseNotAfterCall);
        }
        if self.takedown_day <= self.pause_day {
            return Err(RulesError::TakedownNotAfterPause);
        }
        Ok(())
    }
}

/// The stage on `today` for a payment that failed on `failed_on`.
///
/// A function of the two dates, the retry count and the rules only, so the engine can run it any
/// day, any number of times, and land in the same stage. Day numbers count from `failed_on`
/// (a `today` before it counts as day 0). The stage comes from `today`, never from the previous
/// stage, so a late tick catches up: pause and take-down days win even when retries never ran.
/// While retries are still owed (even overdue ones) the stage stays `Retrying`, so no retry is
/// skipped; a count above the ladder length means all retries are done. Rules should have passed
/// [`DunningRules::validate`].
pub fn dunning_stage(
    failed_on: NaiveDate,
    retries_done: u32,
    today: NaiveDate,
    rules: &DunningRules,
) -> DunningStage {
    let day = today.signed_duration_since(failed_on).num_days().max(0);
    if day >= i64::from(rules.takedown_day) {
        return DunningStage::TakenDown;
    }
    if day >= i64::from(rules.pause_day) {
        return DunningStage::Paused;
    }
    match rules.retry_days.get(retries_done as usize) {
        Some(retry_day) => DunningStage::Retrying {
            next_retry_on: failed_on
                .checked_add_days(Days::new(u64::from(*retry_day)))
                .unwrap_or(NaiveDate::MAX),
        },
        None => DunningStage::BeingCalled,
    }
}

/// The stage for a client who may have no open failure (`failed_on` is `None` once paid, so a
/// payment at any stage goes back to active).
pub fn current_stage(
    failed_on: Option<NaiveDate>,
    retries_done: u32,
    today: NaiveDate,
    rules: &DunningRules,
) -> Option<DunningStage> {
    failed_on.map(|f| dunning_stage(f, retries_done, today, rules))
}

/// Whether the monthly run may charge a new cycle for this client: only when nothing is failing.
pub fn cycle_charge_allowed(stage: Option<DunningStage>) -> bool {
    stage.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }
    fn d(m: u32, day: u32) -> NaiveDate {
        date(2026, m, day)
    }
    fn rules() -> DunningRules {
        DunningRules::standard()
    }
    fn stage(retries_done: u32, today: NaiveDate) -> DunningStage {
        dunning_stage(d(11, 25), retries_done, today, &rules())
    }
    fn retrying(next: NaiveDate) -> DunningStage {
        DunningStage::Retrying {
            next_retry_on: next,
        }
    }

    #[test]
    fn standard_rules_are_the_brief_and_valid() {
        let r = rules();
        assert_eq!(r.retry_days, vec![1, 3, 7]);
        assert_eq!((r.call_day, r.pause_day, r.takedown_day), (7, 14, 30));
        assert_eq!(r.validate(), Ok(()));
    }

    #[test]
    fn retries_fall_on_days_1_3_and_7() {
        // Failed 25 Nov: next retry 26 Nov, then 28 Nov, then 2 Dec.
        assert_eq!(stage(0, d(11, 25)), retrying(d(11, 26)));
        assert_eq!(stage(1, d(11, 26)), retrying(d(11, 28)));
        assert_eq!(stage(2, d(11, 28)), retrying(d(12, 2)));
    }

    #[test]
    fn retry_day_boundaries_day_before_on_after() {
        // (retries_done, today, expected next retry). The next retry date depends on the count,
        // never on the day, so before, on and after a retry day show the same date until the
        // count moves (an overdue retry stays due).
        let table = [
            (0, d(11, 25), d(11, 26)), // day 0
            (0, d(11, 26), d(11, 26)), // day 1, due now
            (0, d(11, 27), d(11, 26)), // day 2, late: overdue
            (1, d(11, 27), d(11, 28)), // day 2 after retry 1
            (1, d(11, 28), d(11, 28)), // day 3, due now
            (1, d(11, 29), d(11, 28)), // day 4, late
            (2, d(12, 1), d(12, 2)),   // day 6, the day before the last retry
            (2, d(12, 2), d(12, 2)),   // day 7, on
        ];
        for (done, today, next) in table {
            assert_eq!(
                stage(done, today),
                retrying(next),
                "done {done} today {today}"
            );
        }
    }

    #[test]
    fn day_7_with_every_retry_failed_means_a_person_calls() {
        assert_eq!(stage(3, d(12, 2)), DunningStage::BeingCalled);
    }

    #[test]
    fn being_called_holds_until_the_day_before_pause() {
        for day in [2, 3, 6, 8] {
            assert_eq!(stage(3, d(12, day)), DunningStage::BeingCalled, "12-{day}");
        }
    }

    #[test]
    fn a_retry_still_owed_on_call_day_is_not_skipped() {
        // Day 7, two retries done: the third is due today, nobody is called yet.
        assert_eq!(stage(2, d(12, 2)), retrying(d(12, 2)));
        // Day 8, the engine was late: the retry is overdue and still runs first.
        assert_eq!(stage(2, d(12, 3)), retrying(d(12, 2)));
    }

    #[test]
    fn pause_on_day_14_and_take_down_on_day_30() {
        assert_eq!(stage(3, d(12, 8)), DunningStage::BeingCalled); // day 13, the day before
        assert_eq!(stage(3, d(12, 9)), DunningStage::Paused); // day 14
        assert_eq!(stage(3, d(12, 10)), DunningStage::Paused); // day 15, after
        assert_eq!(stage(3, d(12, 24)), DunningStage::Paused); // day 29, the day before
        assert_eq!(stage(3, d(12, 25)), DunningStage::TakenDown); // day 30
        assert_eq!(stage(3, d(12, 26)), DunningStage::TakenDown); // day 31, after
        assert_eq!(stage(3, date(2027, 3, 1)), DunningStage::TakenDown);
    }

    #[test]
    fn pause_and_take_down_do_not_wait_for_unfinished_retries() {
        // The retries never ran (engine down): the days still win.
        assert_eq!(stage(0, d(12, 8)), retrying(d(11, 26)));
        assert_eq!(stage(0, d(12, 9)), DunningStage::Paused);
        assert_eq!(stage(1, d(12, 24)), DunningStage::Paused);
        assert_eq!(stage(2, d(12, 25)), DunningStage::TakenDown);
    }

    #[test]
    fn a_late_tick_lands_where_an_on_time_one_would() {
        // Stage comes from today, not from the previous stage: the same inputs always give the
        // same stage, and jumping from day 3 to day 30 gives TakenDown.
        assert_eq!(stage(1, d(12, 25)), DunningStage::TakenDown);
        assert_eq!(stage(1, d(12, 25)), stage(1, d(12, 25)));
        // Day 20 with no retry ever done is Paused, not Retrying.
        assert_eq!(stage(0, d(12, 15)), DunningStage::Paused);
    }

    #[test]
    fn stage_never_goes_backwards_as_days_pass() {
        fn rank(s: DunningStage) -> u8 {
            match s {
                DunningStage::Retrying { .. } => 0,
                DunningStage::BeingCalled => 1,
                DunningStage::Paused => 2,
                DunningStage::TakenDown => 3,
            }
        }
        let mut last = 0;
        let mut today = d(11, 25);
        for day in 0..60u32 {
            // The engine retries on time: the count follows the retry days.
            let done = rules().retry_days.iter().filter(|r| **r <= day).count() as u32;
            let s = stage(done, today);
            assert!(rank(s) >= last, "day {day}");
            last = rank(s);
            today = today.succ_opt().unwrap();
        }
        assert_eq!(last, 3);
    }

    #[test]
    fn more_retries_than_the_ladder_counts_as_all_done() {
        assert_eq!(stage(9, d(12, 2)), DunningStage::BeingCalled);
    }

    #[test]
    fn a_date_before_the_failure_counts_as_day_zero() {
        assert_eq!(stage(0, d(11, 20)), retrying(d(11, 26)));
    }

    #[test]
    fn a_payment_at_every_stage_goes_back_to_active() {
        // Paid: the open failure is cleared (failed_on None), whatever the stage was.
        let cases = [
            (0, d(11, 26)), // Retrying
            (3, d(12, 2)),  // BeingCalled
            (3, d(12, 9)),  // Paused
            (3, d(12, 25)), // TakenDown
        ];
        let expected = [
            retrying(d(11, 26)),
            DunningStage::BeingCalled,
            DunningStage::Paused,
            DunningStage::TakenDown,
        ];
        for ((done, today), want) in cases.into_iter().zip(expected) {
            let before = current_stage(Some(d(11, 25)), done, today, &rules());
            assert_eq!(before, Some(want));
            assert!(!cycle_charge_allowed(before));
            let after = current_stage(None, done, today, &rules());
            assert_eq!(after, None, "paid on {today}");
            assert!(cycle_charge_allowed(after));
        }
    }

    #[test]
    fn a_new_failure_after_paying_starts_a_fresh_ladder() {
        // A client who paid and fails again later starts a fresh ladder from the new date.
        let again = dunning_stage(d(12, 25), 0, d(12, 25), &rules());
        assert_eq!(again, retrying(d(12, 26)));
    }

    #[test]
    fn rules_must_be_in_order() {
        let ok = rules();
        let bad = |f: &dyn Fn(&mut DunningRules)| {
            let mut r = ok.clone();
            f(&mut r);
            r.validate()
        };
        assert_eq!(
            bad(&|r| r.retry_days = vec![3, 1]),
            Err(RulesError::RetriesNotAscending)
        );
        assert_eq!(
            bad(&|r| r.retry_days = vec![1, 1, 7]),
            Err(RulesError::RetriesNotAscending)
        );
        assert_eq!(bad(&|r| r.retry_days = vec![]), Err(RulesError::NoRetries));
        assert_eq!(
            bad(&|r| r.retry_days = vec![0, 3, 7]),
            Err(RulesError::RetryOnDayZero)
        );
        assert_eq!(
            bad(&|r| r.pause_day = 5),
            Err(RulesError::PauseNotAfterCall)
        );
        assert_eq!(
            bad(&|r| r.pause_day = 7),
            Err(RulesError::PauseNotAfterCall)
        );
        assert_eq!(
            bad(&|r| r.takedown_day = 14),
            Err(RulesError::TakedownNotAfterPause)
        );
        assert_eq!(
            bad(&|r| r.takedown_day = 10),
            Err(RulesError::TakedownNotAfterPause)
        );
        assert_eq!(
            bad(&|r| r.call_day = 5),
            Err(RulesError::CallDayNotLastRetry)
        );
        assert_eq!(
            bad(&|r| r.call_day = 9),
            Err(RulesError::CallDayNotLastRetry)
        );
        assert_eq!(bad(&|_| {}), Ok(()));
    }

    #[test]
    fn no_new_cycle_charge_while_failing() {
        assert!(!cycle_charge_allowed(Some(DunningStage::Paused)));
        assert!(!cycle_charge_allowed(Some(retrying(d(11, 26)))));
        assert!(!cycle_charge_allowed(Some(DunningStage::BeingCalled)));
        assert!(!cycle_charge_allowed(Some(DunningStage::TakenDown)));
        assert!(cycle_charge_allowed(None));
    }
}
