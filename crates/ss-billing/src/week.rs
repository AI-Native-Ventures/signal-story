use chrono::{Datelike, Duration, NaiveDate};
use serde::Serialize;

/// A calendar month, for example December 2026.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub struct YearMonth {
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
}

/// The post-week label of the Monday-to-Sunday week that contains `week_start`
/// (any day of the week works): its month and its number in that month.
///
/// A week belongs to the month of its Thursday, so every week sits in exactly
/// one month. The number is 1 for the first Thursday of the month, up to 5.
/// Monday 30 Nov 2026 is week 1 of December; Monday 4 Jan 2027 is week 1 of
/// January.
pub fn post_week_label(week_start: NaiveDate) -> (YearMonth, u8) {
    let back = i64::from(week_start.weekday().num_days_from_monday());
    let thursday = week_start - Duration::days(back) + Duration::days(3);
    let number = u8::try_from((thursday.day() - 1) / 7 + 1).unwrap_or(5);
    (
        YearMonth {
            year: thursday.year(),
            month: thursday.month(),
        },
        number,
    )
}
