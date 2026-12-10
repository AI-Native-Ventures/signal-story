//! Brand guard: fails when text a person or an agent can see says a Colony
//! product name. The product is Signal Story.
//!
//! This file is shared test source, not a crate. Each crate that owns a
//! visible text surface includes it from a `#[cfg(test)]` module with
//! `#[path = "..."]`, builds a corpus from its REAL production constants and
//! rendered outputs, and calls the `assert_*` functions below. Sharing source
//! (instead of a crate) keeps `Cargo.lock` untouched and lets every surface
//! use exactly the same matching rules.
//!
//! Rules:
//!
//! * Any case-insensitive `buzz` in a surface is a violation, unless the
//!   occurrence sits inside a span matched by an [`Allow`] entry.
//! * The whole word `Colony` (or `COLONY`) is a violation too. The lowercase
//!   `colony` is the name of the agent command, an identifier, and stays legal.
//!   Environment variable names such as `COLONY_RELAY_URL` are single tokens
//!   and are not the whole word, so they are not flagged either.
//! * App source (the desktop code a person sees) uses the stricter-on-names but
//!   looser-on-identifiers whole-word mode: [`assert_clean_words`] flags only the
//!   whole words `Colony`, `Buzz`, `COLONY` and `BUZZ`, so identifiers such as
//!   `BuzzThemeSurfaces` or the `buzz-media:` scheme (internal names, see R114) are
//!   not user-facing text and are not flagged.
//! * [`assert_names_the_product`] requires the new name, `Signal Story`, to
//!   appear in at least one surface, so an emptied corpus cannot pass.
//! * An [`Allow`] entry is an exact, case-sensitive pattern with a written
//!   reason. Entries are deliberately narrow: whole tokens or whole XML tag
//!   names, never a bare `buzz`.
//! * An entry that matches nothing in the crate's corpus is stale and fails
//!   [`assert_no_stale_entries`], so the list can only shrink as surfaces are
//!   cleaned up.
//! * [`assert_guard_is_falsifiable`] injects forbidden strings into every real
//!   surface and requires the scanner to flag each one, so a scanner that
//!   silently stopped matching cannot pass.
#![allow(dead_code)]

/// How an [`Allow`] entry is matched against a surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    /// The pattern is an identifier such as `BUZZ_RELAY_URL`. It matches only
    /// when the characters on both sides are not ASCII alphanumerics or `_`,
    /// so `BUZZ_RELAY_URLS` and `XBUZZ_RELAY_URL` are still violations.
    Token,
    /// The pattern is an XML tag name such as `buzz-event`. It matches
    /// `<name` or `</name` when followed by `>`, `/`, or whitespace, so the
    /// whole tag head is allowed but prose that merely mentions the name is
    /// not.
    XmlTag,
    /// The pattern is an exact literal, matched case-sensitively anywhere.
    Literal,
}

/// The product name every guarded surface set must use somewhere.
pub const PRODUCT_NAME: &str = "Signal Story";

/// One narrow exception to the "no old name" rule.
#[derive(Clone, Copy, Debug)]
pub struct Allow {
    /// Exact, case-sensitive pattern. Must contain `buzz` (any case) or `Colony`.
    pub text: &'static str,
    /// How the pattern is matched.
    pub kind: Match,
    /// Why the old name must stay here and when it can go.
    pub reason: &'static str,
}

/// One named piece of agent-visible text.
#[derive(Clone, Debug)]
pub struct Surface {
    /// Where the text comes from, shown in failure reports.
    pub name: String,
    /// The text exactly as an agent would receive it.
    pub text: String,
}

impl Surface {
    /// Build a surface from a name and its text.
    pub fn new(name: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            text: text.into(),
        }
    }
}

/// One forbidden occurrence found in a surface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation {
    /// Surface the occurrence was found in.
    pub surface: String,
    /// One-based line number inside the surface.
    pub line: usize,
    /// The offending line, trimmed and truncated.
    pub excerpt: String,
}

impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}: {}", self.surface, self.line, self.excerpt)
    }
}

fn is_ident_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// Byte offsets of every case-insensitive `buzz`, and every whole-word
/// `Colony` or `COLONY`, in `text`.
fn find_buzz(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    if bytes.len() >= 4 {
        found.extend(
            (0..=bytes.len() - 4).filter(|&i| bytes[i..i + 4].eq_ignore_ascii_case(b"buzz")),
        );
    }
    if bytes.len() >= 6 {
        for i in 0..=bytes.len() - 6 {
            let word = &bytes[i..i + 6];
            if word != b"Colony" && word != b"COLONY" {
                continue;
            }
            let before_ok = i == 0 || !is_ident_byte(bytes[i - 1]);
            let after_ok = i + 6 >= bytes.len() || !is_ident_byte(bytes[i + 6]);
            if before_ok && after_ok {
                found.push(i);
            }
        }
    }
    found.sort_unstable();
    found
}

/// Byte spans `(start, end, entry_index)` of every accepted allow-list match.
fn allowed_spans(text: &str, allow: &[Allow]) -> Vec<(usize, usize, usize)> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    for (index, entry) in allow.iter().enumerate() {
        if entry.text.is_empty() {
            continue;
        }
        let mut from = 0;
        while let Some(rel) = text[from..].find(entry.text) {
            let start = from + rel;
            let end = start + entry.text.len();
            from = end;
            match entry.kind {
                Match::Literal => spans.push((start, end, index)),
                Match::Token => {
                    let before_ok = start == 0 || !is_ident_byte(bytes[start - 1]);
                    let after_ok = end >= bytes.len() || !is_ident_byte(bytes[end]);
                    if before_ok && after_ok {
                        spans.push((start, end, index));
                    }
                }
                Match::XmlTag => {
                    let open = start >= 1 && bytes[start - 1] == b'<';
                    let close = start >= 2 && &bytes[start - 2..start] == b"</";
                    let after_ok = end < bytes.len()
                        && (matches!(bytes[end], b'>' | b'/') || bytes[end].is_ascii_whitespace());
                    if after_ok && (open || close) {
                        let span_start = if close { start - 2 } else { start - 1 };
                        spans.push((span_start, end, index));
                    }
                }
            }
        }
    }
    spans
}

