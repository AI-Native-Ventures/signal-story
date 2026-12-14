//! What each of the seven agents may be told about: the things it may do (with a start level), the
//! numbers it works within, and the checks it runs before it hands work over.
//!
//! This is the registry that makes a typo harmless: the relay refuses any action or limit key that
//! is not listed here for the agent, so a save can never create a new kind of permission or limit.
//! The designer's entries are the ones the AgentRules board draws. The other six agents have no
//! board, so their entries are the smallest set that fits what each one does; they are new copy and
//! are listed in the task report.

use buzz_core::ss::settings::{self, SettingDef, SettingKind};
use serde::Serialize;

/// How much an agent may do on its own for one thing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// It goes ahead without asking.
    Alone,
    /// It prepares the work and waits for a person.
    AskFirst,
    /// It does not do it.
    Never,
}

impl Level {
    /// The text stored in the database and sent over the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Alone => "alone",
            Level::AskFirst => "ask_first",
            Level::Never => "never",
        }
    }

    /// Read the stored text back. Anything else is `None`.
    pub fn parse(text: &str) -> Option<Level> {
        match text {
            "alone" => Some(Level::Alone),
            "ask_first" => Some(Level::AskFirst),
            "never" => Some(Level::Never),
            _ => None,
        }
    }
}

/// One thing an agent may do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionDef {
    /// The key stored in `ss_agent_permissions.action_key`.
    pub key: &'static str,
    /// What the board says.
    pub label: &'static str,
    /// The level in force until someone saves another.
    pub start: Level,
    /// This can never be set to [`Level::Alone`]: money and promises stay with a person.
    pub never_alone: bool,
}

/// What a limit counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    /// A plain number (how many at once, how many tries).
    Count,
    /// Cents of rand.
    Cents,
}

/// One number an agent works within.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitDef {
    /// The key stored in `ss_agent_limits.key`.
    pub key: &'static str,
    /// What the board says.
    pub label: &'static str,
    /// What the number counts.
    pub unit: Unit,
    /// Smallest allowed value.
    pub min: i64,
    /// Largest allowed value.
    pub max: i64,
    /// The value in force until someone saves another.
    pub start: i64,
    /// The registered setting that holds this number, when there is one. The setting is the one
    /// copy: this screen reads it and saves through it, and `min`, `max` and `start` above are not
    /// used (they are the setting's own, see [`LimitDef::range`] and [`LimitDef::start_value`]).
    pub setting: Option<&'static str>,
}

impl LimitDef {
    /// The registered setting behind this limit, if it has one.
    pub fn setting_def(&self) -> Option<&'static SettingDef> {
        self.setting.and_then(settings::def)
    }

    /// Smallest and largest allowed value: the setting's own range, or this entry's.
    pub fn range(&self) -> (i64, i64) {
        match self.setting_def().map(|def| def.kind) {
            Some(SettingKind::Int { min, max }) => (min, max),
            _ => (self.min, self.max),
        }
    }

    /// The value in force when nobody saved one: the setting's default, or this entry's start.
    pub fn start_value(&self) -> i64 {
        self.setting_def()
            .and_then(|def| def.default.as_i64())
            .unwrap_or(self.start)
    }
}

/// A check the agent runs on its own work before handing it over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckDef {
    /// Stable key.
    pub key: &'static str,
    /// What the board says.
    pub label: &'static str,
}

/// One agent's entries.
#[derive(Debug, Clone, Copy)]
pub struct AgentDef {
    /// The agent's slug, as in `ss_agents`.
    pub slug: &'static str,
    /// What it may do, in board order.
    pub actions: &'static [ActionDef],
    /// The numbers it works within, in board order.
    pub limits: &'static [LimitDef],
    /// Its checks, in board order. They are fixed: this screen cannot turn one off.
    pub checks: &'static [CheckDef],
}

impl AgentDef {
    /// One of this agent's actions by key.
    pub fn action(&self, key: &str) -> Option<&'static ActionDef> {
        self.actions.iter().find(|a| a.key == key)
    }

    /// One of this agent's limits by key.
    pub fn limit(&self, key: &str) -> Option<&'static LimitDef> {
        self.limits.iter().find(|l| l.key == key)
    }
}

const fn action(
    key: &'static str,
    label: &'static str,
    start: Level,
    never_alone: bool,
) -> ActionDef {
    ActionDef {
        key,
        label,
        start,
        never_alone,
    }
}

