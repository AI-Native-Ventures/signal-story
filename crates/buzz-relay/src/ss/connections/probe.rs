//! What every connection check shares: one HTTP client shape, the base-URL rules, how an answer
//! is read, and the lookup a check uses to learn that its key was only just saved.
//!
//! # The rules every check follows
//!
//! * The key travels in a header (`Authorization`) and nowhere else: never in a URL, never in a
//!   log line, never in a result.
//! * No redirect is followed, so a key can never be replayed to another host.
//! * One attempt takes at most [`REQUEST_TIMEOUT`] (10 seconds). A timeout, a refused connection
//!   and a 5xx answer are all `unreachable`.
//! * An answer is read up to [`MAX_BODY_BYTES`] and no further.
//!
//! # Base URLs
//!
//! Each account has a base URL that defaults to the real API and can be pointed elsewhere with an
//! `SS_*_API_BASE` variable (tests use a local server). A value that is not an `https` URL, or an
//! `http` URL to this computer, is refused: the check then fails with `base_url_invalid` and makes
//! no request, rather than falling back to the real API behind the operator's back.
//!
//! # Connecting
//!
//! Some accounts are proved once, when a person connects them (a real test email, a test
//! repository), and only read after that. The framework gives a check no hint about which call it
//! is, so a check asks [`ConnectLookup`]: the answer is "yes" while the saved key has not yet
//! passed a check (`ss_connections.detail` is still empty, which a save of a new key resets and a
//! passing check fills).
//!
//! Cost shape: [`PgConnectLookup::pending`] is one primary-key read of `ss_connections` (15 rows)
//! joined to one primary-key read of `ss_admins`; nothing else here touches the database.

use std::time::Duration;

use async_trait::async_trait;
use serde_json::Value;
use sqlx::PgPool;

use super::ConnectionKind;

/// One request to an account may take this long.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// The largest answer read.
pub const MAX_BODY_BYTES: usize = 64 * 1024;

/// The name sent to every account as `User-Agent` (GitHub refuses a request without one).
pub const USER_AGENT: &str = "signal-story-connection-check";

/// What came back from one request.
#[derive(Debug)]
pub enum Reply {
    /// The account answered.
    Answered {
        /// The HTTP status.
        status: u16,
        /// The JSON body, or `Null` when there was none or it was not JSON.
        body: Value,
    },
    /// No usable answer: timeout, refused connection, unreadable or oversized body.
    Unreachable,
}

impl Reply {
    /// The status when the account answered.
    pub fn status(&self) -> Option<u16> {
        match self {
            Reply::Answered { status, .. } => Some(*status),
            Reply::Unreachable => None,
        }
    }
}

/// A client that never follows a redirect and gives up after `timeout`. `None` only when the
/// process cannot build an HTTP client at all (the check then fails as `unreachable`).
pub fn client(timeout: Duration) -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(USER_AGENT)
        .build()
        .ok()
}

/// Send one request and read at most [`MAX_BODY_BYTES`] of the answer. The transport error is
/// dropped on purpose: it can carry the request URL.
pub async fn send(request: reqwest::RequestBuilder) -> Reply {
    send_reporting(request).await.0
}

/// [`send`], also saying whether the request never left: the connection could not be made (refused,
/// no route, a connect timeout), so the account cannot have acted. A timeout after the connection
/// was made is not that: nobody knows what the account did.
pub async fn send_reporting(request: reqwest::RequestBuilder) -> (Reply, bool) {
    let mut response = match request.send().await {
        Ok(response) => response,
        Err(error) => return (Reply::Unreachable, error.is_connect()),
    };
    (read_reply(&mut response).await, false)
}

async fn read_reply(response: &mut reqwest::Response) -> Reply {
    let status = response.status().as_u16();
    let mut bytes: Vec<u8> = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                if bytes.len().saturating_add(chunk.len()) > MAX_BODY_BYTES {
                    return Reply::Unreachable;
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(_) => return Reply::Unreachable,
        }
    }
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Reply::Answered { status, body }
}

/// True for the statuses that mean "the account is not answering usefully right now".
pub fn is_outage(status: u16) -> bool {
    status == 429 || status >= 500
}

