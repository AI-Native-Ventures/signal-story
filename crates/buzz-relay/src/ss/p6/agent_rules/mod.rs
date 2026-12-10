//! Agent instructions, may-do levels and limits.
//!
//! An agent's rules are a numbered list of plain-text instructions (a new version on every save),
//! a level for each thing it may do (alone, ask first, never) and a few numbers it works within.
//! The screen reads them with `GET /api/ss/agents/{slug}/rules` and saves with
//! `PUT /api/ss/agents/{slug}/rules`.
//!
//! * A save writes version + 1 in one transaction, under a lock on the agent, so two saves at once
//!   make one new version and the second answers `409 stale_version` with the version now in force.
//! * What can be set comes from the registry ([`registry`]): a level or limit the agent does not
//!   have is refused, so a typo cannot create one. Promising a price or a discount can never be set
//!   to Alone (`422 never_alone`): money and promises stay with a person.
//! * An instruction is only ever prompt text for that agent. The relay stores it, shows it and
//!   hands it to the Mac with a claimed job ([`envelope`]); it never parses or runs one.
//! * [`append_item`] is the one function the agent chat calls for "Yes, make that a rule".
//!
//! Cost shape: 7 agents, under 40 rows each. The screen is one statement of four index range scans
//! plus one read of `trust.spot_check_every`; a save is a lock, a read, an insert, two upserts and
//! an activity line, whatever the number of keys.

use axum::Router;
use buzz_core::ss::settings::SettingDef;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};

use crate::ss::activity::{self, Actor, Entry, Target};

/// The routes.
pub mod api;
/// What the Mac is handed with a claimed job.
pub mod envelope;
/// What each agent may be told about.
pub mod registry;

pub use envelope::{envelope, Envelope};
pub use registry::Level;

/// The most instructions an agent has.
pub const MAX_ITEMS: usize = 30;
/// The longest instruction, in characters.
pub const MAX_ITEM_CHARS: usize = 500;
/// The longest note on a version, in characters (the column's check).
pub const MAX_NOTE_CHARS: usize = 200;

/// The setting the spot check number is read from for every agent that has no setting of its own.
pub const SPOT_CHECK_KEY: &str = "trust.spot_check_every";

/// The one setting the spot check number of `slug` is read from. The designer has its own,
/// registered by Phase 3 (`designer.spot_check_every`); the number is never kept twice, so the
/// designer's screen shows that key and no other. Every other agent reads [`SPOT_CHECK_KEY`].
pub fn spot_check_key(slug: &str) -> &'static str {
    match slug {
        "designer" => "designer.spot_check_every",
        _ => SPOT_CHECK_KEY,
    }
}

/// Why rules could not be read or saved.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum RulesError {
    /// There is no agent with that slug.
    #[error("no such agent")]
    UnknownAgent,
    /// An instruction is empty.
    #[error("an instruction cannot be empty")]
    ItemEmpty,
    /// An instruction is longer than [`MAX_ITEM_CHARS`].
    #[error("an instruction is at most {MAX_ITEM_CHARS} characters")]
    ItemTooLong,
    /// More than [`MAX_ITEMS`] instructions.
    #[error("an agent has at most {MAX_ITEMS} instructions")]
    TooManyItems,
    /// A level that is not alone, ask_first or never.
    #[error("{0} is not a level")]
    BadLevel(String),
    /// A thing the agent may do that is not in its registry.
    #[error("{0} is not something this agent may do")]
    UnknownAction(String),
    /// A thing that can never be Alone was set to Alone.
    #[error("{0} can never be set to Alone")]
    NeverAlone(String),
    /// A limit the agent does not have.
    #[error("{0} is not a limit of this agent")]
    UnknownLimit(String),
    /// A limit value that is not a whole number in its range.
    #[error("{0} is not an allowed value")]
    BadLimitValue(String),
    /// A limit that is a registered setting, changed by a role that lacks the setting's permission.
    #[error("{0} is not allowed for this role")]
    NotAllowed(String),
    /// The note is longer than [`MAX_NOTE_CHARS`].
    #[error("a note is at most {MAX_NOTE_CHARS} characters")]
    NoteTooLong,
    /// The caller loaded another version than the one in force.
    #[error("the rules are at version {current}")]
    Stale {
        /// The version in force.
        current: i32,
    },
    /// The database failed.
    #[error("database error: {0}")]
    Database(String),
}

