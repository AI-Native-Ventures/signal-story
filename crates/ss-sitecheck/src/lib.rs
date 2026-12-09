//! Signal Story website bundle checker: a deterministic lint of what Designer
//! builds. Pure Rust: no disk, no network, no clock.
//!
//! The caller unzips (or reads a folder) into a [`Bundle`], hands over the
//! public [`BusinessFacts`] and [`Limits`], and gets a [`Report`]. Everything in
//! a bundle is hostile input from an AI agent: names, sizes, html and the
//! manifest are all checked against hard limits before any per-file work, and
//! nothing here can panic or allocate more than the limits allow.

pub mod allow;
mod checks;
mod limits;
mod manifest;

use std::collections::btree_map::Entry;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

pub use limits::{Limits, ALLOWED_EXTENSIONS};
pub use manifest::{
    CheckResult, Manifest, Page, Photo, PhotoSource, Post, SelfCheck, PAGES_REQUIRED,
    POSTS_REQUIRED, REVIEW_SHOTS,
};

/// Most findings one report carries. A hostile bundle cannot make it larger.
pub const MAX_FINDINGS: usize = 500;

/// Entries a `Bundle::new()` will hold: one more than the default entry limit,
/// so the limit gate can still see that it was passed.
const DEFAULT_ENTRY_CAP: usize = 2_001;

/// The in-memory bundle: entry name to bytes. The caller fills it while
/// unzipping and tells it about anything it refused to load.
///
/// The bundle never holds more than its entry cap (`Bundle::new` allows one
/// more than the default `Limits::max_files`; use [`Bundle::with_entry_cap`]
/// for other limits). Entries past the cap are counted, not stored, so a zip
/// with millions of tiny entries cannot make the bundle grow; `check` then
/// reports `too_many_files`. Callers should still stop reading the archive once
/// [`Bundle::entry_count`] passes the limit.
#[derive(Debug, Clone)]
pub struct Bundle {
    files: BTreeMap<String, Vec<u8>>,
    /// Entries too big to load: name and the size they declared.
    skipped: Vec<(String, u64)>,
    /// Entries the caller refused outright: name and a short reason.
    rejected: Vec<(String, String)>,
    /// Most entries held; later ones are only counted.
    entry_cap: usize,
    /// Entries past the cap, and their bytes.
    overflow_entries: usize,
    overflow_bytes: u64,
}

impl Default for Bundle {
    fn default() -> Self {
        Self::with_entry_cap(DEFAULT_ENTRY_CAP)
    }
}

impl Bundle {
    /// An empty bundle with the default entry cap.
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty bundle that holds at most `entry_cap` entries. Use
    /// `limits.max_files + 1` so the gate can tell the limit was passed.
    pub fn with_entry_cap(entry_cap: usize) -> Self {
        Self {
            files: BTreeMap::new(),
            skipped: Vec::new(),
            rejected: Vec::new(),
            entry_cap,
            overflow_entries: 0,
            overflow_bytes: 0,
        }
    }

    /// A bundle from a ready map (the caller already holds it, so no cap applies
    /// to what it contains; later inserts are capped at the larger of the
    /// default and the map size).
    pub fn from_files(files: BTreeMap<String, Vec<u8>>) -> Self {
        let cap = DEFAULT_ENTRY_CAP.max(files.len());
        Self {
            files,
            ..Self::with_entry_cap(cap)
        }
    }

    fn full(&self) -> bool {
        self.files.len() + self.skipped.len() + self.rejected.len() >= self.entry_cap
    }

    fn overflow(&mut self, bytes: u64) {
        self.overflow_entries = self.overflow_entries.saturating_add(1);
        self.overflow_bytes = self.overflow_bytes.saturating_add(bytes);
    }

