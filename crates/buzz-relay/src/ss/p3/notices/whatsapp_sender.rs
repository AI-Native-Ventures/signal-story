//! The WhatsApp sender for notices: the real [`NoticeSender`] the scheduler hands its due notices to.
//!
//! It is an adapter over Colony's WhatsApp code, not a second WhatsApp stack:
//!
//! - the number and its access token are the ones Colony keeps sealed in `whatsapp_connections`
//!   ([`ColonyLines`] opens the token with Colony's own `whatsapp::connect::open_access_token`);
//! - the request body is built by Colony's own `whatsapp::graph::send_payload`, then the template's
//!   button component is added (Colony's request type has no button parameter, and Colony's file is
//!   not this task's to change);
//! - Meta's refusals are read with Colony's own table (`whatsapp::policy::meta_failure_for_code`),
//!   so one code means one thing everywhere;
//! - the relay stays the only caller of the Graph API. The call goes through [`TemplateGraph`], whose
//!   real implementation ([`ReqwestTemplateGraph`]) never follows a redirect, so the bearer token
//!   cannot be replayed to another host.
//!
//! # What a send does
//!
//! 1. Finds the template for the notice (`ss_notices::template_by_name`) and checks the values it
//!    carries fit it. A notice that cannot be worded is a failure, never a guess.
//! 2. Checks the stop list and test mode itself, a second time: the scheduler already asked, but
//!    "a stopped number never reaches Graph" must not depend on another module having asked. A
//!    stop-listed number is skipped (`stop_list`), test mode skips with `test_mode`.
//! 3. Builds the Graph request: language, body parameters and the button's URL parameter (the
//!    notice link token) and sends it once.
//! 4. Maps what came back to a [`SendOutcome`]:
//!    - taken: `Sent` with the message id;
//!    - Meta error 131026 (the number cannot receive WhatsApp), and a recipient-specific block:
//!      `Skip`, never retried;
//!    - HTTP 429, any 5xx, Meta's "try again" codes, and a connection that never opened: `Retry`
//!      after 1 minute, 5 minutes, then 30 minutes, until the fifth attempt, which is a `Fail`
//!      (`attempts_exhausted`) and raises one `ss_alerts` row;
//!    - an account or token or template refusal: `Fail` and one alert (the whole line is stuck, a
//!      person has to look);
//!    - a timeout, an unreadable answer or an answer with no message id: `Fail` (`outcome_unknown`).
//!      The message may have gone, and a second WhatsApp message to an owner is worse than one a
//!      person can see and resend (the scheduler holds the same rule for a row it finds mid-send).
//!
//! # Secrets
//!
//! The token lives in [`zeroize::Zeroizing`] memory, is printed as `[redacted]` by every `Debug`, is
//! sent only as the bearer header, and is scrubbed out of anything Meta says before that text can
//! reach a [`SendOutcome`], a log line or an alert.
//!
//! # Cost shape
//!
//! One notice is one Graph call and no database work, except two rare writes (an alert when the line
//! is stuck, the clearing of it after the next good send). The number's row is read once per minute
//! for the whole relay ([`CachedLines`]), not once per notice: 1,000 notices in a tick cost one read
//! of `whatsapp_connections` (a handful of rows for one community), not 1,000.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use buzz_core::tenant::SS_COMMUNITY_ID;
use buzz_core::CommunityId;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use ss_notices::templates::{
    render_body, template_by_name, ButtonKind, HeaderKind, TemplateDef, TemplateError,
};
use zeroize::Zeroizing;

use super::scheduler::MAX_SEND_ATTEMPTS;
use super::{NoticeSender, PortError, SendOutcome, SendRequest};
use crate::state::AppState;
use crate::whatsapp::connect::open_access_token;
use crate::whatsapp::graph::{self, GRAPH_API_VERSION};
use crate::whatsapp::policy::{meta_failure_for_code, MetaFailure};

