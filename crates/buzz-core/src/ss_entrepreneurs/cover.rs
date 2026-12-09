//! Cover days: what a person earns for covering an absent colleague.
//!
//! Someone who covers earns, for each (day, business) on which they have evidence (a recorded
//! call, a chat reply to the client, a change) and on which the absent colleague was away,
//! the absent person's full monthly amount on that client divided by the month divisor,
//! rounded half up per day. Nothing is paid when Success covers.
//!
//! Pure: evidence arrives already filtered to the absent person's clients. Days are
//! Johannesburg calendar days.

use std::collections::BTreeSet;

use chrono::{DateTime, NaiveDate, Utc};
use chrono_tz::Africa::Johannesburg;
use uuid::Uuid;

use super::absence::Window;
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

/// What one cover day pays: `absent_monthly / month_days` half up for another person, 0 when
/// Success covers. `absent_monthly` is the absent person's full monthly amount on that client.
pub fn pay(absent_monthly: i64, covered_by: CoveredBy, month_days: u32) -> i64 {
    match covered_by {
        CoveredBy::Another => div_half_up(absent_monthly, i64::from(month_days)),
        CoveredBy::Success => 0,
    }
}

#[cfg(test)]
#[path = "cover_tests.rs"]
mod tests;
