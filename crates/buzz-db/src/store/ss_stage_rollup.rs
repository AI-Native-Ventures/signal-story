//! The board's funnel: how many businesses first entered each stage in a period, and how many of
//! those went on to enter the next stage (`ss_stage_rollup`, migration 1115).
//!
//! # Meaning (ruling R148)
//!
//! This is the plan's cohort rule (`buzz_core::ss::stage::move_on_percent`), kept per business:
//! of the businesses that FIRST entered stage X on a day in the period, the share that has
//! entered the next stage by now. A business counts once per stage however often it bounces
//! (only its first entry into X is counted), and the move-on is booked on the day of that first
//! entry, not on the day it moved. So `moved_on <= entered` in every row, by construction, and a
//! business that entered X before the period is in neither number.
//!
//! # Days (ruling R149)
//!
//! A day is a Johannesburg day (Africa/Johannesburg, UTC+2 all year, no daylight saving).
//!
//! # Cost shape (ruling R150)
//!
//! The table keeps three grains, written by the same trigger: `d` one row per day, campaign and
//! stage; `w` the same per week (Monday); `t` all-time totals per campaign and stage. A period
//! reads whole weeks from `w` and only the days at its two edges from `d` (at most 12 days), and
//! "all" reads `t` (at most 6 rows per campaign). At ten times launch (1,000 campaigns, about
//! 6,000 rows per week) that is about 13 weeks plus 12 days for 90 days, instead of 90 days.
//! The trigger runs once per INSERT statement over its whole batch: a few index probes per event
//! and one upsert of the rows the batch touches.

use chrono::{DateTime, Datelike, Duration, NaiveDate, Utc};
use sqlx::{FromRow, PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

use super::ss_stage_events::BoardFilter;

/// How many businesses of one campaign (or of none) first entered each board stage in the
/// period, and how many of those have entered the next stage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, FromRow)]
pub struct FunnelRow {
    /// The campaign, `None` for businesses no campaign found.
    pub campaign_id: Option<Uuid>,
    /// First entered Not contacted.
    pub entered_not_contacted: i64,
    /// First entered Offer sent.
    pub entered_offer_sent: i64,
    /// First entered Said Build it.
    pub entered_said_build_it: i64,
    /// First entered Preview sent.
    pub entered_preview_sent: i64,
    /// First entered Opened, not paying.
    pub entered_opened_not_paying: i64,
    /// First entered Paying.
    pub entered_paying: i64,
    /// Of those that entered Not contacted: entered Offer sent.
    pub moved_not_contacted: i64,
    /// Of those that entered Offer sent: entered Said Build it.
    pub moved_offer_sent: i64,
    /// Of those that entered Said Build it: entered Preview sent.
    pub moved_said_build_it: i64,
    /// Of those that entered Preview sent: entered Opened, not paying.
    pub moved_preview_sent: i64,
    /// Of those that entered Opened, not paying: entered Paying.
    pub moved_opened_not_paying: i64,
}

const FUNNEL_STAGES: [&str; 6] = [
    "not_contacted",
    "offer_sent",
    "said_build_it",
    "preview_sent",
    "opened_not_paying",
    "paying",
];

/// The campaign key the rollup uses for a business no campaign found.
const NO_CAMPAIGN: &str = "00000000-0000-0000-0000-000000000000";

/// The Johannesburg day an instant falls on. South Africa has no daylight saving, so this is a
/// fixed two hours ahead of UTC.
pub fn johannesburg_date(at: DateTime<Utc>) -> NaiveDate {
    (at + Duration::hours(2)).date_naive()
}

/// Which rollup rows make up a period: the day rows at its edges, the week rows in its middle, or
/// the all-time totals.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollupWindow {
    /// The first Johannesburg day of the period (`None`: all time).
    pub start: Option<NaiveDate>,
    /// Inclusive day ranges to read from the `d` rows.
    pub days: Vec<(NaiveDate, NaiveDate)>,
    /// Inclusive range of week starts (Mondays) to read from the `w` rows.
    pub weeks: Option<(NaiveDate, NaiveDate)>,
}

impl RollupWindow {
    /// The last `days` Johannesburg days ending today, today included (`None`: all time).
    pub fn ending(today: NaiveDate, days: Option<i64>) -> Self {
        let Some(n) = days else {
            return Self {
                start: None,
                days: Vec::new(),
                weeks: None,
            };
        };
        let start = today - Duration::days((n - 1).max(0));
        // The first Monday on or after the start, and the last Sunday on or before today.
        let first_monday =
            start + Duration::days(i64::from((7 - start.weekday().num_days_from_monday()) % 7));
        let last_sunday =
            today - Duration::days(i64::from((today.weekday().num_days_from_monday() + 1) % 7));
        if first_monday + Duration::days(6) > last_sunday {
            return Self {
                start: Some(start),
                days: vec![(start, today)],
                weeks: None,
            };
        }
        let mut days = Vec::new();
        if start < first_monday {
            days.push((start, first_monday - Duration::days(1)));
        }
        if last_sunday < today {
            days.push((last_sunday + Duration::days(1), today));
        }
        Self {
            start: Some(start),
            days,
            weeks: Some((first_monday, last_sunday - Duration::days(6))),
        }
    }
}

