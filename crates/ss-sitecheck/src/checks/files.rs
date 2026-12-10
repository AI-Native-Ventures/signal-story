//! Names, sizes, structure and the manifest. Nothing here reads html.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

use unicode_normalization::{is_nfc_quick, IsNormalized, UnicodeNormalization};

use super::{html, Sink};
use crate::limits::IMAGE_EXTENSIONS;
use crate::{Bundle, Code, Limits, Manifest, PhotoSource, POSTS_REQUIRED, REVIEW_SHOTS};

const EM_DASH: char = '\u{2014}';

/// Names that passed the safety rules, loaded or not, in NFC form. Link and
/// manifest targets resolve against this set, so a name written in NFD finds
/// the file the way macOS would.
pub(crate) struct Names {
    exists: HashSet<String>,
}

impl Names {
    /// Lookup of a name that may be in any unicode form.
    pub(crate) fn has(&self, name: &str) -> bool {
        self.exists.contains(nfc(name).as_ref())
    }

    /// Lookup of a name already in NFC form: no work beyond the hash.
    pub(crate) fn has_key(&self, key: &str) -> bool {
        self.exists.contains(key)
    }
}

/// Canonical composed form of a name.
pub(crate) fn nfc(name: &str) -> Cow<'_, str> {
    if name.is_ascii() || is_nfc_quick(name.chars()) == IsNormalized::Yes {
        Cow::Borrowed(name)
    } else {
        Cow::Owned(name.nfc().collect())
    }
}

/// The key two names collide on: composed, then case folded the way file
/// systems do (full upper case, then lower case, so a final sigma and a sigma,
/// or a sharp s and "ss", meet), then composed again.
fn collision_key(composed: &str) -> String {
    composed
        .chars()
        .flat_map(char::to_uppercase)
        .flat_map(char::to_lowercase)
        .nfc()
        .collect()
}

/// Counts and sizes. Returns false when the bundle is over a hard limit; the
/// caller then stops, because nothing else may be trusted to be cheap.
pub(crate) fn within_limits(bundle: &Bundle, limits: &Limits, sink: &mut Sink) -> bool {
    let mut ok = true;
    let entries = bundle.entry_count();
    if entries > limits.max_files {
        sink.push(
            Code::TooManyFiles,
            None,
            &format!(
                "{entries} entries, the most allowed is {}",
                limits.max_files
            ),
        );
        ok = false;
    }
    let total = bundle.total_bytes();
    if total > limits.max_total_bytes {
        sink.push(
            Code::TooBig,
            None,
            &format!(
                "{total} bytes in all, the most allowed is {}",
                limits.max_total_bytes
            ),
        );
        ok = false;
    }
    for (name, bytes) in bundle.files() {
        let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        if len > limits.max_file_bytes {
            sink.push(
                Code::FileTooBig,
                Some(name),
                &format!("{len} bytes, the most allowed is {}", limits.max_file_bytes),
            );
        }
    }
    for (name, declared) in bundle.skipped() {
        if *declared > limits.max_file_bytes {
            sink.push(
                Code::FileTooBig,
                Some(name),
                &format!(
                    "{declared} bytes declared, the most allowed is {}",
                    limits.max_file_bytes
                ),
            );
        }
    }
    ok
}

/// Name safety, extensions, case collisions, refused entries, large images.
pub(crate) fn check_names(bundle: &Bundle, limits: &Limits, sink: &mut Sink) -> Names {
    let mut exists: HashSet<String> = HashSet::new();
    let mut by_key: BTreeMap<String, Vec<&str>> = BTreeMap::new();

    for (name, why) in bundle.rejected() {
        sink.push(
            Code::PathTraversal,
            Some(name),
            &format!("entry refused: {why}"),
        );
    }

    let all = bundle
        .files()
        .keys()
        .map(String::as_str)
        .chain(bundle.skipped().iter().map(|(n, _)| n.as_str()));
    for name in all {
        if let Some(why) = limits.path_problem(name) {
            sink.push(
                Code::PathTraversal,
                Some(name),
                &format!("unsafe name: {why}"),
            );
            continue;
        }
        let composed = nfc(name);
        by_key
            .entry(collision_key(&composed))
            .or_default()
            .push(name);
        exists.insert(composed.into_owned());

        let ext = Limits::extension_of(name);
        if ext == "avif" {
            // AVIF is not an allowed image type (ruling R94): its header does
            // not give the decoded size.
            sink.push(
                Code::HtmlNotAllowed,
                Some(name),
                "avif is not an allowed image type, use webp, png, jpeg or gif",
            );
        } else if !limits.extension_allowed(&ext) {
            sink.push(
                Code::BadExtension,
                Some(name),
                &format!("extension .{ext} is not allowed"),
            );
        } else if ext == "json" && name != "manifest.json" {
            sink.push(
                Code::BadExtension,
                Some(name),
                "json files are not allowed (only the root manifest.json, which the checker itself reads)",
            );
        }
        if IMAGE_EXTENSIONS.contains(&ext.as_str()) {
            if let Some(bytes) = bundle.get(name) {
                // An ISO base media file (avif, heic, mp4) under an image name.
                if bytes.get(4..8) == Some(b"ftyp") {
                    sink.push(
                        Code::HtmlNotAllowed,
                        Some(name),
                        "the content is an ISO media file (avif, heic or mp4), not an allowed image type",
                    );
                }
                let len = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
                if !name.starts_with("review/")
                    && len > limits.large_image_bytes
                    && len <= limits.max_file_bytes
                {
                    sink.push(
                        Code::LargeImage,
                        Some(name),
                        &format!("{len} bytes, over {}", limits.large_image_bytes),
                    );
                }
            }
        }
    }

    for group in by_key.values().filter(|g| g.len() > 1) {
        for name in group {
            sink.push(
                Code::PathTraversal,
                Some(name),
                &format!(
                    "case collision: {} names are the same once case and unicode form are ignored",
                    group.len()
                ),
            );
        }
    }

    Names { exists }
}

