//! Phase 4 settings: the typed keys Phase 4 owns, chained into the one registry.
//!
//! This file starts with the add-on price keys, because the entrepreneur chat's offer-more
//! action (Phase 5, Task 32) reads the monthly price of every add-on on the board and those
//! keys must resolve in the registry for an offer to name a price. The defaults are the Phase
//! 4 plan's settings list; the posting price stays registered by Phase 3
//! (`addons.posting.price_cents`, same family, one registry either way). The remaining Phase 4
//! keys (the billing retry ladder, posts, go-live and hand-over, `addons.ads_enabled`) land
//! here with the rest of the Phase 4 settings task.
//!
//! Money is whole cents. An admin changes a price through the settings route, which asks for
//! `ChangePricesCommission` for every `addons.*` key, so offering an add-on always names the
//! price in force, never a price written in code.

use std::sync::LazyLock;

use serde_json::json;

use super::settings::{SettingDef, SettingKind};

fn cents(key: &'static str, default: i64) -> SettingDef {
    SettingDef {
        key,
        kind: SettingKind::Cents,
        default: json!(default),
    }
}

static DEFS: LazyLock<Vec<SettingDef>> = LazyLock::new(|| {
    vec![
        cents("addons.google_care_cents", 30_000),
        cents("addons.whatsapp_assistant_cents", 50_000),
        cents("addons.menu_orders_cents", 50_000),
        cents("addons.person_support_cents", 50_000),
        // No price until an admin sets one: ads stay off until then (the board fixture's
        // illustrative price is not a setting default).
        cents("addons.ads_cents", 0),
    ]
});

/// Every Phase 4 setting registered so far.
pub fn defs() -> &'static [SettingDef] {
    &DEFS
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::settings::{self, SettingKind};
    use super::*;

    /// The five price keys every board add-on except posting resolves through (posting's price
    /// is Phase 3's), each with the Phase 4 plan's default, valid, and reachable through the
    /// one registry.
    #[test]
    fn addon_price_defaults_are_the_plans_and_reachable() {
        for (key, default) in [
            ("addons.google_care_cents", 30_000),
            ("addons.whatsapp_assistant_cents", 50_000),
            ("addons.menu_orders_cents", 50_000),
            ("addons.person_support_cents", 50_000),
            ("addons.ads_cents", 0),
        ] {
            let d = defs()
                .iter()
                .find(|d| d.key == key)
                .unwrap_or_else(|| panic!("{key} is not registered by Phase 4"));
            assert_eq!(d.kind, SettingKind::Cents, "{key}");
            assert_eq!(d.default, json!(default), "{key}");
            d.validate(&d.default)
                .unwrap_or_else(|e| panic!("{key} default is invalid: {e:?}"));
            assert!(d.validate(&json!(0)).is_ok(), "{key} accepts zero");
            assert!(d.validate(&json!(-1)).is_err(), "{key} refuses a negative");
            assert_eq!(
                settings::def(key),
                Some(d),
                "{key} is reachable through the one registry"
            );
        }
        assert_eq!(defs().len(), 5, "the five Phase 4 add-on prices");
    }
}
