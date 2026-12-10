//! OS keyring access for desktop nsec private keys.
//!
//! All secrets are stored as a single JSON blob under one keychain entry
//! (service = the store's service name, username = `"secrets"`). This means
//! exactly one OS prompt per process lifetime regardless of how many keys are
//! stored — the same pattern used by Goose.
//!
//! The chosen backend is selected at compile time by the per-target feature in
//! `Cargo.toml`. On macOS the legacy `keyring` crate (SecKeychain API) is used
//! for the blob entry so that signed release builds and unsigned dev builds
//! share the same store. DPK (Data Protection Keychain) is used only by the
//! one-time migration path that reads old per-key entries written by #1264.
//! Windows and Linux use the `keyring` crate directly. The `system-keyring`
//! feature gates the whole store; when it is off, [`SecretStore`] is unusable
//! and callers fall back to their own `0o600` file storage.
//!
//! The store is deliberately NOT on any env-read path. `BUZZ_PRIVATE_KEY`
//! resolution for harnessed agents and CI is handled upstream (an env
//! short-circuit for the human key, child-process env injection for agents);
//! adding an env tier here would duplicate that precedence and create a
//! divergent-behavior trap.

pub use colony_identity_kernel::{
    HeadlessProbe, HeadlessReadback, KeyringProbe, IDENTITY_FILE_NAME, MIGRATION_MARKER_NAME,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
#[cfg(any(test, feature = "diagnostic"))]
use std::sync::Arc;
use std::sync::Mutex;

use nostr::Keys;

/// Username used for the single blob keychain entry. All secrets are stored
/// as a JSON map under this name within the service.
const BLOB_KEY: &str = "secrets";

#[cfg(feature = "diagnostic")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiagnosticProbe {
    NotAttempted,
    Missing,
    Present,
    Locked,
    Unavailable,
    Corrupt,
    Error,
}

#[cfg(feature = "diagnostic")]
impl Default for DiagnosticProbe {
    fn default() -> Self {
        Self::NotAttempted
    }
}

#[cfg(feature = "diagnostic")]
impl DiagnosticProbe {
    fn as_str(self) -> &'static str {
        match self {
            Self::NotAttempted => "not_attempted",
            Self::Missing => "missing",
            Self::Present => "present",
            Self::Locked => "locked",
            Self::Unavailable => "unavailable",
            Self::Corrupt => "corrupt",
            Self::Error => "error",
        }
    }
}

#[cfg(feature = "diagnostic")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiagnosticWrite {
    NotAttempted,
    Ok,
    Error,
}

#[cfg(feature = "diagnostic")]
impl Default for DiagnosticWrite {
    fn default() -> Self {
        Self::NotAttempted
    }
}

#[cfg(feature = "diagnostic")]
impl DiagnosticWrite {
    fn as_str(self) -> &'static str {
        match self {
            Self::NotAttempted => "not_attempted",
            Self::Ok => "ok",
            Self::Error => "error",
        }
    }
}

#[cfg(feature = "diagnostic")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiagnosticReadback {
    NotAttempted,
    Exact,
    Missing,
    Mismatch,
    Locked,
    Unavailable,
    Corrupt,
    Error,
}

#[cfg(feature = "diagnostic")]
impl Default for DiagnosticReadback {
    fn default() -> Self {
        Self::NotAttempted
    }
}

#[cfg(feature = "diagnostic")]
impl DiagnosticReadback {
    fn as_str(self) -> &'static str {
        match self {
            Self::NotAttempted => "not_attempted",
            Self::Exact => "exact",
            Self::Missing => "missing",
            Self::Mismatch => "mismatch",
            Self::Locked => "locked",
            Self::Unavailable => "unavailable",
            Self::Corrupt => "corrupt",
            Self::Error => "error",
        }
    }
}

#[cfg(feature = "diagnostic")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiagnosticMarker {
    NotAttempted,
    Ok,
    Error,
}

#[cfg(feature = "diagnostic")]
impl Default for DiagnosticMarker {
    fn default() -> Self {
        Self::NotAttempted
    }
}

#[cfg(feature = "diagnostic")]
impl DiagnosticMarker {
    fn as_str(self) -> &'static str {
        match self {
            Self::NotAttempted => "not_attempted",
            Self::Ok => "ok",
            Self::Error => "error",
        }
    }
}

#[cfg(feature = "diagnostic")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiagnosticFailure {
    None,
    Probe,
    PrewriteRead,
    Write,
    Readback,
    Marker,
}

#[cfg(feature = "diagnostic")]
impl Default for DiagnosticFailure {
    fn default() -> Self {
        Self::None
    }
}

#[cfg(feature = "diagnostic")]
impl DiagnosticFailure {
    fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Probe => "probe",
            Self::PrewriteRead => "prewrite_read",
            Self::Write => "write",
            Self::Readback => "readback",
            Self::Marker => "marker",
        }
    }
}

#[cfg(feature = "diagnostic")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiagnosticBackend {
    NotAttempted,
    NoEntry,
    NoStorageAccess,
    PlatformFailure,
    Other,
}

#[cfg(feature = "diagnostic")]
impl Default for DiagnosticBackend {
    fn default() -> Self {
        Self::NotAttempted
    }
}

#[cfg(feature = "diagnostic")]
impl DiagnosticBackend {
    fn as_str(self) -> &'static str {
        match self {
            Self::NotAttempted => "not_attempted",
            Self::NoEntry => "no_entry",
            Self::NoStorageAccess => "no_storage_access",
            Self::PlatformFailure => "platform_failure",
            Self::Other => "other",
        }
    }
}

#[cfg(feature = "diagnostic")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DiagnosticStatus {
    NotAttempted,
    None,
    Code(i32),
}

#[cfg(feature = "diagnostic")]
impl Default for DiagnosticStatus {
    fn default() -> Self {
        Self::NotAttempted
    }
}

#[cfg(feature = "diagnostic")]
impl DiagnosticStatus {
    fn as_str(self) -> String {
        match self {
            Self::NotAttempted => "not_attempted".to_string(),
            Self::None => "none".to_string(),
            Self::Code(code) => code.to_string(),
        }
    }
}

#[cfg(feature = "diagnostic")]
#[derive(Debug, Default)]
struct HeadlessDiagnosticReport {
    probe: DiagnosticProbe,
    write: DiagnosticWrite,
    readback: DiagnosticReadback,
    marker: DiagnosticMarker,
    failure: DiagnosticFailure,
    backend: DiagnosticBackend,
    status: DiagnosticStatus,
}

#[cfg(feature = "diagnostic")]
impl HeadlessDiagnosticReport {
    fn stable_line(&self) -> String {
        format!(
            "identity_diagnostic probe={} write={} readback={} marker={} failure={} backend={} status={}",
            self.probe.as_str(),
            self.write.as_str(),
            self.readback.as_str(),
            self.marker.as_str(),
            self.failure.as_str(),
            self.backend.as_str(),
            self.status.as_str(),
        )
    }
}

// ── Interprocess advisory lock ─────────────────────────────────────────────
//
// Two concurrent Buzz processes (e.g. the signed DMG build and an unsigned dev
// build via `just staging`) share the same OS keychain blob because the
// service name `"signal-story-admin"` is a constant - it does not key off the bundle
// identifier. Each process holds its own in-memory cache, so without an
// interprocess lock a warm-cache write in process A drops keys added by process
// B between A's last cache-warming read and A's write.
//
// The fix: `mutate_blob` acquires an exclusive advisory file lock, then always
// performs a fresh `read_blob_raw()` inside the lock, applies the mutation,
// writes back, and releases. The cache is still updated after a successful
// write, so same-process reads remain fast. The lock is file-based at a fixed
// per-user path `/tmp/buzz-keychain-<uid>-<service>.lock` on Unix — a path
// that is invariant to `$TMPDIR`/process environment, so both the GUI-launched
// signed DMG and a terminal-launched dev build always take the same lock.

/// Return the path of the advisory lockfile for `service`.
///
/// The path is `/tmp/buzz-keychain-<uid>-<service>.lock` on Unix — a
/// deterministic per-user path that is invariant to `$TMPDIR`/process
/// environment. Both a GUI-launched signed DMG (`launchd`, env-stripped) and a
/// terminal-launched dev build resolve `/tmp` to the same inode, so they
/// contend on the same lockfile and achieve mutual exclusion.
///
/// On Windows the same name used for the kernel mutex is derived from the
/// lockfile path, so the service-keyed uniqueness is preserved.
fn blob_lockfile_path(service: &str) -> PathBuf {
    #[cfg(unix)]
    {
        // Use the real UID so distinct users get distinct lockfiles.
        // SAFETY: getuid() is always safe on Unix — it never fails.
        let uid = unsafe { libc::getuid() };
        PathBuf::from(format!("/tmp/buzz-keychain-{uid}-{service}.lock"))
    }
    #[cfg(not(unix))]
    {
        // Windows: no lockfile used (named mutex instead); this path is only
        // used to derive the mutex name and for test assertions.
        std::env::temp_dir().join(format!("buzz-keychain-{service}.lock"))
    }
}

/// Acquire an exclusive advisory file lock for the blob identified by `service`.
///
/// Opens (or creates) the lockfile and blocks until the lock is acquired.
/// Returns the open `File`; the lock is released when the file is dropped.
///
/// On non-Unix/non-Windows platforms this is a no-op that returns a stub.
#[cfg(feature = "system-keyring")]
fn acquire_blob_lock(service: &str) -> Result<BlobLockGuard, String> {
    let path = blob_lockfile_path(service);
    BlobLockGuard::acquire(&path)
}

/// RAII guard that holds an exclusive advisory file lock.
///
/// On Unix, implemented via `flock(2)` on a lockfile in the system temp dir.
/// On Windows, implemented via a named kernel mutex (cross-process, no file I/O
/// needed). The Windows mutex handle is released on drop.
#[cfg(feature = "system-keyring")]
struct BlobLockGuard {
    /// The open lockfile. Never read — held purely for RAII: closing the fd
    /// releases the `flock(LOCK_EX)` on Unix.
    #[cfg(unix)]
    #[allow(dead_code)]
    file: std::fs::File,
    #[cfg(windows)]
    mutex_handle: windows_sys::Win32::Foundation::HANDLE,
}

#[cfg(feature = "system-keyring")]
impl BlobLockGuard {
    fn acquire(path: &std::path::Path) -> Result<Self, String> {
        #[cfg(unix)]
        {
            let file = std::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(path)
                .map_err(|e| format!("blob lock open {}: {e}", path.display()))?;
            use std::os::unix::io::AsRawFd;
            // LOCK_EX blocks until the lock is acquired (no LOCK_NB).
            let ret = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
            if ret != 0 {
                let err = std::io::Error::last_os_error();
                return Err(format!("blob lock flock: {err}"));
            }
            return Ok(BlobLockGuard { file });
        }

        #[cfg(windows)]
        {
            // Named kernel mutexes are cross-process on Windows — no lockfile
            // needed. Derive a unique mutex name from the lockfile path so
            // distinct services get distinct mutexes.
            let name_str = format!(
                "Local\\BuzzKeychain-{}",
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("default")
            );
            // Encode as null-terminated UTF-16.
            let name_wide: Vec<u16> = name_str
                .encode_utf16()
                .chain(std::iter::once(0u16))
                .collect();
            use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
            use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
            use windows_sys::Win32::System::Threading::{
                CreateMutexW, WaitForSingleObject, INFINITE,
            };
            // CreateMutexW: lpMutexAttributes = null (default security),
            // bInitialOwner = FALSE (0), lpName = our mutex name.
            let handle = unsafe {
                CreateMutexW(
                    std::ptr::null::<SECURITY_ATTRIBUTES>(),
                    0,
                    name_wide.as_ptr(),
                )
            };
            // HANDLE = *mut c_void; null means creation failed.
            if handle.is_null() {
                let err = std::io::Error::last_os_error();
                return Err(format!("blob lock CreateMutexW: {err}"));
            }
            let wait_result = unsafe { WaitForSingleObject(handle, INFINITE) };
            if wait_result != WAIT_OBJECT_0 {
                // Also accept WAIT_ABANDONED (0x80) — previous holder crashed;
                // the mutex is still acquired and we own it.
                if wait_result != windows_sys::Win32::Foundation::WAIT_ABANDONED {
                    let err = std::io::Error::last_os_error();
                    unsafe { windows_sys::Win32::Foundation::CloseHandle(handle) };
                    return Err(format!(
                        "blob lock WaitForSingleObject: {wait_result} / {err}"
                    ));
                }
            }
            return Ok(BlobLockGuard {
                mutex_handle: handle,
            });
        }

        // Fallback for exotic platforms: no-op lock (only Unix/Windows ship).
        #[allow(unreachable_code)]
        Err("blob lock: unsupported platform".to_string())
    }
}

#[cfg(feature = "system-keyring")]
impl Drop for BlobLockGuard {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            // Dropping `self.file` closes the fd, which releases flock on Unix.
            // Nothing explicit needed.
        }
        #[cfg(windows)]
        {
            unsafe {
                windows_sys::Win32::System::Threading::ReleaseMutex(self.mutex_handle);
                windows_sys::Win32::Foundation::CloseHandle(self.mutex_handle);
            }
        }
    }
}

// ── End interprocess advisory lock ────────────────────────────────────────

/// An OS keyring, addressed by service name. All secrets are stored in a
/// single JSON blob entry (one OS prompt per process lifetime).
#[cfg(test)]
trait TestRawBlobBackend: Send + Sync {
    fn read(&self) -> Result<Option<Vec<u8>>, String>;
    fn write(&self, bytes: &[u8]) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

pub struct SecretStore {
    service: String,
    /// In-memory cache of the deserialized blob. `None` means "not yet loaded".
    cache: Mutex<Option<HashMap<String, String>>>,
    #[cfg(feature = "diagnostic")]
    diagnostic: Arc<Mutex<HeadlessDiagnosticReport>>,
    #[cfg(test)]
    test_backend: Option<Arc<dyn TestRawBlobBackend>>,
}

impl SecretStore {
    /// Keyring-backed store under `service`. The active platform backend
    /// (apple-native / windows-native / sync-secret-service) is chosen at
    /// compile time.
    pub fn keyring(service: impl Into<String>) -> Self {
        SecretStore {
            service: service.into(),
            cache: Mutex::new(None),
            #[cfg(feature = "diagnostic")]
            diagnostic: Arc::new(Mutex::new(HeadlessDiagnosticReport::default())),
            #[cfg(test)]
            test_backend: None,
        }
    }

    #[cfg(test)]
    fn with_test_backend(service: impl Into<String>, backend: Arc<dyn TestRawBlobBackend>) -> Self {
        Self {
            service: service.into(),
            cache: Mutex::new(None),
            #[cfg(feature = "diagnostic")]
            diagnostic: Arc::new(Mutex::new(HeadlessDiagnosticReport::default())),
            test_backend: Some(backend),
        }
    }

    #[cfg(feature = "diagnostic")]
    fn diagnostic_update(&self, update: impl FnOnce(&mut HeadlessDiagnosticReport)) {
        let mut report = self
            .diagnostic
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        update(&mut report);
    }

    #[cfg(feature = "diagnostic")]
    fn diagnostic_line(&self) -> String {
        self.diagnostic
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .stable_line()
    }

    #[cfg(feature = "diagnostic")]
    fn record_probe(&self, probe: DiagnosticProbe) {
        self.diagnostic_update(|report| report.probe = probe);
    }

    #[cfg(feature = "diagnostic")]
    fn record_write(&self, write: DiagnosticWrite) {
        self.diagnostic_update(|report| report.write = write);
    }

    #[cfg(feature = "diagnostic")]
    fn record_readback(&self, readback: DiagnosticReadback) {
        self.diagnostic_update(|report| report.readback = readback);
    }

    #[cfg(feature = "diagnostic")]
    fn record_marker(&self, marker: DiagnosticMarker) {
        self.diagnostic_update(|report| report.marker = marker);
    }

    #[cfg(feature = "diagnostic")]
    fn record_failure(&self, failure: DiagnosticFailure) {
        self.diagnostic_update(|report| report.failure = failure);
    }

