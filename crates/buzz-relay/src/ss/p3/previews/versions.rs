//! Website versions: where a built site's files live, and what an upload does to a preview.
//!
//! * [`SiteStore`] is the file store the built sites sit in: `sites/{website_id}/v{n}/{path}`.
//!   The real one is the relay's media storage ([`MediaSiteStore`]); tests use [`MemorySiteStore`].
//!   The origin that serves a preview (`origin.rs`) reads the same keys through the same trait.
//! * [`record`] is what happens after the bundle was read and checked, in one transaction: a
//!   version row (the same zip is the same version), the files, the website's current version and
//!   the preview's next state. The rules, in this order:
//!   1. a bundle with a blocking finding is a failed try: the version row and its findings are
//!      kept, no file is written, and when the tries reach `designer.tries_before_hold` the
//!      preview is held back (`lint_failed`);
//!   2. a clean bundle whose manifest says `unsure` or has a failed self check is held back
//!      (`self_check`); it is not counted for the spot check;
//!   3. otherwise every `designer.spot_check_every`-th clean version, counted in `ss_counters`
//!      (so the count survives a restart and is shared by every relay machine), is held back
//!      (`spot_check`);
//!   4. else the preview is `ready`.
//!
//! A held back version's files are stored (a person reviews the site), but it never becomes the
//! website's current version: only a `ready` outcome advances `current_version_id`, so nothing
//! held back is served before a person sends it back. The spot check counts a version once, when
//! its files are first written clean: the same zip uploaded again (after changes were asked, or
//! after a failed try now passes) refreshes its row and files but never counts twice.
//!
//! Cost shape: ten statements by primary key or unique index per upload, one counter bump, and one
//! store write per file (up to 2,000, sixteen at a time). Nothing scans a table.

use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
#[cfg(any(test, feature = "test-fakes"))]
use std::sync::Mutex;

use async_trait::async_trait;
use buzz_db::ss_previews::{self as db, VersionRow};
use futures_util::future::join_all;
use serde_json::Value;
use sqlx::PgConnection;
use ss_sitecheck::{Bundle, Finding, Manifest, Report};
use uuid::Uuid;

use super::state::{HeldReason, PreviewState};
use super::store::{self, Preview};
use super::PreviewError;
use crate::ss::p3::ports::ClockPort;
use crate::ss::settings::{self, SettingError};

/// `designer.tries_before_hold`.
pub const TRIES_BEFORE_HOLD_KEY: &str = "designer.tries_before_hold";
/// `designer.spot_check_every`.
pub const SPOT_CHECK_EVERY_KEY: &str = "designer.spot_check_every";
/// The `ss_counters` row that counts clean versions for the spot check.
pub const SPOT_CHECK_COUNTER: &str = "designer.clean_versions";
/// The version of a website that holds a zip (`$1` the website, `$2` the sha256): one probe of the
/// unique index on (website, sha256).
pub const VERSION_BY_SHA_SQL: &str = "SELECT id, website_id, n, zip_sha256, files_count, bytes, \
     manifest, findings, tries, created_at FROM ss_website_versions \
     WHERE website_id = $1 AND zip_sha256 = $2";
/// The newest version's findings (`$1` the website): one backwards probe of the (website, n)
/// unique index.
pub const LAST_FINDINGS_SQL: &str =
    "SELECT findings FROM ss_website_versions WHERE website_id = $1 ORDER BY n DESC LIMIT 1";
/// How many files are written to the store at the same time.
const STORE_PARALLEL: usize = 16;

/// A file store failed.
#[derive(Debug, thiserror::Error)]
#[error("site store: {0}")]
pub struct StoreError(pub String);

/// Where the files of built sites are kept.
#[async_trait]
pub trait SiteStore: Send + Sync {
    /// Write one file, replacing what is there.
    async fn put(&self, key: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), StoreError>;
    /// Read one file; `None` when there is none.
    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, StoreError>;
    /// Remove one file (a file that is not there is not an error).
    async fn delete(&self, key: &str) -> Result<(), StoreError>;
}

/// The store key of a file of a version.
pub fn version_key(website_id: Uuid, n: i32, path: &str) -> String {
    format!("sites/{website_id}/v{n}/{path}")
}

