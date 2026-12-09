//! Tests for absence days, absence-adjusted streams and the break preview.

use chrono::{DateTime, NaiveDate, TimeZone, Utc};
use chrono_tz::Africa::Johannesburg;

use super::*;

const MONTH_DAYS: u32 = 30;

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).expect("valid date")
}

/// A Johannesburg local time as an instant.
fn at(y: i32, m: u32, d: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    Johannesburg
        .with_ymd_and_hms(y, m, d, hour, minute, 0)
        .single()
        .expect("valid local time")
        .with_timezone(&Utc)
}

fn on(y: i32, m: u32, d: u32, kind: Kind) -> Event {
    Event {
        at: at(y, m, d, 9, 0),
        kind,
    }
}

fn december() -> NaiveDate {
    date(2026, 12, 1)
}

fn absent(events: &[Event], rule: LeaveRule) -> u32 {
    absent_days(events, december(), MONTH_DAYS, rule)
}

#[test]
fn break_of_14_days_pays_16_of_30() {
    let events = [on(
        2026,
        12,
        8,
        Kind::BreakStart {
            until: date(2026, 12, 22),
        },
    )];
    // 8 to 21 December inclusive.
    assert_eq!(absent(&events, LeaveRule::Stops), 14);
    assert_eq!(reduce(100_000, 14, MONTH_DAYS), 53_333);
    // Nothing absent leaves the stream alone.
    assert_eq!(reduce(100_000, 0, MONTH_DAYS), 100_000);
}

#[test]
fn about_r470_less() {
    let preview = break_preview(100_000, 14, MONTH_DAYS);
    assert_eq!(preview.less_cents, 46_667);
    assert_eq!(preview.label_cents, 47_000);
    assert_eq!(preview.label, "About R470");
    // The preview and the payout agree to the cent.
    assert_eq!(
        preview.less_cents + reduce(100_000, 14, MONTH_DAYS),
        100_000
    );
}

#[test]
fn preview_rounds_to_r10_half_up() {
    // 3000 over 5 days: 2500 is left, so 500 cents (R5) is lost: a tie rounds up to R10.
    let tie = break_preview(3_000, 5, MONTH_DAYS);
    assert_eq!(tie.less_cents, 500);
    assert_eq!(tie.label, "About R10");
    // 499 cents rounds down to R0, 1499 to R10, 1500 to R20.
    assert_eq!(break_preview(0, 5, MONTH_DAYS).label, "About R0");
    let small = break_preview(1_500, 1, MONTH_DAYS);
    assert_eq!(small.less_cents, 50);
    assert_eq!(small.label, "About R0");
    // A whole month away loses the whole amount.
    assert_eq!(break_preview(100_000, 30, MONTH_DAYS).less_cents, 100_000);
    // More than the month is the same as the month.
    assert_eq!(break_preview(100_000, 45, MONTH_DAYS).less_cents, 100_000);
}

#[test]
fn absence_never_goes_below_zero() {
    // 45 days away is still at most the month.
    assert_eq!(reduce(100_000, 45, MONTH_DAYS), 0);
    assert_eq!(reduce(100_000, MONTH_DAYS, MONTH_DAYS), 0);
    assert_eq!(reduce(100_000, u32::MAX, MONTH_DAYS), 0);
    // A paused person in a 31 day month who is away every day counts 30, not 31.
    let events = [on(2026, 11, 20, Kind::PauseStart)];
    assert_eq!(absent(&events, LeaveRule::Stops), MONTH_DAYS);
    // Two overlapping windows cannot add up to more than the days they cover.
    let overlapping = [
        on(
            2026,
            12,
            1,
            Kind::BreakStart {
                until: date(2027, 2, 1),
            },
        ),
        on(2026, 12, 5, Kind::PauseStart),
    ];
    assert_eq!(absent(&overlapping, LeaveRule::Stops), MONTH_DAYS);
    // A zero divisor never panics.
    assert_eq!(reduce(100_000, 3, 0), 0);
}

