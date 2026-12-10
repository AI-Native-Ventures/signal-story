//! The GitHub check.
//!
//! * **On connect** (the saved key has not passed a check yet): create one private repository in
//!   the organisation, `ss-connection-check-<yyyymmdd-hhmm>` (Johannesburg time), described
//!   "Created by Signal Story to prove the GitHub connection. Safe to delete." That is the only
//!   proof that the key may create repositories. Signal Story never deletes anything: the name is
//!   kept in the check's detail (shown on the screen) and written to the activity log.
//! * **Every check after that**: `GET /orgs/{org}/repos?per_page=1` must answer 200.
//!
//! The organisation is the connection's saved config, `{"org": "example-org"}`.
//!
//! Failure codes: `token_rejected`, `cannot_create_repos`, `org_not_found`, `unreachable`,
//! `base_url_invalid`.
//!
//! Cost shape: one request per check, one more on connect; the database work is the primary-key
//! read in [`probe::PgConnectLookup`] and, on a successful connect, one activity line.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;

use super::probe::{self, ConnectLookup, PgConnectLookup, Reply};
use super::{CheckResult, ConnectionKind, HealthCheck};
use crate::ss::activity::{self, Actor, Entry, Target};

/// GitHub's API.
pub const DEFAULT_BASE: &str = "https://api.github.com";
/// The variable that points the check somewhere else (tests).
pub const BASE_VAR: &str = "SS_GITHUB_API_BASE";

/// The description of the repository made on connect: the words the spec gives.
pub const TEST_REPO_DESCRIPTION: &str =
    "Created by Signal Story to prove the GitHub connection. Safe to delete.";

const API_VERSION: &str = "2022-11-28";

/// Where "now" comes from (a test fixes it).
pub type NowFn = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

/// Records a test repository that was made: the activity line and the settled proof, together. A
/// seam so the HTTP tests need no database.
#[async_trait]
pub trait RepoLog: Send + Sync {
    /// Record that `repo` was created in `org` and keep `detail` as the settled proof, in one
    /// transaction: both happen or neither does. An error means neither was written.
    async fn created(&self, org: &str, repo: &str, detail: &Value) -> Result<(), String>;
}

pub(super) struct PgRepoLog {
    pool: PgPool,
}

impl PgRepoLog {
    pub(super) fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl RepoLog for PgRepoLog {
    async fn created(&self, org: &str, repo: &str, detail: &Value) -> Result<(), String> {
        {
            // Only the kind of a database error leaves this function (see `probe::error_kind`).
            let kind = |e: sqlx::Error| probe::error_kind(&e).to_owned();
            let mut tx = self.pool.begin().await.map_err(kind)?;
            // The proof is kept in the same transaction as its line, so neither can be left without the other.
            probe::settle_proof(&mut tx, ConnectionKind::Github, Some(detail))
                .await
                .map_err(kind)?;
            // The existing line for this: a connection was connected. `keyChanged` is false
            // because this line is the proof, not the save; `testRepo` names what was made.
            activity::record(
                &mut tx,
                Entry {
                    actor: Actor::system(),
                    action: "connection.connected",
                    target: Target::new("connection", ConnectionKind::Github.as_str()),
                    details: json!({
                        "kind": ConnectionKind::Github.as_str(),
                        "keyChanged": false,
                        "org": org,
                        "testRepo": repo,
                    }),
                },
            )
            .await
            .map_err(|_| "activity".to_owned())?;
            tx.commit().await.map_err(kind)
        }
    }
}

/// Checks the GitHub organisation.
pub struct GithubCheck {
    base: Option<String>,
    timeout: Duration,
    lookup: Arc<dyn ConnectLookup>,
    log: Arc<dyn RepoLog>,
    now: NowFn,
}

impl GithubCheck {
    /// A check against `base`, with the given seams.
    pub fn new(
        base: &str,
        lookup: Arc<dyn ConnectLookup>,
        log: Arc<dyn RepoLog>,
        now: NowFn,
    ) -> Self {
        Self {
            base: probe::valid_base(base),
            timeout: probe::REQUEST_TIMEOUT,
            lookup,
            log,
            now,
        }
    }