/// `index.html`, review shots and `manifest.json`.
pub(crate) fn check_structure(bundle: &Bundle, limits: &Limits, names: &Names, sink: &mut Sink) {
    if !names.has("index.html") {
        sink.push(Code::MissingIndex, None, "index.html is not in the bundle");
    }
    for shot in REVIEW_SHOTS {
        if !names.has(shot) {
            sink.push(
                Code::MissingReviewShots,
                Some(shot),
                "review screenshot is not in the bundle",
            );
        }
    }
    check_manifest(bundle, limits, names, sink);
}

fn check_manifest(bundle: &Bundle, limits: &Limits, names: &Names, sink: &mut Sink) {
    const FILE: &str = "manifest.json";
    let Some(bytes) = bundle.get(FILE) else {
        sink.push(
            Code::ManifestInvalid,
            Some(FILE),
            "manifest.json is missing or was not loaded",
        );
        return;
    };
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limits.max_manifest_bytes {
        sink.push(
            Code::ManifestInvalid,
            Some(FILE),
            &format!("manifest.json is over {} bytes", limits.max_manifest_bytes),
        );
        return;
    }
    let manifest = match Manifest::parse(bytes) {
        Ok(m) => m,
        Err(e) => {
            sink.push(Code::ManifestInvalid, Some(FILE), &e);
            return;
        }
    };

    for problem in manifest.shape_problems() {
        sink.push(Code::ManifestInvalid, Some(FILE), &problem);
    }
    if manifest.posts.len() != POSTS_REQUIRED {
        sink.push(
            Code::PostsCount,
            Some(FILE),
            &format!(
                "{} posts, exactly {POSTS_REQUIRED} are needed",
                manifest.posts.len()
            ),
        );
    }

    for page in &manifest.pages {
        if !page.file.ends_with(".html") {
            sink.push(
                Code::ManifestInvalid,
                Some(FILE),
                &format!("page file is not html: {}", page.file),
            );
        } else if !names.has(page.file.as_str()) {
            sink.push(
                Code::ManifestInvalid,
                Some(FILE),
                &format!("page file is not in the bundle: {}", page.file),
            );
        }
    }
    for photo in &manifest.photos {
        if !names.has(photo.file.as_str()) {
            sink.push(
                Code::ManifestInvalid,
                Some(FILE),
                &format!("photo file is not in the bundle: {}", photo.file),
            );
        }
        if photo.source == PhotoSource::StockPexels && photo.depicts_people {
            sink.push(
                Code::PersonPhotoStock,
                Some(&photo.file),
                "a stock photo shows people",
            );
        }
    }
    for post in &manifest.posts {
        if !names.has(post.image.as_str()) {
            sink.push(
                Code::ManifestInvalid,
                Some(FILE),
                &format!("post {} image is not in the bundle: {}", post.n, post.image),
            );
        }
        for found in html::placeholders(&post.caption) {
            sink.push(
                Code::PlaceholderText,
                Some(FILE),
                &format!("post {} caption has placeholder text: {found}", post.n),
            );
        }
        if post.caption.contains(EM_DASH) {
            sink.push(
                Code::EmDash,
                Some(FILE),
                &format!("post {} caption has an em-dash", post.n),
            );
        }
    }

    if manifest.review_shots.len() == REVIEW_SHOTS.len() {
        let listed: HashSet<&str> = manifest.review_shots.iter().map(String::as_str).collect();
        for shot in REVIEW_SHOTS {
            if !listed.contains(shot) {
                sink.push(
                    Code::MissingReviewShots,
                    Some(FILE),
                    &format!("manifest does not list {shot}"),
                );
            }
        }
    }
}
