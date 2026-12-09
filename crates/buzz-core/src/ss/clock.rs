//! The Clock. Every calendar rule (08:00 and 18:00, the 16:00 list time, 72 hours,
//! the Johannesburg day) reads a [`Clock`], never `Utc::now()` directly, so the
//! canary test clock can prove billing cycles and payouts in hours.
//!
//! Rules that belong to one business call [`Clock::now_for`] so a test offset set for
//! one business never moves another owner's notices.
//!
//! The test clock exists only on dev and canary, and the type system enforces it: an
//! offset clock ([`OffsetClock`], [`TestClock`]) can only be built with a
//! [`TestClockAllowed`], and the only way to get one is [`TestClockAllowed::check`],
//! which refuses unless `SS_ENV` is `dev` or `canary`. The relay runs that check at
//! startup and keeps the result in its config, so offsets can only be wired through it.
//! [`SystemClock`] needs no witness and ignores every offset.

use std::collections::HashMap;

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

/// Proof that the test clock is allowed here: `SS_ENV` is `dev` or `canary` and
/// `SS_TEST_CLOCK` asked for it. It has a private field, so the only constructor is
/// [`TestClockAllowed::check`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TestClockAllowed(());

/// The test clock was asked for somewhere it must never run.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("SS_TEST_CLOCK is not allowed when SS_ENV is {env}; it exists only on dev and canary")]
pub struct TestClockRefused {
    env: String,
}

impl TestClockAllowed {
    /// The one guard. `ss_env` is the value of `SS_ENV`, `flag` the value of
    /// `SS_TEST_CLOCK`.
    ///
    /// The flag counts as requested for any value except empty, `0`, `false`, `off`
    /// and `no` (any case, trimmed), so no spelling of "on" slips past while a consumer
    /// that parses it more loosely turns the clock on. A request is refused unless
    /// `SS_ENV` is exactly `dev` or `canary` (an unset or unknown `SS_ENV` is refused).
    /// `Ok(None)` means the test clock was not requested.
    pub fn check(
        ss_env: Option<&str>,
        flag: Option<&str>,
    ) -> Result<Option<TestClockAllowed>, TestClockRefused> {
        let requested = flag.is_some_and(|v| {
            let v = v.trim().to_ascii_lowercase();
            !matches!(v.as_str(), "" | "0" | "false" | "off" | "no")
        });
        if !requested {
            return Ok(None);
        }
        match ss_env.map(str::trim) {
            Some("dev" | "canary") => Ok(Some(TestClockAllowed(()))),
            other => Err(TestClockRefused {
                env: match other {
                    None | Some("") => "unset".to_string(),
                    Some(v) => v.to_string(),
                },
            }),
        }
    }
}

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

/// The real time plus one global offset in seconds. Test clock only: building one
/// needs a [`TestClockAllowed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OffsetClock(i64);

impl OffsetClock {
    /// A clock that runs `offset_seconds` ahead of (or, if negative, behind) real time.
    pub fn new(_allowed: TestClockAllowed, offset_seconds: i64) -> Self {
        OffsetClock(offset_seconds)
    }
}

impl Clock for OffsetClock {
    fn now(&self) -> DateTime<Utc> {
        shifted(Utc::now(), self.0)
    }
}

/// The test clock: the real time plus a global offset, and for one business also that
/// business's own offset. A business with no offset uses only the global one. Building
/// one needs a [`TestClockAllowed`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestClock {
    global_seconds: i64,
    business_seconds: HashMap<Uuid, i64>,
}

impl TestClock {
    /// A test clock with no offsets yet.
    pub fn new(_allowed: TestClockAllowed) -> Self {
        TestClock {
            global_seconds: 0,
            business_seconds: HashMap::new(),
        }
    }

    /// Set the offset in seconds applied to everyone.
    #[must_use]
    pub fn with_global(mut self, seconds: i64) -> Self {
        self.global_seconds = seconds;
        self
    }