    /// A check over the `ss_app` pool against `base`, reading the time from `now`.
    pub fn over_pool(base: &str, pool: PgPool, now: NowFn) -> Self {
        Self::new(
            base,
            Arc::new(PgConnectLookup::new(pool.clone())),
            Arc::new(PgRepoLog::new(pool)),
            now,
        )
    }

    /// The deployed check over the `ss_app` pool.
    pub fn from_pool(pool: PgPool) -> Arc<dyn HealthCheck> {
        let mut check = Self::over_pool(DEFAULT_BASE, pool, Arc::new(Utc::now));
        check.base = probe::base_from_env(BASE_VAR, DEFAULT_BASE);
        Arc::new(check)
    }

    #[cfg(test)]
    fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

/// `ss-connection-check-20261210-1432`: the Johannesburg date and time, to the minute. Johannesburg
/// has no daylight saving, so adding two hours to UTC is exact.
pub fn test_repo_name(at: DateTime<Utc>) -> String {
    let johannesburg = at + chrono::Duration::hours(2);
    format!("ss-connection-check-{}", johannesburg.format("%Y%m%d-%H%M"))
}

fn failed(code: &str) -> CheckResult {
    CheckResult::Failed {
        code: code.to_owned(),
    }
}

fn github_request(
    client: &reqwest::Client,
    method: reqwest::Method,
    url: impl reqwest::IntoUrl,
    token: &str,
) -> reqwest::RequestBuilder {
    client
        .request(method, url)
        .bearer_auth(token)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", API_VERSION)
}

#[async_trait]
impl HealthCheck for GithubCheck {
    fn kind(&self) -> ConnectionKind {
        ConnectionKind::Github
    }

