//! Postgres-backed proofs for the connect-time checks (P1-T16): a real test email and a real test
//! repository are made once, when a key is saved, and never again until the key changes.
//!
//! All of these are `#[ignore = "requires Postgres"]`: the Postgres lane runs them with
//! `--run-ignored ignored-only`. Run locally with `BUZZ_TEST_DATABASE_URL` set and
//! `--run-ignored all`.

use std::sync::Arc;
use std::time::Duration;

use chrono::{TimeZone, Utc};
use serde_json::{json, Value};
use sqlx::Row;

use super::email::EmailSendingCheck;
use super::github::{GithubCheck, PgRepoLog, RepoLog};
use super::probe::mock::{self, Answer, Mock};
use super::probe::{ConnectLookup, PgConnectLookup, CLAIMED_VERSION};
use super::{claim, run_claimed, save, Checks, ConnectionKind, ConnectionsState};
use crate::ss::test_support::{TestApp, TEST_SECRETS_KEK};

fn state_with(t: &TestApp, checks: Checks) -> ConnectionsState {
    ConnectionsState {
        pool: t.db.app.clone(),
        kek: Some(Arc::new(zeroize::Zeroizing::new(TEST_SECRETS_KEK))),
        checks: Arc::new(checks),
        check_timeout: Duration::from_secs(5),
    }
}

async fn github_mock() -> (String, Mock) {
    let (base, mock) = mock::start().await;
    mock.on(
        "POST /orgs/example-org/repos",
        Answer::json(201, json!({"full_name": "example-org/x"})),
    );
    mock.on("GET /orgs/example-org/repos", Answer::json(200, json!([])));
    (base, mock)
}

/// A check that ran again after the first one: make the account due, claim it, run it.
async fn run_again(state: &ConnectionsState, kind: ConnectionKind) {
    let claimed = claim(&state.pool, kind, 0.0)
        .await
        .expect("claim")
        .expect("the account is connected");
    run_claimed(state, &claimed).await.expect("run");
}

async fn detail(t: &TestApp, kind: &str) -> Option<Value> {
    sqlx::query("SELECT detail FROM ss_connections WHERE kind = $1")
        .bind(kind)
        .fetch_one(&t.db.owner)
        .await
        .expect("read the detail")
        .get("detail")
}

/// Guard: `PgConnectLookup` answers "yes" only for a key that was saved and has not passed a check,
/// and names the admin who saved it. Without the `detail IS NULL` test a check would send a test
/// email every 15 minutes.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_key_is_pending_until_its_first_pass_and_again_after_a_new_key() {
    let t = TestApp::new().await;
    let lookup = PgConnectLookup::new(t.db.app.clone());
    let kind = ConnectionKind::EmailSending;
    assert_eq!(
        lookup.pending(kind).await.expect("read"),
        None,
        "nothing saved yet"
    );

    let mut checks = Checks::new();
    checks = checks.with(Arc::new(EmailSendingCheck::read_only(
        "http://127.0.0.1:1",
        None,
    )));
    let state = state_with(&t, checks);
    save(
        &state,
        t.owner_admin.id,
        kind,
        Some("re_first_key_000000"),
        None,
    )
    .await
    .expect("save");
    let pending = lookup
        .pending(kind)
        .await
        .expect("read")
        .expect("pending after a save");
    assert_eq!(pending.admin_email, "ada@example.test");

    // A passing check fills `detail`, which ends the pending state.
    sqlx::query(
        "UPDATE ss_connections SET detail = '{\"domain\":\"example.test\"}' WHERE kind = $1",
    )
    .bind(kind.as_str())
    .execute(&t.db.owner)
    .await
    .expect("pass");
    assert_eq!(lookup.pending(kind).await.expect("read"), None);

    // A config-only save keeps it passed; a new key starts over.
    save(
        &state,
        t.owner_admin.id,
        kind,
        None,
        Some(&json!({"domain": "example.test"})),
    )
    .await
    .expect("config only");
    assert_eq!(lookup.pending(kind).await.expect("read"), None);
    save(
        &state,
        t.owner_admin.id,
        kind,
        Some("re_second_key_00000"),
        None,
    )
    .await
    .expect("new key");
    assert!(lookup.pending(kind).await.expect("read").is_some());
}