/// How long to wait after a failed attempt: the attempt number starts at 1. 1 minute, 5 minutes,
/// then 30 minutes for every later one (the fifth attempt is the last).
pub fn backoff_after(attempt: i32) -> Duration {
    match attempt {
        i32::MIN..=1 => Duration::from_secs(60),
        2 => Duration::from_secs(5 * 60),
        _ => Duration::from_secs(30 * 60),
    }
}

/// The alert kind raised when notices cannot be sent: one open at a time, target `whatsapp`.
pub const SEND_ALERT: &str = "whatsapp_notices_failing";

/// The alert target.
pub const SEND_ALERT_TARGET: &str = "whatsapp";

const GRAPH_BASE: &str = "https://graph.facebook.com";
const GRAPH_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_ANSWER_BYTES: usize = 1024 * 1024;
const ERROR_CHARS: usize = 300;
/// How long the sending number is remembered before `whatsapp_connections` is read again.
const LINE_TTL: Duration = Duration::from_secs(60);

// ---- the line: which number sends, with which token -----------------------------------------------

/// The WhatsApp number notices go out from, with the token that may use it.
#[derive(Clone)]
pub struct SendingLine {
    /// Meta's id of the sending number.
    pub phone_number_id: String,
    /// The access token. Never printed, never logged.
    pub token: Zeroizing<String>,
}

impl fmt::Debug for SendingLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SendingLine")
            .field("phone_number_id", &self.phone_number_id)
            .field("token", &"[redacted]")
            .finish()
    }
}

/// Why there is no line to send on. Plain text, never a secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LineError {
    /// No WhatsApp number is connected, or every one is paused.
    #[error("no WhatsApp number can send right now")]
    NoNumber,
    /// The number's token could not be opened (the sealing key is missing or does not fit).
    #[error("the WhatsApp token could not be opened")]
    TokenUnavailable,
    /// The database failed.
    #[error("the WhatsApp number could not be read: {0}")]
    Database(String),
}

/// Where the sending line comes from.
#[async_trait]
pub trait SendingLines: Send + Sync {
    /// The line to send on now.
    async fn line(&self) -> Result<Arc<SendingLine>, LineError>;

    /// Forget any remembered line: Meta refused the token, so the next call asks again.
    fn forget(&self) {}
}

/// The line from Colony's tables: the oldest connected number that is not paused, its token opened
/// with the deployment key Colony sealed it under.
pub struct ColonyLines {
    state: Arc<AppState>,
}

impl ColonyLines {
    /// Read the line from `state`'s database.
    pub fn new(state: Arc<AppState>) -> Self {
        Self { state }
    }
}

#[async_trait]
impl SendingLines for ColonyLines {
    async fn line(&self) -> Result<Arc<SendingLine>, LineError> {
        let community = CommunityId::from_uuid(SS_COMMUNITY_ID);
        let connections = self
            .state
            .db
            .whatsapp_list_connections(community)
            .await
            .map_err(|error| LineError::Database(error.to_string()))?;
        let number = connections
            .iter()
            .find(|c| c.can_send())
            .ok_or(LineError::NoNumber)?;
        let kek = self
            .state
            .config
            .accounts
            .account_kek()
            .ok_or(LineError::TokenUnavailable)?;
        let token = open_access_token(kek, SS_COMMUNITY_ID, number)
            .map_err(|_| LineError::TokenUnavailable)?;
        Ok(Arc::new(SendingLine {
            phone_number_id: number.phone_number_id.clone(),
            token,
        }))
    }
}

/// Remembers a line for [`LINE_TTL`] so a tick of 1,000 notices reads the number once.
pub struct CachedLines {
    inner: Arc<dyn SendingLines>,
    ttl: Duration,
    cached: Mutex<Option<(Instant, Arc<SendingLine>)>>,
}

impl CachedLines {
    /// Cache `inner` for the default time.
    pub fn new(inner: Arc<dyn SendingLines>) -> Self {
        Self::with_ttl(inner, LINE_TTL)
    }

    /// Cache `inner` for `ttl`.
    pub fn with_ttl(inner: Arc<dyn SendingLines>, ttl: Duration) -> Self {
        Self {
            inner,
            ttl,
            cached: Mutex::new(None),
        }
    }
}

