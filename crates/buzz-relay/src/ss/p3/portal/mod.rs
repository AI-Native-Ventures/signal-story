//! The owner portal on the server: its host, its static app, its live events, and who is signed in.
//!
//! - [`csp`], [`host`], [`sse`], [`static_files`]: the host and its app (P3-T14).
//! - [`accounts`]: client accounts, one per business with a preview (`preview_only`), active on the
//!   first paid payment, each with a custodial Nostr key ([`custodial`]).
//! - [`codes`] and the routes below: sign in by a WhatsApp code.
//! - [`session`]: the cookie sessions a sign-in makes.
//! - [`extractor`]: [`PortalSession`] and [`PreviewAccess`], which every owner route uses.
//!
//! # The sign-in routes
//!
//! - `POST /api/ss/portal/auth/code { cell }`: always `202 { "accepted": true }`, whether the number
//!   has an account or not, whether a code was sent or not, whatever failed. A code is sent only to
//!   the number of an ACTIVE account; an unknown number and a `preview_only` account get the same
//!   answer, byte for byte, and no WhatsApp call. The one other answer is the rate limit
//!   (`429 { "retryAfterSeconds": n }`), which counts requests for any number, known or not, so it
//!   does not tell a stranger which numbers have accounts. The send runs after the answer is given,
//!   so the time a request takes does not say either.
//! - `POST /api/ss/portal/auth/verify { cell, code }`: a right code answers `200 { "businessId" }`
//!   and sets the cookie; anything else is `401 { "error": "code_wrong_or_expired" }`, the same for
//!   an unknown number, a wrong code, an expired one and one already used.
//! - `POST /api/ss/portal/auth/logout`: signs the session out and clears the cookie. Always `204`.
//!
//! The cookie is `__Host-ss_portal` on canary and prod and `ss_portal` locally, `HttpOnly; Secure;
//! SameSite=Lax; Path=/`, with no `Domain`, and ends when the session's absolute time does.
//!
//! The first successful sign-in revokes the business's preview links (`previews.revoke_all(business,
//! "signed_in")`), so the link in the owner's WhatsApp stops working once they have an account to
//! sign in to (ruling R11). The revoke is repeated at later sign-ins until it has worked once.
//!
//! # Cost shape
//!
//! Asking for a code: one read of the six portal settings (one statement, six rows by primary key),
//! one probe of `ss_client_accounts_wa_id_idx`, one Redis script. Verifying: the same settings read, one Redis
//! script, one account probe and one transaction (a session insert, an account update and an audit
//! line). Every later request: one update by `ss_portal_sessions_token_idx`. See `session`.

use std::sync::Arc;
use std::time::Duration as StdDuration;

use async_trait::async_trait;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::header::{COOKIE, RETRY_AFTER, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use buzz_core::ss::clock::Clock;
use buzz_core::ss::settings as registry;
use buzz_core::tenant::SS_COMMUNITY_ID;
use buzz_core::CommunityId;
use chrono::Duration;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;
use zeroize::Zeroizing;

use self::accounts::wa_id_of;
use self::codes::{CodeRules, Codes, Requested};
use self::extractor::{InstalledPreviewLinks, PreviewLinks};
use super::notices::code_sender::{CodeSender, InstalledCodeSender};
use crate::config::SsEnv;
use crate::state::AppState;

/// Client accounts: made with a preview, active on the first payment.
pub mod accounts;
/// One-time sign-in codes in Redis.
pub mod codes;
/// The portal's security headers (content security policy and friends).
pub mod csp;
/// Each account's sealed custodial Nostr key.
pub mod custodial;
/// The extractors every owner route uses: the session cookie and the preview token.
pub mod extractor;
/// The portal host: which paths it answers, and the guard in front of the whole relay.
pub mod host;
/// Cookie sessions.
pub mod session;
/// Live events: Redis fan-out to open portal pages, and the helper that publishes them.
pub mod sse;
/// The built portal app: the app shell and the hashed assets.
pub mod static_files;

pub use extractor::{PortalSession, PreviewAccess};
pub use sse::portal_events;

#[cfg(test)]
mod accounts_postgres_tests;
#[cfg(test)]
mod host_tests;

/// The portal settings in force, read in one statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PortalRules {
    /// The code rules.
    pub codes: CodeRules,
    /// Idle expiry of a session (`portal.session_idle_minutes`).
    pub idle: Duration,
    /// Absolute life of a session (`portal.session_hours`).
    pub absolute: Duration,
}