impl From<sqlx::Error> for RulesError {
    fn from(e: sqlx::Error) -> Self {
        RulesError::Database(e.to_string())
    }
}

impl From<activity::ActivityError> for RulesError {
    fn from(e: activity::ActivityError) -> Self {
        RulesError::Database(e.to_string())
    }
}

/// Check and clean a list of instructions: trimmed, none empty, none over [`MAX_ITEM_CHARS`], at
/// most [`MAX_ITEMS`].
pub fn clean_items(items: &[String]) -> Result<Vec<String>, RulesError> {
    if items.len() > MAX_ITEMS {
        return Err(RulesError::TooManyItems);
    }
    items
        .iter()
        .map(|item| {
            let item = item.trim();
            if item.is_empty() {
                Err(RulesError::ItemEmpty)
            } else if item.chars().count() > MAX_ITEM_CHARS {
                Err(RulesError::ItemTooLong)
            } else {
                Ok(item.to_owned())
            }
        })
        .collect()
}

/// A change to the levels and limits, checked against the agent's registry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// `(action_key, level)` to set.
    pub levels: Vec<(String, Level)>,
    /// `(limit key, value)` to set.
    pub limits: Vec<(String, i64)>,
}

/// Check the levels and limits of a save against `slug`'s registry.
pub fn check_changes(
    slug: &str,
    levels: &[(String, String)],
    limits: &[(String, Value)],
) -> Result<Changes, RulesError> {
    let agent = registry::agent(slug).ok_or(RulesError::UnknownAgent)?;
    let mut out = Changes::default();
    for (key, level) in levels {
        let action = agent
            .action(key)
            .ok_or_else(|| RulesError::UnknownAction(key.clone()))?;
        let level = Level::parse(level).ok_or_else(|| RulesError::BadLevel(level.clone()))?;
        if level == Level::Alone && action.never_alone {
            return Err(RulesError::NeverAlone(key.clone()));
        }
        out.levels.push((key.clone(), level));
    }
    for (key, value) in limits {
        let limit = agent
            .limit(key)
            .ok_or_else(|| RulesError::UnknownLimit(key.clone()))?;
        let (min, max) = limit.range();
        let number = value
            .as_i64()
            .filter(|n| (min..=max).contains(n))
            .ok_or_else(|| RulesError::BadLimitValue(key.clone()))?;
        out.limits.push((key.clone(), number));
    }
    Ok(out)
}

/// The levels in force: the registry's start level, overlaid with what is stored.
///
/// A thing that can never be Alone is never Alone here, whatever is stored: the save route refuses
/// it, but the table can be written by other code, and this is what the agent's envelope and the
/// screen are built from. A stored `alone` on such a thing reads as [`Level::Never`], the
/// strictest level, so a bad row can only make the agent do less.
pub(crate) fn effective_levels(
    slug: &str,
    stored: &[(String, String)],
) -> Vec<(&'static registry::ActionDef, Level)> {
    let Some(agent) = registry::agent(slug) else {
        return Vec::new();
    };
    agent
        .actions
        .iter()
        .map(|a| {
            let level = stored
                .iter()
                .find(|(key, _)| key == a.key)
                .and_then(|(_, level)| Level::parse(level))
                .unwrap_or(a.start);
            let level = if a.never_alone && level == Level::Alone {
                Level::Never
            } else {
                level
            };
            (a, level)
        })
        .collect()
}

