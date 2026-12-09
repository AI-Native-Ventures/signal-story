//! Tests for cover days and cover pay.

use chrono::{DateTime, Datelike, NaiveDate, TimeZone, Utc};
use chrono_tz::Africa::Johannesburg;
use uuid::Uuid;

use super::super::absence::{windows, Event, Kind, LeaveRule};
use super::*;

const MONTH_DAYS: u32 = 30;

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).expect("valid date")
}

fn at(y: i32, m: u32, d: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    Johannesburg
        .with_ymd_and_hms(y, m, d, hour, minute, 0)
        .single()
        .expect("valid local time")
        .with_timezone(&Utc)
}

fn thabo() -> Uuid {
    Uuid::from_u128(0x7ab0)
}

fn lerato() -> Uuid {
    Uuid::from_u128(0x1e4a)
}

fn corner_bakery() -> Uuid {
    Uuid::from_u128(0xc0de)
}

fn nomsa_beauty() -> Uuid {
    Uuid::from_u128(0x40a5)
}

fn evidence(who: Uuid, business: Uuid, d: u32, hour: u32) -> Evidence {
    Evidence {
        who,
        business,
        at: at(2026, 12, d, hour, 0),
    }
}

/// Nandi P. is on a break from 8 December until 22 December.
fn break_windows() -> Vec<Window> {
    windows(
        &[Event {
            at: at(2026, 12, 8, 9, 0),
            kind: Kind::BreakStart {
                until: date(2026, 12, 22),
            },
        }],
        LeaveRule::Stops,
    )
}

#[test]
fn cover_day_is_monthly_over_30() {
    // R800 a month: 80000 / 30 = 2666.67, so 2667 a day.
    let per_day = pay(80_000, CoveredBy::Another, MONTH_DAYS);
    assert_eq!(per_day, 2_667);
    let rows = [
        evidence(thabo(), corner_bakery(), 9, 10),
        evidence(thabo(), corner_bakery(), 10, 10),
    ];
    let covered = days(&rows, &break_windows());
    assert_eq!(covered.len(), 2);
    // Two days pay twice the daily figure, each rounded on its own.
    assert_eq!(
        per_day * i64::try_from(covered.len()).expect("small"),
        5_334
    );
}

#[test]
fn same_day_two_evidence_rows_pay_once() {
    let rows = [
        evidence(thabo(), corner_bakery(), 9, 9),
        evidence(thabo(), corner_bakery(), 9, 14),
        evidence(thabo(), corner_bakery(), 9, 17),
    ];
    assert_eq!(
        days(&rows, &break_windows()),
        vec![CoverDay {
            who: thabo(),
            business: corner_bakery(),
            day: date(2026, 12, 9),
        }]
    );
}

#[test]
fn a_day_without_evidence_pays_nothing() {
    // Absent 8 to 21 December, evidence on one day only: the other 13 days pay nothing.
    let rows = [evidence(thabo(), corner_bakery(), 12, 10)];
    let covered = days(&rows, &break_windows());
    assert_eq!(covered.len(), 1);
    assert_eq!(covered[0].day, date(2026, 12, 12));
    // No evidence at all is no cover days.
    assert!(days(&[], &break_windows()).is_empty());
}

#[test]
fn success_covers_nobody_is_paid() {
    assert_eq!(pay(80_000, CoveredBy::Success, MONTH_DAYS), 0);
    assert_eq!(pay(0, CoveredBy::Another, MONTH_DAYS), 0);
    // A zero divisor never panics.
    assert_eq!(pay(80_000, CoveredBy::Another, 0), 0);
}

#[test]
fn cover_outside_the_absent_window_is_not_paid() {
    // Evidence on 7 December, the break starts on the 8th.
    let before = [evidence(thabo(), corner_bakery(), 7, 10)];
    assert!(days(&before, &break_windows()).is_empty());
    // The first day back (22 December) is a working day, not a cover day.
    let back = [evidence(thabo(), corner_bakery(), 22, 10)];
    assert!(days(&back, &break_windows()).is_empty());
    // The first and last absent days are covered.
    let edges = [
        evidence(thabo(), corner_bakery(), 8, 10),
        evidence(thabo(), corner_bakery(), 21, 10),
    ];
    assert_eq!(days(&edges, &break_windows()).len(), 2);
    // No absence at all means nothing to cover.
    assert!(days(&edges, &[]).is_empty());
}

