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
    /// Exactly one of a short list of words, for example `both` or `whatsapp_only`.
    OneOf {
        /// The allowed values, spelled exactly as they are stored.
        options: &'static [&'static str],
    },
}

impl SettingKind {
    /// Short plain name used in error messages.
    pub fn expected(&self) -> &'static str {
        match self {
            SettingKind::Int { .. } | SettingKind::Cents => "a whole number",
            SettingKind::Bool => "true or false",
            SettingKind::Text { .. } => "text",
            SettingKind::OneOf { .. } => "one of the listed choices",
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
            SettingKind::OneOf { options } => match value {
                Value::String(s) if options.contains(&s.as_str()) => Ok(()),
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
    let mut all = vec![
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
    ];
    // Each later phase appends its own keys here, one line per phase.
    all.extend(super::p3_settings::defs().iter().cloned());
    all
});

/// Every setting the relay knows: Phase 1's, then each later phase's, in board order.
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
        assert_eq!(
            defs().len(),
            expect.len() + crate::ss::p3_settings::defs().len()
        );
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

    #[test]
    fn one_of_accepts_only_the_listed_words() {
        let o = SettingDef {
            key: "x.o",
            kind: SettingKind::OneOf {
                options: &["a", "b"],
            },
            default: json!("a"),
        };
        assert!(o.validate(&json!("a")).is_ok());
        assert!(o.validate(&json!("b")).is_ok());
        for bad in [json!("c"), json!("A"), json!(""), json!(1), json!(null)] {
            assert!(
                matches!(o.validate(&bad), Err(ValueError::TypeMismatch { .. })),
                "{bad} should be refused"
            );
        }
        assert_eq!(o.kind.expected(), "one of the listed choices");
    }
}
