//! Which settings the Rules and timers screen may change in one save, and what each one asks.
//!
//! This registers no setting and holds no permission. Each key is registered by the phase that owns
//! it, in the one settings registry (`buzz_core::ss::settings`), and what a key asks for is the
//! one answer of `ss::settings::batch_permission_for`; here a key is only allowed
//! into the batch. A key that is not allowed here is refused even when it is a real setting. A
//! phase that wants its keys on the screen adds one `.allow(...)` line to
//! [`RulesRegistry::standard`].
//!
//! A pattern is an exact key (`calls.max_tries`) or, when it ends in a dot, every key under that
//! prefix (`payments.`). The batch needs `ChangeAgentInstructions` and, for each key it touches,
//! that key's own permission as well.

use serde_json::Value;

/// The earliest a sending day may start and the latest it may end, as minutes after midnight.
pub const SENDING_EARLIEST_MINUTE: u32 = 8 * 60;
/// See [`SENDING_EARLIEST_MINUTE`].
pub const SENDING_LATEST_MINUTE: u32 = 18 * 60;

/// Why a value was refused by an extra check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckRefusal {
    /// Short machine code.
    pub code: &'static str,
    /// Plain words for the person.
    pub message: &'static str,
}

/// An extra check on one key's value, on top of the setting's own kind and range.
pub type Check = fn(&Value) -> Result<(), CheckRefusal>;

/// `HH:MM` as minutes after midnight, or `None` when it is not a time of day.
pub fn minutes_of(text: &str) -> Option<u32> {
    let (h, m) = text.split_once(':')?;
    if h.len() != 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// A sending hour may only narrow the day: a time of day from 08:00 to 18:00.
pub fn within_sending_day(value: &Value) -> Result<(), CheckRefusal> {
    let minute = value.as_str().and_then(minutes_of).ok_or(CheckRefusal {
        code: "bad_time",
        message: "Use a time like 08:00.",
    })?;
    if (SENDING_EARLIEST_MINUTE..=SENDING_LATEST_MINUTE).contains(&minute) {
        Ok(())
    } else {
        Err(CheckRefusal {
            code: "outside_sending_hours",
            message: "Sending can only start and end between 08:00 and 18:00.",
        })
    }
}

/// Two keys that are the start and the end of one window. The start must be before the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// The key holding the start.
    pub start: &'static str,
    /// The key holding the end.
    pub end: &'static str,
}

/// One allowed pattern.
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    /// An exact key, or a prefix ending in a dot.
    pub pattern: &'static str,
    /// An extra check on the value, if any.
    pub check: Option<Check>,
}

impl Rule {
    /// Whether this rule covers `key`.
    pub fn covers(&self, key: &str) -> bool {
        if self.pattern.ends_with('.') {
            key.starts_with(self.pattern)
        } else {
            key == self.pattern
        }
    }
}

/// The keys a batch may touch.
#[derive(Debug, Clone, Default)]
pub struct RulesRegistry {
    rules: Vec<Rule>,
    windows: Vec<Window>,
}

impl RulesRegistry {
    /// A registry that allows nothing.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Allow an exact key, or every key under a prefix that ends in a dot.
    #[must_use]
    pub fn allow(mut self, pattern: &'static str) -> Self {
        self.rules.push(Rule {
            pattern,
            check: None,
        });
        self
    }

    /// [`Self::allow`] with an extra check on the value.
    #[must_use]
    pub fn allow_checked(mut self, pattern: &'static str, check: Check) -> Self {
        self.rules.push(Rule {
            pattern,
            check: Some(check),
        });
        self
    }

    /// Allow the two keys of a sending window: each a time from 08:00 to 18:00 and the start
    /// before the end.
    #[must_use]
    pub fn allow_sending_window(mut self, start: &'static str, end: &'static str) -> Self {
        self = self
            .allow_checked(start, within_sending_day)
            .allow_checked(end, within_sending_day);
        self.windows.push(Window { start, end });
        self
    }

    /// The rule that covers `key`, if any. The first listed wins.
    pub fn rule_for(&self, key: &str) -> Option<&Rule> {
        self.rules.iter().find(|r| r.covers(key))
    }

    /// The window `key` is one end of, if any.
    pub fn window_of(&self, key: &str) -> Option<Window> {
        self.windows
            .iter()
            .copied()
            .find(|w| w.start == key || w.end == key)
    }

