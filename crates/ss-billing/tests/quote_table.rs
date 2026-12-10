//! Money tests for ss-billing. Amounts are whole cents. Every expected number
//! below was worked out by hand (and, where the brief names one, matches the
//! boards: R367 for 22 days of R500, R1,400 for 21 days of R2,000, R517 on the 25th).

use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use proptest::prelude::*;
use ss_billing::{
    apply_credits, credit_note_number, cycle_containing, invoice_number, johannesburg_date,
    next_charge_on, quote, round_half_up, try_credit_note_number, try_invoice_number, BillingError,
    BillingRules, Credit, Item, LineKind,
};

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).expect("valid test date")
}

fn rules() -> BillingRules {
    BillingRules::standard()
}

fn plan() -> Vec<Item> {
    vec![Item::new("plan_500", 50_000)]
}

// ---------------------------------------------------------------- quote table

#[test]
fn quote_table_exact() {
    struct Case {
        joined: NaiveDate,
        items: Vec<Item>,
        days_left: u32,
        total: i64,
        lines: Vec<i64>,
        to: NaiveDate,
        billing: NaiveDate,
        covers_next: bool,
        worked_out: &'static str,
    }
    let plan_1500_and_posting = vec![
        Item::new("plan_1500", 150_000),
        Item::new("posting_500", 50_000),
    ];
    let cases = vec![
        // Revenue board: 18 of 30 days of R500 is R300.
        Case {
            joined: d(2026, 12, 8),
            items: plan(),
            days_left: 18,
            total: 30_000,
            lines: vec![30_000],
            to: d(2026, 12, 25),
            billing: d(2026, 12, 25),
            covers_next: false,
            worked_out: "18 of 30 days",
        },
        // 22 days: 366.67 rounds to R367.
        Case {
            joined: d(2026, 12, 4),
            items: plan(),
            days_left: 22,
            total: 36_700,
            lines: vec![36_700],
            to: d(2026, 12, 25),
            billing: d(2026, 12, 25),
            covers_next: false,
            worked_out: "22 of 30 days",
        },
        // 21 days: R1,050 + R350 = R1,400, rounded per line.
        Case {
            joined: d(2026, 12, 5),
            items: plan_1500_and_posting,
            days_left: 21,
            total: 140_000,
            lines: vec![105_000, 35_000],
            to: d(2026, 12, 25),
            billing: d(2026, 12, 25),
            covers_next: false,
            worked_out: "21 of 30 days",
        },
        // 24th: 2 days, 33.33 rounds to R33.
        Case {
            joined: d(2026, 12, 24),
            items: plan(),
            days_left: 2,
            total: 3_300,
            lines: vec![3_300],
            to: d(2026, 12, 25),
            billing: d(2026, 12, 25),
            covers_next: false,
            worked_out: "2 of 30 days",
        },
        // 25th: one day (R17) plus the whole next cycle (R500) is one charge, R517.
        Case {
            joined: d(2026, 12, 25),
            items: plan(),
            days_left: 1,
            total: 51_700,
            lines: vec![1_700, 50_000],
            to: d(2027, 1, 25),
            billing: d(2027, 1, 25),
            covers_next: true,
            worked_out: "1 of 30 days, plus the next full month",
        },
        // 26th: 31 raw days, capped to 30, a full month.
        Case {
            joined: d(2026, 12, 26),
            items: plan(),
            days_left: 30,
            total: 50_000,
            lines: vec![50_000],
            to: d(2027, 1, 25),
            billing: d(2027, 1, 25),
            covers_next: false,
            worked_out: "30 of 30 days",
        },
        // February: 26 Feb to 25 Mar 2027 is only 28 days, 466.67 rounds to R467.
        Case {
            joined: d(2027, 2, 26),
            items: plan(),
            days_left: 28,
            total: 46_700,
            lines: vec![46_700],
            to: d(2027, 3, 25),
            billing: d(2027, 3, 25),
            covers_next: false,
            worked_out: "28 of 30 days",
        },
    ];

    for c in cases {
        let q = quote(&rules(), &c.items, c.joined).expect("quote");
        let ctx = format!("join {}", c.joined);
        assert_eq!(q.days_left, c.days_left, "{ctx} days_left");
        assert_eq!(q.of_days, 30, "{ctx} of_days");
        assert_eq!(q.total_cents, c.total, "{ctx} total");
        assert_eq!(
            q.lines.iter().map(|l| l.cents).collect::<Vec<_>>(),
            c.lines,
            "{ctx} lines"
        );
        assert_eq!(
            q.lines.iter().map(|l| l.cents).sum::<i64>(),
            q.total_cents,
            "{ctx} lines sum to total"
        );
        assert_eq!(q.from, c.joined, "{ctx} from");
        assert_eq!(q.to, c.to, "{ctx} to");
        assert_eq!(q.billing_date, c.billing, "{ctx} billing_date");
        assert_eq!(
            q.covers_next_cycle, c.covers_next,
            "{ctx} covers_next_cycle"
        );
        assert_eq!(q.worked_out, c.worked_out, "{ctx} worked_out");
        let monthly: i64 = c.items.iter().map(|i| i.monthly_cents).sum();
        assert_eq!(q.recurring_cents, monthly, "{ctx} recurring");
    }
}