/// Guard: the GitHub connect proof is one POST, once per key; every later check only reads; the
/// repository name is kept on the row and written to the activity log.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn github_makes_the_test_repo_once_per_key_and_logs_its_name() {
    let t = TestApp::new().await;
    let (base, mock) = github_mock().await;
    let now = Arc::new(|| Utc.with_ymd_and_hms(2026, 12, 10, 12, 32, 5).unwrap());
    let check = GithubCheck::over_pool(&base, t.db.app.clone(), now);
    let state = state_with(&t, Checks::new().with(Arc::new(check)));
    let config = json!({"org": "example-org"});

    let claimed = save(
        &state,
        t.owner_admin.id,
        ConnectionKind::Github,
        Some("ghp_first_key_0123456789"),
        Some(&config),
    )
    .await
    .expect("save");
    run_claimed(&state, &claimed).await.expect("first run");
    assert_eq!(mock.count("POST"), 1);
    let d = detail(&t, "github").await.expect("detail");
    assert_eq!(d["testRepo"], "ss-connection-check-20261210-1432");
    let status: String =
        sqlx::query_scalar("SELECT status FROM ss_connections WHERE kind = 'github'")
            .fetch_one(&t.db.owner)
            .await
            .expect("status");
    assert_eq!(status, "healthy");

    // The activity log names the repository: the admin's save, then the system's proof.
    let lines = sqlx::query(
        "SELECT actor_kind, detail FROM audit_log \
         WHERE action = 'connection.connected' AND target_id = 'github' ORDER BY id",
    )
    .fetch_all(&t.db.owner)
    .await
    .expect("lines");
    assert_eq!(lines.len(), 2);
    let proof: Value = lines[1].get("detail");
    assert_eq!(lines[1].get::<String, _>("actor_kind"), "system");
    assert_eq!(proof["testRepo"], "ss-connection-check-20261210-1432");
    assert_eq!(proof["org"], "example-org");

    // Later checks only read.
    run_again(&state, ConnectionKind::Github).await;
    run_again(&state, ConnectionKind::Github).await;
    assert_eq!(mock.count("POST"), 1, "no second repository");
    assert_eq!(mock.count("GET"), 2);
    assert_eq!(mock.count("DELETE"), 0);
    let d = detail(&t, "github").await.expect("detail after the reads");
    assert_eq!(
        d["testRepo"], "ss-connection-check-20261210-1432",
        "the name stays on the row"
    );

    // A new key is proved again.
    let claimed = save(
        &state,
        t.owner_admin.id,
        ConnectionKind::Github,
        Some("ghp_second_key_012345678"),
        None,
    )
    .await
    .expect("new key");
    run_claimed(&state, &claimed).await.expect("run");
    assert_eq!(mock.count("POST"), 2);
}

/// Guard: the connect proof for email goes to the admin who connected it, once; the 15-minute check
/// after it sends nothing.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn email_sends_one_test_mail_to_the_connecting_admin_and_then_none() {
    let t = TestApp::new().await;
    let (base, mock) = mock::start().await;
    mock.on(
        "GET /domains",
        Answer::json(
            200,
            json!({"data": [{"name": "example.test", "status": "verified"}]}),
        ),
    );
    mock.on("POST /emails", Answer::json(200, json!({"id": "mail_1"})));
    let check = EmailSendingCheck::new(
        &base,
        Some("Signal Story <no-reply@example.test>".to_owned()),
        Arc::new(PgConnectLookup::new(t.db.app.clone())),
    );
    let state = state_with(&t, Checks::new().with(Arc::new(check)));

    let claimed = save(
        &state,
        t.owner_admin.id,
        ConnectionKind::EmailSending,
        Some("re_0123456789abcdefghij"),
        None,
    )
    .await
    .expect("save");
    run_claimed(&state, &claimed).await.expect("first run");
    let posts: Vec<_> = mock
        .requests()
        .into_iter()
        .filter(|r| r.method == "POST")
        .collect();
    assert_eq!(posts.len(), 1);
    let body: Value = serde_json::from_str(&posts[0].body).unwrap();
    assert_eq!(body["to"], json!(["ada@example.test"]));
    assert_eq!(body["subject"], "Signal Story test email");

    run_again(&state, ConnectionKind::EmailSending).await;
    run_again(&state, ConnectionKind::EmailSending).await;
    assert_eq!(mock.count("POST"), 1, "the scheduled check sends no mail");
    assert_eq!(mock.count("GET"), 3);
    let status: String =
        sqlx::query_scalar("SELECT status FROM ss_connections WHERE kind = 'email_sending'")
            .fetch_one(&t.db.owner)
            .await
            .expect("status");
    assert_eq!(status, "healthy");
}