/// `https://host` (or `http://` to this computer), no user, no query, no fragment, no trailing
/// slash. `None` for anything else.
pub fn valid_base(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw.trim()).ok()?;
    if !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let host = url.host_str()?;
    let loopback = matches!(host, "localhost" | "127.0.0.1" | "[::1]" | "::1");
    match url.scheme() {
        "https" => {}
        "http" if loopback => {}
        _ => return None,
    }
    Some(url.as_str().trim_end_matches('/').to_owned())
}

/// The base for `var` read through `lookup`: `default` when it is unset or empty, the cleaned
/// value when it is valid, `None` when it is set to something invalid.
pub fn base_from<F>(lookup: F, var: &str, default: &str) -> Option<String>
where
    F: Fn(&str) -> Option<String>,
{
    match lookup(var).map(|v| v.trim().to_owned()) {
        None => Some(default.to_owned()),
        Some(v) if v.is_empty() => Some(default.to_owned()),
        Some(v) => valid_base(&v),
    }
}

/// [`base_from`] over the process environment.
pub fn base_from_env(var: &str, default: &str) -> Option<String> {
    base_from(|name| std::env::var(name).ok(), var, default)
}

/// `true` for letters, digits, dot, dash and underscore: the characters of a GitHub organisation
/// or a domain name, and nothing that can change a URL path.
pub fn is_plain_name(text: &str, max: usize) -> bool {
    !text.is_empty()
        && text.len() <= max
        && !text.starts_with('.')
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.')
}

/// The person who just connected an account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connecting {
    /// Their address, where a test email goes.
    pub admin_email: String,
}

/// The database could not answer. A check that gets this fails with `check_failed`: a read that
/// failed is never turned into "nothing found".
#[derive(Debug)]
pub struct LookupError(pub String);

impl std::fmt::Display for LookupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The kind of a database error, and nothing else: a driver message can name a value, so it is never logged.
pub(crate) fn error_kind(error: &sqlx::Error) -> &'static str {
    match error {
        sqlx::Error::Io(_) => "io",
        sqlx::Error::Tls(_) => "tls",
        sqlx::Error::Protocol(_) => "protocol",
        sqlx::Error::RowNotFound => "row_not_found",
        sqlx::Error::PoolTimedOut => "pool_timed_out",
        sqlx::Error::PoolClosed => "pool_closed",
        sqlx::Error::Database(_) => "database",
        _ => "other",
    }
}

impl From<sqlx::Error> for LookupError {
    fn from(error: sqlx::Error) -> Self {
        // Only the kind (and the SQLSTATE, which is a fixed code) goes on, as the comment above says.
        let code = error
            .as_database_error()
            .and_then(|e| e.code())
            .map(|c| c.into_owned());
        tracing::warn!(
            kind = error_kind(&error),
            sqlstate = code.as_deref().unwrap_or(""),
            "a connection lookup failed"
        );
        LookupError("database".to_owned())
    }
}

tokio::task_local! {
    /// The `settings_version` of the claim the running check belongs to. A connect proof is fenced
    /// by it: a check for an old key can neither start nor clear a proof of the key saved after it.
    /// Set around every check that runs through the framework; a check run directly (a unit test)
    /// has none and is not fenced.
    pub static CLAIMED_VERSION: i64;
}

fn claimed_version() -> Option<i64> {
    CLAIMED_VERSION.try_with(|version| *version).ok()
}

/// What a connect proof (a real test email, a real test repository) leaves in the account's
/// `detail` while it is in flight. The framework writes the outcome over it when the check ends.
pub const PROOF_MARKER: &str = "started";

/// Whether an account's key was only just saved and has not passed a check yet, and the one-time
/// connect proof that goes with that.
#[async_trait]
pub trait ConnectLookup: Send + Sync {
    /// `Some` while the saved key has not passed a check and no proof is in flight, naming who
    /// saved it. Read only.
    async fn pending(&self, kind: ConnectionKind) -> Result<Option<Connecting>, LookupError>;

    /// Claim the connect proof: like [`ConnectLookup::pending`], but it also marks the proof as in
    /// flight (in one statement), so a retry after an abort or a timeout, when nobody knows if the
    /// provider acted, finds the mark and makes no second repository or email. The default is a
    /// lookup with no database behind it: it only reads.
    async fn begin_proof(&self, kind: ConnectionKind) -> Result<Option<Connecting>, LookupError> {
        self.pending(kind).await
    }