    #[cfg(all(feature = "diagnostic", feature = "system-keyring"))]
    fn record_keyring_error(&self, error: &keyring::Error) {
        let (backend, status) = diagnostic_keyring_error(error);
        self.diagnostic_update(|report| {
            report.backend = backend;
            report.status = status;
        });
    }

    /// Return a process-global `SecretStore` for `service`. All callers with
    /// the same service name share one instance — and therefore one in-memory
    /// cache and one mutex — so concurrent blob read-modify-write operations
    /// see each other's writes and the last-writer-wins race is closed.
    ///
    /// Only one service name (`"signal-story-admin"`) is used in practice. If a
    /// second service name is ever needed, this can be extended to a registry.
    pub fn shared(service: &'static str) -> &'static SecretStore {
        use std::sync::OnceLock;
        static INSTANCE: OnceLock<SecretStore> = OnceLock::new();
        INSTANCE.get_or_init(|| SecretStore::keyring(service))
    }
}

/// Whether a keyring error string indicates the backend itself is unavailable
/// (vs. a per-entry error like "not found"). Mirrors goose's discriminator
/// (`crates/goose/src/config/base.rs`): treat dbus / Secret Service / platform
/// secure-storage failures as "keyring unavailable, fall back to file".
#[cfg(feature = "system-keyring")]
fn is_keyring_availability_error(error_str: &str) -> bool {
    let lower = error_str.to_lowercase();
    lower.contains("keyring")
        || lower.contains("dbus")
        || lower.contains("org.freedesktop.secrets")
        || lower.contains("platform secure storage")
        || lower.contains("no secret service")
}

#[cfg(feature = "system-keyring")]
fn keyring_entry(service: &str, key: &str) -> Result<keyring::Entry, keyring::Error> {
    keyring::Entry::new(service, key)
}

#[cfg(all(feature = "diagnostic", feature = "system-keyring"))]
fn diagnostic_keyring_error(error: &keyring::Error) -> (DiagnosticBackend, DiagnosticStatus) {
    match error {
        keyring::Error::NoEntry => (DiagnosticBackend::NoEntry, DiagnosticStatus::None),
        keyring::Error::NoStorageAccess(source) => (
            DiagnosticBackend::NoStorageAccess,
            diagnostic_os_status(source.as_ref()),
        ),
        keyring::Error::PlatformFailure(source) => (
            DiagnosticBackend::PlatformFailure,
            diagnostic_os_status(source.as_ref()),
        ),
        _ => (DiagnosticBackend::Other, DiagnosticStatus::None),
    }
}

#[cfg(all(
    feature = "diagnostic",
    feature = "system-keyring",
    target_os = "macos"
))]
fn diagnostic_os_status(source: &(dyn std::error::Error + 'static)) -> DiagnosticStatus {
    use std::error::Error as _;

    source
        .downcast_ref::<security_framework::base::Error>()
        .map(|error| DiagnosticStatus::Code(error.code()))
        .unwrap_or(DiagnosticStatus::None)
}

#[cfg(all(
    feature = "diagnostic",
    feature = "system-keyring",
    not(target_os = "macos")
))]
fn diagnostic_os_status(_source: &(dyn std::error::Error + 'static)) -> DiagnosticStatus {
    DiagnosticStatus::None
}

// macOS-specific imports for the Data Protection Keychain backend.
#[cfg(all(feature = "system-keyring", target_os = "macos"))]
use security_framework::base::Error as SFError;
#[cfg(all(feature = "system-keyring", target_os = "macos"))]
use security_framework::passwords::{
    delete_generic_password_options, generic_password, PasswordOptions,
};

/// Returns true when the security-framework error is "item not found" (-25300).
#[cfg(all(feature = "system-keyring", target_os = "macos"))]
fn is_not_found(e: &SFError) -> bool {
    e.code() == -25300
}

/// Returns true when DPK is unavailable because the binary lacks the required
/// entitlement (`errSecMissingEntitlement`, -34018). This happens for unsigned
/// dev builds (`tauri dev` / `cargo run`). The caller should fall back to the
/// legacy `keyring` crate path, which uses the old-style keychain and does not
/// require hardened-runtime entitlements.
#[cfg(all(feature = "system-keyring", target_os = "macos"))]
fn is_dpk_unavailable(e: &SFError) -> bool {
    e.code() == -34018
}

/// Build a `PasswordOptions` for the Data Protection Keychain.
#[cfg(all(feature = "system-keyring", target_os = "macos"))]
fn dpk_opts(service: &str, key: &str) -> PasswordOptions {
    let mut opts = PasswordOptions::new_generic_password(service, key);
    opts.use_protected_keychain();
    opts
}

impl SecretStore {
    /// Read the blob from the keychain and return the deserialized map.
    ///
    /// Returns `Ok(None)` when no blob entry exists yet (first launch or
    /// fresh install). Returns `Err` when the backend is unavailable or the
    /// stored JSON is corrupt.
    ///
    /// On success the result is stored in `self.cache` so subsequent calls
    /// within the same process return immediately without a keychain round-trip.
    #[cfg(feature = "system-keyring")]
    fn load_blob(&self) -> Result<Option<HashMap<String, String>>, String> {
        {
            let guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref map) = *guard {
                return Ok(Some(map.clone()));
            }
        }

        let raw = self.read_blob_raw()?;
        let map = match raw {
            None => return Ok(None),
            Some(bytes) => {
                let json = String::from_utf8(bytes).map_err(|e| format!("blob utf8: {e}"))?;
                serde_json::from_str::<HashMap<String, String>>(&json)
                    .map_err(|e| format!("blob json: {e}"))?
            }
        };

        // Only populate the cache if it is still empty — a concurrent
        // mutate_blob() may have written a newer value while we were reading.
        let mut guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = Some(map.clone());
        }
        Ok(Some(map))
    }

    /// Read the raw blob bytes from the keychain. `Ok(None)` = not found.
    ///
    /// Always uses the legacy keyring crate on macOS so that signed and
    /// unsigned (dev) builds share the same store. DPK is only used by
    /// `migrate_legacy_key` to read old per-key entries written by #1264.
    #[cfg(all(feature = "system-keyring", target_os = "macos"))]
    fn read_blob_raw(&self) -> Result<Option<Vec<u8>>, String> {
        self.read_blob_raw_keyring()
    }

    #[cfg(all(feature = "system-keyring", not(target_os = "macos")))]
    fn read_blob_raw(&self) -> Result<Option<Vec<u8>>, String> {
        self.read_blob_raw_keyring()
    }

    /// Read blob via the legacy `keyring` crate (Windows, Linux, or macOS dev
    /// builds that lack hardened-runtime entitlements).
    #[cfg(feature = "system-keyring")]
    fn read_blob_raw_keyring(&self) -> Result<Option<Vec<u8>>, String> {
        let entry = match keyring_entry(&self.service, BLOB_KEY) {
            Ok(entry) => entry,
            Err(error) => {
                #[cfg(all(feature = "diagnostic", feature = "system-keyring"))]
                self.record_keyring_error(&error);
                return Err(format!("keyring entry: {error}"));
            }
        };
        match entry.get_password() {
            Ok(s) => Ok(Some(s.into_bytes())),
            Err(keyring::Error::NoEntry) => {
                #[cfg(all(feature = "diagnostic", feature = "system-keyring"))]
                self.record_keyring_error(&keyring::Error::NoEntry);
                Ok(None)
            }
            Err(e) if is_keyring_availability_error(&e.to_string()) => {
                #[cfg(all(feature = "diagnostic", feature = "system-keyring"))]
                self.record_keyring_error(&e);
                Err(format!("keyring unavailable: {e}"))
            }
            Err(e) => {
                #[cfg(all(feature = "diagnostic", feature = "system-keyring"))]
                self.record_keyring_error(&e);
                Err(format!("keyring read: {e}"))
            }
        }
    }

    /// Atomically load the blob, apply `f` to a candidate map, write back if
    /// changed, and only then advance the cache.
    ///
    /// **Cross-process safety**: acquires an exclusive advisory file lock
    /// (`flock(2)` on Unix, `LockFileEx` on Windows) before reading, mutating,
    /// and writing. The lock is keyed by service name and stored in the system
    /// temp directory, making it reachable from both the signed DMG build and
    /// unsigned dev builds. Inside the lock a fresh `read_blob_raw()` is always
    /// performed (even when the cache is warm) so a concurrent process's write
    /// is never silently dropped.
    ///
    /// **Idempotent**: when `f` leaves the candidate equal to the freshly-read
    /// map, `write_blob_raw` is skipped entirely. On macOS the legacy
    /// `SecKeychain` API treats a write as a distinct ACL operation from the
    /// "Always Allow"-ed read, so skipping no-op writes eliminates the keychain
    /// prompt that fires when saving an agent whose model changed but whose key
    /// did not.
    ///
    /// **Copy-on-write**: the candidate `next` is a separate allocation from
    /// `current`. The cache is only replaced with `next` after `write_blob_raw`
    /// succeeds. On write failure the cache is cleared to `None` so the next
    /// caller re-reads from the keychain rather than building on a stale state.
    ///
    /// Deadlock-free: `read_blob_raw` and `write_blob_raw` do not acquire the
    /// cache mutex. `load_blob` does acquire it, but `mutate_blob` does not call
    /// `load_blob` — it reads from the keyring directly inside the file lock.
    #[cfg(feature = "system-keyring")]
    fn mutate_blob<F>(&self, f: F) -> Result<(), String>
    where
        F: FnOnce(&mut HashMap<String, String>),
    {
        // Acquire the interprocess advisory lock first. All Buzz processes
        // using the same service name contend on the same lockfile at
        // /tmp/buzz-keychain-<uid>-<service>.lock (a deterministic per-user
        // path invariant to $TMPDIR), so only one process performs a
        // read-modify-write at a time.
        let _lock = acquire_blob_lock(&self.service)?;

        // Always do a fresh read from the keychain while holding the lock —
        // this is the critical correction over the prior warm-cache path. A
        // stale warm cache would make us build our candidate on an outdated
        // baseline and drop keys written by another process.
        let raw = self.read_blob_raw()?;
        let current: HashMap<String, String> = match raw {
            None => HashMap::new(),
            Some(bytes) => {
                let json = String::from_utf8(bytes).map_err(|e| format!("blob utf8: {e}"))?;
                serde_json::from_str::<HashMap<String, String>>(&json)
                    .map_err(|e| format!("blob json: {e}"))?
            }
        };

        // Build the candidate state in a separate allocation so that a write
        // failure below cannot leave the cache ahead of durable storage.
        let mut next = current.clone();
        f(&mut next);

        // Skip the keychain write when the candidate equals the freshly-read
        // durable state — no I/O needed and no keychain ACL prompt on macOS.
        if next == current {
            // Update the cache to the fresh read even on no-op so subsequent
            // reads in this process see any keys another process may have added.
            let mut guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            *guard = Some(current);
            return Ok(());
        }

        // Write to keyring while still holding the file lock.
        let json = serde_json::to_string(&next).map_err(|e| format!("blob serialize: {e}"))?;
        match self.write_blob_raw(json.as_bytes()) {
            Ok(()) => {
                // Advance the cache to `next` only after the durable write succeeds.
                let mut guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
                *guard = Some(next);
                Ok(())
            }
            Err(e) => {
                // On write failure, clear the cache so the next caller re-reads
                // from the keychain rather than building on a stale state.
                let mut guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
                *guard = None;
                Err(e)
            }
        }
    }

    /// Always uses the legacy keyring crate on macOS — see `read_blob_raw`.
    #[cfg(all(feature = "system-keyring", target_os = "macos"))]
    fn write_blob_raw(&self, bytes: &[u8]) -> Result<(), String> {
        self.write_blob_raw_keyring(bytes)
    }

    #[cfg(all(feature = "system-keyring", not(target_os = "macos")))]
    fn write_blob_raw(&self, bytes: &[u8]) -> Result<(), String> {
        self.write_blob_raw_keyring(bytes)
    }

    #[cfg(feature = "system-keyring")]
    fn write_blob_raw_keyring(&self, bytes: &[u8]) -> Result<(), String> {
        let value = std::str::from_utf8(bytes).map_err(|e| format!("blob utf8 encode: {e}"))?;
        let entry = match keyring_entry(&self.service, BLOB_KEY) {
            Ok(entry) => entry,
            Err(error) => {
                #[cfg(all(feature = "diagnostic", feature = "system-keyring"))]
                self.record_keyring_error(&error);
                return Err(format!("keyring entry: {error}"));
            }
        };
        match entry.set_password(value) {
            Ok(()) => Ok(()),
            Err(error) => {
                #[cfg(all(feature = "diagnostic", feature = "system-keyring"))]
                self.record_keyring_error(&error);
                Err(format!("keyring write: {error}"))
            }
        }
    }

    /// Probe whether `key` exists and whether the backend is reachable.
    pub fn probe(&self, key: &str) -> KeyringProbe {
        #[cfg(feature = "system-keyring")]
        {
            match self.load_blob() {
                Ok(Some(map)) => {
                    if map.contains_key(key) {
                        KeyringProbe::Present
                    } else {
                        // Blob exists but key absent — still check old per-key
                        // entries so a partial migration (e.g. identity migrated
                        // first) doesn't silently drop agent keys.
                        self.probe_legacy_key(key)
                    }
                }
                // No blob yet — check old per-key entries so callers that
                // gate `load()` on `Present` still trigger migration.
                Ok(None) => self.probe_legacy_key(key),
                Err(e) if is_keyring_availability_error(&e) => KeyringProbe::Unreachable,
                Err(_) => KeyringProbe::Unreachable, // corrupt blob — fail closed
            }
        }
        #[cfg(not(feature = "system-keyring"))]
        {
            let _ = key;
            KeyringProbe::Unreachable
        }
    }

    /// Check old per-key DPK/keyring entries for `key`. Used by `probe()` when
    /// the blob doesn't exist yet (first launch after upgrade).
    #[cfg(all(feature = "system-keyring", target_os = "macos"))]
    fn probe_legacy_key(&self, key: &str) -> KeyringProbe {
        match generic_password(dpk_opts(&self.service, key)) {
            Ok(_) => KeyringProbe::Present,
            Err(ref e) if is_not_found(e) => self.probe_legacy_key_keyring(key),
            Err(ref e) if is_dpk_unavailable(e) => self.probe_legacy_key_keyring(key),
            Err(ref e) if is_keyring_availability_error(&e.to_string()) => {
                KeyringProbe::Unreachable
            }
            Err(_) => KeyringProbe::ReachableButEmpty,
        }
    }

    #[cfg(all(feature = "system-keyring", not(target_os = "macos")))]
    fn probe_legacy_key(&self, key: &str) -> KeyringProbe {
        self.probe_legacy_key_keyring(key)
    }

    #[cfg(feature = "system-keyring")]
    fn probe_legacy_key_keyring(&self, key: &str) -> KeyringProbe {
        match keyring_entry(&self.service, key) {
            Ok(entry) => match entry.get_password() {
                Ok(_) => KeyringProbe::Present,
                Err(keyring::Error::NoEntry) => KeyringProbe::ReachableButEmpty,
                Err(e) if is_keyring_availability_error(&e.to_string()) => {
                    KeyringProbe::Unreachable
                }
                Err(_) => KeyringProbe::ReachableButEmpty,
            },
            Err(e) if is_keyring_availability_error(&e.to_string()) => KeyringProbe::Unreachable,
            Err(_) => KeyringProbe::Unreachable,
        }
    }

    /// Load the secret for `key`. `Ok(None)` when there is no entry; `Err` only
    /// when the backend errored in a way that is not "missing".
    ///
    /// On first launch after an upgrade from the per-key DPK format, the blob
    /// will not exist yet. In that case the macOS path falls back to reading the
    /// old per-key DPK entry for `key` specifically, writes it into a new blob,
    /// and deletes the old item — a one-time migration per key. The same
    /// migration fires when the blob exists but the key is absent, covering
    /// partial-migration scenarios (e.g. identity migrated first, agents not yet).
    pub fn load(&self, key: &str) -> Result<Option<String>, String> {
        #[cfg(feature = "system-keyring")]
        {
            match self.load_blob() {
                Ok(Some(map)) => {
                    if let Some(value) = map.get(key) {
                        Ok(Some(value.clone()))
                    } else {
                        // Blob exists but key absent — attempt migration from old
                        // per-key entry. migrate_legacy_key writes the result into
                        // the blob if found, so subsequent loads hit the cache.
                        self.migrate_legacy_key(key)
                    }
                }
                Ok(None) => {
                    // No blob yet — attempt one-time migration from old per-key
                    // DPK entry (macOS) or return Ok(None) (other platforms).
                    self.migrate_legacy_key(key)
                }
                Err(e) => Err(e),
            }
        }
        #[cfg(not(feature = "system-keyring"))]
        {
            let _ = key;
            Err("system-keyring feature disabled".to_string())
        }
    }

    /// Read the secret for `key` without any legacy-migration side effects.
    ///
    /// Read the entire blob without any legacy-migration side effects.
    ///
    /// Returns the full key→value map when a blob exists, `Ok(None)` when no
    /// blob has been written yet, and `Err` only when the backend is
    /// unavailable. Never calls `migrate_legacy_key`.
    pub fn load_all_readonly(&self) -> Result<Option<HashMap<String, String>>, String> {
        #[cfg(feature = "system-keyring")]
        {
            self.load_blob()
        }
        #[cfg(not(feature = "system-keyring"))]
        {
            Err("system-keyring feature disabled".to_string())
        }
    }

    /// Insert all entries from `entries` into the blob in a single mutation.
    ///
    /// Entries that already exist in the blob are overwritten; entries not
    /// present in `entries` are left unchanged. If the resulting blob is
    /// identical to what is already stored, no keychain write occurs.
    pub fn store_all(&self, entries: &HashMap<String, String>) -> Result<(), String> {
        #[cfg(feature = "system-keyring")]
        {
            self.mutate_blob(|map| {
                for (k, v) in entries {
                    map.insert(k.clone(), v.clone());
                }
            })
        }
        #[cfg(not(feature = "system-keyring"))]
        {
            let _ = entries;
            Err("system-keyring feature disabled".to_string())
        }
    }

    /// On first launch after upgrading from the per-key DPK format, read the
    /// old DPK entry for `key`, write it into a new blob, and delete the old
    /// item. Returns `Ok(None)` when no old entry exists.
    ///
    /// Also handles a one-time migration from the DPK blob format written by
    /// #1267 (before the dev/release split was fixed). Anyone who ran main
    /// while #1267 was present has a DPK blob instead of per-key entries; this
    /// reads it, merges all keys into the legacy blob, and deletes the DPK blob.
    #[cfg(all(feature = "system-keyring", target_os = "macos"))]
    fn migrate_legacy_key(&self, key: &str) -> Result<Option<String>, String> {
        // One-time migration: check for a DPK blob (key = BLOB_KEY = "secrets")
        // written by #1267 before the dev/release split was fixed.
        match generic_password(dpk_opts(&self.service, BLOB_KEY)) {
            Ok(bytes) => {
                let json = String::from_utf8(bytes).map_err(|e| format!("dpk blob utf8: {e}"))?;
                let dpk_map = serde_json::from_str::<HashMap<String, String>>(&json)
                    .map_err(|e| format!("dpk blob json: {e}"))?;
                // Merge all keys from the DPK blob into the legacy blob.
                self.mutate_blob(|map| {
                    for (k, v) in &dpk_map {
                        map.entry(k.clone()).or_insert_with(|| v.clone());
                    }
                })?;
                // Best-effort delete the DPK blob.
                let _ = delete_generic_password_options(dpk_opts(&self.service, BLOB_KEY));
                return Ok(dpk_map.get(key).cloned());
            }
            Err(ref e) if is_not_found(e) => {
                // No DPK blob — fall through to per-key migration.
            }
            Err(ref e) if is_dpk_unavailable(e) => {
                // Unsigned dev build — DPK inaccessible, fall through.
            }
            Err(e) => return Err(format!("dpk blob read: {e}")),
        }

        // Try the old per-key DPK entry.
        match generic_password(dpk_opts(&self.service, key)) {
            Ok(bytes) => {
                let value = String::from_utf8(bytes).map_err(|e| format!("keyring utf8: {e}"))?;
                // Write into blob (creates the blob if it doesn't exist).
                self.store(key, &value)?;
                // Best-effort cleanup of the old per-key entry.
                let _ = delete_generic_password_options(dpk_opts(&self.service, key));
                Ok(Some(value))
            }
            Err(ref e) if is_not_found(e) => {
                // Also check the old keyring-crate entry (pre-#1264 installs).
                self.migrate_legacy_key_keyring(key)
            }
            Err(ref e) if is_dpk_unavailable(e) => {
                // Unsigned dev build — check old keyring-crate entry only.
                self.migrate_legacy_key_keyring(key)
            }
            Err(e) => Err(format!("keyring get: {e}")),
        }
    }

    #[cfg(all(feature = "system-keyring", not(target_os = "macos")))]
    fn migrate_legacy_key(&self, key: &str) -> Result<Option<String>, String> {
        // Non-macOS: no DPK, just check the old keyring-crate per-key entry.
        self.migrate_legacy_key_keyring(key)
    }

    /// Check the old per-key `keyring` crate entry (pre-#1264 format) and
    /// migrate it into the blob if found.
    #[cfg(feature = "system-keyring")]
    fn migrate_legacy_key_keyring(&self, key: &str) -> Result<Option<String>, String> {
        let entry = keyring_entry(&self.service, key).map_err(|e| format!("keyring entry: {e}"))?;
        match entry.get_password() {
            Ok(value) => {
                self.store(key, &value)?;
                let _ = entry.delete_credential();
                Ok(Some(value))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(format!("keyring get: {e}")),
        }
    }

    /// Verify that `key` holds `expected` by reading directly from the OS
    /// backend, bypassing the in-process cache. This is the key innovation for
    /// read-back verification: it proves the OS keyring round-trip, not just
    /// that the in-process cache was updated.
    ///
    /// Returns `Ok(true)` when the stored value matches `expected`, `Ok(false)`
    /// when the entry is absent or holds a different value, and `Err` when the
    /// backend is unavailable.
    pub fn verify_stored_raw(&self, key: &str, expected: &str) -> Result<bool, String> {
        #[cfg(feature = "system-keyring")]
        {
            let raw = self.read_blob_raw()?;
            match raw {
                None => Ok(false),
                Some(bytes) => {
                    let json = String::from_utf8(bytes).map_err(|e| format!("blob utf8: {e}"))?;
                    let map =
                        serde_json::from_str::<std::collections::HashMap<String, String>>(&json)
                            .map_err(|e| format!("blob json: {e}"))?;
                    Ok(map.get(key).is_some_and(|v| v == expected))
                }
            }
        }
        #[cfg(not(feature = "system-keyring"))]
        {
            let _ = (key, expected);
            Err("system-keyring feature disabled".to_string())
        }
    }

    /// Store `value` for `key`. Reports `Err` on availability failures — callers
    /// decide whether to fall back to file storage.
    pub fn store(&self, key: &str, value: &str) -> Result<(), String> {
        #[cfg(feature = "system-keyring")]
        {
            self.mutate_blob(|map| {
                map.insert(key.to_string(), value.to_string());
            })
        }
        #[cfg(not(feature = "system-keyring"))]
        {
            let _ = (key, value);
            Err("system-keyring feature disabled".to_string())
        }
    }

    /// Delete the entire keychain blob for this service, plus all legacy per-key
    /// entries that could resurrect an identity on next boot.
    ///
    /// Order of operations:
    /// 1. Read the blob to collect every key name (e.g. `identity`, agent keys).
    /// 2. Delete legacy per-key DPK entries for every key + the DPK blob itself.
    /// 3. Delete legacy per-key keyring entries for every key.
    /// 4. Delete the blob entry.
    /// 5. Clear the in-memory cache.
    ///
    /// This is the correct wipe path for sign-out: the old `delete_all` skipped
    /// step 1–3 so stale per-key entries could be re-imported on the next launch
    /// via `migrate_legacy_key`. This method prevents that resurrection.
    pub fn delete_all_with_legacy_cleanup(&self) -> Result<(), String> {
        #[cfg(feature = "system-keyring")]
        {
            let _lock = acquire_blob_lock(&self.service)?;

            // Step 1: read current blob keys (best-effort; no entry = empty set).
            let blob_keys: Vec<String> = match self.read_blob_raw() {
                Ok(Some(bytes)) => {
                    let json = String::from_utf8(bytes).unwrap_or_default();
                    serde_json::from_str::<std::collections::HashMap<String, String>>(&json)
                        .map(|m| m.into_keys().collect())
                        .unwrap_or_default()
                }
                _ => vec![],
            };

            // Always include "identity" even if the blob is empty or absent —
            // it may exist only as a legacy per-key entry.
            let mut all_keys = blob_keys;
            if !all_keys.contains(&"identity".to_string()) {
                all_keys.push("identity".to_string());
            }

            // Steps 2 & 3: delete legacy per-key entries for every key.
            for key in &all_keys {
                #[cfg(target_os = "macos")]
                {
                    match delete_generic_password_options(dpk_opts(&self.service, key)) {
                        Ok(()) => {}
                        Err(ref e) if is_not_found(e) => {}
                        Err(ref e) if is_dpk_unavailable(e) => {}
                        Err(e) => return Err(format!("dpk per-key delete {key}: {e}")),
                    }
                }
                {
                    let entry = keyring_entry(&self.service, key)
                        .map_err(|e| format!("keyring entry constructor {key}: {e}"))?;
                    match entry.delete_credential() {
                        Ok(()) | Err(keyring::Error::NoEntry) => {}
                        Err(e) if is_keyring_availability_error(&e.to_string()) => {
                            return Err(format!("keyring unavailable deleting {key}: {e}"));
                        }
                        Err(e) => {
                            return Err(format!("keyring per-key delete {key}: {e}"));
                        }
                    }
                }
            }
            // Step 2 (cont.): also delete the legacy DPK blob written by #1267.
            #[cfg(target_os = "macos")]
            {
                match delete_generic_password_options(dpk_opts(&self.service, BLOB_KEY)) {
                    Ok(()) => {}
                    Err(ref e) if is_not_found(e) => {}
                    Err(ref e) if is_dpk_unavailable(e) => {}
                    Err(e) => return Err(format!("dpk blob delete: {e}")),
                }
            }

            // Step 4: delete the main blob entry.
            {
                let entry = keyring_entry(&self.service, BLOB_KEY)
                    .map_err(|e| format!("keyring entry constructor blob: {e}"))?;
                match entry.delete_credential() {
                    Ok(()) | Err(keyring::Error::NoEntry) => {}
                    Err(e) if is_keyring_availability_error(&e.to_string()) => {
                        return Err(format!("keyring unavailable: {e}"));
                    }
                    Err(e) => {
                        return Err(format!("keyring blob delete: {e}"));
                    }
                }
            }

            // Step 5: clear the in-memory cache.
            let mut guard = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            *guard = None;
            Ok(())
        }
        #[cfg(not(feature = "system-keyring"))]
        {
            Ok(()) // No-op: no keyring, nothing to delete.
        }
    }

    /// Verify no identity-bearing keychain entry survives in any shape
    /// that `load("identity")` → `migrate_legacy_key` can consume:
    /// main blob, DPK blob (`BLOB_KEY`), and per-key `"identity"`.
    ///
    /// Returns `true` when all three shapes are absent (or inaccessible in an
    /// expected way), `false` when any entry is found or the keychain is
    /// unavailable (fail-closed).
    pub fn verify_fully_wiped(&self) -> bool {
        #[cfg(feature = "system-keyring")]
        {
            // 1. Main blob must be absent.
            match self.read_blob_raw() {
                Ok(None) => {}
                Ok(Some(_)) => return false,
                Err(_) => return false,
            }
            // 2. Per-key "identity" via legacy keyring must be absent.
            match keyring_entry(&self.service, "identity") {
                Ok(entry) => match entry.get_password() {
                    Err(keyring::Error::NoEntry) => {}
                    Ok(_) => return false,
                    // Any other error (availability, unknown, transient) → fail closed.
                    // Only explicit NoEntry is proof of absence.
                    Err(_) => return false,
                },
                // Constructor failure → cannot verify → fail closed.
                Err(_) => return false,
            }
            // 3. DPK blob (macOS only).
            #[cfg(target_os = "macos")]
            {
                match generic_password(dpk_opts(&self.service, BLOB_KEY)) {
                    Err(ref e) if is_not_found(e) => {}
                    // dpk-unavailable is symmetric with load(): if load() can't
                    // consume DPK in this state, a surviving entry is harmless.
                    Err(ref e) if is_dpk_unavailable(e) => {}
                    Ok(_) => return false,
                    // Any other error → fail closed (not proof of absence).
                    Err(_) => return false,
                }
                // 4. Per-key DPK "identity" (macOS only).
                match generic_password(dpk_opts(&self.service, "identity")) {
                    Err(ref e) if is_not_found(e) => {}
                    // dpk-unavailable: symmetric with load() — if load() can't
                    // read DPK, a surviving entry can't resurrect identity.
                    Err(ref e) if is_dpk_unavailable(e) => {}
                    Ok(_) => return false,
                    // Any other error → fail closed.
                    Err(_) => return false,
                }
            }
            true
        }
        #[cfg(not(feature = "system-keyring"))]
        {
            true // No keyring = nothing to verify.
        }
    }

    /// Delete the secret for `key`. A missing entry is not an error.
    pub fn delete(&self, key: &str) -> Result<(), String> {
        #[cfg(feature = "system-keyring")]
        {
            self.mutate_blob(|map| {
                map.remove(key);
            })?;
            // Best-effort: also delete any old per-key entry for this key to
            // prevent resurrection on the next probe/load (migration path).
            #[cfg(target_os = "macos")]
            let _ = delete_generic_password_options(dpk_opts(&self.service, key));
            if let Ok(entry) = keyring_entry(&self.service, key) {
                let _ = entry.delete_credential();
            }
            Ok(())
        }
        #[cfg(not(feature = "system-keyring"))]
        {
            let _ = key;
            Err("system-keyring feature disabled".to_string())
        }
    }
}

