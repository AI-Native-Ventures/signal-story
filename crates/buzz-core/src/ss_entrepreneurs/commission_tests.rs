//! Tests for the money helpers and the commission engine. Every vector is a number from the
//! Phase 5 plan.

use chrono::NaiveDate;
use uuid::Uuid;

use super::*;
use crate::ss_entrepreneurs::cents::{div_half_up, pct_bps};

fn day(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).expect("valid date")
}

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn rules() -> Rules {
    Rules {
        step_bps: [1000, 1000, 1000],
        support_cents: 20_000,
        month_days: 30,
        upgrades: UpgradeRule::WithSupport,
        paid: PaidRule::EveryMonth,
        base: BaseRule::Joined,
    }
}

fn plan(price_cents: i64, started_on: NaiveDate) -> BillingItem {
    BillingItem {
        price_cents,
        started_on,
        ended_on: None,
        is_support: false,
        is_plan: true,
    }
}

fn add_on(price_cents: i64, started_on: NaiveDate) -> BillingItem {
    BillingItem {
        is_plan: false,
        ..plan(price_cents, started_on)
    }
}

fn support_item(price_cents: i64, started_on: NaiveDate) -> BillingItem {
    BillingItem {
        price_cents,
        started_on,
        ended_on: None,
        is_support: true,
        is_plan: false,
    }
}

fn credit(who: u128, step: Step) -> Credit {
    Credit {
        entrepreneur_id: id(who),
        step,
    }
}

/// December 2026, paid once on the 10th, joined 1 Nov, no credits, no supporter.
fn december(items: Vec<BillingItem>) -> BusinessMonth {
    BusinessMonth {
        business_id: id(900),
        month_start: day(2026, 12, 1),
        payments_in_month: vec![day(2026, 12, 10)],
        items,
        joined_on: day(2026, 11, 1),
        support_periods: Vec::new(),
        credits: Vec::new(),
        supporter: None,
    }
}

fn commission_of(lines: &[Stream], who: u128) -> Option<&Stream> {
    lines
        .iter()
        .find(|s| s.kind == StreamKind::Commission && s.entrepreneur_id == id(who))
}

fn support_of(lines: &[Stream]) -> Option<&Stream> {
    lines.iter().find(|s| s.kind == StreamKind::Support)
}

#[test]
fn three_steps_on_r2000_is_r600_and_support_is_r200() {
    let mut month = december(vec![
        plan(150_000, day(2026, 11, 1)),
        support_item(50_000, day(2026, 11, 1)),
    ]);
    month.credits = vec![
        credit(1, Step::BroughtIn),
        credit(1, Step::GotYes),
        credit(1, Step::GotPayment),
    ];
    month.supporter = Some(id(1));
    let lines = stream_lines(&rules(), &month);
    assert_eq!(lines.len(), 2);
    let commission = commission_of(&lines, 1).expect("commission stream");
    assert_eq!(commission.monthly_cents, 60_000);
    assert_eq!(commission.basis.bps, 3000);
    assert_eq!(commission.basis.base_cents, 200_000);
    assert_eq!(commission.basis.counted_items.len(), 2);
    assert_eq!(
        commission.basis.steps,
        vec![Step::BroughtIn, Step::GotYes, Step::GotPayment]
    );
    assert_eq!(support_of(&lines).expect("support").monthly_cents, 20_000);
}

#[test]
fn two_steps_is_20_percent() {
    let mut month = december(vec![plan(50_000, day(2026, 11, 1))]);
    month.credits = vec![credit(1, Step::GotYes), credit(1, Step::GotPayment)];
    let lines = stream_lines(&rules(), &month);
    assert_eq!(
        commission_of(&lines, 1).expect("stream").monthly_cents,
        10_000
    );
    assert!(support_of(&lines).is_none());
}

#[test]
fn add_on_without_support_does_not_count() {
    let mut month = december(vec![
        plan(50_000, day(2026, 11, 1)),
        add_on(50_000, day(2026, 12, 3)),
    ]);
    month.credits = vec![credit(1, Step::GotPayment)];
    let lines = stream_lines(&rules(), &month);
    let stream = commission_of(&lines, 1).expect("stream");
    assert_eq!(stream.basis.base_cents, 50_000);
    assert_eq!(stream.monthly_cents, 5_000);
}

