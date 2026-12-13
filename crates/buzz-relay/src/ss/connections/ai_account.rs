//! The AI account: the one connection that is measured on the Mac, not on the internet.
//!
//! The agents think through Claude Code or Codex, signed in on the agents' home computer. That
//! computer asks its runner a one word question every 30 minutes and sends the answer with its
//! heartbeat (`ss_computer_ai_status`, written by `computers.rs`). This check reads that answer;
//! it calls no outside service and holds no key.
//!
//! # What counts
//!
//! The account is healthy when **the agents' home computer** (`ss_agents.home_computer_id`)
//! reported `testOk` within the last [`FRESH_MINUTES`] minutes. A report from any other computer
//! (a laptop standing by) does not count while the office Mac is home: only home computers are
//! read, so the laptop's row is never looked at.
//!
//! The age is `now() - checked_at`: the time the runner was asked, not the time of the heartbeat.
//! A Mac that keeps repeating one old answer therefore goes stale on schedule. Both clocks are
//! trusted only so far: the age is computed on the database clock, and a report dated more than
//! [`CLOCK_AHEAD_SECONDS`] ahead of it is refused (`clock_off`), so a Mac with a wrong clock
//! cannot stay fresh for a day.
//!
//! # When it becomes a connection
//!
//! A new database starts with `ai_account` at `not_connected`, which the scheduler never checks.
//! There is no key to paste, so [`wake`] moves it to `checking` the first time a home computer
//! has a report (called from the heartbeat and when the agents get their home). From then on the
//! normal framework applies: the scheduler checks it every `connections.check_interval_minutes`,
//! a failure counts, and `connections.failures_before_attention` failures in a row (two) raise
//! the alert. A report that goes stale is therefore noticed on the second scheduled check after
//! the hour is up.
//!
//! # Failure codes
//!
//! `no_home_computer` (no agent has a home yet), `no_report` (the home computer has not sent an
//! AI result), `report_too_old`, `clock_off`, and the runner's own words when it answered badly:
//! `not_installed`, `not_signed_in`, `test_failed`, `timeout`.
//!
//! # Cost shape
//!
//! Tables: `ss_agents` 7 rows, `ss_computers` and `ss_computer_ai_status` tens of rows (one per
//! linked computer). The check is one statement: distinct homes out of 7 agent rows, then a
//! primary key probe on `ss_computers` and one on `ss_computer_ai_status` per distinct home, which
//! is one in practice. Work per check: 7 rows plus 2 probes, every 15 minutes. [`wake`] runs on a
//! heartbeat that carries an AI result (every 30 seconds per computer): the 7 agent rows, one
//! primary key probe of `ss_computer_ai_status` and one of `ss_connections` (15 rows). Measured
//! at 2,000 computers with a report each: 0.04 ms for the check, 0.05 ms for the wake.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool, Row};

use super::{CheckResult, ConnectionKind, HealthCheck};
use crate::ss::activity::{self, Actor, Entry, Target};

/// How long a passing report stays good, in minutes.
pub const FRESH_MINUTES: i64 = 60;

/// How far ahead of the database clock a report may be dated before it is refused, in seconds.
pub(crate) const CLOCK_AHEAD_SECONDS: f64 = 300.0;

/// The home computers' reports: one row per distinct home computer. The age is on the database
/// clock. Primary key probes only, after a read of the 7 agent rows.
pub(super) const REPORTS_SQL: &str = "\
    SELECT c.name AS computer_name, s.runner, s.test_ok, s.detail, s.checked_at, \
           extract(epoch FROM (now() - s.checked_at))::float8 AS age_seconds \
    FROM (SELECT DISTINCT home_computer_id FROM ss_agents WHERE home_computer_id IS NOT NULL) h \
    JOIN ss_computers c ON c.id = h.home_computer_id \
    LEFT JOIN ss_computer_ai_status s ON s.computer_id = c.id \
    ORDER BY c.name, c.id";

/// Move the account from `not_connected` to `checking` when a home computer has a report. Due at
/// once (`last_checked_at` NULL), so the scheduler's next tick evaluates it.
pub(super) const WAKE_SQL: &str = "\
    UPDATE ss_connections SET status = 'checking', last_checked_at = NULL \
    WHERE kind = 'ai_account' AND status = 'not_connected' \
      AND EXISTS (SELECT 1 FROM ss_agents a \
                  JOIN ss_computer_ai_status s ON s.computer_id = a.home_computer_id)";