#[test]
fn merged_quote_lines_are_part_month_then_full_month() {
    let q = quote(&rules(), &plan(), d(2026, 12, 25)).expect("quote");
    assert_eq!(q.lines.len(), 2);
    assert_eq!(q.lines[0].kind, LineKind::PartMonth);
    assert_eq!(q.lines[0].days, 1);
    assert_eq!(q.lines[1].kind, LineKind::FullMonth);
    assert_eq!(q.lines[1].days, 30);
    assert_eq!(q.lines[1].cents, 50_000);
}

#[test]
fn merge_only_on_the_threshold_day_or_below() {
    // The 24th has 2 days left: above the threshold of 1, so no merge.
    assert!(
        !quote(&rules(), &plan(), d(2026, 12, 24))
            .unwrap()
            .covers_next_cycle
    );
    // With the threshold at 2, the 24th merges too.
    let wide = BillingRules::new(25, 30, 100, 2).unwrap();
    let q = quote(&wide, &plan(), d(2026, 12, 24)).unwrap();
    assert!(q.covers_next_cycle);
    assert_eq!(q.total_cents, 3_300 + 50_000);
    // With the threshold at 0, the 25th (1 day left) does not merge.
    let never = BillingRules::new(25, 30, 100, 0).unwrap();
    let q = quote(&never, &plan(), d(2026, 12, 25)).unwrap();
    assert!(!q.covers_next_cycle);
    assert_eq!(q.total_cents, 1_700);
    assert_eq!(q.billing_date, d(2026, 12, 25));
}

#[test]
fn month_end_lengths_28_29_30_31() {
    // (join on the 26th, cycle length, days charged, total for R500)
    let cases = [
        (d(2027, 2, 26), 28, 28, 46_700),  // 28 day cycle (Feb 2027): 466.67
        (d(2028, 2, 26), 29, 29, 48_300),  // 29 day cycle (leap Feb 2028): 483.33
        (d(2026, 12, 26), 31, 30, 50_000), // Dec 26 to Jan 25 is 31 days, capped to 30
        (d(2026, 11, 26), 30, 30, 50_000), // Nov 26 to Dec 25 is 30 days
        (d(2026, 3, 26), 31, 30, 50_000),  // Mar 26 to Apr 25 is 31 days
        (d(2026, 4, 26), 30, 30, 50_000),  // Apr 26 to May 25 is 30 days
    ];
    for (join, cycle_len, days, total) in cases {
        let c = cycle_containing(&rules(), join);
        assert_eq!(c.start, join, "cycle starts on the 26th");
        assert_eq!(c.days(), cycle_len, "cycle length for {join}");
        let q = quote(&rules(), &plan(), join).unwrap();
        assert_eq!(q.days_left, days, "days for {join}");
        assert_eq!(q.total_cents, total, "total for {join}");
    }
}

