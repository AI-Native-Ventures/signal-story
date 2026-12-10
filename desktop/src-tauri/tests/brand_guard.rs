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
        text: "<!-- BEGIN COLONY MANAGED",
        kind: Match::Literal,
        reason: "Colony's begin marker, kept only as a match pattern so a nest file a Colony \
                 build wrote is found and rewritten in place instead of getting a second \
                 roster. It is never written out.",
    },
    Allow {
        text: "<!-- END COLONY MANAGED -->",
        kind: Match::Literal,
        reason: "Colony's end marker, kept only as a match pattern, the twin of its begin \
                 marker. It is never written out.",
    },
    Allow {
        text: "Bind it with: colony repos bind",
        kind: Match::Literal,
        reason: "The command line an agent runs to bind a repository. The colony command name \
                 is renamed in a separate follow-up (R126), and this text must name the \
                 command that exists today.",
    },
    Allow {
        text: "https://colony.global/discovery/covers/v1",
        kind: Match::Literal,
        reason: "Where the hosted discovery cover images are fetched from. It is a download \
                 address, never shown to a person, and moves with the covers when Signal \
                 Story has its own host.",
    },
    Allow {
        text: "<!-- buzz:wave:v1 -->",
        kind: Match::Literal,
        reason: "The stored wave message carries this wire marker, which the renderer hides. \
                 Changing it would stop recognising every wave already sent.",
    },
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
];

fn desktop() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri lives in desktop/")
        .to_path_buf()
}

/// The files that name the product to the OS or the installer.
const PACKAGING_FILES: &[&str] = &[
    "index.html",
    "src-tauri/tauri.conf.json",
    "src-tauri/tauri.dev.conf.json",
    "src-tauri/tauri.windows.conf.json",
    "src-tauri/Info.plist",
];

/// English-word data, left out of the prose corpus (see [`prose_surfaces`]).
const VERTICAL_TAGS: &str = "src/features/discovery/data/vertical-tags.json";

/// The scripts that build, sign, package or describe the installer. Dev tooling
/// next to them (screen proofs, evals) is never shipped and is not scanned.
const PACKAGING_SCRIPTS: &[&str] = &[
    "build-release-config.mjs",
    "demo-build-config.mjs",
    "electron-installer.mjs",
    "electron-package-config.mjs",
    "electron-package.mjs",
    "generate-app-icons.mjs",
    "generate-oss-latest-json.sh",
    "package-macos-dmg.sh",
    "release-metadata.mjs",
    "set-dmg-finder-text-size.sh",
    "set-version-from-tag.mjs",
    "sign-mac-disk-image.mjs",
    "verify-macos-entitlements.sh",
];

/// The words the screens show come from `packages/i18n`, outside `desktop/`. Left
/// unscanned, a screen could ship the old product name in its catalogue.
fn shared_copy_surfaces(prose: bool) -> Vec<Surface> {
    let repo = desktop()
        .parent()
        .expect("desktop/ lives in the repository")
        .to_path_buf();
    let dir = repo.join("packages/i18n/locales");
    if prose {
        brand_guard::prose_surfaces(&repo, &dir, &["json"])
    } else {
        brand_guard::source_surfaces(&repo, &dir, &["json"])
    }
}

fn packaging_script_surfaces(root: &Path, prose: bool) -> Vec<Surface> {
    let dir = root.join("scripts");
    let all = if prose {
        brand_guard::prose_surfaces(root, &dir, &["mjs", "sh"])
    } else {
        brand_guard::source_surfaces(root, &dir, &["mjs", "sh"])
    };
    all.into_iter()
        .filter(|s| {
            PACKAGING_SCRIPTS
                .iter()
                .any(|name| s.name == format!("scripts/{name}"))
        })
        .collect()
}

fn packaging_surfaces(root: &Path) -> Vec<Surface> {
    let mut out = Vec::new();
    for file in PACKAGING_FILES {
        let text = std::fs::read_to_string(root.join(file)).expect("a packaging file exists");
        out.push(Surface::new(*file, text));
    }
    // package.json: only the fields an installer or an About box can show. Its
    // `name` is the internal package name and stays (R114).
    let pkg = std::fs::read_to_string(root.join("package.json")).expect("package.json exists");
    let fields: Vec<String> = pkg
        .lines()
        .filter(|l| {
            let t = l.trim_start();
            [
                "description",
                "productName",
                "author",
                "homepage",
                "displayName",
                "title",
            ]
            .iter()
            .any(|f| t.starts_with(&format!("\"{f}\"")))
        })
        .map(str::to_owned)
        .collect();
    out.push(Surface::new(
        "package.json (product fields)",
        fields.join("\n"),
    ));
    out
}