/// One home computer and what it last reported.
#[derive(Debug, Clone, PartialEq)]
pub struct HomeReport {
    /// The computer's name.
    pub computer_name: String,
    /// What it reported, if anything.
    pub report: Option<Report>,
}

/// One AI result as the computer sent it.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// `claude_code` or `codex`.
    pub runner: String,
    /// The runner answered the test question.
    pub test_ok: bool,
    /// `ok`, `not_installed`, `not_signed_in`, `test_failed` or `timeout`.
    pub detail: String,
    /// When the runner was asked.
    pub checked_at: DateTime<Utc>,
    /// Seconds between `checked_at` and now, on the database clock (negative: dated ahead).
    pub age_seconds: f64,
}

fn failed(code: &str) -> CheckResult {
    CheckResult::Failed {
        code: code.to_owned(),
    }
}

/// What one home computer's report says: the detail to show, or why it does not pass.
fn judge_one(home: &HomeReport) -> Result<Value, &'static str> {
    let Some(report) = &home.report else {
        return Err("no_report");
    };
    if report.age_seconds < -CLOCK_AHEAD_SECONDS {
        return Err("clock_off");
    }
    if report.age_seconds > (FRESH_MINUTES * 60) as f64 {
        return Err("report_too_old");
    }
    if !report.test_ok {
        return Err(match report.detail.as_str() {
            "not_installed" => "not_installed",
            "not_signed_in" => "not_signed_in",
            "timeout" => "timeout",
            _ => "test_failed",
        });
    }
    // A passing test and a word other than `ok` contradict each other: it is not healthy.
    if report.detail != "ok" {
        return Err("test_failed");
    }
    Ok(json!({
        "runner": report.runner,
        "computerName": home.computer_name,
        "checkedAt": report.checked_at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    }))
}

/// The verdict for the agents' home computers. Healthy when any one of them has a fresh passing
/// report (in practice there is one home); otherwise the first one's reason.
pub fn judge(homes: &[HomeReport]) -> CheckResult {
    if homes.is_empty() {
        return failed("no_home_computer");
    }
    let mut first_reason = None;
    for home in homes {
        match judge_one(home) {
            Ok(detail) => return CheckResult::Ok { detail },
            Err(reason) => {
                first_reason.get_or_insert(reason);
            }
        }
    }
    failed(first_reason.unwrap_or("no_report"))
}

/// Read the home computers and what each reported.
pub async fn read_homes(pool: &PgPool) -> Result<Vec<HomeReport>, sqlx::Error> {
    let rows = sqlx::query(REPORTS_SQL).fetch_all(pool).await?;
    rows.iter()
        .map(|row| {
            let runner: Option<String> = row.try_get("runner")?;
            let report = match runner {
                None => None,
                Some(runner) => Some(Report {
                    runner,
                    test_ok: row.try_get("test_ok")?,
                    detail: row.try_get("detail")?,
                    checked_at: row.try_get("checked_at")?,
                    age_seconds: row.try_get("age_seconds")?,
                }),
            };
            Ok(HomeReport {
                computer_name: row.try_get("computer_name")?,
                report,
            })
        })
        .collect()
}

/// The check the scheduler runs for `ai_account`.
pub struct AiAccountCheck {
    pool: PgPool,
}

impl AiAccountCheck {
    /// A check that reads reports through `pool`.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl HealthCheck for AiAccountCheck {
    fn kind(&self) -> ConnectionKind {
        ConnectionKind::AiAccount
    }

    async fn check(&self, _secret: Option<&str>, _config: &Value) -> CheckResult {
        match read_homes(&self.pool).await {
            Ok(homes) => judge(&homes),
            Err(e) => {
                tracing::error!(error = %e, "could not read the AI reports");
                failed("database_error")
            }
        }
    }
}