#[test]
fn the_26th_and_27th_both_pay_a_full_month_in_a_31_day_cycle() {
    // Documented consequence of the cap: 31 and 30 raw days both pay 30 of 30.
    let a = quote(&rules(), &plan(), d(2026, 12, 26)).unwrap();
    let b = quote(&rules(), &plan(), d(2026, 12, 27)).unwrap();
    assert_eq!(a.total_cents, 50_000);
    assert_eq!(b.total_cents, 50_000);
    let c = quote(&rules(), &plan(), d(2026, 12, 28)).unwrap();
    assert_eq!(c.days_left, 29);
    assert_eq!(c.total_cents, 48_300);
}

#[test]
fn joining_across_new_year_and_leap_day() {
    let q = quote(&rules(), &plan(), d(2026, 12, 31)).unwrap();
    assert_eq!(q.days_left, 26); // 31 Dec + 25 days of January
    assert_eq!(q.billing_date, d(2027, 1, 25));
    assert_eq!(q.total_cents, 43_300); // 433.33 -> R433

    // 29 Feb 2028 is a real day: cycle 26 Feb to 25 Mar, 26 days left.
    let q = quote(&rules(), &plan(), d(2028, 2, 29)).unwrap();
    assert_eq!(q.days_left, 26); // 29 Feb, 1 to 25 Mar = 1 + 25
    assert_eq!(q.billing_date, d(2028, 3, 25));
    assert_eq!(q.total_cents, 43_300); // 433.33 -> R433
}

#[test]
fn rounding_helper_halves_go_up() {
    assert_eq!(round_half_up(1050, 100), 1100);
    assert_eq!(round_half_up(1049, 100), 1000);
    assert_eq!(round_half_up(1000, 100), 1000);
    assert_eq!(round_half_up(0, 100), 0);
    assert_eq!(round_half_up(50, 100), 100);
    assert_eq!(round_half_up(49, 100), 0);
    // Halves go toward positive infinity, also for negatives.
    assert_eq!(round_half_up(-50, 100), 0);
    assert_eq!(round_half_up(-51, 100), -100);
    // Step of 1 leaves the value alone.
    assert_eq!(round_half_up(1234, 1), 1234);
}

#[test]
fn half_cent_rounding_inside_a_quote() {
    // Step of R10 (1000 cents). R30 a month: 6 days is 600, 5 days is exactly 500
    // (half a step, goes up), 4 days is 400.
    let r = BillingRules::new(25, 30, 1000, 1).unwrap();
    let items = vec![Item::new("x", 3_000)];
    let q = quote(&r, &items, d(2026, 12, 20)).unwrap(); // 6 days left: 3000*6/30 = 600
    assert_eq!(q.days_left, 6);
    assert_eq!(q.total_cents, 1_000, "600 of step 1000 rounds up");
    let q = quote(&r, &items, d(2026, 12, 21)).unwrap(); // 5 days: 500, the exact half
    assert_eq!(q.days_left, 5);
    assert_eq!(q.total_cents, 1_000, "exact half goes up");
    let q = quote(&r, &items, d(2026, 12, 22)).unwrap(); // 4 days: 400
    assert_eq!(q.total_cents, 0, "400 of step 1000 rounds down");
}

#[test]
fn every_join_date_in_2026_and_2027_is_whole_rand_and_bounded() {
    let plans = [50_000_i64, 150_000];
    let mut day = d(2026, 1, 1);
    let end = d(2027, 12, 31);
    let mut checked = 0;
    while day <= end {
        for full in plans {
            let items = vec![Item::new("p", full)];
            let q = quote(&rules(), &items, day).unwrap();
            assert_eq!(q.total_cents % 100, 0, "{day} {full} whole rand");
            assert!(q.total_cents >= 500, "{day} {full} at least R5");
            // Stronger: never less than one day's share, rounded.
            assert!(
                q.total_cents >= round_half_up(full / 30, 100),
                "{day} {full}"
            );
            assert!(q.total_cents <= 2 * full, "{day} {full} at most two months");
            assert!(q.days_left >= 1 && q.days_left <= 30, "{day} days_left");
            assert_eq!(
                q.billing_date, q.to,
                "{day} billing date is the end of cover"
            );
            assert_eq!(q.billing_date.day(), 25, "{day} billed on the 25th");
            checked += 1;
        }
        day = day.succ_opt().unwrap();
    }
    assert_eq!(checked, 730 * 2);
}

