//! Unit tests for `managed_agents/storage.rs`.
//!
//! Kept in a sibling file so `storage.rs` stays closer to the 1500-line gate;
//! `#[path]`-included from there.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::File;
use std::io::Write as _;
use std::path::Path;

use tempfile::NamedTempFile;

use super::{
    agent_keyring_name, hydrate_keys_with, migrate_inline_key, persist_agent_keys_with,
    KeyMigration, KeyStore, KeyringProbe, ManagedAgentRecord,
};

/// In-memory [`KeyStore`] for testing the migrate decision without the OS
/// keyring. `reachable=false` simulates a backend outage; `fail_verify`
/// simulates a write whose read-back does not confirm.
struct FakeKeyStore {
    reachable: bool,
    fail_verify: bool,
    stored: RefCell<HashMap<String, String>>,
    write_count: RefCell<usize>,
    read_count: RefCell<usize>,
}

impl FakeKeyStore {
    fn reachable() -> Self {
        Self {
            reachable: true,
            fail_verify: false,
            stored: RefCell::new(HashMap::new()),
            write_count: RefCell::new(0),
            read_count: RefCell::new(0),
        }
    }
    fn unreachable() -> Self {
        Self {
            reachable: false,
            fail_verify: false,
            stored: RefCell::new(HashMap::new()),
            write_count: RefCell::new(0),
            read_count: RefCell::new(0),
        }
    }
    fn verify_fails() -> Self {
        Self {
            reachable: true,
            fail_verify: true,
            stored: RefCell::new(HashMap::new()),
            write_count: RefCell::new(0),
            read_count: RefCell::new(0),
        }
    }
    /// Seed a key as already present in the keyring.
    fn with_key(self, name: &str, value: &str) -> Self {
        self.stored
            .borrow_mut()
            .insert(name.to_string(), value.to_string());
        self
    }
}

impl KeyStore for FakeKeyStore {
    fn probe(&self, _name: &str) -> KeyringProbe {
        if self.reachable {
            KeyringProbe::ReachableButEmpty
        } else {
            KeyringProbe::Unreachable
        }
    }
    fn load(&self, name: &str) -> Result<Option<String>, String> {
        // An unreachable backend errors on read (outage), distinct from a
        // reachable backend returning `Ok(None)` for an absent entry.
        if !self.reachable {
            return Err("keyring backend unreachable".to_string());
        }
        *self.read_count.borrow_mut() += 1;
        Ok(self.stored.borrow().get(name).cloned())
    }
    fn load_all_readonly(&self) -> Result<Option<HashMap<String, String>>, String> {
        if !self.reachable {
            return Err("keyring backend unreachable".to_string());
        }
        *self.read_count.borrow_mut() += 1;
        let map = self.stored.borrow().clone();
        // Return None when completely empty (simulates no blob written yet).
        if map.is_empty() {
            Ok(None)
        } else {
            Ok(Some(map))
        }
    }
    fn write_and_verify(&self, name: &str, value: &str) -> Result<(), String> {
        if self.fail_verify {
            return Err("read-back verify failed".to_string());
        }
        *self.write_count.borrow_mut() += 1;
        self.stored
            .borrow_mut()
            .insert(name.to_string(), value.to_string());
        Ok(())
    }
    fn store_all(&self, entries: &HashMap<String, String>) -> Result<(), String> {
        if !self.reachable {
            return Err("keyring backend unreachable".to_string());
        }
        if self.fail_verify {
            return Err("read-back verify failed".to_string());
        }
        *self.write_count.borrow_mut() += 1;
        let mut stored = self.stored.borrow_mut();
        for (k, v) in entries {
            stored.insert(k.clone(), v.clone());
        }
        Ok(())
    }
}

fn record_with_key(nsec: &str) -> ManagedAgentRecord {
    record_with_pubkey_and_key("agent-pubkey", nsec)
}

fn record_with_pubkey_and_key(pubkey: &str, nsec: &str) -> ManagedAgentRecord {
    serde_json::from_str(&format!(
        r#"{{
            "pubkey": "{pubkey}",
            "name": "test-agent",
            "private_key_nsec": "{nsec}",
            "relay_url": "wss://localhost:3000",
            "acp_command": "buzz-acp",
            "agent_command": "goose",
            "agent_args": [],
            "mcp_command": "",
            "turn_timeout_seconds": 320,
            "created_at": "2026-01-01T00:00:00Z",
            "updated_at": "2026-01-01T00:00:00Z"
        }}"#
    ))
    .expect("sample record")
}

