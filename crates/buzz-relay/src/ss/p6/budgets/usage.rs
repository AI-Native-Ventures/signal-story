//! The read model behind `GET /api/ss/budgets`: the seven agents with today's and this month's
//! jobs, and the totals the board draws above them.
//!
//! Cost shape: one grouped statement over the 7 agents and at most 31 x 7 usage rows, one probe
//! of one setting. No per-agent query.

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde_json::{json, Value};
use sqlx::PgConnection;

use buzz_core::ss::settings as registry;
use buzz_db::ss_p6::budgets::{budget_rows, BudgetRow};
use ss_p6_rules::budgets::day_key;

/// The agents in the order the board draws them.
pub const BOARD_ORDER: [&str; 7] = [
    "scout",
    "messenger",
    "designer",
    "support",
    "success",
    "publisher",
    "bookkeeper",
];

/// The first day of the Johannesburg month `today` is in.
pub fn month_start(today: NaiveDate) -> NaiveDate {
    today.with_day(1).unwrap_or(today)
}

fn agent_json(row: &BudgetRow) -> Value {
    json!({
        "slug": row.slug,
        "works": row.label,
        "window": row.kind,
        "on": row.is_on,
        "dailyJobCap": row.daily_job_cap,
        "jobsToday": row.jobs_today,
        "jobsThisMonth": row.jobs_month,
        "cappedAt": row.capped_at,
        "homeComputerName": row.home_computer_name,
    })
}

/// Build the page for the Johannesburg day `now` falls in.
pub async fn page(conn: &mut PgConnection, now: DateTime<Utc>) -> Result<Value, sqlx::Error> {
    let today = day_key(now);
    let mut rows = budget_rows(conn, today, month_start(today)).await?;
    rows.sort_by_key(|r| {
        BOARD_ORDER
            .iter()
            .position(|slug| *slug == r.slug)
            .unwrap_or(BOARD_ORDER.len())
    });
    let per_client = buzz_db::ss_settings::latest(conn, "budgets.jobs_per_client_per_day")
        .await?
        .map(|(_, value)| value)
        .or_else(|| registry::def("budgets.jobs_per_client_per_day").map(|d| d.default.clone()))
        .and_then(|v| v.as_i64())
        .unwrap_or(6);
    let jobs_today: i64 = rows.iter().map(|r| i64::from(r.jobs_today)).sum();
    // An agent that is switched off allows nothing today.
    let allowed: i64 = rows
        .iter()
        .filter(|r| r.is_on)
        .map(|r| i64::from(r.daily_job_cap))
        .sum();
    let capped_this_month: i64 = rows.iter().map(|r| r.capped_days).sum();
    let jobs_this_month: i64 = rows.iter().map(|r| r.jobs_month).sum();
    Ok(json!({
        "day": today.to_string(),
        "agents": rows.iter().map(agent_json).collect::<Vec<_>>(),
        "totals": {
            "jobsToday": jobs_today,
            "allowed": allowed,
            "cappedThisMonth": capped_this_month,
            "perClientPerDay": per_client,
        },
        "jobsThisMonth": jobs_this_month,
    }))
}