#[test]
fn quote_refuses_bad_input() {
    assert_eq!(
        quote(&rules(), &[], d(2026, 12, 8)),
        Err(BillingError::NoItems)
    );
    let neg = vec![Item::new("bad", -1)];
    assert_eq!(
        quote(&rules(), &neg, d(2026, 12, 8)),
        Err(BillingError::NegativeItemPrice { code: "bad".into() })
    );
    let huge = vec![Item::new("huge", i64::MAX), Item::new("huge2", i64::MAX)];
    assert_eq!(
        quote(&rules(), &huge, d(2026, 12, 8)),
        Err(BillingError::Overflow)
    );
    // Zero price lines are allowed and cost nothing.
    let free = vec![Item::new("free", 0), Item::new("plan", 50_000)];
    assert_eq!(
        quote(&rules(), &free, d(2026, 12, 8)).unwrap().total_cents,
        30_000
    );
}

#[test]
fn rules_refuse_nonsense() {
    assert!(BillingRules::new(0, 30, 100, 1).is_err());
    assert!(BillingRules::new(29, 30, 100, 1).is_err());
    assert!(BillingRules::new(25, 0, 100, 1).is_err());
    assert!(BillingRules::new(25, 30, 0, 1).is_err());
    assert!(BillingRules::new(25, 30, -100, 1).is_err());
    assert!(BillingRules::new(28, 30, 1, 0).is_ok());
    assert_eq!(BillingRules::default(), BillingRules::standard());
}

// -------------------------------------------------------------------- cycles

#[test]
fn cycle_containing_is_26th_to_25th() {
    let c = cycle_containing(&rules(), d(2026, 12, 8));
    assert_eq!((c.start, c.end), (d(2026, 11, 26), d(2026, 12, 25)));
    // The 25th itself is the last day of its cycle.
    let c = cycle_containing(&rules(), d(2026, 12, 25));
    assert_eq!((c.start, c.end), (d(2026, 11, 26), d(2026, 12, 25)));
    // The 26th starts the next one.
    let c = cycle_containing(&rules(), d(2026, 12, 26));
    assert_eq!((c.start, c.end), (d(2026, 12, 26), d(2027, 1, 25)));
    // January starts in December.
    let c = cycle_containing(&rules(), d(2027, 1, 3));
    assert_eq!((c.start, c.end), (d(2026, 12, 26), d(2027, 1, 25)));
    // Leap year.
    let c = cycle_containing(&rules(), d(2028, 2, 29));
    assert_eq!((c.start, c.end), (d(2028, 2, 26), d(2028, 3, 25)));
    assert_eq!(c.days(), 29);
    // Non-leap February cycle is 28 days.
    let c = cycle_containing(&rules(), d(2027, 3, 1));
    assert_eq!((c.start, c.end), (d(2027, 2, 26), d(2027, 3, 25)));
    assert_eq!(c.days(), 28);
}

#[test]
fn next_charge_is_the_next_25th_strictly_after() {
    assert_eq!(next_charge_on(&rules(), d(2026, 12, 8)), d(2026, 12, 25));
    assert_eq!(next_charge_on(&rules(), d(2026, 12, 24)), d(2026, 12, 25));
    assert_eq!(next_charge_on(&rules(), d(2026, 12, 25)), d(2027, 1, 25));
    assert_eq!(next_charge_on(&rules(), d(2026, 12, 26)), d(2027, 1, 25));
    assert_eq!(next_charge_on(&rules(), d(2027, 12, 31)), d(2028, 1, 25));
    assert_eq!(next_charge_on(&rules(), d(2028, 2, 25)), d(2028, 3, 25));
}

