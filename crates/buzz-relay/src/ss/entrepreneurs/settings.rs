//! Every Phase 5 setting: the key, kind, range and default.
//!
//! The settings screens save through [`super::settings_batch`], and the rules read them through
//! `ss::settings::get`. `ss::settings` looks a key up here after it has looked in the Phase 1
//! registry (`buzz_core::ss::settings`), so a Phase 5 key is validated, versioned and logged by
//! the same code as every other setting.
//!
//! A key that has no stored row is at version 1 with its default (the first change stores that
//! default as version 1 and the change as version 2, with a `setting.changed` line).
//!
//! Two keys of this phase are read here and owned elsewhere: `billing.month_days` (Phase 3, 30)
//! and `outreach.ignored_hours` (Phase 2, 72). They are not in this list, so the batch route
//! refuses them. `support.answer_within_hours` is Phase 3's too.
//!
//! Words, not codes, choose between rules, so a text setting that picks one of a few rules lists
//! the words it accepts in [`CHOICES`] and refuses any other.

use std::sync::LazyLock;

use serde_json::{json, Value};

use buzz_core::ss::settings::{SettingDef, SettingKind};

/// The key prefixes the batch route may change. A key outside them is refused with
/// `key_not_allowed` before anything else is looked at.
pub const BATCH_PREFIXES: [&str; 8] = [
    "entrepreneurs.",
    "commission.",
    "support.",
    "calls.",
    "payouts.",
    "training.",
    "guide.",
    "apply.",
];

/// A text setting that accepts only a few words.
#[derive(Debug, Clone, Copy)]
pub struct Choice {
    /// The setting's key.
    pub key: &'static str,
    /// The words it accepts.
    pub allowed: &'static [&'static str],
    /// What the refusal says: "one of: a, b".
    pub expected: &'static str,
}

/// The text settings with a fixed set of words.
pub const CHOICES: [Choice; 11] = [
    Choice {
        key: "apply.who_can_apply",
        allowed: &["anyone", "invited"],
        expected: "one of: anyone, invited",
    },
    Choice {
        key: "entrepreneurs.approval_by",
        allowed: &["admin", "agent_clear"],
        expected: "one of: admin, agent_clear",
    },
    Choice {
        key: "entrepreneurs.break_pay",
        allowed: &["nothing", "normal"],
        expected: "one of: nothing, normal",
    },
    Choice {
        key: "entrepreneurs.cover_paid_when",
        allowed: &["work_days", "every_day"],
        expected: "one of: work_days, every_day",
    },
    Choice {
        key: "entrepreneurs.cover_pays",
        allowed: &["absent_earns", "support_only"],
        expected: "one of: absent_earns, support_only",
    },
    Choice {
        key: "entrepreneurs.leave_commission",
        allowed: &["stops", "carries_on"],
        expected: "one of: stops, carries_on",
    },
    Choice {
        key: "entrepreneurs.leave_clients_to",
        allowed: &["another", "success"],
        expected: "one of: another, success",
    },
    Choice {
        key: "commission.base",
        allowed: &["joined", "plan_only"],
        expected: "one of: joined, plan_only",
    },
    Choice {
        key: "commission.upgrades",
        allowed: &["with_support", "never"],
        expected: "one of: with_support, never",
    },
    Choice {
        key: "commission.paid",
        allowed: &["every_month", "first_month_only"],
        expected: "one of: every_month, first_month_only",
    },
    Choice {
        key: "support.fallback",
        allowed: &["success"],
        expected: "success",
    },
];

fn int(key: &'static str, min: i64, max: i64, default: i64) -> SettingDef {
    SettingDef {
        key,
        kind: SettingKind::Int { min, max },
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

fn cents(key: &'static str, default: i64) -> SettingDef {
    SettingDef {
        key,
        kind: SettingKind::Cents,
        default: json!(default),
    }
}

fn word(key: &'static str, default: &'static str) -> SettingDef {
    SettingDef {
        key,
        kind: SettingKind::Text { max_len: 32 },
        default: json!(default),
    }
}

static DEFS: LazyLock<Vec<SettingDef>> = LazyLock::new(|| {
    vec![
        word("apply.who_can_apply", "anyone"),
        int("apply.again_after_days", 1, 365, 30),
        word("entrepreneurs.approval_by", "admin"),
        int("entrepreneurs.max_active", 1, 1000, 6),
        int("entrepreneurs.trial_calls", 1, 50, 5),
        int("entrepreneurs.pause_after_days", 1, 365, 14),
        // Stored, no behaviour yet: an admin pauses by hand.
        int("entrepreneurs.pause_after_complaints", 1, 100, 3),
        word("entrepreneurs.break_pay", "nothing"),
        word("entrepreneurs.cover_paid_when", "work_days"),
        word("entrepreneurs.cover_pays", "absent_earns"),
        word("entrepreneurs.leave_commission", "stops"),
        word("entrepreneurs.leave_clients_to", "another"),
        flag("entrepreneurs.recruiting", true),
        // Stored, nothing pays it in this phase.
        cents("entrepreneurs.recruiting_reward", 0),
        int("commission.step_bps.brought_in", 0, 10_000, 1000),
        int("commission.step_bps.got_yes", 0, 10_000, 1000),
        int("commission.step_bps.got_payment", 0, 10_000, 1000),
        word("commission.base", "joined"),
        word("commission.upgrades", "with_support"),
        word("commission.paid", "every_month"),
        // No board row: API only.
        int("commission.window_hours", 1, 720, 48),
        cents("support.pay_cents", 20_000),
        int("support.max_clients", 1, 100, 5),
        word("support.fallback", "success"),
        // 0 is the last day of the month; 1 to 28 is that day.
        int("payouts.day", 0, 28, 0),
        // No board row: API only.
        int("calls.max_waiting", 1, 100, 10),
        int("calls.chat_days", 1, 60, 7),
        int("calls.max_tries", 1, 10, 3),
        int("training.quiz_pass_mark", 1, 20, 6),
        int("training.practice_pass_checks", 1, 4, 3),
        flag("training.must_pass.sell", true),
        flag("training.must_pass.earn", true),
        flag("training.must_pass.call", true),
        flag("training.must_pass.quiz", true),
        flag("training.must_pass.practice", true),
        flag("guide.walk_through", true),
        flag("guide.reread_on_change", true),
    ]
});

/// Every Phase 5 setting, in the order of the Settings table.
pub fn defs() -> &'static [SettingDef] {
    &DEFS
}

/// Look a Phase 5 setting up by its exact key.
pub fn def(key: &str) -> Option<&'static SettingDef> {
    DEFS.iter().find(|d| d.key == key)
}

