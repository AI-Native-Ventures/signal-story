//! P6-T15: budgets, schedule windows and the failure policy. Boundaries are pinned to the second in
//! Africa/Johannesburg (UTC+2, no daylight saving). A window starts inclusive and ends exclusive.

use chrono::{DateTime, Utc, Weekday};
use ss_p6_rules::budgets::DenyReason::{AtCap, ClientCap};
use ss_p6_rules::budgets::{
    admit, after_failure, day_key, in_window, warn_crossed, Admit, Failure, Hm, Window, BOOKKEEPER,
    DESIGNER, MESSENGER, PUBLISHER, SCOUT, SUCCESS, SUPPORT,
};

fn utc(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
}

#[test]
fn scout_window_is_weekdays_0600_to_0800_johannesburg() {
    assert!(in_window(SCOUT, utc("2026-12-14T04:00:00Z"), false)); // Mon 06:00 SAST
    assert!(in_window(SCOUT, utc("2026-12-14T05:59:59Z"), false)); // Mon 07:59:59
    assert!(!in_window(SCOUT, utc("2026-12-14T06:00:00Z"), false)); // Mon 08:00
    assert!(!in_window(SCOUT, utc("2026-12-14T03:59:59Z"), false)); // Mon 05:59:59
    assert!(!in_window(SCOUT, utc("2026-12-12T05:00:00Z"), false)); // Sat 07:00
    assert!(!in_window(SCOUT, utc("2026-12-13T05:00:00Z"), false)); // Sun 07:00
    assert!(in_window(SCOUT, utc("2026-12-18T05:00:00Z"), false)); // Fri 07:00
}

#[test]
fn messenger_and_publisher_windows() {
    assert!(in_window(MESSENGER, utc("2026-12-13T15:59:59Z"), false)); // Sun 17:59:59
    assert!(!in_window(MESSENGER, utc("2026-12-13T16:00:00Z"), false)); // 18:00
    assert!(in_window(MESSENGER, utc("2026-12-13T06:00:00Z"), false)); // Sun 08:00 start inclusive
    assert!(!in_window(MESSENGER, utc("2026-12-13T05:59:59Z"), false)); // Sun 07:59:59
    assert!(!in_window(PUBLISHER, utc("2026-12-13T15:59:59Z"), false)); // Sun 17:59:59
    assert!(in_window(PUBLISHER, utc("2026-12-13T16:00:00Z"), false)); // Sun 18:00
    assert!(in_window(PUBLISHER, utc("2026-12-13T21:59:59Z"), false)); // Sun 23:59:59
    assert!(!in_window(PUBLISHER, utc("2026-12-13T22:00:00Z"), false)); // Mon 00:00
    assert!(!in_window(PUBLISHER, utc("2026-12-12T17:00:00Z"), false)); // Sat 19:00
    assert!(
        !in_window(DESIGNER, utc("2026-12-14T08:00:00Z"), false)
            && in_window(DESIGNER, utc("2026-12-14T08:00:00Z"), true)
    );
}

#[test]
fn day_and_night_agents_always_run_and_a_trigger_does_not_open_a_timed_window() {
    for w in [SUPPORT, SUCCESS, BOOKKEEPER] {
        assert!(in_window(w, utc("2026-12-14T00:00:00Z"), false));
        assert!(in_window(w, utc("2026-12-13T21:59:59Z"), false));
    }
    // A trigger only opens the on-trigger window. Scout stays closed on a weekend even if triggered.
    assert!(!in_window(SCOUT, utc("2026-12-12T05:00:00Z"), true));
}

#[test]
fn a_window_that_crosses_midnight_belongs_to_the_day_it_starts() {
    let night = Window::Weekdays {
        from: Hm::new(22, 0),
        to: Hm::new(2, 0),
    };
    assert!(in_window(night, utc("2026-12-18T20:00:00Z"), false)); // Fri 22:00 start inclusive
    assert!(!in_window(night, utc("2026-12-18T19:59:59Z"), false)); // Fri 21:59:59
    assert!(in_window(night, utc("2026-12-18T21:00:00Z"), false)); // Fri 23:00
    assert!(in_window(night, utc("2026-12-18T23:59:59Z"), false)); // Sat 01:59:59, Friday's window
    assert!(!in_window(night, utc("2026-12-19T00:00:00Z"), false)); // Sat 02:00 end exclusive
    assert!(!in_window(night, utc("2026-12-19T21:00:00Z"), false)); // Sat 23:00, weekends have none
    assert!(!in_window(night, utc("2026-12-13T23:00:00Z"), false)); // Mon 01:00, Sunday had no window
}