    /// Add one entry. A second entry with the same name is kept out and
    /// reported as a duplicate, so the first one cannot be silently replaced.
    pub fn insert(&mut self, name: impl Into<String>, bytes: Vec<u8>) {
        if self.full() {
            self.overflow(u64::try_from(bytes.len()).unwrap_or(u64::MAX));
            return;
        }
        match self.files.entry(name.into()) {
            Entry::Occupied(taken) => {
                let name = taken.key().clone();
                self.rejected.push((name, "duplicate_entry".to_string()));
            }
            Entry::Vacant(slot) => {
                slot.insert(bytes);
            }
        }
    }

    /// Record an entry that was not loaded because its declared size is over a
    /// limit. Nothing is allocated for it; it counts toward the totals.
    pub fn skip_oversize(&mut self, name: impl Into<String>, declared_bytes: u64) {
        if self.full() {
            self.overflow(declared_bytes);
            return;
        }
        self.skipped.push((name.into(), declared_bytes));
    }

    /// Record an entry the caller refused (a symlink, an unreadable name).
    /// It is reported as a `path_traversal` finding with `reason` in the detail.
    pub fn reject(&mut self, name: impl Into<String>, reason: impl Into<String>) {
        if self.full() {
            self.overflow(0);
            return;
        }
        self.rejected.push((name.into(), reason.into()));
    }

    /// Bytes of one entry.
    pub fn get(&self, name: &str) -> Option<&[u8]> {
        self.files.get(name).map(Vec::as_slice)
    }

    /// Remove one loaded entry and return its bytes.
    pub fn remove(&mut self, name: &str) -> Option<Vec<u8>> {
        self.files.remove(name)
    }

    /// Names of the loaded entries, sorted.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    /// All entries seen, loaded or not, including those past the cap.
    pub fn entry_count(&self) -> usize {
        self.files
            .len()
            .saturating_add(self.skipped.len())
            .saturating_add(self.rejected.len())
            .saturating_add(self.overflow_entries)
    }

    /// Bytes across the whole bundle, declared sizes of skipped entries and
    /// entries past the cap included.
    pub fn total_bytes(&self) -> u64 {
        let loaded = self.files.values().fold(self.overflow_bytes, |a, v| {
            a.saturating_add(u64::try_from(v.len()).unwrap_or(u64::MAX))
        });
        self.skipped
            .iter()
            .fold(loaded, |a, (_, n)| a.saturating_add(*n))
    }

    pub(crate) fn files(&self) -> &BTreeMap<String, Vec<u8>> {
        &self.files
    }

    pub(crate) fn skipped(&self) -> &[(String, u64)] {
        &self.skipped
    }

    pub(crate) fn rejected(&self) -> &[(String, String)] {
        &self.rejected
    }
}

/// Public contact facts of the business. Never the owner's own cell.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BusinessFacts {
    /// Trading name, which must show on the site.
    pub name: String,
    /// Public phone number in E.164 form, for the Call button.
    pub phone_e164: String,
    /// Public WhatsApp number in E.164 form; when set the site needs a button.
    #[serde(default)]
    pub whatsapp_e164: Option<String>,
    /// Street address, when the business has one.
    #[serde(default)]
    pub address: Option<String>,
    /// Public email address; the only `mailto:` link a page may carry.
    #[serde(default)]
    pub email: Option<String>,
    /// The business's Facebook page url (https); the only Facebook link a page
    /// may carry.
    #[serde(default)]
    pub facebook_url: Option<String>,
}

