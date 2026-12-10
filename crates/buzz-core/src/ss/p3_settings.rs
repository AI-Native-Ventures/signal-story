//! Phase 3 settings: every business rule of "preview to payment" as a typed, versioned key.
//!
//! Pure data, like [`super::settings`]: which keys exist, what each holds, its limits and the
//! value in force until an admin changes it. Reading and changing them is the Phase 1 machinery
//! (`settings::get` and `settings::set_in_tx` in the relay), so a change is validated, versioned
//! and logged the same way for every key.
//!
//! Three things are deliberately not here:
//! - `notices.max_per_day`, `notices.quiet_from` and `notices.quiet_to` belong to Phase 2, which
//!   stores them. Phase 3 reads those and adds only `notices.second_after_minutes`.
//! - `outreach.ignored_hours` is Phase 2's (it replaced a former Phase 3 key).
//! - The rest of the billing, add-on, posts, go-live and hand-over keys are Phase 4's.
//!
//! Money is whole cents. Prices are never written in code: the plan prices, the add-on price,
//! the buyout and the refund line all come from here.

use std::sync::LazyLock;

use serde_json::json;

use super::settings::{SettingDef, SettingKind};

/// How an owner confirms before a free preview is built: a code on WhatsApp and one on email,
/// or a code on WhatsApp alone.
pub const CONFIRM_METHODS: &[&str] = &["both", "whatsapp_only"];

/// Which address a finished site goes live on: the owner's own `{slug}.{suffix}` address, or the
/// project's `.pages.dev` address (the fallback when the custom address is not ready in time).
pub const LIVE_HOST_MODES: &[&str] = &["custom", "pages_dev"];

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

fn one_of(
    key: &'static str,
    allowed: &'static [&'static str],
    expected: &'static str,
    default: &str,
) -> SettingDef {
    SettingDef {
        key,
        kind: SettingKind::Choice { allowed, expected },
        default: json!(default),
    }
}

static DEFS: LazyLock<Vec<SettingDef>> = LazyLock::new(|| {
    vec![
        // Billing cycle. Boards win on rounding: each line rounds half up to a whole rand.
        int("billing.cycle_day", 1, 28, 25),
        int("billing.month_days", 28, 30, 30),
        int("billing.round_to_cents", 1, 100, 100),
        int("billing.merge_next_cycle_if_days_left_at_most", 0, 5, 1),
        // Prices, all in cents.
        cents("plans.plan1.price_cents", 50_000),
        cents("plans.plan2.price_cents", 150_000),
        cents("addons.posting.price_cents", 50_000),
        cents("plans.buyout_cents", 500_000),
        cents("plans.setup_fee_cents", 0),
        cents("refunds.admin_line_cents", 50_000),
        // Agents.
        int("designer.spot_check_every", 1, 100, 10),
        int("designer.tries_before_hold", 1, 10, 3),
        int("support.answer_within_hours", 1, 72, 4),
        // Notices (the other three notices keys are Phase 2's).
        int("notices.second_after_minutes", 5, 1_440, 120),
        // Owner sign-in and sessions.
        int("portal.code_minutes", 1, 60, 10),
        int("portal.code_attempts", 1, 10, 5),
        int("portal.code_resend_seconds", 10, 300, 30),
        int("portal.codes_per_hour", 1, 20, 5),
        int("portal.session_idle_minutes", 5, 480, 60),
        int("portal.session_hours", 1, 72, 8),
        // Free previews from the website (Settings, Rules and timers board).
        one_of(
            "preview.confirm_method",
            CONFIRM_METHODS,
            "one of: both, whatsapp_only",
            "both",
        ),
        int("preview.per_contact", 1, 10, 1),
        int("preview.code_minutes", 1, 60, 10),
        int("preview.wrong_tries", 1, 10, 3),
        int("preview.per_device_per_day", 1, 20, 2),
        // Websites going live.
        int("websites.live_check_minutes", 1, 120, 10),
        text("websites.live_host_suffix", 100, "signalstory.co.za"),
        one_of(
            "websites.live_host_mode",
            LIVE_HOST_MODES,
            "one of: custom, pages_dev",
            "custom",
        ),
        // Laptop takeover (the other three computers keys are Phase 1's).
        int("computers.giveback_minutes", 1, 120, 2),
        int("computers.min_dwell_minutes", 1, 120, 5),
        int("computers.lease_beats", 1, 20, 3),
        // PayFast methods. Debit order stays off until the sandbox spike proves a different
        // first amount is allowed (ruling R18); an admin turns it on.
        flag("payfast.card_enabled", true),
        flag("payfast.debit_order_enabled", false),
        // What every invoice says about us. The placeholders stay visible until filled in.
        text("business.trading_name", 100, "Signal Story"),
        text("business.company", 150, "[COMPANY NAME]"),
        text("business.number", 50, "[COMPANY NUMBER]"),
        text("business.address", 300, "[ADDRESS]"),
        text("business.email", 200, "[EMAIL]"),
        flag("business.vat", false),
    ]
});

