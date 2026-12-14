//! Typed admin settings: the registry of keys, their kinds, ranges and defaults.
//!
//! Pure data and validation. Storage (the versioned `ss_settings` table) lives in `buzz-db`
//! and the relay; this module only says what a key is allowed to hold.

use std::sync::LazyLock;

use serde_json::{json, Value};

/// What a setting holds, and the limits a new value must respect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKind {
    /// A whole number between `min` and `max`, both included.
    Int {
        /// Smallest allowed value.
        min: i64,
        /// Largest allowed value.
        max: i64,
    },
    /// `true` or `false`.
    Bool,
    /// A string of at most `max_len` characters.
    Text {
        /// Longest allowed length, in characters.
        max_len: usize,
    },
    /// An amount of money in cents: a whole number, zero or more.
    Cents,
    /// One word out of a short fixed list: how a setting picks one rule over another.
    Choice {
        /// The words it accepts.
        allowed: &'static [&'static str],
        /// What a refusal says it wanted, for example "one of: anyone, invited".
        expected: &'static str,
    },
}

impl SettingKind {
    /// Short plain name used in error messages.
    pub fn expected(&self) -> &'static str {
        match self {
            SettingKind::Int { .. } | SettingKind::Cents => "a whole number",
            SettingKind::Bool => "true or false",
            SettingKind::Text { .. } => "text",
            SettingKind::Choice { expected, .. } => expected,
        }
    }
}

/// Why a value was refused for a setting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValueError {
    /// The value is not the kind of thing the setting holds.
    TypeMismatch {
        /// What the setting expects, in plain words.
        expected: &'static str,
    },
    /// The value is the right kind but outside the allowed range or length.
    OutOfRange {
        /// Smallest allowed value (or 0 for text length).
        min: i64,
        /// Largest allowed value (or the longest text length).
        max: i64,
    },
}

/// One setting: its key, kind and default.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingDef {
    /// Dotted key, area first, for example `computers.takeover_minutes`.
    pub key: &'static str,
    /// What the setting holds and its limits.
    pub kind: SettingKind,
    /// The value in force until an admin changes it (stored as version 1).
    pub default: Value,
}

impl SettingDef {
    /// The area a key belongs to: the part before the first dot.
    pub fn area(&self) -> &'static str {
        self.key.split('.').next().unwrap_or(self.key)
    }

    /// Check a candidate value against this setting's kind and limits.
    pub fn validate(&self, value: &Value) -> Result<(), ValueError> {
        self.validate_kind(value)?;
        // Rules a kind cannot say (the send window, list approval, stop words) live with the
        // keys that own them, so every writer meets them, not only one route.
        super::settings_p2::check(self.key, value)
    }

    fn validate_kind(&self, value: &Value) -> Result<(), ValueError> {
        match self.kind {
            SettingKind::Int { min, max } => {
                let n = whole_number(value)?;
                if n < min || n > max {
                    return Err(ValueError::OutOfRange { min, max });
                }
                Ok(())
            }
            SettingKind::Cents => {
                if whole_number(value)? < 0 {
                    return Err(ValueError::OutOfRange {
                        min: 0,
                        max: i64::MAX,
                    });
                }
                Ok(())
            }
            SettingKind::Bool => match value {
                Value::Bool(_) => Ok(()),
                _ => Err(ValueError::TypeMismatch {
                    expected: self.kind.expected(),
                }),
            },
            SettingKind::Choice { allowed, .. } => match value {
                Value::String(s) if allowed.contains(&s.as_str()) => Ok(()),
                _ => Err(ValueError::TypeMismatch {
                    expected: self.kind.expected(),
                }),
            },
            SettingKind::Text { max_len } => match value {
                Value::String(s) => {
                    if s.chars().count() > max_len {
                        return Err(ValueError::OutOfRange {
                            min: 0,
                            max: i64::try_from(max_len).unwrap_or(i64::MAX),
                        });
                    }
                    Ok(())
                }
                _ => Err(ValueError::TypeMismatch {
                    expected: self.kind.expected(),
                }),
            },
        }
    }
}

/// A JSON number that is exactly a whole number. `10.0` and `"10"` are refused.
fn whole_number(value: &Value) -> Result<i64, ValueError> {
    value.as_i64().ok_or(ValueError::TypeMismatch {
        expected: "a whole number",
    })
}