#[async_trait]
impl SendingLines for CachedLines {
    async fn line(&self) -> Result<Arc<SendingLine>, LineError> {
        {
            let cached = self.cached.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((at, line)) = cached.as_ref() {
                if at.elapsed() < self.ttl {
                    return Ok(Arc::clone(line));
                }
            }
        }
        let line = self.inner.line().await?;
        *self.cached.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((Instant::now(), Arc::clone(&line)));
        Ok(line)
    }

    fn forget(&self) {
        *self.cached.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.inner.forget();
    }
}

// ---- the Graph call ----------------------------------------------------------------------------

/// What went wrong with one Graph send. Carries no secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphFailure {
    /// Meta answered with an error for this message: nothing was sent.
    Rejected {
        /// HTTP status.
        http_status: u16,
        /// Meta's error code.
        code: Option<i64>,
        /// Meta's words, clipped. May still hold the token: scrub before use.
        message: String,
    },
    /// Meta said to come back later (HTTP 429 or a 5xx): nothing was sent.
    Busy {
        /// HTTP status.
        http_status: u16,
    },
    /// The request never left (the connection did not open): nothing was sent.
    NotSent(String),
    /// No usable answer after the request left (a timeout, a broken answer): it may have gone.
    Unknown(String),
}

/// Sends one prepared Graph message. The real one is [`ReqwestTemplateGraph`]; tests and the dev
/// relay use a fake.
#[async_trait]
pub trait TemplateGraph: Send + Sync {
    /// `POST /{version}/{phone_number_id}/messages` with `payload`; the WhatsApp message id.
    async fn send_template(
        &self,
        line: &SendingLine,
        payload: &Value,
    ) -> Result<String, GraphFailure>;
}

/// The Graph call over reqwest. Redirects are off, answers are bounded, errors never carry the URL.
pub struct ReqwestTemplateGraph {
    client: reqwest::Client,
    base: String,
}

impl ReqwestTemplateGraph {
    /// Meta's Graph API.
    pub fn new() -> Self {
        Self::with_base(GRAPH_BASE, GRAPH_TIMEOUT)
    }

    /// Another base URL (a local stub in tests) and request timeout.
    pub fn with_base(base: &str, timeout: Duration) -> Self {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_default();
        Self {
            client,
            base: base.trim_end_matches('/').to_owned(),
        }
    }
}

impl Default for ReqwestTemplateGraph {
    fn default() -> Self {
        Self::new()
    }
}

async fn read_bounded(response: reqwest::Response) -> Result<Vec<u8>, GraphFailure> {
    use futures_util::StreamExt;
    let mut stream = response.bytes_stream();
    let mut out = Vec::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| GraphFailure::Unknown("the answer broke off".to_owned()))?;
        if out.len() + chunk.len() > MAX_ANSWER_BYTES {
            return Err(GraphFailure::Unknown("the answer was too large".to_owned()));
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

#[async_trait]
impl TemplateGraph for ReqwestTemplateGraph {
    async fn send_template(
        &self,
        line: &SendingLine,
        payload: &Value,
    ) -> Result<String, GraphFailure> {
        // The number id goes into the path: only digits, so it cannot change the path.
        if line.phone_number_id.is_empty()
            || !line.phone_number_id.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(GraphFailure::NotSent(
                "the sending number id is not valid".to_owned(),
            ));
        }
        let url = format!(
            "{}/{}/{}/messages",
            self.base, GRAPH_API_VERSION, line.phone_number_id
        );
        let response = self
            .client
            .post(url)
            .bearer_auth(line.token.as_str())
            .json(payload)
            .send()
            .await
            .map_err(|error| {
                // Only the kind: a transport error can carry the URL.
                if error.is_connect() {
                    GraphFailure::NotSent("the connection did not open".to_owned())
                } else if error.is_timeout() {
                    GraphFailure::Unknown("the request timed out".to_owned())
                } else {
                    GraphFailure::Unknown("the request failed".to_owned())
                }
            })?;
        let status = response.status();
        let bytes = read_bounded(response).await?;
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if status.is_success() {
            return graph::parse_send_response(&body)
                .ok_or_else(|| GraphFailure::Unknown("the answer had no message id".to_owned()));
        }
        let code = status.as_u16();
        if code == 429 || status.is_server_error() {
            return Err(GraphFailure::Busy { http_status: code });
        }
        match graph::parse_error(code, &body) {
            Some(graph::GraphError::Rejected {
                http_status,
                code,
                message,
            }) => Err(GraphFailure::Rejected {
                http_status,
                code,
                message,
            }),
            _ => Err(GraphFailure::Rejected {
                http_status: code,
                code: None,
                message: String::new(),
            }),
        }
    }
}