#[test]
fn migrate_persists_and_signals_stripping_when_keyring_reachable() {
    // Item 2: an inline key (residue from a prior keyring-unreachable save)
    // is written to the keyring and verified when the backend is reachable,
    // so the next save can drop it from JSON.
    let store = FakeKeyStore::reachable();
    let record = record_with_key("nsec1realkey");

    let outcome = migrate_inline_key(&store, &record);

    assert_eq!(outcome, KeyMigration::Persisted);
    assert_eq!(
        store
            .stored
            .borrow()
            .get(&agent_keyring_name("agent-pubkey"))
            .map(String::as_str),
        Some("nsec1realkey")
    );
}

#[test]
fn migrate_keeps_inline_when_keyring_unreachable() {
    // No-resurrection guard: a transient outage must NOT migrate; the key
    // stays inline (file fallback) so it is not lost.
    let store = FakeKeyStore::unreachable();
    let record = record_with_key("nsec1realkey");

    let outcome = migrate_inline_key(&store, &record);

    assert_eq!(outcome, KeyMigration::KeptInline);
    assert!(store.stored.borrow().is_empty());
}

#[test]
fn migrate_keeps_inline_when_verify_fails() {
    // A write whose read-back does not confirm must keep the key inline —
    // never drop plaintext on an unverified write.
    let store = FakeKeyStore::verify_fails();
    let record = record_with_key("nsec1realkey");

    assert_eq!(
        migrate_inline_key(&store, &record),
        KeyMigration::KeptInline
    );
}

#[test]
fn migrate_reports_nothing_for_empty_key() {
    // A record whose key already lives in the keyring (empty inline) has
    // nothing to migrate. It must NOT be reported as `Persisted` — an
    // empty key after a keyring outage means the secret is unavailable,
    // not verified present (Wes storage.rs:158).
    let store = FakeKeyStore::reachable();
    let record = record_with_key("");

    assert_eq!(migrate_inline_key(&store, &record), KeyMigration::Nothing);
    assert!(store.stored.borrow().is_empty());
}

#[test]
fn hydrate_fills_key_from_keyring_when_reachable() {
    // The normal keyring-backed case: an empty inline key is filled from
    // the keyring on load.
    let store =
        FakeKeyStore::reachable().with_key(&agent_keyring_name("agent-pubkey"), "nsec1stored");
    let mut records = vec![record_with_key("")];

    hydrate_keys_with(&store, &mut records);

    assert_eq!(records[0].private_key_nsec, "nsec1stored");
}

#[test]
fn hydrate_leaves_key_empty_on_keyring_outage() {
    // Outage edge (Wes storage.rs:158): when the keyring read ERRORS, the
    // key must be left empty — never silently treated as resolved — so the
    // spawn path refuses rather than launching the agent with no identity.
    let store = FakeKeyStore::unreachable();
    let mut records = vec![record_with_key("")];

    hydrate_keys_with(&store, &mut records);

    assert!(
        records[0].private_key_nsec.is_empty(),
        "an unreadable key must stay empty, not be fabricated"
    );
}

#[test]
fn spawn_refused_when_private_key_empty() {
    // The spawn path MUST refuse a record left empty by an outage/absence
    // before injecting an empty BUZZ_PRIVATE_KEY / NOSTR_PRIVATE_KEY — never
    // launch an agent with no identity (Wes storage.rs:158).
    let record = record_with_key("");
    assert!(
        super::spawn_key_refusal(&record).is_some(),
        "an agent with no private key must be refused"
    );
}

#[test]
fn keyless_build_names_the_keychain_and_the_fix_for_an_agent_it_cannot_read() {
    // An agent whose key an older build moved into the macOS Keychain is
    // unreadable in a build without a keyring. The refusal must say so and name
    // the fix, not blame a keyring that will never become reachable.
    let message = super::key_refusal_message("agentpubkey", false);
    assert!(message.contains("agentpubkey"));
    assert!(message.contains("Keychain"), "{message}");
    assert!(
        message.contains("Delete this agent and add it again"),
        "{message}"
    );
    assert!(!message.contains("unreachable"), "{message}");
    assert!(!message.contains('\u{2014}'), "no em dashes in user text");

    let keyring_message = super::key_refusal_message("agentpubkey", true);
    assert!(keyring_message.contains("keyring may be unreachable"));
    assert!(
        !keyring_message.contains('\u{2014}'),
        "no em dashes in user text"
    );
}