    /// Set the extra offset in seconds for one business, on top of the global one.
    #[must_use]
    pub fn with_business(mut self, business_id: Uuid, seconds: i64) -> Self {
        self.business_seconds.insert(business_id, seconds);
        self
    }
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
    use chrono::Duration;

    fn within_a_second(a: DateTime<Utc>, b: DateTime<Utc>) -> bool {
        (a - b).num_milliseconds().abs() < 1000
    }

    /// The witness, obtained the only way production code can: through the guard.
    fn allowed() -> TestClockAllowed {
        TestClockAllowed::check(Some("dev"), Some("1"))
            .expect("dev allows the test clock")
            .expect("requested")
    }

    #[test]
    fn guard_refuses_every_requested_value_outside_dev_and_canary() {
        let requested = [
            "1", "true", "TRUE", "True", "on", "ON", "yes", "Yes", "01", " 1 ", "enabled", "2",
        ];
        let envs = [
            Some("prod"),
            Some("Prod"),
            Some("PROD"),
            Some("production"),
            Some("staging"),
            Some("Dev"),
            Some("CANARY"),
            Some(""),
            None,
        ];
        for flag in requested {
            for env in envs {
                let err = TestClockAllowed::check(env, Some(flag)).expect_err(&format!(
                    "SS_TEST_CLOCK={flag:?} with SS_ENV={env:?} must be refused"
                ));
                assert!(
                    err.to_string().contains("SS_TEST_CLOCK is not allowed"),
                    "{err}"
                );
            }
        }
    }

    #[test]
    fn guard_allows_dev_and_canary_when_requested() {
        for env in ["dev", "canary", " dev "] {
            for flag in ["1", "true", "TRUE", "on", "yes"] {
                assert!(TestClockAllowed::check(Some(env), Some(flag))
                    .unwrap()
                    .is_some());
            }
        }
    }

    #[test]
    fn guard_off_values_are_not_requested_anywhere() {
        for flag in [
            None,
            Some(""),
            Some("  "),
            Some("0"),
            Some("false"),
            Some("FALSE"),
            Some("off"),
            Some("Off"),
            Some("no"),
            Some("NO"),
            Some(" 0 "),
        ] {
            for env in [Some("prod"), Some("dev"), Some("canary"), None] {
                assert!(
                    TestClockAllowed::check(env, flag).unwrap().is_none(),
                    "{flag:?} {env:?}"
                );
            }
        }
    }

    #[test]
    fn offset_clock_is_real_now_plus_three_days() {
        let before = Utc::now();
        let got = OffsetClock::new(allowed(), 259_200).now();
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
            OffsetClock::new(allowed(), -3600).now(),
            before - Duration::hours(1)
        ));
    }

    #[test]
    fn clock_is_usable_as_a_trait_object() {
        let clocks: Vec<Box<dyn Clock>> = vec![
            Box::new(SystemClock),
            Box::new(OffsetClock::new(allowed(), 0)),
            Box::new(TestClock::new(allowed())),
        ];
        assert_eq!(clocks.len(), 3);
    }

    #[test]
    fn business_offset_applies_only_to_that_business() {
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let clock = TestClock::new(allowed()).with_business(a, 259_200);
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
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let clock = TestClock::new(allowed())
            .with_global(3600)
            .with_business(a, 60);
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
        let before = Utc::now();
        assert!(within_a_second(
            OffsetClock::new(allowed(), 3600).now_for(Uuid::new_v4()),
            before + Duration::hours(1)
        ));
    }

    #[test]
    fn system_clock_ignores_offsets() {
        let before = Utc::now();
        assert!(within_a_second(SystemClock.now_for(Uuid::new_v4()), before));
    }

    #[test]
    fn huge_offsets_do_not_panic() {
        let clock = TestClock::new(allowed())
            .with_global(i64::MAX)
            .with_business(Uuid::nil(), i64::MAX);
        let _ = clock.now();
        let _ = clock.now_for(Uuid::nil());
        let _ = OffsetClock::new(allowed(), i64::MIN).now();
    }
}