#[test]
fn days_are_johannesburg_days() {
    // 00:30 on 8 December in Johannesburg is 22:30 on 7 December UTC: day 8, so it counts.
    let rows = [Evidence {
        who: thabo(),
        business: corner_bakery(),
        at: at(2026, 12, 8, 0, 30),
    }];
    let covered = days(&rows, &break_windows());
    assert_eq!(covered.len(), 1);
    assert_eq!(covered[0].day, date(2026, 12, 8));
    // 23:30 on 7 December in Johannesburg is still the 7th: before the break.
    let late = [Evidence {
        who: thabo(),
        business: corner_bakery(),
        at: at(2026, 12, 7, 23, 30),
    }];
    assert!(days(&late, &break_windows()).is_empty());
}

#[test]
fn one_cover_day_per_person_business_and_day() {
    let rows = [
        evidence(thabo(), corner_bakery(), 9, 10),
        evidence(thabo(), nomsa_beauty(), 9, 10),
        evidence(lerato(), corner_bakery(), 9, 10),
        evidence(thabo(), corner_bakery(), 9, 11),
    ];
    let covered = days(&rows, &break_windows());
    // Three: Thabo on each of two businesses, Lerato on one.
    assert_eq!(covered.len(), 3);
}

#[test]
fn input_order_does_not_change_the_days() {
    let mut rows = vec![
        evidence(thabo(), corner_bakery(), 10, 10),
        evidence(thabo(), corner_bakery(), 9, 10),
        evidence(lerato(), nomsa_beauty(), 15, 10),
        evidence(thabo(), corner_bakery(), 9, 16),
    ];
    let first = days(&rows, &break_windows());
    rows.reverse();
    assert_eq!(days(&rows, &break_windows()), first);
    let mut sorted = first.clone();
    sorted.sort();
    assert_eq!(first, sorted);
}

#[test]
fn a_paused_person_is_covered_until_the_resume() {
    let pause = windows(
        &[
            Event {
                at: at(2026, 12, 10, 9, 0),
                kind: Kind::PauseStart,
            },
            Event {
                at: at(2026, 12, 14, 9, 0),
                kind: Kind::Resume,
            },
        ],
        LeaveRule::Stops,
    );
    let rows = [
        evidence(thabo(), corner_bakery(), 9, 10),
        evidence(thabo(), corner_bakery(), 10, 10),
        evidence(thabo(), corner_bakery(), 13, 10),
        evidence(thabo(), corner_bakery(), 14, 10),
    ];
    let covered: Vec<NaiveDate> = days(&rows, &pause).iter().map(|cover| cover.day).collect();
    assert_eq!(covered, vec![date(2026, 12, 10), date(2026, 12, 13)]);
}

fn december() -> NaiveDate {
    date(2026, 12, 1)
}

#[test]
fn gate_figure_for_corner_bakery_is_333_a_day() {
    // Corner Bakery R100 a month: 10000 / 30 = 333.33, so 333 a day, 666 for two days.
    assert_eq!(pay(10_000, CoveredBy::Another, MONTH_DAYS), 333);
    let bakery = business_pay(
        10_000,
        CoveredBy::Another,
        MONTH_DAYS,
        &[
            cover_day(thabo(), corner_bakery(), 9),
            cover_day(thabo(), corner_bakery(), 10),
        ],
    );
    assert_eq!(bakery, Ok(vec![(thabo(), 666)]));
    // Nomsa Beauty R800 a month: 2667 a day, 5334 for two days.
    let rows = [
        cover_day(thabo(), nomsa_beauty(), 9),
        cover_day(thabo(), nomsa_beauty(), 10),
    ];
    assert_eq!(
        business_pay(80_000, CoveredBy::Another, MONTH_DAYS, &rows),
        Ok(vec![(thabo(), 5_334)])
    );
    assert_eq!(
        business_pay(80_000, CoveredBy::Success, MONTH_DAYS, &rows),
        Ok(vec![(thabo(), 0)])
    );
}

#[test]
fn a_31_day_month_pays_30_cover_days_and_never_more_than_the_monthly() {
    // Paused all of December: every one of its 31 days is absent and covered.
    let pause = windows(
        &[Event {
            at: at(2026, 11, 20, 9, 0),
            kind: Kind::PauseStart,
        }],
        LeaveRule::Stops,
    );
    let rows: Vec<Evidence> = (1..=31)
        .map(|day| evidence(thabo(), nomsa_beauty(), day, 10))
        .collect();
    let covered = days_in_month(&rows, &pause, december(), MONTH_DAYS);
    // The earliest 30 days: 1 to 30 December, not the 31st.
    assert_eq!(covered.len(), 30);
    assert_eq!(
        covered.first().map(|cover| cover.day),
        Some(date(2026, 12, 1))
    );
    assert_eq!(
        covered.last().map(|cover| cover.day),
        Some(date(2026, 12, 30))
    );
    // Thirty days at 2667 would be 80010: the total stops at the monthly amount.
    let paid = business_pay(80_000, CoveredBy::Another, MONTH_DAYS, &covered);
    assert_eq!(paid, Ok(vec![(thabo(), 80_000)]));
    let unrounded = pay(80_000, CoveredBy::Another, MONTH_DAYS) * 30;
    assert_eq!(unrounded, 80_010);
    // And 31 days, had they all counted, would pass it.
    assert!(pay(80_000, CoveredBy::Another, MONTH_DAYS) * 31 > 80_000);
}