#[test]
fn spawn_allowed_when_private_key_present() {
    // A record carrying a key must not be blocked by the refusal guard.
    let record = record_with_key("nsec1realkey");
    assert!(super::spawn_key_refusal(&record).is_none());
}

#[test]
fn persist_agent_keys_issues_zero_writes_when_inline_keys_already_cleared() {
    // This is the dominant prompt-storm scenario: after the first successful
    // persist all inline copies are cleared, so subsequent saves (e.g. a
    // model change) must issue zero keychain writes. `migrate_inline_key`
    // returns `Nothing` for empty-key records, and `persist_agent_keys_with`
    // must propagate that guarantee — write_count stays at 0.
    let store = FakeKeyStore::reachable();
    // Records whose inline key is already blank (key lives in the keyring).
    let mut records = vec![record_with_key(""), record_with_key("")];

    persist_agent_keys_with(&store, &mut records);

    assert_eq!(
        *store.write_count.borrow(),
        0,
        "a save with no inline keys must issue zero keychain writes"
    );
}

#[test]
fn persist_agent_keys_writes_once_per_record_with_inline_key() {
    // A record carrying an inline key (e.g. first save, or keyring-outage
    // residue) must trigger exactly one write_and_verify per record — and
    // once persisted the inline copy is cleared so the next save is free.
    // Records use distinct pubkeys so each maps to a distinct keyring name,
    // verifying the "per record" behaviour rather than a single-key overwrite.
    let store = FakeKeyStore::reachable();
    let mut records = vec![
        record_with_pubkey_and_key("pubkey-agent-alpha", "nsec1key_a"),
        record_with_pubkey_and_key("pubkey-agent-beta", "nsec1key_b"),
    ];

    persist_agent_keys_with(&store, &mut records);

    assert_eq!(
        *store.write_count.borrow(),
        2,
        "each record with an inline key must trigger exactly one write"
    );
    // Verify the correct keyring name was used for each agent.
    assert_eq!(
        store
            .stored
            .borrow()
            .get(&agent_keyring_name("pubkey-agent-alpha"))
            .map(String::as_str),
        Some("nsec1key_a"),
    );
    assert_eq!(
        store
            .stored
            .borrow()
            .get(&agent_keyring_name("pubkey-agent-beta"))
            .map(String::as_str),
        Some("nsec1key_b"),
    );
    // After persist the inline copies are cleared — next save is zero-write.
    assert!(records[0].private_key_nsec.is_empty());
    assert!(records[1].private_key_nsec.is_empty());
}

fn write_log(content: &str) -> NamedTempFile {
    let mut file = NamedTempFile::new().expect("temp log");
    file.write_all(content.as_bytes()).expect("write log");
    file
}

/// The keyringless fallback write must land `0o600` from the write itself —
/// not a post-write `chmod` — so a crash in the umask window can never leave
/// plaintext agent nsecs world-readable (Wes storage.rs:239, SECURITY.md:90).
#[cfg(unix)]
#[test]
fn restricted_write_lands_owner_only_without_post_write_chmod() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("managed-agents.json");

    super::atomic_write_json_restricted(&path, br#"[{"private_key_nsec":"nsec1secret"}]"#)
        .expect("restricted write");

    let mode = std::fs::metadata(&path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "secret-bearing write must be owner-only");
    assert_eq!(
        std::fs::read_to_string(&path).expect("read back"),
        r#"[{"private_key_nsec":"nsec1secret"}]"#
    );
}

#[test]
fn meaningful_agent_error_from_log_promotes_wrapped_llm_auth() {
    let file =
        write_log("noise\nAgent reported error (code -32001): llm auth: 401 unauthorized: ...\n");
    let result = super::meaningful_agent_error_from_log(file.path()).unwrap();
    assert!(result.message.contains("llm auth"));
    assert_eq!(result.code, Some(-32001));
}

