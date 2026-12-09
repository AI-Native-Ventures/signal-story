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
/// Success covers. `absent_monthly` is the absent person's full monthly amount on that client
/// and is never negative: a reversal negates the stored cents, it never calls this. To pay a
/// whole business in a month use [`business_pay`], which also applies the per business cap.
pub fn pay(absent_monthly: i64, covered_by: CoveredBy, month_days: u32) -> i64 {
    match covered_by {
        CoveredBy::Another => div_half_up(absent_monthly, i64::from(month_days)),
        CoveredBy::Success => 0,
    }
}

/// Why a business total could not be worked out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PayError {
    /// The absent person's monthly amount is negative. Amounts here are never negative: a
    /// reversal negates the stored cents and is never recomputed (see `div_half_up`).
    #[error("the monthly amount is negative")]
    NegativeAmount,
    /// The cover days belong to more than one business. The cap is per business, so call
    /// once per business.
    #[error("cover days from more than one business")]
    MixedBusinesses,
}

/// What each person is paid for covering one business in one month, with the cap that the sum
/// is never above the absent person's full monthly amount (`absent_monthly`, never negative).
///
/// `cover_days` are the capped days of that one business and month (from [`days_in_month`]).
/// Each person earns [`pay`] per day, rounded half up per day (so 2 days of R800 are 5334).
/// Per day rounding can push the sum a few cents over the monthly amount (30 days of R800 would
/// be 80010); the excess is taken off the person whose last cover day is latest, then, if
/// needed, the next latest, and so on. Ties on the last day go to the lowest person id, so the
/// answer never depends on input order.
///
/// Returns one `(person, cents)` per person with cover days, sorted by person id. Success
/// covering pays everyone 0. Call once per business: the cap is per business, never per person.
pub fn business_pay(
    absent_monthly: i64,
    covered_by: CoveredBy,
    month_days: u32,
    cover_days: &[CoverDay],
) -> Result<Vec<(Uuid, i64)>, PayError> {
    if absent_monthly < 0 {
        return Err(PayError::NegativeAmount);
    }
    if let Some(first) = cover_days.first() {
        if cover_days
            .iter()
            .any(|cover| cover.business != first.business)
        {
            return Err(PayError::MixedBusinesses);
        }
    }
    let per_day = pay(absent_monthly, covered_by, month_days);

    // Per person: how many days and the latest one.
    let mut people: BTreeMap<Uuid, (u32, NaiveDate)> = BTreeMap::new();
    for cover in cover_days {
        let entry = people.entry(cover.who).or_insert((0, cover.day));
        entry.0 = entry.0.saturating_add(1);
        entry.1 = entry.1.max(cover.day);
    }
    let mut paid: BTreeMap<Uuid, i64> = people
        .iter()
        .map(|(who, (days, _))| (*who, per_day.saturating_mul(i64::from(*days))))
        .collect();

    let total: i64 = paid
        .values()
        .fold(0_i64, |sum, cents| sum.saturating_add(*cents));
    let mut excess = total.saturating_sub(absent_monthly).max(0);
    if excess > 0 {
        // Latest last cover day first, then the lowest person id.
        let mut order: Vec<(Uuid, NaiveDate)> = people
            .iter()
            .map(|(who, (_, last))| (*who, *last))
            .collect();
        order.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        for (who, _) in order {
            if excess == 0 {
                break;
            }
            if let Some(cents) = paid.get_mut(&who) {
                let take = min(excess, *cents);
                *cents -= take;
                excess -= take;
            }
        }
    }
    Ok(paid.into_iter().collect())
}

#[cfg(test)]
#[path = "cover_tests.rs"]
mod tests;