    /// The Rules and timers screen's keys: those named in the plan, each registered by its owner.
    /// What each key asks for is `ss::settings::permission_for`, not a line here.
    ///
    /// * `outreach.ignored_hours`, `outreach.send_start` and `outreach.send_end` (Phase 2). The
    ///   sending hours may only narrow 08:00 to 18:00. The sending cap per number is a column of
    ///   the synced number, saved by Phase 2's own route, not a setting, so it is not here.
    /// * `calls.max_tries` (Phase 5), whose permission is its owner's batch route's.
    /// * `notices.quiet_from` and `notices.quiet_to` (Phase 2).
    ///
    /// * `preview.` (Phase 3, P3-T09): the five free preview limits of the screen's last section.
    /// * `billing.retry_days`, `billing.call_day`, `billing.pause_day`, `billing.takedown_day`,
    ///   `posts.post_on_day_default` and `posts.client_can_require_ok` (Phase 4, P4-T17): "When a
    ///   payment fails" and "Posts we put up for clients". Named one by one, because `billing.`
    ///   also holds the prices. A key no phase has registered yet is allowed here and is simply not
    ///   listed or saved (the screen then leaves its section out).
    pub fn standard() -> Self {
        Self::empty()
            .allow("outreach.ignored_hours")
            .allow_sending_window("outreach.send_start", "outreach.send_end")
            .allow("calls.max_tries")
            .allow("notices.quiet_from")
            .allow("notices.quiet_to")
            .allow("preview.")
            .allow("billing.retry_days")
            .allow("billing.call_day")
            .allow("billing.pause_day")
            .allow("billing.takedown_day")
            .allow("posts.post_on_day_default")
            .allow("posts.client_can_require_ok")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rules_settings_times_are_parsed_strictly() {
        assert_eq!(minutes_of("08:00"), Some(480));
        assert_eq!(minutes_of("18:00"), Some(1080));
        for bad in [
            "8:00", "08:0", "24:00", "08:60", "0800", "", "08:00 ", "ab:cd",
        ] {
            assert_eq!(minutes_of(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn rules_settings_sending_hours_may_only_narrow_08_to_18() {
        for ok in ["08:00", "09:30", "18:00"] {
            assert!(within_sending_day(&json!(ok)).is_ok(), "{ok}");
        }
        for early in ["07:59", "00:00", "19:00", "18:01"] {
            assert_eq!(
                within_sending_day(&json!(early)).map_err(|e| e.code),
                Err("outside_sending_hours"),
                "{early}"
            );
        }
        for bad in [json!(9), json!("nine"), json!(null)] {
            assert_eq!(
                within_sending_day(&bad).map_err(|e| e.code),
                Err("bad_time"),
                "{bad}"
            );
        }
    }

    #[test]
    fn rules_settings_patterns_are_exact_or_prefix() {
        let r = RulesRegistry::empty()
            .allow("calls.max_tries")
            .allow("payments.");
        assert!(r.rule_for("calls.max_tries").is_some());
        assert!(r.rule_for("calls.max_tries_more").is_none());
        assert!(r.rule_for("calls.").is_none());
        assert!(r.rule_for("payments.retry_days").is_some());
        assert!(r.rule_for("payment.retry_days").is_none());
        assert!(r.rule_for("people.stand_in_admin_id").is_none());
    }

    #[test]
    fn rules_settings_standard_registry_names_the_plan_keys() {
        let r = RulesRegistry::standard();
        for key in [
            "outreach.ignored_hours",
            "outreach.send_start",
            "outreach.send_end",
            "calls.max_tries",
            "notices.quiet_from",
            "notices.quiet_to",
            "preview.confirm_method",
            "preview.per_contact",
            "preview.code_minutes",
            "preview.wrong_tries",
            "preview.per_device_per_day",
            "billing.retry_days",
            "billing.call_day",
            "billing.pause_day",
            "billing.takedown_day",
            "posts.post_on_day_default",
            "posts.client_can_require_ok",
        ] {
            assert!(r.rule_for(key).is_some(), "{key}");
        }
        for key in [
            "people.stand_in_admin_id",
            "people.stand_in_after_minutes",
            "computers.takeover_minutes",
            "trust.approvals_to_earn",
            "plans.plan1.price_cents",
            // The prices sit in the same area as the payment steps and stay out.
            "billing.cycle_day",
            "billing.month_days",
            "billing.round_to_cents",
            "posts.anything_else",
        ] {
            assert!(r.rule_for(key).is_none(), "{key}");
        }
        assert!(r
            .rule_for("outreach.send_start")
            .is_some_and(|x| x.check.is_some()));
        assert!(r
            .rule_for("outreach.send_end")
            .is_some_and(|x| x.check.is_some()));
        assert!(r
            .rule_for("outreach.ignored_hours")
            .is_some_and(|x| x.check.is_none()));
        assert_eq!(
            r.window_of("outreach.send_end"),
            Some(Window {
                start: "outreach.send_start",
                end: "outreach.send_end"
            })
        );
    }
}
