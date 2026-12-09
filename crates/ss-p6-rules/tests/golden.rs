//! The browser rules golden table (`ui-refs/fixtures/admin/browser-rules.golden.json`): 8 rows, one per kind of
//! action, read by this crate (P6-T17) and by the Mac broker (P6-T30). These tests pin its shape.

use serde::Deserialize;
use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
struct Row {
    key: String,
    board_wording: String,
    decision: String,
    example_actions: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Golden {
    rows: Vec<Row>,
}

const DECISIONS: [&str; 5] = [
    "go",
    "go_up_to_cap",
    "ask_until_trusted",
    "ask_always",
    "hand_over",
];

fn golden_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("ui-refs")
        .join("fixtures")
        .join("admin")
        .join("browser-rules.golden.json")
}

fn golden() -> Golden {
    let path = golden_path();
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("cannot parse the golden table: {e}"))
}

#[test]
fn golden_table_has_eight_rows() {
    assert_eq!(golden().rows.len(), 8);
}

#[test]
fn every_row_has_at_least_two_example_actions() {
    for row in golden().rows {
        assert!(
            row.example_actions.len() >= 2,
            "{} has {} example actions",
            row.key,
            row.example_actions.len()
        );
        assert!(
            row.example_actions.iter().all(|a| !a.trim().is_empty()),
            "{} has a blank example action",
            row.key
        );
    }
}

#[test]
fn keys_are_unique_and_in_board_order() {
    let keys: Vec<String> = golden().rows.into_iter().map(|r| r.key).collect();
    assert_eq!(
        keys,
        [
            "read_page",
            "fill_without_send",
            "send_post_schedule",
            "change_settings",
            "delete",
            "buy_address",
            "pay_other",
            "credential_or_code"
        ]
    );
    let unique: HashSet<&String> = keys.iter().collect();
    assert_eq!(unique.len(), keys.len());
}

#[test]
fn decisions_and_board_wording_are_the_plan_values() {
    let expected = [
        ("read_page", "Read a page", "go"),
        ("fill_without_send", "Fill in, without sending", "go"),
        (
            "send_post_schedule",
            "Send, post or schedule",
            "ask_until_trusted",
        ),
        ("change_settings", "Change settings", "ask_always"),
        ("delete", "Delete", "ask_always"),
        ("buy_address", "Buy a website address", "go_up_to_cap"),
        ("pay_other", "Pay any other way", "hand_over"),
        (
            "credential_or_code",
            "Passwords, codes, robot checks",
            "hand_over",
        ),
    ];
    let rows = golden().rows;
    assert_eq!(rows.len(), expected.len());
    for (row, (key, wording, decision)) in rows.iter().zip(expected) {
        assert_eq!(row.key, key);
        assert_eq!(row.board_wording, wording, "{key}");
        assert_eq!(row.decision, decision, "{key}");
        assert!(DECISIONS.contains(&row.decision.as_str()), "{key}");
    }
}

#[test]
fn no_em_dash_in_the_golden_file() {
    let text = std::fs::read_to_string(golden_path()).expect("golden file");
    assert!(!text.contains('\u{2014}'));
}