/// Keep the existing Tauri compatibility resolver on the shared store type.
///
/// The implementation lives beside [`SecretStore`] so downstream crates only
/// consume the trait; this avoids an orphan impl when the Tauri module
/// re-exports the host-neutral type. Every operation delegates to the same
/// legacy backend methods and retains its existing migration/env policy.
impl colony_identity_kernel::IdentityKeyStore for SecretStore {
    fn probe(&self, name: &str) -> KeyringProbe {
        SecretStore::probe(self, name)
    }

    fn load(&self, name: &str) -> Result<Option<String>, String> {
        SecretStore::load(self, name)
    }

    fn store(&self, name: &str, value: &str) -> Result<(), String> {
        SecretStore::store(self, name, value)
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        SecretStore::delete(self, name)
    }

    fn verify_stored(&self, key: &str, expected: &str) -> Result<bool, String> {
        SecretStore::verify_stored_raw(self, key, expected)
    }
}

/// Whether this process was explicitly asked to initialize an identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentityMode {
    /// A diagnostic/health launch that must not initialize an identity.
    HealthOnly,
    /// An explicitly authorized profile launch that may initialize identity.
    ExplicitIdentity,
}

/// Provenance for the reset flag carried into the metadata projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetProvenance {
    /// No reset was requested for this launch.
    NotAttemptedFresh,
    /// A reset completed with a verified outcome.
    VerifiedSuccess,
    /// A reset was attempted and failed with a durable failure state.
    VerifiedFailure,
    /// The caller cannot prove the reset outcome yet.
    Unknown,
}

/// Manifest namespace values supplied by a trusted main/packaging boundary.
///
/// This type intentionally contains no renderer or environment input. The
/// constructor is useful for synthetic fixtures; production callers should
/// build it only from the checked-in flavor manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrustedProfileManifest {
    profile_id: String,
    flavor: String,
    platform: String,
    keyring_service: String,
}

impl TrustedProfileManifest {
    /// Construct a manifest fixture or a value decoded from a trusted static
    /// manifest. Runtime untrusted payloads must not call this directly.
    pub fn new(
        profile_id: impl Into<String>,
        flavor: impl Into<String>,
        platform: impl Into<String>,
        keyring_service: impl Into<String>,
    ) -> Self {
        Self {
            profile_id: profile_id.into(),
            flavor: flavor.into(),
            platform: platform.into(),
            keyring_service: keyring_service.into(),
        }
    }
}

