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
    /// A retry is on day 0 (the day it failed).
    RetryOnDayZero,
    /// Retry days are not strictly increasing.
    RetriesNotAscending,
    /// The call day is before the last retry day.
    CallDayBeforeLastRetry,
    /// The pause day is not after the call day.
    PauseNotAfterCall,
    /// The take-down day is not after the pause day.
    TakedownNotAfterPause,
}

/// Where a failing payment stands today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DunningStage {
    /// Still inside the ladder. `next_retry_on` is the date of the next try (it can be in the
    /// past when the engine is late, and then the try is due now). `None` means every retry is
    /// done and the ladder is waiting for the call day.
    Retrying {
        /// The date of the next retry, or `None` when all retries are done.
        next_retry_on: Option<NaiveDate>,
    },
    /// Every retry is done and the call day has come: a person calls.
    BeingCalled,
    /// The website is paused.
    Paused,
    /// The website is taken down (never deleted).
    TakenDown,
}

impl DunningRules {
    /// Checks the rules are in order: retries strictly increasing from day 1, the call day on or
    /// after the last retry, then pause, then take down, each strictly later than the one before.
    /// The defaults live in settings (billing.*), not here.
    pub fn validate(&self) -> Result<(), RulesError> {
        if self.retry_days.first() == Some(&0) {
            return Err(RulesError::RetryOnDayZero);
        }
        if self.retry_days.windows(2).any(|w| w[0] >= w[1]) {
            return Err(RulesError::RetriesNotAscending);
        }
        if self
            .retry_days
            .last()
            .is_some_and(|last| self.call_day < *last)
        {
            return Err(RulesError::CallDayBeforeLastRetry);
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
/// While retries are still owed (even overdue ones) the stage stays `Retrying` with the next
/// retry date, so no retry is skipped; a count above the ladder length means all retries are done.
/// With all retries done the stage stays `Retrying { next_retry_on: None }` until the call day,
/// then `BeingCalled`. Rules should have passed [`DunningRules::validate`].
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
            next_retry_on: Some(
                failed_on
                    .checked_add_days(Days::new(u64::from(*retry_day)))
                    .unwrap_or(NaiveDate::MAX),
            ),
        },
        None if day < i64::from(rules.call_day) => DunningStage::Retrying {
            next_retry_on: None,
        },
        None => DunningStage::BeingCalled,
    }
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
    /// The ladder from the brief (the real defaults live in settings, billing.*).
    fn rules() -> DunningRules {
        DunningRules {
            retry_days: vec![1, 3, 7],
            call_day: 7,
            pause_day: 14,
            takedown_day: 30,
        }
    }
    /// Retries on days 2 and 5, call on day 7 (what an admin gets by editing only the retry list).
    fn rules_2_5() -> DunningRules {
        DunningRules {
            retry_days: vec![2, 5],
            ..rules()
        }
    }
    fn stage_2_5(retries_done: u32, today: NaiveDate) -> DunningStage {
        dunning_stage(d(11, 25), retries_done, today, &rules_2_5())
    }
    fn waiting() -> DunningStage {
        DunningStage::Retrying {
            next_retry_on: None,
        }
    }
    fn stage(retries_done: u32, today: NaiveDate) -> DunningStage {
        dunning_stage(d(11, 25), retries_done, today, &rules())
    }
    fn retrying(next: NaiveDate) -> DunningStage {
        DunningStage::Retrying {
            next_retry_on: Some(next),
        }
    }

    #[test]
    fn the_brief_ladder_and_the_2_5_ladder_are_valid() {
        assert_eq!(rules().validate(), Ok(()));
        assert_eq!(rules_2_5().validate(), Ok(()));
    }

    #[test]
    fn retries_2_and_5_with_call_day_7_wait_then_call() {
        // Failed 25 Nov: retries 27 Nov and 30 Nov, call on 2 Dec (day 7).
        assert_eq!(stage_2_5(0, d(11, 25)), retrying(d(11, 27)));
        assert_eq!(stage_2_5(1, d(11, 27)), retrying(d(11, 30)));
        // Both retries done on day 5: nobody is called yet.
        assert_eq!(stage_2_5(2, d(11, 30)), waiting()); // day 5
        assert_eq!(stage_2_5(2, d(12, 1)), waiting()); // day 6, the day before
        assert_eq!(stage_2_5(2, d(12, 2)), DunningStage::BeingCalled); // day 7, on
        assert_eq!(stage_2_5(2, d(12, 3)), DunningStage::BeingCalled); // day 8, after
                                                                       // Pause and take-down days are unchanged.
        assert_eq!(stage_2_5(2, d(12, 8)), DunningStage::BeingCalled); // day 13
        assert_eq!(stage_2_5(2, d(12, 9)), DunningStage::Paused); // day 14
        assert_eq!(stage_2_5(2, d(12, 25)), DunningStage::TakenDown); // day 30
    }

    #[test]
    fn a_retry_still_owed_on_the_call_day_runs_before_the_call() {
        // Retries 2, 5, call day 7: on day 7 only one retry done, the second is overdue.
        assert_eq!(stage_2_5(1, d(12, 2)), retrying(d(11, 30)));
    }

    #[test]
    fn call_day_equal_to_the_last_retry_calls_the_moment_the_last_retry_is_done() {
        // Brief ladder: the last retry is on day 7 and so is the call, so no waiting stage shows
        // when the engine is on time: day 7 with 2 done is the last retry, with 3 done the call.
        assert_eq!(stage(2, d(12, 2)), retrying(d(12, 2)));
        assert_eq!(stage(3, d(12, 2)), DunningStage::BeingCalled);
        // A count that is ahead of the days (every retry marked done on day 6) still waits for
        // the call day: nobody is called early.
        assert_eq!(stage(3, d(12, 1)), waiting());
    }

    #[test]
    fn no_retries_at_all_waits_for_the_call_day() {
        let r = DunningRules {
            retry_days: vec![],
            ..rules()
        };
        assert_eq!(r.validate(), Ok(()));
        let at = |day| dunning_stage(d(11, 25), 0, day, &r);
        assert_eq!(at(d(12, 1)), waiting()); // day 6
        assert_eq!(at(d(12, 2)), DunningStage::BeingCalled); // day 7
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
        // Paid: the caller clears the open failure, so there is no stage and the run may charge.
        // Every stage it could have been in blocks the run until then.
        let cases = [
            (0, d(11, 26), retrying(d(11, 26))),
            (3, d(12, 2), DunningStage::BeingCalled),
            (3, d(12, 9), DunningStage::Paused),
            (3, d(12, 25), DunningStage::TakenDown),
        ];
        for (done, today, want) in cases {
            let before = dunning_stage(d(11, 25), done, today, &rules());
            assert_eq!(before, want);
            assert!(!cycle_charge_allowed(Some(before)));
        }
        assert!(cycle_charge_allowed(None));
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
        // The call day may not be before the last retry, but may be after it.
        assert_eq!(
            bad(&|r| r.call_day = 5),
            Err(RulesError::CallDayBeforeLastRetry)
        );
        assert_eq!(bad(&|r| r.call_day = 9), Ok(()));
        assert_eq!(bad(&|r| r.retry_days = vec![2, 5]), Ok(()));
        assert_eq!(
            bad(&|r| r.retry_days = vec![2, 8]),
            Err(RulesError::CallDayBeforeLastRetry)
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