/// A connect whose proof failed stays pending, so the next check tries the proof again (the failed
/// send made no mail, so nothing is sent twice).
#[tokio::test]
#[ignore = "requires Postgres"]
async fn a_failed_proof_is_tried_again_on_the_next_check() {
    let t = TestApp::new().await;
    let (base, mock) = mock::start().await;
    mock.on("POST /orgs/example-org/repos", Answer::json(403, json!({})));
    let now = Arc::new(|| Utc.with_ymd_and_hms(2026, 12, 10, 12, 32, 5).unwrap());
    let state = state_with(
        &t,
        Checks::new().with(Arc::new(GithubCheck::over_pool(
            &base,
            t.db.app.clone(),
            now,
        ))),
    );
    let claimed = save(
        &state,
        t.owner_admin.id,
        ConnectionKind::Github,
        Some("ghp_first_key_0123456789"),
        Some(&json!({"org": "example-org"})),
    )
    .await
    .expect("save");
    run_claimed(&state, &claimed).await.expect("run");
    run_again(&state, ConnectionKind::Github).await;
    assert_eq!(
        mock.count("POST"),
        2,
        "still pending, so it tries to make the repo again"
    );
    assert_eq!(mock.count("GET"), 0);
    let code: Option<String> =
        sqlx::query_scalar("SELECT last_error_code FROM ss_connections WHERE kind = 'github'")
            .fetch_one(&t.db.owner)
            .await
            .expect("code");
    assert_eq!(code.as_deref(), Some("cannot_create_repos"));
}

/// Guard: the proof is claimed in one statement. The first claim wins and leaves a mark, the second
/// finds nothing; a refused proof is given back (`None`), a passed one is kept as the detail.
/// Without the mark an aborted check would repeat the real email or repository.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_connect_proof_is_claimed_once_and_settled_by_the_provider_answer() {
    let t = TestApp::new().await;
    let lookup = PgConnectLookup::new(t.db.app.clone());
    let kind = ConnectionKind::Github;
    let state = state_with(&t, Checks::new());
    let saved = save(
        &state,
        t.owner_admin.id,
        kind,
        Some("ghp_first_key_0123456789"),
        Some(&json!({"org": "example-org"})),
    )
    .await
    .expect("save");

    assert!(lookup.begin_proof(kind).await.expect("claim").is_some());
    assert!(
        lookup.begin_proof(kind).await.expect("claim").is_none(),
        "a second claim finds the mark"
    );
    assert_eq!(lookup.pending(kind).await.expect("read"), None);
    assert_eq!(
        detail(&t, "github").await,
        Some(json!({"proof": "started", "version": saved.version}))
    );

    // The provider refused: the proof is given back and can be claimed again.
    lookup.finish_proof(kind, None).await.expect("give back");
    assert_eq!(detail(&t, "github").await, None);
    assert!(lookup.begin_proof(kind).await.expect("claim").is_some());

    // The provider acted: the proof is kept as the detail.
    lookup
        .finish_proof(kind, Some(json!({"org": "example-org", "testRepo": "r1"})))
        .await
        .expect("settle");
    assert_eq!(
        detail(&t, "github").await,
        Some(json!({"org": "example-org", "testRepo": "r1"}))
    );
    assert!(lookup.begin_proof(kind).await.expect("claim").is_none());
    // Settling again changes nothing: only the account's own mark is rewritten.
    lookup.finish_proof(kind, None).await.expect("no-op");
    assert_eq!(
        detail(&t, "github").await,
        Some(json!({"org": "example-org", "testRepo": "r1"}))
    );
}