const PROMISE_PRICE: ActionDef = action(
    "promise_price",
    "Promise a price or a discount",
    Level::Never,
    true,
);

const SPEND_PER_DAY: LimitDef = LimitDef {
    key: "spend_per_day",
    label: "Spend a day, at most",
    unit: Unit::Cents,
    min: 0,
    max: 1_000_000,
    start: 5_000,
    setting: None,
};

/// The seven agents, in the order the Agents board lists them.
pub static AGENTS: [AgentDef; 7] = [
    AgentDef {
        slug: "scout",
        actions: &[
            action(
                "search_places",
                "Search for businesses",
                Level::Alone,
                false,
            ),
            action(
                "read_pages",
                "Read a business's page in the browser",
                Level::Alone,
                false,
            ),
        ],
        limits: &[SPEND_PER_DAY],
        checks: &[],
    },
    AgentDef {
        slug: "designer",
        actions: &[
            action(
                "build_preview",
                "Build and send a preview",
                Level::Alone,
                false,
            ),
            action(
                "change_preview",
                "Change a preview when the owner asks",
                Level::Alone,
                false,
            ),
            action("put_live", "Put a paid website live", Level::Alone, false),
            action(
                "change_live",
                "Change a live website",
                Level::AskFirst,
                false,
            ),
            action(
                "unknown_person_photo",
                "Use a photo of a person it cannot identify",
                Level::AskFirst,
                false,
            ),
            action(
                "copy_design",
                "Copy another business's logo or design",
                Level::Never,
                false,
            ),
            PROMISE_PRICE,
        ],
        limits: &[
            LimitDef {
                key: "previews_at_once",
                label: "Previews built at once",
                unit: Unit::Count,
                min: 1,
                max: 50,
                start: 5,
                setting: None,
            },
            LimitDef {
                key: "tries_before_hold",
                label: "Tries before holding back",
                unit: Unit::Count,
                // The number is the registered setting `designer.tries_before_hold`: its range
                // and start are the setting's, there is no second copy here.
                min: 0,
                max: 0,
                start: 0,
                setting: Some("designer.tries_before_hold"),
            },
            LimitDef {
                key: "spend_per_preview",
                label: "Spend on one preview, at most",
                unit: Unit::Cents,
                min: 0,
                max: 100_000,
                start: 1_500,
                setting: None,
            },
            LimitDef {
                key: "spend_per_day",
                label: "Spend a day, at most",
                unit: Unit::Cents,
                min: 0,
                max: 1_000_000,
                start: 8_000,
                setting: None,
            },
        ],
        checks: &[
            CheckDef {
                key: "photos_match",
                label: "Photos match the business",
            },
            CheckDef {
                key: "contact_right",
                label: "Phone number and address are right",
            },
            CheckDef {
                key: "works_on_phone",
                label: "Works on a phone",
            },
            CheckDef {
                key: "spelling",
                label: "No spelling mistakes",
            },
        ],
    },
    AgentDef {
        slug: "publisher",
        actions: &[
            action("write_posts", "Write a week of posts", Level::Alone, false),
            action("schedule_posts", "Schedule posts", Level::AskFirst, false),
            action(
                "copy_design",
                "Copy another business's logo or design",
                Level::Never,
                false,
            ),
        ],
        limits: &[SPEND_PER_DAY],
        checks: &[],
    },
    AgentDef {
        slug: "messenger",
        actions: &[
            action(
                "send_offer",
                "Send a WhatsApp offer",
                Level::AskFirst,
                false,
            ),
            action("send_notice", "Send a WhatsApp notice", Level::Alone, false),
            action(
                "reply_in_chat",
                "Reply to an owner in a chat",
                Level::Alone,
                false,
            ),
            PROMISE_PRICE,
        ],
        limits: &[SPEND_PER_DAY],
        checks: &[],
    },
    AgentDef {
        slug: "support",
        actions: &[
            action(
                "answer_chat",
                "Answer an owner in the app",
                Level::Alone,
                false,
            ),
            action(
                "change_live",
                "Change a live website",
                Level::AskFirst,
                false,
            ),
            PROMISE_PRICE,
        ],
        limits: &[SPEND_PER_DAY],
        checks: &[],
    },
    AgentDef {
        slug: "success",
        actions: &[
            action("check_in", "Check in with a client", Level::Alone, false),
            action(
                "use_browser",
                "Use the browser on a client's page",
                Level::AskFirst,
                false,
            ),
            PROMISE_PRICE,
        ],
        limits: &[SPEND_PER_DAY],
        checks: &[],
    },
    AgentDef {
        slug: "bookkeeper",
        actions: &[
            action("send_invoice", "Send an invoice", Level::Alone, false),
            action("charge_client", "Charge a client", Level::AskFirst, false),
            action("send_email", "Send an email", Level::Alone, false),
        ],
        limits: &[SPEND_PER_DAY],
        checks: &[],
    },
];