#[test]
fn add_on_with_support_counts() {
    let mut month = december(vec![
        plan(50_000, day(2026, 11, 1)),
        add_on(50_000, day(2026, 12, 3)),
    ]);
    month.credits = vec![credit(1, Step::GotPayment)];
    month.support_periods = vec![SupportPeriod {
        started_on: day(2026, 11, 15),
        ended_on: None,
    }];
    let lines = stream_lines(&rules(), &month);
    let stream = commission_of(&lines, 1).expect("stream");
    assert_eq!(stream.basis.base_cents, 100_000);
    assert_eq!(stream.monthly_cents, 10_000);
}

#[test]
fn add_on_after_a_support_period_ended_does_not_count() {
    let mut month = december(vec![
        plan(50_000, day(2026, 11, 1)),
        add_on(50_000, day(2026, 12, 3)),
    ]);
    month.credits = vec![credit(1, Step::GotPayment)];
    month.support_periods = vec![SupportPeriod {
        started_on: day(2026, 11, 15),
        ended_on: Some(day(2026, 12, 2)),
    }];
    let lines = stream_lines(&rules(), &month);
    assert_eq!(
        commission_of(&lines, 1).expect("stream").basis.base_cents,
        50_000
    );
}

#[test]
fn support_add_on_counts_the_day_it_starts() {
    let mut month = december(vec![
        plan(150_000, day(2026, 11, 1)),
        support_item(50_000, day(2026, 12, 5)),
    ]);
    month.credits = vec![credit(1, Step::GotPayment)];
    let lines = stream_lines(&rules(), &month);
    let stream = commission_of(&lines, 1).expect("stream");
    assert_eq!(stream.basis.base_cents, 200_000);
    assert_eq!(stream.monthly_cents, 20_000);
}

#[test]
fn unpaid_month_earns_nothing() {
    let mut month = december(vec![plan(50_000, day(2026, 11, 1))]);
    month.credits = vec![credit(1, Step::GotYes), credit(1, Step::GotPayment)];
    month.supporter = Some(id(2));
    month.payments_in_month = Vec::new();
    assert!(stream_lines(&rules(), &month).is_empty());
    // A payment on the last day of the previous month or first day of the next is not December.
    month.payments_in_month = vec![day(2026, 11, 30), day(2027, 1, 1)];
    assert!(stream_lines(&rules(), &month).is_empty());
    // The first and last day of December both count.
    month.payments_in_month = vec![day(2026, 12, 31)];
    assert_eq!(stream_lines(&rules(), &month).len(), 2);
    month.payments_in_month = vec![day(2026, 12, 1)];
    assert_eq!(stream_lines(&rules(), &month).len(), 2);
}

#[test]
fn two_payments_in_one_month_earn_once() {
    // R300 on 8 Dec and R500 on 25 Dec: one stream.
    let mut month = december(vec![plan(50_000, day(2026, 11, 1))]);
    month.payments_in_month = vec![day(2026, 12, 8), day(2026, 12, 25)];
    month.credits = vec![credit(1, Step::GotPayment)];
    let lines = stream_lines(&rules(), &month);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].monthly_cents, 5_000);
    month.credits = vec![credit(1, Step::GotYes), credit(1, Step::GotPayment)];
    let lines = stream_lines(&rules(), &month);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].monthly_cents, 10_000);
}

#[test]
fn first_month_part_payment_earns_the_full_share() {
    // The client paid 30000 for a part month: the share is on the base 50000, not the payment.
    let mut month = december(vec![plan(50_000, day(2026, 12, 8))]);
    month.joined_on = day(2026, 12, 8);
    month.credits = vec![credit(1, Step::GotPayment)];
    let lines = stream_lines(&rules(), &month);
    assert_eq!(lines[0].monthly_cents, 5_000);
}

#[test]
fn half_up_on_the_sum() {
    // 33333 x 3000 bps = 9999.9, rounded once on the sum.
    assert_eq!(pct_bps(33_333, 3000), 10_000);
    // Rounding each step alone would give 3333 x 3 = 9999.
    let mut month = december(vec![plan(33_333, day(2026, 11, 1))]);
    month.credits = vec![
        credit(1, Step::BroughtIn),
        credit(1, Step::GotYes),
        credit(1, Step::GotPayment),
    ];
    assert_eq!(stream_lines(&rules(), &month)[0].monthly_cents, 10_000);
    assert_eq!(div_half_up(80_000, 30), 2_667);
}