/// A plain sentence saying what a save changed, for the history list when the admin wrote no note.
pub fn summary(
    before: &[String],
    after: &[String],
    levels_changed: usize,
    limits_changed: usize,
) -> String {
    let count_new = |from: &[String], to: &[String]| {
        let mut left: Vec<&String> = from.iter().collect();
        to.iter()
            .filter(|item| match left.iter().position(|x| x == item) {
                Some(at) => {
                    left.swap_remove(at);
                    false
                }
                None => true,
            })
            .count()
    };
    let added = count_new(before, after);
    let removed = count_new(after, before);
    let plural = |n: usize, one: &str, many: &str| {
        if n == 1 {
            format!("{n} {one}")
        } else {
            format!("{n} {many}")
        }
    };
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(format!(
            "added {}",
            plural(added, "instruction", "instructions")
        ));
    }
    if removed > 0 {
        parts.push(format!(
            "removed {}",
            plural(removed, "instruction", "instructions")
        ));
    }
    if levels_changed > 0 {
        parts.push(format!(
            "changed {}",
            plural(levels_changed, "level", "levels")
        ));
    }
    if limits_changed > 0 {
        parts.push(format!(
            "changed {}",
            plural(limits_changed, "limit", "limits")
        ));
    }
    if parts.is_empty() {
        return "Saved with no changes.".to_owned();
    }
    let mut text = parts.join(", ");
    if let Some(first) = text.get(..1) {
        text = first.to_uppercase() + &text[1..];
    }
    text.push('.');
    text
}

/// The value of a registered whole-number setting now: its stored newest value, or its default.
pub(crate) async fn setting_value(
    conn: &mut PgConnection,
    key: &str,
) -> Result<Option<i64>, RulesError> {
    let stored = buzz_db::ss_settings::latest(conn, key).await?;
    Ok(stored
        .map(|(_, value)| value)
        .or_else(|| buzz_core::ss::settings::def(key).map(|def| def.default.clone()))
        .and_then(|value| value.as_i64()))
}

