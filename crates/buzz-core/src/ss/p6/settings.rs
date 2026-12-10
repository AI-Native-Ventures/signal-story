//! The Phase 6 settings: the 25 keys behind the agent controls, browser rules, stand-in and
//! chat-language screens. Pure data: key, kind, range, start value and the permission an admin
//! needs to change each one. Storage and the HTTP routes are the Phase 1 settings code.

use serde_json::json;

use crate::ss::roles::Permission;
use crate::ss::settings::{SettingDef, SettingKind};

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

/// Every Phase 6 setting, in the order of the plan's settings table.
pub fn p6_defs() -> Vec<SettingDef> {
    vec![
        // AgentsControl: jobs for each client, warn point, what a cap does.
        int("budgets.jobs_per_client_per_day", 1, 100, 6),
        int("budgets.warn_percent", 1, 100, 80),
        flag("budgets.pause_at_cap", true),
        // AgentsControl: try again, then what, and the WhatsApp flag (delivery is Phase 3's).
        int("failures.retries", 0, 5, 2),
        flag("failures.then_needs_person", true),
        flag("failures.alert_whatsapp", true),
        // Autonomy: one threshold for agents and sites.
        int("trust.approvals_to_earn", 1, 500, 20),
        int("trust.window_days", 7, 90, 30),
        int("trust.spot_check_every", 2, 100, 10),
        flag("trust.withdraw_to_spot_check", false),
        // BrowserRules. Minutes are minutes after midnight, Johannesburg time.
        int("browser.gap_min_minutes", 0, 60, 2),
        int("browser.gap_max_minutes", 0, 120, 5),
        int("browser.work_from_minute", 0, 1439, 480),
        int("browser.work_to_minute", 1, 1440, 1080),
        flag("browser.schedule_ahead", true),
        flag("browser.keep_proof", true),
        int("browser.proof_days", 7, 365, 90),
        flag("browser.save_post_link", true),
        SettingDef {
            key: "browser.address_cap_cents",
            kind: SettingKind::Cents,
            default: json!(20_000),
        },
        // SettingsPeople: what the stand-in does when a deadline passes (0 = Sunday).
        int("stand_in.daily_list_deadline_minute", 0, 1439, 480),
        flag("stand_in.daily_list_send", true),
        int("stand_in.posts_deadline_day", 0, 6, 0),
        int("stand_in.posts_deadline_minute", 0, 1439, 1200),
        flag("stand_in.posts_schedule", true),
        // SettingsMsgs: read French chats in English with the original beside it.
        flag("messages.read_english_with_original", true),
    ]
}

/// The two People settings the stand-in reads (P6-T24). The Phase 1 People screen was meant to
/// register them and never did, so Phase 6 registers them here, beside the `stand_in.*` rules, in
/// its own list so [`p6_defs`] stays the plan's 25 keys.
///
/// `people.stand_in_admin_id` is the admin id of the named stand-in as text, or "" when nobody is
/// named (nothing is then approved on its own). The relay checks the id on every change (it must
/// be an active admin whose role can approve, see `ss::p6::standin::validate`).
/// `people.stand_in_after_minutes` is how long an approval waits for the owner before it is handed
/// to the stand-in.
pub fn people_defs() -> Vec<SettingDef> {
    vec![
        SettingDef {
            key: "people.stand_in_admin_id",
            kind: SettingKind::Text { max_len: 36 },
            default: json!(""),
        },
        int("people.stand_in_after_minutes", 5, 10_080, 120),
    ]
}

/// The permission an admin needs to change a Phase 6 setting, or `None` when `key` is not one.
///
/// An agent's instructions and budget always stay with an admin, so budgets, failures, trust and
/// browser need `ChangeAgentInstructions` (only the Everything role holds it). The stand-in, who
/// it is and when it takes over, and the chat-language switch need `ConnectAccountsInviteAdmins`.
pub fn p6_permission(key: &str) -> Option<Permission> {
    if !p6_defs().iter().any(|d| d.key == key) && !people_defs().iter().any(|d| d.key == key) {
        return None;
    }
    match key.split('.').next().unwrap_or(key) {
        "budgets" | "failures" | "trust" | "browser" => Some(Permission::ChangeAgentInstructions),
        "stand_in" | "messages" | "people" => Some(Permission::ConnectAccountsInviteAdmins),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn default_of(defs: &[SettingDef], key: &str) -> Value {
        defs.iter()
            .find(|d| d.key == key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .default
            .clone()
    }

    #[test]
    fn p6_setting_defaults_match_the_plan() {
        let d = p6_defs();
        assert_eq!(d.len(), 25);
        assert_eq!(default_of(&d, "budgets.jobs_per_client_per_day"), json!(6));
        assert_eq!(default_of(&d, "budgets.warn_percent"), json!(80));
        assert_eq!(default_of(&d, "failures.retries"), json!(2));
        assert_eq!(default_of(&d, "trust.approvals_to_earn"), json!(20));
        assert_eq!(default_of(&d, "trust.spot_check_every"), json!(10));
        assert_eq!(default_of(&d, "browser.address_cap_cents"), json!(20000));
        assert_eq!(default_of(&d, "browser.work_from_minute"), json!(480));
        assert_eq!(
            default_of(&d, "stand_in.posts_deadline_minute"),
            json!(1200)
        );
    }

    #[test]
    fn every_default_is_valid_for_its_own_kind_and_keys_are_unique() {
        let d = p6_defs();
        let mut keys: Vec<_> = d.iter().map(|x| x.key).collect();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), d.len());
        for def in &d {
            def.validate(&def.default)
                .unwrap_or_else(|e| panic!("{}: {e:?}", def.key));
        }
    }

    #[test]
    fn ranges_match_the_plan_table() {
        let d = p6_defs();
        let range = |key: &str| match d.iter().find(|x| x.key == key).map(|x| x.kind) {
            Some(SettingKind::Int { min, max }) => (min, max),
            other => panic!("{key}: {other:?}"),
        };
        assert_eq!(range("failures.retries"), (0, 5));
        assert_eq!(range("trust.spot_check_every"), (2, 100));
        assert_eq!(range("trust.approvals_to_earn"), (1, 500));
        assert_eq!(range("browser.work_from_minute"), (0, 1439));
        assert_eq!(range("browser.work_to_minute"), (1, 1440));
        assert_eq!(range("stand_in.posts_deadline_day"), (0, 6));
        assert_eq!(
            d.iter()
                .find(|x| x.key == "browser.address_cap_cents")
                .map(|x| x.kind),
            Some(SettingKind::Cents)
        );
    }

    #[test]
    fn each_area_asks_for_the_permission_the_plan_names() {
        for def in p6_defs() {
            let want = match def.area() {
                "budgets" | "failures" | "trust" | "browser" => Permission::ChangeAgentInstructions,
                "stand_in" | "messages" => Permission::ConnectAccountsInviteAdmins,
                other => panic!("unexpected area {other}"),
            };
            assert_eq!(p6_permission(def.key), Some(want), "{}", def.key);
        }
        // A key that is not a Phase 6 key gets nothing from here, even in a Phase 6 area.
        assert_eq!(p6_permission("messages.something_else"), None);
        assert_eq!(p6_permission("trust.nope"), None);
        assert_eq!(p6_permission("computers.takeover_minutes"), None);
    }
}
