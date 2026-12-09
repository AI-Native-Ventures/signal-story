//! The commission engine: what each entrepreneur earns from each client in one month.
//!
//! A *stream* is one entrepreneur's full-month amount from one client, before any absence
//! (Task 23 applies absence and cover). Pure: no database, clock or I/O. Dates arrive as
//! Johannesburg calendar dates chosen by the caller.
//!
//! - Commission stream: (sum of the step bps the person holds) x base, rounded half up once on
//!   the sum.
//! - Support stream: the flat support pay for the primary supporter.
//! - Base: the monthly price of what the client joined on, plus add-ons that count (see
//!   [`Rules`]).
//! - A client counts in a month if at least one paid payment landed in it, once.

use chrono::{Datelike, NaiveDate};
use uuid::Uuid;

use super::cents::pct_bps;

/// The three steps an entrepreneur can hold on a client. The index is the position in
/// [`Rules::step_bps`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Step {
    /// They brought the business in.
    BroughtIn,
    /// They got the yes to a preview.
    GotYes,
    /// They got the payment.
    GotPayment,
}

impl Step {
    /// Position in [`Rules::step_bps`].
    pub fn index(self) -> usize {
        match self {
            Step::BroughtIn => 0,
            Step::GotYes => 1,
            Step::GotPayment => 2,
        }
    }
}

/// Setting `commission.base`: what the base is worked out on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseRule {
    /// The plan joined on, plus add-ons that count (`joined`).
    Joined,
    /// The plan joined on only: no add-ons, support or otherwise (`plan_only`).
    PlanOnly,
}

/// Setting `commission.upgrades`: do later changes count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpgradeRule {
    /// A later non-support change counts only if a support period covered its start date
    /// (`with_support`).
    WithSupport,
    /// No later non-support change ever counts (`never`).
    Never,
}

/// Setting `commission.paid`: which months earn commission.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaidRule {
    /// Every paid month (`every_month`).
    EveryMonth,
    /// Only the month the client joined in (`first_month_only`). Support pay is not affected.
    FirstMonthOnly,
}

/// The settings the engine reads. Passed in, never read from a store here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// Basis points per step, in [`Step::index`] order (brought in, yes, payment). 1000 = 10%.
    pub step_bps: [u32; 3],
    /// Flat monthly support pay in cents (`support.pay_cents`).
    pub support_cents: i64,
    /// Days in a month for absence and cover math (`billing.month_days`, 30). Carried for
    /// Task 23; the stream engine itself does not divide by it.
    pub month_days: u32,
    /// `commission.upgrades`.
    pub upgrades: UpgradeRule,
    /// `commission.paid`.
    pub paid: PaidRule,
    /// `commission.base`.
    pub base: BaseRule,
}

/// One line the client is billed: the plan or an add-on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BillingItem {
    /// Monthly price in cents.
    pub price_cents: i64,
    /// First day it applies (counts from this day, no part month maths).
    pub started_on: NaiveDate,
    /// Last day it applied, if it has ended.
    pub ended_on: Option<NaiveDate>,
    /// True for the support add-on.
    pub is_support: bool,
}

/// A stretch of days a supporter looked after the client. `ended_on` is the last day, inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SupportPeriod {
    /// First day of support.
    pub started_on: NaiveDate,
    /// Last day of support, or `None` while it continues.
    pub ended_on: Option<NaiveDate>,
}

/// A live (not reversed) step credit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Credit {
    /// Who holds the step.
    pub entrepreneur_id: Uuid,
    /// Which step.
    pub step: Step,
}

/// Everything the engine needs about one client in one month.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BusinessMonth {
    /// The client.
    pub business_id: Uuid,
    /// First day of the Johannesburg calendar month being worked out.
    pub month_start: NaiveDate,
    /// The Johannesburg dates of payments of state paid. Several in a month count once;
    /// payments outside the month are ignored.
    pub payments_in_month: Vec<NaiveDate>,
    /// The client's billing items (plan and add-ons), including ended ones.
    pub items: Vec<BillingItem>,
    /// The day the client joined. Items starting on or before it are the joined package.
    pub joined_on: NaiveDate,
    /// When a supporter looked after the client.
    pub support_periods: Vec<SupportPeriod>,
    /// Live step credits.
    pub credits: Vec<Credit>,
    /// The primary supporter this month, if any.
    pub supporter: Option<Uuid>,
}

/// What kind of stream a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamKind {
    /// Step commission.
    Commission,
    /// Flat support pay.
    Support,
}

/// The working behind a stream, so a statement can print it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Basis {
    /// Basis points applied (0 for support).
    pub bps: u32,
    /// The base in cents the bps were applied to (0 for support).
    pub base_cents: i64,
    /// The items that made up the base, in input order.
    pub counted_items: Vec<BillingItem>,
    /// The steps the person holds, in step order (empty for support).
    pub steps: Vec<Step>,
}

