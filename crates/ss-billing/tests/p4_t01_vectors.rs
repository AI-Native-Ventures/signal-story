//! P4-T01 vectors: cycle bounds, days left, part month, upgrade difference,
//! credit carry-over, next charge, Johannesburg date and post-week label.
//! Every number is the brief's, used verbatim. Amounts are whole cents.

use chrono::{NaiveDate, TimeZone, Utc};
use ss_billing::{
    apply_credit, cycle_containing, days_left, johannesburg_date, next_charge_on, part_month_cents,
    post_week_label, upgrade_part_month_cents, BillingError, BillingRules, YearMonth,
};

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).expect("valid test date")
}

fn rules() -> BillingRules {
    BillingRules::standard()
}

#[test]
fn cycle_bounds_around_the_25th() {
    let c = cycle_containing(&rules(), d(2026, 12, 8));
    assert_eq!((c.start, c.end), (d(2026, 11, 26), d(2026, 12, 25)));
    let c = cycle_containing(&rules(), d(2026, 12, 25));
    assert_eq!((c.start, c.end), (d(2026, 11, 26), d(2026, 12, 25)));
    let c = cycle_containing(&rules(), d(2026, 12, 26));
    assert_eq!((c.start, c.end), (d(2026, 12, 26), d(2027, 1, 25)));
    let c = cycle_containing(&rules(), d(2027, 2, 10));
    assert_eq!((c.start, c.end), (d(2027, 1, 26), d(2027, 2, 25)));
}

#[test]
fn days_left_counts_today_and_the_25th() {
    assert_eq!(days_left(&rules(), d(2026, 12, 8)), 18);
    assert_eq!(days_left(&rules(), d(2026, 12, 25)), 1);
    // 26 Dec to 25 Jan is really 31 days, capped at the divisor.
    assert_eq!(days_left(&rules(), d(2026, 12, 26)), 30);
}

#[test]
fn days_left_follows_the_rules_not_a_fixed_25_and_30() {
    let r = BillingRules::new(10, 28, 100, 1).expect("valid rules");
    // 10 Dec is the cycle day itself: one day left.
    assert_eq!(days_left(&r, d(2026, 12, 10)), 1);
    // 11 Dec to 10 Jan is 31 days, capped at 28.
    assert_eq!(days_left(&r, d(2026, 12, 11)), 28);
    assert_eq!(days_left(&r, d(2026, 12, 20)), 22);
}

#[test]
fn part_month_is_integer_cents_half_up() {
    assert_eq!(part_month_cents(50_000, 18, 30), Ok(30_000));
    assert_eq!(part_month_cents(30_000, 18, 30), Ok(18_000));
    assert_eq!(part_month_cents(50_000, 21, 30), Ok(35_000));
    assert_eq!(part_month_cents(50_000, 29, 30), Ok(48_333));
    assert_eq!(part_month_cents(50_000, 1, 30), Ok(1_667));
}

#[test]
fn part_month_edges() {
    // Exactly half a cent rounds up: 1 cent x 15 / 30 = 0.5.
    assert_eq!(part_month_cents(1, 15, 30), Ok(1));
    // A whole month (or more) is the exact monthly price, R45.
    assert_eq!(part_month_cents(50_000, 30, 30), Ok(50_000));
    assert_eq!(part_month_cents(50_000, 31, 30), Ok(50_000));
    assert_eq!(part_month_cents(50_000, 0, 30), Ok(0));
    assert!(part_month_cents(i64::MAX, 29, 30).is_ok());
    assert_eq!(
        part_month_cents(50_000, 5, 0),
        Err(BillingError::InvalidRules("divisor must be at least 1"))
    );
    assert_eq!(
        part_month_cents(-1, 5, 30),
        Err(BillingError::NegativePrice)
    );
}

#[test]
fn upgrade_charges_only_the_difference() {
    // R500 to R1,500 on 8 Dec: 18 of 30 days of the R1,000 difference.
    assert_eq!(
        upgrade_part_month_cents(&rules(), 50_000, 150_000, d(2026, 12, 8)),
        Ok(60_000)
    );
    // The 26th: a full month of the difference.
    assert_eq!(
        upgrade_part_month_cents(&rules(), 50_000, 150_000, d(2026, 12, 26)),
        Ok(100_000)
    );
    // Same price or a downgrade charges nothing now.
    assert_eq!(
        upgrade_part_month_cents(&rules(), 150_000, 50_000, d(2026, 12, 8)),
        Ok(0)
    );
    assert_eq!(
        upgrade_part_month_cents(&rules(), 50_000, 50_000, d(2026, 12, 8)),
        Ok(0)
    );
}

#[test]
fn credit_comes_off_and_extra_carries_over() {
    assert_eq!(apply_credit(50_000, 15_000), Ok((35_000, 0)));
    assert_eq!(apply_credit(50_000, 60_000), Ok((0, 10_000)));
    assert_eq!(apply_credit(50_000, 50_000), Ok((0, 0)));
    assert_eq!(apply_credit(0, 5_000), Ok((0, 5_000)));
    assert_eq!(apply_credit(50_000, 0), Ok((50_000, 0)));
    assert_eq!(apply_credit(-1, 0), Err(BillingError::NegativeDue));
    assert!(matches!(
        apply_credit(1, -1),
        Err(BillingError::NegativeCredit { .. })
    ));
}

#[test]
fn next_charge_is_the_25th_of_the_next_month() {
    assert_eq!(next_charge_on(&rules(), d(2026, 12, 25)), d(2027, 1, 25));
}

#[test]
fn johannesburg_date_rolls_at_22_00_utc() {
    let before = Utc.with_ymd_and_hms(2026, 12, 24, 21, 59, 59).unwrap();
    let after = Utc.with_ymd_and_hms(2026, 12, 24, 22, 0, 0).unwrap();
    assert_eq!(johannesburg_date(before), d(2026, 12, 24));
    assert_eq!(johannesburg_date(after), d(2026, 12, 25));
}

#[test]
fn a_week_belongs_to_the_month_of_its_thursday() {
    let dec = YearMonth {
        year: 2026,
        month: 12,
    };
    let jan = YearMonth {
        year: 2027,
        month: 1,
    };
    assert_eq!(post_week_label(d(2026, 11, 30)), (dec, 1));
    assert_eq!(post_week_label(d(2026, 12, 7)), (dec, 2));
    assert_eq!(post_week_label(d(2026, 12, 28)), (dec, 5));
    assert_eq!(post_week_label(d(2027, 1, 4)), (jan, 1));
}

#[test]
fn any_day_of_a_week_gives_the_same_label() {
    let dec = YearMonth {
        year: 2026,
        month: 12,
    };
    for day in 7..=13 {
        assert_eq!(post_week_label(d(2026, 12, day)), (dec, 2));
    }
    // Sunday 3 Jan 2027 is still in the week of Thursday 31 Dec.
    assert_eq!(post_week_label(d(2027, 1, 3)), (dec, 5));
}
