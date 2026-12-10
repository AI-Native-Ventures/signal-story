//! Brand guard for what a person sees in the Signal Story admin app.
//!
//! The corpus is the real source: the renderer (`desktop/src`), the Electron
//! shell (`desktop/electron`), the Tauri host (`desktop/src-tauri/src`), the
//! document shell (`desktop/index.html`) and the packaging config (Tauri
//! configs and `Info.plist`). Comment-only lines are blanked, test files and
//! fixtures are skipped. None of it may say the whole word `Colony` or `Buzz`;
//! identifiers (`BuzzThemeSurfaces`, `buzz-media:`, `COLONY_RELAY_URL`) are
//! internal names and stay (ruling R114). See `test-support/brand_guard.rs` for
//! the matching rules and the falsifiability check.

#[path = "../../../test-support/brand_guard.rs"]
mod brand_guard;

use std::path::{Path, PathBuf};

use brand_guard::{Allow, Match, Surface};

/// The only places the old name may stay. Each entry needs a written reason and
/// fails the stale check the moment no surface uses it, so the list can only shrink.
const ALLOW: &[Allow] = &[
    Allow {
        text: "<!-- BEGIN BUZZ MANAGED",
        kind: Match::Literal,
        reason: "Legacy begin marker kept only as a match pattern so a nest file written by an \
                 older build is still found and rewritten. It is never written out.",
    },
    Allow {
        text: "<!-- END BUZZ MANAGED -->",
        kind: Match::Literal,
        reason: "Legacy end marker kept only as a match pattern, the twin of the begin marker. \
                 It is never written out.",
    },
    Allow {
        text: "\"Colony & Company\"",
        kind: Match::Literal,
        reason: "Expected title of a third-party page fixture in a unit test of the business \
                 website reader; the fixture is test data, not text the app shows.",
    },
];

fn desktop() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri lives in desktop/")
        .to_path_buf()
}

fn surfaces() -> Vec<Surface> {
    let root = desktop();
    let mut out = Vec::new();
    out.extend(brand_guard::source_surfaces(
        &root,
        &root.join("src"),
        &["ts", "tsx", "js", "mjs", "json", "html"],
    ));
    out.extend(brand_guard::source_surfaces(
        &root,
        &root.join("electron"),
        &["mjs", "cjs"],
    ));
    out.extend(brand_guard::source_surfaces(
        &root,
        &root.join("src-tauri").join("src"),
        &["rs", "md"],
    ));
    for file in [
        "index.html",
        "src-tauri/tauri.conf.json",
        "src-tauri/tauri.dev.conf.json",
        "src-tauri/tauri.windows.conf.json",
        "src-tauri/Info.plist",
    ] {
        let text = std::fs::read_to_string(root.join(file)).expect("a packaging file exists");
        out.push(Surface::new(file, text));
    }
    out.retain(|s| !s.text.trim().is_empty());
    out
}

#[test]
fn desktop_visible_text_never_says_colony_or_buzz() {
    brand_guard::assert_clean_words(&surfaces(), ALLOW);
}

#[test]
fn allow_list_has_no_stale_entries() {
    brand_guard::assert_no_stale_entries(&surfaces(), ALLOW);
}

#[test]
fn allow_list_entries_are_justified() {
    brand_guard::assert_entries_justified(ALLOW);
}

#[test]
fn guard_flags_injected_old_names_in_every_real_surface() {
    brand_guard::assert_word_guard_is_falsifiable(&surfaces(), ALLOW);
}

#[test]
fn corpus_covers_renderer_shell_host_and_packaging() {
    let all = surfaces();
    let has = |needle: &str| all.iter().any(|s| s.name.contains(needle));
    assert!(all.len() > 300, "only {} surfaces", all.len());
    assert!(has("src/main.tsx"));
    assert!(has("electron/main.mjs"));
    assert!(has("electron/branding.mjs"));
    assert!(has("src-tauri/src/deep_link.rs"));
    assert!(has("src-tauri/tauri.conf.json"));
    assert!(has("src-tauri/Info.plist"));
    assert!(has("index.html"));
}

#[test]
fn packaging_names_the_product() {
    let all = surfaces();
    let config = all
        .iter()
        .find(|s| s.name == "src-tauri/tauri.conf.json")
        .expect("tauri.conf.json is in the corpus");
    assert!(config.text.contains("\"productName\": \"Signal Story\""));
    brand_guard::assert_names_the_product(&all);
}