// ---- the request body --------------------------------------------------------------------------

/// The Graph body for one template send: language, body parameters in slot order and, when the
/// template has a button that takes a parameter, that parameter.
///
/// Colony's `send_payload` builds everything but the button; the button component is added to what
/// it returns: `{"type":"button","sub_type":"url","index":"0","parameters":[{"type":"text",...}]}`.
pub fn template_payload(
    to: &str,
    template: &TemplateDef,
    body_params: &[String],
    button_param: Option<&str>,
) -> Value {
    let mut payload = graph::send_payload(&graph::SendRequest::Template {
        to: to.to_owned(),
        name: template.name.to_owned(),
        language: template.language.to_owned(),
        params: body_params.to_vec(),
    });
    if let Some(param) = button_param {
        let button = json!({
            "type": "button",
            "sub_type": "url",
            "index": "0",
            "parameters": [{ "type": "text", "text": param }],
        });
        let template_value = &mut payload["template"];
        match template_value
            .get_mut("components")
            .and_then(Value::as_array_mut)
        {
            Some(components) => components.push(button),
            None => template_value["components"] = json!([button]),
        }
    }
    payload
}

/// `text` with every copy of `secret` replaced, so a Graph message that echoes the token cannot
/// carry it anywhere.
pub fn scrub(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        text.to_owned()
    } else {
        text.replace(secret, "[redacted]")
    }
}

fn clip(text: &str) -> String {
    text.chars().take(ERROR_CHARS).collect()
}

// ---- guards the scheduler also asks --------------------------------------------------------------

/// Whether a number is on the stop list. Phase 2's stop list answers it; the sender asks again
/// because "never reaches Graph" must not rest on a caller having asked.
#[async_trait]
pub trait StopListCheck: Send + Sync {
    /// `true` when the number (WhatsApp id digits) is stopped.
    async fn is_stop_listed(&self, person_key: &str) -> Result<bool, PortError>;
}

/// Whether test mode is on. Phase 2's test mode answers it.
#[async_trait]
pub trait TestModeCheck: Send + Sync {
    /// `true` when nothing real may go out.
    async fn is_on(&self) -> Result<bool, PortError>;
}

// ---- alerts -----------------------------------------------------------------------------------

/// Raise and clear the one alert for a stuck line.
#[async_trait]
pub trait SendAlerts: Send + Sync {
    /// Raise the alert (idempotent: one open at a time).
    async fn raise(&self, detail: Value);
    /// Clear it, if open.
    async fn clear(&self);
}

/// Alerts in `ss_alerts`.
pub struct PgAlerts {
    pool: PgPool,
}

impl PgAlerts {
    /// Write alerts through `pool`.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl SendAlerts for PgAlerts {
    async fn raise(&self, detail: Value) {
        // One index probe; the partial unique index lets one alert be open, so a second raise is a
        // no-op.
        let result = sqlx::query(
            "INSERT INTO ss_alerts (kind, target, detail) VALUES ($1, $2, $3) \
             ON CONFLICT (kind, target) WHERE cleared_at IS NULL DO NOTHING",
        )
        .bind(SEND_ALERT)
        .bind(SEND_ALERT_TARGET)
        .bind(detail)
        .execute(&self.pool)
        .await;
        if let Err(error) = result {
            tracing::error!(%error, "could not raise the WhatsApp sender alert");
        }
    }