    async fn check(&self, secret: Option<&str>, config: &Value) -> CheckResult {
        let Some(base) = &self.base else {
            return failed("base_url_invalid");
        };
        let Some(token) = secret else {
            return failed("token_rejected");
        };
        let org = config
            .get("org")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default();
        if !probe::is_plain_name(org, 100) {
            return failed("org_not_found");
        }
        let Some(client) = probe::client(self.timeout) else {
            return failed("unreachable");
        };

        // The proof is claimed in one statement, so an aborted pass is not repeated (see
        // `ConnectLookup::begin_proof`). A database that cannot answer is a failed check, not "no proof due".
        match self.lookup.begin_proof(ConnectionKind::Github).await {
            Err(_) => return failed("check_failed"),
            Ok(Some(_)) => return self.prove_by_creating(base, &client, token, org).await,
            Ok(None) => {}
        }

        let reply = probe::send(github_request(
            &client,
            reqwest::Method::GET,
            format!("{base}/orgs/{org}/repos?per_page=1"),
            token,
        ))
        .await;
        match reply {
            Reply::Unreachable => failed("unreachable"),
            Reply::Answered { status, .. } => match status {
                200 => {
                    // The repository made at connect time stays on the row, so the screen can keep naming it.
                    // A read that failed must not drop the name for good: the check fails instead.
                    let kept = match self.lookup.kept(ConnectionKind::Github, "testRepo").await {
                        Ok(kept) => kept,
                        Err(_) => return failed("check_failed"),
                    };
                    CheckResult::Ok {
                        detail: match kept {
                            Some(name) => json!({"org": org, "testRepo": name}),
                            None => json!({"org": org}),
                        },
                    }
                }
                404 => failed("org_not_found"),
                s if probe::is_outage(s) => failed("unreachable"),
                _ => failed("token_rejected"),
            },
        }
    }
}

impl GithubCheck {
    /// The connect proof: make the private test repository. Exactly one POST, never a delete.
    async fn prove_by_creating(
        &self,
        base: &str,
        client: &reqwest::Client,
        token: &str,
        org: &str,
    ) -> CheckResult {
        let name = test_repo_name((self.now)());
        let (reply, not_sent) = probe::send_reporting(
            github_request(
                client,
                reqwest::Method::POST,
                format!("{base}/orgs/{org}/repos"),
                token,
            )
            .json(&json!({
                "name": name,
                "description": TEST_REPO_DESCRIPTION,
                "private": true,
            })),
        )
        .await;
        let Reply::Answered { status, .. } = reply else {
            // The connection could not even be made: nothing reached GitHub, so it made nothing, and the
            // mark is given back so the proof runs on the next pass. Any other silence (a timeout after
            // the connection, a dropped answer): nobody knows if GitHub made the repository, so the mark
            // stays and a retry makes no second one.
            if not_sent
                && self
                    .lookup
                    .finish_proof(ConnectionKind::Github, None)
                    .await
                    .is_err()
            {
                return failed("check_failed");
            }
            return failed("unreachable");
        };
        if status == 201 {
            let detail = json!({"org": org, "testRepo": name});
            // The proof and its activity line are written together. If that fails the mark stays (no
            // second repository is made) and the check fails.
            return match self.log.created(org, &name, &detail).await {
                Ok(()) => CheckResult::Ok { detail },
                Err(kind) => {
                    tracing::error!(kind = %kind, "could not record the GitHub test repository");
                    failed("check_failed")
                }
            };
        }
        // GitHub answered and made nothing: clear the mark so the proof is tried again.
        if self
            .lookup
            .finish_proof(ConnectionKind::Github, None)
            .await
            .is_err()
        {
            return failed("check_failed");
        }
        match status {
            401 => failed("token_rejected"),
            404 => failed("org_not_found"),
            s if probe::is_outage(s) => failed("unreachable"),
            _ => failed("cannot_create_repos"),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use chrono::TimeZone;

    use super::super::probe::mock::{self, Answer};
    use super::super::probe::{Connecting, FixedConnect, LookupError};
    use super::*;

    const TOKEN: &str = "ghp_0123456789abcdefghijklmnopqrstuv";

    #[derive(Default)]
    struct FakeLog(Mutex<Vec<(String, String)>>);

    #[async_trait]
    impl RepoLog for FakeLog {
        async fn created(&self, org: &str, repo: &str, _: &Value) -> Result<(), String> {
            self.0
                .lock()
                .expect("log")
                .push((org.to_owned(), repo.to_owned()));
            Ok(())
        }
    }

    fn fixed_now() -> NowFn {
        // 12:32 UTC is 14:32 in Johannesburg.
        Arc::new(|| Utc.with_ymd_and_hms(2026, 12, 10, 12, 32, 5).unwrap())
    }

    fn check(base: &str, connecting: bool) -> (GithubCheck, Arc<FakeLog>) {
        let lookup = FixedConnect(connecting.then(|| Connecting {
            admin_email: "ada@example.test".to_owned(),
        }));
        let log = Arc::new(FakeLog::default());
        (
            GithubCheck::new(base, Arc::new(lookup), log.clone(), fixed_now()),
            log,
        )
    }

    fn config() -> Value {
        json!({"org": "example-org"})
    }

    #[test]
    fn the_repo_name_is_the_johannesburg_minute() {
        let at = Utc.with_ymd_and_hms(2026, 12, 10, 12, 32, 59).unwrap();
        assert_eq!(test_repo_name(at), "ss-connection-check-20261210-1432");
        let late = Utc.with_ymd_and_hms(2026, 12, 31, 22, 5, 0).unwrap();
        assert_eq!(test_repo_name(late), "ss-connection-check-20270101-0005");
    }

    #[tokio::test]
    async fn connect_creates_one_private_repo_and_deletes_nothing() {
        let (base, mock) = mock::start().await;
        mock.on(
            "POST /orgs/example-org/repos",
            Answer::json(201, json!({"full_name": "example-org/x"})),
        );
        let (check, log) = check(&base, true);
        let result = check.check(Some(TOKEN), &config()).await;
        assert_eq!(
            result,
            CheckResult::Ok {
                detail: json!({"org": "example-org", "testRepo": "ss-connection-check-20261210-1432"})
            }
        );
        let seen = mock.requests();
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert_eq!(seen[0].method, "POST");
        assert_eq!(seen[0].uri, "/orgs/example-org/repos");
        let body: Value = serde_json::from_str(&seen[0].body).unwrap();
        assert_eq!(body["private"], json!(true));
        assert_eq!(body["name"], "ss-connection-check-20261210-1432");
        assert_eq!(body["description"], TEST_REPO_DESCRIPTION);
        assert_eq!(mock.count("DELETE"), 0);
        assert_eq!(
            log.0.lock().unwrap().clone(),
            vec![(
                "example-org".to_owned(),
                "ss-connection-check-20261210-1432".to_owned()
            )]
        );
    }

    #[tokio::test]
    async fn after_connect_the_check_only_reads() {
        let (base, mock) = mock::start().await;
        mock.on("GET /orgs/example-org/repos", Answer::json(200, json!([])));
        let (check, log) = check(&base, false);
        let result = check.check(Some(TOKEN), &config()).await;
        assert_eq!(
            result,
            CheckResult::Ok {
                detail: json!({"org": "example-org"})
            }
        );
        let seen = mock.requests();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].method, "GET");
        assert_eq!(seen[0].uri, "/orgs/example-org/repos?per_page=1");
        assert_eq!(mock.count("POST") + mock.count("DELETE"), 0);
        assert!(log.0.lock().unwrap().is_empty());
    }