/// Guard: GitHub never answers the connect POST, so nobody knows if the repository was made. The
/// next checks must not POST again. Without the mark each retry makes another private repository.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_aborted_github_proof_is_not_repeated() {
    let t = TestApp::new().await;
    let (base, mock) = mock::start().await;
    mock.on("POST /orgs/example-org/repos", Answer::hang());
    mock.on("GET /orgs/example-org/repos", Answer::json(200, json!([])));
    let now = Arc::new(|| Utc.with_ymd_and_hms(2026, 12, 10, 12, 32, 5).unwrap());
    let mut state = state_with(
        &t,
        Checks::new().with(Arc::new(GithubCheck::over_pool(
            &base,
            t.db.app.clone(),
            now,
        ))),
    );
    state.check_timeout = Duration::from_millis(700);
    let claimed = save(
        &state,
        t.owner_admin.id,
        ConnectionKind::Github,
        Some("ghp_first_key_0123456789"),
        Some(&json!({"org": "example-org"})),
    )
    .await
    .expect("save");
    run_claimed(&state, &claimed).await.expect("aborted run");
    assert_eq!(mock.count("POST"), 1);
    run_again(&state, ConnectionKind::Github).await;
    run_again(&state, ConnectionKind::Github).await;
    assert_eq!(mock.count("POST"), 1, "no second repository");
    assert_eq!(mock.count("GET"), 2);
}

/// Same for email: a send that is never answered is not sent again.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_aborted_email_proof_is_not_repeated() {
    let t = TestApp::new().await;
    let (base, mock) = mock::start().await;
    mock.on(
        "GET /domains",
        Answer::json(
            200,
            json!({"data": [{"name": "example.test", "status": "verified"}]}),
        ),
    );
    mock.on("POST /emails", Answer::hang());
    let check = EmailSendingCheck::new(
        &base,
        Some("Signal Story <no-reply@example.test>".to_owned()),
        Arc::new(PgConnectLookup::new(t.db.app.clone())),
    );
    let mut state = state_with(&t, Checks::new().with(Arc::new(check)));
    state.check_timeout = Duration::from_millis(700);
    let claimed = save(
        &state,
        t.owner_admin.id,
        ConnectionKind::EmailSending,
        Some("re_0123456789abcdefghij"),
        None,
    )
    .await
    .expect("save");
    run_claimed(&state, &claimed).await.expect("aborted run");
    run_again(&state, ConnectionKind::EmailSending).await;
    assert_eq!(mock.count("POST"), 1, "no second test email");
}