#[test]
fn cycles_tile_the_calendar_with_no_gap_or_overlap() {
    let mut day = d(2026, 1, 1);
    let end = d(2029, 12, 31);
    while day <= end {
        let c = cycle_containing(&rules(), day);
        assert!(c.start <= day && day <= c.end, "{day} inside its cycle");
        assert!((28..=31).contains(&c.days()), "{day} cycle length");
        let next = cycle_containing(&rules(), c.end.succ_opt().unwrap());
        assert_eq!(
            next.start,
            c.end.succ_opt().unwrap(),
            "{day} next starts the day after"
        );
        assert_eq!(
            next_charge_on(&rules(), day),
            if day == c.end { next.end } else { c.end }
        );
        day = day.succ_opt().unwrap();
    }
}

#[test]
fn other_cycle_days_work() {
    let r = BillingRules::new(1, 30, 100, 1).unwrap();
    let c = cycle_containing(&r, d(2026, 12, 8));
    assert_eq!((c.start, c.end), (d(2026, 12, 2), d(2027, 1, 1)));
    let r = BillingRules::new(28, 30, 100, 1).unwrap();
    let c = cycle_containing(&r, d(2027, 3, 1));
    assert_eq!((c.start, c.end), (d(2027, 3, 1), d(2027, 3, 28)));
}

#[test]
fn quote_at_the_calendar_edge_is_an_error_not_a_panic() {
    assert_eq!(
        quote(&rules(), &plan(), NaiveDate::MAX),
        Err(BillingError::DateOutOfRange)
    );
    assert_eq!(
        quote(&rules(), &plan(), NaiveDate::MIN),
        Err(BillingError::DateOutOfRange)
    );
}

// The edge of chrono's calendar is unreachable with real dates. The cycle
// functions panic there rather than return a fake cycle or a date that is not
// after `after` (a Phase 4 loop on them would never advance).

#[test]
#[should_panic(expected = "edge of the calendar")]
fn cycle_containing_panics_at_the_chrono_maximum() {
    let _ = cycle_containing(&rules(), NaiveDate::MAX);
}

#[test]
#[should_panic(expected = "edge of the calendar")]
fn cycle_containing_panics_at_the_chrono_minimum() {
    let _ = cycle_containing(&rules(), NaiveDate::MIN);
}

#[test]
#[should_panic(expected = "edge of the calendar")]
fn next_charge_on_panics_at_the_chrono_maximum() {
    let _ = next_charge_on(&rules(), NaiveDate::MAX);
}

#[test]
#[should_panic(expected = "edge of the calendar")]
fn next_charge_on_panics_at_the_chrono_minimum() {
    // The cycle of the day after MIN starts a month before the calendar begins.
    let _ = next_charge_on(&rules(), NaiveDate::MIN);
}

#[test]
fn next_charge_is_always_after_and_a_loop_on_it_terminates() {
    // The guarantee Phase 4 relies on, up to the last day the functions accept.
    let mut day = d(2026, 12, 8);
    let mut steps = 0;
    while day < d(2030, 1, 1) {
        let next = next_charge_on(&rules(), day);
        assert!(next > day, "{day} -> {next}");
        day = next;
        steps += 1;
        assert!(steps < 100, "loop did not advance");
    }
    // 25 Dec 2026 up to and including 25 Jan 2030 is 38 charges.
    assert_eq!(steps, 38);
    // Near the end of the calendar the guarantee still holds.
    let near_end = NaiveDate::MAX - chrono::Duration::days(60);
    assert!(next_charge_on(&rules(), near_end) > near_end);
}