/// Errors raised before a profile can reach the keyring boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DescriptorError {
    InvalidMode,
    InvalidProfile,
    InvalidFlavor,
    InvalidPlatform,
    InvalidService,
    InvalidUserDataRoot,
    SymlinkEscape,
    Filesystem(String),
}

impl std::fmt::Display for DescriptorError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidMode => formatter.write_str("identity mode is not explicit"),
            Self::InvalidProfile => formatter.write_str("invalid profile namespace"),
            Self::InvalidFlavor => formatter.write_str("invalid build flavor"),
            Self::InvalidPlatform => formatter.write_str("invalid host platform"),
            Self::InvalidService => formatter.write_str("invalid keyring service namespace"),
            Self::InvalidUserDataRoot => formatter.write_str("invalid user-data root"),
            Self::SymlinkEscape => {
                formatter.write_str("profile path symlink escapes user-data root")
            }
            Self::Filesystem(error) => formatter.write_str(error),
        }
    }
}

impl std::error::Error for DescriptorError {}

/// A validated, main-owned identity launch descriptor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityLaunchDescriptor {
    profile_id: String,
    flavor: String,
    platform: String,
    user_data_root: PathBuf,
    keyring_service: String,
    identity_mode: IdentityMode,
    shared_identity: bool,
    reset_provenance: ResetProvenance,
}

impl IdentityLaunchDescriptor {
    /// Validate manifest-derived namespace values and derive all profile paths.
    ///
    /// The root is canonicalized and existing identity/marker symlinks are
    /// rejected. No identity initialization or keyring access occurs here.
    pub fn from_trusted_manifest(
        manifest: &TrustedProfileManifest,
        user_data_root: &Path,
        identity_mode: IdentityMode,
        shared_identity: bool,
        reset_provenance: ResetProvenance,
    ) -> Result<Self, DescriptorError> {
        if manifest.profile_id.is_empty()
            || manifest.profile_id.len() > 96
            || !safe_namespace_component(&manifest.profile_id)
        {
            return Err(DescriptorError::InvalidProfile);
        }
        if !matches!(manifest.flavor.as_str(), "normal" | "instrumented" | "test")
            || !safe_namespace_component(&manifest.flavor)
        {
            return Err(DescriptorError::InvalidFlavor);
        }
        if identity_mode != IdentityMode::ExplicitIdentity {
            return Err(DescriptorError::InvalidMode);
        }
        if shared_identity {
            return Err(DescriptorError::InvalidMode);
        }
        if !matches!(manifest.platform.as_str(), "macos" | "windows" | "linux") {
            return Err(DescriptorError::InvalidPlatform);
        }
        if manifest.keyring_service.is_empty()
            || manifest.keyring_service.len() > 128
            || !safe_service_name(&manifest.keyring_service)
            || matches!(
                manifest.keyring_service.as_str(),
                "signal-story-admin" | "signal-story-admin-dev"
            )
        {
            return Err(DescriptorError::InvalidService);
        }
        validate_user_data_root_path(user_data_root)?;
        std::fs::create_dir_all(user_data_root).map_err(|error| {
            DescriptorError::Filesystem(format!("create user-data root: {error}"))
        })?;
        // Re-check after creation: a previously missing component must not
        // have become a symlink between validation and the first write.
        validate_user_data_root_path(user_data_root)?;
        let canonical_root = std::fs::canonicalize(user_data_root).map_err(|error| {
            DescriptorError::Filesystem(format!("canonicalize user-data root: {error}"))
        })?;
        let descriptor = Self {
            profile_id: manifest.profile_id.clone(),
            flavor: manifest.flavor.clone(),
            platform: manifest.platform.clone(),
            user_data_root: canonical_root,
            keyring_service: manifest.keyring_service.clone(),
            identity_mode,
            shared_identity,
            reset_provenance,
        };
        descriptor.validate_storage_targets()?;
        Ok(descriptor)
    }

    /// Return the collision-checked profile namespace.
    pub fn profile_id(&self) -> &str {
        &self.profile_id
    }

    /// Return the trusted build flavor bound to this profile.
    pub fn flavor(&self) -> &str {
        &self.flavor
    }

    /// Return the target platform bound to this profile.
    pub fn platform(&self) -> &str {
        &self.platform
    }

    /// Return the canonical profile data root.
    pub fn user_data_root(&self) -> &Path {
        &self.user_data_root
    }

    /// Return the manifest-derived OS keyring service namespace.
    pub fn keyring_service(&self) -> &str {
        &self.keyring_service
    }

    /// Return the launch mode validated for this descriptor.
    pub fn identity_mode(&self) -> IdentityMode {
        self.identity_mode
    }

    /// Return whether this descriptor was marked as shared identity.
    pub fn shared_identity(&self) -> bool {
        self.shared_identity
    }

    /// Return reset provenance without treating an unknown outcome as success.
    pub fn reset_provenance(&self) -> ResetProvenance {
        self.reset_provenance
    }

    /// Return the profile-local 0600 file fallback path.
    pub fn identity_file_path(&self) -> PathBuf {
        self.user_data_root.join(IDENTITY_FILE_NAME)
    }

    /// Return the profile-local migration marker path.
    pub fn migration_marker_path(&self) -> PathBuf {
        self.user_data_root
            .join(colony_identity_kernel::migration_marker_name(
                &self.keyring_service,
                MIGRATION_MARKER_NAME,
            ))
    }

    /// Return the kernel scope carrying only this descriptor's paths/service.
    pub fn profile_scope(&self) -> colony_identity_kernel::ProfileScope {
        colony_identity_kernel::ProfileScope::new(
            self.user_data_root.clone(),
            self.identity_file_path(),
            self.keyring_service.clone(),
            colony_identity_kernel::migration_marker_name(
                &self.keyring_service,
                MIGRATION_MARKER_NAME,
            ),
        )
    }

    /// Revalidate the trusted root and the two derived local targets directly
    /// before a headless initialization may use them.
    fn validate_storage_targets(&self) -> Result<(), DescriptorError> {
        validate_user_data_root_path(&self.user_data_root)?;
        let canonical_root = std::fs::canonicalize(&self.user_data_root).map_err(|error| {
            DescriptorError::Filesystem(format!("canonicalize user-data root: {error}"))
        })?;
        if canonical_root != self.user_data_root {
            return Err(DescriptorError::SymlinkEscape);
        }
        for path in [self.identity_file_path(), self.migration_marker_path()] {
            if let Ok(metadata) = std::fs::symlink_metadata(&path) {
                if metadata.file_type().is_symlink() {
                    return Err(DescriptorError::SymlinkEscape);
                }
                let parent = path.parent().ok_or(DescriptorError::InvalidUserDataRoot)?;
                let canonical_parent = std::fs::canonicalize(parent).map_err(|error| {
                    DescriptorError::Filesystem(format!("canonicalize profile target: {error}"))
                })?;
                if canonical_parent != self.user_data_root {
                    return Err(DescriptorError::SymlinkEscape);
                }
            }
        }
        Ok(())
    }
}

fn validate_user_data_root_path(path: &Path) -> Result<(), DescriptorError> {
    if !path.is_absolute()
        || path
            .components()
            .any(|component| component == std::path::Component::ParentDir)
    {
        return Err(DescriptorError::InvalidUserDataRoot);
    }

    let mut prefix = PathBuf::new();
    for component in path.components() {
        prefix.push(component.as_os_str());
        // A Windows drive prefix (`C:`) is not itself a filesystem path;
        // inspect only complete components after the root/UNC prefix is in
        // place. Unix root and Windows volume roots are trusted anchors.
        if !matches!(
            component,
            std::path::Component::Normal(_) | std::path::Component::CurDir
        ) {
            continue;
        }
        match std::fs::symlink_metadata(&prefix) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let canonical = std::fs::canonicalize(&prefix).map_err(|error| {
                    DescriptorError::Filesystem(format!("canonicalize user-data parent: {error}"))
                })?;
                if !is_allowed_os_alias(&prefix, &canonical) {
                    return Err(DescriptorError::SymlinkEscape);
                }
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => {
                return Err(DescriptorError::Filesystem(format!(
                    "inspect user-data parent: {error}"
                )))
            }
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn is_allowed_os_alias(path: &Path, canonical: &Path) -> bool {
    [
        (Path::new("/var"), Path::new("/private/var")),
        (Path::new("/tmp"), Path::new("/private/tmp")),
        (Path::new("/etc"), Path::new("/private/etc")),
    ]
    .into_iter()
    .any(|(alias, target)| path == alias && canonical == target)
}

#[cfg(not(target_os = "macos"))]
fn is_allowed_os_alias(_path: &Path, _canonical: &Path) -> bool {
    false
}

fn safe_namespace_component(value: &str) -> bool {
    value
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-'))
        && !value.contains("..")
}

fn safe_service_name(value: &str) -> bool {
    safe_namespace_component(value) && !value.contains('/') && !value.contains('\\')
}

/// Fixed-operation errors for the headless identity store. Variants contain
/// no backend payload or secret material and are safe to cross a redacted
/// diagnostic boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadlessStoreError {
    /// The descriptor was not an explicit, isolated identity mode.
    InvalidMode,
    /// The trusted profile root or a derived local target no longer passes
    /// confinement checks immediately before use.
    InvalidProfilePath,
    /// The serialized secret is not a supported Nostr secret.
    InvalidSecret,
    /// The fixed identity entry is absent.
    Missing,
    /// The backend is not reachable for this operation.
    Unreachable,
    /// The backend is locked for this operation.
    Locked,
    /// A pre-existing blob failed strict decoding.
    CorruptCurrentBlob,
    /// Direct read-back returned a different identity.
    ReadbackMismatch,
    /// The backend rejected an identity write.
    BackendWrite,
    /// The backend rejected an identity delete.
    BackendDelete,
}

impl std::fmt::Display for HeadlessStoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidMode => "identity_mode_not_explicit",
            Self::InvalidProfilePath => "identity_profile_path_invalid",
            Self::InvalidSecret => "identity_secret_invalid",
            Self::Missing => "identity_missing",
            Self::Unreachable => "identity_store_unreachable",
            Self::Locked => "identity_store_locked",
            Self::CorruptCurrentBlob => "identity_blob_corrupt",
            Self::ReadbackMismatch => "identity_readback_mismatch",
            Self::BackendWrite => "identity_store_write_failed",
            Self::BackendDelete => "identity_store_delete_failed",
        })
    }
}

impl std::error::Error for HeadlessStoreError {}

fn map_backend_error(error: &str, delete: bool) -> HeadlessStoreError {
    #[cfg(feature = "system-keyring")]
    if is_keyring_locked_error(error) {
        HeadlessStoreError::Locked
    } else if is_keyring_availability_error(error) {
        HeadlessStoreError::Unreachable
    } else if delete {
        HeadlessStoreError::BackendDelete
    } else {
        HeadlessStoreError::BackendWrite
    }
    #[cfg(not(feature = "system-keyring"))]
    {
        let _ = (error, delete);
        HeadlessStoreError::Unreachable
    }
}

fn classify_headless_readback_error(error: &str) -> HeadlessReadback {
    #[cfg(feature = "system-keyring")]
    if is_keyring_locked_error(error) {
        HeadlessReadback::Locked
    } else {
        HeadlessReadback::Unreachable
    }
    #[cfg(not(feature = "system-keyring"))]
    {
        let _ = error;
        HeadlessReadback::Unreachable
    }
}

#[cfg(feature = "diagnostic")]
fn diagnostic_probe_for_error(error: HeadlessStoreError) -> DiagnosticProbe {
    match error {
        HeadlessStoreError::Locked => DiagnosticProbe::Locked,
        HeadlessStoreError::Unreachable => DiagnosticProbe::Unavailable,
        HeadlessStoreError::CorruptCurrentBlob => DiagnosticProbe::Corrupt,
        _ => DiagnosticProbe::Error,
    }
}

#[cfg(feature = "diagnostic")]
fn diagnostic_readback_for_outcome(outcome: HeadlessReadback) -> DiagnosticReadback {
    match outcome {
        HeadlessReadback::Exact => DiagnosticReadback::Exact,
        HeadlessReadback::Missing => DiagnosticReadback::Missing,
        HeadlessReadback::Mismatch => DiagnosticReadback::Mismatch,
        HeadlessReadback::CorruptCurrentBlob => DiagnosticReadback::Corrupt,
        HeadlessReadback::Unreachable => DiagnosticReadback::Unavailable,
        HeadlessReadback::Locked => DiagnosticReadback::Locked,
    }
}

#[cfg(feature = "diagnostic")]
fn diagnostic_readback_for_error(error: HeadlessStoreError) -> DiagnosticReadback {
    match error {
        HeadlessStoreError::Locked => DiagnosticReadback::Locked,
        HeadlessStoreError::Unreachable => DiagnosticReadback::Unavailable,
        HeadlessStoreError::CorruptCurrentBlob => DiagnosticReadback::Corrupt,
        _ => DiagnosticReadback::Error,
    }
}

#[cfg(feature = "system-keyring")]
fn is_keyring_locked_error(error_str: &str) -> bool {
    let lower = error_str.to_lowercase();
    lower.contains("locked")
        || lower.contains("interaction not allowed")
        || lower.contains("user interaction is not allowed")
}

fn decode_headless_blob(raw: &[u8]) -> Result<HashMap<String, String>, HeadlessStoreError> {
    let value = serde_json::from_slice::<serde_json::Value>(raw)
        .map_err(|_| HeadlessStoreError::CorruptCurrentBlob)?;
    let object = value
        .as_object()
        .ok_or(HeadlessStoreError::CorruptCurrentBlob)?;
    if let Some(version) = object.get("version") {
        let known_version = version.as_u64() == Some(1) || version.as_str() == Some("1");
        if !known_version {
            return Err(HeadlessStoreError::CorruptCurrentBlob);
        }
    }
    let mut map = HashMap::with_capacity(object.len());
    for (key, value) in object {
        if key == "version" {
            continue;
        }
        let value = value
            .as_str()
            .ok_or(HeadlessStoreError::CorruptCurrentBlob)?;
        map.insert(key.clone(), value.to_string());
    }
    if let Some(secret) = map.get(colony_identity_kernel::IDENTITY_KEY_NAME) {
        Keys::parse(secret.trim()).map_err(|_| HeadlessStoreError::CorruptCurrentBlob)?;
    }
    Ok(map)
}

fn encode_headless_blob(map: &HashMap<String, String>) -> Result<Vec<u8>, HeadlessStoreError> {
    serde_json::to_vec(map).map_err(|_| HeadlessStoreError::BackendWrite)
}

fn compare_headless_identity(map: &HashMap<String, String>, expected: &str) -> HeadlessReadback {
    let expected_keys = match Keys::parse(expected.trim()) {
        Ok(keys) => keys,
        Err(_) => return HeadlessReadback::Mismatch,
    };
    let Some(actual) = map.get(colony_identity_kernel::IDENTITY_KEY_NAME) else {
        return HeadlessReadback::Missing;
    };
    let actual_keys = match Keys::parse(actual.trim()) {
        Ok(keys) => keys,
        Err(_) => return HeadlessReadback::CorruptCurrentBlob,
    };
    if actual_keys.public_key() == expected_keys.public_key()
        && actual_keys.secret_key().as_secret_bytes()
            == expected_keys.secret_key().as_secret_bytes()
    {
        HeadlessReadback::Exact
    } else {
        HeadlessReadback::Mismatch
    }
}

impl SecretStore {
    fn read_headless_blob_direct(
        &self,
    ) -> Result<Option<HashMap<String, String>>, HeadlessStoreError> {
        #[cfg(test)]
        if let Some(backend) = self.test_backend.as_deref() {
            let raw = backend
                .read()
                .map_err(|error| map_backend_error(&error, false))?;
            return raw.as_deref().map(decode_headless_blob).transpose();
        }

        #[cfg(feature = "system-keyring")]
        {
            let raw = self
                .read_blob_raw()
                .map_err(|error| map_backend_error(&error, false))?;
            return raw.as_deref().map(decode_headless_blob).transpose();
        }
        #[cfg(not(feature = "system-keyring"))]
        {
            Err(HeadlessStoreError::Unreachable)
        }
    }