static DEFS: LazyLock<Vec<SettingDef>> = LazyLock::new(|| {
    let mut all = phase_one_defs();
    // One registry: each later phase adds its settings here with one chained line.
    all.extend(super::settings_p5::defs());
    all.extend(super::settings_p2::defs().iter().cloned());
    all.extend(super::p3_settings::defs().iter().cloned());
    all.extend(super::p4_settings::defs().iter().cloned());
    all.extend(super::p6::settings::p6_defs());
    all.extend(super::p2_runtime::defs());
    all.extend(super::p6::settings::people_defs());
    all
});

fn phase_one_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "computers.takeover_minutes",
            kind: SettingKind::Int { min: 1, max: 120 },
            default: json!(10),
        },
        SettingDef {
            key: "computers.offline_alert_minutes",
            kind: SettingKind::Int { min: 5, max: 240 },
            default: json!(15),
        },
        SettingDef {
            key: "computers.heartbeat_seconds",
            kind: SettingKind::Int { min: 10, max: 120 },
            default: json!(30),
        },
        SettingDef {
            key: "connections.check_interval_minutes",
            kind: SettingKind::Int { min: 5, max: 60 },
            default: json!(15),
        },
        SettingDef {
            key: "connections.failures_before_attention",
            kind: SettingKind::Int { min: 1, max: 10 },
            default: json!(2),
        },
    ]
}

/// Every setting the product knows, phase by phase in order.
pub fn defs() -> &'static [SettingDef] {
    &DEFS
}