/// Every Phase 3 setting, in board order.
pub fn defs() -> &'static [SettingDef] {
    &DEFS
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::super::settings::{self, SettingKind, ValueError};
    use super::*;

    /// Each choice key's hand-written `expected` text is the words it accepts, in order, so the 422
    /// message cannot go stale when a word is added to `CONFIRM_METHODS` or `LIVE_HOST_MODES`.
    #[test]
    fn a_choice_keys_expected_text_names_exactly_its_allowed_words() {
        let mut seen = 0;
        for d in defs() {
            if let SettingKind::Choice { allowed, expected } = d.kind {
                assert_eq!(
                    expected,
                    format!("one of: {}", allowed.join(", ")),
                    "{}",
                    d.key
                );
                // The text a refusal carries is that same string.
                assert_eq!(
                    d.validate(&json!("not-a-word")),
                    Err(ValueError::TypeMismatch { expected }),
                    "{}",
                    d.key
                );
                // Case matters: a word in the wrong case is refused.
                assert!(d.validate(&json!(allowed[0].to_uppercase())).is_err());
                seen += 1;
            }
        }
        assert_eq!(seen, 2, "the two Phase 3 choice keys");
    }

    /// One row of the catalogue as the plan states it.
    enum Expect {
        Int(i64, i64, i64),
        Cents(i64),
        Bool(bool),
        Text(usize, &'static str),
        OneOf(&'static [&'static str], &'static str),
    }

    fn table() -> Vec<(&'static str, Expect)> {
        use Expect::*;
        vec![
            ("billing.cycle_day", Int(1, 28, 25)),
            ("billing.month_days", Int(28, 30, 30)),
            ("billing.round_to_cents", Int(1, 100, 100)),
            (
                "billing.merge_next_cycle_if_days_left_at_most",
                Int(0, 5, 1),
            ),
            ("plans.plan1.price_cents", Cents(50_000)),
            ("plans.plan2.price_cents", Cents(150_000)),
            ("addons.posting.price_cents", Cents(50_000)),
            ("plans.buyout_cents", Cents(500_000)),
            ("plans.setup_fee_cents", Cents(0)),
            ("refunds.admin_line_cents", Cents(50_000)),
            ("designer.spot_check_every", Int(1, 100, 10)),
            ("designer.tries_before_hold", Int(1, 10, 3)),
            ("support.answer_within_hours", Int(1, 72, 4)),
            ("notices.second_after_minutes", Int(5, 1_440, 120)),
            ("portal.code_minutes", Int(1, 60, 10)),
            ("portal.code_attempts", Int(1, 10, 5)),
            ("portal.code_resend_seconds", Int(10, 300, 30)),
            ("portal.codes_per_hour", Int(1, 20, 5)),
            ("portal.session_idle_minutes", Int(5, 480, 60)),
            ("portal.session_hours", Int(1, 72, 8)),
            ("preview.confirm_method", OneOf(CONFIRM_METHODS, "both")),
            ("preview.per_contact", Int(1, 10, 1)),
            ("preview.code_minutes", Int(1, 60, 10)),
            ("preview.wrong_tries", Int(1, 10, 3)),
            ("preview.per_device_per_day", Int(1, 20, 2)),
            ("websites.live_check_minutes", Int(1, 120, 10)),
            ("websites.live_host_suffix", Text(100, "signalstory.co.za")),
            ("websites.live_host_mode", OneOf(LIVE_HOST_MODES, "custom")),
            ("computers.giveback_minutes", Int(1, 120, 2)),
            ("computers.min_dwell_minutes", Int(1, 120, 5)),
            ("computers.lease_beats", Int(1, 20, 3)),
            ("payfast.card_enabled", Bool(true)),
            ("payfast.debit_order_enabled", Bool(false)),
            ("business.trading_name", Text(100, "Signal Story")),
            ("business.company", Text(150, "[COMPANY NAME]")),
            ("business.number", Text(50, "[COMPANY NUMBER]")),
            ("business.address", Text(300, "[ADDRESS]")),
            ("business.email", Text(200, "[EMAIL]")),
            ("business.vat", Bool(false)),
        ]
    }

    /// Every key has its default, kind and range from the table, and the registry has no key the
    /// table does not name.
    #[test]
    fn every_key_has_its_default_kind_and_range() {
        let table = table();
        assert_eq!(
            defs().len(),
            table.len(),
            "the catalogue and the table differ in size"
        );
        for (key, expect) in table {
            let d = settings::def(key).unwrap_or_else(|| panic!("{key} is not registered"));
            d.validate(&d.default)
                .unwrap_or_else(|e| panic!("{key} default is invalid: {e:?}"));
            match expect {
                Expect::Int(min, max, default) => {
                    assert_eq!(d.kind, SettingKind::Int { min, max }, "{key}");
                    assert_eq!(d.default, json!(default), "{key}");
                    assert!(d.validate(&json!(min)).is_ok(), "{key} min");
                    assert!(d.validate(&json!(max)).is_ok(), "{key} max");
                    assert_eq!(
                        d.validate(&json!(min - 1)),
                        Err(ValueError::OutOfRange { min, max }),
                        "{key} below min"
                    );
                    assert_eq!(
                        d.validate(&json!(max + 1)),
                        Err(ValueError::OutOfRange { min, max }),
                        "{key} above max"
                    );
                    assert!(matches!(
                        d.validate(&json!("1")),
                        Err(ValueError::TypeMismatch { .. })
                    ));
                }
                Expect::Cents(default) => {
                    assert_eq!(d.kind, SettingKind::Cents, "{key}");
                    assert_eq!(d.default, json!(default), "{key}");
                    assert!(d.validate(&json!(0)).is_ok());
                    assert!(matches!(
                        d.validate(&json!(-1)),
                        Err(ValueError::OutOfRange { .. })
                    ));
                    assert!(matches!(
                        d.validate(&json!(150.5)),
                        Err(ValueError::TypeMismatch { .. })
                    ));
                }
                Expect::Bool(default) => {
                    assert_eq!(d.kind, SettingKind::Bool, "{key}");
                    assert_eq!(d.default, json!(default), "{key}");
                    assert!(matches!(
                        d.validate(&json!(1)),
                        Err(ValueError::TypeMismatch { .. })
                    ));
                }
                Expect::Text(max_len, default) => {
                    assert_eq!(d.kind, SettingKind::Text { max_len }, "{key}");
                    assert_eq!(d.default, json!(default), "{key}");
                    assert!(d.validate(&json!("x".repeat(max_len))).is_ok());
                    assert_eq!(
                        d.validate(&json!("x".repeat(max_len + 1))),
                        Err(ValueError::OutOfRange {
                            min: 0,
                            max: i64::try_from(max_len).unwrap()
                        }),
                        "{key} too long"
                    );
                }
                Expect::OneOf(options, default) => {
                    let SettingKind::Choice { allowed, .. } = d.kind else {
                        panic!("{key} is not a choice");
                    };
                    assert_eq!(allowed, options, "{key}");
                    assert_eq!(d.default, json!(default), "{key}");
                    for option in options {
                        assert!(d.validate(&json!(option)).is_ok(), "{key} {option}");
                    }
                    for bad in [json!("sometimes"), json!(""), json!(1), Value::Null] {
                        assert!(
                            matches!(d.validate(&bad), Err(ValueError::TypeMismatch { .. })),
                            "{key} should refuse {bad}"
                        );
                    }
                }
            }
        }
    }

    /// The two examples the plan names.
    #[test]
    fn cycle_day_and_month_days_edges() {
        let cycle = settings::def("billing.cycle_day").unwrap();
        assert!(cycle.validate(&json!(28)).is_ok());
        assert_eq!(
            cycle.validate(&json!(29)),
            Err(ValueError::OutOfRange { min: 1, max: 28 })
        );
        let month = settings::def("billing.month_days").unwrap();
        assert!(month.validate(&json!(30)).is_ok());
        assert_eq!(
            month.validate(&json!(31)),
            Err(ValueError::OutOfRange { min: 28, max: 30 })
        );
    }

    /// Phase 2 stores these three; a second definition here would fight it.
    #[test]
    fn phase2_keys_not_redefined() {
        for key in [
            "notices.max_per_day",
            "notices.quiet_from",
            "notices.quiet_to",
            "outreach.ignored_hours",
            "rules.ignored_after_hours",
        ] {
            assert!(
                defs().iter().all(|d| d.key != key),
                "{key} belongs to another phase"
            );
        }
        let second = settings::def("notices.second_after_minutes").unwrap();
        assert_eq!(second.default, json!(120));
    }

    /// Keys are unique across Phase 1 and Phase 3 together, and every Phase 3 key is reachable
    /// through the one registry the relay validates against.
    #[test]
    fn keys_are_unique_across_phases_and_reachable() {
        let mut keys: Vec<_> = settings::defs().iter().map(|d| d.key).collect();
        let total = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), total, "a key is defined twice");
        for d in defs() {
            assert_eq!(settings::def(d.key), Some(d), "{}", d.key);
        }
    }

    /// Money is never a float and never negative, and no price is zero except the setup fee.
    #[test]
    fn prices_are_whole_cents() {
        let money = |key: &str| {
            [
                "price_cents",
                "buyout_cents",
                "setup_fee_cents",
                "admin_line_cents",
            ]
            .iter()
            .any(|suffix| key.ends_with(suffix))
        };
        let mut seen = 0;
        for d in defs().iter().filter(|d| money(d.key)) {
            seen += 1;
            assert_eq!(d.kind, SettingKind::Cents, "{}", d.key);
            let value = d.default.as_i64().expect("cents default is a whole number");
            if d.key != "plans.setup_fee_cents" {
                assert!(value > 0, "{} should not default to zero", d.key);
            }
        }
        assert_eq!(seen, 6, "the six money keys");
    }
}