fn items_of(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// One save: the new instruction list and the level and limit changes. `None` keeps what is in
/// force.
#[derive(Debug, Clone, Default)]
pub struct Save {
    /// The version the caller loaded. A save of any other version is refused.
    pub base_version: i32,
    /// The whole new list of instructions, or `None` to keep the list.
    pub items: Option<Vec<String>>,
    /// Levels to set (others stay).
    pub levels: Vec<(String, String)>,
    /// Limits to set (others stay).
    pub limits: Vec<(String, Value)>,
    /// What the admin says changed, or empty for a plain sentence made from the change.
    pub note: String,
}

/// Write version + 1 of `slug`'s rules inside the caller's transaction and return it, with the
/// `agent.instructions_changed` activity line. Takes the agent's lock first, so a second save in
/// another transaction waits for this one to commit and then sees its version.
///
/// `may_change` says whether the caller holds what a setting asks for (the one registry's answer,
/// asked by the route). A limit that is a registered setting is written only when it is true for
/// that setting; otherwise the save is refused (`NotAllowed`) before anything is written.
pub async fn save_in_tx(
    tx: &mut PgConnection,
    slug: &str,
    save: Save,
    actor: Actor,
    now: DateTime<Utc>,
    may_change: &(dyn Fn(&SettingDef) -> bool + Sync),
) -> Result<i32, RulesError> {
    registry::agent(slug).ok_or(RulesError::UnknownAgent)?;
    let items = save.items.as_deref().map(clean_items).transpose()?;
    let changes = check_changes(slug, &save.levels, &save.limits)?;
    let note = save.note.trim().to_owned();
    if note.chars().count() > MAX_NOTE_CHARS {
        return Err(RulesError::NoteTooLong);
    }

    buzz_db::ss_p6::agent_rules::lock(tx, slug).await?;
    let (current, current_items) = buzz_db::ss_p6::agent_rules::latest(tx, slug)
        .await?
        .map(|(v, items)| (v, items_of(&items)))
        .unwrap_or((0, Vec::new()));
    if save.base_version != current {
        return Err(RulesError::Stale { current });
    }
    let next = current + 1;
    let items = items.unwrap_or_else(|| current_items.clone());

    let stored_levels = buzz_db::ss_p6::agent_rules::levels(tx, slug).await?;
    let in_force = effective_levels(slug, &stored_levels);
    let level_changes: Vec<_> = changes
        .levels
        .iter()
        .filter(|(key, level)| {
            in_force
                .iter()
                .find(|(a, _)| a.key == key)
                .is_none_or(|(_, now)| now != level)
        })
        .collect();
    let stored_limits = buzz_db::ss_p6::agent_rules::limits(tx, slug).await?;
    let agent = registry::agent(slug).ok_or(RulesError::UnknownAgent)?;
    let mut limit_changes: Vec<&(String, i64)> = Vec::new();
    for change in &changes.limits {
        let (key, value) = change;
        let limit = agent
            .limit(key)
            .ok_or_else(|| RulesError::UnknownLimit(key.clone()))?;
        let now = match limit.setting {
            // A limit behind a setting is that setting: its value now is the setting's.
            Some(setting) => setting_value(tx, setting).await?,
            None => stored_limits
                .iter()
                .find(|(k, _)| k == key)
                .and_then(|(_, v)| v.as_i64())
                .or(Some(limit.start)),
        };
        if now != Some(*value) {
            if let Some(def) = limit.setting_def() {
                if !may_change(def) {
                    return Err(RulesError::NotAllowed(key.clone()));
                }
            }
            limit_changes.push(change);
        }
    }

    let note = if note.is_empty() {
        summary(
            &current_items,
            &items,
            level_changes.len(),
            limit_changes.len(),
        )
    } else {
        note
    };
    buzz_db::ss_p6::agent_rules::insert_version(
        tx,
        slug,
        next,
        &json!(items),
        &note,
        actor.admin_id(),
        now,
    )
    .await?;
    if !changes.levels.is_empty() {
        let keys: Vec<String> = changes.levels.iter().map(|(k, _)| k.clone()).collect();
        let levels: Vec<String> = changes
            .levels
            .iter()
            .map(|(_, l)| l.as_str().to_owned())
            .collect();
        buzz_db::ss_p6::agent_rules::set_levels(tx, slug, &keys, &levels).await?;
    }
    // A limit behind a setting is saved through the one settings path (validated, versioned, with
    // its own `setting.changed` line); the others are rows of this agent's limits.
    let mut own: Vec<&(String, i64)> = Vec::new();
    for change in &changes.limits {
        let limit = agent
            .limit(&change.0)
            .ok_or_else(|| RulesError::UnknownLimit(change.0.clone()))?;
        match limit.setting {
            Some(setting) => {
                if limit_changes.iter().any(|c| c.0 == change.0) {
                    crate::ss::settings::set_checked(
                        &mut *tx,
                        setting,
                        json!(change.1),
                        actor.clone(),
                        None,
                    )
                    .await
                    .map_err(|e| match e {
                        crate::ss::settings::SettingError::TypeMismatch { .. }
                        | crate::ss::settings::SettingError::OutOfRange { .. } => {
                            RulesError::BadLimitValue(change.0.clone())
                        }
                        other => RulesError::Database(other.to_string()),
                    })?;
                }
            }
            None => own.push(change),
        }
    }
    if !own.is_empty() {
        let keys: Vec<String> = own.iter().map(|(k, _)| k.clone()).collect();
        let values: Vec<Value> = own.iter().map(|(_, v)| json!(v)).collect();
        buzz_db::ss_p6::agent_rules::set_limits(tx, slug, &keys, &values).await?;
    }
    activity::record(
        tx,
        Entry {
            actor,
            action: "agent.instructions_changed",
            target: Target::new("agent", slug),
            details: json!({"agent": slug, "from": current, "to": next}),
        },
    )
    .await?;
    Ok(next)
}

/// Add one instruction to the end of `slug`'s list as the next version: "Yes, make that a rule"
/// in the agent chat. It joins the caller's transaction (the caller commits), takes the same lock
/// as a save, and is refused when the list is full or the text is empty or too long. Returns the
/// new version.
pub async fn append_item(
    tx: &mut PgConnection,
    slug: &str,
    text: &str,
    actor: Actor,
    now: DateTime<Utc>,
) -> Result<i32, RulesError> {
    registry::agent(slug).ok_or(RulesError::UnknownAgent)?;
    let added = clean_items(&[text.to_owned()])?;
    buzz_db::ss_p6::agent_rules::lock(tx, slug).await?;
    let (current, mut items) = buzz_db::ss_p6::agent_rules::latest(tx, slug)
        .await?
        .map(|(v, items)| (v, items_of(&items)))
        .unwrap_or((0, Vec::new()));
    items.extend(added);
    if items.len() > MAX_ITEMS {
        return Err(RulesError::TooManyItems);
    }
    let next = current + 1;
    buzz_db::ss_p6::agent_rules::insert_version(
        tx,
        slug,
        next,
        &json!(items),
        "Added from a chat with the agent.",
        actor.admin_id(),
        now,
    )
    .await?;
    activity::record(
        tx,
        Entry {
            actor,
            action: "agent.instructions_changed",
            target: Target::new("agent", slug),
            details: json!({"agent": slug, "from": current, "to": next}),
        },
    )
    .await?;
    Ok(next)
}

/// The routes of this area.
pub fn routes(pool: PgPool) -> Router {
    api::router(api::RulesState {
        pool,
        clock: std::sync::Arc::new(buzz_core::ss::clock::SystemClock),
        setting_permission: crate::ss::settings::permission_for,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(n: usize) -> String {
        "x".repeat(n)
    }

    #[test]
    fn agent_rules_item_limits() {
        assert_eq!(clean_items(&[text(500)]).map(|v| v.len()), Ok(1));
        assert_eq!(clean_items(&[text(501)]), Err(RulesError::ItemTooLong));
        assert_eq!(clean_items(&["  ".to_owned()]), Err(RulesError::ItemEmpty));
        assert_eq!(clean_items(&vec![text(3); 30]).map(|v| v.len()), Ok(30));
        assert_eq!(
            clean_items(&vec![text(3); 31]),
            Err(RulesError::TooManyItems)
        );
        // Trimmed, and counted in characters (a multi-byte letter is one).
        assert_eq!(clean_items(&[" a ".to_owned()]), Ok(vec!["a".to_owned()]));
        assert_eq!(clean_items(&["é".repeat(500)]).map(|v| v.len()), Ok(1));
    }

    #[test]
    fn agent_rules_check_changes_uses_the_registry() {
        let ok = check_changes(
            "designer",
            &[("change_live".into(), "never".into())],
            &[("previews_at_once".into(), json!(6))],
        );
        assert_eq!(
            ok,
            Ok(Changes {
                levels: vec![("change_live".into(), Level::Never)],
                limits: vec![("previews_at_once".into(), 6)],
            })
        );
        let level =
            |key: &str, level: &str| check_changes("designer", &[(key.into(), level.into())], &[]);
        assert_eq!(
            level("promise_price", "alone"),
            Err(RulesError::NeverAlone("promise_price".into()))
        );
        assert!(level("promise_price", "ask_first").is_ok());
        assert_eq!(
            level("foo", "alone"),
            Err(RulesError::UnknownAction("foo".into()))
        );
        assert_eq!(
            level("put_live", "sometimes"),
            Err(RulesError::BadLevel("sometimes".into()))
        );
        let limit =
            |key: &str, value: Value| check_changes("designer", &[], &[(key.into(), value)]);
        assert_eq!(
            limit("foo", json!(1)),
            Err(RulesError::UnknownLimit("foo".into()))
        );
        assert_eq!(
            limit("previews_at_once", json!(0)),
            Err(RulesError::BadLimitValue("previews_at_once".into()))
        );
        assert_eq!(
            limit("previews_at_once", json!(51)),
            Err(RulesError::BadLimitValue("previews_at_once".into()))
        );
        assert_eq!(
            limit("previews_at_once", json!("5")),
            Err(RulesError::BadLimitValue("previews_at_once".into()))
        );
        assert_eq!(
            limit("previews_at_once", json!(5.5)),
            Err(RulesError::BadLimitValue("previews_at_once".into()))
        );
        // A limit of another agent is not this agent's.
        assert_eq!(
            check_changes("scout", &[], &[("previews_at_once".into(), json!(5))]),
            Err(RulesError::UnknownLimit("previews_at_once".into()))
        );
        assert_eq!(
            check_changes("nobody", &[], &[]),
            Err(RulesError::UnknownAgent)
        );
    }

    #[test]
    fn agent_rules_summary_is_plain() {
        let a = vec!["one".to_owned(), "two".to_owned()];
        let b = vec!["one".to_owned(), "three".to_owned(), "four".to_owned()];
        assert_eq!(
            summary(&a, &b, 0, 0),
            "Added 2 instructions, removed 1 instruction."
        );
        assert_eq!(summary(&a, &a, 2, 1), "Changed 2 levels, changed 1 limit.");
        assert_eq!(summary(&a, &a, 0, 0), "Saved with no changes.");
    }

    /// Guard: a stored `alone` on a never-alone action reads as `never`; the same row on an
    /// action that may be Alone is kept, and a stored stricter level is kept.
    #[test]
    fn agent_rules_a_stored_alone_on_a_never_alone_action_is_clamped() {
        let stored = vec![
            ("promise_price".to_owned(), "alone".to_owned()),
            ("change_live".to_owned(), "alone".to_owned()),
            ("put_live".to_owned(), "never".to_owned()),
        ];
        let levels = effective_levels("designer", &stored);
        let level = |key: &str| levels.iter().find(|(a, _)| a.key == key).unwrap().1;
        assert_eq!(level("promise_price"), Level::Never);
        assert_eq!(level("change_live"), Level::Alone);
        assert_eq!(level("put_live"), Level::Never);
        // Whatever is stored, no never-alone action is ever Alone.
        for agent in &registry::AGENTS {
            let stored: Vec<(String, String)> = agent
                .actions
                .iter()
                .map(|a| (a.key.to_owned(), "alone".to_owned()))
                .collect();
            for (action, level) in effective_levels(agent.slug, &stored) {
                assert!(
                    !(action.never_alone && level == Level::Alone),
                    "{} {}",
                    agent.slug,
                    action.key
                );
            }
        }
    }

    /// Guard: a limit behind a setting is checked against the setting's own range (1 to 10).
    #[test]
    fn agent_rules_a_limit_behind_a_setting_uses_the_settings_range() {
        let limit = |value: Value| {
            check_changes("designer", &[], &[("tries_before_hold".into(), value)]).map(|c| c.limits)
        };
        assert_eq!(
            limit(json!(0)),
            Err(RulesError::BadLimitValue("tries_before_hold".into()))
        );
        assert_eq!(
            limit(json!(11)),
            Err(RulesError::BadLimitValue("tries_before_hold".into()))
        );
        assert_eq!(limit(json!(1)), Ok(vec![("tries_before_hold".into(), 1)]));
        assert_eq!(limit(json!(10)), Ok(vec![("tries_before_hold".into(), 10)]));
        let designer = registry::agent("designer").unwrap();
        let tries = designer.limit("tries_before_hold").unwrap();
        assert_eq!((tries.range(), tries.start_value()), ((1, 10), 3));
    }
}