#[test]
fn div_half_up_ties_and_signs() {
    assert_eq!(div_half_up(5, 2), 3);
    assert_eq!(div_half_up(4, 2), 2);
    assert_eq!(div_half_up(1, 3), 0);
    assert_eq!(div_half_up(2, 3), 1);
    // Halves go up, toward positive infinity: -2.5 is -2, -3.5 is -3.
    assert_eq!(div_half_up(-5, 2), -2);
    assert_eq!(div_half_up(5, -2), -2);
    assert_eq!(div_half_up(-7, 2), -3);
    assert_eq!(div_half_up(-7, -2), 4);
    assert_eq!(div_half_up(-1, 3), 0);
    assert_eq!(div_half_up(-2, 3), -1);
    assert_eq!(div_half_up(-80_000, 30), -2_667);
    // Same definition as ss-billing round_half_up with a step of 1 on a ratio.
    assert_eq!(div_half_up(0, 7), 0);
    assert_eq!(div_half_up(7, 0), 0);
    assert_eq!(div_half_up(i64::MAX, 1), i64::MAX);
    assert_eq!(pct_bps(i64::MAX, 20_000), i64::MAX);
    assert_eq!(pct_bps(100_000, 0), 0);
    assert_eq!(pct_bps(50_000, 10_000), 50_000);
}

#[test]
fn upgrades_never_ignores_later_changes_but_not_the_support_add_on() {
    let mut rules = rules();
    rules.upgrades = UpgradeRule::Never;
    let mut month = december(vec![
        plan(50_000, day(2026, 11, 1)),
        add_on(50_000, day(2026, 12, 3)),
    ]);
    month.credits = vec![credit(1, Step::GotPayment)];
    month.support_periods = vec![SupportPeriod {
        started_on: day(2026, 11, 15),
        ended_on: None,
    }];
    // Even with a covering support period, "never" keeps the later change out.
    assert_eq!(stream_lines(&rules, &month)[0].basis.base_cents, 50_000);
    // The support add-on is not an "other change": it still counts the day it starts.
    month.items.push(support_item(50_000, day(2026, 12, 5)));
    assert_eq!(stream_lines(&rules, &month)[0].basis.base_cents, 100_000);
}

#[test]
fn paid_first_month_only_pays_commission_in_the_joining_month_only() {
    let mut rules = rules();
    rules.paid = PaidRule::FirstMonthOnly;
    let mut month = december(vec![plan(50_000, day(2026, 11, 1))]);
    month.credits = vec![credit(1, Step::GotPayment)];
    month.supporter = Some(id(2));
    // Joined in November, this is December: no commission, support still pays.
    let lines = stream_lines(&rules, &month);
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].kind, StreamKind::Support);
    // Joined in December: commission pays.
    month.joined_on = day(2026, 12, 2);
    month.items = vec![plan(50_000, day(2026, 12, 2))];
    let lines = stream_lines(&rules, &month);
    assert_eq!(lines.len(), 2);
    assert_eq!(
        commission_of(&lines, 1).expect("stream").monthly_cents,
        5_000
    );
}

#[test]
fn base_plan_only_leaves_out_support_and_changes() {
    let mut rules = rules();
    rules.base = BaseRule::PlanOnly;
    let mut month = december(vec![
        plan(150_000, day(2026, 11, 1)),
        support_item(50_000, day(2026, 12, 5)),
    ]);
    month.credits = vec![credit(1, Step::GotPayment)];
    assert_eq!(stream_lines(&rules, &month)[0].basis.base_cents, 150_000);
}

/// R500 joined 1 Nov, upgraded alone to plan2 R900 on 14 Dec (plan1 ends 13 Dec).
fn upgraded(month_start: NaiveDate, pay: NaiveDate) -> BusinessMonth {
    let mut old = plan(50_000, day(2026, 11, 1));
    old.ended_on = Some(day(2026, 12, 13));
    let mut month = december(vec![old, plan(90_000, day(2026, 12, 14))]);
    month.month_start = month_start;
    month.payments_in_month = vec![pay];
    month.credits = vec![credit(1, Step::GotPayment)];
    month
}

