//! Step chips: what a cloud agent did, shown above its reply.
//!
//! Every reply of a turn that used tools carries up to three
//! `["colony_step", label, "cloud"]` tags in the order the tools ran,
//! plus `["colony_steps_more", n]` when more ran. Labels are built here from the
//! tool name and its arguments, with no model call. The log also goes to
//! `steps.json` in the run directory, so the Colony CLI on the cloud machine
//! (which is how the agent posts its replies) can tag them the same way.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use nostr::Tag;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Most chips a reply carries.
pub(crate) const MAX_STEPS: usize = 3;
/// Longest label, in characters.
const MAX_LABEL_CHARS: usize = 60;
/// Longest command shown in a "Ran" label, in characters.
const MAX_COMMAND_CHARS: usize = 40;
/// Variable that overrides the run directory (tests and unusual images).
const RUN_DIR_VAR: &str = "COLONY_RUN_DIR";
/// Where a cloud machine keeps the step log.
const DEFAULT_RUN_DIR: &str = "/data/run";
/// Name of the step log file.
pub(crate) const STEPS_FILE: &str = "steps.json";
/// Variable that tells the CLI where the log is (set for the cloud tool server).
pub(crate) const STEPS_FILE_VAR: &str = "COLONY_STEPS_FILE";

/// The run directory named by the environment.
pub(crate) fn run_dir_from_env() -> PathBuf {
    std::env::var(RUN_DIR_VAR)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .map_or_else(|| PathBuf::from(DEFAULT_RUN_DIR), PathBuf::from)
}

/// One tool call, as a chip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Step {
    pub(crate) label: String,
    /// Always `cloud`: the chip reads "in the cloud".
    pub(crate) place: String,
}

/// The tool calls of the running turn.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct StepLog {
    pub(crate) steps: Vec<Step>,
    pub(crate) more: usize,
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static LOG: Mutex<StepLog> = Mutex::new(StepLog {
    steps: Vec::new(),
    more: 0,
});

/// Turns step recording on (a cloud machine). A local agent keeps its replies as they were.
pub(crate) fn enable() {
    ENABLED.store(true, Ordering::SeqCst);
}

fn shorten(text: &str, max: usize) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
}

fn file_name(path: &str) -> String {
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let name = path
        .trim_end_matches('/')
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path);
    shorten(name, MAX_LABEL_CHARS)
}

/// The part of a tool name after the server prefix (`buzz-dev-mcp__shell` is `shell`).
fn bare_name(name: &str) -> &str {
    // Server names never contain `__`, so the first one is the separator.
    name.split_once("__").map_or(name, |(_, bare)| bare)
}

/// The chip text for a tool call, or `None` for calls that are not steps (the
/// agent's own hooks and its chat posts).
pub(crate) fn label_for(name: &str, input: &Value) -> Option<String> {
    let bare = bare_name(name);
    if bare.is_empty() || bare.starts_with('_') {
        return None;
    }
    let text = |key: &str| input.get(key).and_then(Value::as_str).unwrap_or_default();
    let label = match bare {
        "shell" => {
            let command = text("command");
            // The agent's replies are the messages these chips sit on.
            if command.contains("messages send") || command.contains("reactions add") {
                return None;
            }
            format!("Ran {}", shorten(command, MAX_COMMAND_CHARS))
        }
        "read_file" => format!("Read {}", file_name(text("path"))),
        "str_replace" => format!("Edited {}", file_name(text("path"))),
        "view_image" => format!("Looked at {}", file_name(text("source"))),
        other => other.to_owned(),
    };
    let label = shorten(&label.replace('\u{2014}', "-"), MAX_LABEL_CHARS);
    (!label.is_empty()).then_some(label)
}

/// Where a step ran: a cloud agent's tools all run in its cloud machine.
pub(crate) fn place_of(_name: &str) -> &'static str {
    "cloud"
}

impl StepLog {
    /// Adds one tool call.
    pub(crate) fn record(&mut self, name: &str, input: &Value) {
        let Some(label) = label_for(name, input) else {
            return;
        };
        if self.steps.len() < MAX_STEPS {
            self.steps.push(Step {
                label,
                place: place_of(name).to_owned(),
            });
        } else {
            self.more += 1;
        }
    }

    /// The tags a reply carries.
    pub(crate) fn tags(&self) -> Vec<Tag> {
        let mut tags: Vec<Tag> = self
            .steps
            .iter()
            .filter_map(|step| {
                Tag::parse(["colony_step", step.label.as_str(), step.place.as_str()]).ok()
            })
            .collect();
        if self.more > 0 {
            if let Ok(tag) = Tag::parse(["colony_steps_more", self.more.to_string().as_str()]) {
                tags.push(tag);
            }
        }
        tags
    }
}