    async fn clear(&self) {
        let result = sqlx::query(
            "UPDATE ss_alerts SET cleared_at = now() \
              WHERE kind = $1 AND target = $2 AND cleared_at IS NULL",
        )
        .bind(SEND_ALERT)
        .bind(SEND_ALERT_TARGET)
        .execute(&self.pool)
        .await;
        if let Err(error) = result {
            tracing::error!(%error, "could not clear the WhatsApp sender alert");
        }
    }
}

// ---- the shared core ---------------------------------------------------------------------------

/// The line and the Graph call, shared by the notice sender and the code sender.
#[derive(Clone)]
pub struct WhatsappCore {
    /// Which number sends.
    pub lines: Arc<dyn SendingLines>,
    /// The Graph call.
    pub graph: Arc<dyn TemplateGraph>,
}

/// What one Graph attempt came to, before it is worded for a caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Attempt {
    Sent(String),
    /// Nothing went; try again later.
    Later(String),
    /// The number cannot receive it, and never will.
    Undeliverable,
    /// This recipient is blocked or limited by Meta.
    ContactBlocked(String),
    /// The whole line is stuck (account, token, template): a person has to look.
    Stuck {
        reason: &'static str,
        error: String,
    },
    /// It may have gone.
    Unknown(String),
    /// Meta refused this one message for another reason.
    Refused(String),
}

impl WhatsappCore {
    /// Send `payload` once and say what happened. The token is scrubbed from every text.
    pub(super) async fn attempt(&self, payload: &Value) -> Attempt {
        let line = match self.lines.line().await {
            Ok(line) => line,
            Err(error) => return Attempt::Later(clip(&error.to_string())),
        };
        let token = line.token.as_str().to_owned();
        match self.graph.send_template(&line, payload).await {
            Ok(id) => Attempt::Sent(id),
            Err(GraphFailure::Busy { http_status }) => {
                Attempt::Later(format!("WhatsApp was busy (HTTP {http_status})"))
            }
            Err(GraphFailure::NotSent(why)) => Attempt::Later(clip(&scrub(&why, &token))),
            Err(GraphFailure::Unknown(why)) => Attempt::Unknown(clip(&scrub(&why, &token))),
            Err(GraphFailure::Rejected {
                http_status,
                code,
                message,
            }) => {
                let text = clip(&scrub(&message, &token));
                let describe =
                    format!("Meta refused it (HTTP {http_status}, code {code:?}): {text}");
                let Some(code) = code else {
                    return Attempt::Refused(describe);
                };
                match meta_failure_for_code(code) {
                    MetaFailure::ContactUnavailable => Attempt::Undeliverable,
                    MetaFailure::ContactBlocked | MetaFailure::ContactEngagementLimit => {
                        Attempt::ContactBlocked(describe)
                    }
                    MetaFailure::Temporary | MetaFailure::PairRateLimit => Attempt::Later(describe),
                    // 130429 is the throughput limit: wait, do not stop the line.
                    MetaFailure::Account(_) if code == 130_429 => Attempt::Later(describe),
                    MetaFailure::Account(_) => Attempt::Stuck {
                        reason: "account_paused",
                        error: describe,
                    },
                    MetaFailure::TokenExpired => {
                        // The remembered token is no good: ask the database again next time.
                        self.lines.forget();
                        Attempt::Stuck {
                            reason: "token_expired",
                            error: describe,
                        }
                    }
                    MetaFailure::TemplateUnavailable => Attempt::Stuck {
                        reason: "template_unavailable",
                        error: describe,
                    },
                    MetaFailure::ReplyWindowClosed | MetaFailure::Other => {
                        Attempt::Refused(describe)
                    }
                }
            }
        }
    }
}

// ---- the notice sender ---------------------------------------------------------------------------