const RULE_KEYS: [&str; 6] = [
    "portal.code_minutes",
    "portal.code_attempts",
    "portal.code_resend_seconds",
    "portal.codes_per_hour",
    "portal.session_idle_minutes",
    "portal.session_hours",
];

/// Why the rules could not be read.
#[derive(Debug, thiserror::Error)]
pub enum RulesError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// A stored value is not a whole number.
    #[error("setting {0} is not a whole number")]
    BadValue(&'static str),
}

/// The newest value of each portal setting, or its registry default: ONE statement for all six
/// (a primary key probe per key), whatever the history of changes.
pub async fn load_rules(pool: &PgPool) -> Result<PortalRules, RulesError> {
    let rows: Vec<(String, Value)> = sqlx::query_as(
        "SELECT DISTINCT ON (key) key, value FROM ss_settings \
          WHERE key = ANY($1) ORDER BY key, version DESC",
    )
    .bind(
        RULE_KEYS
            .iter()
            .map(|k| (*k).to_owned())
            .collect::<Vec<_>>(),
    )
    .fetch_all(pool)
    .await?;
    let int = |key: &'static str| -> Result<i64, RulesError> {
        let stored = rows.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        let value = stored.or_else(|| registry::def(key).map(|d| &d.default));
        value
            .and_then(Value::as_i64)
            .ok_or(RulesError::BadValue(key))
    };
    Ok(PortalRules {
        codes: CodeRules {
            ttl_ms: int("portal.code_minutes")? * 60_000,
            attempts: int("portal.code_attempts")?,
            resend_ms: int("portal.code_resend_seconds")? * 1000,
            per_hour: int("portal.codes_per_hour")?,
        },
        idle: Duration::minutes(int("portal.session_idle_minutes")?),
        absolute: Duration::hours(int("portal.session_hours")?),
    })
}

/// Everything the portal routes and extractors share.
pub struct PortalState {
    /// The database (the `ss_app` pool).
    pub pool: PgPool,
    /// The clock every expiry reads (the Clock port, so the test clock can move it).
    pub clock: Arc<dyn Clock>,
    /// The code store; `None` when no `SS_SECRETS_KEK` is set (then no code is made).
    pub codes: Option<Codes>,
    /// Where codes go out.
    pub code_sender: Arc<dyn CodeSender>,
    /// The previews store.
    pub previews: Arc<dyn PreviewLinks>,
    /// The session cookie's name.
    pub cookie_name: &'static str,
}

impl PortalState {
    /// The session cookie's value in a request's headers.
    pub fn session_cookie(&self, headers: &HeaderMap) -> Option<String> {
        headers
            .get_all(COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find_map(|h| session::cookie_value(h, self.cookie_name))
            .map(str::to_owned)
    }
}

/// The cookie's name: `__Host-ss_portal` on canary and prod (the prefix makes the browser refuse a
/// cookie that is not `Secure`, has a `Domain` or is not on `/`), `ss_portal` everywhere else.
pub fn cookie_name_for(env: SsEnv) -> &'static str {
    match env {
        SsEnv::Canary | SsEnv::Prod => "__Host-ss_portal",
        SsEnv::Dev | SsEnv::Unset => "ss_portal",
    }
}

/// The portal state for a running relay.
pub fn state_for(state: &Arc<AppState>) -> Arc<PortalState> {
    let codes = state
        .config
        .ss
        .secrets_kek
        .as_ref()
        .map(|kek| Codes::new(state.redis_pool.clone(), kek));
    Arc::new(PortalState {
        pool: state.db.ss_writer_pool().clone(),
        clock: Arc::new(super::notices::InstalledClock),
        codes,
        code_sender: Arc::new(InstalledCodeSender),
        previews: Arc::new(InstalledPreviewLinks),
        cookie_name: cookie_name_for(state.config.ss.env),
    })
}

/// The details of a client's activity line: `kind` is always `client`, plus what the action carried.
pub fn client_details(extra: Value) -> Value {
    let mut details = serde_json::Map::new();
    if let Value::Object(map) = extra {
        details.extend(map);
    }
    details.insert("kind".to_owned(), json!("client"));
    Value::Object(details)
}