/// Guard (generation fence): a check that belongs to an old key can neither start a proof for the
/// key saved after it nor clear that key's mark. Without the version in the mark and in the
/// statements, an old key's refused proof clears the new key's mark and a third pass POSTs again
/// while the new key's own proof is still in flight.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn an_old_keys_proof_cannot_start_or_clear_a_new_keys_proof() {
    let t = TestApp::new().await;
    let lookup = PgConnectLookup::new(t.db.app.clone());
    let kind = ConnectionKind::Github;
    let state = state_with(&t, Checks::new());
    let config = json!({"org": "example-org"});
    let old = save(
        &state,
        t.owner_admin.id,
        kind,
        Some("ghp_first_key_0123456789"),
        Some(&config),
    )
    .await
    .expect("save")
    .version;
    assert!(CLAIMED_VERSION
        .scope(old, lookup.begin_proof(kind))
        .await
        .expect("claim")
        .is_some());

    // A new key is saved while the old key's check is still running.
    let new = save(
        &state,
        t.owner_admin.id,
        kind,
        Some("ghp_second_key_012345678"),
        None,
    )
    .await
    .expect("new key")
    .version;
    assert!(new > old);
    assert!(
        CLAIMED_VERSION
            .scope(old, lookup.begin_proof(kind))
            .await
            .expect("claim")
            .is_none(),
        "the old key's check cannot start the new key's proof"
    );
    assert!(CLAIMED_VERSION
        .scope(new, lookup.begin_proof(kind))
        .await
        .expect("claim")
        .is_some());

    // The old key's proof was refused: its give-back leaves the new key's mark alone.
    CLAIMED_VERSION
        .scope(old, lookup.finish_proof(kind, None))
        .await
        .expect("old give-back");
    assert_eq!(
        detail(&t, "github").await,
        Some(json!({"proof": "started", "version": new}))
    );
    // And the old key's settlement cannot write over it either.
    CLAIMED_VERSION
        .scope(
            old,
            lookup.finish_proof(kind, Some(json!({"org": "example-org", "testRepo": "old"}))),
        )
        .await
        .expect("old settle");
    assert_eq!(
        detail(&t, "github").await,
        Some(json!({"proof": "started", "version": new}))
    );
    // The new key's own answer does clear it.
    CLAIMED_VERSION
        .scope(new, lookup.finish_proof(kind, None))
        .await
        .expect("new give-back");
    assert_eq!(detail(&t, "github").await, None);
}

/// Guard: the proof and its activity line are one transaction. If the line cannot be written the
/// proof is not settled either (the mark stays, so no second repository), and when it can both land.
#[tokio::test]
#[ignore = "requires Postgres"]
async fn the_github_proof_and_its_line_are_written_together_or_not_at_all() {
    let t = TestApp::new().await;
    let lookup = PgConnectLookup::new(t.db.app.clone());
    let kind = ConnectionKind::Github;
    let state = state_with(&t, Checks::new());
    let saved = save(
        &state,
        t.owner_admin.id,
        kind,
        Some("ghp_first_key_0123456789"),
        Some(&json!({"org": "example-org"})),
    )
    .await
    .expect("save");
    assert!(lookup.begin_proof(kind).await.expect("claim").is_some());
    let mark = Some(json!({"proof": "started", "version": saved.version}));
    let log = PgRepoLog::new(t.db.app.clone());
    let proof = json!({"org": "example-org", "testRepo": "r1"});
    let system_lines = || async {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM audit_log \
             WHERE action = 'connection.connected' AND actor_kind = 'system'",
        )
        .fetch_one(&t.db.owner)
        .await
        .expect("count the lines")
    };

    // The line cannot be written: nothing of the proof is.
    sqlx::query(
        "CREATE FUNCTION ss_test_refuse_line() RETURNS trigger LANGUAGE plpgsql \
         AS $$ BEGIN RAISE EXCEPTION 'refused'; END $$",
    )
    .execute(&t.db.owner)
    .await
    .expect("function");
    sqlx::query(
        "CREATE TRIGGER ss_test_refuse_line BEFORE INSERT ON audit_log FOR EACH ROW \
         WHEN (NEW.action = 'connection.connected') EXECUTE FUNCTION ss_test_refuse_line()",
    )
    .execute(&t.db.owner)
    .await
    .expect("trigger");
    assert!(log.created("example-org", "r1", &proof).await.is_err());
    assert_eq!(
        detail(&t, "github").await,
        mark,
        "the proof was not settled"
    );
    assert_eq!(system_lines().await, 0);

    // The line can be written: both land.
    sqlx::query("DROP TRIGGER ss_test_refuse_line ON audit_log")
        .execute(&t.db.owner)
        .await
        .expect("drop the trigger");
    log.created("example-org", "r1", &proof)
        .await
        .expect("both written");
    assert_eq!(detail(&t, "github").await, Some(proof));
    assert_eq!(system_lines().await, 1);
}