#[test]
fn a_full_month_is_the_exact_monthly_price_never_rounded() {
    // R45: a client never pays two amounts for the same full month.
    // A price that is not whole rand: R499.50 a month.
    let items = vec![Item::new("odd", 49_950)];
    // 26th join: a full month, exactly 49950, equal to the recurring price.
    let q = quote(&rules(), &items, d(2026, 12, 26)).unwrap();
    assert_eq!(q.lines[0].kind, LineKind::FullMonth);
    assert_eq!(q.lines[0].cents, 49_950);
    assert_eq!(q.total_cents, 49_950);
    assert_eq!(q.total_cents, q.recurring_cents);
    // 25th join: 1 day (49950/30 = 1665 rounds to 1700) plus the exact full month.
    let q = quote(&rules(), &items, d(2026, 12, 25)).unwrap();
    assert_eq!(q.lines[0].kind, LineKind::PartMonth);
    assert_eq!(q.lines[0].cents, 1_700);
    assert_eq!(q.lines[1].kind, LineKind::FullMonth);
    assert_eq!(q.lines[1].cents, 49_950);
    assert_eq!(q.lines[1].cents, q.recurring_cents);
    assert_eq!(q.total_cents, 51_650);
    // Part-month lines at R499.50 still round half up to the rand (R1).
    let q = quote(&rules(), &items, d(2026, 12, 24)).unwrap(); // 2 days: 3330
    assert_eq!(q.total_cents, 3_300);
    let q = quote(&rules(), &items, d(2026, 12, 8)).unwrap(); // 18 days: 29970
    assert_eq!(q.total_cents, 30_000);
    let q = quote(&rules(), &items, d(2026, 12, 4)).unwrap(); // 22 days: 36630
    assert_eq!(q.total_cents, 36_600);
}

#[test]
fn worked_out_texts_share_one_template() {
    let normal = quote(&rules(), &plan(), d(2026, 12, 8)).unwrap();
    let merged = quote(&rules(), &plan(), d(2026, 12, 25)).unwrap();
    assert_eq!(normal.worked_out, "18 of 30 days");
    assert!(merged
        .worked_out
        .starts_with(&format!("{} of {} days", merged.days_left, merged.of_days)));
    assert_eq!(merged.worked_out, "1 of 30 days, plus the next full month");
}

// ------------------------------------------------------------------- credits

fn credit(id: &str, cents: i64) -> Credit {
    Credit::new(id, cents)
}

#[test]
fn credits_oldest_first_example() {
    let a = apply_credits(50_000, &[credit("a", 15_000), credit("b", 45_000)]).unwrap();
    assert_eq!(a.charged_cents, 0);
    assert_eq!(a.credit_used_cents, 50_000);
    assert_eq!(a.uses.len(), 2);
    assert_eq!(
        (
            a.uses[0].id.as_str(),
            a.uses[0].used_cents,
            a.uses[0].left_cents
        ),
        ("a", 15_000, 0)
    );
    assert_eq!(
        (
            a.uses[1].id.as_str(),
            a.uses[1].used_cents,
            a.uses[1].left_cents
        ),
        ("b", 35_000, 10_000)
    );
}

#[test]
fn credits_smaller_than_due_leave_a_charge() {
    let a = apply_credits(50_000, &[credit("a", 15_000)]).unwrap();
    assert_eq!(a.charged_cents, 35_000);
    assert_eq!(a.credit_used_cents, 15_000);
    assert_eq!(a.uses.len(), 1);
    assert_eq!(a.uses[0].left_cents, 0);
}

#[test]
fn credits_edge_cases() {
    // No credits.
    let a = apply_credits(50_000, &[]).unwrap();
    assert_eq!(
        (a.charged_cents, a.credit_used_cents, a.uses.len()),
        (50_000, 0, 0)
    );
    // Nothing due: no credit is touched.
    let a = apply_credits(0, &[credit("a", 100)]).unwrap();
    assert_eq!(
        (a.charged_cents, a.credit_used_cents, a.uses.len()),
        (0, 0, 0)
    );
    // Exact match.
    let a = apply_credits(100, &[credit("a", 100)]).unwrap();
    assert_eq!(a.charged_cents, 0);
    assert_eq!(a.uses[0].left_cents, 0);
    // A zero credit is skipped, a later one is used.
    let a = apply_credits(100, &[credit("z", 0), credit("a", 60)]).unwrap();
    assert_eq!(a.charged_cents, 40);
    assert_eq!(a.uses.len(), 1);
    assert_eq!(a.uses[0].id, "a");
    // A credit larger than i64 headroom cannot overflow.
    let a = apply_credits(i64::MAX, &[credit("a", i64::MAX), credit("b", i64::MAX)]).unwrap();
    assert_eq!(a.charged_cents, 0);
    assert_eq!(a.uses.len(), 1);
    assert_eq!(a.uses[0].left_cents, 0);
}