/// The lines a client's actions write. `activity::ACTIONS` is Phase 1's closed list, so the portal
/// writes through the same `buzz_audit` writer (the same chain) with its own checked list.
pub const CLIENT_ACTIONS: [&str; 2] = ["client.signed_in", "client.signed_out"];

/// Write one client activity line, as `Actor::Person(account_id)` with `details.kind = "client"`.
pub async fn record_client(
    conn: &mut sqlx::PgConnection,
    account_id: Uuid,
    action: &'static str,
    details: Value,
) -> Result<i64, String> {
    if !CLIENT_ACTIONS.contains(&action) {
        return Err(format!("unknown client action {action}"));
    }
    buzz_audit::append_activity(
        conn,
        buzz_audit::NewActivityEntry {
            community_id: CommunityId::from_uuid(SS_COMMUNITY_ID),
            action: action.to_owned(),
            fields: buzz_audit::ActivityFields {
                actor_kind: "person".to_owned(),
                actor_id: Some(account_id.to_string()),
                owner_admin_id: None,
                target_kind: "client_account".to_owned(),
                target_id: account_id.to_string(),
            },
            detail: client_details(details),
        },
    )
    .await
    .map_err(|e| e.to_string())
}

// ---- identity for the live events -----------------------------------------------------------------

/// Who an open event stream belongs to: a session cookie, or a preview token header.
pub struct SessionIdentity {
    portal: Arc<PortalState>,
}

impl SessionIdentity {
    /// An identity source over `portal`.
    pub fn new(portal: Arc<PortalState>) -> Self {
        Self { portal }
    }
}

#[async_trait]
impl sse::PortalIdentity for SessionIdentity {
    async fn resolve(&self, headers: &HeaderMap) -> Option<sse::PortalCaller> {
        let portal = &self.portal;
        if let Some(token) = portal.session_cookie(headers) {
            return match session::resolve(&portal.pool, &token, portal.clock.now()).await {
                Ok(Some(caller)) => Some(sse::PortalCaller {
                    business_id: caller.business_id,
                    credential: format!("s:{}", caller.session_id),
                }),
                _ => None,
            };
        }
        let token = headers
            .get(extractor::PREVIEW_TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|t| !t.is_empty() && t.len() <= 256)?;
        match portal.previews.resolve(token).await {
            Ok(extractor::PreviewLookup::Valid { business_id }) => Some(sse::PortalCaller {
                business_id,
                credential: format!("p:{token}"),
            }),
            _ => None,
        }
    }

    async fn is_still_valid(&self, caller: &sse::PortalCaller) -> bool {
        let portal = &self.portal;
        if let Some(id) = caller.credential.strip_prefix("s:") {
            let Ok(id) = Uuid::parse_str(id) else {
                return false;
            };
            return session::is_live(&portal.pool, id, portal.clock.now())
                .await
                .unwrap_or(false);
        }
        if let Some(token) = caller.credential.strip_prefix("p:") {
            return matches!(
                portal.previews.resolve(token).await,
                Ok(extractor::PreviewLookup::Valid { business_id }) if business_id == caller.business_id
            );
        }
        false
    }
}

/// The identity source for the live events stream.
pub fn identity(portal: &Arc<PortalState>) -> Arc<dyn sse::PortalIdentity> {
    Arc::new(SessionIdentity::new(Arc::clone(portal)))
}

// ---- the sign-in routes -------------------------------------------------------------------------

/// How long a send for a code may take before it is given up (it runs after the answer).
const SEND_TIMEOUT: StdDuration = StdDuration::from_secs(30);

/// The routes `POST /api/ss/portal/auth/{code,verify,logout}`.
pub fn routes(portal: Arc<PortalState>) -> Router {
    Router::new()
        .route("/api/ss/portal/auth/code", post(request_code))
        .route("/api/ss/portal/auth/verify", post(verify_code))
        .route("/api/ss/portal/auth/logout", post(logout))
        .with_state(portal)
}

fn accepted() -> Response {
    (StatusCode::ACCEPTED, Json(json!({"accepted": true}))).into_response()
}

fn wrong_code() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({
            "error": "code_wrong_or_expired",
            "message": "That code is not right, or it has run out. Ask for a new one.",
        })),
    )
        .into_response()
}

fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"error": "unavailable", "message": "Try again in a moment."})),
    )
        .into_response()
}

#[derive(Deserialize)]
struct CodeBody {
    cell: String,
}

#[derive(Deserialize)]
struct VerifyBody {
    cell: String,
    code: String,
}

/// What a request's limits are counted against: the number as digits, or, for text that is not a
/// number, a clipped copy of the text. (Every request is counted, so a limit never says whether a
/// number has an account.)
fn limit_subject(cell: &str) -> String {
    wa_id_of(cell)
        .unwrap_or_else(|| format!("raw:{}", cell.trim().chars().take(64).collect::<String>()))
}

async fn request_code(State(portal): State<Arc<PortalState>>, body: Bytes) -> Response {
    // Whatever the body is, the answer is the same: it is read leniently and never rejected.
    let cell = serde_json::from_slice::<CodeBody>(&body)
        .map(|b| b.cell)
        .unwrap_or_default();
    let Some(codes) = portal.codes.clone() else {
        tracing::warn!("sign-in codes are off: SS_SECRETS_KEK is not set");
        return accepted();
    };
    let rules = match load_rules(&portal.pool).await {
        Ok(rules) => rules,
        Err(error) => {
            tracing::error!(%error, "could not read the portal settings");
            return accepted();
        }
    };
    let subject = limit_subject(&cell);
    let wa_id = wa_id_of(&cell);
    let account = match &wa_id {
        Some(wa_id) => match accounts::find_active_by_cell(&portal.pool, wa_id).await {
            Ok(account) => account,
            Err(error) => {
                tracing::error!(%error, "could not look up the account for a code");
                None
            }
        },
        None => None,
    };
    let code = account.is_some().then(Codes::new_code);
    let now_ms = portal.clock.now().timestamp_millis();
    match codes
        .request(
            &subject,
            code.as_ref().map(|c| c.as_str()),
            rules.codes,
            now_ms,
        )
        .await
    {
        Ok(
            Requested::Gap {
                retry_after_seconds,
            }
            | Requested::HourlyCap {
                retry_after_seconds,
            },
        ) => {
            let mut response = (
                StatusCode::TOO_MANY_REQUESTS,
                Json(json!({
                    "error": "rate_limited",
                    "message": "Please wait before asking for another code.",
                    "retryAfterSeconds": retry_after_seconds,
                })),
            )
                .into_response();
            if let Ok(value) = HeaderValue::from_str(&retry_after_seconds.to_string()) {
                response.headers_mut().insert(RETRY_AFTER, value);
            }
            response
        }
        Ok(Requested::Stored) => {
            if let (Some(wa_id), Some(code)) = (wa_id, code) {
                // After the answer: how long a request takes must not say whether a number has an
                // account. A failed send leaves the person to ask again after the gap.
                tokio::spawn(async move {
                    let sent = tokio::time::timeout(
                        SEND_TIMEOUT,
                        portal.code_sender.send_code(&wa_id, &code),
                    )
                    .await;
                    match sent {
                        Ok(Ok(())) => {}
                        Ok(Err(error)) => tracing::warn!(%error, "a sign-in code was not sent"),
                        Err(_) => tracing::warn!("a sign-in code took too long to send"),
                    }
                });
            }
            accepted()
        }
        Ok(Requested::Counted) => accepted(),
        Err(error) => {
            tracing::error!(%error, "could not store a sign-in code");
            accepted()
        }
    }
}

fn session_cookie_header(name: &str, value: &str, max_age_seconds: i64) -> Option<HeaderValue> {
    HeaderValue::from_str(&format!(
        "{name}={value}; Path=/; HttpOnly; Secure; SameSite=Lax; Max-Age={max_age_seconds}"
    ))
    .ok()
}