#[test]
fn an_upgrade_never_drops_the_joined_plan() {
    // No support period: the upgrade earns nothing, the joined R500 stays in the base, in
    // the month of the upgrade and the next.
    let december = upgraded(day(2026, 12, 1), day(2026, 12, 20));
    let january = upgraded(day(2027, 1, 1), day(2027, 1, 20));
    for month in [december, january] {
        let lines = stream_lines(&rules(), &month);
        assert_eq!(lines[0].basis.base_cents, 50_000);
        assert_eq!(lines[0].monthly_cents, 5_000);
    }
    // Upgrades = never: same.
    let mut never = rules();
    never.upgrades = UpgradeRule::Never;
    let mut with_support = upgraded(day(2026, 12, 1), day(2026, 12, 20));
    with_support.support_periods = vec![SupportPeriod {
        started_on: day(2026, 11, 1),
        ended_on: None,
    }];
    assert_eq!(
        stream_lines(&never, &with_support)[0].basis.base_cents,
        50_000
    );
    // With a support period covering the upgrade: joined R500 plus the R400 difference.
    let lines = stream_lines(&rules(), &with_support);
    assert_eq!(lines[0].basis.base_cents, 90_000);
    assert_eq!(lines[0].monthly_cents, 9_000);
    let counted: Vec<i64> = lines[0]
        .basis
        .counted_items
        .iter()
        .map(|line| line.counted_cents)
        .collect();
    assert_eq!(counted, vec![50_000, 40_000]);
    // A later cheaper plan never takes the base below the joined price.
    let mut down = with_support.clone();
    down.items[1].price_cents = 30_000;
    assert_eq!(stream_lines(&rules(), &down)[0].basis.base_cents, 50_000);
}

#[test]
fn the_joined_plan_counts_even_when_it_ended_before_the_month() {
    let mut old = plan(50_000, day(2026, 6, 1));
    old.ended_on = Some(day(2026, 11, 15));
    let mut month = december(vec![old]);
    month.joined_on = day(2026, 6, 1);
    month.credits = vec![credit(1, Step::GotPayment)];
    assert_eq!(stream_lines(&rules(), &month)[0].monthly_cents, 5_000);
}

#[test]
fn only_what_was_active_on_the_payment_date_counts() {
    let mut cancelled = add_on(50_000, day(2026, 12, 1));
    cancelled.ended_on = Some(day(2026, 12, 28));
    let mut month = december(vec![plan(50_000, day(2026, 11, 1)), cancelled]);
    month.credits = vec![credit(1, Step::GotPayment)];
    month.support_periods = vec![SupportPeriod {
        started_on: day(2026, 11, 1),
        ended_on: None,
    }];
    // Paid on the 25th, add-on cancelled on the 28th: counts this month.
    month.payments_in_month = vec![day(2026, 12, 25)];
    assert_eq!(stream_lines(&rules(), &month)[0].basis.base_cents, 100_000);
    // Add-on cancelled on the 10th: counts if paid on the 8th, not if paid on the 25th.
    month.items[1].ended_on = Some(day(2026, 12, 10));
    month.payments_in_month = vec![day(2026, 12, 8)];
    assert_eq!(stream_lines(&rules(), &month)[0].basis.base_cents, 100_000);
    month.payments_in_month = vec![day(2026, 12, 25)];
    assert_eq!(stream_lines(&rules(), &month)[0].basis.base_cents, 50_000);
    // Bought on the 29th, after the 25th payment: not this month.
    month.items[1].started_on = day(2026, 12, 29);
    month.items[1].ended_on = None;
    assert_eq!(stream_lines(&rules(), &month)[0].basis.base_cents, 50_000);
    // Money received decides: with payments on the 8th and the 25th, an add-on bought on the
    // 20th was in force on the 25th debit and counts this month.
    month.items[1].started_on = day(2026, 12, 20);
    month.payments_in_month = vec![day(2026, 12, 25), day(2026, 12, 8)];
    assert_eq!(stream_lines(&rules(), &month)[0].basis.base_cents, 100_000);
    // Bought after both payments: not this month.
    month.items[1].started_on = day(2026, 12, 26);
    assert_eq!(stream_lines(&rules(), &month)[0].basis.base_cents, 50_000);
    // Cancelled between the two payments: it was in force on the 8th, so it counts.
    month.items[1].started_on = day(2026, 12, 1);
    month.items[1].ended_on = Some(day(2026, 12, 10));
    assert_eq!(stream_lines(&rules(), &month)[0].basis.base_cents, 100_000);
    // The support add-on counts from the day it starts: bought on the 8th, paid on the 8th.
    month.items[1] = support_item(50_000, day(2026, 12, 8));
    month.payments_in_month = vec![day(2026, 12, 8)];
    assert_eq!(stream_lines(&rules(), &month)[0].basis.base_cents, 100_000);
}