/// The real [`NoticeSender`].
pub struct WhatsappNoticeSender {
    core: WhatsappCore,
    stop_list: Arc<dyn StopListCheck>,
    test_mode: Arc<dyn TestModeCheck>,
    alerts: Arc<dyn SendAlerts>,
    /// Whether this process may have left an alert open (starts `true`: a restart does not know),
    /// so a good send clears it once and later good sends cost nothing.
    maybe_open: AtomicBool,
}

impl WhatsappNoticeSender {
    /// A sender over `core`, asking `stop_list` and `test_mode` before every send.
    pub fn new(
        core: WhatsappCore,
        stop_list: Arc<dyn StopListCheck>,
        test_mode: Arc<dyn TestModeCheck>,
        alerts: Arc<dyn SendAlerts>,
    ) -> Self {
        Self {
            core,
            stop_list,
            test_mode,
            alerts,
            maybe_open: AtomicBool::new(true),
        }
    }

    fn retry_or_fail(&self, attempt: i32, error: String) -> RetryOrFail {
        if attempt >= MAX_SEND_ATTEMPTS {
            RetryOrFail::Exhausted(error)
        } else {
            RetryOrFail::Retry(backoff_after(attempt), error)
        }
    }

    async fn stuck(&self, request: &SendRequest, reason: &str, error: &str) {
        self.maybe_open.store(true, Ordering::SeqCst);
        self.alerts
            .raise(json!({
                "reason": reason,
                "kind": super::kind_key(request.kind),
                "notice": request.notice,
                "attempt": request.attempt,
                "error": clip(error),
            }))
            .await;
    }
}

enum RetryOrFail {
    Retry(Duration, String),
    Exhausted(String),
}

#[async_trait]
impl NoticeSender for WhatsappNoticeSender {
    async fn send(&self, request: &SendRequest) -> SendOutcome {
        let Some(template) = template_by_name(request.template) else {
            return SendOutcome::Fail {
                reason: "unknown_template".into(),
                error: format!("there is no template named {}", request.template),
            };
        };
        if template.header == HeaderKind::Document {
            return SendOutcome::Fail {
                reason: "document_header_unsupported".into(),
                error: "this template carries a document and the notice has none to attach".into(),
            };
        }
        let values: Vec<&str> = request.vars.iter().map(String::as_str).collect();
        if let Err(error @ TemplateError::ParamCount { .. }) = render_body(template, &values) {
            return SendOutcome::Fail {
                reason: "bad_variables".into(),
                error: error.to_string(),
            };
        }

        // The guards. A stop-listed number and test mode both mean nothing reaches Graph.
        match self.stop_list.is_stop_listed(&request.person_key).await {
            Ok(true) => {
                return SendOutcome::Skip {
                    reason: "stop_list".into(),
                }
            }
            Ok(false) => {}
            Err(error) => {
                return self.guard_unavailable(request, "the stop list", &error);
            }
        }
        match self.test_mode.is_on().await {
            Ok(true) => {
                return SendOutcome::Skip {
                    reason: "test_mode".into(),
                }
            }
            Ok(false) => {}
            Err(error) => {
                return self.guard_unavailable(request, "test mode", &error);
            }
        }

        let button = template
            .button
            .filter(|b| b.kind == ButtonKind::UrlToken)
            .map(|_| request.token.as_str());
        let payload = template_payload(&request.person_key, template, &request.vars, button);

        match self.core.attempt(&payload).await {
            Attempt::Sent(id) => {
                if self.maybe_open.swap(false, Ordering::SeqCst) {
                    self.alerts.clear().await;
                }
                SendOutcome::Sent {
                    provider_ref: Some(id),
                }
            }
            Attempt::Undeliverable => SendOutcome::Skip {
                reason: "undeliverable".into(),
            },
            Attempt::ContactBlocked(_) => SendOutcome::Skip {
                reason: "contact_blocked".into(),
            },
            Attempt::Later(error) => match self.retry_or_fail(request.attempt, error) {
                RetryOrFail::Retry(after, error) => SendOutcome::Retry { after, error },
                RetryOrFail::Exhausted(error) => {
                    self.stuck(request, "attempts_exhausted", &error).await;
                    SendOutcome::Fail {
                        reason: "attempts_exhausted".into(),
                        error,
                    }
                }
            },
            Attempt::Stuck { reason, error } => {
                self.stuck(request, reason, &error).await;
                SendOutcome::Fail {
                    reason: reason.into(),
                    error,
                }
            }
            Attempt::Unknown(error) => SendOutcome::Fail {
                reason: "outcome_unknown".into(),
                error: format!("{error}; it may or may not have gone"),
            },
            Attempt::Refused(error) => SendOutcome::Fail {
                reason: "refused".into(),
                error,
            },
        }
    }
}