    /// Store the fixed identity and perform the raw read-back while retaining
    /// the service-scoped lock for the entire operation. This prevents a
    /// second process from replacing K1 between the write and verification.
    fn mutate_headless_identity_and_verify(
        &self,
        value: &str,
    ) -> Result<HeadlessReadback, HeadlessStoreError> {
        #[cfg(test)]
        if let Some(backend) = self.test_backend.as_deref() {
            #[cfg(feature = "system-keyring")]
            let _lock = acquire_blob_lock(&self.service)
                .map_err(|error| map_backend_error(&error, false))?;
            let current = match backend
                .read()
                .map_err(|error| map_backend_error(&error, false))?
            {
                None => HashMap::new(),
                Some(raw) => decode_headless_blob(&raw)?,
            };
            let mut next = current.clone();
            next.insert(
                colony_identity_kernel::IDENTITY_KEY_NAME.to_string(),
                value.to_string(),
            );
            if next != current {
                let json = encode_headless_blob(&next)?;
                backend
                    .write(&json)
                    .map_err(|error| map_backend_error(&error, false))?;
                let mut guard = self
                    .cache
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                *guard = Some(next);
            }
            let readback = match backend.read() {
                Ok(raw) => raw,
                Err(error) => return Ok(classify_headless_readback_error(&error)),
            };
            let map = match readback.as_deref().map(decode_headless_blob).transpose() {
                Ok(map) => map,
                Err(HeadlessStoreError::CorruptCurrentBlob) => {
                    return Ok(HeadlessReadback::CorruptCurrentBlob)
                }
                Err(error) => return Err(error),
            };
            return Ok(match map {
                None => HeadlessReadback::Missing,
                Some(map) => compare_headless_identity(&map, value),
            });
        }

        #[cfg(feature = "system-keyring")]
        {
            let _lock = match acquire_blob_lock(&self.service) {
                Ok(lock) => lock,
                Err(error) => {
                    #[cfg(feature = "diagnostic")]
                    self.record_failure(DiagnosticFailure::PrewriteRead);
                    return Err(map_backend_error(&error, false));
                }
            };
            let current = match self.read_blob_raw() {
                Err(error) => {
                    #[cfg(feature = "diagnostic")]
                    self.record_failure(DiagnosticFailure::PrewriteRead);
                    return Err(map_backend_error(&error, false));
                }
                Ok(raw) => match raw {
                    None => HashMap::new(),
                    Some(raw) => match decode_headless_blob(&raw) {
                        Ok(map) => map,
                        Err(error) => {
                            #[cfg(feature = "diagnostic")]
                            self.record_failure(DiagnosticFailure::PrewriteRead);
                            return Err(error);
                        }
                    },
                },
            };
            let mut next = current.clone();
            next.insert(
                colony_identity_kernel::IDENTITY_KEY_NAME.to_string(),
                value.to_string(),
            );
            if next != current {
                let json = match encode_headless_blob(&next) {
                    Ok(json) => json,
                    Err(error) => {
                        #[cfg(feature = "diagnostic")]
                        {
                            self.record_write(DiagnosticWrite::Error);
                            self.record_failure(DiagnosticFailure::Write);
                        }
                        return Err(error);
                    }
                };
                if let Err(error) = self.write_blob_raw(&json) {
                    #[cfg(feature = "diagnostic")]
                    {
                        self.record_write(DiagnosticWrite::Error);
                        self.record_failure(DiagnosticFailure::Write);
                    }
                    return Err(map_backend_error(&error, false));
                }
                #[cfg(feature = "diagnostic")]
                self.record_write(DiagnosticWrite::Ok);
                let mut guard = self
                    .cache
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                *guard = Some(next);
            } else {
                #[cfg(feature = "diagnostic")]
                self.record_write(DiagnosticWrite::Ok);
            }

            let readback = match self.read_blob_raw() {
                Ok(raw) => raw,
                Err(error) => {
                    let outcome = classify_headless_readback_error(&error);
                    #[cfg(feature = "diagnostic")]
                    {
                        self.record_readback(diagnostic_readback_for_outcome(outcome));
                        self.record_failure(DiagnosticFailure::Readback);
                    }
                    return Ok(outcome);
                }
            };
            let map = match readback.as_deref().map(decode_headless_blob).transpose() {
                Ok(map) => map,
                Err(HeadlessStoreError::CorruptCurrentBlob) => {
                    #[cfg(feature = "diagnostic")]
                    {
                        self.record_readback(DiagnosticReadback::Corrupt);
                        self.record_failure(DiagnosticFailure::Readback);
                    }
                    return Ok(HeadlessReadback::CorruptCurrentBlob);
                }
                Err(error) => {
                    #[cfg(feature = "diagnostic")]
                    {
                        self.record_readback(diagnostic_readback_for_error(error));
                        self.record_failure(DiagnosticFailure::Readback);
                    }
                    return Err(error);
                }
            };
            let outcome = match map {
                None => HeadlessReadback::Missing,
                Some(map) => compare_headless_identity(&map, value),
            };
            #[cfg(feature = "diagnostic")]
            {
                self.record_readback(diagnostic_readback_for_outcome(outcome));
                if outcome != HeadlessReadback::Exact {
                    self.record_failure(DiagnosticFailure::Readback);
                }
            }
            Ok(outcome)
        }
        #[cfg(not(feature = "system-keyring"))]
        {
            let _ = value;
            Err(HeadlessStoreError::Unreachable)
        }
    }

    fn mutate_headless_identity(&self, value: Option<&str>) -> Result<(), HeadlessStoreError> {
        #[cfg(test)]
        if let Some(backend) = self.test_backend.as_deref() {
            #[cfg(feature = "system-keyring")]
            let _lock = acquire_blob_lock(&self.service)
                .map_err(|error| map_backend_error(&error, value.is_none()))?;
            let current = match backend
                .read()
                .map_err(|error| map_backend_error(&error, false))?
            {
                None => HashMap::new(),
                Some(raw) => match decode_headless_blob(&raw) {
                    Ok(map) => map,
                    Err(HeadlessStoreError::CorruptCurrentBlob) if value.is_none() => {
                        backend
                            .delete()
                            .map_err(|error| map_backend_error(&error, true))?;
                        return Ok(());
                    }
                    Err(error) => return Err(error),
                },
            };
            let mut next = current.clone();
            match value {
                Some(secret) => {
                    next.insert(
                        colony_identity_kernel::IDENTITY_KEY_NAME.to_string(),
                        secret.to_string(),
                    );
                }
                None => {
                    next.remove(colony_identity_kernel::IDENTITY_KEY_NAME);
                }
            }
            if next == current {
                return Ok(());
            }
            let json = encode_headless_blob(&next)?;
            return backend
                .write(&json)
                .map_err(|error| map_backend_error(&error, value.is_none()));
        }

        #[cfg(feature = "system-keyring")]
        {
            let _lock = acquire_blob_lock(&self.service)
                .map_err(|error| map_backend_error(&error, value.is_none()))?;
            let current = match self
                .read_blob_raw()
                .map_err(|error| map_backend_error(&error, false))?
            {
                None => HashMap::new(),
                Some(raw) => match decode_headless_blob(&raw) {
                    Ok(map) => map,
                    Err(HeadlessStoreError::CorruptCurrentBlob) if value.is_none() => {
                        self.delete_headless_blob_locked()?;
                        return Ok(());
                    }
                    Err(error) => return Err(error),
                },
            };
            let mut next = current.clone();
            match value {
                Some(secret) => {
                    next.insert(
                        colony_identity_kernel::IDENTITY_KEY_NAME.to_string(),
                        secret.to_string(),
                    );
                }
                None => {
                    next.remove(colony_identity_kernel::IDENTITY_KEY_NAME);
                }
            }
            if next == current {
                return Ok(());
            }
            let json = encode_headless_blob(&next)?;
            self.write_blob_raw(&json)
                .map_err(|error| map_backend_error(&error, value.is_none()))
        }
        #[cfg(not(feature = "system-keyring"))]
        {
            let _ = value;
            Err(HeadlessStoreError::Unreachable)
        }
    }

    #[cfg(any(feature = "system-keyring", test))]
    fn delete_headless_blob_locked(&self) -> Result<(), HeadlessStoreError> {
        #[cfg(test)]
        if let Some(backend) = self.test_backend.as_deref() {
            return backend
                .delete()
                .map_err(|error| map_backend_error(&error, true));
        }

        #[cfg(feature = "system-keyring")]
        {
            let entry = keyring_entry(&self.service, BLOB_KEY)
                .map_err(|error| map_backend_error(&format!("keyring entry: {error}"), true))?;
            match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(error) => Err(map_backend_error(&format!("keyring delete: {error}"), true)),
            }
        }
        #[cfg(not(feature = "system-keyring"))]
        {
            Err(HeadlessStoreError::Unreachable)
        }
    }
}

/// Strict identity-only facade over the shared platform blob backend.
pub struct HeadlessIdentityStore {
    descriptor: IdentityLaunchDescriptor,
    store: SecretStore,
    /// A strict identity-only cache; it never stores the legacy blob map.
    identity_cache: Mutex<Option<Option<String>>>,
    #[cfg(test)]
    marker_write_failure: bool,
}

impl HeadlessIdentityStore {
    /// Bind one store/cache/lock namespace to a validated explicit profile.
    pub fn from_descriptor(
        descriptor: IdentityLaunchDescriptor,
    ) -> Result<Self, HeadlessStoreError> {
        if descriptor.identity_mode() != IdentityMode::ExplicitIdentity
            || descriptor.shared_identity()
        {
            return Err(HeadlessStoreError::InvalidMode);
        }
        descriptor
            .validate_storage_targets()
            .map_err(|_| HeadlessStoreError::InvalidProfilePath)?;
        Ok(Self {
            store: SecretStore::keyring(descriptor.keyring_service().to_string()),
            descriptor,
            identity_cache: Mutex::new(None),
            #[cfg(test)]
            marker_write_failure: false,
        })
    }

    #[cfg(test)]
    fn with_test_backend(
        descriptor: IdentityLaunchDescriptor,
        backend: Arc<dyn TestRawBlobBackend>,
    ) -> Result<Self, HeadlessStoreError> {
        Self::with_test_backend_options(descriptor, backend, false)
    }

    #[cfg(test)]
    fn with_test_backend_and_marker_failure(
        descriptor: IdentityLaunchDescriptor,
        backend: Arc<dyn TestRawBlobBackend>,
    ) -> Result<Self, HeadlessStoreError> {
        Self::with_test_backend_options(descriptor, backend, true)
    }

    #[cfg(test)]
    fn with_test_backend_options(
        descriptor: IdentityLaunchDescriptor,
        backend: Arc<dyn TestRawBlobBackend>,
        marker_write_failure: bool,
    ) -> Result<Self, HeadlessStoreError> {
        if descriptor.identity_mode() != IdentityMode::ExplicitIdentity
            || descriptor.shared_identity()
        {
            return Err(HeadlessStoreError::InvalidMode);
        }
        descriptor
            .validate_storage_targets()
            .map_err(|_| HeadlessStoreError::InvalidProfilePath)?;
        Ok(Self {
            store: SecretStore::with_test_backend(descriptor.keyring_service(), backend),
            descriptor,
            identity_cache: Mutex::new(None),
            marker_write_failure,
        })
    }

    /// Return the validated launch descriptor.
    pub fn descriptor(&self) -> &IdentityLaunchDescriptor {
        &self.descriptor
    }

    /// Return the kernel scope bound to this profile.
    pub fn profile_scope(&self) -> colony_identity_kernel::ProfileScope {
        self.descriptor.profile_scope()
    }

    fn load_identity_direct(&self) -> Result<Option<String>, HeadlessStoreError> {
        Ok(self
            .store
            .read_headless_blob_direct()?
            .and_then(|map| map.get(colony_identity_kernel::IDENTITY_KEY_NAME).cloned()))
    }

    fn store_identity_and_verify_direct(
        &self,
        value: &str,
    ) -> Result<HeadlessReadback, HeadlessStoreError> {
        self.store.mutate_headless_identity_and_verify(value)
    }

    fn verify_identity_direct(&self, expected: &str) -> HeadlessReadback {
        let map = match self.store.read_headless_blob_direct() {
            Ok(Some(map)) => map,
            Ok(None) => return HeadlessReadback::Missing,
            Err(HeadlessStoreError::CorruptCurrentBlob) => {
                return HeadlessReadback::CorruptCurrentBlob
            }
            Err(HeadlessStoreError::Locked) => return HeadlessReadback::Locked,
            Err(HeadlessStoreError::Unreachable) => return HeadlessReadback::Unreachable,
            Err(_) => return HeadlessReadback::Unreachable,
        };
        compare_headless_identity(&map, expected)
    }

    fn delete_identity_direct(&self) -> Result<(), HeadlessStoreError> {
        self.store.mutate_headless_identity(None)
    }

    fn load_identity_cached(&self) -> Result<Option<String>, HeadlessStoreError> {
        {
            let guard = self
                .identity_cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(value) = guard.as_ref() {
                return Ok(value.clone());
            }
        }
        let value = self.load_identity_direct()?;
        let mut guard = self
            .identity_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.is_none() {
            *guard = Some(value.clone());
        }
        Ok(value)
    }

    fn clear_identity_cache(&self) {
        let mut guard = self
            .identity_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = None;
    }

    fn set_identity_cache(&self, value: Option<String>) {
        let mut guard = self
            .identity_cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = Some(value);
    }

    /// Probe the fixed identity operation without exposing the backing blob.
    pub fn probe_identity(&self) -> HeadlessProbe {
        let result = self.load_identity_cached();
        #[cfg(feature = "diagnostic")]
        {
            let diagnostic_probe = match &result {
                Ok(Some(_)) => DiagnosticProbe::Present,
                Ok(None) => DiagnosticProbe::Missing,
                Err(error) => diagnostic_probe_for_error(*error),
            };
            self.store.record_probe(diagnostic_probe);
            if result.is_err() {
                self.store.record_failure(DiagnosticFailure::Probe);
            }
        }
        match result {
            Ok(Some(_)) => HeadlessProbe::Present,
            Ok(None) => HeadlessProbe::Missing,
            Err(HeadlessStoreError::CorruptCurrentBlob) => HeadlessProbe::CorruptCurrentBlob,
            Err(HeadlessStoreError::Locked) => HeadlessProbe::Locked,
            Err(HeadlessStoreError::Unreachable) => HeadlessProbe::Unreachable,
            Err(_) => HeadlessProbe::Unreachable,
        }
    }

    /// Load only the fixed identity field through the profile cache.
    pub fn load_identity(&self) -> Result<Option<String>, HeadlessStoreError> {
        self.load_identity_cached()
    }

    /// Store one validated identity field using the profile lock and blob
    /// read-modify-write boundary.
    pub fn store_identity(&self, secret: &str) -> Result<(), HeadlessStoreError> {
        let normalized = secret.trim();
        Keys::parse(normalized).map_err(|_| HeadlessStoreError::InvalidSecret)?;
        match self.store_identity_and_verify_direct(normalized) {
            Ok(readback) => {
                if readback == HeadlessReadback::Exact {
                    self.set_identity_cache(Some(normalized.to_string()));
                    return Ok(());
                }
                self.clear_identity_cache();
                Err(match readback {
                    HeadlessReadback::Missing => HeadlessStoreError::Missing,
                    HeadlessReadback::Mismatch => HeadlessStoreError::ReadbackMismatch,
                    HeadlessReadback::CorruptCurrentBlob => HeadlessStoreError::CorruptCurrentBlob,
                    HeadlessReadback::Unreachable => HeadlessStoreError::Unreachable,
                    HeadlessReadback::Locked => HeadlessStoreError::Locked,
                    HeadlessReadback::Exact => HeadlessStoreError::ReadbackMismatch,
                })
            }
            Err(error) => {
                self.clear_identity_cache();
                Err(error)
            }
        }
    }

    /// Read directly from the backend, bypassing the shared cache, and compare
    /// canonical secret bytes plus the derived public key.
    pub fn verify_identity(&self, expected: &str) -> HeadlessReadback {
        self.verify_identity_direct(expected)
    }

