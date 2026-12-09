//! The Clock. Every calendar rule (08:00 and 18:00, the 16:00 list time, 72 hours,
//! the Johannesburg day) reads a [`Clock`], never `Utc::now()` directly, so the
//! canary test clock can prove billing cycles and payouts in hours.
//!
//! Rules that belong to one business call [`Clock::now_for`] so a test offset set for
//! one business never moves another owner's notices. The offset clocks are only ever
//! built when `SS_ENV` is dev or canary; the relay refuses `SS_TEST_CLOCK=1` anywhere
//! else.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

/// A source of the current time.
pub trait Clock: Send + Sync {
    /// The current time according to this clock.
    fn now(&self) -> DateTime<Utc>;

    /// The current time for one business. Calendar rules that belong to one business
    /// call this. Clocks with no per-business offsets return [`Clock::now`].
    fn now_for(&self, _business_id: Uuid) -> DateTime<Utc> {
        self.now()
    }
}

/// The real time. Ignores every offset, for every business.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// Move `now` by `seconds` (negative goes back). An offset too large to represent
/// leaves the time unchanged rather than panicking.
fn shifted(now: DateTime<Utc>, seconds: i64) -> DateTime<Utc> {
    Duration::try_seconds(seconds)
        .and_then(|d| now.checked_add_signed(d))
        .unwrap_or(now)
}

/// The real time plus one global offset in seconds. Test clock only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OffsetClock(pub i64);

impl Clock for OffsetClock {
    fn now(&self) -> DateTime<Utc> {
        shifted(Utc::now(), self.0)
    }
}

/// The test clock: the real time plus a global offset, and for one business also that
/// business's own offset. A business with no offset uses only the global one. Test
/// clock only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TestClock {
    /// Offset in seconds applied to everyone.
    pub global_seconds: i64,
    /// Extra offset in seconds for single businesses.
    pub business_seconds: HashMap<Uuid, i64>,
}

impl Clock for TestClock {
    fn now(&self) -> DateTime<Utc> {
        shifted(Utc::now(), self.global_seconds)
    }

    fn now_for(&self, business_id: Uuid) -> DateTime<Utc> {
        let extra = self
            .business_seconds
            .get(&business_id)
            .copied()
            .unwrap_or(0);
        shifted(Utc::now(), self.global_seconds.saturating_add(extra))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Utc};

    fn within_a_second(a: DateTime<Utc>, b: DateTime<Utc>) -> bool {
        (a - b).num_milliseconds().abs() < 1000
    }

    #[test]
    fn offset_clock_is_real_now_plus_three_days() {
        let before = Utc::now();
        let got = OffsetClock(259_200).now();
        assert!(within_a_second(got, before + Duration::days(3)));
    }

    #[test]
    fn system_clock_is_real_now() {
        let before = Utc::now();
        assert!(within_a_second(SystemClock.now(), before));
    }

    #[test]
    fn negative_offset_goes_back() {
        let before = Utc::now();
        assert!(within_a_second(
            OffsetClock(-3600).now(),
            before - Duration::hours(1)
        ));
    }

    #[test]
    fn clock_is_usable_as_a_trait_object() {
        let clocks: Vec<Box<dyn Clock>> = vec![
            Box::new(SystemClock),
            Box::new(OffsetClock(0)),
            Box::new(TestClock::default()),
        ];
        assert_eq!(clocks.len(), 3);
    }

    fn two_businesses() -> (Uuid, Uuid) {
        (Uuid::new_v4(), Uuid::new_v4())
    }

    #[test]
    fn business_offset_applies_only_to_that_business() {
        let (a, b) = two_businesses();
        let clock = TestClock {
            global_seconds: 0,
            business_seconds: HashMap::from([(a, 259_200)]),
        };
        let before = Utc::now();
        assert!(within_a_second(
            clock.now_for(a),
            before + Duration::days(3)
        ));
        assert!(within_a_second(clock.now_for(b), before));
        assert!(within_a_second(clock.now(), before));
    }

    #[test]
    fn global_offset_applies_to_all() {
        let (a, b) = two_businesses();
        let clock = TestClock {
            global_seconds: 3600,
            business_seconds: HashMap::from([(a, 60)]),
        };
        let before = Utc::now();
        assert!(within_a_second(clock.now(), before + Duration::hours(1)));
        assert!(within_a_second(
            clock.now_for(b),
            before + Duration::hours(1)
        ));
        // The business offset adds to the global one.
        assert!(within_a_second(
            clock.now_for(a),
            before + Duration::hours(1) + Duration::minutes(1)
        ));
    }

    #[test]
    fn offset_clock_gives_the_same_time_for_every_business() {
        let (a, _) = two_businesses();
        let before = Utc::now();
        assert!(within_a_second(
            OffsetClock(3600).now_for(a),
            before + Duration::hours(1)
        ));
    }

    #[test]
    fn system_clock_ignores_offsets() {
        let (a, _) = two_businesses();
        let before = Utc::now();
        assert!(within_a_second(SystemClock.now_for(a), before));
    }
}