impl WhatsappNoticeSender {
    /// A guard that cannot answer is not a yes: the notice waits and tries again, up to the same
    /// five attempts, and is never sent on a guess.
    fn guard_unavailable(&self, request: &SendRequest, what: &str, error: &str) -> SendOutcome {
        let error = format!("could not check {what}: {}", clip(error));
        match self.retry_or_fail(request.attempt, error) {
            RetryOrFail::Retry(after, error) => SendOutcome::Retry { after, error },
            RetryOrFail::Exhausted(error) => SendOutcome::Fail {
                reason: "attempts_exhausted".into(),
                error,
            },
        }
    }
}

// ---- dev and end-to-end test support ---------------------------------------------------------------

/// One send the capture recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedSend {
    /// The recipient (WhatsApp id digits).
    pub to: String,
    /// The template name.
    pub template: String,
    /// The template language.
    pub language: String,
    /// The body parameters.
    pub body_parameters: Vec<String>,
    /// The button's URL parameter, if the template has one.
    pub button_parameter: Option<String>,
}

/// How many captured sends are kept; the oldest goes first.
const KEEP: usize = 50;

/// The last few sends, kept in memory, for the dev relay's test endpoint.
#[derive(Debug, Default)]
pub struct TestOutbox {
    sent: Mutex<VecDeque<CapturedSend>>,
}

impl TestOutbox {
    /// The newest send, or the newest to `to`.
    pub fn last(&self, to: Option<&str>) -> Option<CapturedSend> {
        let sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        sent.iter()
            .rev()
            .find(|s| to.is_none_or(|to| s.to == to.trim()))
            .cloned()
    }

    fn record(&self, send: CapturedSend) {
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        if sent.len() >= KEEP {
            sent.pop_front();
        }
        sent.push_back(send);
    }
}

/// The process-wide outbox the dev relay captures into.
pub fn test_outbox() -> Arc<TestOutbox> {
    static OUTBOX: OnceLock<Arc<TestOutbox>> = OnceLock::new();
    Arc::clone(OUTBOX.get_or_init(Arc::default))
}

/// A [`TemplateGraph`] that sends nothing: it reads the prepared request and keeps it in a
/// [`TestOutbox`]. Used only when `SS_TEST_ENDPOINTS=1` (which the relay allows only with
/// `SS_ENV=dev`).
pub struct CaptureGraph {
    outbox: Arc<TestOutbox>,
    counter: Mutex<u64>,
}

impl CaptureGraph {
    /// Capture into `outbox`.
    pub fn new(outbox: Arc<TestOutbox>) -> Self {
        Self {
            outbox,
            counter: Mutex::new(0),
        }
    }
}

fn text_of(value: &Value) -> Option<String> {
    value.get("text").and_then(Value::as_str).map(str::to_owned)
}

/// Read a captured send out of a Graph body built by [`template_payload`].
pub fn capture_of(payload: &Value) -> Option<CapturedSend> {
    let template = payload.get("template")?;
    let components = template
        .get("components")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut body_parameters = Vec::new();
    let mut button_parameter = None;
    for component in &components {
        let params = component
            .get("parameters")
            .and_then(Value::as_array)
            .map(|p| p.iter().filter_map(text_of).collect::<Vec<_>>())
            .unwrap_or_default();
        match component.get("type").and_then(Value::as_str) {
            Some("body") => body_parameters = params,
            Some("button") => button_parameter = params.into_iter().next(),
            _ => {}
        }
    }
    Some(CapturedSend {
        to: payload.get("to")?.as_str()?.to_owned(),
        template: template.get("name")?.as_str()?.to_owned(),
        language: template.pointer("/language/code")?.as_str()?.to_owned(),
        body_parameters,
        button_parameter,
    })
}