    /// A lookup that remembers the repository made at connect time.
    struct Remembers;

    #[async_trait]
    impl ConnectLookup for Remembers {
        async fn pending(
            &self,
            _kind: ConnectionKind,
        ) -> Result<Option<super::super::probe::Connecting>, LookupError> {
            Ok(None)
        }
        async fn kept(
            &self,
            _kind: ConnectionKind,
            field: &str,
        ) -> Result<Option<String>, LookupError> {
            Ok((field == "testRepo").then(|| "ss-connection-check-20261210-1432".to_owned()))
        }
    }

    #[tokio::test]
    async fn the_read_check_keeps_naming_the_test_repo() {
        let (base, mock) = mock::start().await;
        mock.on("GET /orgs/example-org/repos", Answer::json(200, json!([])));
        let check = GithubCheck::new(
            &base,
            Arc::new(Remembers),
            Arc::new(FakeLog::default()),
            fixed_now(),
        );
        assert_eq!(
            check.check(Some(TOKEN), &config()).await,
            CheckResult::Ok {
                detail: json!({"org": "example-org", "testRepo": "ss-connection-check-20261210-1432"})
            }
        );
    }

    struct FailingLog;

    #[async_trait]
    impl RepoLog for FailingLog {
        async fn created(&self, _: &str, _: &str, _: &Value) -> Result<(), String> {
            Err("database".to_owned())
        }
    }

    /// Guard: an activity line that could not be written fails the check, so the connect is not
    /// reported as proven with its only record missing.
    #[tokio::test]
    async fn a_lost_activity_line_fails_the_check() {
        let (base, mock) = mock::start().await;
        mock.on(
            "POST /orgs/example-org/repos",
            Answer::json(201, json!({"full_name": "example-org/x"})),
        );
        let lookup = FixedConnect(Some(Connecting {
            admin_email: "ada@example.test".to_owned(),
        }));
        let check = GithubCheck::new(&base, Arc::new(lookup), Arc::new(FailingLog), fixed_now());
        assert_eq!(
            check.check(Some(TOKEN), &config()).await,
            failed("check_failed")
        );
        assert_eq!(mock.count("POST"), 1);
    }