/// What a finding is about. Serialized as the snake case word.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    /// No `index.html`.
    MissingIndex,
    /// More entries than the limit.
    TooManyFiles,
    /// More bytes than the limit.
    TooBig,
    /// One file over the per-file limit.
    FileTooBig,
    /// An extension outside the allowed list.
    BadExtension,
    /// An unsafe entry name, symlink or duplicate.
    PathTraversal,
    /// `manifest.json` missing, unparsable or inconsistent.
    ManifestInvalid,
    /// Not exactly seven posts.
    PostsCount,
    /// One of the four review screenshots is missing.
    MissingReviewShots,
    /// Placeholder text left in the site.
    PlaceholderText,
    /// A phone or WhatsApp link that is not the business's number.
    PhoneMismatch,
    /// No `tel:` link anywhere.
    NoCallButton,
    /// Facts have a WhatsApp number but no WhatsApp link exists.
    NoWhatsappButton,
    /// The business name shows nowhere.
    NameMissing,
    /// A relative link or file reference that points at nothing.
    BrokenLink,
    /// An href or src starting with one slash.
    RootRelativeLink,
    /// A script, stylesheet or frame loaded from another host.
    RemoteScript,
    /// An image loaded from another host.
    HotlinkedImage,
    /// A form that posts to another host.
    ExternalForm,
    /// A stock photo that shows people.
    PersonPhotoStock,
    /// A page without a mobile viewport tag.
    MissingViewport,
    /// A page over a token, attribute, value or nesting cap. Reading stopped there.
    HtmlTooComplex,
    /// html or css outside the strict subset Designer may use.
    HtmlNotAllowed,
    /// An image without an `alt` attribute (warning).
    MissingAlt,
    /// An em-dash in the words (warning).
    EmDash,
    /// An image over 1.5 MB (warning).
    LargeImage,
}

impl Code {
    /// True for every code except the three warnings.
    pub fn is_blocking(self) -> bool {
        !matches!(self, Code::MissingAlt | Code::EmDash | Code::LargeImage)
    }

    /// The snake case word used in JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            Code::MissingIndex => "missing_index",
            Code::TooManyFiles => "too_many_files",
            Code::TooBig => "too_big",
            Code::FileTooBig => "file_too_big",
            Code::BadExtension => "bad_extension",
            Code::PathTraversal => "path_traversal",
            Code::ManifestInvalid => "manifest_invalid",
            Code::PostsCount => "posts_count",
            Code::MissingReviewShots => "missing_review_shots",
            Code::PlaceholderText => "placeholder_text",
            Code::PhoneMismatch => "phone_mismatch",
            Code::NoCallButton => "no_call_button",
            Code::NoWhatsappButton => "no_whatsapp_button",
            Code::NameMissing => "name_missing",
            Code::BrokenLink => "broken_link",
            Code::RootRelativeLink => "root_relative_link",
            Code::RemoteScript => "remote_script",
            Code::HotlinkedImage => "hotlinked_image",
            Code::ExternalForm => "external_form",
            Code::PersonPhotoStock => "person_photo_stock",
            Code::MissingViewport => "missing_viewport",
            Code::HtmlTooComplex => "html_too_complex",
            Code::HtmlNotAllowed => "html_not_allowed",
            Code::MissingAlt => "missing_alt",
            Code::EmDash => "em_dash",
            Code::LargeImage => "large_image",
        }
    }
}

/// One thing the checker found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    /// What kind of finding.
    pub code: Code,
    /// True when the bundle must not go out.
    pub blocking: bool,
    /// The bundle file it is about, if any. Clipped and cleaned of control
    /// characters because the name came from the agent.
    pub file: Option<String>,
    /// A short plain sentence. Clipped and cleaned the same way.
    pub detail: String,
}

/// The result of one check.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    /// Sorted, blocking first, at most [`MAX_FINDINGS`].
    pub findings: Vec<Finding>,
    /// True when more findings existed than the report holds.
    pub truncated: bool,
}

impl Report {
    /// True when at least one finding blocks the bundle.
    pub fn has_blocking(&self) -> bool {
        self.findings.iter().any(|f| f.blocking)
    }

    /// Only the blocking findings.
    pub fn blocking(&self) -> impl Iterator<Item = &Finding> {
        self.findings.iter().filter(|f| f.blocking)
    }

    /// True when a finding with this code exists.
    pub fn has(&self, code: Code) -> bool {
        self.findings.iter().any(|f| f.code == code)
    }
}

/// Lint a bundle. Deterministic: the same inputs give the same report.
///
/// Cost shape: files x bytes, bounded by `limits`. Limit breaches
/// (`too_many_files`, `too_big`) stop the check before any file is read.
pub fn check(bundle: &Bundle, facts: &BusinessFacts, limits: &Limits) -> Report {
    checks::run(bundle, facts, limits)
}
