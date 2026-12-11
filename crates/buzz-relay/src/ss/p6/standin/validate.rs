//! Who may be the stand-in.
//!
//! The stand-in is named by the setting `people.stand_in_admin_id`. The person must be an active
//! admin whose role can approve (Everything, or Run the day; See money only cannot). The check runs
//! when the setting changes (inside the settings transaction, with the admin row locked against a
//! concurrent demotion) and again on every tick, so a stand-in who is demoted or removed afterwards
//! stops acting at the next tick: the rule fails closed.
//!
//! Cost: one primary key read of `ss_admins`.

use serde_json::Value;
use sqlx::PgConnection;
use ss_p6_rules::standin as rule;
use uuid::Uuid;

use buzz_core::ss::roles::Role;
use buzz_db::ss_p6::standin as store;

/// The setting that names the stand-in.
pub const STAND_IN_KEY: &str = "people.stand_in_admin_id";

/// Why a value for the stand-in setting was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    /// Short machine code, answered as the `error` of a 422.
    pub code: &'static str,
    /// Plain words for the person.
    pub message: &'static str,
}

/// The one refusal this check gives.
pub const CANNOT_APPROVE: Refusal = Refusal {
    code: "stand_in_cannot_approve",
    message: "A stand-in must be an active admin who can approve things. Pick someone with the Everything or Run the day role.",
};

fn rule_role(role: &str) -> Option<rule::Role> {
    match Role::parse(role)? {
        Role::Everything => Some(rule::Role::Everything),
        Role::RunTheDay => Some(rule::Role::RunTheDay),
        Role::SeeMoney => Some(rule::Role::SeeMoney),
    }
}

/// Whether an admin row may stand in: active, a known role, and a role that can stand in.
fn may_stand_in(row: &store::AdminRow) -> bool {
    row.status == "active" && rule_role(&row.role).is_some_and(rule::can_stand_in)
}

/// The settings hook: refuse a value for `people.stand_in_admin_id` that does not name an admin who
/// can approve. Any other key passes. An empty value clears the stand-in and is allowed.
///
/// The admin row is read with a share lock, so a role change that would make the check wrong waits
/// for the settings transaction.
pub async fn refuse_setting(
    conn: &mut PgConnection,
    key: &str,
    value: &Value,
) -> Result<Option<Refusal>, sqlx::Error> {
    if key != STAND_IN_KEY {
        return Ok(None);
    }
    let Some(text) = value.as_str() else {
        // The settings registry already refused a non-text value; this stays closed regardless.
        return Ok(Some(CANNOT_APPROVE));
    };
    if text.is_empty() {
        return Ok(None);
    }
    let Ok(id) = Uuid::parse_str(text) else {
        return Ok(Some(CANNOT_APPROVE));
    };
    Ok(match store::admin_for_share(conn, id).await? {
        Some(row) if may_stand_in(&row) => None,
        _ => Some(CANNOT_APPROVE),
    })
}

/// The stand-in who may act right now: the named admin, if they are still active and their role can
/// approve. `None` when nobody is named or the named person no longer qualifies.
pub async fn named_stand_in(
    conn: &mut PgConnection,
) -> Result<Option<(Uuid, String)>, sqlx::Error> {
    let stored = crate::ss::p6::trust::setting_value(conn, STAND_IN_KEY).await?;
    let Some(id) = stored.as_str().and_then(|t| Uuid::parse_str(t).ok()) else {
        return Ok(None);
    };
    Ok(match store::admin(conn, id).await? {
        Some(row) if may_stand_in(&row) => Some((id, row.name)),
        _ => None,
    })
}