#[test]
fn an_empty_window_never_runs() {
    let w = Window::EveryDay {
        from: Hm::new(8, 0),
        to: Hm::new(8, 0),
    };
    assert!(!in_window(w, utc("2026-12-14T06:00:00Z"), false));
}

#[test]
fn weekly_with_an_end_closes_there() {
    let w = Window::Weekly {
        day: Weekday::Sun,
        from: Hm::new(18, 0),
        to: Some(Hm::new(20, 0)),
    };
    assert!(in_window(w, utc("2026-12-13T16:00:00Z"), false));
    assert!(in_window(w, utc("2026-12-13T17:59:59Z"), false));
    assert!(!in_window(w, utc("2026-12-13T18:00:00Z"), false));
}

#[test]
fn day_rolls_over_at_johannesburg_midnight() {
    assert_eq!(
        day_key(utc("2026-12-09T21:59:59Z")).to_string(),
        "2026-12-09"
    );
    assert_eq!(
        day_key(utc("2026-12-09T22:00:00Z")).to_string(),
        "2026-12-10"
    );
    assert_eq!(
        day_key(utc("2026-12-31T22:00:00Z")).to_string(),
        "2027-01-01"
    );
}

#[test]
fn caps() {
    assert_eq!(admit(99, 100, 0, 6, true), Admit::Yes);
    assert_eq!(admit(100, 100, 0, 6, true), Admit::Deny(AtCap));
    assert_eq!(admit(100, 100, 0, 6, false), Admit::Yes); // 'Keeps going'
    assert_eq!(admit(5, 100, 6, 6, true), Admit::Deny(ClientCap)); // 6 a day per client, the 7th is refused
    assert_eq!(admit(5, 100, 5, 6, true), Admit::Yes); // the 6th is allowed
    assert_eq!(admit(500, 100, 0, 6, true), Admit::Deny(AtCap));
    assert!(warn_crossed(79, 80, 100, 80) && !warn_crossed(80, 81, 100, 80));
    assert!(warn_crossed(7, 8, 10, 80)); // cap 10 warns at 8
}

#[test]
fn keeps_going_never_lifts_the_per_client_cap_and_a_zero_cap_fails_closed() {
    assert_eq!(admit(500, 100, 6, 6, false), Admit::Deny(ClientCap));
    assert_eq!(admit(0, 0, 0, 6, true), Admit::Deny(AtCap));
    assert_eq!(admit(0, 100, 0, 0, true), Admit::Deny(ClientCap));
}

#[test]
fn warn_threshold_rounds_up_and_survives_edge_values() {
    assert!(warn_crossed(5, 6, 7, 80)); // 80% of 7 is 5.6, so it warns at 6
    assert!(!warn_crossed(4, 5, 7, 80));
    assert!(!warn_crossed(10, 10, 10, 80)); // no movement
    assert!(!warn_crossed(9, 8, 10, 80)); // going down never warns
    assert!(!warn_crossed(0, 5, 0, 80)); // no cap, nothing to warn about
    assert!(warn_crossed(0, u64::MAX, u64::MAX, 80)); // no overflow
    assert!(!warn_crossed(7, 8, 10, 0)); // 0 percent is off, and must not panic
}

#[test]
fn retry_twice_then_final() {
    assert!(matches!(
        after_failure(1, 2),
        Failure::Retry { after_secs: 60 }
    ));
    assert!(matches!(
        after_failure(2, 2),
        Failure::Retry { after_secs: 300 }
    ));
    assert!(matches!(after_failure(3, 2), Failure::Final)); // initial try plus two retries
    assert!(matches!(after_failure(1, 0), Failure::Final)); // 'Try again 0 times'
    assert!(matches!(after_failure(u32::MAX, 2), Failure::Final));
}