/// The words a text setting accepts, when it is one of the fixed-choice settings.
pub fn choice(key: &str) -> Option<&'static Choice> {
    CHOICES.iter().find(|c| c.key == key)
}

/// Refuse a text value that is not one of the words its setting accepts. Settings with no fixed
/// choice, and values that are not text (the kind check refuses those), pass. On refusal the result
/// says what was expected, for the error message.
pub fn check_choice(key: &str, value: &Value) -> Result<(), &'static str> {
    let Some(choice) = choice(key) else {
        return Ok(());
    };
    match value.as_str() {
        Some(text) if choice.allowed.contains(&text) => Ok(()),
        Some(_) => Err(choice.expected),
        None => Ok(()),
    }
}

/// Whether the batch route may change this key: it has an allowed prefix and is one of ours.
pub fn batch_may_change(key: &str) -> bool {
    BATCH_PREFIXES.iter().any(|prefix| key.starts_with(prefix)) && def(key).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_every_key_has_an_allowed_prefix() {
        let mut keys: Vec<_> = defs().iter().map(|d| d.key).collect();
        keys.sort_unstable();
        let before = keys.len();
        keys.dedup();
        assert_eq!(keys.len(), before);
        assert_eq!(before, 37);
        for def in defs() {
            assert!(
                BATCH_PREFIXES.iter().any(|p| def.key.starts_with(p)),
                "{} has no batch prefix",
                def.key
            );
        }
    }

    #[test]
    fn no_phase_five_key_shadows_a_phase_one_key_or_another_phases() {
        for def in defs() {
            assert!(
                buzz_core::ss::settings::def(def.key).is_none(),
                "{} is already a Phase 1 setting",
                def.key
            );
            for foreign in [
                "billing.",
                "outreach.",
                "support.answer_within_hours",
                "people.",
            ] {
                assert!(
                    !def.key.starts_with(foreign),
                    "{} belongs to another phase",
                    def.key
                );
            }
        }
    }

    #[test]
    fn every_default_is_valid_and_every_choice_names_a_text_setting() {
        for def in defs() {
            def.validate(&def.default)
                .unwrap_or_else(|e| panic!("{} default is invalid: {e:?}", def.key));
            assert_eq!(check_choice(def.key, &def.default), Ok(()), "{}", def.key);
        }
        for choice in CHOICES {
            let def = def(choice.key).unwrap_or_else(|| panic!("{} is not a setting", choice.key));
            assert!(
                matches!(def.kind, SettingKind::Text { .. }),
                "{}",
                choice.key
            );
            assert!(!choice.allowed.is_empty());
        }
    }

    #[test]
    fn every_text_setting_has_a_fixed_set_of_words() {
        for def in defs() {
            if matches!(def.kind, SettingKind::Text { .. }) {
                assert!(choice(def.key).is_some(), "{} accepts any text", def.key);
            }
        }
    }

    #[test]
    fn the_default_of_every_choice_setting_is_a_word_it_accepts() {
        for choice in CHOICES {
            let def = def(choice.key).expect("a setting");
            let default = def.default.as_str().expect("text default");
            assert!(choice.allowed.contains(&default), "{}", choice.key);
        }
    }

    #[test]
    fn the_defaults_in_the_brief_are_exact() {
        let expect = [
            ("entrepreneurs.max_active", json!(6)),
            ("commission.step_bps.brought_in", json!(1000)),
            ("commission.step_bps.got_yes", json!(1000)),
            ("commission.step_bps.got_payment", json!(1000)),
            ("support.pay_cents", json!(20_000)),
            ("calls.chat_days", json!(7)),
            ("payouts.day", json!(0)),
            ("calls.max_tries", json!(3)),
            ("calls.max_waiting", json!(10)),
            ("entrepreneurs.trial_calls", json!(5)),
            ("entrepreneurs.pause_after_days", json!(14)),
            ("training.quiz_pass_mark", json!(6)),
            ("commission.window_hours", json!(48)),
        ];
        for (key, value) in expect {
            assert_eq!(def(key).expect(key).default, value, "{key}");
        }
    }

    #[test]
    fn choices_refuse_other_words() {
        assert_eq!(
            check_choice("apply.who_can_apply", &json!("invited")),
            Ok(())
        );
        assert_eq!(
            check_choice("apply.who_can_apply", &json!("everyone")),
            Err("one of: anyone, invited")
        );
        // Not a choice setting: anything passes this check (the kind check does the rest).
        assert_eq!(check_choice("calls.chat_days", &json!("x")), Ok(()));
    }
}