    /// Remove the fixed identity field without touching legacy per-key data.
    pub fn delete_identity(&self) -> Result<(), HeadlessStoreError> {
        match self.delete_identity_direct() {
            Ok(()) => {
                self.set_identity_cache(None);
                Ok(())
            }
            Err(error) => {
                self.clear_identity_cache();
                Err(error)
            }
        }
    }

    /// Resolve a fresh profile through the shared kernel with strict read-back
    /// semantics; this does not wire the health-only native host startup path.
    pub fn initialize(
        &self,
    ) -> Result<
        colony_identity_kernel::ResolvedIdentity,
        colony_identity_kernel::HeadlessResolutionError,
    > {
        self.descriptor
            .validate_storage_targets()
            .map_err(|error| {
                colony_identity_kernel::HeadlessResolutionError::Persistence(error.to_string())
            })?;
        colony_identity_kernel::resolve_identity_with_headless_store(self, &self.profile_scope())
    }

    #[cfg(feature = "diagnostic")]
    pub fn diagnostic_line(&self) -> String {
        self.store.diagnostic_line()
    }
}

impl colony_identity_kernel::IdentityKeyStore for HeadlessIdentityStore {
    fn probe(&self, name: &str) -> KeyringProbe {
        if name != colony_identity_kernel::IDENTITY_KEY_NAME {
            return KeyringProbe::Unreachable;
        }
        match self.probe_identity() {
            HeadlessProbe::Present => KeyringProbe::Present,
            HeadlessProbe::Missing => KeyringProbe::ReachableButEmpty,
            HeadlessProbe::CorruptCurrentBlob => KeyringProbe::CorruptCurrentBlob,
            HeadlessProbe::Unreachable | HeadlessProbe::Locked => KeyringProbe::Unreachable,
        }
    }

    fn load(&self, name: &str) -> Result<Option<String>, String> {
        if name != colony_identity_kernel::IDENTITY_KEY_NAME {
            return Err(HeadlessStoreError::InvalidMode.to_string());
        }
        self.load_identity().map_err(|error| error.to_string())
    }

    fn store(&self, name: &str, value: &str) -> Result<(), String> {
        if name != colony_identity_kernel::IDENTITY_KEY_NAME {
            return Err(HeadlessStoreError::InvalidMode.to_string());
        }
        self.store_identity(value)
            .map_err(|error| error.to_string())
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        if name != colony_identity_kernel::IDENTITY_KEY_NAME {
            return Err(HeadlessStoreError::InvalidMode.to_string());
        }
        self.delete_identity().map_err(|error| error.to_string())
    }

    fn verify_stored(&self, key: &str, expected: &str) -> Result<bool, String> {
        if key != colony_identity_kernel::IDENTITY_KEY_NAME {
            return Err(HeadlessStoreError::InvalidMode.to_string());
        }
        match self.verify_identity(expected) {
            HeadlessReadback::Exact => Ok(true),
            HeadlessReadback::Mismatch | HeadlessReadback::Missing => Ok(false),
            HeadlessReadback::CorruptCurrentBlob => {
                Err(HeadlessStoreError::CorruptCurrentBlob.to_string())
            }
            HeadlessReadback::Unreachable => Err(HeadlessStoreError::Unreachable.to_string()),
            HeadlessReadback::Locked => Err(HeadlessStoreError::Locked.to_string()),
        }
    }

    fn verify_stored_headless(&self, key: &str, expected: &str) -> HeadlessReadback {
        if key != colony_identity_kernel::IDENTITY_KEY_NAME {
            return HeadlessReadback::Mismatch;
        }
        self.verify_identity(expected)
    }

    fn store_and_verify_headless(
        &self,
        key: &str,
        expected: &str,
    ) -> Result<HeadlessReadback, String> {
        if key != colony_identity_kernel::IDENTITY_KEY_NAME {
            return Err(HeadlessStoreError::InvalidMode.to_string());
        }
        self.store_identity_and_verify_direct(expected)
            .map_err(|error| error.to_string())
    }

    fn write_migration_marker(
        &self,
        profile: &colony_identity_kernel::ProfileScope,
    ) -> Result<(), String> {
        #[cfg(test)]
        let result = if self.marker_write_failure {
            Err("synthetic migration marker failure".to_string())
        } else {
            colony_identity_kernel::write_migration_marker_at(&profile.migration_marker_path())
        };
        #[cfg(not(test))]
        let result =
            colony_identity_kernel::write_migration_marker_at(&profile.migration_marker_path());
        #[cfg(feature = "diagnostic")]
        if result.is_ok() {
            self.store.record_marker(DiagnosticMarker::Ok);
        } else {
            self.store.record_marker(DiagnosticMarker::Error);
            self.store.record_failure(DiagnosticFailure::Marker);
        }
        result
    }
}

#[cfg(test)]
mod headless_tests {
    use super::*;
    use nostr::ToBech32;
    use std::sync::{mpsc, Arc, Condvar};
    use std::time::Duration;

    #[derive(Clone, Copy)]
    enum WriteBehavior {
        Exact,
        Mismatch,
        Corrupt,
        Missing,
        Fail,
    }

    #[derive(Clone, Copy)]
    enum ReadBehavior {
        Exact,
        LockedBeforeWrite,
        UnreachableBeforeWrite,
        LockedAfterWrite,
        UnreachableAfterWrite,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum RawOperation {
        Read,
        Write { marker_present: bool },
        Delete,
    }

    #[derive(Default)]
    struct WriteGate {
        released: Mutex<bool>,
        wake: Condvar,
        events: Mutex<Option<mpsc::Sender<()>>>,
    }

    struct RawBlobState {
        raw: Option<Vec<u8>>,
        write_behavior: WriteBehavior,
        read_behavior: ReadBehavior,
        writes: usize,
        deletes: usize,
        reads: usize,
        operations: Vec<RawOperation>,
        written_payloads: Vec<Vec<u8>>,
    }

    struct RawBlobFake {
        state: Mutex<RawBlobState>,
        gate: Option<Arc<WriteGate>>,
        marker_path: Option<PathBuf>,
    }

    impl RawBlobFake {
        fn new(raw: Option<Vec<u8>>, write_behavior: WriteBehavior) -> Arc<Self> {
            Self::with_options(raw, write_behavior, ReadBehavior::Exact, None, None)
        }

        fn with_read_behavior(
            raw: Option<Vec<u8>>,
            write_behavior: WriteBehavior,
            read_behavior: ReadBehavior,
        ) -> Arc<Self> {
            Self::with_options(raw, write_behavior, read_behavior, None, None)
        }

        fn with_marker_path(
            raw: Option<Vec<u8>>,
            write_behavior: WriteBehavior,
            marker_path: PathBuf,
        ) -> Arc<Self> {
            Self::with_options(
                raw,
                write_behavior,
                ReadBehavior::Exact,
                None,
                Some(marker_path),
            )
        }

        fn with_gate(
            raw: Option<Vec<u8>>,
            write_behavior: WriteBehavior,
            gate: Arc<WriteGate>,
        ) -> Arc<Self> {
            Self::with_options(raw, write_behavior, ReadBehavior::Exact, Some(gate), None)
        }

        fn with_options(
            raw: Option<Vec<u8>>,
            write_behavior: WriteBehavior,
            read_behavior: ReadBehavior,
            gate: Option<Arc<WriteGate>>,
            marker_path: Option<PathBuf>,
        ) -> Arc<Self> {
            Arc::new(Self {
                state: Mutex::new(RawBlobState {
                    raw,
                    write_behavior,
                    read_behavior,
                    writes: 0,
                    deletes: 0,
                    reads: 0,
                    operations: Vec::new(),
                    written_payloads: Vec::new(),
                }),
                gate,
                marker_path,
            })
        }

        fn counts(&self) -> (usize, usize, usize) {
            let state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            (state.reads, state.writes, state.deletes)
        }

        fn operations(&self) -> Vec<RawOperation> {
            self.state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .operations
                .clone()
        }

        fn last_written_identity(&self) -> Option<String> {
            let state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            let raw = state.written_payloads.last()?;
            let map = decode_headless_blob(raw).ok()?;
            map.get(colony_identity_kernel::IDENTITY_KEY_NAME).cloned()
        }

        fn release_first_write(&self) {
            let gate = self.gate.as_ref().expect("write gate");
            let mut released = gate
                .released
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *released = true;
            gate.wake.notify_all();
        }
    }

    impl TestRawBlobBackend for RawBlobFake {
        fn read(&self) -> Result<Option<Vec<u8>>, String> {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.reads += 1;
            state.operations.push(RawOperation::Read);
            let failure = match state.read_behavior {
                ReadBehavior::LockedBeforeWrite if state.writes == 0 => Some("keyring locked"),
                ReadBehavior::UnreachableBeforeWrite if state.writes == 0 => {
                    Some("keyring unavailable")
                }
                ReadBehavior::LockedAfterWrite if state.writes > 0 => Some("keyring locked"),
                ReadBehavior::UnreachableAfterWrite if state.writes > 0 => {
                    Some("keyring unavailable")
                }
                ReadBehavior::Exact
                | ReadBehavior::LockedBeforeWrite
                | ReadBehavior::UnreachableBeforeWrite
                | ReadBehavior::LockedAfterWrite
                | ReadBehavior::UnreachableAfterWrite => None,
            };
            if let Some(error) = failure {
                return Err(error.to_string());
            }
            Ok(state.raw.clone())
        }

        fn write(&self, bytes: &[u8]) -> Result<(), String> {
            let (behavior, write_number) = {
                let mut state = self
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                state.writes += 1;
                state.operations.push(RawOperation::Write {
                    marker_present: self.marker_path.as_ref().is_some_and(|path| path.exists()),
                });
                state.written_payloads.push(bytes.to_vec());
                (state.write_behavior, state.writes)
            };

            if write_number == 1 {
                if let Some(gate) = &self.gate {
                    if let Some(sender) = gate
                        .events
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .as_ref()
                    {
                        let _ = sender.send(());
                    }
                    let mut released = gate
                        .released
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    while !*released {
                        released = gate
                            .wake
                            .wait(released)
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                    }
                }
            } else if let Some(gate) = &self.gate {
                if let Some(sender) = gate
                    .events
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .as_ref()
                {
                    let _ = sender.send(());
                }
            }

            match behavior {
                WriteBehavior::Fail => Err("synthetic write failure".to_string()),
                WriteBehavior::Exact => {
                    let mut state = self
                        .state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state.raw = Some(bytes.to_vec());
                    Ok(())
                }
                WriteBehavior::Mismatch => {
                    let mut map = serde_json::from_slice::<HashMap<String, String>>(bytes)
                        .map_err(|_| "synthetic blob decode".to_string())?;
                    let other = Keys::generate()
                        .secret_key()
                        .to_bech32()
                        .map_err(|_| "synthetic nsec encode".to_string())?;
                    map.insert(colony_identity_kernel::IDENTITY_KEY_NAME.to_string(), other);
                    let mut state = self
                        .state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state.raw = Some(
                        serde_json::to_vec(&map)
                            .map_err(|_| "synthetic blob encode".to_string())?,
                    );
                    Ok(())
                }
                WriteBehavior::Corrupt => {
                    let mut state = self
                        .state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state.raw = Some(b"{malformed".to_vec());
                    Ok(())
                }
                WriteBehavior::Missing => {
                    let mut state = self
                        .state
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    state.raw = None;
                    Ok(())
                }
            }
        }

        fn delete(&self) -> Result<(), String> {
            let mut state = self
                .state
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            state.deletes += 1;
            state.operations.push(RawOperation::Delete);
            state.raw = None;
            Ok(())
        }
    }

    fn descriptor(root: &Path) -> IdentityLaunchDescriptor {
        descriptor_with_service(root, "colony-ai-headless-test")
    }

    fn descriptor_with_service(root: &Path, service: &str) -> IdentityLaunchDescriptor {
        let manifest = TrustedProfileManifest::new("fresh-profile", "test", "linux", service);
        IdentityLaunchDescriptor::from_trusted_manifest(
            &manifest,
            root,
            IdentityMode::ExplicitIdentity,
            false,
            ResetProvenance::NotAttemptedFresh,
        )
        .expect("isolated descriptor")
    }

    fn expected_probe_for_read_failure(read_behavior: ReadBehavior) -> HeadlessProbe {
        match read_behavior {
            ReadBehavior::LockedBeforeWrite => {
                #[cfg(feature = "system-keyring")]
                {
                    HeadlessProbe::Locked
                }
                #[cfg(not(feature = "system-keyring"))]
                {
                    HeadlessProbe::Unreachable
                }
            }
            ReadBehavior::UnreachableBeforeWrite => HeadlessProbe::Unreachable,
            ReadBehavior::Exact
            | ReadBehavior::LockedAfterWrite
            | ReadBehavior::UnreachableAfterWrite => {
                panic!("expected a pre-write read failure")
            }
        }
    }

    fn expected_store_error_for_read_failure(read_behavior: ReadBehavior) -> HeadlessStoreError {
        match read_behavior {
            ReadBehavior::LockedBeforeWrite => {
                #[cfg(feature = "system-keyring")]
                {
                    HeadlessStoreError::Locked
                }
                #[cfg(not(feature = "system-keyring"))]
                {
                    HeadlessStoreError::Unreachable
                }
            }
            ReadBehavior::UnreachableBeforeWrite => HeadlessStoreError::Unreachable,
            ReadBehavior::Exact
            | ReadBehavior::LockedAfterWrite
            | ReadBehavior::UnreachableAfterWrite => {
                panic!("expected a pre-write read failure")
            }
        }
    }

    fn expected_fresh_error_for_read_failure(
        read_behavior: ReadBehavior,
    ) -> colony_identity_kernel::HeadlessResolutionError {
        match read_behavior {
            ReadBehavior::LockedAfterWrite => {
                #[cfg(feature = "system-keyring")]
                {
                    colony_identity_kernel::HeadlessResolutionError::FreshWriteReadbackLocked
                }
                #[cfg(not(feature = "system-keyring"))]
                {
                    colony_identity_kernel::HeadlessResolutionError::FreshWriteReadbackUnavailable
                }
            }
            ReadBehavior::UnreachableAfterWrite => {
                colony_identity_kernel::HeadlessResolutionError::FreshWriteReadbackUnavailable
            }
            ReadBehavior::Exact
            | ReadBehavior::LockedBeforeWrite
            | ReadBehavior::UnreachableBeforeWrite => {
                panic!("expected a post-write read failure")
            }
        }
    }

    fn assert_delete_precedes_write(operations: &[RawOperation]) {
        let delete_index = operations
            .iter()
            .position(|operation| *operation == RawOperation::Delete)
            .expect("corrupt recovery must delete once");
        let write_index = operations
            .iter()
            .position(|operation| matches!(operation, RawOperation::Write { .. }))
            .expect("recovery must write once");
        assert!(
            delete_index < write_index,
            "cleanup delete must precede K1 write: {operations:?}"
        );
        assert!(matches!(
            operations[write_index],
            RawOperation::Write {
                marker_present: false
            }
        ));
    }

    #[test]
    fn adapter_probe_and_prewrite_read_failures_map_without_writes() {
        for read_behavior in [
            ReadBehavior::LockedBeforeWrite,
            ReadBehavior::UnreachableBeforeWrite,
        ] {
            let root = tempfile::tempdir().expect("isolated root");
            let descriptor = descriptor(root.path());
            let backend =
                RawBlobFake::with_read_behavior(None, WriteBehavior::Exact, read_behavior);
            let store = HeadlessIdentityStore::with_test_backend(descriptor, backend.clone())
                .expect("headless adapter");
            assert_eq!(
                store.probe_identity(),
                expected_probe_for_read_failure(read_behavior)
            );
            let secret = Keys::generate()
                .secret_key()
                .to_bech32()
                .expect("synthetic nsec");
            assert_eq!(
                store.store_identity(&secret),
                Err(expected_store_error_for_read_failure(read_behavior))
            );
            let (_, writes, deletes) = backend.counts();
            assert_eq!(writes, 0, "read failure before write must not write");
            assert_eq!(deletes, 0, "read failure before write must not delete");
        }
    }