async fn verify_code(State(portal): State<Arc<PortalState>>, body: Bytes) -> Response {
    let Ok(body) = serde_json::from_slice::<VerifyBody>(&body) else {
        return wrong_code();
    };
    let (Some(codes), Some(wa_id)) = (portal.codes.clone(), wa_id_of(&body.cell)) else {
        return wrong_code();
    };
    let code = body.code.trim();
    if !Codes::is_well_formed(code) {
        return wrong_code();
    }
    let rules = match load_rules(&portal.pool).await {
        Ok(rules) => rules,
        Err(error) => {
            tracing::error!(%error, "could not read the portal settings");
            return unavailable();
        }
    };
    let now = portal.clock.now();
    match codes
        .verify(&wa_id, code, rules.codes, now.timestamp_millis())
        .await
    {
        Ok(true) => {}
        Ok(false) => return wrong_code(),
        Err(error) => {
            tracing::error!(%error, "could not check a sign-in code");
            return unavailable();
        }
    }
    let account = match accounts::find_active_by_cell(&portal.pool, &wa_id).await {
        Ok(Some(account)) => account,
        // The code was right but the account is gone or unpaid: indistinguishable from a wrong one.
        Ok(None) => return wrong_code(),
        Err(error) => {
            tracing::error!(%error, "could not look up the account at sign-in");
            return unavailable();
        }
    };
    let created = async {
        let mut tx = portal.pool.begin().await.map_err(|e| e.to_string())?;
        let session = session::create(&mut tx, account.id, now, rules.idle, rules.absolute)
            .await
            .map_err(|e| e.to_string())?;
        sqlx::query(
            "UPDATE ss_client_accounts SET signed_in_at = COALESCE(signed_in_at, $2) WHERE id = $1",
        )
        .bind(account.id)
        .bind(now)
        .execute(&mut *tx)
        .await
        .map_err(|e| e.to_string())?;
        record_client(&mut tx, account.id, "client.signed_in", json!({}))
            .await
            .map_err(|e| e.to_string())?;
        tx.commit().await.map_err(|e| e.to_string())?;
        Ok::<_, String>(session)
    }
    .await;
    let session = match created {
        Ok(session) => session,
        Err(error) => {
            tracing::error!(%error, "could not start a portal session");
            return unavailable();
        }
    };

    // The first sign-in ends the preview links. Repeated at later sign-ins until it has worked once.
    if account.previews_revoked_at.is_none() {
        match portal
            .previews
            .revoke_all(account.business_id, "signed_in")
            .await
        {
            Ok(_) => {
                let marked = sqlx::query(
                    "UPDATE ss_client_accounts SET previews_revoked_at = COALESCE(previews_revoked_at, $2) \
                      WHERE id = $1",
                )
                .bind(account.id)
                .bind(now)
                .execute(&portal.pool)
                .await;
                if let Err(error) = marked {
                    tracing::error!(%error, "could not record that the preview links were revoked");
                }
            }
            Err(error) => {
                tracing::error!(%error, "could not revoke the preview links at sign-in; will retry at the next one");
            }
        }
    }

    let max_age = (session.expires_at - now).num_seconds().max(0);
    let mut response = Json(json!({"businessId": account.business_id})).into_response();
    if let Some(cookie) = session_cookie_header(portal.cookie_name, &session.token, max_age) {
        response.headers_mut().insert(SET_COOKIE, cookie);
    }
    response
}

async fn logout(State(portal): State<Arc<PortalState>>, headers: HeaderMap) -> Response {
    if let Some(token) = portal.session_cookie(&headers) {
        let now = portal.clock.now();
        let outcome = async {
            let mut tx = portal.pool.begin().await.map_err(|e| e.to_string())?;
            let revoked: Option<Uuid> = sqlx::query_scalar(
                "UPDATE ss_portal_sessions SET revoked_at = $2 \
                  WHERE token_hash = $1 AND revoked_at IS NULL RETURNING account_id",
            )
            .bind(session::hash_token(&token).to_vec())
            .bind(now)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| e.to_string())?;
            if let Some(account_id) = revoked {
                record_client(&mut tx, account_id, "client.signed_out", json!({}))
                    .await
                    .map_err(|e| e.to_string())?;
            }
            tx.commit().await.map_err(|e| e.to_string())?;
            Ok::<_, String>(())
        }
        .await;
        if let Err(error) = outcome {
            tracing::error!(%error, "could not sign a portal session out");
            return unavailable();
        }
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    // Clear the cookie whether or not there was a session.
    let cleared = Zeroizing::new(String::new());
    if let Some(cookie) = session_cookie_header(portal.cookie_name, &cleared, 0) {
        response.headers_mut().insert(SET_COOKIE, cookie);
    }
    response
}