/// The funnel of the period, one row per campaign (and one for no campaign).
///
/// With no entrepreneur filter it reads `ss_stage_rollup`; with one it reads that entrepreneur's
/// businesses and their events, per business (a few rows: the entrepreneur index, then the
/// business index of `ss_stage_events`).
pub async fn funnel(
    conn: &mut PgConnection,
    filter: BoardFilter,
    window: &RollupWindow,
) -> Result<Vec<FunnelRow>, sqlx::Error> {
    funnel_query("", filter, window)
        .build_query_as()
        .fetch_all(&mut *conn)
        .await
}

pub(crate) fn funnel_query(
    prefix: &str,
    filter: BoardFilter,
    window: &RollupWindow,
) -> QueryBuilder<Postgres> {
    let mut q: QueryBuilder<Postgres> = QueryBuilder::new(prefix);
    if filter.entrepreneur.is_some() {
        per_business(&mut q, filter, window);
    } else {
        from_rollup(&mut q, filter, window);
    }
    q
}

fn from_rollup(q: &mut QueryBuilder<Postgres>, filter: BoardFilter, window: &RollupWindow) {
    q.push(format!(
        "SELECT nullif(r.campaign_key, '{NO_CAMPAIGN}'::uuid) AS campaign_id"
    ));
    for stage in FUNNEL_STAGES {
        q.push(format!(
            ", coalesce(sum(r.entered) FILTER (WHERE r.stage = '{stage}'), 0)::bigint \
             AS entered_{stage}"
        ));
    }
    for stage in &FUNNEL_STAGES[..5] {
        q.push(format!(
            ", coalesce(sum(r.moved_on) FILTER (WHERE r.stage = '{stage}'), 0)::bigint \
             AS moved_{stage}"
        ));
    }
    q.push(" FROM ss_stage_rollup r WHERE (");
    if window.start.is_none() {
        q.push("r.grain = 't'");
    } else {
        let mut first = true;
        for (from, to) in &window.days {
            if !first {
                q.push(" OR ");
            }
            first = false;
            q.push("(r.grain = 'd' AND r.bucket BETWEEN ")
                .push_bind(*from)
                .push(" AND ")
                .push_bind(*to)
                .push(")");
        }
        if let Some((from, to)) = window.weeks {
            if !first {
                q.push(" OR ");
            }
            q.push("(r.grain = 'w' AND r.bucket BETWEEN ")
                .push_bind(from)
                .push(" AND ")
                .push_bind(to)
                .push(")");
        }
    }
    q.push(")");
    if let Some(campaign) = filter.campaign {
        q.push(" AND r.campaign_key = ").push_bind(campaign);
    }
    q.push(" GROUP BY r.campaign_key");
}

fn per_business(q: &mut QueryBuilder<Postgres>, filter: BoardFilter, window: &RollupWindow) {
    q.push("WITH f AS (SELECT b.campaign_id, e.business_id");
    for stage in FUNNEL_STAGES {
        q.push(format!(
            ", (array_agg(e.at ORDER BY e.id) FILTER (WHERE e.to_stage = '{stage}'))[1] AS at_{stage}"
        ));
    }
    q.push(
        " FROM ss_businesses b JOIN ss_stage_events e ON e.business_id = b.id \
          WHERE b.accepted_at IS NOT NULL AND ss_stage_rank(e.to_stage) > 0",
    );
    if let Some(entrepreneur) = filter.entrepreneur {
        q.push(" AND b.entrepreneur_id = ").push_bind(entrepreneur);
    }
    if let Some(campaign) = filter.campaign {
        q.push(" AND b.campaign_id = ").push_bind(campaign);
    }
    q.push(" GROUP BY b.campaign_id, e.business_id) SELECT f.campaign_id");
    let in_period = |q: &mut QueryBuilder<Postgres>, stage: &str| {
        q.push(format!("f.at_{stage} IS NOT NULL"));
        if let Some(start) = window.start {
            q.push(format!(
                " AND (f.at_{stage} AT TIME ZONE 'Africa/Johannesburg')::date >= "
            ))
            .push_bind(start);
        }
    };
    for stage in FUNNEL_STAGES {
        q.push(", count(*) FILTER (WHERE ");
        in_period(q, stage);
        q.push(format!(") AS entered_{stage}"));
    }
    for (n, stage) in FUNNEL_STAGES[..5].iter().enumerate() {
        q.push(", count(*) FILTER (WHERE ");
        in_period(q, stage);
        q.push(format!(
            " AND f.at_{} IS NOT NULL) AS moved_{stage}",
            FUNNEL_STAGES[n + 1]
        ));
    }
    q.push(" FROM f GROUP BY f.campaign_id");
}