#[test]
fn pause_runs_until_resume() {
    let events = [
        on(2026, 11, 20, Kind::PauseStart),
        on(2026, 12, 3, Kind::Resume),
    ];
    // 1 and 2 December: the day of the resume is a working day.
    assert_eq!(absent(&events, LeaveRule::Stops), 2);
    // November: 20 to 30 is 11 days.
    assert_eq!(
        absent_days(&events, date(2026, 11, 1), MONTH_DAYS, LeaveRule::Stops),
        11
    );
    // Paused and not yet resumed runs through the whole month.
    let still_paused = [on(2026, 11, 20, Kind::PauseStart)];
    assert_eq!(
        absent_days(&still_paused, december(), MONTH_DAYS, LeaveRule::Stops),
        30
    );
    // The month before the pause is untouched.
    assert_eq!(
        absent_days(
            &still_paused,
            date(2026, 10, 1),
            MONTH_DAYS,
            LeaveRule::Stops
        ),
        0
    );
}

#[test]
fn left_stops_or_carries_on() {
    let events = [on(2026, 12, 15, Kind::Left)];
    // Absent from 15 December: 15 to 31 is 17 days.
    assert_eq!(absent(&events, LeaveRule::Stops), 17);
    // Carrying on, leaving adds no absent days.
    assert_eq!(absent(&events, LeaveRule::CarriesOn), 0);
    // After leaving, every later month is absent under stops, and none under carries_on.
    assert_eq!(
        absent_days(&events, date(2027, 1, 1), MONTH_DAYS, LeaveRule::Stops),
        30
    );
    assert_eq!(
        absent_days(&events, date(2027, 1, 1), MONTH_DAYS, LeaveRule::CarriesOn),
        0
    );
    // The month before they left is untouched.
    assert_eq!(
        absent_days(&events, date(2026, 11, 1), MONTH_DAYS, LeaveRule::Stops),
        0
    );
}

#[test]
fn a_break_before_leaving_still_counts_under_carries_on() {
    let events = [
        on(
            2026,
            12,
            1,
            Kind::BreakStart {
                until: date(2026, 12, 28),
            },
        ),
        on(2026, 12, 10, Kind::Left),
    ];
    // The break is cut short on the day they left: 1 to 9 December.
    assert_eq!(absent(&events, LeaveRule::CarriesOn), 9);
    // Under stops they are away from 1 December on: 31 days, capped at 30.
    assert_eq!(absent(&events, LeaveRule::Stops), 30);
    // Events after leaving are ignored.
    let after = [
        on(2026, 12, 10, Kind::Left),
        on(2026, 12, 12, Kind::Resume),
        on(2026, 12, 13, Kind::PauseStart),
    ];
    assert_eq!(absent(&after, LeaveRule::Stops), 22);
    assert_eq!(absent(&after, LeaveRule::CarriesOn), 0);
}

#[test]
fn shuffled_events_give_the_same_days() {
    let events = [
        on(2026, 11, 20, Kind::PauseStart),
        on(2026, 12, 3, Kind::Resume),
        on(
            2026,
            12,
            8,
            Kind::BreakStart {
                until: date(2026, 12, 22),
            },
        ),
        on(2026, 12, 29, Kind::Left),
    ];
    let expected_stops = absent(&events, LeaveRule::Stops);
    let expected_carries = absent(&events, LeaveRule::CarriesOn);
    // 1 and 2, then 8 to 21, then 29 to 31 under stops.
    assert_eq!(expected_stops, 2 + 14 + 3);
    assert_eq!(expected_carries, 2 + 14);
    // Every order of the four events.
    let mut order = [0usize, 1, 2, 3];
    let mut seen = 0;
    permute(&mut order, 0, &mut |picked| {
        let shuffled: Vec<Event> = picked.iter().map(|index| events[*index]).collect();
        assert_eq!(absent(&shuffled, LeaveRule::Stops), expected_stops);
        assert_eq!(absent(&shuffled, LeaveRule::CarriesOn), expected_carries);
        seen += 1;
    });
    assert_eq!(seen, 24);
}

fn permute(items: &mut [usize], start: usize, visit: &mut dyn FnMut(&[usize])) {
    if start == items.len() {
        visit(items);
        return;
    }
    for index in start..items.len() {
        items.swap(start, index);
        permute(items, start + 1, visit);
        items.swap(start, index);
    }
}

#[test]
fn events_at_the_same_instant_do_not_depend_on_order() {
    let instant = at(2026, 12, 10, 9, 0);
    let a = Event {
        at: instant,
        kind: Kind::Resume,
    };
    let b = Event {
        at: instant,
        kind: Kind::PauseStart,
    };
    assert_eq!(
        absent_days(&[a, b], december(), MONTH_DAYS, LeaveRule::Stops),
        absent_days(&[b, a], december(), MONTH_DAYS, LeaveRule::Stops)
    );
}