#[test]
fn meaningful_agent_error_from_log_reads_the_free_model_ended_exit() {
    // buzz-acp's last two lines when the Start free model has ended: its own
    // bare error line, then the `Error:` line printed for the returned error.
    let file = write_log(
        "noise\n\
         Agent reported error (code -32002): free model ended: opencode/deepseek-v4.1-flash-free\n\
         Error: Agent reported error (code -32002): free model ended: opencode/deepseek-v4.1-flash-free\n",
    );
    let result = super::meaningful_agent_error_from_log(file.path()).unwrap();
    assert_eq!(
        result.message,
        "Agent reported error (code -32002): free model ended: opencode/deepseek-v4.1-flash-free"
    );
    assert_eq!(result.code, Some(-32002));
}

#[test]
fn meaningful_agent_error_from_log_promotes_unwrapped_llm_auth() {
    let file = write_log("noise\nllm auth: denied\n");
    let result = super::meaningful_agent_error_from_log(file.path()).unwrap();
    assert_eq!(result.message, "Agent reported error: llm auth: denied");
    assert_eq!(result.code, Some(-32001));
}

#[test]
fn meaningful_agent_error_from_log_promotes_bare_model_not_found() {
    let file = write_log("noise\nllm model not found: (some-model) 404\n");
    let result = super::meaningful_agent_error_from_log(file.path()).unwrap();
    assert_eq!(
        result.message,
        "Agent reported error: llm model not found: (some-model) 404"
    );
    assert_eq!(result.code, Some(-32002));
}

#[test]
fn meaningful_agent_error_from_log_promotes_legacy_format() {
    let file = write_log("noise\nAgent reported error: llm: 500 internal\n");
    let result = super::meaningful_agent_error_from_log(file.path()).unwrap();
    assert_eq!(result.message, "Agent reported error: llm: 500 internal");
    assert_eq!(result.code, None);
}

#[test]
fn meaningful_agent_error_from_log_does_not_promote_midline_auth_text() {
    let file = write_log("noise before llm auth: denied\n");
    assert!(super::meaningful_agent_error_from_log(file.path()).is_none());
}

#[test]
fn strips_ansi_from_typical_tracing_line() {
    let input = "\x1b[2m2026-05-27T15:16:32\x1b[0m \x1b[32m INFO\x1b[0m \x1b[2mbuzz_acp\x1b[0m\x1b[2m:\x1b[0m starting";
    assert_eq!(
        strip_ansi_escapes::strip_str(input),
        "2026-05-27T15:16:32  INFO buzz_acp: starting"
    );
}

// ── harness-log selection tests ────────────────────────────────────────

const PUBKEY_A: &str = "aa11223344556677889900aabbccddeeff00112233445566778899aabbccddee";
const PUBKEY_B: &str = "bb11223344556677889900aabbccddeeff00112233445566778899aabbccddee";

/// Write `name` into `dir` and stamp it `age_secs` before now, so selection
/// order is asserted against explicit mtimes rather than write order.
fn write_log_in(dir: &Path, name: &str, age_secs: u64) {
    let path = dir.join(name);
    let file = File::create(&path).expect("create log");
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(age_secs))
        .expect("stamp mtime");
}

#[test]
fn newest_agent_log_prefers_pair_scoped_when_it_is_freshest() {
    let dir = tempfile::tempdir().expect("temp dir");
    write_log_in(dir.path(), &format!("{PUBKEY_A}.log"), 600);
    write_log_in(dir.path(), &format!("{PUBKEY_A}__cafe.log"), 5);

    assert_eq!(
        super::newest_agent_log_in_dir(dir.path(), PUBKEY_A),
        Some(dir.path().join(format!("{PUBKEY_A}__cafe.log")))
    );
}

#[test]
fn newest_agent_log_prefers_legacy_when_it_is_freshest() {
    let dir = tempfile::tempdir().expect("temp dir");
    write_log_in(dir.path(), &format!("{PUBKEY_A}.log"), 5);
    write_log_in(dir.path(), &format!("{PUBKEY_A}__cafe.log"), 600);

    assert_eq!(
        super::newest_agent_log_in_dir(dir.path(), PUBKEY_A),
        Some(dir.path().join(format!("{PUBKEY_A}.log"))),
        "mtime decides, not the filename shape"
    );
}