/// Look a setting up by its exact key.
pub fn def(key: &str) -> Option<&'static SettingDef> {
    DEFS.iter().find(|d| d.key == key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_one_defaults_and_ranges_are_exact() {
        let expect = [
            ("computers.takeover_minutes", 1, 120, 10),
            ("computers.offline_alert_minutes", 5, 240, 15),
            ("computers.heartbeat_seconds", 10, 120, 30),
            ("connections.check_interval_minutes", 5, 60, 15),
            ("connections.failures_before_attention", 1, 10, 2),
        ];
        assert_eq!(phase_one_defs().len(), expect.len());
        for (key, min, max, default) in expect {
            let d = def(key).unwrap_or_else(|| panic!("missing {key}"));
            assert_eq!(d.kind, SettingKind::Int { min, max }, "{key}");
            assert_eq!(d.default, json!(default), "{key}");
            d.validate(&d.default).expect("default is valid");
            d.validate(&json!(min)).expect("min is valid");
            d.validate(&json!(max)).expect("max is valid");
            assert!(d.validate(&json!(min - 1)).is_err(), "{key} below min");
            assert!(d.validate(&json!(max + 1)).is_err(), "{key} above max");
        }
    }

    #[test]
    fn keys_are_unique_and_areas_split_on_the_first_dot() {
        let mut keys: Vec<_> = defs().iter().map(|d| d.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), defs().len());
        assert_eq!(
            def("computers.heartbeat_seconds").map(|d| d.area()),
            Some("computers")
        );
        assert_eq!(
            def("connections.check_interval_minutes").map(|d| d.area()),
            Some("connections")
        );
        assert!(def("nope.nothing").is_none());
    }

    #[test]
    fn int_refuses_text_floats_bools_and_null() {
        let d = def("computers.takeover_minutes").unwrap();
        for bad in [
            json!("ten"),
            json!("10"),
            json!(10.5),
            json!(10.0),
            json!(true),
            json!(null),
            json!([10]),
        ] {
            assert!(
                matches!(d.validate(&bad), Err(ValueError::TypeMismatch { .. })),
                "{bad} should be a type mismatch"
            );
        }
        assert_eq!(
            d.validate(&json!(0)),
            Err(ValueError::OutOfRange { min: 1, max: 120 })
        );
    }

    #[test]
    fn bool_text_and_cents_kinds_validate() {
        let b = SettingDef {
            key: "x.b",
            kind: SettingKind::Bool,
            default: json!(false),
        };
        assert!(b.validate(&json!(true)).is_ok());
        assert!(matches!(
            b.validate(&json!(1)),
            Err(ValueError::TypeMismatch { .. })
        ));

        let t = SettingDef {
            key: "x.t",
            kind: SettingKind::Text { max_len: 3 },
            default: json!(""),
        };
        assert!(t.validate(&json!("abc")).is_ok());
        assert!(
            t.validate(&json!("\u{e9}\u{e9}\u{e9}")).is_ok(),
            "counts characters, not bytes"
        );
        assert_eq!(
            t.validate(&json!("abcd")),
            Err(ValueError::OutOfRange { min: 0, max: 3 })
        );
        assert!(matches!(
            t.validate(&json!(5)),
            Err(ValueError::TypeMismatch { .. })
        ));

        let c = SettingDef {
            key: "x.c",
            kind: SettingKind::Cents,
            default: json!(0),
        };
        assert!(c.validate(&json!(0)).is_ok());
        assert!(c.validate(&json!(150_000)).is_ok());
        assert!(matches!(
            c.validate(&json!(-1)),
            Err(ValueError::OutOfRange { .. })
        ));
        assert!(matches!(
            c.validate(&json!(1.5)),
            Err(ValueError::TypeMismatch { .. })
        ));
    }

    /// The first key that appears twice in a list of definitions, if any.
    fn first_duplicate(defs: &[SettingDef]) -> Option<&'static str> {
        let mut seen = std::collections::BTreeSet::new();
        defs.iter().map(|d| d.key).find(|key| !seen.insert(*key))
    }

    /// Guard: one key, one definition, across every phase chained into the registry. A phase that
    /// registers a key another phase already owns fails here, not at runtime.
    #[test]
    fn no_key_is_registered_by_two_phases() {
        assert_eq!(first_duplicate(defs()), None);
        // The check itself notices a duplicate.
        let mut twice = phase_one_defs();
        twice.extend(phase_one_defs());
        assert_eq!(first_duplicate(&twice), Some("computers.takeover_minutes"));
        // And no Phase 5 key is also a Phase 1 key.
        let phase_one = phase_one_defs();
        for own in super::super::settings_p5::defs() {
            assert!(
                !phase_one.iter().any(|d| d.key == own.key),
                "{} is registered by Phase 1 and Phase 5",
                own.key
            );
        }
        // And the Phase 3 keys are neither Phase 1's nor Phase 5's.
        for own in super::super::p3_settings::defs() {
            assert!(
                !phase_one.iter().any(|d| d.key == own.key),
                "{} is registered by Phase 1 and Phase 3",
                own.key
            );
            assert!(
                !super::super::settings_p5::defs()
                    .iter()
                    .any(|d| d.key == own.key),
                "{} is registered by Phase 3 and Phase 5",
                own.key
            );
        }
        // And the Phase 6 keys are none of the others'.
        let others: Vec<&str> = phase_one
            .iter()
            .map(|d| d.key)
            .chain(super::super::settings_p5::defs().into_iter().map(|d| d.key))
            .chain(super::super::p3_settings::defs().iter().map(|d| d.key))
            .collect();
        for own in super::super::p6::settings::p6_defs()
            .into_iter()
            .chain(super::super::p6::settings::people_defs())
        {
            assert!(
                !others.contains(&own.key),
                "{} is registered by Phase 6 and another phase",
                own.key
            );
        }
        assert_eq!(
            defs().len(),
            phase_one.len()
                + super::super::settings_p5::defs().len()
                + super::super::p3_settings::defs().len()
                + super::super::p4_settings::defs().len()
                + super::super::settings_p2::defs().len()
                + super::super::p6::settings::p6_defs().len()
                + super::super::p2_runtime::defs().len()
                + super::super::p6::settings::people_defs().len()
        );
    }

    #[test]
    fn a_choice_accepts_only_its_words() {
        let d = SettingDef {
            key: "x.c",
            kind: SettingKind::Choice {
                allowed: &["a", "b"],
                expected: "one of: a, b",
            },
            default: json!("a"),
        };
        assert!(d.validate(&json!("b")).is_ok());
        // Exact and case-sensitive: "A" is not "a".
        for bad in [
            json!("c"),
            json!("A"),
            json!("B"),
            json!(""),
            json!(1),
            json!(null),
        ] {
            assert_eq!(
                d.validate(&bad),
                Err(ValueError::TypeMismatch {
                    expected: "one of: a, b"
                })
            );
        }
    }
}