#[test]
fn days_are_johannesburg_days() {
    // 00:30 on 8 December in Johannesburg is 22:30 on 7 December UTC: still the 8th.
    let early = [Event {
        at: at(2026, 12, 8, 0, 30),
        kind: Kind::BreakStart {
            until: date(2026, 12, 9),
        },
    }];
    assert_eq!(
        windows(&early, LeaveRule::Stops),
        vec![Window {
            start: date(2026, 12, 8),
            end: date(2026, 12, 9)
        }]
    );
    // 23:30 on 8 December in Johannesburg is the 8th as well.
    let late = [Event {
        at: at(2026, 12, 8, 23, 30),
        kind: Kind::BreakStart {
            until: date(2026, 12, 9),
        },
    }];
    assert_eq!(
        windows(&late, LeaveRule::Stops),
        windows(&early, LeaveRule::Stops)
    );
}

#[test]
fn a_break_can_end_early_and_can_cross_a_month() {
    let early = [
        on(
            2026,
            12,
            8,
            Kind::BreakStart {
                until: date(2026, 12, 22),
            },
        ),
        on(2026, 12, 12, Kind::Resume),
    ];
    // 8 to 11 December.
    assert_eq!(absent(&early, LeaveRule::Stops), 4);
    // A resume after the break already ended changes nothing.
    let late_resume = [
        on(
            2026,
            12,
            8,
            Kind::BreakStart {
                until: date(2026, 12, 10),
            },
        ),
        on(2026, 12, 20, Kind::Resume),
    ];
    assert_eq!(absent(&late_resume, LeaveRule::Stops), 2);
    // 28 December until 5 January: 4 days in each month.
    let crossing = [on(
        2026,
        12,
        28,
        Kind::BreakStart {
            until: date(2027, 1, 5),
        },
    )];
    assert_eq!(absent(&crossing, LeaveRule::Stops), 4);
    assert_eq!(
        absent_days(&crossing, date(2027, 1, 1), MONTH_DAYS, LeaveRule::Stops),
        4
    );
    // A break that ends before it starts is nothing.
    let backwards = [on(
        2026,
        12,
        8,
        Kind::BreakStart {
            until: date(2026, 12, 8),
        },
    )];
    assert_eq!(absent(&backwards, LeaveRule::Stops), 0);
}

#[test]
fn a_break_and_a_pause_on_the_same_days_count_once() {
    let events = [
        on(
            2026,
            12,
            8,
            Kind::BreakStart {
                until: date(2026, 12, 22),
            },
        ),
        on(2026, 12, 15, Kind::PauseStart),
        on(2026, 12, 18, Kind::Resume),
    ];
    // The resume closes both: 8 to 17 December.
    assert_eq!(absent(&events, LeaveRule::Stops), 10);
    assert_eq!(
        windows(&events, LeaveRule::Stops),
        vec![Window {
            start: date(2026, 12, 8),
            end: date(2026, 12, 18)
        }]
    );
}

#[test]
fn separate_absences_are_counted_apart() {
    let events = [
        on(
            2026,
            12,
            2,
            Kind::BreakStart {
                until: date(2026, 12, 4),
            },
        ),
        on(2026, 12, 4, Kind::Resume),
        on(2026, 12, 10, Kind::PauseStart),
        on(2026, 12, 11, Kind::Resume),
    ];
    assert_eq!(absent(&events, LeaveRule::Stops), 3);
    assert_eq!(
        windows(&events, LeaveRule::Stops),
        vec![
            Window {
                start: date(2026, 12, 2),
                end: date(2026, 12, 4)
            },
            Window {
                start: date(2026, 12, 10),
                end: date(2026, 12, 11)
            },
        ]
    );
}