/// Rebuild the whole rollup from the stage events (`ss_stage_rollup_rebuild()`): the same rows
/// the trigger keeps, from scratch, in one set-based statement. For a repair, and for the test
/// that proves the two agree. Run it while no card is moving. Returns the rows written.
pub async fn rebuild(conn: &mut PgConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT ss_stage_rollup_rebuild()")
        .fetch_one(&mut *conn)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    /// The funnel's stage names are the board stages of `buzz_core`, in the same order (the SQL
    /// side is compared with the same list by `sql_stage_order_equals_the_rust_order`).
    #[test]
    fn funnel_stages_are_the_board_stages_in_order() {
        use buzz_core::ss::stage::Stage;
        let board: Vec<&str> = Stage::ALL
            .iter()
            .filter(|s| **s != Stage::Lost)
            .map(|s| s.as_str())
            .collect();
        assert_eq!(FUNNEL_STAGES.to_vec(), board);
    }

    #[test]
    fn johannesburg_day_turns_at_two_in_the_morning_utc_plus_two() {
        let at = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        // 23:30 local on the 9th is 21:30 UTC; 00:30 local on the 10th is 22:30 UTC.
        assert_eq!(
            johannesburg_date(at("2026-12-09T21:30:00Z")),
            d(2026, 12, 9)
        );
        assert_eq!(
            johannesburg_date(at("2026-12-09T21:59:59Z")),
            d(2026, 12, 9)
        );
        assert_eq!(
            johannesburg_date(at("2026-12-09T22:00:00Z")),
            d(2026, 12, 10)
        );
        assert_eq!(
            johannesburg_date(at("2026-12-09T22:30:00Z")),
            d(2026, 12, 10)
        );
    }

    #[test]
    fn short_periods_read_days_only() {
        // Wednesday 9 Dec 2026.
        let today = d(2026, 12, 9);
        let w = RollupWindow::ending(today, Some(7));
        assert_eq!(w.start, Some(d(2026, 12, 3)));
        assert_eq!(w.days, vec![(d(2026, 12, 3), today)]);
        assert_eq!(w.weeks, None);
        let w = RollupWindow::ending(today, Some(1));
        assert_eq!(w.days, vec![(today, today)]);
    }

    #[test]
    fn long_periods_read_whole_weeks_and_the_edges() {
        let today = d(2026, 12, 9); // Wednesday
        let w = RollupWindow::ending(today, Some(90));
        assert_eq!(w.start, Some(d(2026, 9, 11))); // Friday
                                                   // Edge days up to the first Monday and from the last Sunday.
        assert_eq!(
            w.days,
            vec![
                (d(2026, 9, 11), d(2026, 9, 13)),
                (d(2026, 12, 7), d(2026, 12, 9))
            ]
        );
        assert_eq!(w.weeks, Some((d(2026, 9, 14), d(2026, 11, 30))));
        // Every day of the period is read exactly once.
        let mut covered = 0;
        for (a, b) in &w.days {
            covered += (*b - *a).num_days() + 1;
        }
        let (a, b) = w.weeks.unwrap();
        covered += (b - a).num_days() + 7;
        assert_eq!(covered, 90);
    }

    #[test]
    fn a_period_that_starts_on_a_monday_and_ends_on_a_sunday_is_all_weeks() {
        let today = d(2026, 12, 13); // Sunday
        let w = RollupWindow::ending(today, Some(14));
        assert_eq!(w.start, Some(d(2026, 11, 30)));
        assert!(w.days.is_empty());
        assert_eq!(w.weeks, Some((d(2026, 11, 30), d(2026, 12, 7))));
    }

    #[test]
    fn all_time_reads_the_totals() {
        let w = RollupWindow::ending(d(2026, 12, 9), None);
        assert_eq!(w.start, None);
        assert!(w.days.is_empty() && w.weeks.is_none());
    }

    #[test]
    fn every_period_covers_exactly_its_days() {
        for today in [
            d(2026, 12, 9),
            d(2026, 12, 13),
            d(2026, 12, 14),
            d(2027, 1, 1),
        ] {
            for n in 1..=200 {
                let w = RollupWindow::ending(today, Some(n));
                let mut covered = 0;
                for (a, b) in &w.days {
                    assert!(a <= b);
                    covered += (*b - *a).num_days() + 1;
                }
                if let Some((a, b)) = w.weeks {
                    assert_eq!(a.weekday().num_days_from_monday(), 0);
                    assert!(a <= b);
                    covered += (b - a).num_days() + 7;
                }
                assert_eq!(covered, n, "{n} days ending {today}");
            }
        }
    }
}