fn line_of(text: &str, offset: usize) -> usize {
    text.as_bytes()[..offset]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

fn excerpt_of(text: &str, offset: usize) -> String {
    let start = text[..offset].rfind('\n').map_or(0, |p| p + 1);
    let end = text[offset..].find('\n').map_or(text.len(), |p| offset + p);
    let line = text[start..end].trim();
    let mut out: String = line.chars().take(140).collect();
    if line.chars().count() > 140 {
        out.push_str("...");
    }
    out
}

/// Every forbidden `buzz` in `text` that no allow-list entry covers.
pub fn violations(surface: &str, text: &str, allow: &[Allow]) -> Vec<Violation> {
    let spans = allowed_spans(text, allow);
    find_buzz(text)
        .into_iter()
        .filter(|&at| !spans.iter().any(|&(s, e, _)| s <= at && at < e))
        .map(|at| Violation {
            surface: surface.to_string(),
            line: line_of(text, at),
            excerpt: excerpt_of(text, at),
        })
        .collect()
}

/// Byte offsets of every whole-word `Colony`, `Buzz`, `COLONY` or `BUZZ`.
fn find_whole_words(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    for word in ["Colony", "COLONY", "Buzz", "BUZZ"] {
        let w = word.as_bytes();
        if bytes.len() < w.len() {
            continue;
        }
        for i in 0..=bytes.len() - w.len() {
            if &bytes[i..i + w.len()] != w {
                continue;
            }
            let before_ok = i == 0 || !is_ident_byte(bytes[i - 1]);
            let after_ok = i + w.len() >= bytes.len() || !is_ident_byte(bytes[i + w.len()]);
            if before_ok && after_ok {
                found.push(i);
            }
        }
    }
    found.sort_unstable();
    found
}

/// Whole-word violations in `text` that no allow-list entry covers.
pub fn word_violations(surface: &str, text: &str, allow: &[Allow]) -> Vec<Violation> {
    let spans = allowed_spans(text, allow);
    find_whole_words(text)
        .into_iter()
        .filter(|&at| !spans.iter().any(|&(s, e, _)| s <= at && at < e))
        .map(|at| Violation {
            surface: surface.to_string(),
            line: line_of(text, at),
            excerpt: excerpt_of(text, at),
        })
        .collect()
}

/// Fail with a full report when any surface says a whole-word old name.
pub fn assert_clean_words(surfaces: &[Surface], allow: &[Allow]) {
    let found: Vec<Violation> = surfaces
        .iter()
        .flat_map(|s| word_violations(&s.name, &s.text, allow))
        .collect();
    assert!(
        found.is_empty(),
        "user-facing text still says Colony or Buzz in {} place(s) across {} surface(s):\n{}\n\
         Say Signal Story instead. Only allow-list entries with a written reason may keep the \
         old name.",
        found.len(),
        surfaces.len(),
        found
            .iter()
            .map(|v| format!("  {v}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
}

/// Whole-word twin of [`assert_guard_is_falsifiable`]: injected old names must
/// be flagged on their own line in every real surface.
pub fn assert_word_guard_is_falsifiable(surfaces: &[Surface], allow: &[Allow]) {
    assert!(!surfaces.is_empty(), "no surfaces were checked");
    for surface in surfaces {
        let before = word_violations(&surface.name, &surface.text, allow);
        for probe in [
            "Open Colony settings.",
            "Buzz could not start",
            "COLONY",
            "say \"Buzz\" here",
        ] {
            let injected = format!("{}\n{probe}\n", surface.text);
            let probe_line = line_of(&injected, surface.text.len() + 1);
            let after = word_violations(&surface.name, &injected, allow);
            assert!(
                after.len() > before.len() && after.iter().any(|v| v.line == probe_line),
                "word guard did not flag injected `{probe}` in surface {}",
                surface.name,
            );
        }
    }
}

/// For each allow-list entry, whether it covers at least one `buzz` in `text`.
pub fn entries_used(text: &str, allow: &[Allow]) -> Vec<bool> {
    let buzz = find_buzz(text);
    let spans = allowed_spans(text, allow);
    (0..allow.len())
        .map(|index| {
            spans
                .iter()
                .any(|&(s, e, i)| i == index && buzz.iter().any(|&at| s <= at && at < e))
        })
        .collect()
}

/// Fail with a full report when any surface says `buzz` outside the allow-list.
pub fn assert_clean(surfaces: &[Surface], allow: &[Allow]) {
    let found: Vec<Violation> = surfaces
        .iter()
        .flat_map(|s| violations(&s.name, &s.text, allow))
        .collect();
    assert!(
        found.is_empty(),
        "visible text still says buzz or Colony in {} place(s) across {} surface(s):\n{}\n\
         Say Signal Story, or use the colony command name, instead. Only allow-list entries \
         with a written reason may keep the old name.",
        found.len(),
        surfaces.len(),
        found
            .iter()
            .map(|v| format!("  {v}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
}

/// Fail unless at least one surface names the product, `Signal Story`.
pub fn assert_names_the_product(surfaces: &[Surface]) {
    assert!(
        surfaces.iter().any(|s| s.text.contains(PRODUCT_NAME)),
        "no surface says {PRODUCT_NAME}: the guarded text must name the product, not only avoid the old name",
    );
}

/// Fail when an allow-list entry covers nothing in any of `surfaces`.
pub fn assert_no_stale_entries(surfaces: &[Surface], allow: &[Allow]) {
    let mut used = vec![false; allow.len()];
    for surface in surfaces {
        for (slot, hit) in used.iter_mut().zip(entries_used(&surface.text, allow)) {
            *slot |= hit;
        }
    }
    let stale: Vec<String> = allow
        .iter()
        .zip(&used)
        .filter(|(_, &hit)| !hit)
        .map(|(entry, _)| format!("  `{}` ({:?}): {}", entry.text, entry.kind, entry.reason))
        .collect();
    assert!(
        stale.is_empty(),
        "stale brand allow-list entries (no surface uses them any more, delete them):\n{}",
        stale.join("\n"),
    );
}

/// Fail when an allow-list entry is too broad or lacks a written reason.
pub fn assert_entries_justified(allow: &[Allow]) {
    for entry in allow {
        assert!(
            entry.text.to_ascii_lowercase().contains("buzz")
                || entry.text.to_ascii_lowercase().contains("colony"),
            "allow-list entry `{}` does not contain an old name, so it allows nothing",
            entry.text,
        );
        assert!(
            entry.text.len() > "buzz".len() + 2,
            "allow-list entry `{}` is too short to be a narrow exception",
            entry.text,
        );
        assert!(
            entry.reason.trim().len() >= 40,
            "allow-list entry `{}` needs a written reason of at least a sentence",
            entry.text,
        );
        assert!(
            !entry.reason.contains('\u{2014}'),
            "allow-list entry `{}` reason must not contain an em dash",
            entry.text,
        );
        assert!(
            entry.kind != Match::Literal || entry.text.chars().filter(|c| *c != ' ').count() >= 8,
            "literal allow-list entry `{}` is too short to be a narrow exception",
            entry.text,
        );
    }
    for (i, a) in allow.iter().enumerate() {
        for b in &allow[i + 1..] {
            assert!(
                a.text != b.text || a.kind != b.kind,
                "duplicate allow-list entry `{}`",
                a.text,
            );
        }
    }
}

/// Strings that must always be flagged, whatever the surrounding text.
const FORBIDDEN_PROBES: &[&str] = &[
    "Run `buzz mem get core` first.",
    "You are working inside Buzz.",
    "Open /Users/someone/.buzz/notes.md",
    "BUZZ",
    "bUzZ messages send",
    "You are working inside Colony.",
    "Open the Colony app, then COLONY.",
];

/// Prove the guard fails on injected forbidden text, using the real surfaces.
///
/// For every surface and every probe: appending the probe must add at least
/// one violation, reported on the probe's own line. A scanner that stopped
/// matching, or an allow-list so broad it swallows ordinary prose, fails here.
pub fn assert_guard_is_falsifiable(surfaces: &[Surface], allow: &[Allow]) {
    assert!(!surfaces.is_empty(), "no surfaces were checked");
    for surface in surfaces {
        assert!(
            !surface.text.trim().is_empty(),
            "surface {} is empty, so it proves nothing",
            surface.name,
        );
        let before = violations(&surface.name, &surface.text, allow);
        for probe in FORBIDDEN_PROBES {
            let injected = format!("{}\n{probe}\n", surface.text);
            let probe_line = line_of(&injected, surface.text.len() + 1);
            let after = violations(&surface.name, &injected, allow);
            assert!(
                after.len() > before.len(),
                "guard did not flag injected `{probe}` in surface {}",
                surface.name,
            );
            assert!(
                after.iter().any(|v| v.line == probe_line),
                "guard flagged injected `{probe}` in surface {} on the wrong line",
                surface.name,
            );
        }
        // Injection in the middle of a line, with allowed tokens around it.
        let mixed = format!(
            "{}\nuse BUZZ_FAKE_NOT_ALLOWED then buzz again\n",
            surface.text
        );
        assert!(
            violations(&surface.name, &mixed, allow).len() >= before.len() + 2,
            "guard must flag both `BUZZ_FAKE_NOT_ALLOWED` and `buzz` in surface {}",
            surface.name,
        );
    }
}

/// Blank every line that is only a comment, keeping line numbers. People never
/// see comments, so they are not part of a visible surface.
///
/// For code files only (Rust, TypeScript, JavaScript): a line that starts with
/// `//`, and the lines of a `/* ... */` block. A `#` or a leading `*` is NOT a
/// comment here: in a Rust attribute, a markdown heading or a markdown bullet it
/// is text, and skipping those lines hid text a person reads.
pub fn blank_comment_lines(text: &str) -> String {
    let mut in_block = false;
    text.lines()
        .map(|line| {
            let t = line.trim_start();
            if in_block {
                if t.contains("*/") {
                    in_block = false;
                }
                return "";
            }
            if t.starts_with("//") {
                return "";
            }
            if t.starts_with("/*") {
                if !t.contains("*/") {
                    in_block = true;
                }
                return "";
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Extensions whose comment-only lines are blanked. Markdown, HTML, JSON, plist
/// and the like are shown whole: nothing in them is a code comment.
fn is_code_ext(ext: &str) -> bool {
    matches!(
        ext,
        "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "css"
    )
}

/// Every source file under `dir` with an extension in `exts`, as
/// `(path under root, extension, text)`. Skips test files, test-only folders
/// (never shipped), build output and `node_modules`.
fn walk_source_files(
    root: &std::path::Path,
    dir: &std::path::Path,
    exts: &[&str],
) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(read) = std::fs::read_dir(&current) else {
            continue;
        };
        let mut entries: Vec<_> = read.filter_map(Result::ok).collect();
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if !matches!(
                    name.as_str(),
                    "node_modules" | "target" | "dist" | "tests" | "fixtures" | "testing"
                ) {
                    stack.push(path);
                }
                continue;
            }
            let Some(ext) = exts.iter().find(|e| name.ends_with(&format!(".{e}"))) else {
                continue;
            };
            let is_test = name.contains(".test.")
                || name.contains(".spec.")
                || name.ends_with(".d.ts")
                || name == "tests.rs"
                || name.ends_with("_tests.rs")
                || name.ends_with("_test.rs");
            if is_test {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let rel = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, (*ext).to_string(), text));
        }
    }
    out
}

/// Walk `dir` and make one surface per file whose extension is in `exts`,
/// named by its path under `root`. Skips test files, test folders, build
/// output and `node_modules`. Comment-only lines of code files are blanked.
pub fn source_surfaces(
    root: &std::path::Path,
    dir: &std::path::Path,
    exts: &[&str],
) -> Vec<Surface> {
    walk_source_files(root, dir, exts)
        .into_iter()
        .map(|(rel, ext, text)| {
            let text = if ext == "rs" {
                blank_comment_lines(cut_rust_tests(&text))
            } else if is_code_ext(&ext) {
                blank_comment_lines(&text)
            } else {
                text
            };
            Surface::new(rel, text)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Prose mode: lowercase names, domains and folder names in what a person reads
// ---------------------------------------------------------------------------
//
// Whole-word mode (above) only sees `Colony` and `Buzz` with a capital. A person
// also reads "Download the new version from colony.global", "create a colony",
// "yourteam.colony.example" and "~/.colony", and none of those has a capital.
// Prose mode looks at the text a person can read, not at code: the contents of
// string literals and JSX text in source files, and whole lines of markdown,
// HTML, JSON, CSS, plist and shell packaging files. It matches case-insensitively.
//
// What it flags, in a piece of prose:
//
// * a domain that carries the old name: `colony.global`, `yourteam.colony.example`,
//   `buzz.xyz`, or a repository name such as `colony-ai`;
// * a folder named for the old product: `~/.colony`, `.buzz`;
// * the free word `colony` or `buzz` ("a colony", "Reload colony") in any piece
//   of prose that has a space in it.
//
// What it leaves alone: identifiers and class names (`colonyIcons`, `colony-border`,
// `--colony-px`, `BUZZ_RELAY_URL`), paths and URL schemes (`colony://`), and a lone
// word with no space around it (the `colony` command name on its own).

const NAME_TLDS: &[&str] = &[
    "global", "ainative", "example", "com", "io", "ai", "app", "dev", "org", "net", "xyz",
    "ventures",
];

/// Byte offsets of every old name in one piece of prose. See the section notes.
pub fn find_prose_names(line: &str) -> Vec<usize> {
    let bytes = line.as_bytes();
    let lower = line.to_ascii_lowercase();
    let has_space = line.chars().any(char::is_whitespace);
    let mut found = Vec::new();
    for name in ["colony", "buzz"] {
        let mut from = 0;
        while let Some(rel) = lower[from..].find(name) {
            let at = from + rel;
            let end = at + name.len();
            from = end;
            let prev = at.checked_sub(1).map(|i| bytes[i]);
            let next = bytes.get(end).copied();
            if prev.is_some_and(is_ident_byte) || next.is_some_and(is_ident_byte) {
                continue;
            }
            let rest = &lower[end..];
            if rest.starts_with("://") {
                continue;
            }
            let domain_after = NAME_TLDS.iter().any(|tld| {
                rest.strip_prefix('.')
                    .and_then(|r| r.strip_prefix(tld))
                    .is_some_and(|r| !r.bytes().next().is_some_and(is_ident_byte))
            });
            let repo_name = rest
                .strip_prefix("-ai")
                .is_some_and(|r| !r.bytes().next().is_some_and(is_ident_byte));
            let dot_folder = prev == Some(b'.')
                && next != Some(b'-')
                && has_space
                && (at == 1
                    || matches!(bytes[at - 2], b'~' | b'/' | b'"' | b'\'' | b'`')
                    || bytes[at - 2].is_ascii_whitespace());
            if domain_after || repo_name || dot_folder {
                found.push(at);
                continue;
            }
            if matches!(prev, Some(b'-' | b'/' | b'.' | b'@' | b':' | b'$')) || next == Some(b'-') {
                continue;
            }
            if has_space {
                found.push(at);
            }
        }
    }
    found.sort_unstable();
    found
}

/// Prose violations in `text`, one piece of prose per line, that no allow-list
/// entry covers.
pub fn prose_violations(surface: &str, text: &str, allow: &[Allow]) -> Vec<Violation> {
    let spans = allowed_spans(text, allow);
    let mut found = Vec::new();
    let mut line_start = 0;
    for (index, line) in text.split('\n').enumerate() {
        for at in find_prose_names(line) {
            let abs = line_start + at;
            if !spans.iter().any(|&(s, e, _)| s <= abs && abs < e) {
                found.push(Violation {
                    surface: surface.to_string(),
                    line: index + 1,
                    excerpt: excerpt_of(text, abs),
                });
            }
        }
        line_start += line.len() + 1;
    }
    found
}

/// Fail with a full report when any prose surface says an old name.
pub fn assert_clean_prose(surfaces: &[Surface], allow: &[Allow]) {
    let found: Vec<Violation> = surfaces
        .iter()
        .flat_map(|s| prose_violations(&s.name, &s.text, allow))
        .collect();
    assert!(
        found.is_empty(),
        "text a person reads still says colony or buzz (any case) in {} place(s) across {} \
         surface(s):\n{}\nSay Signal Story, or point at the Signal Story releases page. Only \
         allow-list entries with a written reason may keep the old name.",
        found.len(),
        surfaces.len(),
        found
            .iter()
            .map(|v| format!("  {v}"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
}

/// Prose that must always be flagged. The first three are the leaks the whole-word
/// guard could not see: an update dialog, a welcome line and a placeholder host.
const PROSE_PROBES: &[&str] = &[
    "Download the new version from colony.global.",
    "Welcome. Let's create a colony.",
    "yourteam.colony.example",
    "Your agents live in ~/.colony",
    "Open buzz settings and try again",
    "See https://github.com/AI-Native-Ventures/colony-ai",
];

/// Prose twin of [`assert_word_guard_is_falsifiable`]: every probe, appended to
/// every real prose surface as its own piece of prose, must be flagged.
pub fn assert_prose_guard_is_falsifiable(surfaces: &[Surface], allow: &[Allow]) {
    assert!(!surfaces.is_empty(), "no surfaces were checked");
    for surface in surfaces {
        let before = prose_violations(&surface.name, &surface.text, allow);
        for probe in PROSE_PROBES {
            let injected = format!("{}\n{probe}\n", surface.text);
            let probe_line = line_of(&injected, surface.text.len() + 1);
            let after = prose_violations(&surface.name, &injected, allow);
            assert!(
                after.len() > before.len() && after.iter().any(|v| v.line == probe_line),
                "prose guard did not flag injected `{probe}` in surface {}",
                surface.name,
            );
        }
    }
}

/// For each allow-list entry, whether it covers at least one name that either
/// the whole-word or the prose scanner found in `text`.
pub fn entries_used_any(text: &str, allow: &[Allow]) -> Vec<bool> {
    let mut hits = find_whole_words(text);
    let mut line_start = 0;
    for line in text.split('\n') {
        hits.extend(find_prose_names(line).into_iter().map(|at| line_start + at));
        line_start += line.len() + 1;
    }
    let spans = allowed_spans(text, allow);
    (0..allow.len())
        .map(|index| {
            spans
                .iter()
                .any(|&(s, e, i)| i == index && hits.iter().any(|&at| s <= at && at < e))
        })
        .collect()
}

/// Stale check over several corpora at once: an entry is used when any surface
/// of any corpus needs it.
pub fn assert_no_stale_entries_in(corpora: &[&[Surface]], allow: &[Allow]) {
    let mut used = vec![false; allow.len()];
    for surface in corpora.iter().flat_map(|c| c.iter()) {
        for (slot, hit) in used.iter_mut().zip(entries_used_any(&surface.text, allow)) {
            *slot |= hit;
        }
    }
    let stale: Vec<String> = allow
        .iter()
        .zip(&used)
        .filter(|(_, &hit)| !hit)
        .map(|(entry, _)| format!("  `{}` ({:?}): {}", entry.text, entry.kind, entry.reason))
        .collect();
    assert!(
        stale.is_empty(),
        "stale brand allow-list entries (no surface uses them any more, delete them):\n{}",
        stale.join("\n"),
    );
}

// ---- reducing a source file to the text a person can read ------------------

/// Cut a Rust file where its test module starts. Test code is never shown.
fn cut_rust_tests(text: &str) -> &str {
    let mut offset = 0;
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        let attr = line.trim();
        if attr == "#[cfg(test)]" || (attr.starts_with("#[cfg(all(test") && attr.ends_with(")]")) {
            let next = lines[i + 1..]
                .iter()
                .map(|l| l.trim())
                .find(|l| !l.is_empty() && !l.starts_with("#["));
            if next.is_some_and(|l| l.starts_with("mod ") || l.starts_with("pub mod ")) {
                return &text[..offset];
            }
        }
        offset += line.len();
    }
    text
}

/// True when a single quote at this point opens a string rather than being an
/// apostrophe in JSX text such as `Let's`.
fn single_quote_opens_string(bytes: &[u8], at: usize) -> bool {
    let mut j = at;
    while j > 0 && (bytes[j - 1] == b' ' || bytes[j - 1] == b'\t') {
        j -= 1;
    }
    if j == 0 || bytes[j - 1] == b'\n' {
        return true;
    }
    let prev = bytes[j - 1];
    if b"([{,:=?&|+!<>;".contains(&prev) {
        return true;
    }
    let mut k = j;
    while k > 0 && is_ident_byte(bytes[k - 1]) {
        k -= 1;
    }
    matches!(
        &bytes[k..j],
        b"return"
            | b"from"
            | b"in"
            | b"of"
            | b"case"
            | b"default"
            | b"typeof"
            | b"await"
            | b"throw"
    )
}

/// String literals of a source file, comments skipped, each on its own line.
fn extract_string_literals(text: &str, rust: bool) -> Vec<String> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i += 2;
            continue;
        }
        if rust && c == b'\'' {
            // A char literal such as '"' or '\n' must not open a string.
            if b.get(i + 1) == Some(&b'\\') {
                i += 2;
                while i < b.len() && b[i] != b'\'' {
                    i += 1;
                }
            } else if b.get(i + 2) == Some(&b'\'') {
                i += 2;
            }
            i += 1;
            continue;
        }
        if rust && c == b'r' && (i == 0 || !is_ident_byte(b[i - 1])) {
            let mut j = i + 1;
            while b.get(j) == Some(&b'#') {
                j += 1;
            }
            if b.get(j) == Some(&b'"') {
                let hashes = j - i - 1;
                let close = format!("\"{}", "#".repeat(hashes));
                let body = j + 1;
                if let Some(rel) = text[body..].find(&close) {
                    out.push(text[body..body + rel].replace('\n', " "));
                    i = body + rel + close.len();
                    continue;
                }
            }
        }
        let opens = c == b'"'
            || (!rust && c == b'`')
            || (!rust && c == b'\'' && single_quote_opens_string(b, i));
        if !opens {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < b.len() && b[j] != c {
            if b[j] == b'\\' {
                j += 1;
            } else if b[j] == b'\n' && !rust && c != b'`' {
                break;
            }
            j += 1;
        }
        let end = j.min(b.len());
        out.push(text[i + 1..end].replace('\n', " "));
        i = end + 1;
    }
    out
}

/// The text with `//` and `/* */` comments removed, strings left whole.
fn strip_js_comments(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut keep_from = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            out.push_str(&text[keep_from..i]);
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            keep_from = i;
            continue;
        }
        if c == b'/' && b.get(i + 1) == Some(&b'*') {
            out.push_str(&text[keep_from..i]);
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                if b[i] == b'\n' {
                    out.push('\n');
                }
                i += 1;
            }
            i += 2;
            keep_from = i.min(b.len());
            continue;
        }
        if c == b'"' || c == b'`' || (c == b'\'' && single_quote_opens_string(b, i)) {
            let mut j = i + 1;
            while j < b.len() && b[j] != c {
                if b[j] == b'\\' {
                    j += 1;
                } else if b[j] == b'\n' && c != b'`' {
                    break;
                }
                j += 1;
            }
            i = (j + 1).min(b.len());
            continue;
        }
        i += 1;
    }
    out.push_str(&text[keep_from..]);
    out
}

/// JSX text: what sits between a tag's `>` and the next `<` or `{`.
fn extract_jsx_text(text: &str) -> Vec<String> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'>' && i > 0 && !matches!(b[i - 1], b'=' | b'-') {
            let mut j = i + 1;
            while j < b.len() && !matches!(b[j], b'<' | b'{' | b'>' | b'}' | b'(' | b')' | b';') {
                j += 1;
            }
            let piece = text[i + 1..j].replace('\n', " ");
            if piece.chars().any(char::is_alphabetic) {
                // Padded so a lone word between two tags still counts as prose.
                out.push(format!(" {piece} "));
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// Markdown with its fenced blocks and inline code spans blanked, keeping lines.
fn without_code(text: &str) -> String {
    let mut in_fence = false;
    let mut out = Vec::new();
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            out.push(String::new());
            continue;
        }
        if in_fence {
            out.push(String::new());
            continue;
        }
        let mut kept = String::new();
        let mut in_span = false;
        for ch in line.chars() {
            if ch == '`' {
                in_span = !in_span;
                kept.push(' ');
            } else if in_span {
                kept.push(' ');
            } else {
                kept.push(ch);
            }
        }
        out.push(kept);
    }
    out.join("\n")
}

/// Reduce a file to the text a person can read, one piece per line. Source
/// files give their string literals and JSX text; other files give every line.
pub fn prose_text(ext: &str, text: &str) -> String {
    match ext {
        "rs" => extract_string_literals(cut_rust_tests(text), true).join("\n"),
        "ts" | "js" | "mjs" | "cjs" => extract_string_literals(text, false).join("\n"),
        "tsx" | "jsx" => {
            let mut all = extract_string_literals(text, false);
            all.extend(extract_jsx_text(&strip_js_comments(text)));
            all.join("\n")
        }
        // Markdown and text templates: code spans and fenced blocks are commands
        // (the `colony` command name is renamed in a follow-up), the rest is prose.
        "md" | "txt" => without_code(text),
        "sh" => text
            .lines()
            .filter(|l| !l.trim_start().starts_with('#'))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => text.to_string(),
    }
}

/// Like [`source_surfaces`], but each surface holds only the text a person can
/// read (see [`prose_text`]).
pub fn prose_surfaces(
    root: &std::path::Path,
    dir: &std::path::Path,
    exts: &[&str],
) -> Vec<Surface> {
    walk_source_files(root, dir, exts)
        .into_iter()
        .map(|(rel, ext, text)| Surface::new(rel, prose_text(&ext, &text)))
        .collect()
}

#[cfg(test)]
mod scanner_selftests {
    use super::*;

    const ALLOW: &[Allow] = &[
        Allow {
            text: "BUZZ_RELAY_URL",
            kind: Match::Token,
            reason: "fixture entry used only by the scanner self-tests, never in production",
        },
        Allow {
            text: "buzz-event",
            kind: Match::XmlTag,
            reason: "fixture entry used only by the scanner self-tests, never in production",
        },
        Allow {
            text: "<!-- BEGIN BUZZ MANAGED",
            kind: Match::Literal,
            reason: "fixture entry used only by the scanner self-tests, never in production",
        },
    ];

    fn count(text: &str) -> usize {
        violations("t", text, ALLOW).len()
    }

    #[test]
    fn plain_prose_in_any_case_is_a_violation() {
        assert_eq!(count("Signal Story is fine"), 0);
        assert_eq!(count("the colony command is fine"), 0);
        assert_eq!(count("COLONY_RELAY_URL is one token"), 0);
        assert_eq!(count("Colony is not fine"), 1);
        assert_eq!(count("Colony's app and COLONY"), 2);
        assert_eq!(count("(Colony)"), 1);
        assert_eq!(count("ColonyOS"), 0);
        assert_eq!(count("buzz"), 1);
        assert_eq!(count("Buzz"), 1);
        assert_eq!(count("BUZZ"), 1);
        assert_eq!(count("a bUzZ b"), 1);
        assert_eq!(count("buzz and Buzz"), 2);
        assert_eq!(count("/Users/me/.buzz/x.md"), 1);
        assert_eq!(count("buzz-agent"), 1);
    }

    #[test]
    fn word_mode_flags_names_but_not_identifiers() {
        let n = |t: &str| word_violations("t", t, &[]).len();
        assert_eq!(n("Colony could not start"), 1);
        assert_eq!(n("Reload Buzz."), 1);
        assert_eq!(n("COLONY and BUZZ"), 2);
        assert_eq!(n("Signal Story"), 0);
        assert_eq!(n("BuzzThemeSurfaces"), 0);
        assert_eq!(n("buzz-media: and colony://"), 0);
        assert_eq!(n("COLONY_RELAY_URL"), 0);
        assert_eq!(n("relay::BuzzEvent"), 0);
        assert_eq!(n("colony and buzz in lowercase are identifiers"), 0);
        let blind = [Allow {
            text: "Open Colony settings.",
            kind: Match::Literal,
            reason: "deliberately blind fixture used to prove the check can fail itself",
        }];
        let surfaces = [Surface::new("s", "fine text")];
        assert!(
            std::panic::catch_unwind(|| assert_word_guard_is_falsifiable(&surfaces, &blind))
                .is_err()
        );
        assert_word_guard_is_falsifiable(&surfaces, &[]);
    }

    #[test]
    fn tokens_match_only_on_identifier_boundaries() {
        assert_eq!(count("export BUZZ_RELAY_URL=x"), 0);
        assert_eq!(count("`BUZZ_RELAY_URL`"), 0);
        assert_eq!(count("BUZZ_RELAY_URL"), 0);
        assert_eq!(count("BUZZ_RELAY_URLS"), 1);
        assert_eq!(count("XBUZZ_RELAY_URL"), 1);
        assert_eq!(count("MY_BUZZ_RELAY_URL"), 1);
        assert_eq!(count("BUZZ_RELAY_URL_EXTRA"), 1);
        assert_eq!(count("BUZZ_OTHER"), 1);
        assert_eq!(count("BUZZ_RELAY_URL then buzz"), 1);
    }

    #[test]
    fn xml_tags_allow_the_tag_head_but_not_prose() {
        assert_eq!(count("<buzz-event>"), 0);
        assert_eq!(count("</buzz-event>"), 0);
        assert_eq!(count("<buzz-event type=\"@mention\">"), 0);
        assert_eq!(count("<buzz-event\n>"), 0);
        assert_eq!(count("a `<buzz-event>` b"), 0);
        assert_eq!(count("buzz-event"), 1);
        assert_eq!(count("the buzz-event tag"), 1);
        assert_eq!(count("<buzz-events>"), 1);
        assert_eq!(count("<buzz-eventx>"), 1);
        assert_eq!(count("<buzz-event>Run buzz now</buzz-event>"), 1);
    }

    #[test]
    fn literals_match_exactly_and_case_sensitively() {
        assert_eq!(count("<!-- BEGIN BUZZ MANAGED , regenerated -->"), 0);
        assert_eq!(count("<!-- begin buzz managed -->"), 1);
        assert_eq!(count("BEGIN BUZZ MANAGED"), 1);
    }

    #[test]
    fn violations_report_line_and_trimmed_excerpt() {
        let found = violations("s", "one\ntwo\n  say buzz here  \nfour", ALLOW);
        assert_eq!(
            found,
            vec![Violation {
                surface: "s".into(),
                line: 3,
                excerpt: "say buzz here".into(),
            }]
        );
        assert_eq!(found[0].to_string(), "s:3: say buzz here");
    }

    #[test]
    fn multibyte_text_around_matches_is_safe() {
        assert_eq!(count("caf\u{e9} \u{1f41d} buzz \u{4e2d}\u{6587}"), 1);
        assert_eq!(count("\u{1f41d}BUZZ_RELAY_URL\u{1f41d}"), 0);
        assert_eq!(count(""), 0);
        assert_eq!(count("buz"), 0);
    }

    #[test]
    fn stale_entries_are_reported_and_used_entries_are_not() {
        let used = entries_used("export BUZZ_RELAY_URL", ALLOW);
        assert_eq!(used, vec![true, false, false]);
        let surfaces = [Surface::new("a", "export BUZZ_RELAY_URL")];
        let stale = std::panic::catch_unwind(|| assert_no_stale_entries(&surfaces, ALLOW));
        assert!(stale.is_err(), "unused entries must fail the stale check");
        let all = [Surface::new(
            "a",
            "BUZZ_RELAY_URL <buzz-event> <!-- BEGIN BUZZ MANAGED",
        )];
        assert_no_stale_entries(&all, ALLOW);
    }

    #[test]
    fn a_surface_with_only_forbidden_text_fails_assert_clean() {
        let dirty = [Surface::new("d", "run buzz")];
        let result = std::panic::catch_unwind(|| assert_clean(&dirty, ALLOW));
        assert!(result.is_err());
        let clean = [Surface::new("c", "run colony with BUZZ_RELAY_URL set")];
        assert_clean(&clean, ALLOW);
        let old_name = [Surface::new("o", "Colony says hello")];
        assert!(std::panic::catch_unwind(|| assert_clean(&old_name, ALLOW)).is_err());
        let named = [Surface::new("n", "Signal Story says hello")];
        assert_names_the_product(&named);
        assert!(std::panic::catch_unwind(|| assert_names_the_product(&clean)).is_err());
    }

    #[test]
    fn justification_rules_reject_weak_entries() {
        assert_entries_justified(ALLOW);
        let no_reason = [Allow {
            text: "BUZZ_RELAY_URL",
            kind: Match::Token,
            reason: "short",
        }];
        assert!(std::panic::catch_unwind(|| assert_entries_justified(&no_reason)).is_err());
        let bare = [Allow {
            text: "buzz",
            kind: Match::Literal,
            reason: "a sufficiently long reason that would otherwise pass the length check",
        }];
        assert!(std::panic::catch_unwind(|| assert_entries_justified(&bare)).is_err());
        let off_topic = [Allow {
            text: "SIGNAL_RELAY_URL",
            kind: Match::Token,
            reason: "a sufficiently long reason that would otherwise pass the length check",
        }];
        assert!(std::panic::catch_unwind(|| assert_entries_justified(&off_topic)).is_err());
    }

    #[test]
    fn falsifiability_check_passes_on_clean_text_and_catches_a_blind_allow_list() {
        let clean = [Surface::new("c", "Use the colony command.\nSecond line.")];
        assert_guard_is_falsifiable(&clean, ALLOW);
        // An allow-list entry that swallows the probe must make the check fail.
        let swallow = [Allow {
            text: "Run `buzz mem get core` first.",
            kind: Match::Literal,
            reason: "deliberately blind fixture used to prove the check can fail itself",
        }];
        let result = std::panic::catch_unwind(|| assert_guard_is_falsifiable(&clean, &swallow));
        assert!(
            result.is_err(),
            "a blind allow-list must fail falsifiability"
        );
    }

    #[test]
    fn prose_mode_flags_the_leaks_the_whole_word_guard_missed() {
        for leak in [
            "Download the new version from colony.global.",
            "Welcome. Let's create a colony.",
            "yourteam.colony.example",
            "Your files are in ~/.colony",
            "https://github.com/AI-Native-Ventures/colony-ai#readme",
            "Open buzz settings",
            "Reload COLONY now",
        ] {
            assert!(
                !find_prose_names(leak).is_empty(),
                "prose mode missed `{leak}`"
            );
        }
        // The whole-word guard is blind to the lowercase ones, which is the point.
        assert!(find_whole_words("Download the new version from colony.global.").is_empty());
        assert!(find_whole_words("Welcome. Let's create a colony.").is_empty());
    }

    #[test]
    fn prose_mode_leaves_identifiers_classes_schemes_and_lone_words_alone() {
        for fine in [
            "bg-colony-border text-colony-fg flex",
            "--colony-px",
            "colonyIcons",
            "BUZZ_RELAY_URL is set",
            "colony://join?code=1",
            "buzz://message?id=1",
            "colony",
            "buzz-desktop: failed to start",
            "Signal Story is ready",
            "https://github.com/AI-Native-Ventures/signal-story/releases",
        ] {
            assert!(
                find_prose_names(fine).is_empty(),
                "prose mode flagged `{fine}`"
            );
        }
    }

    #[test]
    fn prose_text_takes_strings_and_jsx_text_and_ignores_code_and_comments() {
        let ts = "const a = colonyIcons; // a colony here\nconst b = \"Welcome to a colony\";\nconst c = 'bg-colony-fg';\n";
        let got = prose_text("ts", ts);
        assert!(got.contains("Welcome to a colony"));
        assert!(!got.contains("here"));
        assert!(!find_prose_names(&got).is_empty());
        let clean = "const a = colonyIcons; // a colony here\nconst c = 'bg-colony-fg';\n";
        assert!(find_prose_names(&prose_text("ts", clean)).is_empty());

        let tsx =
            "const A = () => <p>Don't create a colony</p>;\nconst B = () => <p>Don't panic</p>;";
        let got = prose_text("tsx", tsx);
        assert!(got.contains("create a colony"), "{got:?}");
        assert!(
            find_prose_names(&prose_text("tsx", "const B = () => <p>Don't panic</p>;")).is_empty()
        );

        let rs = "fn f() {\n    let _ = 'x';\n    let q = '\"';\n    msg(\"Reload a colony\");\n}\n#[cfg(test)]\nmod tests {\n    fn t() { msg(\"a colony in a test\"); }\n}\n";
        let got = prose_text("rs", rs);
        assert!(got.contains("Reload a colony"));
        assert!(
            !got.contains("in a test"),
            "test module must be cut: {got:?}"
        );
    }

    #[test]
    fn markdown_headings_and_bullets_are_not_skipped() {
        let md = "# Welcome to a colony\n* Join the Colony today\n- plain\n";
        let surface = Surface::new("t.md", md);
        // Comment blanking is for code only: a markdown file is shown whole.
        assert!(!prose_violations("t.md", &surface.text, &[]).is_empty());
        assert!(!word_violations("t.md", &surface.text, &[]).is_empty());
        // The old blanking dropped `#` and `*` lines in any file. For code it now
        // keeps them unless they are really inside a block comment.
        let code = "#[derive(Debug)]\n/*\n * Colony in a block comment\n */\nlet x = 1;\n";
        let blanked = blank_comment_lines(code);
        assert!(blanked.contains("#[derive(Debug)]"));
        assert!(!blanked.contains("Colony"));
        assert_eq!(blanked.lines().count(), code.lines().count());
    }

    #[test]
    fn prose_allow_entries_cover_only_their_span_and_count_as_used() {
        let allow = [Allow {
            text: "feral cat colony management",
            kind: Match::Literal,
            reason: "A real business tag, an English phrase and not the product name.",
        }];
        let text = "feral cat colony management\nand a colony here";
        let v = prose_violations("s", text, &allow);
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].line, 2);
        assert_eq!(entries_used_any(text, &allow), vec![true]);
        assert_eq!(entries_used_any("nothing", &allow), vec![false]);
    }
}