#[async_trait]
impl TemplateGraph for CaptureGraph {
    async fn send_template(
        &self,
        _line: &SendingLine,
        payload: &Value,
    ) -> Result<String, GraphFailure> {
        let send = capture_of(payload)
            .ok_or_else(|| GraphFailure::Unknown("the request could not be read".to_owned()))?;
        self.outbox.record(send);
        let mut counter = self.counter.lock().unwrap_or_else(PoisonError::into_inner);
        *counter += 1;
        Ok(format!("wamid.test-{}", *counter))
    }
}

/// A line that needs no database, for the capture.
pub struct FixedLine(pub Arc<SendingLine>);

#[async_trait]
impl SendingLines for FixedLine {
    async fn line(&self) -> Result<Arc<SendingLine>, LineError> {
        Ok(Arc::clone(&self.0))
    }
}

#[derive(Deserialize)]
struct LastQuery {
    to: Option<String>,
}

async fn last_whatsapp(
    State(outbox): State<Arc<TestOutbox>>,
    Query(query): Query<LastQuery>,
) -> Response {
    match outbox.last(query.to.as_deref()) {
        Some(send) => Json(json!({
            "to": send.to,
            "template": send.template,
            "language": send.language,
            "bodyParameters": send.body_parameters,
            "buttonParameter": send.button_parameter,
        }))
        .into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({"error": "no_whatsapp"}))).into_response(),
    }
}

/// `GET /api/ss/test/last-whatsapp[?to=<digits>]`: the newest captured send. Mounted only when
/// `SS_TEST_ENDPOINTS=1`.
pub fn test_router(outbox: Arc<TestOutbox>) -> Router {
    Router::new()
        .route("/api/ss/test/last-whatsapp", get(last_whatsapp))
        .with_state(outbox)
}

/// The core the relay sends through: Colony's number and Meta's Graph API, or, with test endpoints
/// on, a capture that sends nothing.
pub fn core_for(state: &Arc<AppState>) -> WhatsappCore {
    if state.config.ss.test_endpoints {
        let line = Arc::new(SendingLine {
            phone_number_id: "100000000000001".to_owned(),
            token: Zeroizing::new("test-token-not-a-secret".to_owned()),
        });
        WhatsappCore {
            lines: Arc::new(FixedLine(line)),
            graph: Arc::new(CaptureGraph::new(test_outbox())),
        }
    } else {
        WhatsappCore {
            lines: Arc::new(CachedLines::new(Arc::new(ColonyLines::new(Arc::clone(
                state,
            ))))),
            graph: Arc::new(ReqwestTemplateGraph::new()),
        }
    }
}

/// The notice sender for `state`, to hand to `notices::install` with the stop list and test mode
/// Phase 2 provides.
pub fn notice_sender(
    state: &Arc<AppState>,
    stop_list: Arc<dyn StopListCheck>,
    test_mode: Arc<dyn TestModeCheck>,
) -> Arc<dyn NoticeSender> {
    Arc::new(WhatsappNoticeSender::new(
        core_for(state),
        stop_list,
        test_mode,
        Arc::new(PgAlerts::new(state.db.ss_writer_pool().clone())),
    ))
}

/// The one registry line of this task (`p3::routes` calls it): installs the real sign-in code
/// sender for the portal, and returns the dev test route when `SS_TEST_ENDPOINTS=1`.
pub fn register(state: &Arc<AppState>) -> Option<Router> {
    let core = core_for(state);
    // A second call (a second router in one process, as tests build) keeps the first sender.
    let _ =
        super::code_sender::install(Arc::new(super::code_sender::WhatsappCodeSender::new(core)));
    state
        .config
        .ss
        .test_endpoints
        .then(|| test_router(test_outbox()))
}