    #[test]
    fn adapter_postwrite_read_failures_are_typed_and_terminal() {
        for read_behavior in [
            ReadBehavior::LockedAfterWrite,
            ReadBehavior::UnreachableAfterWrite,
        ] {
            let root = tempfile::tempdir().expect("isolated root");
            let descriptor = descriptor(root.path());
            let backend =
                RawBlobFake::with_read_behavior(None, WriteBehavior::Exact, read_behavior);
            let store =
                HeadlessIdentityStore::with_test_backend(descriptor.clone(), backend.clone())
                    .expect("headless adapter");
            assert_eq!(
                store
                    .initialize()
                    .expect_err("read-back failure must be terminal"),
                expected_fresh_error_for_read_failure(read_behavior)
            );
            let (_, writes, deletes) = backend.counts();
            assert_eq!(writes, 1, "post-write failure must not generate K2");
            assert_eq!(deletes, 0, "post-write failure must not delete");
            assert!(!descriptor.migration_marker_path().exists());
            assert!(backend.last_written_identity().is_some());
        }
    }

    #[test]
    fn adapter_valid_file_recovery_orders_delete_write_and_marker() {
        let root = tempfile::tempdir().expect("isolated root");
        let descriptor = descriptor(root.path());
        let file_keys = Keys::generate();
        colony_identity_kernel::save_key_file(&descriptor.identity_file_path(), &file_keys)
            .expect("valid identity fixture");
        let backend = RawBlobFake::with_marker_path(
            Some(b"{malformed".to_vec()),
            WriteBehavior::Exact,
            descriptor.migration_marker_path(),
        );
        let store = HeadlessIdentityStore::with_test_backend(descriptor.clone(), backend.clone())
            .expect("headless adapter");

        let resolved = store.initialize().expect("valid-file recovery");
        assert_eq!(resolved.keys.public_key(), file_keys.public_key());
        assert_eq!(
            resolved.storage,
            colony_identity_kernel::IdentityStorage::SystemKeyring
        );
        let (_, writes, deletes) = backend.counts();
        assert_eq!(writes, 1, "valid-file recovery writes K1 once");
        assert_eq!(deletes, 1, "valid-file recovery deletes corrupt blob once");
        assert_eq!(
            backend.last_written_identity(),
            Some(file_keys.secret_key().to_bech32().expect("synthetic nsec"))
        );
        assert_delete_precedes_write(&backend.operations());
        assert!(descriptor.migration_marker_path().exists());
        assert!(!descriptor.identity_file_path().exists());
    }

    #[test]
    fn adapter_no_marker_corrupt_cleanup_orders_delete_write_and_marker() {
        let root = tempfile::tempdir().expect("isolated root");
        let descriptor = descriptor(root.path());
        let backend = RawBlobFake::with_marker_path(
            Some(b"{malformed".to_vec()),
            WriteBehavior::Exact,
            descriptor.migration_marker_path(),
        );
        let store = HeadlessIdentityStore::with_test_backend(descriptor.clone(), backend.clone())
            .expect("headless adapter");

        let resolved = store.initialize().expect("no-marker cleanup recovery");
        assert_eq!(
            resolved.recovery,
            colony_identity_kernel::RecoveryState::None
        );
        assert_eq!(
            resolved.storage,
            colony_identity_kernel::IdentityStorage::SystemKeyring
        );
        let (_, writes, deletes) = backend.counts();
        assert_eq!(writes, 1, "cleanup recovery generates/writes K1 once");
        assert_eq!(deletes, 1, "cleanup recovery deletes corrupt blob once");
        assert_eq!(
            backend.last_written_identity(),
            Some(
                resolved
                    .keys
                    .secret_key()
                    .to_bech32()
                    .expect("synthetic nsec")
            )
        );
        assert_delete_precedes_write(&backend.operations());
        assert!(descriptor.migration_marker_path().exists());
        assert!(!descriptor.identity_file_path().exists());
    }

    #[test]
    fn adapter_marker_and_corrupt_blob_enter_lost_without_cleanup() {
        let root = tempfile::tempdir().expect("isolated root");
        let descriptor = descriptor(root.path());
        std::fs::write(descriptor.migration_marker_path(), b"1").expect("migration marker");
        let backend = RawBlobFake::new(Some(b"{malformed".to_vec()), WriteBehavior::Exact);
        let store = HeadlessIdentityStore::with_test_backend(descriptor.clone(), backend.clone())
            .expect("headless adapter");

        let resolved = store.initialize().expect("marker recovery");
        assert_eq!(
            resolved.recovery,
            colony_identity_kernel::RecoveryState::Lost
        );
        assert_eq!(
            resolved.storage,
            colony_identity_kernel::IdentityStorage::Ephemeral
        );
        let (_, writes, deletes) = backend.counts();
        assert_eq!(
            writes, 0,
            "marker recovery must not rewrite the corrupt blob"
        );
        assert_eq!(deletes, 0, "marker recovery must preserve corrupt evidence");
        assert!(!descriptor.identity_file_path().exists());
    }

    #[test]
    fn adapter_marker_and_corrupt_blob_do_not_delete_invalid_file() {
        let root = tempfile::tempdir().expect("isolated root");
        let descriptor = descriptor(root.path());
        std::fs::write(descriptor.migration_marker_path(), b"1").expect("migration marker");
        std::fs::write(descriptor.identity_file_path(), b"not-a-secret")
            .expect("invalid identity fixture");
        let backend = RawBlobFake::new(Some(b"{malformed".to_vec()), WriteBehavior::Exact);
        let store = HeadlessIdentityStore::with_test_backend(descriptor.clone(), backend.clone())
            .expect("headless adapter");

        let resolved = store.initialize().expect("marker recovery");
        assert_eq!(
            resolved.recovery,
            colony_identity_kernel::RecoveryState::Lost
        );
        let (_, writes, deletes) = backend.counts();
        assert_eq!(writes, 0, "invalid-file marker recovery must not rewrite");
        assert_eq!(
            deletes, 0,
            "invalid-file marker recovery must preserve the blob"
        );
        assert_eq!(
            std::fs::read(descriptor.identity_file_path()).expect("invalid identity remains"),
            b"not-a-secret"
        );
    }

    #[test]
    fn adapter_fresh_corrupt_readback_is_terminal_without_k2_or_cleanup() {
        let root = tempfile::tempdir().expect("isolated root");
        let descriptor = descriptor(root.path());
        let backend = RawBlobFake::new(None, WriteBehavior::Corrupt);
        let store = HeadlessIdentityStore::with_test_backend(descriptor.clone(), backend.clone())
            .expect("headless adapter");

        let error = store
            .initialize()
            .expect_err("fresh corrupt read-back must not initialize");
        assert_eq!(
            error,
            colony_identity_kernel::HeadlessResolutionError::FreshWriteReadbackCorrupt
        );
        let (_, writes, deletes) = backend.counts();
        assert_eq!(writes, 1, "only K1 may be written");
        assert_eq!(deletes, 0, "fresh read-back failure must not delete");
        assert!(!descriptor.migration_marker_path().exists());
        assert!(!descriptor.identity_file_path().exists());
    }

    #[test]
    fn adapter_fresh_missing_and_mismatched_readbacks_are_terminal() {
        for (behavior, expected) in [
            (
                WriteBehavior::Missing,
                colony_identity_kernel::HeadlessResolutionError::FreshWriteReadbackMissing,
            ),
            (
                WriteBehavior::Mismatch,
                colony_identity_kernel::HeadlessResolutionError::FreshWriteReadbackMismatch,
            ),
        ] {
            let root = tempfile::tempdir().expect("isolated root");
            let descriptor = descriptor(root.path());
            let backend = RawBlobFake::new(None, behavior);
            let store =
                HeadlessIdentityStore::with_test_backend(descriptor.clone(), backend.clone())
                    .expect("headless adapter");

            assert_eq!(
                store.initialize().expect_err("read-back must fail"),
                expected
            );
            let (_, writes, deletes) = backend.counts();
            assert_eq!(writes, 1, "only K1 may be written");
            assert_eq!(deletes, 0, "fresh read-back failure must not delete");
            assert!(!descriptor.migration_marker_path().exists());
        }
    }

    #[test]
    fn adapter_keyring_write_failure_fallback_reads_back_same_k1() {
        let root = tempfile::tempdir().expect("isolated root");
        let descriptor = descriptor(root.path());
        let backend = RawBlobFake::new(None, WriteBehavior::Fail);
        let store = HeadlessIdentityStore::with_test_backend(descriptor.clone(), backend)
            .expect("headless adapter");

        let resolved = store.initialize().expect("file fallback");
        assert_eq!(
            resolved.storage,
            colony_identity_kernel::IdentityStorage::LocalFile
        );
        let persisted = identity_file_keys(&descriptor);
        assert_eq!(resolved.keys.public_key(), persisted.public_key());
        assert_eq!(
            resolved.keys.secret_key().as_secret_bytes(),
            persisted.secret_key().as_secret_bytes()
        );
        assert!(!descriptor.migration_marker_path().exists());
    }

    #[test]
    fn adapter_marker_failure_fallback_reads_back_same_k1() {
        let root = tempfile::tempdir().expect("isolated root");
        let descriptor = descriptor(root.path());
        let backend = RawBlobFake::new(None, WriteBehavior::Exact);
        let store = HeadlessIdentityStore::with_test_backend_and_marker_failure(
            descriptor.clone(),
            backend,
        )
        .expect("headless adapter");

        let resolved = store.initialize().expect("file fallback");
        assert_eq!(
            resolved.storage,
            colony_identity_kernel::IdentityStorage::LocalFile
        );
        let persisted = identity_file_keys(&descriptor);
        assert_eq!(resolved.keys.public_key(), persisted.public_key());
        assert_eq!(
            resolved.keys.secret_key().as_secret_bytes(),
            persisted.secret_key().as_secret_bytes()
        );
    }

    fn identity_file_keys(descriptor: &IdentityLaunchDescriptor) -> Keys {
        colony_identity_kernel::load_key_file(&descriptor.identity_file_path())
            .expect("identity fallback")
    }