#[test]
fn cover_days_beyond_the_absent_days_are_cut_back() {
    // A 14 day break. Two people each cover every day of it: 28 rows for 14 absent days.
    let rows: Vec<Evidence> = (8..=21)
        .flat_map(|day| {
            [
                evidence(thabo(), corner_bakery(), day, 10),
                evidence(lerato(), corner_bakery(), day, 11),
            ]
        })
        .collect();
    assert_eq!(days(&rows, &break_windows()).len(), 28);
    let covered = days_in_month(&rows, &break_windows(), december(), MONTH_DAYS);
    // At most 14 for the business, earliest first: 8 to 14 December, both people.
    assert_eq!(covered.len(), 14);
    assert!(covered.iter().all(|cover| cover.day <= date(2026, 12, 14)));
    assert!(covered
        .iter()
        .all(|cover| cover.business == corner_bakery()));
}

#[test]
fn the_cap_is_per_business() {
    let rows: Vec<Evidence> = (8..=21)
        .flat_map(|day| {
            [
                evidence(thabo(), corner_bakery(), day, 10),
                evidence(thabo(), nomsa_beauty(), day, 10),
            ]
        })
        .collect();
    let covered = days_in_month(&rows, &break_windows(), december(), MONTH_DAYS);
    // 14 each: neither business eats the other's days.
    assert_eq!(covered.len(), 28);
}

#[test]
fn only_the_days_of_the_month_count_and_the_cap_follows_the_month() {
    // 28 December until 5 January: 4 absent days in each month.
    let crossing = windows(
        &[Event {
            at: at(2026, 12, 28, 9, 0),
            kind: Kind::BreakStart {
                until: date(2027, 1, 5),
            },
        }],
        LeaveRule::Stops,
    );
    let mut rows: Vec<Evidence> = (28..=31)
        .map(|day| evidence(thabo(), corner_bakery(), day, 10))
        .collect();
    rows.extend((1..=4).map(|day| Evidence {
        who: thabo(),
        business: corner_bakery(),
        at: at(2027, 1, day, 10, 0),
    }));
    assert_eq!(days(&rows, &crossing).len(), 8);
    let dec = days_in_month(&rows, &crossing, december(), MONTH_DAYS);
    assert_eq!(dec.len(), 4);
    assert!(dec.iter().all(|cover| cover.day.month() == 12));
    let jan = days_in_month(&rows, &crossing, date(2027, 1, 1), MONTH_DAYS);
    assert_eq!(jan.len(), 4);
    assert!(jan.iter().all(|cover| cover.day.month() == 1));
}

#[test]
fn month_cap_does_not_depend_on_input_order() {
    let mut rows: Vec<Evidence> = (8..=21)
        .flat_map(|day| {
            [
                evidence(thabo(), corner_bakery(), day, 10),
                evidence(lerato(), corner_bakery(), day, 11),
            ]
        })
        .collect();
    let first = days_in_month(&rows, &break_windows(), december(), MONTH_DAYS);
    rows.reverse();
    assert_eq!(
        days_in_month(&rows, &break_windows(), december(), MONTH_DAYS),
        first
    );
}

fn cover_day(who: Uuid, business: Uuid, day: u32) -> CoverDay {
    CoverDay {
        who,
        business,
        day: date(2026, 12, day),
    }
}

fn sum(paid: &[(Uuid, i64)]) -> i64 {
    paid.iter().map(|(_, cents)| cents).sum()
}

fn cents_for(paid: &[(Uuid, i64)], who: Uuid) -> Option<i64> {
    paid.iter().find(|(id, _)| *id == who).map(|(_, c)| *c)
}

#[test]
fn two_coverers_with_15_days_each_sum_to_80000() {
    // Thabo 1 to 15 December, Lerato 16 to 30: 2 x 15 x 2667 = 80010, 10 cents over.
    let rows: Vec<CoverDay> = (1..=15)
        .map(|day| cover_day(thabo(), nomsa_beauty(), day))
        .chain((16..=30).map(|day| cover_day(lerato(), nomsa_beauty(), day)))
        .collect();
    let paid = business_pay(80_000, CoveredBy::Another, MONTH_DAYS, &rows).expect("paid");
    assert_eq!(sum(&paid), 80_000);
    // The excess comes off Lerato, whose last cover day (30 December) is the latest.
    assert_eq!(cents_for(&paid, thabo()), Some(40_005));
    assert_eq!(cents_for(&paid, lerato()), Some(39_995));
    // Sorted by person id (Lerato 0x1e4a before Thabo 0x7ab0).
    assert_eq!(paid[0].0, lerato());
    assert_eq!(paid[1].0, thabo());
}

