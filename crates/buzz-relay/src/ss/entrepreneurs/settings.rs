//! The Phase 5 settings as the relay sees them.
//!
//! The settings themselves (key, kind, range, default, the words of a choice) are data in
//! `buzz_core::ss::settings_p5`, chained into the one registry `buzz_core::ss::settings`, so
//! `ss::settings::get`, `set_checked` and the activity log treat them like every other setting.
//! This module only says which of them the batch route may change.
//!
//! Two keys this phase reads are owned elsewhere: `billing.month_days` (Phase 3) and
//! `outreach.ignored_hours` (Phase 2). They are not Phase 5 keys, so the batch route refuses them.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use buzz_core::ss::settings::{self as registry, SettingDef};
use buzz_core::ss::settings_p5;

/// The keys of this phase, as registered in the shared registry.
static KEYS: LazyLock<BTreeSet<&'static str>> =
    LazyLock::new(|| settings_p5::defs().iter().map(|d| d.key).collect());

/// A Phase 5 setting by its exact key, from the shared registry. `None` for any other key,
/// including a key of another phase.
pub fn def(key: &str) -> Option<&'static SettingDef> {
    KEYS.contains(key).then(|| registry::def(key)).flatten()
}

/// Every Phase 5 setting, in the order of the Settings table.
pub fn defs() -> Vec<&'static SettingDef> {
    registry::defs()
        .iter()
        .filter(|d| KEYS.contains(d.key))
        .collect()
}

/// Whether the batch route may change this key: it is one of this phase's settings and in one of
/// this phase's areas. Anything else is refused with `key_not_allowed` before the value is looked at.
pub fn batch_may_change(key: &str) -> bool {
    def(key).is_some_and(|d| settings_p5::AREAS.contains(&d.area()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_lists_exactly_the_phase_five_keys_from_the_shared_registry() {
        let own = defs();
        assert_eq!(own.len(), 37);
        for def in &own {
            assert!(batch_may_change(def.key), "{}", def.key);
        }
        assert!(own.iter().all(|d| registry::def(d.key) == Some(*d)));
    }

    #[test]
    fn other_phases_keys_are_not_ours() {
        for key in [
            "computers.takeover_minutes",
            "connections.check_interval_minutes",
            "billing.month_days",
            "outreach.ignored_hours",
            "support.answer_within_hours",
            "people.stand_in_after_minutes",
            "calls.nothing_like_it",
        ] {
            assert!(def(key).is_none(), "{key}");
            assert!(!batch_may_change(key), "{key}");
        }
    }
}