    #[test]
    fn headless_decoder_types_malformed_and_unknown_blobs() {
        assert_eq!(
            decode_headless_blob(&[0xff, 0x00]),
            Err(HeadlessStoreError::CorruptCurrentBlob)
        );
        assert_eq!(
            decode_headless_blob(br#"{"identity":""#),
            Err(HeadlessStoreError::CorruptCurrentBlob)
        );
        assert_eq!(
            decode_headless_blob(br#"{"version":2,"identity":"x"}"#),
            Err(HeadlessStoreError::CorruptCurrentBlob)
        );
        assert_eq!(
            decode_headless_blob(br#"{"identity":"not-a-secret"}"#),
            Err(HeadlessStoreError::CorruptCurrentBlob)
        );
    }

    #[test]
    fn headless_decoder_accepts_legacy_map_and_known_version() {
        let keys = Keys::generate();
        let nsec = keys.secret_key().to_bech32().expect("synthetic nsec");
        let mut input = HashMap::new();
        input.insert(
            colony_identity_kernel::IDENTITY_KEY_NAME.to_string(),
            nsec.clone(),
        );
        let raw = encode_headless_blob(&input).expect("synthetic blob");
        let map = decode_headless_blob(&raw).expect("known blob");
        assert_eq!(
            map.get(colony_identity_kernel::IDENTITY_KEY_NAME),
            Some(&nsec)
        );

        let different = Keys::generate();
        let different_nsec = different.secret_key().to_bech32().expect("synthetic nsec");
        let mut mismatched = HashMap::new();
        mismatched.insert(
            colony_identity_kernel::IDENTITY_KEY_NAME.to_string(),
            different_nsec,
        );
        assert_eq!(
            compare_headless_identity(&mismatched, &nsec),
            HeadlessReadback::Mismatch
        );
    }

    #[test]
    fn descriptor_rejects_health_mode_and_legacy_service() {
        let root = tempfile::tempdir().expect("isolated root");
        let health = TrustedProfileManifest::new(
            "fresh-profile",
            "test",
            "linux",
            "colony-ai-headless-test",
        );
        assert_eq!(
            IdentityLaunchDescriptor::from_trusted_manifest(
                &health,
                root.path(),
                IdentityMode::HealthOnly,
                false,
                ResetProvenance::NotAttemptedFresh,
            )
            .expect_err("health-only descriptor must not initialize identity"),
            DescriptorError::InvalidMode
        );

        let legacy =
            TrustedProfileManifest::new("fresh-profile", "test", "linux", "signal-story-admin");
        assert_eq!(
            IdentityLaunchDescriptor::from_trusted_manifest(
                &legacy,
                root.path(),
                IdentityMode::ExplicitIdentity,
                false,
                ResetProvenance::NotAttemptedFresh,
            )
            .expect_err("headless path must not open the legacy service"),
            DescriptorError::InvalidService
        );
    }

    #[test]
    fn descriptor_derives_confined_profile_scope_without_key_access() {
        let root = tempfile::tempdir().expect("isolated root");
        let manifest = TrustedProfileManifest::new(
            "fresh-profile",
            "test",
            "linux",
            "colony-ai-headless-test",
        );
        let descriptor = IdentityLaunchDescriptor::from_trusted_manifest(
            &manifest,
            root.path(),
            IdentityMode::ExplicitIdentity,
            false,
            ResetProvenance::Unknown,
        )
        .expect("trusted descriptor");
        assert_eq!(descriptor.profile_id(), "fresh-profile");
        assert_eq!(
            descriptor.profile_scope().data_dir(),
            descriptor.user_data_root()
        );
        assert!(descriptor
            .identity_file_path()
            .starts_with(descriptor.user_data_root()));
        assert_eq!(descriptor.reset_provenance(), ResetProvenance::Unknown);
    }

    #[cfg(unix)]
    #[test]
    fn descriptor_rejects_parent_symlink_outside_trusted_root() {
        let root = tempfile::tempdir().expect("isolated root");
        let outside = tempfile::tempdir().expect("outside root");
        let link = root.path().join("profile-link");
        std::os::unix::fs::symlink(outside.path(), &link).expect("parent symlink");
        let requested_root = link.join("instance");
        let manifest = TrustedProfileManifest::new(
            "fresh-profile",
            "test",
            "linux",
            "colony-ai-headless-test",
        );

        let result = IdentityLaunchDescriptor::from_trusted_manifest(
            &manifest,
            &requested_root,
            IdentityMode::ExplicitIdentity,
            false,
            ResetProvenance::NotAttemptedFresh,
        );
        assert_eq!(result, Err(DescriptorError::SymlinkEscape));
        assert!(!outside.path().join("instance/identity.key").exists());
    }

    #[cfg(unix)]
    #[test]
    fn adapter_rechecks_derived_target_before_use() {
        let root = tempfile::tempdir().expect("isolated root");
        let outside = tempfile::tempdir().expect("outside root");
        let descriptor = descriptor(root.path());
        std::os::unix::fs::symlink(
            outside.path().join("identity.key"),
            descriptor.identity_file_path(),
        )
        .expect("derived target symlink");
        let backend = RawBlobFake::new(None, WriteBehavior::Exact);

        let result = HeadlessIdentityStore::with_test_backend(descriptor, backend);
        assert!(matches!(
            result,
            Err(HeadlessStoreError::InvalidProfilePath)
        ));
        assert!(!outside.path().join("identity.key").exists());
    }

    #[cfg(feature = "system-keyring")]
    #[test]
    fn adapter_holds_service_lock_through_raw_readback() {
        let first_root = tempfile::tempdir().expect("first root");
        let second_root = tempfile::tempdir().expect("second root");
        let first_descriptor =
            descriptor_with_service(first_root.path(), "colony-ai-headless-lock-test");
        let second_descriptor =
            descriptor_with_service(second_root.path(), "colony-ai-headless-lock-test");
        let gate = Arc::new(WriteGate::default());
        let (sender, receiver) = mpsc::channel();
        *gate
            .events
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(sender);
        let backend = RawBlobFake::with_gate(None, WriteBehavior::Exact, gate.clone());
        let first = HeadlessIdentityStore::with_test_backend(first_descriptor, backend.clone())
            .expect("first adapter");
        let second = HeadlessIdentityStore::with_test_backend(second_descriptor, backend.clone())
            .expect("second adapter");
        let first_secret = Keys::generate()
            .secret_key()
            .to_bech32()
            .expect("first nsec");
        let second_secret = Keys::generate()
            .secret_key()
            .to_bech32()
            .expect("second nsec");

        let first_thread = std::thread::spawn(move || first.store_identity(&first_secret));
        receiver
            .recv_timeout(Duration::from_secs(1))
            .expect("first write entered backend");
        let second_thread = std::thread::spawn(move || second.store_identity(&second_secret));
        let second_write_while_locked = receiver.recv_timeout(Duration::from_millis(100)).is_ok();
        backend.release_first_write();
        assert!(first_thread.join().expect("first thread").is_ok());
        let second_write_after_release = receiver.recv_timeout(Duration::from_secs(1)).is_ok();
        assert!(second_thread.join().expect("second thread").is_ok());
        assert!(
            !second_write_while_locked,
            "second write must wait for the service lock"
        );
        assert!(
            second_write_after_release,
            "second write entered after first read-back"
        );
    }
}

#[cfg(all(test, feature = "system-keyring"))]
mod tests {
    use super::*;

    // Test-only constructor: pre-seed the cache without touching the OS keychain.
    impl SecretStore {
        fn with_cache(service: &str, cache: Option<HashMap<String, String>>) -> Self {
            SecretStore {
                service: service.to_string(),
                cache: Mutex::new(cache),
                #[cfg(feature = "diagnostic")]
                diagnostic: Arc::new(Mutex::new(HeadlessDiagnosticReport::default())),
                test_backend: None,
            }
        }
    }

    #[test]
    fn probe_returns_present_when_key_in_cache() {
        let mut map = HashMap::new();
        map.insert("identity".to_string(), "nsec1test".to_string());
        let store = SecretStore::with_cache("buzz-test-cache-hit", Some(map));
        // Cache is warm and contains "identity" — probe must return Present
        // without touching the keychain.
        assert_eq!(store.probe("identity"), KeyringProbe::Present);
    }

    #[test]
    fn load_returns_value_when_key_in_cache() {
        let mut map = HashMap::new();
        map.insert("identity".to_string(), "nsec1test".to_string());
        let store = SecretStore::with_cache("buzz-test-load-cache-hit", Some(map));
        // Cache is warm and contains "identity" — load must return the value
        // without touching the keychain.
        assert_eq!(
            store.load("identity").unwrap(),
            Some("nsec1test".to_string())
        );
    }

    // ── Cross-process race tests (require real OS keychain) ────────────────

    #[ignore = "requires real OS keychain (run locally)"]
    #[test]
    fn test_stale_warm_cache_add_observes_prior_write() {
        // Simulates the cross-process race that stranded Will's agent keys.
        //
        // Setup: two SecretStore instances for the same service (= two
        // "processes" with separate caches). Process A warms its cache to
        // {k1}. Process B then writes {k1, k2}. Without the fix, A's next
        // mutate_blob would build from its stale {k1} cache and write
        // {k1, k3}, silently dropping k2. With the fix, A always re-reads
        // from the keychain inside the lock, so the result is {k1, k2, k3}.
        let svc = "buzz-test-race-stale-cache";

        // Clean state.
        let setup = SecretStore::keyring(svc);
        let _ = setup.delete("k1");
        let _ = setup.delete("k2");
        let _ = setup.delete("k3");

        // Process A: write k1, warming its cache.
        let store_a = SecretStore::keyring(svc);
        store_a.store("k1", "v1").unwrap();

        // Process B: write k2 (separate instance = separate cache).
        let store_b = SecretStore::keyring(svc);
        store_b.store("k2", "v2").unwrap();

        // Process A: write k3. With the fix, A re-reads inside the lock and
        // sees {k1, k2} before appending k3 — result must be {k1, k2, k3}.
        store_a.store("k3", "v3").unwrap();

        // Verify via a third reader (clean cache).
        let reader = SecretStore::keyring(svc);
        assert_eq!(
            reader.load("k1").unwrap(),
            Some("v1".to_string()),
            "k1 must survive"
        );
        assert_eq!(
            reader.load("k2").unwrap(),
            Some("v2".to_string()),
            "k2 must not be dropped"
        );
        assert_eq!(
            reader.load("k3").unwrap(),
            Some("v3".to_string()),
            "k3 must be written"
        );

        // Cleanup.
        let _ = reader.delete("k1");
        let _ = reader.delete("k2");
        let _ = reader.delete("k3");
    }

    #[ignore = "requires real OS keychain (run locally)"]
    #[test]
    fn test_concurrent_adds_neither_key_dropped() {
        // Two sequential stores from distinct instances (simulating two
        // processes each adding one key) must both be durably visible.
        let svc = "buzz-test-race-concurrent-add";

        let setup = SecretStore::keyring(svc);
        let _ = setup.delete("agent_a");
        let _ = setup.delete("agent_b");

        let store1 = SecretStore::keyring(svc);
        store1.store("agent_a", "nsec1aaa").unwrap();

        let store2 = SecretStore::keyring(svc);
        store2.store("agent_b", "nsec1bbb").unwrap();

        let reader = SecretStore::keyring(svc);
        assert_eq!(
            reader.load("agent_a").unwrap(),
            Some("nsec1aaa".to_string()),
            "agent_a must not be dropped"
        );
        assert_eq!(
            reader.load("agent_b").unwrap(),
            Some("nsec1bbb".to_string()),
            "agent_b must not be dropped"
        );

        // Cleanup.
        let _ = reader.delete("agent_a");
        let _ = reader.delete("agent_b");
    }

    #[test]
    fn test_blob_lockfile_path_is_in_tmp_with_uid() {
        // The lockfile must be at a deterministic per-user path under /tmp —
        // invariant to $TMPDIR — so both a GUI-launched DMG (env-stripped by
        // launchd) and a terminal-launched dev build resolve the same inode and
        // achieve mutual exclusion.
        let path = blob_lockfile_path("signal-story-admin");
        #[cfg(unix)]
        {
            let uid = unsafe { libc::getuid() };
            assert!(
                path.starts_with("/tmp"),
                "lockfile {path:?} must start with /tmp (not $TMPDIR)"
            );
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            assert!(
                name.contains(&uid.to_string()),
                "lockfile {path:?} must contain uid {uid}"
            );
            assert!(
                name.contains("buzz-keychain"),
                "lockfile name must contain 'buzz-keychain'"
            );
        }
        #[cfg(not(unix))]
        {
            assert!(
                path.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.contains("buzz-keychain")),
                "lockfile name must contain 'buzz-keychain'"
            );
        }
    }

    #[test]
    fn test_blob_lock_acquire_and_release() {
        // Verify the advisory lock can be acquired and released without errors.
        // This exercises the real flock/mutex path on the current platform.
        let guard = acquire_blob_lock("buzz-test-lock-smoke");
        assert!(
            guard.is_ok(),
            "advisory lock acquire must succeed: {:?}",
            guard.err()
        );
        // Drop the guard — lock is released. A second acquire must succeed.
        drop(guard);
        let guard2 = acquire_blob_lock("buzz-test-lock-smoke");
        assert!(
            guard2.is_ok(),
            "advisory lock re-acquire after release must succeed: {:?}",
            guard2.err()
        );
    }

    #[ignore = "requires real OS keychain (run locally)"]
    #[test]
    fn mutate_blob_does_not_advance_cache_on_write_failure() {
        // Copy-on-write safety: if `write_blob_raw` fails (denied prompt,
        // transient outage, ACL rejection), the cache must stay at the last
        // known durable state. A subsequent `store()` for the same key/value
        // must NOT be skipped as a no-op — the equality check must compare
        // against the durable cache, not an unpersisted candidate.
        //
        // This is a real-keychain integration test. Run locally with:
        //   cargo test -p buzz-desktop -- --ignored mutate_blob_does_not_advance
        //
        // On a machine with a reachable keychain the `store()` call succeeds
        // (result.is_ok()) and the write-failure branch is skipped — the test
        // still passes. On a machine where the write is denied (e.g., user
        // clicks Deny in the macOS prompt) result.is_err() and the assertions
        // below verify the cache invariant. We verify that after an error:
        //   1. The cache is not advanced (the previously cached key is intact).
        //   2. The failed key is not present (the dirty candidate was discarded).
        let mut map = HashMap::new();
        map.insert("existing".to_string(), "durable_val".to_string());
        let store = SecretStore::with_cache("buzz-test-cow-write-fail", Some(map));

        // Attempt to add a new key — this calls write_blob_raw against the
        // real keychain; with copy-on-write the cache must remain at {existing}
        // if the write fails.
        let result = store.store("new_key", "new_val");

        if result.is_err() {
            // Write failed (e.g., user denied the keychain prompt): confirm
            // cache was not advanced — the existing key is still intact and
            // the new key was never committed to the in-memory state.
            assert_eq!(
                store.load("existing").unwrap(),
                Some("durable_val".to_string()),
                "cache must remain at last durable state after write failure"
            );
            // load("new_key") goes through the unchanged cache (no entry),
            // then attempts migrate_legacy_key which also fails on a denied
            // keychain, returning either Ok(None) or Err — either is correct
            // since the key was never durably stored.
            let after = store.load("new_key");
            assert!(
                matches!(after, Ok(None) | Err(_)),
                "a key whose write failed must not be visible via load: {after:?}"
            );
        }
        // If result.is_ok() the write succeeded — the cache-integrity invariant
        // does not apply to the success path; no assertion needed here.
    }

    #[test]
    fn availability_error_discriminator() {
        assert!(is_keyring_availability_error("dbus connection failed"));
        assert!(is_keyring_availability_error(
            "org.freedesktop.secrets not provided"
        ));
        assert!(is_keyring_availability_error("No Secret Service"));
        assert!(is_keyring_availability_error(
            "Platform secure storage failure"
        ));
        // A plain "not found" is per-entry, not an availability failure.
        assert!(!is_keyring_availability_error("entry not found"));
    }

    #[cfg(all(feature = "diagnostic", feature = "system-keyring"))]
    #[test]
    fn diagnostic_keyring_classifier_keeps_backend_categories_finite() {
        assert_eq!(
            diagnostic_keyring_error(&keyring::Error::NoEntry),
            (DiagnosticBackend::NoEntry, DiagnosticStatus::None)
        );

        let platform_error = keyring::Error::PlatformFailure(Box::new(std::io::Error::new(
            std::io::ErrorKind::Other,
            "diagnostic-only synthetic error",
        )));
        assert_eq!(
            diagnostic_keyring_error(&platform_error),
            (DiagnosticBackend::PlatformFailure, DiagnosticStatus::None)
        );
    }

    #[cfg(all(
        feature = "diagnostic",
        feature = "system-keyring",
        target_os = "macos"
    ))]
    #[test]
    fn diagnostic_keyring_classifier_preserves_only_macos_status_code() {
        let platform_error = keyring::Error::NoStorageAccess(Box::new(SFError::from_code(-25291)));
        assert_eq!(
            diagnostic_keyring_error(&platform_error),
            (
                DiagnosticBackend::NoStorageAccess,
                DiagnosticStatus::Code(-25291)
            )
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn dpk_error_discriminators() {
        // errSecMissingEntitlement = -34018 signals unsigned dev build.
        let e = SFError::from_code(-34018);
        assert!(is_dpk_unavailable(&e));
        assert!(!is_not_found(&e));
        // errSecItemNotFound = -25300 is not a DPK-unavailable error.
        let e = SFError::from_code(-25300);
        assert!(is_not_found(&e));
        assert!(!is_dpk_unavailable(&e));
    }

    // Integration tests that exercise the real OS keychain. Skipped in CI
    // (unsigned builds lack keychain entitlements); run locally with:
    //   cargo test -p buzz-desktop -- --ignored blob_
    //
    // Each test uses a unique service name to avoid cross-test pollution.

    #[ignore = "requires real OS keychain (run locally)"]
    #[test]
    fn blob_stores_and_retrieves_multiple_keys() {
        let store = SecretStore::keyring("buzz-test-blob-multi");
        store.store("key_a", "val_a").unwrap();
        store.store("key_b", "val_b").unwrap();
        assert_eq!(store.load("key_a").unwrap(), Some("val_a".to_string()));
        assert_eq!(store.load("key_b").unwrap(), Some("val_b".to_string()));
        assert_eq!(store.load("key_c").unwrap(), None);
        // Cleanup.
        let _ = store.delete("key_a");
        let _ = store.delete("key_b");
    }

    #[ignore = "requires real OS keychain (run locally)"]
    #[test]
    fn blob_probe_present_absent_unreachable() {
        let store = SecretStore::keyring("buzz-test-blob-probe");
        // No blob yet — key absent, backend reachable.
        assert_eq!(store.probe("identity"), KeyringProbe::ReachableButEmpty);
        store.store("identity", "nsec1test").unwrap();
        // Key now present.
        assert_eq!(store.probe("identity"), KeyringProbe::Present);
        // Different key — blob exists but key absent.
        assert_eq!(store.probe("other"), KeyringProbe::ReachableButEmpty);
        // Cleanup.
        let _ = store.delete("identity");
    }

    #[ignore = "requires real OS keychain (run locally)"]
    #[test]
    fn blob_delete_removes_key_not_others() {
        let store = SecretStore::keyring("buzz-test-blob-delete");
        store.store("keep", "keep_val").unwrap();
        store.store("remove", "remove_val").unwrap();
        store.delete("remove").unwrap();
        assert_eq!(store.load("keep").unwrap(), Some("keep_val".to_string()));
        assert_eq!(store.load("remove").unwrap(), None);
        // Cleanup.
        let _ = store.delete("keep");
    }

    #[ignore = "requires real OS keychain (run locally)"]
    #[test]
    fn blob_migration_from_per_key_entry() {
        let svc = "buzz-test-blob-migration";
        let key = "identity";
        let value = "nsec1migrationtest";

        // Seed a per-key entry (old format) — no blob exists.
        let entry = keyring_entry(svc, key).unwrap();
        entry.set_password(value).unwrap();

        // Fresh store — no blob in the keychain yet.
        let store = SecretStore::keyring(svc);

        // probe should find the legacy key.
        assert_eq!(store.probe(key), KeyringProbe::Present);

        // load should migrate it into the blob and return the value.
        assert_eq!(store.load(key).unwrap(), Some(value.to_string()));

        // Old per-key entry should be cleaned up.
        let entry = keyring_entry(svc, key).unwrap();
        assert!(matches!(entry.get_password(), Err(keyring::Error::NoEntry)));

        // Key is now in the blob — probe confirms.
        let store2 = SecretStore::keyring(svc);
        assert_eq!(store2.probe(key), KeyringProbe::Present);
        assert_eq!(store2.load(key).unwrap(), Some(value.to_string()));

        // Cleanup.
        let _ = store2.delete(key);
    }

    #[ignore = "requires real OS keychain (run locally)"]
    #[test]
    fn delete_all_with_legacy_cleanup_removes_per_key_identity() {
        let svc = "buzz-test-delete-all-legacy";
        let key = "identity";
        let value = "nsec1legacytest";

        // Seed a legacy per-key entry (old format, pre-blob migration).
        let entry = keyring_entry(svc, key).unwrap();
        entry.set_password(value).unwrap();

        // Also seed a blob with a different key to exercise the full path.
        let store = SecretStore::keyring(svc);
        store.store("agent:abc123", "nsec1agent").unwrap();

        // Legacy per-key identity should be discoverable via probe.
        let store2 = SecretStore::keyring(svc);
        assert_eq!(store2.probe(key), KeyringProbe::Present);

        // Wipe everything via the sign-out path.
        store2.delete_all_with_legacy_cleanup().unwrap();

        // Fresh store — neither the blob nor the per-key entry should remain.
        let store3 = SecretStore::keyring(svc);
        assert_eq!(
            store3.probe(key),
            KeyringProbe::ReachableButEmpty,
            "per-key identity must not survive delete_all_with_legacy_cleanup"
        );
        assert_eq!(
            store3.load(key).unwrap(),
            None,
            "load must not resurrect the legacy per-key identity"
        );
        // Agent key should also be gone.
        assert_eq!(store3.load("agent:abc123").unwrap(), None);
    }
}