    /// The provider answered, so the mark is settled: `Some(detail)` keeps the proof as passed
    /// (the repository name, the mail sent), `None` clears the mark so a proof that was refused is
    /// tried again. Only the account's own mark is touched.
    async fn finish_proof(
        &self,
        _kind: ConnectionKind,
        _detail: Option<Value>,
    ) -> Result<(), LookupError> {
        Ok(())
    }

    /// A text field the last passing check left in the account's `detail` (so a later check can keep it).
    async fn kept(
        &self,
        _kind: ConnectionKind,
        _field: &str,
    ) -> Result<Option<String>, LookupError> {
        Ok(None)
    }
}

/// [`ConnectLookup`] over the `ss_app` pool.
pub struct PgConnectLookup {
    pool: PgPool,
}

impl PgConnectLookup {
    /// Look in `pool`.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl ConnectLookup for PgConnectLookup {
    async fn kept(&self, kind: ConnectionKind, field: &str) -> Result<Option<String>, LookupError> {
        let text: Option<Option<String>> =
            sqlx::query_scalar("SELECT detail ->> $2 FROM ss_connections WHERE kind = $1")
                .bind(kind.as_str())
                .bind(field)
                .fetch_optional(&self.pool)
                .await?;
        Ok(text.flatten())
    }

    async fn pending(&self, kind: ConnectionKind) -> Result<Option<Connecting>, LookupError> {
        let email: Option<String> = sqlx::query_scalar(
            "SELECT a.email::text FROM ss_connections c \
             JOIN ss_admins a ON a.id = c.connected_by \
             WHERE c.kind = $1 AND c.detail IS NULL AND c.status <> 'not_connected'",
        )
        .bind(kind.as_str())
        .fetch_optional(&self.pool)
        .await?;
        Ok(email.map(|admin_email| Connecting { admin_email }))
    }

    async fn begin_proof(&self, kind: ConnectionKind) -> Result<Option<Connecting>, LookupError> {
        // One statement: only the check that finds `detail` empty gets the proof, and it leaves the
        // mark in the same breath. A second pass (a retry, a manual check) finds the mark. The mark
        // carries the key's `settings_version`, and a check that belongs to an older key gets no
        // proof at all (the new key's check will make it).
        let email: Option<String> = sqlx::query_scalar(
            "UPDATE ss_connections c SET detail = jsonb_build_object('proof', $2::text, \
                                                                     'version', c.settings_version) \
             FROM ss_admins a \
             WHERE c.kind = $1 AND c.detail IS NULL AND c.status <> 'not_connected' \
               AND a.id = c.connected_by \
               AND ($3::bigint IS NULL OR c.settings_version = $3) \
             RETURNING a.email::text",
        )
        .bind(kind.as_str())
        .bind(PROOF_MARKER)
        .bind(claimed_version())
        .fetch_optional(&self.pool)
        .await?;
        Ok(email.map(|admin_email| Connecting { admin_email }))
    }

    async fn finish_proof(
        &self,
        kind: ConnectionKind,
        detail: Option<Value>,
    ) -> Result<(), LookupError> {
        let mut conn = self.pool.acquire().await?;
        settle_proof(&mut conn, kind, detail.as_ref()).await?;
        Ok(())
    }
}

/// Settle the account's connect-proof mark: `Some(detail)` keeps the proof, `None` clears the mark.
/// Only the mark of the claim the running check belongs to is touched (see [`CLAIMED_VERSION`]), so
/// an old key's refused proof cannot clear the mark a new key's check has since set. One statement,
/// so a caller can run it in the same transaction as the line that records the proof.
pub(crate) async fn settle_proof(
    conn: &mut sqlx::PgConnection,
    kind: ConnectionKind,
    detail: Option<&Value>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_connections SET detail = $3 \
         WHERE kind = $1 AND detail ->> 'proof' = $2::text \
           AND ($4::bigint IS NULL OR (detail ->> 'version')::bigint = $4)",
    )
    .bind(kind.as_str())
    .bind(PROOF_MARKER)
    .bind(detail.cloned())
    .bind(claimed_version())
    .execute(conn)
    .await?;
    Ok(())
}