/// The content type a file is served with, from its extension; `None` for an extension that is
/// not on the allowlist (the origin answers 404 for it, and a bundle with one is never stored).
pub fn content_type_for_path(path: &str) -> Option<&'static str> {
    let (_, ext) = path.rsplit_once('.')?;
    Some(match ext.to_ascii_lowercase().as_str() {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        "ico" => "image/x-icon",
        _ => return None,
    })
}

/// The real store: the relay's media storage (S3 or MinIO).
#[derive(Clone)]
pub struct MediaSiteStore(pub Arc<buzz_media::MediaStorage>);

impl std::fmt::Debug for MediaSiteStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MediaSiteStore")
    }
}

#[async_trait]
impl SiteStore for MediaSiteStore {
    async fn put(&self, key: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), StoreError> {
        self.0
            .put(key, &bytes, content_type)
            .await
            .map_err(|e| StoreError(e.to_string()))
    }

    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, StoreError> {
        match self.0.get(key).await {
            Ok(bytes) => Ok(Some(bytes)),
            Err(buzz_media::MediaError::NotFound) => Ok(None),
            Err(e) => Err(StoreError(e.to_string())),
        }
    }

    async fn delete(&self, key: &str) -> Result<(), StoreError> {
        self.0
            .delete(key)
            .await
            .map_err(|e| StoreError(e.to_string()))
    }
}

/// One stored file and its content type, in the memory store.
#[cfg(any(test, feature = "test-fakes"))]
type StoredFile = (Vec<u8>, String);

/// A store in memory, for tests and the canary harness. It counts what was written, and can be
/// told to fail the next writes.
#[cfg(any(test, feature = "test-fakes"))]
#[derive(Debug, Clone, Default)]
pub struct MemorySiteStore {
    files: Arc<Mutex<BTreeMap<String, StoredFile>>>,
    puts: Arc<Mutex<u64>>,
    fail_puts_after: Arc<Mutex<Option<u64>>>,
}

#[cfg(any(test, feature = "test-fakes"))]
impl MemorySiteStore {
    /// Every key now in the store.
    pub fn keys(&self) -> Vec<String> {
        self.files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .keys()
            .cloned()
            .collect()
    }

    /// One file and its content type.
    pub fn read(&self, key: &str) -> Option<(Vec<u8>, String)> {
        self.files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(key)
            .cloned()
    }

    /// Put a file in directly (a test setting up a version).
    pub fn seed(&self, key: &str, bytes: &[u8], content_type: &str) {
        self.files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(key.to_owned(), (bytes.to_vec(), content_type.to_owned()));
    }

    /// How many `put` calls were made (also the ones that failed).
    pub fn put_calls(&self) -> u64 {
        *self
            .puts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Make every `put` after the next `n` successful ones fail.
    pub fn fail_puts_after(&self, n: u64) {
        *self
            .fail_puts_after
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(n);
    }
}

#[cfg(any(test, feature = "test-fakes"))]
#[async_trait]
impl SiteStore for MemorySiteStore {
    async fn put(&self, key: &str, bytes: Vec<u8>, content_type: &str) -> Result<(), StoreError> {
        let calls = {
            let mut puts = self
                .puts
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *puts += 1;
            *puts
        };
        let limit = *self
            .fail_puts_after
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if limit.is_some_and(|n| calls > n) {
            return Err(StoreError("the store is down".to_owned()));
        }
        self.seed(key, &bytes, content_type);
        Ok(())
    }

    async fn get(&self, key: &str) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.read(key).map(|(bytes, _)| bytes))
    }

    async fn delete(&self, key: &str) -> Result<(), StoreError> {
        self.files
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(key);
        Ok(())
    }
}

/// The two numbers that decide what a failed or a clean upload does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// `designer.tries_before_hold`.
    pub tries_before_hold: i32,
    /// `designer.spot_check_every`.
    pub spot_check_every: i64,
}

/// Read the policy from the settings.
pub async fn read_policy(conn: &mut PgConnection) -> Result<Policy, SettingError> {
    let tries = settings::get_conn(&mut *conn, TRIES_BEFORE_HOLD_KEY).await?;
    let every = settings::get_conn(&mut *conn, SPOT_CHECK_EVERY_KEY).await?;
    Ok(Policy {
        tries_before_hold: tries
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .unwrap_or(3)
            .max(1),
        spot_check_every: every.as_i64().unwrap_or(10).max(1),
    })
}