/// Code a person's text lives in, with comment-only lines blanked: the whole-word view.
fn surfaces() -> Vec<Surface> {
    let root = desktop();
    let mut out = Vec::new();
    out.extend(brand_guard::source_surfaces(
        &root,
        &root.join("src"),
        &["ts", "tsx", "js", "mjs", "json", "html", "css"],
    ));
    out.extend(brand_guard::source_surfaces(
        &root,
        &root.join("electron"),
        &["mjs", "cjs"],
    ));
    out.extend(brand_guard::source_surfaces(
        &root,
        &root.join("src-tauri").join("src"),
        &["rs", "md", "txt"],
    ));
    out.extend(shared_copy_surfaces(false));
    out.extend(packaging_script_surfaces(&root, false));
    out.extend(brand_guard::source_surfaces(
        &root,
        &root.join("public"),
        &["svg", "css", "js", "json"],
    ));
    out.extend(packaging_surfaces(&root));
    out.retain(|s| !s.text.trim().is_empty());
    out
}

/// The same files reduced to what a person can read: string literals, JSX text
/// and whole lines of markdown, HTML, JSON, CSS and plist. Any letter case.
fn prose_surfaces() -> Vec<Surface> {
    let root = desktop();
    let mut out = Vec::new();
    out.extend(brand_guard::prose_surfaces(
        &root,
        &root.join("src"),
        &["ts", "tsx", "js", "mjs", "json", "html"],
    ));
    out.extend(brand_guard::prose_surfaces(
        &root,
        &root.join("electron"),
        &["mjs", "cjs"],
    ));
    out.extend(brand_guard::prose_surfaces(
        &root,
        &root.join("src-tauri").join("src"),
        &["rs", "md", "txt"],
    ));
    out.extend(shared_copy_surfaces(true));
    out.extend(packaging_script_surfaces(&root, true));
    out.extend(brand_guard::prose_surfaces(
        &root,
        &root.join("public"),
        &["svg", "js", "json"],
    ));
    out.extend(packaging_surfaces(&root));
    // A data file of English business-vertical tags ("buzz cut", "bee colony",
    // "colony collapse"). They are real words in real businesses, not the product.
    out.retain(|s| !s.name.ends_with(VERTICAL_TAGS));
    out.retain(|s| !s.text.trim().is_empty());
    out
}

#[test]
fn desktop_visible_text_never_says_colony_or_buzz() {
    brand_guard::assert_clean_words(&surfaces(), ALLOW);
}

#[test]
fn desktop_prose_never_says_colony_or_buzz_in_any_case() {
    brand_guard::assert_clean_prose(&prose_surfaces(), ALLOW);
}

#[test]
fn allow_list_has_no_stale_entries() {
    brand_guard::assert_no_stale_entries_in(&[&surfaces(), &prose_surfaces()], ALLOW);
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
fn prose_guard_flags_injected_lowercase_names_in_every_real_surface() {
    brand_guard::assert_prose_guard_is_falsifiable(&prose_surfaces(), ALLOW);
}

#[test]
fn the_guard_catches_the_two_leaks_it_used_to_miss() {
    // R124 and the onboarding copy: neither has a capital, so only prose mode sees them.
    for leak in [
        "Download the new version from colony.global.",
        "Welcome. Let's create a colony.",
    ] {
        let surface = Surface::new("probe", leak);
        assert!(
            !brand_guard::prose_violations(&surface.name, &surface.text, ALLOW).is_empty(),
            "`{leak}` was not caught"
        );
    }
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
    assert!(has("scripts/electron-package-config.mjs"));
    assert!(has("scripts/electron-installer.mjs"));
    assert!(has("scripts/package-macos-dmg.sh"));
    assert!(has("packages/i18n/locales/en.json"));
    assert!(
        desktop().join(VERTICAL_TAGS).is_file(),
        "the vertical-tags exclusion points at a file that is gone"
    );
    assert!(has("public/boot.css"));
    assert!(has("src-tauri/src/managed_agents/nest_skill.md"));
    let prose = prose_surfaces();
    assert!(prose.len() > 300, "only {} prose surfaces", prose.len());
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