#[test]
fn newest_agent_log_finds_sole_pair_scoped_log() {
    let dir = tempfile::tempdir().expect("temp dir");
    write_log_in(dir.path(), &format!("{PUBKEY_A}__cafe.log"), 5);

    assert_eq!(
        super::newest_agent_log_in_dir(dir.path(), PUBKEY_A),
        Some(dir.path().join(format!("{PUBKEY_A}__cafe.log")))
    );
}

#[test]
fn newest_agent_log_picks_freshest_of_several_relays() {
    let dir = tempfile::tempdir().expect("temp dir");
    write_log_in(dir.path(), &format!("{PUBKEY_A}__aaa.log"), 900);
    write_log_in(dir.path(), &format!("{PUBKEY_A}__bbb.log"), 5);
    write_log_in(dir.path(), &format!("{PUBKEY_A}__ccc.log"), 300);

    assert_eq!(
        super::newest_agent_log_in_dir(dir.path(), PUBKEY_A),
        Some(dir.path().join(format!("{PUBKEY_A}__bbb.log")))
    );
}

#[test]
fn newest_agent_log_ignores_other_agents_and_non_log_files() {
    let dir = tempfile::tempdir().expect("temp dir");
    write_log_in(dir.path(), &format!("{PUBKEY_B}__cafe.log"), 1);
    write_log_in(dir.path(), &format!("{PUBKEY_A}__cafe.log.gz"), 2);
    write_log_in(dir.path(), &format!("{PUBKEY_A}__cafe.log"), 600);

    assert_eq!(
        super::newest_agent_log_in_dir(dir.path(), PUBKEY_A),
        Some(dir.path().join(format!("{PUBKEY_A}__cafe.log"))),
        "a fresher log belonging to another agent must never be selected"
    );
}

#[test]
fn newest_agent_log_is_none_when_agent_has_no_logs() {
    let dir = tempfile::tempdir().expect("temp dir");
    write_log_in(dir.path(), &format!("{PUBKEY_B}.log"), 1);

    assert_eq!(super::newest_agent_log_in_dir(dir.path(), PUBKEY_A), None);
}

#[test]
fn newest_agent_log_is_none_when_dir_is_missing() {
    let dir = tempfile::tempdir().expect("temp dir");
    let missing = dir.path().join("absent");

    assert_eq!(super::newest_agent_log_in_dir(&missing, PUBKEY_A), None);
}

#[test]
fn newest_agent_log_breaks_mtime_ties_deterministically() {
    let dir = tempfile::tempdir().expect("temp dir");
    write_log_in(dir.path(), &format!("{PUBKEY_A}__aaa.log"), 60);
    write_log_in(dir.path(), &format!("{PUBKEY_A}__bbb.log"), 60);

    assert_eq!(
        super::newest_agent_log_in_dir(dir.path(), PUBKEY_A),
        Some(dir.path().join(format!("{PUBKEY_A}__bbb.log"))),
        "equal mtimes must resolve to the same file on every read_dir order"
    );
}

#[test]
fn try_delete_agent_key_returns_result() {
    // Verify the result-returning seam exists and has the correct signature.
    // We cannot call it in default builds (system-keyring feature is on,
    // which accesses the real OS keychain and blocks in headless/CI). The
    // real keychain paths are integration-tested through the #[ignore]
    // tests in secret_store.rs; the rollback aggregation is tested in
    // team_snapshot::tests::rollback_aggregates_multiple_errors.
    let _: fn(&str) -> Result<(), String> = super::try_delete_agent_key;
}

// ── install logs ─────────────────────────────────────────────────────────────

/// Install output can carry registry tokens and proxy credentials a failing
/// installer echoed, and the file is written unattended. `0o600` must come from
/// the create itself: a post-write `chmod` leaves a window where the umask
/// decides, and a crash inside it leaves the log readable to other local users.
#[cfg(unix)]
#[test]
fn install_log_is_created_owner_only_without_post_write_chmod() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("install-goose.log");

    let mut file = super::open_install_log_file(&path).expect("open install log");
    file.write_all(b"npm ERR!\n").expect("write");

    let mode = std::fs::metadata(&path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600, "install logs must be owner-only");
}

