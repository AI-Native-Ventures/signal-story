use chrono::NaiveDate;
use serde::Serialize;

use crate::cycle::{try_cycle_containing, try_days_left};
use crate::{BillingError, BillingRules, Item};

/// Whether a quote line is a prorated part month or a whole month.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LineKind {
    /// Days left in the current cycle, prorated.
    PartMonth,
    /// A whole month.
    FullMonth,
}

/// One priced line of a quote.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct QuoteLine {
    pub code: String,
    pub kind: LineKind,
    pub monthly_cents: i64,
    pub days: u32,
    pub of_days: u32,
    pub cents: i64,
}

/// The first charge for a new business.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Quote {
    pub lines: Vec<QuoteLine>,
    pub total_cents: i64,
    pub days_left: u32,
    pub of_days: u32,
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub covers_next_cycle: bool,
    /// What the owner pays every month after this first charge.
    pub recurring_cents: i64,
    pub billing_date: NaiveDate,
    pub worked_out: String,
}

/// `num / den` rounded to the nearest multiple of `step`, halves going up.
/// `den` and `step` must be positive. Exact integer math, no floats.
pub(crate) fn round_ratio_half_up(num: i128, den: i128, step: i128) -> i128 {
    let unit = den * step;
    (2 * num + unit).div_euclid(2 * unit) * step
}

/// Round to the nearest multiple of `step`, halves going up. A `step` of 1 or
/// less leaves the value alone. Saturates at the ends of `i64`.
pub fn round_half_up(value: i64, step: i64) -> i64 {
    if step <= 1 {
        return value;
    }
    let rounded = round_ratio_half_up(i128::from(value), 1, i128::from(step));
    i64::try_from(rounded).unwrap_or(if value >= 0 { i64::MAX } else { i64::MIN })
}

/// One line. A line for a whole month (`days == month_days`) is the exact
/// monthly price, never rounded (R45: a client never pays two amounts for the
/// same full month). A part month is `monthly x days / month_days`, rounded
/// half up to `round_to_cents` (R1).
fn prorate(rules: &BillingRules, monthly_cents: i64, days: u32) -> Result<i64, BillingError> {
    if days >= rules.month_days() {
        return Ok(monthly_cents);
    }
    let rounded = round_ratio_half_up(
        i128::from(monthly_cents) * i128::from(days),
        i128::from(rules.month_days()),
        i128::from(rules.round_to_cents()),
    );
    i64::try_from(rounded).map_err(|_| BillingError::Overflow)
}

/// "18 of 30 days", with ", plus the next full month" when the first charge
/// also covers the next cycle. One template, so the two texts cannot drift.
fn worked_out_text(days_left: u32, of_days: u32, covers_next_cycle: bool) -> String {
    let base = format!("{days_left} of {of_days} days");
    if covers_next_cycle {
        format!("{base}, plus the next full month")
    } else {
        base
    }
}

fn add(a: i64, b: i64) -> Result<i64, BillingError> {
    a.checked_add(b).ok_or(BillingError::Overflow)
}

