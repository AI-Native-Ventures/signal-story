//! Phase 2 settings: sending, messages, discovery, pipeline and the job queue's poll and timeout
//! as typed, versioned keys (P2-T30); Phases 5 and 6 read `outreach.ignored_hours`,
//! `outreach.send_start` and `outreach.send_end` from here. The job lease, test mode and the test
//! clock keys are registered by `p2_runtime` (ruling R145), never here.
//!
//! Pure data and validation, like [`super::settings`]. Reading and changing a key is the Phase 1
//! machinery (`settings::get` and `settings::set_in_tx` in the relay), so a change is validated,
//! versioned and logged the same way for every key.
//!
//! Some keys carry a rule a plain kind cannot say. [`check`] holds those rules and the registry
//! runs it for every writer, not only for one route:
//!
//! * a time of day is `HH:MM` (24 hour, two digits);
//! * the send window may only narrow Colony's 08:00 to 18:00: neither end may leave it;
//! * the daily list is always approved by a person (`outreach.require_list_approval` cannot be
//!   false until Phase 6's stand-in rules exist, ruling R7);
//! * a stop word is 4 to 40 letters and spaces, so "no" cannot stop real replies (ruling R4).
//!

use std::sync::LazyLock;

use serde_json::{json, Value};

use super::replies::validate_stop_word;
use super::settings::{SettingDef, SettingKind, ValueError};

/// The earliest a message may be sent, as `HH:MM`: Colony's own window.
pub const WINDOW_EARLIEST: &str = "08:00";
/// The latest a message may be sent, as `HH:MM`.
pub const WINDOW_LATEST: &str = "18:00";

/// The stop words in force until an admin changes them (the board's five chips).
pub const DEFAULT_STOP_WORDS: &str = "Stop\nUnsubscribe\nRemove me\nYeka\nEmisa";

/// The 24 industries that fit now, as the Leads board draws them: the ids of Colony's taxonomy.
pub const DEFAULT_FITS_NOW_INDUSTRIES: &str = "food-beverage\nbeauty-wellness\nrepair-personal-services\nfurniture\nconstruction-trades\nhome-garden\nautomotive\nhospitality-accommodation\nevents-weddings\nretail\nhealthcare\nreal-estate\nsecurity-investigation\ncare-social-services\neducation-training\npets-animal-services\nfashion-accessories\nsports-recreation\ntravel-tourism\nlegal\naccounting-tax\nfacilities-property-services\nrental-leasing\narts-entertainment";

/// Most stop words an admin may keep (the list is read on every inbound reply).
pub const MAX_STOP_WORDS: usize = 50;