/// A run starts a new current file and keeps the previous run as `.1`, so the
/// two runs are never mixed and the history on disk stays bounded at two.
#[test]
fn install_log_session_keeps_the_previous_run_as_dot_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("install-goose.log");

    let mut first = super::start_install_log_session(&path).expect("first session");
    first.write_all(b"run-one\n").expect("write");
    let mut second = super::start_install_log_session(&path).expect("second session");
    second.write_all(b"run-two\n").expect("write");

    assert_eq!(
        std::fs::read_to_string(&path).expect("read current"),
        "run-two\n",
        "the current file must hold only the newest run"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("install-goose.log.1")).expect("read .1"),
        "run-one\n",
        "the previous run must be preserved as .1"
    );
}

/// The third run must still rotate when `.1` already exists. Windows `rename`
/// does not replace its destination, so a rename-only rotation silently stops
/// working here and leaves the current file to grow across every later run —
/// the old `.1` is removed first precisely so this cannot happen. Runs on the
/// Windows target too: this is the path that fails there.
#[test]
fn install_log_session_replaces_an_existing_dot_one() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("install-goose.log");
    let rotated = dir.path().join("install-goose.log.1");
    // Seed the state a rename-only rotation cannot get out of: both files exist.
    std::fs::write(&path, b"previous-run\n").expect("seed current");
    std::fs::write(&rotated, b"ancient-run\n").expect("seed .1");

    let mut file = super::start_install_log_session(&path).expect("session");
    file.write_all(b"fresh-run\n").expect("write");

    assert_eq!(
        std::fs::read_to_string(&path).expect("read current"),
        "fresh-run\n",
        "the current file must restart even when .1 was already present"
    );
    assert_eq!(
        std::fs::read_to_string(&rotated).expect("read .1"),
        "previous-run\n",
        ".1 must be replaced by the run that just ended, not kept"
    );
}

/// Records written after the session starts append to it — a run's later
/// records must not erase its earlier ones.
#[test]
fn install_log_appends_within_a_session() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("install-goose.log");

    let mut session = super::start_install_log_session(&path).expect("session");
    session.write_all(b"header\n").expect("write");
    for record in ["first\n", "second\n"] {
        let mut file = super::open_install_log_file(&path).expect("open install log");
        file.write_all(record.as_bytes()).expect("write");
    }

    assert_eq!(
        std::fs::read_to_string(&path).expect("read back"),
        "header\nfirst\nsecond\n"
    );
}

/// A runtime id becomes part of a filename. Ids reach this from user-defined
/// custom harnesses as well as the catalog, so anything that could traverse or
/// escape the logs directory is rejected rather than sanitized — a rejected id
/// simply means no log, while a silently rewritten one could collide with
/// another runtime's log.
#[test]
fn install_log_filename_rejects_ids_that_would_escape_the_logs_dir() {
    for id in [
        "../../etc/passwd",
        "goose/../../evil",
        "sub/dir",
        "back\\slash",
        "with.dot",
        "",
    ] {
        assert!(
            super::install_log_filename(id).is_err(),
            "id {id:?} must not be accepted as a filename component"
        );
    }
}

/// Ordinary catalog and custom-harness ids are accepted — the guard must not
/// reject the ids it exists to serve.
#[test]
fn install_log_filename_accepts_ordinary_runtime_ids() {
    for id in ["goose", "claude-code", "buzz_agent", "codex2"] {
        assert_eq!(
            super::install_log_filename(id).expect("id must be usable in a log filename"),
            format!("install-{id}.log")
        );
    }
}

#[test]
fn scout_snapshot_migration_preserves_identity_and_custom_instructions() {
    let mut stock = record_with_pubkey_and_key("stock-public-identity", "");
    stock.persona_id = Some("builtin:fizz".to_string());
    stock.name = "Fizz".to_string();
    stock.system_prompt = Some(super::super::personas::SCOUT_LEGACY_SYSTEM_PROMPT.to_string());
    let mut custom = stock.clone();
    custom.pubkey = "custom-public-identity".to_string();
    custom.system_prompt = Some("My custom instructions".to_string());
    let mut records = vec![stock.clone(), custom.clone()];
    super::migrate_stock_scout_instances(&mut records);
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].pubkey, stock.pubkey);
    assert_eq!(records[0].relay_url, stock.relay_url);
    assert_eq!(records[0].name, "Scout");
    assert_eq!(
        records[0].system_prompt.as_deref(),
        Some(super::super::personas::SCOUT_SYSTEM_PROMPT.trim())
    );
    assert_eq!(records[1].name, custom.name);
    assert_eq!(records[1].system_prompt, custom.system_prompt);
}