/// One entrepreneur's full-month amount from one client, before absence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stream {
    /// Who earns it.
    pub entrepreneur_id: Uuid,
    /// From which client.
    pub business_id: Uuid,
    /// Commission or support.
    pub kind: StreamKind,
    /// The full month amount in cents.
    pub monthly_cents: i64,
    /// How it was worked out.
    pub basis: Basis,
}

fn covers(period: &SupportPeriod, day: NaiveDate) -> bool {
    day >= period.started_on && period.ended_on.is_none_or(|end| day <= end)
}

/// The first day of the month after `month_start`'s month.
fn next_month_start(month_start: NaiveDate) -> NaiveDate {
    let (year, month) = (month_start.year(), month_start.month());
    let (y, m) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(y, m, 1).unwrap_or(month_start)
}

/// Does `item` count towards the base in this month?
fn item_counts(
    rules: &Rules,
    month: &BusinessMonth,
    item: &BillingItem,
    month_end: NaiveDate,
) -> bool {
    if item.started_on > month_end {
        return false;
    }
    // The plan or add-on must still be in force on the last day of the month, so a swapped
    // plan is counted once (the new one), not twice.
    if item.ended_on.is_some_and(|end| end < month_end) {
        return false;
    }
    let in_joined_package = item.started_on <= month.joined_on;
    match rules.base {
        BaseRule::PlanOnly => in_joined_package && !item.is_support,
        BaseRule::Joined => {
            if in_joined_package {
                return true;
            }
            if item.is_support {
                // The support add-on counts the day it starts.
                return true;
            }
            match rules.upgrades {
                UpgradeRule::Never => false,
                UpgradeRule::WithSupport => month
                    .support_periods
                    .iter()
                    .any(|period| covers(period, item.started_on)),
            }
        }
    }
}

/// The streams one client produces in one month: one commission stream per entrepreneur who
/// holds at least one step, plus one support stream for the primary supporter.
///
/// Order is stable: commission streams by entrepreneur id, then the support stream.
/// A client with no paid payment in the month produces nothing. Zero amounts are not emitted.
pub fn stream_lines(rules: &Rules, month: &BusinessMonth) -> Vec<Stream> {
    let month_end = next_month_start(month.month_start)
        .pred_opt()
        .unwrap_or(month.month_start);
    let paid_in_month = month
        .payments_in_month
        .iter()
        .any(|day| *day >= month.month_start && *day <= month_end);
    if !paid_in_month {
        return Vec::new();
    }

    let counted: Vec<BillingItem> = month
        .items
        .iter()
        .filter(|item| item_counts(rules, month, item, month_end))
        .copied()
        .collect();
    let base_cents: i64 = counted
        .iter()
        .fold(0_i64, |sum, item| sum.saturating_add(item.price_cents));

    let first_month = month.joined_on.year() == month.month_start.year()
        && month.joined_on.month() == month.month_start.month();
    let commission_allowed = match rules.paid {
        PaidRule::EveryMonth => true,
        PaidRule::FirstMonthOnly => first_month,
    };

    let mut lines = Vec::new();
    if commission_allowed {
        let mut holders: Vec<(Uuid, [bool; 3])> = Vec::new();
        for credit in &month.credits {
            let slot = match holders
                .iter()
                .position(|(id, _)| *id == credit.entrepreneur_id)
            {
                Some(slot) => slot,
                None => {
                    holders.push((credit.entrepreneur_id, [false; 3]));
                    holders.len() - 1
                }
            };
            holders[slot].1[credit.step.index()] = true;
        }
        holders.sort_by_key(|(id, _)| *id);
        for (entrepreneur_id, held) in holders {
            let steps: Vec<Step> = [Step::BroughtIn, Step::GotYes, Step::GotPayment]
                .into_iter()
                .filter(|step| held[step.index()])
                .collect();
            let bps: u32 = steps.iter().fold(0_u32, |sum, step| {
                sum.saturating_add(rules.step_bps[step.index()])
            });
            let monthly_cents = pct_bps(base_cents, bps);
            if bps == 0 || monthly_cents == 0 {
                continue;
            }
            lines.push(Stream {
                entrepreneur_id,
                business_id: month.business_id,
                kind: StreamKind::Commission,
                monthly_cents,
                basis: Basis {
                    bps,
                    base_cents,
                    counted_items: counted.clone(),
                    steps,
                },
            });
        }
    }

    if let Some(supporter) = month.supporter {
        if rules.support_cents != 0 {
            lines.push(Stream {
                entrepreneur_id: supporter,
                business_id: month.business_id,
                kind: StreamKind::Support,
                monthly_cents: rules.support_cents,
                basis: Basis {
                    bps: 0,
                    base_cents: 0,
                    counted_items: Vec::new(),
                    steps: Vec::new(),
                },
            });
        }
    }
    lines
}

#[cfg(test)]
#[path = "commission_tests.rs"]
mod tests;