/// Whether a clean bundle is held for the Designer's own doubt: its manifest says `unsure`, or any
/// of the five self checks failed.
pub fn self_check_flagged(manifest: &Manifest) -> bool {
    let c = &manifest.self_check;
    manifest.unsure
        || ![
            &c.details_match,
            &c.prices_from_own_page,
            &c.photos_match_business,
            &c.spelling,
            &c.works_on_phone,
        ]
        .iter()
        .all(|r| r.ok)
}

/// The spot check rule: the `every`-th clean version (1-based count) is looked at by a person.
pub fn is_spot_check(count: i64, every: i64) -> bool {
    every > 0 && count > 0 && count % every == 0
}

/// Why recording an upload failed.
#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    /// The database failed.
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    /// A preview rule refused.
    #[error(transparent)]
    Preview(#[from] PreviewError),
    /// The store failed.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// A setting could not be read.
    #[error("setting error: {0}")]
    Setting(#[from] SettingError),
    /// The preview is held back: no upload is taken until a person sends it back.
    #[error("the preview is held back")]
    HeldBack,
    /// The preview is not being built (and this is not its current version again).
    #[error("a preview in state {0} takes no upload")]
    WrongState(PreviewState),
    /// There is no such preview or website.
    #[error("not found")]
    NotFound,
}

/// What was checked, ready to record.
#[derive(Debug)]
pub struct Candidate<'a> {
    /// The sha256 of the zip.
    pub zip_sha256: [u8; 32],
    /// The unpacked files.
    pub bundle: &'a Bundle,
    /// What the checker found.
    pub report: &'a Report,
    /// The raw bytes of `manifest.json`, when the bundle has one.
    pub manifest_json: Option<&'a [u8]>,
}

/// What an upload came to.
#[derive(Debug)]
pub enum Outcome {
    /// The check found something that blocks. The row is kept, no file was written.
    Failed {
        /// The kept version row.
        version: VersionRow,
        /// The findings (blocking first).
        findings: Vec<Finding>,
        /// The preview's tries after this one.
        tries: i32,
        /// True when this try held the preview back (`lint_failed`).
        held: bool,
    },
    /// The bundle is a version of the website and the preview moved on.
    Accepted {
        /// The version.
        version: VersionRow,
        /// The preview after the move (`ready`, or `held_back` with `self_check` or `spot_check`).
        preview: Preview,
        /// True when this recording wrote the version's files (a new version, or the same zip
        /// whose earlier try failed and wrote none). A caller that must undo the recording
        /// before committing removes exactly these files.
        files_written: bool,
    },
    /// The same zip as the current version, uploaded again: nothing changed.
    Same {
        /// The version.
        version: VersionRow,
        /// The preview as it is.
        preview: Preview,
    },
}

/// A version row's findings hold a blocking one.
fn has_blocking(findings: &Value) -> bool {
    findings
        .as_array()
        .is_some_and(|all| all.iter().any(|f| f["blocking"].as_bool().unwrap_or(false)))
}

/// Record an upload in the caller's transaction. The preview row is locked first, so two uploads
/// for one preview run one after the other. `store` is written to (and written files are removed
/// again) only for a new clean version.
///
/// The caller commits when this returns `Ok`, and rolls back on `Err`; on `Err` after files were
/// written this function has already removed them again.
///
/// The future is boxed and `Send` by contract: a route handler that awaits it must not have to
/// prove `Send` through the borrowed trait objects inside (the compiler cannot, for a handler).
pub fn record<'a>(
    conn: &'a mut PgConnection,
    clock: &'a dyn ClockPort,
    store_files: &'a dyn SiteStore,
    preview_id: Uuid,
    candidate: &'a Candidate<'a>,
    policy: Policy,
) -> Pin<Box<dyn Future<Output = Result<Outcome, RecordError>> + Send + 'a>> {
    Box::pin(record_inner(
        conn,
        clock,
        store_files,
        preview_id,
        candidate,
        policy,
    ))
}