#[test]
fn negative_credit_and_negative_due_are_rejected() {
    assert_eq!(
        apply_credits(50_000, &[credit("ok", 100), credit("bad", -1)]),
        Err(BillingError::NegativeCredit { id: "bad".into() })
    );
    // Rejected even when it would not have been reached.
    assert_eq!(
        apply_credits(0, &[credit("bad", -1)]),
        Err(BillingError::NegativeCredit { id: "bad".into() })
    );
    assert_eq!(apply_credits(-1, &[]), Err(BillingError::NegativeDue));
}

proptest! {
    #[test]
    fn credits_never_push_below_zero(
        due in 0_i64..2_000_000_000,
        raw in proptest::collection::vec(0_i64..2_000_000_000, 0..8),
    ) {
        let credits: Vec<Credit> = raw.iter().enumerate()
            .map(|(i, c)| Credit::new(format!("c{i}"), *c)).collect();
        let a = apply_credits(due, &credits).unwrap();
        prop_assert!(a.charged_cents >= 0);
        prop_assert_eq!(a.charged_cents + a.credit_used_cents, due);
        let total: i64 = raw.iter().sum();
        prop_assert_eq!(a.credit_used_cents, due.min(total));
        prop_assert_eq!(a.uses.iter().map(|u| u.used_cents).sum::<i64>(), a.credit_used_cents);
        let mut saw_partial = false;
        for u in &a.uses {
            let idx: usize = u.id[1..].parse().unwrap();
            prop_assert!(u.used_cents > 0);
            prop_assert!(u.left_cents >= 0);
            prop_assert_eq!(u.used_cents + u.left_cents, raw[idx]);
            // Oldest first: once a credit is left with a balance, nothing after it is touched.
            prop_assert!(!saw_partial, "a later credit was used before an earlier one ran out");
            if u.left_cents > 0 { saw_partial = true; }
        }
        // Order of uses follows the order given.
        let idxs: Vec<usize> = a.uses.iter().map(|u| u.id[1..].parse().unwrap()).collect();
        let mut sorted = idxs.clone();
        sorted.sort_unstable();
        prop_assert_eq!(idxs, sorted);
    }

    #[test]
    fn quote_total_is_whole_rand_for_any_monthly_price_in_whole_rand(
        rand in 1_i64..100_000,
        offset in 0_i64..2000,
    ) {
        let join = d(2026, 1, 1) + chrono::Duration::days(offset);
        let items = vec![Item::new("p", rand * 100)];
        let q = quote(&rules(), &items, join).unwrap();
        prop_assert_eq!(q.total_cents % 100, 0);
        prop_assert!(q.total_cents <= 2 * rand * 100);
        prop_assert!(q.total_cents >= 0);
    }

    #[test]
    fn round_half_up_is_nearest_multiple(value in -1_000_000_i64..1_000_000, step in 1_i64..5_000) {
        let r = round_half_up(value, step);
        prop_assert_eq!(r.rem_euclid(step), 0);
        // Distance at most half a step; ties go up.
        let diff = r - value;
        prop_assert!(2 * diff <= step && 2 * diff > -step, "value {} step {} -> {}", value, step, r);
    }
}

// ------------------------------------------------------------------- numbers

