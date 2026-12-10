//! Every Phase 5 (entrepreneurs) setting: the key, kind, range and default.
//!
//! Pure data, chained into the one registry in [`super::settings`]: `settings::defs()` and
//! `settings::def()` return these beside every other phase's settings, so a Phase 5 key is
//! validated, versioned and logged by the same code as every other setting.
//!
//! A key that has no stored row is at version 1 with its default (the first change stores that
//! default as version 1 and the change as version 2, with a `setting.changed` line).
//!
//! Two keys this phase reads are owned elsewhere: `billing.month_days` (Phase 3, 30) and
//! `outreach.ignored_hours` (Phase 2, 72). They are not in this list. `support.answer_within_hours`
//! is Phase 3's too.
//!
//! Words, not codes, choose between rules, so a setting that picks one of a few rules is a
//! [`SettingKind::Choice`] listing the words it accepts and refusing any other.

use serde_json::json;

use super::settings::{SettingDef, SettingKind};

/// The areas (the part of the key before the first dot) this phase owns. The settings screens save
/// them through one batch route, which refuses a key outside these areas.
pub const AREAS: [&str; 8] = [
    "entrepreneurs",
    "commission",
    "support",
    "calls",
    "payouts",
    "training",
    "guide",
    "apply",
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

fn choice(
    key: &'static str,
    allowed: &'static [&'static str],
    expected: &'static str,
    default: &'static str,
) -> SettingDef {
    SettingDef {
        key,
        kind: SettingKind::Choice { allowed, expected },
        default: json!(default),
    }
}

/// Every Phase 5 setting, in the order of the Settings table.
pub fn defs() -> Vec<SettingDef> {
    vec![
        choice(
            "apply.who_can_apply",
            &["anyone", "invited"],
            "one of: anyone, invited",
            "anyone",
        ),
        int("apply.again_after_days", 1, 365, 30),
        choice(
            "entrepreneurs.approval_by",
            &["admin", "agent_clear"],
            "one of: admin, agent_clear",
            "admin",
        ),
        int("entrepreneurs.max_active", 1, 1000, 6),
        int("entrepreneurs.trial_calls", 1, 50, 5),
        int("entrepreneurs.pause_after_days", 1, 365, 14),
        // Stored, no behaviour yet: an admin pauses by hand.
        int("entrepreneurs.pause_after_complaints", 1, 100, 3),
        choice(
            "entrepreneurs.break_pay",
            &["nothing", "normal"],
            "one of: nothing, normal",
            "nothing",
        ),
        choice(
            "entrepreneurs.cover_paid_when",
            &["work_days", "every_day"],
            "one of: work_days, every_day",
            "work_days",
        ),
        choice(
            "entrepreneurs.cover_pays",
            &["absent_earns", "support_only"],
            "one of: absent_earns, support_only",
            "absent_earns",
        ),
        choice(
            "entrepreneurs.leave_commission",
            &["stops", "carries_on"],
            "one of: stops, carries_on",
            "stops",
        ),
        choice(
            "entrepreneurs.leave_clients_to",
            &["another", "success"],
            "one of: another, success",
            "another",
        ),
        flag("entrepreneurs.recruiting", true),
        // Stored, nothing pays it in this phase.
        cents("entrepreneurs.recruiting_reward", 0),
        int("commission.step_bps.brought_in", 0, 10_000, 1000),
        int("commission.step_bps.got_yes", 0, 10_000, 1000),
        int("commission.step_bps.got_payment", 0, 10_000, 1000),
        choice(
            "commission.base",
            &["joined", "plan_only"],
            "one of: joined, plan_only",
            "joined",
        ),
        choice(
            "commission.upgrades",
            &["with_support", "never"],
            "one of: with_support, never",
            "with_support",
        ),
        choice(
            "commission.paid",
            &["every_month", "first_month_only"],
            "one of: every_month, first_month_only",
            "every_month",
        ),
        // No board row: API only.
        int("commission.window_hours", 1, 720, 48),
        cents("support.pay_cents", 20_000),
        int("support.max_clients", 1, 100, 5),
        choice("support.fallback", &["success"], "success", "success"),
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
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::ss::settings as registry;

    #[test]
    fn there_are_thirty_seven_keys_each_in_an_owned_area() {
        let all = defs();
        assert_eq!(all.len(), 37);
        for def in &all {
            assert!(
                AREAS.contains(&def.area()),
                "{} is in no Phase 5 area",
                def.key
            );
        }
    }

    #[test]
    fn no_phase_five_key_belongs_to_another_phase() {
        for def in defs() {
            for foreign in [
                "billing.",
                "outreach.",
                "support.answer_within_hours",
                "people.",
                "computers.",
                "connections.",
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
    fn every_default_is_valid() {
        for def in defs() {
            def.validate(&def.default)
                .unwrap_or_else(|e| panic!("{} default is invalid: {e:?}", def.key));
        }
    }

    #[test]
    fn every_choice_default_is_one_of_its_words_and_other_words_are_refused() {
        let mut choices = 0;
        for def in defs() {
            let SettingKind::Choice { allowed, expected } = def.kind else {
                continue;
            };
            choices += 1;
            assert!(!allowed.is_empty(), "{}", def.key);
            let default = def.default.as_str().expect("a text default");
            assert!(allowed.contains(&default), "{}", def.key);
            for word in allowed {
                def.validate(&json!(word)).expect("an allowed word");
            }
            for bad in [
                json!("everyone"),
                json!(""),
                json!(5),
                json!(null),
                json!(true),
            ] {
                assert_eq!(
                    def.validate(&bad),
                    Err(crate::ss::settings::ValueError::TypeMismatch { expected }),
                    "{} accepted {bad}",
                    def.key
                );
            }
        }
        assert_eq!(choices, 11);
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
            assert_eq!(registry::def(key).expect(key).default, value, "{key}");
        }
    }

    /// Guard: the chain in `settings::DEFS`. Every Phase 5 key is reachable through the shared
    /// registry (`defs()` and `def()`), with the kind and default this module gives it.
    #[test]
    fn every_phase_five_key_is_in_the_shared_registry() {
        for own in defs() {
            let shared = registry::def(own.key)
                .unwrap_or_else(|| panic!("{} is not in settings::defs()", own.key));
            assert_eq!(shared, &own, "{}", own.key);
            assert!(
                registry::defs().iter().any(|d| d.key == own.key),
                "{} is not in settings::defs()",
                own.key
            );
        }
    }
}
