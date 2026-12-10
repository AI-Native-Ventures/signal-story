//! Scaffold proofs that need no database: the Phase 6 settings are registered where the settings
//! routes look, and each asks for the permission the plan names.

use buzz_core::ss::p6::settings::{p6_defs, p6_permission};
use buzz_core::ss::roles::{Permission, Role};
use buzz_core::ss::settings::{self as registry, SettingKind, ValueError};
use serde_json::json;

use crate::ss::settings::permission_for;

fn permission_for_key(key: &str) -> Option<Permission> {
    permission_for(registry::def(key).unwrap_or_else(|| panic!("{key} is not registered")))
}

/// Guard: `settings::DEFS` chains `p6_defs()`. Without it the keys exist in `buzz-core` but
/// every settings route answers 404 `unknown_setting`. This looks at the registry as the route
/// sees it: every Phase 6 key is there with its own default, kind and permission, and no key in
/// a Phase 6 area is registered by anything else. It does not count the registry, so another
/// phase registering its own keys (outreach.*, notices.*, calls.max_tries) breaks nothing here.
#[test]
fn p6_setting_defaults_match_the_plan() {
    let p6 = p6_defs();
    assert_eq!(p6.len(), 25);
    for want in &p6 {
        let got =
            registry::def(want.key).unwrap_or_else(|| panic!("{} is not registered", want.key));
        assert_eq!(got, want, "{}", want.key);
        assert_eq!(
            permission_for(got),
            p6_permission(want.key),
            "{} permission",
            want.key
        );
        assert!(
            permission_for(got).is_some(),
            "{} has a permission",
            want.key
        );
    }

    // Phase 6 owns these areas outright, and one key of `messages`.
    let owned = |key: &str| {
        matches!(
            key.split('.').next(),
            Some("budgets" | "failures" | "trust" | "browser" | "stand_in")
        ) || key == "messages.read_english_with_original"
    };
    let strays: Vec<_> = registry::defs()
        .iter()
        .map(|d| d.key)
        .filter(|key| owned(key) && !p6.iter().any(|d| d.key == *key))
        .collect();
    assert!(
        strays.is_empty(),
        "keys in a Phase 6 area that p6_defs() does not own: {strays:?}"
    );

    let default_of = |key: &str| {
        registry::def(key)
            .unwrap_or_else(|| panic!("{key} is not registered"))
            .default
            .clone()
    };
    assert_eq!(default_of("budgets.jobs_per_client_per_day"), json!(6));
    assert_eq!(default_of("budgets.warn_percent"), json!(80));
    assert_eq!(default_of("failures.retries"), json!(2));
    assert_eq!(default_of("trust.approvals_to_earn"), json!(20));
    assert_eq!(default_of("trust.spot_check_every"), json!(10));
    assert_eq!(default_of("browser.address_cap_cents"), json!(20000));
    assert_eq!(default_of("browser.work_from_minute"), json!(480));
    assert_eq!(default_of("stand_in.posts_deadline_minute"), json!(1200));
}

/// Guard: the range of `failures.retries` and `trust.spot_check_every` in the registry.
#[test]
fn out_of_range_is_refused_by_the_registry() {
    let retries = registry::def("failures.retries").expect("registered");
    assert_eq!(
        retries.validate(&json!(6)),
        Err(ValueError::OutOfRange { min: 0, max: 5 })
    );
    assert!(retries.validate(&json!(0)).is_ok());
    assert!(retries.validate(&json!(5)).is_ok());
    let spot = registry::def("trust.spot_check_every").expect("registered");
    assert_eq!(
        spot.validate(&json!(1)),
        Err(ValueError::OutOfRange { min: 2, max: 100 })
    );
    let cap = registry::def("browser.address_cap_cents").expect("registered");
    assert_eq!(cap.kind, SettingKind::Cents);
    assert!(cap.validate(&json!(-1)).is_err());
}

/// Guard: `permission_for` sends each new area to the permission the plan names. Only the
/// Everything role holds either permission, so the HTTP test cannot tell the two apart.
#[test]
fn p6_settings_ask_for_the_permissions_the_plan_names() {
    for key in [
        "budgets.warn_percent",
        "budgets.jobs_per_client_per_day",
        "budgets.pause_at_cap",
        "failures.retries",
        "failures.then_needs_person",
        "failures.alert_whatsapp",
        "trust.approvals_to_earn",
        "trust.window_days",
        "trust.spot_check_every",
        "trust.withdraw_to_spot_check",
        "browser.gap_min_minutes",
        "browser.address_cap_cents",
        "browser.keep_proof",
    ] {
        assert_eq!(
            permission_for_key(key),
            Some(Permission::ChangeAgentInstructions),
            "{key}"
        );
    }
    for key in [
        "stand_in.daily_list_deadline_minute",
        "stand_in.daily_list_send",
        "stand_in.posts_deadline_day",
        "stand_in.posts_deadline_minute",
        "stand_in.posts_schedule",
        "messages.read_english_with_original",
    ] {
        assert_eq!(
            permission_for_key(key),
            Some(Permission::ConnectAccountsInviteAdmins),
            "{key}"
        );
    }
}

/// The two permissions are held by Everything only, so "an agent's instructions and budget stay
/// with an admin" is true of every role the app has today.
#[test]
fn only_everything_can_change_agent_budgets_or_stand_in() {
    for permission in [
        Permission::ChangeAgentInstructions,
        Permission::ConnectAccountsInviteAdmins,
    ] {
        for role in [Role::RunTheDay, Role::SeeMoney] {
            assert!(!role.permissions().contains(&permission), "{role:?}");
        }
        assert!(Role::Everything.permissions().contains(&permission));
    }
}