#[test]
fn document_numbers() {
    assert_eq!(invoice_number(142), "INV-000142");
    assert_eq!(credit_note_number(4), "CN-000004");
    assert_eq!(invoice_number(1), "INV-000001");
    assert_eq!(invoice_number(999_999), "INV-999999");
    // Past six digits the number grows, it is never cut or wrapped.
    assert_eq!(invoice_number(1_000_000), "INV-1000000");
    assert_eq!(invoice_number(12_345_678), "INV-12345678");
    assert_eq!(credit_note_number(1), "CN-000001");
    assert_eq!(credit_note_number(999_999), "CN-999999");
    assert_eq!(credit_note_number(1_000_000), "CN-1000000");
    assert_eq!(invoice_number(i64::MAX), "INV-9223372036854775807");
}

#[test]
fn checked_document_numbers_refuse_zero_and_negatives() {
    assert_eq!(try_invoice_number(142).unwrap(), "INV-000142");
    assert_eq!(try_credit_note_number(4).unwrap(), "CN-000004");
    assert_eq!(try_invoice_number(1).unwrap(), "INV-000001");
    assert_eq!(try_credit_note_number(1).unwrap(), "CN-000001");
    assert_eq!(try_invoice_number(999_999).unwrap(), "INV-999999");
    assert_eq!(try_invoice_number(1_000_000).unwrap(), "INV-1000000");
    for bad in [0, -1, i64::MIN] {
        assert_eq!(try_invoice_number(bad), Err(BillingError::NumberBelowOne));
        assert_eq!(
            try_credit_note_number(bad),
            Err(BillingError::NumberBelowOne)
        );
    }
}

// The infallible forms assert n >= 1 in debug builds (tests run in debug).
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "invoice numbers start at 1")]
fn invoice_number_zero_is_a_caller_bug() {
    let _ = invoice_number(0);
}

#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "credit note numbers start at 1")]
fn credit_note_number_negative_is_a_caller_bug() {
    let _ = credit_note_number(-5);
}

proptest! {
    #[test]
    fn numbers_are_ordered_by_value_up_to_six_digits(a in 1_i64..999_999, b in 1_i64..999_999) {
        // Fixed width means text order equals number order below one million.
        prop_assert_eq!(invoice_number(a).cmp(&invoice_number(b)), a.cmp(&b));
    }
}

// -------------------------------------------------------------- Johannesburg

#[test]
fn johannesburg_date_around_the_22_00_utc_boundary() {
    let at = |y, mo, da, h, mi, s| Utc.with_ymd_and_hms(y, mo, da, h, mi, s).unwrap();
    assert_eq!(
        johannesburg_date(at(2026, 12, 7, 22, 30, 0)),
        d(2026, 12, 8)
    );
    assert_eq!(
        johannesburg_date(at(2026, 12, 8, 21, 59, 59)),
        d(2026, 12, 8)
    );
    assert_eq!(johannesburg_date(at(2026, 12, 8, 22, 0, 0)), d(2026, 12, 9));
    // Midday, and the new year and leap day boundaries.
    assert_eq!(johannesburg_date(at(2026, 12, 8, 12, 0, 0)), d(2026, 12, 8));
    assert_eq!(johannesburg_date(at(2026, 12, 31, 22, 0, 0)), d(2027, 1, 1));
    assert_eq!(johannesburg_date(at(2028, 2, 28, 22, 0, 0)), d(2028, 2, 29));
    // No daylight saving: the offset is the same in July.
    assert_eq!(johannesburg_date(at(2026, 7, 8, 21, 59, 59)), d(2026, 7, 8));
    assert_eq!(johannesburg_date(at(2026, 7, 8, 22, 0, 0)), d(2026, 7, 9));
}

#[test]
fn quote_on_the_johannesburg_date_changes_at_22_00_utc() {
    // Joining at 22:00 UTC on the 24th is already the 25th in Johannesburg: R517.
    let at = Utc.with_ymd_and_hms(2026, 12, 24, 22, 0, 0).unwrap();
    let q = quote(&rules(), &plan(), johannesburg_date(at)).unwrap();
    assert_eq!(q.total_cents, 51_700);
    let at = Utc.with_ymd_and_hms(2026, 12, 24, 21, 59, 59).unwrap();
    let q = quote(&rules(), &plan(), johannesburg_date(at)).unwrap();
    assert_eq!(q.total_cents, 3_300);
}