fn write_file(dir: &Path, log: &StepLog) {
    let Ok(bytes) = serde_json::to_vec(log) else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let temp = dir.join(format!(".{STEPS_FILE}.tmp"));
    if std::fs::write(&temp, bytes).is_ok() {
        let _ = std::fs::rename(temp, dir.join(STEPS_FILE));
    }
}

/// A new turn starts: forget the last one's steps.
pub(crate) fn begin_turn() {
    if !ENABLED.load(Ordering::SeqCst) {
        return;
    }
    let mut log = LOG.lock().unwrap_or_else(|e| e.into_inner());
    *log = StepLog::default();
    let _ = std::fs::remove_file(run_dir_from_env().join(STEPS_FILE));
}

/// The running turn called a tool.
pub(crate) fn record(name: &str, input: Option<&Value>) {
    if !ENABLED.load(Ordering::SeqCst) {
        return;
    }
    let mut log = LOG.lock().unwrap_or_else(|e| e.into_inner());
    log.record(name, input.unwrap_or(&Value::Null));
    write_file(&run_dir_from_env(), &log);
}

/// The tags for a reply the harness posts itself.
pub(crate) fn current_tags() -> Vec<Tag> {
    if !ENABLED.load(Ordering::SeqCst) {
        return vec![];
    }
    LOG.lock().unwrap_or_else(|e| e.into_inner()).tags()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn labels_follow_the_contract() {
        assert_eq!(
            label_for("buzz-dev-mcp__shell", &json!({"command": "ls ~/Downloads"})).as_deref(),
            Some("Ran ls ~/Downloads")
        );
        let long = "x".repeat(100);
        assert_eq!(
            label_for("shell", &json!({"command": long})).unwrap(),
            format!("Ran {}", "x".repeat(40))
        );
        assert_eq!(
            label_for(
                "buzz-dev-mcp__read_file",
                &json!({"path": "/Users/a/Documents/plan.pdf"})
            )
            .as_deref(),
            Some("Read plan.pdf")
        );
        assert_eq!(
            label_for("buzz-dev-mcp__str_replace", &json!({"path": "src/main.rs"})).as_deref(),
            Some("Edited main.rs")
        );
        assert_eq!(
            label_for(
                "buzz-dev-mcp__view_image",
                &json!({"source": "~/Pictures/logo.png"})
            )
            .as_deref(),
            Some("Looked at logo.png")
        );
        assert_eq!(
            label_for("web_search", &json!({})).as_deref(),
            Some("web_search")
        );
    }

    #[test]
    fn hooks_and_chat_posts_are_not_steps() {
        assert_eq!(label_for("buzz-dev-mcp___Stop", &json!({})), None);
        assert_eq!(
            label_for(
                "buzz-dev-mcp__shell",
                &json!({"command": "colony messages send --channel x hi"})
            ),
            None
        );
    }

    #[test]
    fn labels_are_short_and_plain() {
        let label = label_for("shell", &json!({"command": "echo a \u{2014} b"})).unwrap();
        assert!(!label.contains('\u{2014}'));
        assert!(label.chars().count() <= 60);
    }

    #[test]
    fn a_reply_carries_three_chips_in_order_and_a_count_of_the_rest() {
        let mut log = StepLog::default();
        log.record("buzz-dev-mcp__shell", &json!({"command": "ls"}));
        log.record("buzz-dev-mcp__read_file", &json!({"path": "a.txt"}));
        log.record("buzz-dev-mcp__read_file", &json!({"path": "b.txt"}));
        log.record("buzz-dev-mcp__read_file", &json!({"path": "c.txt"}));
        log.record("buzz-dev-mcp__read_file", &json!({"path": "d.txt"}));
        let rows: Vec<Vec<String>> = log.tags().iter().map(|t| t.as_slice().to_vec()).collect();
        assert_eq!(
            rows,
            vec![
                vec!["colony_step".to_owned(), "Ran ls".into(), "cloud".into()],
                vec![
                    "colony_step".to_owned(),
                    "Read a.txt".into(),
                    "cloud".into()
                ],
                vec![
                    "colony_step".to_owned(),
                    "Read b.txt".into(),
                    "cloud".into()
                ],
                vec!["colony_steps_more".to_owned(), "2".into()],
            ]
        );
        assert!(StepLog::default().tags().is_empty());
    }
}