/// A lookup that answers from a fixed value (tests, and checks built without a database).
pub struct FixedConnect(pub Option<Connecting>);

#[async_trait]
impl ConnectLookup for FixedConnect {
    async fn pending(&self, _kind: ConnectionKind) -> Result<Option<Connecting>, LookupError> {
        Ok(self.0.clone())
    }
}

/// A lookup for the unit tests of the proof flow: it says a proof is due, and records every
/// settlement (`None` is "given back"). `fail_finish` makes the settlement fail.
#[cfg(test)]
pub(crate) struct RecordingProof {
    pub(crate) finished: std::sync::Mutex<Vec<Option<Value>>>,
    pub(crate) fail_finish: bool,
}

#[cfg(test)]
impl RecordingProof {
    pub(crate) fn new(fail_finish: bool) -> Self {
        Self {
            finished: std::sync::Mutex::new(Vec::new()),
            fail_finish,
        }
    }
}

#[cfg(test)]
#[async_trait]
impl ConnectLookup for RecordingProof {
    async fn pending(&self, _kind: ConnectionKind) -> Result<Option<Connecting>, LookupError> {
        Ok(Some(Connecting {
            admin_email: "ada@example.test".to_owned(),
        }))
    }

    async fn finish_proof(
        &self,
        _kind: ConnectionKind,
        detail: Option<Value>,
    ) -> Result<(), LookupError> {
        self.finished.lock().expect("finished").push(detail);
        if self.fail_finish {
            Err(LookupError("database".to_owned()))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
pub(crate) mod mock {
    //! A local stand-in for an account's API: records every request and answers what the test
    //! says. Used by the tests beside each check.

    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use axum::body::Bytes;
    use axum::extract::State;
    use axum::http::{HeaderMap, Method, StatusCode, Uri};
    use axum::response::{IntoResponse, Response};
    use axum::Router;

    /// One request the mock saw.
    #[derive(Debug, Clone)]
    pub struct Seen {
        pub method: String,
        /// The path and query, exactly as sent.
        pub uri: String,
        pub headers: HashMap<String, String>,
        pub body: String,
    }

    /// What the mock answers for a route: status, body, and how long it waits first.
    #[derive(Clone)]
    pub struct Answer {
        pub status: u16,
        pub body: String,
        pub delay: Duration,
        /// Sent as the `Location` header when set (a redirect).
        pub location: Option<String>,
        /// The `Content-Type`; JSON when unset.
        pub content_type: Option<String>,
    }

    impl Answer {
        pub fn json(status: u16, body: serde_json::Value) -> Self {
            Self {
                status,
                body: body.to_string(),
                delay: Duration::ZERO,
                location: None,
                content_type: None,
            }
        }

        /// `body` as a picture of `content_type` (the text stands in for the bytes).
        pub fn image(content_type: &str, body: &str) -> Self {
            Self {
                status: 200,
                body: body.to_owned(),
                delay: Duration::ZERO,
                location: None,
                content_type: Some(content_type.to_owned()),
            }
        }

        /// The same answer, after waiting `delay` (so concurrent callers overlap).
        pub fn after(mut self, delay: Duration) -> Self {
            self.delay = delay;
            self
        }

        pub fn hang() -> Self {
            Self {
                status: 200,
                body: "{}".to_owned(),
                delay: Duration::from_secs(3600),
                location: None,
                content_type: None,
            }
        }

        pub fn redirect(to: &str) -> Self {
            Self {
                status: 302,
                body: "{}".to_owned(),
                delay: Duration::ZERO,
                location: Some(to.to_owned()),
                content_type: None,
            }
        }
    }

    #[derive(Clone, Default)]
    pub struct Mock {
        pub seen: Arc<Mutex<Vec<Seen>>>,
        routes: Arc<Mutex<HashMap<String, Answer>>>,
    }

    impl Mock {
        /// Answer `answer` for `"<METHOD> <path>"` (the query is ignored when matching).
        pub fn on(&self, route: &str, answer: Answer) -> &Self {
            self.routes
                .lock()
                .expect("routes")
                .insert(route.to_owned(), answer);
            self
        }

        pub fn requests(&self) -> Vec<Seen> {
            self.seen.lock().expect("seen").clone()
        }

        pub fn count(&self, method: &str) -> usize {
            self.requests()
                .iter()
                .filter(|r| r.method == method)
                .count()
        }
    }

    async fn handle(
        State(mock): State<Mock>,
        method: Method,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        let header_map = headers
            .iter()
            .map(|(k, v)| {
                (
                    k.as_str().to_owned(),
                    v.to_str().unwrap_or_default().to_owned(),
                )
            })
            .collect();
        mock.seen.lock().expect("seen").push(Seen {
            method: method.to_string(),
            uri: uri.to_string(),
            headers: header_map,
            body: String::from_utf8_lossy(&body).into_owned(),
        });
        let key = format!("{} {}", method, uri.path());
        let answer = mock.routes.lock().expect("routes").get(&key).cloned();
        match answer {
            Some(answer) => {
                if !answer.delay.is_zero() {
                    tokio::time::sleep(answer.delay).await;
                }
                let content_type = answer
                    .content_type
                    .clone()
                    .unwrap_or_else(|| "application/json".to_owned());
                let mut response = (
                    StatusCode::from_u16(answer.status).unwrap_or(StatusCode::OK),
                    [("content-type", content_type)],
                    answer.body,
                )
                    .into_response();
                if let Some(location) = answer.location {
                    if let Ok(value) = location.parse() {
                        response.headers_mut().insert("location", value);
                    }
                }
                response
            }
            None => (StatusCode::NOT_FOUND, "{}").into_response(),
        }
    }

    /// Start the mock on a free local port. Returns its base URL.
    pub async fn start() -> (String, Mock) {
        let mock = Mock::default();
        let app = Router::new().fallback(handle).with_state(mock.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (base, mock)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_base_must_be_https_or_this_computer() {
        assert_eq!(
            valid_base("https://api.example.test/").as_deref(),
            Some("https://api.example.test")
        );
        assert_eq!(
            valid_base("http://127.0.0.1:9000").as_deref(),
            Some("http://127.0.0.1:9000")
        );
        assert!(valid_base("http://api.example.test").is_none());
        assert!(valid_base("https://user:pw@api.example.test").is_none());
        assert!(valid_base("https://api.example.test/?x=1").is_none());
        assert!(valid_base("https://api.example.test/#f").is_none());
        assert!(valid_base("ftp://api.example.test").is_none());
        assert!(valid_base("not a url").is_none());
    }

    #[test]
    fn an_unset_base_is_the_default_and_a_bad_one_is_refused() {
        let none = |_: &str| None;
        assert_eq!(
            base_from(none, "SS_X_API_BASE", "https://real.example.test").as_deref(),
            Some("https://real.example.test")
        );
        let empty = |_: &str| Some("  ".to_owned());
        assert_eq!(
            base_from(empty, "SS_X_API_BASE", "https://real.example.test").as_deref(),
            Some("https://real.example.test")
        );
        let bad = |_: &str| Some("http://evil.example.test".to_owned());
        assert!(base_from(bad, "SS_X_API_BASE", "https://real.example.test").is_none());
        let good = |_: &str| Some("http://127.0.0.1:1234/".to_owned());
        assert_eq!(
            base_from(good, "SS_X_API_BASE", "https://real.example.test").as_deref(),
            Some("http://127.0.0.1:1234")
        );
    }

    #[test]
    fn plain_names_cannot_change_a_url_path() {
        assert!(is_plain_name("signalstory-sites", 100));
        assert!(is_plain_name("signalstory.co.za", 253));
        assert!(!is_plain_name("", 100));
        assert!(!is_plain_name("a/b", 100));
        assert!(!is_plain_name("a b", 100));
        assert!(!is_plain_name("a?b", 100));
        assert!(!is_plain_name("..", 100));
        assert!(!is_plain_name(&"a".repeat(101), 100));
    }

    #[test]
    fn the_request_timeout_is_ten_seconds() {
        assert_eq!(REQUEST_TIMEOUT, Duration::from_secs(10));
    }

    #[test]
    fn outages_are_rate_limits_and_server_errors() {
        assert!(is_outage(429) && is_outage(500) && is_outage(503));
        assert!(!is_outage(401) && !is_outage(404) && !is_outage(422));
    }
}