async fn record_inner(
    conn: &mut PgConnection,
    clock: &dyn ClockPort,
    store_files: &dyn SiteStore,
    preview_id: Uuid,
    candidate: &Candidate<'_>,
    policy: Policy,
) -> Result<Outcome, RecordError> {
    let row = db::preview_for_update(conn, preview_id)
        .await?
        .ok_or(RecordError::NotFound)?;
    let preview = Preview::try_from(row)?;
    let now = clock.now_for(preview.business_id);
    let website = db::website(conn, preview.website_id)
        .await?
        .ok_or(RecordError::NotFound)?;

    let existing: Option<VersionRow> = sqlx::query_as(VERSION_BY_SHA_SQL)
        .bind(preview.website_id)
        .bind(&candidate.zip_sha256[..])
        .fetch_optional(&mut *conn)
        .await?;

    match preview.state {
        PreviewState::HeldBack => return Err(RecordError::HeldBack),
        PreviewState::Building | PreviewState::ChangesAsked => {}
        other => {
            // The same zip as the version that is current is an upload that already happened.
            if let Some(version) = existing {
                if !has_blocking(&version.findings)
                    && website.current_version_id == Some(version.id)
                {
                    return Ok(Outcome::Same { version, preview });
                }
            }
            return Err(RecordError::WrongState(other));
        }
    }

    let attempt = preview.tries + 1;
    let blocking = candidate.report.has_blocking();
    let findings_json = serde_json::to_value(&candidate.report.findings).unwrap_or(Value::Null);
    let manifest_value: Value = candidate
        .manifest_json
        .and_then(|bytes| serde_json::from_slice(bytes).ok())
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
    let files_count = i32::try_from(candidate.bundle.names().count()).unwrap_or(i32::MAX);
    let bytes = i64::try_from(candidate.bundle.total_bytes()).unwrap_or(i64::MAX);

    if blocking {
        // A failed try: keep the row and what was found, write no file.
        let (version, _) = db::insert_version(
            conn,
            preview.website_id,
            &candidate.zip_sha256,
            files_count,
            bytes,
            &manifest_value,
            &findings_json,
            attempt,
            now,
        )
        .await?;
        let tries = db::add_try(conn, preview_id, now)
            .await?
            .ok_or(RecordError::NotFound)?;
        let held = tries >= policy.tries_before_hold;
        if held {
            store::transition(
                conn,
                clock,
                preview_id,
                PreviewState::HeldBack,
                Some(HeldReason::LintFailed),
            )
            .await?;
        }
        return Ok(Outcome::Failed {
            version,
            findings: candidate.report.findings.clone(),
            tries,
            held,
        });
    }

    let (version, created) = db::insert_version(
        conn,
        preview.website_id,
        &candidate.zip_sha256,
        files_count,
        bytes,
        &manifest_value,
        &findings_json,
        attempt,
        now,
    )
    .await?;
    // The same zip again is the same row. When its earlier try failed, the row holds blocking
    // findings and no files were ever written: this clean pass writes the files, refreshes the
    // row's findings and counts the version now, once. When it passed before, nothing is
    // written and nothing is counted again.
    let was_blocking = !created && has_blocking(&version.findings);
    let write = created || was_blocking;
    let mut written: Vec<String> = Vec::new();
    let finished = async {
        if write {
            written =
                write_files(store_files, preview.website_id, version.n, candidate.bundle).await?;
        }
        if was_blocking {
            sqlx::query(
                "UPDATE ss_website_versions SET findings = $2, manifest = $3, tries = $4 \
                 WHERE id = $1",
            )
            .bind(version.id)
            .bind(&findings_json)
            .bind(&manifest_value)
            .bind(attempt)
            .execute(&mut *conn)
            .await?;
        }
        let manifest = candidate
            .manifest_json
            .and_then(|bytes| Manifest::parse(bytes).ok());
        // A clean report has a manifest that parses; if it somehow does not, ask a person.
        let flagged = manifest.as_ref().is_none_or(self_check_flagged);
        let (to, reason) = if flagged {
            (PreviewState::HeldBack, Some(HeldReason::SelfCheck))
        } else if write {
            let count = db::bump_counter(conn, SPOT_CHECK_COUNTER, now).await?;
            if is_spot_check(count, policy.spot_check_every) {
                (PreviewState::HeldBack, Some(HeldReason::SpotCheck))
            } else {
                (PreviewState::Ready, None)
            }
        } else {
            (PreviewState::Ready, None)
        };
        // Only a ready version becomes current: a held back one is stored for the person who
        // reviews it and is never served before that.
        if to == PreviewState::Ready {
            db::set_current_version(conn, preview.website_id, version.id, now).await?;
        }
        let moved = store::transition(conn, clock, preview_id, to, reason).await?;
        // Each build starts with a full set of tries.
        sqlx::query("UPDATE ss_previews SET tries = 0 WHERE id = $1")
            .bind(preview_id)
            .execute(&mut *conn)
            .await?;
        Ok::<Preview, RecordError>(moved)
    }
    .await;
    match finished {
        Ok(preview) => Ok(Outcome::Accepted {
            version,
            preview,
            files_written: write,
        }),
        Err(e) => {
            for key in &written {
                let _ = store_files.delete(key).await;
            }
            Err(e)
        }
    }
}