/// `HH:MM` as minutes since midnight. `None` unless it is exactly two digits, a colon and two
/// digits, hour 00 to 23 and minute 00 to 59.
pub fn parse_hhmm(text: &str) -> Option<u16> {
    let bytes = text.as_bytes();
    if bytes.len() != 5 || bytes[2] != b':' {
        return None;
    }
    let digits = |pair: &[u8]| -> Option<u16> {
        pair.iter()
            .all(u8::is_ascii_digit)
            .then(|| pair.iter().fold(0u16, |n, d| n * 10 + u16::from(d - b'0')))
    };
    let (hour, minute) = (digits(&bytes[..2])?, digits(&bytes[3..])?);
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

/// Minutes since midnight as `HH:MM`.
pub fn format_hhmm(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The non-empty lines of a setting that holds one item per line, trimmed.
pub fn lines(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect()
}

fn int(key: &'static str, min: i64, max: i64, default: i64) -> SettingDef {
    SettingDef {
        key,
        kind: SettingKind::Int { min, max },
        default: json!(default),
    }
}

fn cents(key: &'static str, default: i64) -> SettingDef {
    SettingDef {
        key,
        kind: SettingKind::Cents,
        default: json!(default),
    }
}

fn flag(key: &'static str, default: bool) -> SettingDef {
    SettingDef {
        key,
        kind: SettingKind::Bool,
        default: json!(default),
    }
}

fn text(key: &'static str, max_len: usize, default: &str) -> SettingDef {
    SettingDef {
        key,
        kind: SettingKind::Text { max_len },
        default: json!(default),
    }
}

static DEFS: LazyLock<Vec<SettingDef>> = LazyLock::new(|| {
    vec![
        // Sending: the window may only narrow Colony's 08:00 to 18:00.
        text("outreach.send_start", 5, WINDOW_EARLIEST),
        text("outreach.send_end", 5, WINDOW_LATEST),
        int("outreach.gap_min_seconds", 20, 3600, 180),
        int("outreach.gap_max_seconds", 20, 3600, 360),
        text("outreach.list_ready_time", 5, "16:00"),
        flag("outreach.require_list_approval", true),
        flag("outreach.sending_paused", false),
        // 0 means off, as in Colony.
        int("outreach.min_fit_score", 0, 100, 0),
        cents("outreach.offer_cost_cents", 150),
        flag("outreach.slow_down_on_quality_drop", true),
        int("outreach.ignored_hours", 1, 720, 72),
        text("outreach.yes_phrases", 1000, "build it"),
        // Messages: added to Colony's reviewed rules, never replacing them.
        // 50 words of 40 letters and 49 line breaks is 2,049 characters: the room is a backstop,
        // `check` counts the words and the length of each.
        text("messaging.stop_words", 2100, DEFAULT_STOP_WORDS),
        // Notices: stored now, Phase 3 gives them behaviour.
        int("notices.max_per_day", 0, 50, 2),
        text("notices.quiet_from", 5, "18:00"),
        text("notices.quiet_to", 5, "08:00"),
        // Discovery and pipeline.
        int("discovery.strong_fit_min", 1, 100, 85),
        cents("discovery.cost_per_result_cents", 75),
        text(
            "discovery.fits_now_industry_ids",
            4000,
            DEFAULT_FITS_NOW_INDUSTRIES,
        ),
        cents("pipeline.assumed_plan_cents", 50_000),
        int("pipeline.usual_close_percent", 0, 100, 30),
        // The Mac job queue (the lease is `p2_runtime`'s).
        int("jobs.poll_seconds", 1, 300, 10),
        int("jobs.timeout_minutes", 1, 240, 15),
    ]
});

/// Every Phase 2 setting, in the order of the plan's "Settings added" table.
pub fn defs() -> &'static [SettingDef] {
    &DEFS
}

fn bad_time() -> ValueError {
    ValueError::TypeMismatch {
        expected: "a time written HH:MM, for example 09:00",
    }
}

fn time_of_day(value: &Value) -> Result<u16, ValueError> {
    value.as_str().and_then(parse_hhmm).ok_or_else(bad_time)
}

/// Check the rules of Phase 2 keys that a plain kind cannot say. Runs after the kind check, for
/// every key (keys of other phases pass untouched). The bounds in an `OutOfRange` for a time are
/// minutes since midnight.
pub fn check(key: &str, value: &Value) -> Result<(), ValueError> {
    match key {
        "outreach.send_start" | "outreach.send_end" => {
            let at = time_of_day(value)?;
            let earliest = parse_hhmm(WINDOW_EARLIEST).unwrap_or(0);
            let latest = parse_hhmm(WINDOW_LATEST).unwrap_or(0);
            if at < earliest || at > latest {
                return Err(ValueError::OutOfRange {
                    min: i64::from(earliest),
                    max: i64::from(latest),
                });
            }
            Ok(())
        }
        "outreach.list_ready_time" | "notices.quiet_from" | "notices.quiet_to" => {
            time_of_day(value).map(|_| ())
        }
        "outreach.require_list_approval" => match value {
            Value::Bool(true) => Ok(()),
            _ => Err(ValueError::TypeMismatch {
                expected: "true: a person approves each day's list",
            }),
        },
        "messaging.stop_words" => {
            let text = value.as_str().unwrap_or_default();
            let words = lines(text);
            let valid = words.len() <= MAX_STOP_WORDS
                && words.iter().all(|word| validate_stop_word(word).is_ok());
            if valid {
                Ok(())
            } else {
                Err(ValueError::TypeMismatch {
                    expected: "up to 50 words, one per line, each 4 to 40 letters",
                })
            }
        }
        "outreach.yes_phrases" => {
            let text = value.as_str().unwrap_or_default();
            if lines(text).iter().all(|p| p.chars().count() <= 60) {
                Ok(())
            } else {
                Err(ValueError::TypeMismatch {
                    expected: "one phrase per line, each at most 60 characters",
                })
            }
        }
        "discovery.fits_now_industry_ids" => {
            let text = value.as_str().unwrap_or_default();
            let ok = lines(text).iter().all(|id| {
                !id.is_empty()
                    && id.len() <= 60
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            });
            if ok {
                Ok(())
            } else {
                Err(ValueError::TypeMismatch {
                    expected: "industry ids, one per line",
                })
            }
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ss::settings::{def, defs as all_defs};

    #[test]
    fn the_plan_table_is_registered_with_its_starting_values() {
        let expect: [(&str, Value); 22] = [
            ("outreach.send_start", json!("08:00")),
            ("outreach.send_end", json!("18:00")),
            ("outreach.gap_min_seconds", json!(180)),
            ("outreach.gap_max_seconds", json!(360)),
            ("outreach.list_ready_time", json!("16:00")),
            ("outreach.require_list_approval", json!(true)),
            ("outreach.sending_paused", json!(false)),
            ("outreach.min_fit_score", json!(0)),
            ("outreach.offer_cost_cents", json!(150)),
            ("outreach.slow_down_on_quality_drop", json!(true)),
            ("outreach.ignored_hours", json!(72)),
            ("outreach.yes_phrases", json!("build it")),
            ("messaging.stop_words", json!(DEFAULT_STOP_WORDS)),
            ("notices.max_per_day", json!(2)),
            ("notices.quiet_from", json!("18:00")),
            ("notices.quiet_to", json!("08:00")),
            ("discovery.strong_fit_min", json!(85)),
            ("discovery.cost_per_result_cents", json!(75)),
            ("pipeline.assumed_plan_cents", json!(50_000)),
            ("pipeline.usual_close_percent", json!(30)),
            ("jobs.poll_seconds", json!(10)),
            ("jobs.timeout_minutes", json!(15)),
        ];
        for (key, default) in expect {
            let d = def(key).unwrap_or_else(|| panic!("missing {key}"));
            assert_eq!(d.default, default, "{key}");
            d.validate(&d.default)
                .unwrap_or_else(|e| panic!("{key} default is refused: {e:?}"));
        }
        // The 22 above, plus fits_now (its default is a list, checked below).
        assert_eq!(defs().len(), 22 + 1);
    }

    #[test]
    fn the_runtime_keys_belong_to_p2_runtime_not_to_this_module() {
        for key in [
            "jobs.lease_minutes",
            "test.clock_offset_seconds",
            "testmode.global",
            "testmode.agent.scout",
        ] {
            assert!(
                !defs().iter().any(|d| d.key == key),
                "{key} is registered twice"
            );
        }
    }

    #[test]
    fn the_fits_now_default_is_the_24_of_the_leads_board() {
        let ids = lines(DEFAULT_FITS_NOW_INDUSTRIES);
        assert_eq!(ids.len(), 24);
        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), 24);
    }

    #[test]
    fn ranges_are_the_plans() {
        for (key, min, max) in [
            ("outreach.gap_min_seconds", 20, 3600),
            ("outreach.gap_max_seconds", 20, 3600),
            ("outreach.min_fit_score", 0, 100),
            ("outreach.ignored_hours", 1, 720),
            ("discovery.strong_fit_min", 1, 100),
        ] {
            let d = def(key).unwrap();
            assert_eq!(d.kind, SettingKind::Int { min, max }, "{key}");
            assert!(d.validate(&json!(min - 1)).is_err(), "{key} below");
            assert!(d.validate(&json!(max + 1)).is_err(), "{key} above");
            assert!(d.validate(&json!(min)).is_ok() && d.validate(&json!(max)).is_ok());
        }
        assert_eq!(
            def("outreach.offer_cost_cents").unwrap().kind,
            SettingKind::Cents
        );
        assert_eq!(
            def("discovery.cost_per_result_cents").unwrap().kind,
            SettingKind::Cents
        );
        assert_eq!(
            def("pipeline.assumed_plan_cents").unwrap().kind,
            SettingKind::Cents
        );
    }

    #[test]
    fn times_parse_strictly() {
        assert_eq!(parse_hhmm("00:00"), Some(0));
        assert_eq!(parse_hhmm("08:30"), Some(510));
        assert_eq!(parse_hhmm("23:59"), Some(1439));
        for bad in [
            "", "8:00", "08:0", "24:00", "12:60", "12-00", "ab:cd", " 08:00", "08:00 ", "+8:00",
            "08:000",
        ] {
            assert_eq!(parse_hhmm(bad), None, "{bad:?}");
        }
        assert_eq!(format_hhmm(510), "08:30");
        assert_eq!(format_hhmm(0), "00:00");
    }

    #[test]
    fn the_window_may_only_narrow() {
        let start = def("outreach.send_start").unwrap();
        let end = def("outreach.send_end").unwrap();
        for ok in ["08:00", "09:00", "17:59", "18:00"] {
            assert!(start.validate(&json!(ok)).is_ok(), "start {ok}");
            assert!(end.validate(&json!(ok)).is_ok(), "end {ok}");
        }
        for out in ["07:59", "07:00", "00:00", "18:01", "19:00", "23:59"] {
            assert_eq!(
                start.validate(&json!(out)),
                Err(ValueError::OutOfRange {
                    min: 480,
                    max: 1080
                }),
                "start {out}"
            );
            assert_eq!(
                end.validate(&json!(out)),
                Err(ValueError::OutOfRange {
                    min: 480,
                    max: 1080
                }),
                "end {out}"
            );
        }
        assert!(matches!(
            start.validate(&json!("9am")),
            Err(ValueError::TypeMismatch { .. })
        ));
        assert!(matches!(
            start.validate(&json!(900)),
            Err(ValueError::TypeMismatch { .. })
        ));
    }

    #[test]
    fn the_daily_list_is_always_approved_by_a_person() {
        let d = def("outreach.require_list_approval").unwrap();
        assert!(d.validate(&json!(true)).is_ok());
        assert!(matches!(
            d.validate(&json!(false)),
            Err(ValueError::TypeMismatch { .. })
        ));
    }

    #[test]
    fn stop_words_follow_the_reply_rules() {
        let d = def("messaging.stop_words").unwrap();
        assert!(d.validate(&json!("Stop\nHamba")).is_ok());
        assert!(d.validate(&json!("")).is_ok(), "an empty list adds nothing");
        assert!(d.validate(&json!("Stop\n\n  Hamba  \n")).is_ok());
        for bad in ["no", "Stop\nno", "go 2", "x".repeat(41).as_str()] {
            assert!(
                matches!(
                    d.validate(&json!(bad)),
                    Err(ValueError::TypeMismatch { .. })
                ),
                "{bad:?}"
            );
        }
        let many = (0..=MAX_STOP_WORDS)
            .map(|i| format!("word{}", "x".repeat(i % 5)))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(d.validate(&json!(many)).is_err(), "more than 50 words");
    }

    #[test]
    fn other_times_and_lists_are_checked_for_shape_only() {
        for key in [
            "outreach.list_ready_time",
            "notices.quiet_from",
            "notices.quiet_to",
        ] {
            let d = def(key).unwrap();
            assert!(d.validate(&json!("00:00")).is_ok() && d.validate(&json!("23:59")).is_ok());
            assert!(d.validate(&json!("24:00")).is_err(), "{key}");
        }
        let ids = def("discovery.fits_now_industry_ids").unwrap();
        assert!(ids.validate(&json!("furniture\nretail")).is_ok());
        assert!(ids.validate(&json!("Furniture")).is_err());
        assert!(ids.validate(&json!("a b")).is_err());
        let yes = def("outreach.yes_phrases").unwrap();
        assert!(yes.validate(&json!("build it\nyes please")).is_ok());
        assert!(yes.validate(&json!("x".repeat(61))).is_err());
    }

    #[test]
    fn no_phase_two_key_is_registered_by_another_phase() {
        let ours: Vec<&str> = defs().iter().map(|d| d.key).collect();
        let others = [
            crate::ss::settings_p5::defs()
                .into_iter()
                .map(|d| d.key)
                .collect::<Vec<_>>(),
            crate::ss::p3_settings::defs()
                .iter()
                .map(|d| d.key)
                .collect(),
            crate::ss::p6::settings::p6_defs()
                .into_iter()
                .map(|d| d.key)
                .collect(),
        ]
        .concat();
        for key in &ours {
            assert!(!others.contains(key), "{key} is also another phase's");
        }
        // The registry holds every one of ours exactly once.
        for key in ours {
            assert_eq!(
                all_defs().iter().filter(|d| d.key == key).count(),
                1,
                "{key}"
            );
        }
    }
}