/// One agent's entries by slug.
pub fn agent(slug: &str) -> Option<&'static AgentDef> {
    AGENTS.iter().find(|a| a.slug == slug)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_seven_agents_match_the_database_check() {
        let slugs: Vec<_> = AGENTS.iter().map(|a| a.slug).collect();
        let mut sorted = slugs.clone();
        sorted.sort_unstable();
        assert_eq!(
            sorted,
            [
                "bookkeeper",
                "designer",
                "messenger",
                "publisher",
                "scout",
                "success",
                "support"
            ]
        );
    }

    #[test]
    fn keys_fit_the_column_check_and_are_unique_per_agent() {
        for agent in &AGENTS {
            let mut keys: Vec<_> = agent.actions.iter().map(|a| a.key).collect();
            keys.extend(agent.limits.iter().map(|l| l.key));
            let total = keys.len();
            keys.sort_unstable();
            keys.dedup();
            assert_eq!(keys.len(), total, "{}", agent.slug);
            for key in keys {
                assert!(
                    key.len() <= 64
                        && key.starts_with(|c: char| c.is_ascii_lowercase())
                        && key
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                    "{key}"
                );
            }
        }
    }

    #[test]
    fn every_start_level_and_value_is_allowed() {
        for agent in &AGENTS {
            for a in agent.actions {
                assert!(!(a.never_alone && a.start == Level::Alone), "{}", a.key);
            }
            for l in agent.limits {
                let (min, max) = l.range();
                let start = l.start_value();
                assert!(min <= start && start <= max, "{}", l.key);
            }
        }
    }

    /// Guard: a limit behind a setting names a registered whole-number setting, and no other
    /// limit shares a key with a registered setting's last word, so a number is never kept twice.
    #[test]
    fn a_limit_behind_a_setting_names_a_registered_int_setting() {
        let mut backed = 0;
        for agent in &AGENTS {
            for l in agent.limits {
                let Some(key) = l.setting else { continue };
                backed += 1;
                let def = l
                    .setting_def()
                    .unwrap_or_else(|| panic!("{key} is not registered"));
                assert!(matches!(def.kind, SettingKind::Int { .. }), "{key}");
                assert!(key.starts_with(&format!("{}.", agent.slug)), "{key}");
                // The screen's save needs ChangeAgentInstructions and then asks what the setting
                // asks (`permission_for`); the two agree, so the owner's save is never refused.
                assert_eq!(
                    crate::ss::settings::permission_for(def),
                    Some(buzz_core::ss::roles::Permission::ChangeAgentInstructions),
                    "{key}"
                );
            }
            // No limit of ours copies a registered setting of this agent: `<slug>.<limit key>`.
            for l in agent.limits.iter().filter(|l| l.setting.is_none()) {
                assert!(
                    settings::def(&format!("{}.{}", agent.slug, l.key)).is_none(),
                    "{}.{} is a registered setting; point the limit at it",
                    agent.slug,
                    l.key
                );
            }
        }
        assert_eq!(backed, 1, "the designer's tries_before_hold");
    }

    #[test]
    fn the_designer_is_the_board() {
        let designer = agent("designer").expect("designer");
        let labels: Vec<_> = designer.actions.iter().map(|a| a.label).collect();
        assert_eq!(
            labels,
            [
                "Build and send a preview",
                "Change a preview when the owner asks",
                "Put a paid website live",
                "Change a live website",
                "Use a photo of a person it cannot identify",
                "Copy another business's logo or design",
                "Promise a price or a discount",
            ]
        );
        let checks: Vec<_> = designer.checks.iter().map(|c| c.label).collect();
        assert_eq!(
            checks,
            [
                "Photos match the business",
                "Phone number and address are right",
                "Works on a phone",
                "No spelling mistakes",
            ]
        );
    }

    #[test]
    fn every_promise_of_a_price_is_never_alone() {
        for agent in &AGENTS {
            for a in agent.actions.iter().filter(|a| a.key == "promise_price") {
                assert!(a.never_alone, "{}", agent.slug);
            }
        }
    }
}