    /// Guard: when the connection to GitHub cannot be made, nothing was sent, so the proof is given
    /// back and the next pass makes the repository. Without it the key would later read healthy
    /// without ever having been proved.
    #[tokio::test]
    async fn a_connection_that_could_not_be_made_gives_the_proof_back() {
        let lookup = Arc::new(super::super::probe::RecordingProof::new(false));
        let check = GithubCheck::new(
            "http://127.0.0.1:1",
            lookup.clone(),
            Arc::new(FakeLog::default()),
            fixed_now(),
        );
        assert_eq!(
            check.check(Some(TOKEN), &config()).await,
            failed("unreachable")
        );
        assert_eq!(*lookup.finished.lock().unwrap(), vec![None]);
    }

    /// Guard: silence after the connection was made keeps the mark (nobody knows if GitHub acted).
    #[tokio::test]
    async fn silence_after_the_connection_keeps_the_proof_mark() {
        let (base, mock) = mock::start().await;
        mock.on("POST /orgs/example-org/repos", Answer::hang());
        let lookup = Arc::new(super::super::probe::RecordingProof::new(false));
        let check = GithubCheck::new(
            &base,
            lookup.clone(),
            Arc::new(FakeLog::default()),
            fixed_now(),
        )
        .with_timeout(Duration::from_millis(300));
        assert_eq!(
            check.check(Some(TOKEN), &config()).await,
            failed("unreachable")
        );
        assert!(lookup.finished.lock().unwrap().is_empty());
    }

    /// Guard: giving the proof back failed, so the check fails (the mark would skip the proof for good).
    #[tokio::test]
    async fn a_proof_that_cannot_be_given_back_fails_the_check() {
        let lookup = Arc::new(super::super::probe::RecordingProof::new(true));
        let check = GithubCheck::new(
            "http://127.0.0.1:1",
            lookup,
            Arc::new(FakeLog::default()),
            fixed_now(),
        );
        assert_eq!(
            check.check(Some(TOKEN), &config()).await,
            failed("check_failed")
        );
    }

    struct KeptDown;

    #[async_trait]
    impl ConnectLookup for KeptDown {
        async fn pending(
            &self,
            _: ConnectionKind,
        ) -> Result<Option<super::super::probe::Connecting>, LookupError> {
            Ok(None)
        }
        async fn kept(&self, _: ConnectionKind, _: &str) -> Result<Option<String>, LookupError> {
            Err(LookupError("database".to_owned()))
        }
    }

    /// Guard: a failed read of the kept repository name is a failed check, not a healthy answer
    /// that quietly drops the name.
    #[tokio::test]
    async fn a_failed_read_of_the_kept_repo_fails_the_check() {
        let (base, mock) = mock::start().await;
        mock.on("GET /orgs/example-org/repos", Answer::json(200, json!([])));
        let check = GithubCheck::new(
            &base,
            Arc::new(KeptDown),
            Arc::new(FakeLog::default()),
            fixed_now(),
        );
        assert_eq!(
            check.check(Some(TOKEN), &config()).await,
            failed("check_failed")
        );
    }

    struct PendingDown;

    #[async_trait]
    impl ConnectLookup for PendingDown {
        async fn pending(
            &self,
            _: ConnectionKind,
        ) -> Result<Option<super::super::probe::Connecting>, LookupError> {
            Err(LookupError("database".to_owned()))
        }
    }

    /// Guard: when the database cannot say whether the proof is due, nothing is asked of GitHub.
    #[tokio::test]
    async fn a_database_that_cannot_answer_makes_no_request() {
        let (base, mock) = mock::start().await;
        let check = GithubCheck::new(
            &base,
            Arc::new(PendingDown),
            Arc::new(FakeLog::default()),
            fixed_now(),
        );
        assert_eq!(
            check.check(Some(TOKEN), &config()).await,
            failed("check_failed")
        );
        assert!(mock.requests().is_empty());
    }

