//! Cover days: what a person earns for covering an absent colleague.
//!
//! Someone who covers earns, for each (day, business) on which they have evidence (a recorded
//! call, a chat reply to the client, a change) and on which the absent colleague was away,
//! the absent person's full monthly amount on that client divided by the month divisor,
//! rounded half up per day. Nothing is paid when Success covers.
//!
//! Pure: evidence arrives already filtered to the absent person's clients. Days are
//! Johannesburg calendar days.

use std::cmp::min;
use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Africa::Johannesburg;
use uuid::Uuid;

use super::absence::{absent_days_in_month, month_range, Window};
use super::cents::div_half_up;

/// Setting `entrepreneurs.cover_pays`: who covers an absent person's clients.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoveredBy {
    /// Another entrepreneur, who is paid for the days they cover (`another`).
    Another,
    /// Signal Story's own staff: nobody is paid (`success`).
    Success,
}

/// One piece of evidence that a person did something for a client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// The person who covered.
    pub who: Uuid,
    /// The client business.
    pub business: Uuid,
    /// When they did it.
    pub at: DateTime<Utc>,
}

/// One paid cover day: one person, one business, one Johannesburg day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CoverDay {
    /// The person who covered.
    pub who: Uuid,
    /// The client business.
    pub business: Uuid,
    /// The Johannesburg calendar day.
    pub day: NaiveDate,
}

/// The cover days the evidence earns: one per (person, business, day) however many evidence
/// rows share it, and only for days inside an absent window. Sorted, with no repeats.
/// A day with no evidence is never a cover day.
pub fn days(evidence: &[Evidence], absent_windows: &[Window]) -> Vec<CoverDay> {
    let found: BTreeSet<CoverDay> = evidence
        .iter()
        .map(|row| CoverDay {
            who: row.who,
            business: row.business,
            day: row.at.with_timezone(&Johannesburg).date_naive(),
        })
        .filter(|cover| {
            absent_windows
                .iter()
                .any(|window| window.contains(cover.day))
        })
        .collect();
    found.into_iter().collect()
}

/// The cover days that count in one month, capped per business.
///
/// Takes the days [`days`] finds inside the month (`month_start` is a Johannesburg date in it,
/// normally its first day) and keeps, for each business, at most
/// `min(absent days in that month, month_days)` of them, earliest first (then by person, so the
/// result never depends on input order). The cap stops a month's cover pay from passing the
/// absent person's monthly amount.
///
/// `month_days` is the fixed divisor setting `billing.month_days` (30), never the calendar
/// length of the month: with every day of a 31-day month absent and covered, 30 days are kept.
/// The caller (Task 35) passes the setting. Sorted, with no repeats.
pub fn days_in_month(
    evidence: &[Evidence],
    absent_windows: &[Window],
    month_start: NaiveDate,
    month_days: u32,
) -> Vec<CoverDay> {
    let (from, to) = month_range(month_start);
    let cap = min(
        absent_days_in_month(absent_windows, month_start),
        month_days,
    ) as usize;
    let mut in_month: Vec<CoverDay> = days(evidence, absent_windows)
        .into_iter()
        .filter(|cover| from <= cover.day && cover.day < to)
        .collect();
    in_month.sort_unstable_by_key(|cover| (cover.business, cover.day, cover.who));
    let mut kept_per_business: BTreeMap<Uuid, usize> = BTreeMap::new();
    in_month.retain(|cover| {
        let kept = kept_per_business.entry(cover.business).or_insert(0);
        *kept += 1;
        *kept <= cap
    });
    in_month.sort_unstable();
    in_month
}

/// What one cover day pays: `absent_monthly / month_days` half up for another person, 0 when
/// Success covers. `absent_monthly` is the absent person's full monthly amount on that client.
pub fn pay(absent_monthly: i64, covered_by: CoveredBy, month_days: u32) -> i64 {
    match covered_by {
        CoveredBy::Another => div_half_up(absent_monthly, i64::from(month_days)),
        CoveredBy::Success => 0,
    }
}

/// What `cover_days` cover days on one client pay in all: `cover_days` times [`pay`], but never
/// more than the absent person's full monthly amount (each day rounds up on its own, so 30 days
/// of R800 would otherwise be 80010 cents). Success pays 0.
pub fn total_pay(
    absent_monthly: i64,
    covered_by: CoveredBy,
    month_days: u32,
    cover_days: u32,
) -> i64 {
    let total = pay(absent_monthly, covered_by, month_days).saturating_mul(i64::from(cover_days));
    if absent_monthly >= 0 {
        min(total, absent_monthly)
    } else {
        total
    }
}

#[cfg(test)]
#[path = "cover_tests.rs"]
mod tests;