/// The first charge for a business that joins on `joined_on`.
///
/// Days left count the join day through the next cycle day, capped at
/// `month_days`. Each line is the monthly price times days left over
/// `month_days`, rounded half up to `round_to_cents`; the lines are then summed.
///
/// When the days left are at most `merge_next_cycle_if_days_left_at_most` (one
/// day, on the 25th), the first charge also covers the whole next cycle: every
/// item gets a second, full month line. A full month line (here and for a join
/// that leaves the whole month) is the exact monthly price, never rounded; only
/// part-month lines are rounded. Lines are
/// listed by period: all part-month lines in item order, then all full-month
/// lines.
pub fn quote(
    rules: &BillingRules,
    items: &[Item],
    joined_on: NaiveDate,
) -> Result<Quote, BillingError> {
    if items.is_empty() {
        return Err(BillingError::NoItems);
    }
    if let Some(bad) = items.iter().find(|i| i.monthly_cents < 0) {
        return Err(BillingError::NegativeItemPrice {
            code: bad.code.clone(),
        });
    }

    let cycle = try_cycle_containing(rules, joined_on).ok_or(BillingError::DateOutOfRange)?;
    let raw_days = u32::try_from((cycle.end - joined_on).num_days() + 1)
        .map_err(|_| BillingError::DateOutOfRange)?;
    let of_days = rules.month_days();
    let days_left = raw_days.min(of_days);
    let covers_next_cycle = raw_days <= rules.merge_next_cycle_if_days_left_at_most();

    let mut lines = Vec::with_capacity(items.len() * if covers_next_cycle { 2 } else { 1 });
    let mut total_cents = 0_i64;
    let mut recurring_cents = 0_i64;
    for item in items {
        let cents = prorate(rules, item.monthly_cents, days_left)?;
        total_cents = add(total_cents, cents)?;
        recurring_cents = add(recurring_cents, item.monthly_cents)?;
        lines.push(QuoteLine {
            code: item.code.clone(),
            kind: if days_left < of_days {
                LineKind::PartMonth
            } else {
                LineKind::FullMonth
            },
            monthly_cents: item.monthly_cents,
            days: days_left,
            of_days,
            cents,
        });
    }

    let mut to = cycle.end;
    if covers_next_cycle {
        let next = cycle
            .end
            .succ_opt()
            .and_then(|d| try_cycle_containing(rules, d))
            .ok_or(BillingError::DateOutOfRange)?;
        to = next.end;
        for item in items {
            // A whole month: the exact monthly price (see `prorate`).
            let cents = prorate(rules, item.monthly_cents, of_days)?;
            total_cents = add(total_cents, cents)?;
            lines.push(QuoteLine {
                code: item.code.clone(),
                kind: LineKind::FullMonth,
                monthly_cents: item.monthly_cents,
                days: of_days,
                of_days,
                cents,
            });
        }
    }
    let worked_out = worked_out_text(days_left, of_days, covers_next_cycle);

    Ok(Quote {
        lines,
        total_cents,
        days_left,
        of_days,
        from: joined_on,
        to,
        covers_next_cycle,
        recurring_cents,
        billing_date: to,
        worked_out,
    })
}

/// One part-month amount in whole cents, with the same rule as every line of
/// [`quote`] (R47: one rounding rule for every part month a client pays: first
/// payment, upgrade, add-on). `price_cents x days_left / rules.month_days()`,
/// rounded half up to `rules.round_to_cents()` (whole rand today, so what the
/// portal shows is what is charged). `days_left` at or above the month length
/// is a whole month and gives the exact `price_cents` (R45).
///
/// With the standard rules R500 for 18 of 30 days is 30,000 and for 29 of 30
/// days is 48,300. `price_cents` must not be negative.
///
/// This calls the same private helper `quote` uses, so the two cannot drift.
pub fn part_month_cents(
    rules: &BillingRules,
    price_cents: i64,
    days_left: u32,
) -> Result<i64, BillingError> {
    if price_cents < 0 {
        return Err(BillingError::NegativePrice);
    }
    prorate(rules, price_cents, days_left)
}

/// What a plan upgrade costs on `on`: the part month of the new price minus the
/// part month of the old price for the same days left, each worked out as in
/// [`part_month_cents`]. An upgrading client therefore pays exactly what a new
/// client on the new plan pays for those days, minus what was already paid.
///
/// The new price must be higher: an equal price or a downgrade is
/// [`BillingError::NotAnUpgrade`] (downgrades are not supported, and this is an
/// error rather than a free success). A date outside chrono's calendar is
/// [`BillingError::DateOutOfRange`]; this function never panics.
pub fn upgrade_part_month_cents(
    rules: &BillingRules,
    from_cents: i64,
    to_cents: i64,
    on: NaiveDate,
) -> Result<i64, BillingError> {
    if from_cents < 0 || to_cents < 0 {
        return Err(BillingError::NegativePrice);
    }
    if to_cents <= from_cents {
        return Err(BillingError::NotAnUpgrade);
    }
    let days = try_days_left(rules, on).ok_or(BillingError::DateOutOfRange)?;
    let new_part = prorate(rules, to_cents, days)?;
    let old_part = prorate(rules, from_cents, days)?;
    Ok(new_part - old_part)
}