    #[tokio::test]
    async fn every_failure_has_its_code() {
        let cases: [(bool, u16, &str); 11] = [
            (true, 401, "token_rejected"),
            (true, 403, "cannot_create_repos"),
            (true, 422, "cannot_create_repos"),
            (true, 404, "org_not_found"),
            (true, 502, "unreachable"),
            (false, 401, "token_rejected"),
            (false, 403, "token_rejected"),
            (false, 404, "org_not_found"),
            (false, 500, "unreachable"),
            (false, 429, "unreachable"),
            (true, 429, "unreachable"),
        ];
        for (connecting, status, code) in cases {
            let (base, mock) = mock::start().await;
            let route = if connecting {
                "POST /orgs/example-org/repos"
            } else {
                "GET /orgs/example-org/repos"
            };
            mock.on(route, Answer::json(status, json!({"message": "no"})));
            let (check, log) = check(&base, connecting);
            let result = check.check(Some(TOKEN), &config()).await;
            assert_eq!(
                result,
                failed(code),
                "connecting={connecting} status={status}"
            );
            assert!(
                log.0.lock().unwrap().is_empty(),
                "nothing is logged on failure"
            );
        }
    }

    #[tokio::test]
    async fn an_odd_or_missing_org_is_not_found_without_asking() {
        let (base, mock) = mock::start().await;
        let (check, _) = check(&base, true);
        for config in [
            json!({}),
            json!({"org": ""}),
            json!({"org": "a/b"}),
            json!({"org": "a?b=c"}),
            json!({"org": "../x"}),
        ] {
            let result = check.check(Some(TOKEN), &config).await;
            assert_eq!(result, failed("org_not_found"), "{config}");
        }
        assert!(mock.requests().is_empty());
    }

    #[tokio::test]
    async fn ten_seconds_without_an_answer_is_unreachable() {
        let (base, mock) = mock::start().await;
        mock.on("GET /orgs/example-org/repos", Answer::hang());
        let (c, _) = check(&base, false);
        let c = c.with_timeout(Duration::from_millis(200));
        let started = std::time::Instant::now();
        assert_eq!(c.check(Some(TOKEN), &config()).await, failed("unreachable"));
        assert!(started.elapsed() < Duration::from_secs(5));
        let (real, _) = check(&base, false);
        assert_eq!(real.timeout, Duration::from_secs(10));
    }

    #[tokio::test]
    async fn the_token_is_never_in_a_url_or_a_body() {
        for connecting in [true, false] {
            let (base, mock) = mock::start().await;
            mock.on("POST /orgs/example-org/repos", Answer::json(201, json!({})));
            mock.on("GET /orgs/example-org/repos", Answer::json(200, json!([])));
            let (check, _) = check(&base, connecting);
            check.check(Some(TOKEN), &config()).await;
            let seen = mock.requests();
            assert_eq!(seen.len(), 1);
            assert!(!seen[0].uri.contains(TOKEN));
            assert!(!seen[0].body.contains(TOKEN));
            assert_eq!(
                seen[0].headers.get("authorization").map(String::as_str),
                Some(format!("Bearer {TOKEN}").as_str())
            );
            assert!(seen[0].headers.contains_key("user-agent"));
        }
    }

    #[tokio::test]
    async fn a_refused_connection_is_unreachable() {
        let (c, _) = check("http://127.0.0.1:1", false);
        assert_eq!(c.check(Some(TOKEN), &config()).await, failed("unreachable"));
    }

    #[tokio::test]
    async fn a_bad_base_makes_no_request_and_fails_closed() {
        let (c, _) = check("http://api.example.test", false);
        assert_eq!(
            c.check(Some(TOKEN), &config()).await,
            failed("base_url_invalid")
        );
    }
}
