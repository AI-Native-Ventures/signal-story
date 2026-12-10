//! Phase 2 runtime rules for the Mac job queue and the test switches.
//!
//! Pure data and pure functions, like [`super::settings`]: the typed keys the job queue and the
//! test mode and test clock read (the job lease, the global and per-agent test mode switches, the
//! global test clock offset), and the Johannesburg day the daily job cap counts in.
//!
//! These keys are chained into the one registry in [`super::settings`]. Reading and changing them
//! is the Phase 1 machinery in the relay (`settings::get` and `settings::set_in_tx`).

use chrono::{DateTime, Duration, TimeZone, Utc};
use chrono_tz::Africa::Johannesburg;
use serde_json::json;

use super::jobs::AgentSlug;
use super::settings::{SettingDef, SettingKind};

/// How long a claimed job's lease lasts, in minutes. A heartbeat renews it.
pub const JOB_LEASE_MINUTES_KEY: &str = "jobs.lease_minutes";
/// The global test mode switch.
pub const TESTMODE_GLOBAL_KEY: &str = "testmode.global";
/// The global test clock offset in seconds (dev and canary only).
pub const TEST_CLOCK_OFFSET_KEY: &str = "test.clock_offset_seconds";

/// The largest test clock offset either way: ten years of seconds.
pub const MAX_CLOCK_OFFSET_SECONDS: i64 = 315_360_000;

/// The per-agent test mode key, for example `testmode.agent.scout`.
pub fn testmode_agent_key(agent: AgentSlug) -> &'static str {
    match agent {
        AgentSlug::Scout => "testmode.agent.scout",
        AgentSlug::Messenger => "testmode.agent.messenger",
        AgentSlug::Designer => "testmode.agent.designer",
        AgentSlug::Support => "testmode.agent.support",
        AgentSlug::Success => "testmode.agent.success",
        AgentSlug::Publisher => "testmode.agent.publisher",
        AgentSlug::Bookkeeper => "testmode.agent.bookkeeper",
    }
}

/// Every agent, in the order the seven are listed everywhere.
pub const ALL_AGENTS: [AgentSlug; 7] = [
    AgentSlug::Scout,
    AgentSlug::Messenger,
    AgentSlug::Designer,
    AgentSlug::Support,
    AgentSlug::Success,
    AgentSlug::Publisher,
    AgentSlug::Bookkeeper,
];

/// The settings this module owns: the job lease, the test mode switches and the test clock
/// offset.
pub fn defs() -> Vec<SettingDef> {
    let mut all = vec![
        SettingDef {
            key: JOB_LEASE_MINUTES_KEY,
            kind: SettingKind::Int { min: 1, max: 120 },
            default: json!(10),
        },
        SettingDef {
            key: TESTMODE_GLOBAL_KEY,
            kind: SettingKind::Bool,
            default: json!(false),
        },
    ];
    for agent in ALL_AGENTS {
        all.push(SettingDef {
            key: testmode_agent_key(agent),
            kind: SettingKind::Bool,
            default: json!(false),
        });
    }
    all.push(SettingDef {
        key: TEST_CLOCK_OFFSET_KEY,
        kind: SettingKind::Int {
            min: -MAX_CLOCK_OFFSET_SECONDS,
            max: MAX_CLOCK_OFFSET_SECONDS,
        },
        default: json!(0),
    });
    all
}

/// The start of the Johannesburg day that contains `now`: 00:00 local, as a UTC instant.
/// Johannesburg has no daylight saving, so that is 22:00 UTC the evening before.
pub fn johannesburg_day_start(now: DateTime<Utc>) -> DateTime<Utc> {
    let local_date = now.with_timezone(&Johannesburg).date_naive();
    Johannesburg
        .from_local_datetime(&local_date.and_time(chrono::NaiveTime::MIN))
        .earliest()
        .map(|t| t.with_timezone(&Utc))
        // Midnight always exists in Johannesburg; falling back to a day before `now` keeps the
        // function total.
        .unwrap_or_else(|| now - Duration::hours(24))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ss::settings as registry;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s)
            .expect("a date")
            .with_timezone(&Utc)
    }

    #[test]
    fn the_day_starts_at_midnight_johannesburg() {
        // 21:59:59 UTC is still 23:59:59 on the 9th in Johannesburg; 22:00:00 UTC is the 10th.
        assert_eq!(
            johannesburg_day_start(at("2026-12-09T21:59:59Z")),
            at("2026-12-08T22:00:00Z")
        );
        assert_eq!(
            johannesburg_day_start(at("2026-12-09T22:00:00Z")),
            at("2026-12-09T22:00:00Z")
        );
        assert_eq!(
            johannesburg_day_start(at("2026-12-10T08:30:00Z")),
            at("2026-12-09T22:00:00Z")
        );
    }

    #[test]
    fn every_agent_has_its_own_test_mode_key() {
        let mut keys: Vec<&str> = ALL_AGENTS.iter().map(|a| testmode_agent_key(*a)).collect();
        for (agent, key) in ALL_AGENTS.iter().zip(&keys) {
            assert_eq!(*key, format!("testmode.agent.{}", agent.as_str()));
        }
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), 7);
    }

    #[test]
    fn defaults_are_off_and_ten_minutes() {
        let defs = defs();
        assert_eq!(defs.len(), 10);
        for d in &defs {
            match d.key {
                JOB_LEASE_MINUTES_KEY => assert_eq!(d.default, json!(10)),
                TEST_CLOCK_OFFSET_KEY => assert_eq!(d.default, json!(0)),
                _ => assert_eq!(d.default, json!(false), "{}", d.key),
            }
        }
    }

    /// Guard: the chain in `settings::DEFS`. Every key here is reachable through the shared
    /// registry with the kind and default this module gives it.
    #[test]
    fn every_key_is_in_the_shared_registry() {
        for own in defs() {
            let shared = registry::def(own.key)
                .unwrap_or_else(|| panic!("{} is not in settings::defs()", own.key));
            assert_eq!(shared, &own, "{}", own.key);
        }
    }
}