#[test]
fn one_coverer_with_30_days_gets_the_monthly_amount() {
    let rows: Vec<CoverDay> = (1..=30)
        .map(|day| cover_day(thabo(), nomsa_beauty(), day))
        .collect();
    assert_eq!(
        business_pay(80_000, CoveredBy::Another, MONTH_DAYS, &rows),
        Ok(vec![(thabo(), 80_000)])
    );
}

#[test]
fn three_coverers_sum_to_80000_and_the_latest_pays_the_excess() {
    // 10 days each: 3 x 26670 = 80010.
    let third = Uuid::from_u128(0x5150);
    let rows: Vec<CoverDay> = (1..=10)
        .map(|day| cover_day(thabo(), nomsa_beauty(), day))
        .chain((11..=20).map(|day| cover_day(lerato(), nomsa_beauty(), day)))
        .chain((21..=30).map(|day| cover_day(third, nomsa_beauty(), day)))
        .collect();
    let paid = business_pay(80_000, CoveredBy::Another, MONTH_DAYS, &rows).expect("paid");
    assert_eq!(paid.len(), 3);
    assert_eq!(sum(&paid), 80_000);
    assert_eq!(cents_for(&paid, third), Some(26_660));
    assert_eq!(cents_for(&paid, thabo()), Some(26_670));
    assert_eq!(cents_for(&paid, lerato()), Some(26_670));
    // Input order changes nothing.
    let mut shuffled = rows.clone();
    shuffled.reverse();
    assert_eq!(
        business_pay(80_000, CoveredBy::Another, MONTH_DAYS, &shuffled),
        Ok(paid)
    );
}

#[test]
fn a_tie_on_the_last_day_takes_the_excess_off_the_lowest_person_id() {
    // Both cover 1 to 15 December: same last day. Lerato (0x1e4a) has the lower id than
    // Thabo (0x7ab0), so she gives up the 10 cents.
    let rows: Vec<CoverDay> = (1..=15)
        .flat_map(|day| {
            [
                cover_day(thabo(), nomsa_beauty(), day),
                cover_day(lerato(), nomsa_beauty(), day),
            ]
        })
        .collect();
    let paid = business_pay(80_000, CoveredBy::Another, MONTH_DAYS, &rows).expect("paid");
    assert_eq!(sum(&paid), 80_000);
    assert_eq!(paid, vec![(lerato(), 39_995), (thabo(), 40_005)]);
}

#[test]
fn an_excess_bigger_than_one_person_spills_to_the_next_latest() {
    // R0.03 a month over 4 days: 1 cent a day. Five people cover one day each: 5 cents against
    // 3, so 2 cents come off, one from each of the two latest (days 5 and 4).
    let ids: Vec<Uuid> = (1..=5).map(Uuid::from_u128).collect();
    let rows: Vec<CoverDay> = ids
        .iter()
        .zip(1..=5)
        .map(|(who, day)| cover_day(*who, corner_bakery(), day))
        .collect();
    let paid = business_pay(3, CoveredBy::Another, 4, &rows).expect("paid");
    assert_eq!(sum(&paid), 3);
    assert_eq!(
        paid,
        vec![
            (ids[0], 1),
            (ids[1], 1),
            (ids[2], 1),
            (ids[3], 0),
            (ids[4], 0)
        ]
    );
}

#[test]
fn no_cover_days_pay_nobody() {
    assert_eq!(
        business_pay(80_000, CoveredBy::Another, MONTH_DAYS, &[]),
        Ok(vec![])
    );
}

#[test]
fn negative_amounts_are_an_error_and_mixed_businesses_too() {
    let rows = [cover_day(thabo(), nomsa_beauty(), 9)];
    assert_eq!(
        business_pay(-80_000, CoveredBy::Another, MONTH_DAYS, &rows),
        Err(PayError::NegativeAmount)
    );
    let mixed = [
        cover_day(thabo(), nomsa_beauty(), 9),
        cover_day(thabo(), corner_bakery(), 9),
    ];
    assert_eq!(
        business_pay(80_000, CoveredBy::Another, MONTH_DAYS, &mixed),
        Err(PayError::MixedBusinesses)
    );
}