/// Task 49 gate: Nomsa Beauty pays R1,500 on her first December payment, then buys the support
/// add-on (R500) on a later day; the second December debit lands on the 25th. The base is
/// R2,000 and Nandi P. (all three steps, supporter) earns R600 and R200.
#[test]
fn gate_nomsa_beauty_base_is_r2000_with_support_bought_after_her_first_payment() {
    let mut month = december(vec![
        plan(150_000, day(2026, 12, 8)),
        support_item(50_000, day(2026, 12, 9)),
    ]);
    month.joined_on = day(2026, 12, 8);
    month.payments_in_month = vec![day(2026, 12, 8), day(2026, 12, 25)];
    month.credits = vec![
        credit(1, Step::BroughtIn),
        credit(1, Step::GotYes),
        credit(1, Step::GotPayment),
    ];
    month.supporter = Some(id(1));
    let lines = stream_lines(&rules(), &month);
    let commission = commission_of(&lines, 1).expect("commission");
    assert_eq!(commission.basis.base_cents, 200_000);
    assert_eq!(commission.monthly_cents, 60_000);
    assert_eq!(support_of(&lines).expect("support").monthly_cents, 20_000);
}

#[test]
fn two_plan_rows_on_the_join_day_count_once_the_latest_one() {
    // A sign-up on plan1 (R500) corrected to plan2 (R900) on the same day: one plan, the later
    // row, never both.
    let mut month = december(vec![
        plan(50_000, day(2026, 11, 1)),
        plan(90_000, day(2026, 11, 1)),
    ]);
    month.credits = vec![credit(1, Step::GotPayment)];
    let lines = stream_lines(&rules(), &month);
    assert_eq!(lines[0].basis.base_cents, 90_000);
    assert_eq!(lines[0].basis.counted_items.len(), 1);
    assert_eq!(lines[0].basis.counted_items[0].item.price_cents, 90_000);
    // The same holds when the correction comes first in the list.
    let mut month = december(vec![
        plan(90_000, day(2026, 11, 1)),
        plan(50_000, day(2026, 10, 31)),
    ]);
    month.credits = vec![credit(1, Step::GotPayment)];
    assert_eq!(stream_lines(&rules(), &month)[0].basis.base_cents, 90_000);
}

#[test]
fn a_later_plan_replaces_an_earlier_later_plan_even_with_two_payments() {
    // R500 joined; plan2 R900 on the 2nd, plan3 R1,200 on the 20th; payments on the 8th and
    // 25th, support covering both. Both later plans were in force on a payment date, but only
    // the latest counts, as a difference over the joined plan.
    let mut plan2 = plan(90_000, day(2026, 12, 2));
    plan2.ended_on = Some(day(2026, 12, 19));
    let mut month = december(vec![
        plan(50_000, day(2026, 11, 1)),
        plan2,
        plan(120_000, day(2026, 12, 20)),
    ]);
    month.payments_in_month = vec![day(2026, 12, 8), day(2026, 12, 25)];
    month.credits = vec![credit(1, Step::GotPayment)];
    month.support_periods = vec![SupportPeriod {
        started_on: day(2026, 11, 1),
        ended_on: None,
    }];
    assert_eq!(stream_lines(&rules(), &month)[0].basis.base_cents, 120_000);
}