/// Write every file of a bundle under `sites/{website}/v{n}/`, sixteen at a time. Returns the
/// keys written. On a failure, the keys written so far are removed again before the error returns.
async fn write_files(
    store_files: &dyn SiteStore,
    website_id: Uuid,
    n: i32,
    bundle: &Bundle,
) -> Result<Vec<String>, RecordError> {
    let mut jobs: Vec<(String, Vec<u8>, &'static str)> = Vec::new();
    for name in bundle.names() {
        let Some(content_type) = content_type_for_path(name) else {
            // The checker only passes allowed extensions; a file outside the list is skipped
            // rather than stored with a guessed type.
            continue;
        };
        let Some(bytes) = bundle.get(name) else {
            continue;
        };
        jobs.push((
            version_key(website_id, n, name),
            bytes.to_vec(),
            content_type,
        ));
    }
    let keys: Vec<String> = jobs.iter().map(|(k, _, _)| k.clone()).collect();
    let mut first_error: Option<StoreError> = None;
    while !jobs.is_empty() && first_error.is_none() {
        let take = jobs.len().min(STORE_PARALLEL);
        let batch: Vec<(String, Vec<u8>, &'static str)> = jobs.drain(..take).collect();
        let results = join_all(
            batch
                .into_iter()
                .map(|(key, bytes, content_type)| put_one(store_files, key, bytes, content_type)),
        )
        .await;
        first_error = results.into_iter().find_map(Result::err);
    }
    if let Some(error) = first_error {
        for key in &keys {
            let _ = store_files.delete(key).await;
        }
        return Err(error.into());
    }
    Ok(keys)
}

async fn put_one(
    store_files: &dyn SiteStore,
    key: String,
    bytes: Vec<u8>,
    content_type: &'static str,
) -> Result<(), StoreError> {
    store_files.put(&key, bytes, content_type).await
}

/// The last upload's findings for a website: the newest version row, when it has findings.
/// One probe of `ss_website_versions_n_unique` backwards.
pub async fn last_findings(
    conn: &mut PgConnection,
    website_id: Uuid,
) -> Result<Vec<Finding>, sqlx::Error> {
    let value: Option<Value> = sqlx::query_scalar(LAST_FINDINGS_SQL)
        .bind(website_id)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(value
        .and_then(|v| serde_json::from_value::<Vec<Finding>>(v).ok())
        .unwrap_or_default())
}

/// The files of a version that are in a store, by key (for tests and the origin's cache key).
pub type StoredFiles = BTreeMap<String, Vec<u8>>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_live_under_the_website_and_version() {
        let id = Uuid::nil();
        assert_eq!(
            version_key(id, 3, "assets/1.png"),
            "sites/00000000-0000-0000-0000-000000000000/v3/assets/1.png"
        );
    }

    #[test]
    fn only_allowlisted_extensions_have_a_content_type() {
        assert_eq!(
            content_type_for_path("index.html"),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(content_type_for_path("a/b.PNG"), Some("image/png"));
        assert_eq!(content_type_for_path("x.js"), None);
        assert_eq!(content_type_for_path("x.exe"), None);
        assert_eq!(content_type_for_path("noext"), None);
    }

    #[test]
    fn the_spot_check_is_every_tenth() {
        let hits: Vec<i64> = (1..=25).filter(|n| is_spot_check(*n, 10)).collect();
        assert_eq!(hits, vec![10, 20]);
        assert!(!is_spot_check(0, 10));
        assert!(is_spot_check(1, 1));
    }
}
