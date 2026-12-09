//! P4-T01 vectors: cycle bounds, days left, part month, upgrade difference,
//! credit carry-over, next charge, Johannesburg date and post-week label.
//! Numbers are the brief's, except part-month amounts, which follow R47 (one
//! rounding rule, half up to round_to_cents, same as `quote`). Whole cents.

use chrono::{Duration, NaiveDate, TimeZone, Utc};
use ss_billing::{
    apply_credit, cycle_containing, days_left, johannesburg_date, next_charge_on, part_month_cents,
    post_week_label, quote, upgrade_part_month_cents, BillingError, BillingRules, Item, YearMonth,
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

// R47: one rounding rule for every part-month amount: half up to
// round_to_cents (100 today), the same as every line of `quote`.
#[test]
fn part_month_rounds_half_up_to_the_whole_rand() {
    let r = rules();
    assert_eq!(part_month_cents(&r, 50_000, 18), Ok(30_000));
    assert_eq!(part_month_cents(&r, 30_000, 18), Ok(18_000));
    assert_eq!(part_month_cents(&r, 50_000, 21), Ok(35_000));
    assert_eq!(part_month_cents(&r, 50_000, 29), Ok(48_300));
    assert_eq!(part_month_cents(&r, 50_000, 1), Ok(1_700));
    // R500 for 22 of 30 days is the Revenue board's R367.
    assert_eq!(part_month_cents(&r, 50_000, 22), Ok(36_700));
}

#[test]
fn part_month_follows_the_rounding_setting() {
    // With round_to_cents = 1 the same inputs are exact cents, half up.
    let exact = BillingRules::new(25, 30, 1, 1).expect("valid rules");
    assert_eq!(part_month_cents(&exact, 50_000, 29), Ok(48_333));
    assert_eq!(part_month_cents(&exact, 50_000, 1), Ok(1_667));
    assert_eq!(part_month_cents(&exact, 1, 15), Ok(1));
}

#[test]
fn part_month_edges() {
    let r = rules();
    // A whole month (or more) is the exact monthly price, R45.
    assert_eq!(part_month_cents(&r, 50_000, 30), Ok(50_000));
    assert_eq!(part_month_cents(&r, 50_001, 30), Ok(50_001));
    assert_eq!(part_month_cents(&r, 50_000, 31), Ok(50_000));
    assert_eq!(part_month_cents(&r, 50_000, 0), Ok(0));
    assert!(part_month_cents(&r, i64::MAX, 29).is_ok());
    assert_eq!(
        part_month_cents(&r, -1, 5),
        Err(BillingError::NegativePrice)
    );
}

#[test]
fn part_month_is_the_quote_line_for_every_day_count() {
    let r = rules();
    // 25 Dec 2026 minus (days - 1) is a date with exactly `days` left, 1 to 30.
    for price in [10_000, 29_900, 50_000, 99_900, 150_000, 1] {
        for days in 1..=30_u32 {
            let on = d(2026, 12, 25) - Duration::days(i64::from(days) - 1);
            assert_eq!(days_left(&r, on), days);
            let q = quote(&r, &[Item::new("plan", price)], on).expect("quote");
            assert_eq!(
                part_month_cents(&r, price, days),
                Ok(q.lines[0].cents),
                "price {price}, {days} days"
            );
        }
    }
}

#[test]
fn upgrade_charges_only_the_difference() {
    // R500 to R1,500 on 8 Dec (18 days): 90,000 - 30,000.
    assert_eq!(
        upgrade_part_month_cents(&rules(), 50_000, 150_000, d(2026, 12, 8)),
        Ok(60_000)
    );
    // On 4 Dec (22 days): the new client price 110,000 minus the 36,700 already paid.
    assert_eq!(
        upgrade_part_month_cents(&rules(), 50_000, 150_000, d(2026, 12, 4)),
        Ok(110_000 - 36_700)
    );
    assert_eq!(
        upgrade_part_month_cents(&rules(), 50_000, 150_000, d(2026, 12, 4)),
        Ok(73_300)
    );
    // The 26th: a full month of the difference.
    assert_eq!(
        upgrade_part_month_cents(&rules(), 50_000, 150_000, d(2026, 12, 26)),
        Ok(100_000)
    );
}

#[test]
fn upgrade_is_new_client_part_month_minus_old_for_every_day_count() {
    let r = rules();
    let prices = [10_000, 29_900, 50_000, 99_900, 150_000, 250_000];
    for (i, &from) in prices.iter().enumerate() {
        for &to in &prices[i + 1..] {
            for days in 1..=30_u32 {
                let on = d(2026, 12, 25) - Duration::days(i64::from(days) - 1);
                let new_part = part_month_cents(&r, to, days).unwrap();
                let old_part = part_month_cents(&r, from, days).unwrap();
                assert_eq!(
                    upgrade_part_month_cents(&r, from, to, on),
                    Ok(new_part - old_part),
                    "{from} to {to}, {days} days"
                );
            }
        }
    }
}

#[test]
fn a_downgrade_or_same_price_is_an_error_not_free() {
    let on = d(2026, 12, 8);
    assert_eq!(
        upgrade_part_month_cents(&rules(), 150_000, 50_000, on),
        Err(BillingError::NotAnUpgrade)
    );
    assert_eq!(
        upgrade_part_month_cents(&rules(), 50_000, 50_000, on),
        Err(BillingError::NotAnUpgrade)
    );
    assert_eq!(
        upgrade_part_month_cents(&rules(), -1, 50_000, on),
        Err(BillingError::NegativePrice)
    );
}

#[test]
fn upgrade_at_the_calendar_edge_is_an_error_not_a_panic() {
    assert_eq!(
        upgrade_part_month_cents(&rules(), 50_000, 150_000, NaiveDate::MAX),
        Err(BillingError::DateOutOfRange)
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