#[test]
fn reduce_rounds_half_up_once() {
    // 100 x 15 / 30 = 50 exactly.
    assert_eq!(reduce(100, 15, MONTH_DAYS), 50);
    // 1 x 15 / 30 = 0.5 rounds up to 1.
    assert_eq!(reduce(1, 15, MONTH_DAYS), 1);
    // 5 x 29 / 30 = 4.83 rounds to 5, 5 x 1 / 30 = 0.17 rounds to 0.
    assert_eq!(reduce(5, 1, MONTH_DAYS), 5);
    assert_eq!(reduce(5, 29, MONTH_DAYS), 0);
    // The brief's Nandi P. numbers, on a 30 day divisor and 14 days away.
    assert_eq!(reduce(10_000, 14, MONTH_DAYS), 5_333);
    assert_eq!(reduce(60_000, 14, MONTH_DAYS), 32_000);
    assert_eq!(reduce(20_000, 14, MONTH_DAYS), 10_667);
    // A huge stream does not overflow.
    assert_eq!(reduce(i64::MAX, 15, MONTH_DAYS), i64::MAX / 2 + 1);
}

#[test]
fn window_holds_its_first_day_and_not_the_return_day() {
    let window = Window {
        start: date(2026, 12, 8),
        end: date(2026, 12, 22),
    };
    assert!(window.contains(date(2026, 12, 8)));
    assert!(window.contains(date(2026, 12, 21)));
    assert!(!window.contains(date(2026, 12, 22)));
    assert!(!window.contains(date(2026, 12, 7)));
}

#[test]
fn label_groups_thousands_with_a_comma() {
    // A whole month away on R1,000 a month: R1,000.
    let whole = break_preview(100_000, 100, MONTH_DAYS);
    assert_eq!(whole.less_cents, 100_000);
    assert_eq!(whole.label, "About R1,000");
    // R12,500 and a seven figure amount.
    assert_eq!(
        break_preview(1_250_000, 30, MONTH_DAYS).label,
        "About R12,500"
    );
    assert_eq!(
        break_preview(123_456_700, 30, MONTH_DAYS).label,
        "About R1,234,570"
    );
    // Just under and just over a thousand rand.
    assert_eq!(break_preview(99_900, 30, MONTH_DAYS).label, "About R1,000");
    assert_eq!(break_preview(99_400, 30, MONTH_DAYS).label, "About R990");
    assert_eq!(break_preview(100_000, 29, MONTH_DAYS).label, "About R970");
}

#[test]
fn month_range_is_the_calendar_month() {
    assert_eq!(
        month_range(date(2026, 12, 17)),
        (date(2026, 12, 1), date(2027, 1, 1))
    );
    assert_eq!(
        month_range(date(2026, 2, 1)),
        (date(2026, 2, 1), date(2026, 3, 1))
    );
}

#[test]
fn the_divisor_is_the_setting_not_the_calendar_length() {
    // A 31-day December with 14 absent days pays 16/30, never 17/31.
    let events = [on(
        2026,
        12,
        8,
        Kind::BreakStart {
            until: date(2026, 12, 22),
        },
    )];
    let absent = absent_days(&events, december(), MONTH_DAYS, LeaveRule::Stops);
    assert_eq!(reduce(100_000, absent, MONTH_DAYS), 53_333);
    // Calendar count before the cap: 31 in December, still 30 as a divisor.
    let paused = windows(&[on(2026, 11, 20, Kind::PauseStart)], LeaveRule::Stops);
    assert_eq!(absent_days_in_month(&paused, december()), 31);
}

#[test]
fn an_open_ended_break_runs_until_a_resume() {
    // "Until I say": until is NaiveDate::MAX. From 8 December that is 8 to 31 = 24 days.
    let open = on(
        2026,
        12,
        8,
        Kind::BreakStart {
            until: NaiveDate::MAX,
        },
    );
    assert_eq!(absent(&[open], LeaveRule::Stops), 24);
    // Every later month is whole.
    assert_eq!(
        absent_days(&[open], date(2027, 1, 1), MONTH_DAYS, LeaveRule::Stops),
        30
    );
    // The month before is untouched.
    assert_eq!(
        absent_days(&[open], date(2026, 11, 1), MONTH_DAYS, LeaveRule::Stops),
        0
    );
    // A resume on 20 December ends it: 8 to 19 is 12 days.
    let back = on(2026, 12, 20, Kind::Resume);
    assert_eq!(absent(&[open, back], LeaveRule::Stops), 12);
    // Leaving closes it too, and carries_on then counts only up to the leave day (8 to 14).
    let left = on(2026, 12, 15, Kind::Left);
    assert_eq!(absent(&[open, left], LeaveRule::CarriesOn), 7);
}