#[test]
fn two_entrepreneurs_get_one_stream_each_in_a_stable_order() {
    let mut month = december(vec![plan(50_000, day(2026, 11, 1))]);
    month.credits = vec![
        credit(2, Step::GotPayment),
        credit(1, Step::BroughtIn),
        credit(1, Step::BroughtIn),
        credit(2, Step::GotYes),
    ];
    month.supporter = Some(id(2));
    let lines = stream_lines(&rules(), &month);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].entrepreneur_id, id(1));
    assert_eq!(lines[0].monthly_cents, 5_000);
    assert_eq!(lines[1].entrepreneur_id, id(2));
    assert_eq!(lines[1].monthly_cents, 10_000);
    assert_eq!(lines[2].kind, StreamKind::Support);
    assert_eq!(lines[2].entrepreneur_id, id(2));
}

#[test]
fn step_bps_come_from_the_rules_per_step() {
    let mut rules = rules();
    rules.step_bps = [500, 1500, 2000];
    let mut month = december(vec![plan(100_000, day(2026, 11, 1))]);
    month.credits = vec![credit(1, Step::BroughtIn), credit(1, Step::GotPayment)];
    // 500 + 2000 = 2500 bps of 100000.
    assert_eq!(stream_lines(&rules, &month)[0].monthly_cents, 25_000);
}

#[test]
fn no_float() {
    // Needles are built at run time so this file does not trip its own scan.
    let needles = [
        ["f", "32"].concat(),
        ["f", "64"].concat(),
        ["as", " f", "3"].concat(),
        ["as", " f", "6"].concat(),
    ];
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ss_entrepreneurs");
    let mut scanned = 0;
    for entry in std::fs::read_dir(&dir).expect("read ss_entrepreneurs") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let text = std::fs::read_to_string(&path).expect("read source");
        scanned += 1;
        for (number, line) in text.lines().enumerate() {
            let code = strip_line_comment(line);
            for needle in &needles {
                assert!(
                    !code.contains(needle.as_str()),
                    "{}:{} uses a floating point type",
                    path.display(),
                    number + 1
                );
            }
        }
    }
    assert!(scanned >= 7, "scanned only {scanned} files");
}

/// The part of a line before a `//` comment, ignoring any `//` inside a string literal.
fn strip_line_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let (mut in_string, mut escaped) = (false, false);
    for (index, byte) in bytes.iter().enumerate() {
        match byte {
            _ if escaped => escaped = false,
            b'\\' if in_string => escaped = true,
            b'"' => in_string = !in_string,
            b'/' if !in_string && bytes.get(index + 1) == Some(&b'/') => return &line[..index],
            _ => {}
        }
    }
    line
}

#[test]
fn comment_stripping_keeps_code_after_a_slash_slash_in_a_string() {
    assert_eq!(strip_line_comment("let a = 1; // note"), "let a = 1; ");
    assert_eq!(
        strip_line_comment(r#"let url = "a//b"; let x = 1;"#),
        r#"let url = "a//b"; let x = 1;"#
    );
    assert_eq!(strip_line_comment("// all comment"), "");
}

#[test]
fn an_uncovered_latest_plan_does_not_hide_an_earlier_covered_plan() {
    // R500 joined; plan2 R900 on 2 Dec while a supporter covers it; support ends 10 Dec;
    // plan3 R1,200 on 20 Dec, uncovered. Payments on the 8th (plan2 in force) and the 25th
    // (plan3 in force). plan3 earns nothing, plan2 still adds its R400: base R900.
    let mut plan2 = plan(90_000, day(2026, 12, 2));
    plan2.ended_on = Some(day(2026, 12, 19));
    let mut month = december(vec![
        plan(50_000, day(2026, 11, 1)),
        plan2,
        plan(120_000, day(2026, 12, 20)),
    ]);
    month.payments_in_month = vec![day(2026, 12, 8), day(2026, 12, 25)];
    month.credits = vec![credit(1, Step::GotPayment)];
    month.support_periods = vec![SupportPeriod {
        started_on: day(2026, 11, 1),
        ended_on: Some(day(2026, 12, 10)),
    }];
    let lines = stream_lines(&rules(), &month);
    assert_eq!(lines[0].basis.base_cents, 90_000);
    assert_eq!(lines[0].monthly_cents, 9_000);
}
