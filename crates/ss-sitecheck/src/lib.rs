//! Signal Story website bundle checker: a deterministic lint of what Designer
//! builds. Pure Rust: no disk, no network, no clock.
//!
//! The caller unzips (or reads a folder) into a [`Bundle`], hands over the
//! public [`BusinessFacts`] and [`Limits`], and gets a [`Report`]. Everything in
//! a bundle is hostile input from an AI agent: names, sizes, html and the
//! manifest are all checked against hard limits before any per-file work, and
//! nothing here can panic or allocate more than the limits allow.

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

/// The in-memory bundle: entry name to bytes. The caller fills it while
/// unzipping and tells it about anything it refused to load.
#[derive(Debug, Default, Clone)]
pub struct Bundle {
    files: BTreeMap<String, Vec<u8>>,
    /// Entries too big to load: name and the size they declared.
    skipped: Vec<(String, u64)>,
    /// Entries the caller refused outright: name and a short reason.
    rejected: Vec<(String, String)>,
}

impl Bundle {
    /// An empty bundle.
    pub fn new() -> Self {
        Self::default()
    }

    /// A bundle from a ready map.
    pub fn from_files(files: BTreeMap<String, Vec<u8>>) -> Self {
        Self {
            files,
            ..Self::default()
        }
    }

    /// Add one entry. A second entry with the same name is kept out and
    /// reported as a duplicate, so the first one cannot be silently replaced.
    pub fn insert(&mut self, name: impl Into<String>, bytes: Vec<u8>) {
        let name = name.into();
        match self.files.entry(name) {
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
        self.skipped.push((name.into(), declared_bytes));
    }

    /// Record an entry the caller refused (a symlink, an unreadable name).
    /// It is reported as a `path_traversal` finding with `reason` in the detail.
    pub fn reject(&mut self, name: impl Into<String>, reason: impl Into<String>) {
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

    /// All entries seen, loaded or not.
    pub fn entry_count(&self) -> usize {
        self.files.len() + self.skipped.len() + self.rejected.len()
    }

    /// Bytes across the whole bundle, declared sizes of skipped entries included.
    pub fn total_bytes(&self) -> u64 {
        let loaded = self.files.values().fold(0u64, |a, v| {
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
    /// A page nested so deep that parsing it would be slow. It is not parsed.
    HtmlTooDeep,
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
            Code::HtmlTooDeep => "html_too_deep",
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