/// Start checking the account once a home computer has an AI report: `not_connected` becomes
/// `checking`, due at once, with a `connection.connected` line from the system. Anything else is
/// left alone. Returns whether it changed. Runs inside the caller's transaction.
pub async fn wake(conn: &mut PgConnection) -> Result<bool, activity::ActivityError> {
    let moved = sqlx::query(WAKE_SQL)
        .execute(&mut *conn)
        .await?
        .rows_affected();
    if moved == 0 {
        return Ok(false);
    }
    activity::record(
        conn,
        Entry {
            actor: Actor::system(),
            action: "connection.connected",
            target: Target::new("connection", ConnectionKind::AiAccount.as_str()),
            details: json!({"kind": ConnectionKind::AiAccount.as_str(), "keyChanged": false}),
        },
    )
    .await?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(name: &str, test_ok: bool, detail: &str, age_seconds: f64) -> HomeReport {
        HomeReport {
            computer_name: name.to_owned(),
            report: Some(Report {
                runner: "claude_code".to_owned(),
                test_ok,
                detail: detail.to_owned(),
                checked_at: Utc::now(),
                age_seconds,
            }),
        }
    }

    fn code(result: CheckResult) -> String {
        match result {
            CheckResult::Failed { code } => code,
            CheckResult::Ok { detail } => panic!("expected a failure, got ok {detail}"),
        }
    }

    #[test]
    fn a_fresh_passing_report_is_healthy_and_names_the_runner_and_the_computer() {
        let result = judge(&[home("Office Mac", true, "ok", 120.0)]);
        let CheckResult::Ok { detail } = result else {
            panic!("expected ok");
        };
        assert_eq!(detail["runner"], "claude_code");
        assert_eq!(detail["computerName"], "Office Mac");
        assert!(detail["checkedAt"].as_str().unwrap().ends_with('Z'));
    }

    #[test]
    fn no_home_computer_no_report_and_an_old_report_each_fail_with_their_own_word() {
        assert_eq!(code(judge(&[])), "no_home_computer");
        let nothing = HomeReport {
            computer_name: "Office Mac".to_owned(),
            report: None,
        };
        assert_eq!(code(judge(&[nothing])), "no_report");
        assert_eq!(
            code(judge(&[home("Office Mac", true, "ok", 3601.0)])),
            "report_too_old"
        );
        // The hour is inclusive: 60 minutes exactly still counts.
        assert!(matches!(
            judge(&[home("Office Mac", true, "ok", 3600.0)]),
            CheckResult::Ok { .. }
        ));
    }

    #[test]
    fn a_report_dated_ahead_of_the_clock_does_not_count() {
        assert_eq!(
            code(judge(&[home("Office Mac", true, "ok", -301.0)])),
            "clock_off"
        );
        assert!(matches!(
            judge(&[home("Office Mac", true, "ok", -299.0)]),
            CheckResult::Ok { .. }
        ));
    }

    #[test]
    fn a_runner_that_answered_badly_is_named() {
        for detail in ["not_installed", "not_signed_in", "test_failed", "timeout"] {
            assert_eq!(
                code(judge(&[home("Office Mac", false, detail, 10.0)])),
                detail
            );
        }
        // A failing report with a word nobody knows is still a failed test, never a stored oddity.
        assert_eq!(
            code(judge(&[home("Office Mac", false, "ok", 10.0)])),
            "test_failed"
        );
        // And a passing test that says anything but ok is not healthy either.
        for detail in [
            "timeout",
            "not_installed",
            "not_signed_in",
            "test_failed",
            "?",
        ] {
            assert_eq!(
                code(judge(&[home("Office Mac", true, detail, 10.0)])),
                "test_failed",
                "{detail}"
            );
        }
    }

    #[test]
    fn one_good_home_is_enough_and_the_first_reason_is_kept_otherwise() {
        let bad = home("A", false, "timeout", 10.0);
        let good = home("B", true, "ok", 10.0);
        assert!(matches!(
            judge(&[bad.clone(), good]),
            CheckResult::Ok { .. }
        ));
        let worse = home("C", true, "ok", 99_999.0);
        assert_eq!(code(judge(&[bad, worse])), "timeout");
    }

    /// Every code this check can return is one the framework stores as is (not `check_failed`).
    #[test]
    fn every_failure_code_survives_cleaning() {
        for code in [
            "no_home_computer",
            "no_report",
            "report_too_old",
            "clock_off",
            "not_installed",
            "not_signed_in",
            "test_failed",
            "timeout",
            "database_error",
        ] {
            assert_eq!(super::super::clean_code(code), code);
        }
    }

    #[test]
    fn the_freshness_window_is_the_sixty_minutes_the_brief_names() {
        assert_eq!(FRESH_MINUTES, 60);
    }
}
