//! Entrepreneur sign-in by WhatsApp code and portal sessions.
//!
//! Routes (all under `/api/ss/team`, served on the team host):
//!
//! * `POST /auth/code { cell }`: always `202` for a request that passes the limits, a known number
//!   or not. A person on file (and not left) gets a WhatsApp code; a stranger gets nothing.
//! * `POST /auth/verify { cell, code }`: `200 { status, nextStep }` and the `ss_team` cookie, or
//!   `401 wrong_code`.
//! * `POST /auth/signout`: ends every session of the person (all their devices), `204`.
//! * `GET /me`, `PATCH /me { language, notifyWhatsapp }`, `POST /tips/seen { tip }`.
//!
//! Other tasks' portal routes take a [`CurrentEntrepreneur`] argument. It reads the cookie, finds
//! the live session, refuses a mutation whose `Origin` is not the team host (`403 bad_origin`),
//! refuses a signed-out or left person (`401 not_signed_in`) and slides the session. A route that
//! is not open to every status then calls [`CurrentEntrepreneur::require_status`] (`403 not_yet`).
//!
//! ## The code
//!
//! Six digits, 10 minutes. Redis holds only a keyed hash of it (`ss:team:code:<hash of cell>`),
//! with a try counter beside it. [`CHECK_SCRIPT`] checks and spends it in one atomic step: a right
//! code is removed with `GETDEL` (of two checks at once exactly one wins), the fifth wrong try
//! removes the code, and a code that is gone answers like a wrong one. A number nobody holds a
//! code for takes the same road, so the answer says nothing about who is on file.
//!
//! Limits, all keyed by hashes so Redis never holds a number or an address: 30 seconds between two
//! codes for one number, 5 codes an hour per number and 5 an hour per address (the IPv4 address,
//! or the /64 of an IPv6 one), 30 checks a minute per address. They count every well-formed
//! request alike, known number or not, so a limit answer reveals nothing.
//!
//! ## The session
//!
//! A random 32 byte token in an `HttpOnly; Secure; SameSite=Lax` cookie, 30 days. Only its SHA-256
//! is stored (`ss_team_sessions.token_hash`). A session slides: when it was last seen over an hour
//! ago, the next request moves `expires_at` 30 days on, and `GET /me` (the portal's first call)
//! sends the cookie again so the browser's copy slides too. A person keeps at most
//! [`MAX_LIVE_SESSIONS`] live sessions; the oldest are ended when an 11th is made.
//!
//! The code and the token are never logged, never put in an error and never stored in clear.
//! Time comes from the [`Clock`](buzz_core::ss::clock::Clock) in the state, so the test clock
//! moves session expiry. Redis time-to-lives (the 10 minutes, the 30 seconds, the hour) run in real
//! time.
//!
//! ## Cost shapes
//!
//! Every statement is one indexed lookup of one person, one session or one agreement table end:
//!
//! * person by cell: `ss_entrepreneurs_cell_key` (unique), one row;
//! * session by token: `ss_team_sessions_token_hash_key` (unique), one row, joined to its person by
//!   primary key;
//! * make a session: one insert, one update by primary key, and the oldest-sessions sweep over the
//!   person's live sessions (partial index `ss_team_sessions_live_idx`, at most 11 rows);
//! * sign out: the person's live sessions by the same partial index;
//! * newest agreement and the person's newest signature: a backward scan of one primary key each.
//!
//! No query depends on the number of people, sessions or calls beyond the index depth.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::map_response;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Extension, Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use buzz_core::ss_entrepreneurs::lifecycle::{self, NextStep, Status};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use super::jobs::Job;
use super::EntrepreneurState;
use crate::ss::auth_link::{
    body_refused, ip_bucket, token_shape_ok, too_many, unavailable, ClientIp,
};
use crate::ss::session::{error_response, keyed_hash, Delivery};

/// The cookie that carries the session token.
pub const COOKIE_NAME: &str = "ss_team";
/// How long a session lives, counted from the last time it slid.
pub const SESSION_DAYS: i64 = 30;
/// A session slides when it was last seen more than this long ago (bounds writes to one an hour).
pub const SLIDE_AFTER: Duration = Duration::from_secs(3600);
/// Live sessions one person may hold; making another ends the oldest.
pub const MAX_LIVE_SESSIONS: i64 = 10;

/// Digits in a code.
pub const CODE_DIGITS: usize = 6;
/// How long a code works.
pub const CODE_TTL_SECS: u64 = 10 * 60;
/// Wrong tries that end a code (the fifth wrong one removes it).
pub const MAX_WRONG_TRIES: u64 = 5;
/// Seconds between two codes for one number.
pub const RESEND_GAP_SECS: u64 = 30;
/// Codes per number per hour.
pub const CODES_PER_NUMBER_HOUR: u64 = 5;
/// Codes per address per hour.
pub const CODES_PER_IP_HOUR: u64 = 5;
/// Code checks per address per minute.
const VERIFY_IP_PER_MINUTE: u64 = 30;
/// The largest body these routes read; every real body is a few dozen bytes.
const MAX_BODY_BYTES: usize = 16 * 1024;
/// Tips one person may have marked seen.
const MAX_TIPS: i32 = 100;

const LABEL_CELL: &[u8] = b"signalstory-team-cell-v1\0";
const LABEL_CODE: &[u8] = b"signalstory-team-code-v1\0";
const LABEL_IP: &[u8] = b"signalstory-team-ip-v1\0";

/// Check and spend a code in one atomic step. `KEYS[1]` the code, `KEYS[2]` its try counter,
/// `ARGV[1]` the hash of what was typed, `ARGV[2]` the wrong tries allowed. Returns `1` for the
/// right code (removed with `GETDEL`), `0` for a wrong one, `-1` when there is no live code or
/// this try was over the allowance.
const CHECK_SCRIPT: &str = "\
local stored = redis.call('GET', KEYS[1])
if not stored then return -1 end
local tries = redis.call('INCR', KEYS[2])
local allowed = tonumber(ARGV[2])
if tries > allowed then
  redis.call('DEL', KEYS[1], KEYS[2])
  return -1
end
if stored == ARGV[1] then
  redis.call('GETDEL', KEYS[1])
  redis.call('DEL', KEYS[2])
  return 1
end
if tries >= allowed then
  redis.call('DEL', KEYS[1], KEYS[2])
end
return 0
";

/// Count one more in a fixed window: `INCR`, and start the window on the first one. Returns the
/// count and the seconds left in the window.
const COUNT_SCRIPT: &str = "\
local n = redis.call('INCR', KEYS[1])
local t = redis.call('TTL', KEYS[1])
if n == 1 or t < 0 then
  redis.call('EXPIRE', KEYS[1], ARGV[1])
  t = tonumber(ARGV[1])
end
return {n, t}
";

/// What the sign-in routes and the [`CurrentEntrepreneur`] extractor need beyond
/// [`EntrepreneurState`]: Redis, the key for hashes and the team host. The relay builds one at
/// startup and mounts the phase with [`team_router`]; it travels in the request's extensions.
#[derive(Clone)]
pub struct TeamAuth {
    redis: deadpool_redis::Pool,
    hash_key: [u8; 32],
    origins: Vec<String>,
    delivery: Delivery,
}

impl std::fmt::Debug for TeamAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The hash key stays out of every log.
        f.debug_struct("TeamAuth")
            .field("origins", &self.origins)
            .field("delivery", &self.delivery)
            .finish_non_exhaustive()
    }
}

impl TeamAuth {
    /// Sign-in over `redis`, hashing with `hash_key` (derived from the account key, see
    /// `session::derive_hash_key`), for the team site at `team_host` (a host, with its port when it
    /// has one, for example `team.signalstory.co.za`). Mutations must carry `Origin:
    /// https://<team_host>`; `allow_http` also accepts `http://<team_host>` for local development.
    /// Codes are sent after the response ([`Delivery::Background`]).
    pub fn new(
        redis: deadpool_redis::Pool,
        hash_key: [u8; 32],
        team_host: &str,
        allow_http: bool,
    ) -> Self {
        let host = team_host.trim().trim_end_matches('/').to_ascii_lowercase();
        let mut origins = vec![format!("https://{host}")];
        if allow_http {
            origins.push(format!("http://{host}"));
        }
        Self {
            redis,
            hash_key,
            origins,
            delivery: Delivery::Background,
        }
    }

    /// Send codes before the response (tests read the notices port right after the request).
    #[must_use]
    pub fn with_delivery(mut self, delivery: Delivery) -> Self {
        self.delivery = delivery;
        self
    }

    fn cell_hash(&self, cell: &str) -> [u8; 32] {
        keyed_hash(&self.hash_key, LABEL_CELL, &[cell.as_bytes()])
    }

    fn code_key(&self, cell: &str) -> String {
        format!("ss:team:code:{}", hex::encode(self.cell_hash(cell)))
    }

    fn tries_key(&self, cell: &str) -> String {
        format!("ss:team:tries:{}", hex::encode(self.cell_hash(cell)))
    }

    fn gap_key(&self, cell: &str) -> String {
        format!("ss:team:gap:{}", hex::encode(self.cell_hash(cell)))
    }

    fn cell_hour_key(&self, cell: &str) -> String {
        format!("ss:team:hour:{}", hex::encode(self.cell_hash(cell)))
    }

    fn ip_hour_key(&self, ip: std::net::IpAddr) -> String {
        let hash = keyed_hash(&self.hash_key, LABEL_IP, &[ip_bucket(ip).as_slice()]);
        format!("ss:team:iphour:{}", hex::encode(hash))
    }

    fn ip_verify_key(&self, ip: std::net::IpAddr) -> String {
        let hash = keyed_hash(&self.hash_key, LABEL_IP, &[ip_bucket(ip).as_slice()]);
        format!("ss:team:ipverify:{}", hex::encode(hash))
    }

    /// The hash Redis keeps for `code` typed for `cell`. Bound to the number, so a code for one
    /// number is never a hash of another's.
    fn code_hash(&self, cell: &str, code: &str) -> String {
        hex::encode(keyed_hash(
            &self.hash_key,
            LABEL_CODE,
            &[cell.as_bytes(), code.as_bytes()],
        ))
    }

    /// The Redis key of the resend gap for `cell` (tests clear it to ask for another code).
    #[cfg(test)]
    pub(crate) fn gap_key_for(&self, cell: &str) -> String {
        self.gap_key(cell)
    }

    /// Whether `headers` carry the team site's `Origin`.
    fn origin_ok(&self, headers: &HeaderMap) -> bool {
        headers
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|origin| self.origins.iter().any(|a| a.eq_ignore_ascii_case(origin)))
    }

    /// Make a code for `cell`, keep its hash for 10 minutes (with a fresh try counter) and return
    /// it. A new code replaces the old one.
    pub(crate) async fn issue_code(&self, cell: &str) -> Result<String, ()> {
        let code = random_code();
        let mut conn = self.redis.get().await.map_err(|_| ())?;
        redis::pipe()
            .atomic()
            .cmd("SET")
            .arg(self.code_key(cell))
            .arg(self.code_hash(cell, &code))
            .arg("EX")
            .arg(CODE_TTL_SECS)
            .ignore()
            .cmd("SET")
            .arg(self.tries_key(cell))
            .arg(0)
            .arg("EX")
            .arg(CODE_TTL_SECS)
            .ignore()
            .query_async::<()>(&mut *conn)
            .await
            .map_err(|_| ())?;
        Ok(code)
    }

    /// Forget the code and the gap for `cell` (a code that could not be delivered must not hold
    /// the person back).
    async fn release(&self, cell: &str) {
        let released: Result<(), ()> = async {
            let mut conn = self.redis.get().await.map_err(|_| ())?;
            redis::cmd("DEL")
                .arg(self.code_key(cell))
                .arg(self.tries_key(cell))
                .arg(self.gap_key(cell))
                .query_async::<()>(&mut *conn)
                .await
                .map_err(|_| ())
        }
        .await;
        if released.is_err() {
            tracing::warn!("team sign-in: could not release an undelivered code");
        }
    }

    /// Count one more in the window at `key`: `(count, seconds left)`.
    async fn count(&self, key: &str, window_secs: u64) -> Result<(u64, u64), ()> {
        let mut conn = self.redis.get().await.map_err(|_| ())?;
        let (count, left): (u64, i64) = redis::cmd("EVAL")
            .arg(COUNT_SCRIPT)
            .arg(1)
            .arg(key)
            .arg(window_secs)
            .query_async(&mut *conn)
            .await
            .map_err(|_| ())?;
        Ok((count, u64::try_from(left).unwrap_or(window_secs).max(1)))
    }

    /// Check `code` for `cell` and spend it when right. `Ok(true)` only for the right code.
    async fn check_code(&self, cell: &str, code: &str) -> Result<bool, ()> {
        let mut conn = self.redis.get().await.map_err(|_| ())?;
        let outcome: i64 = redis::cmd("EVAL")
            .arg(CHECK_SCRIPT)
            .arg(2)
            .arg(self.code_key(cell))
            .arg(self.tries_key(cell))
            .arg(self.code_hash(cell, code))
            .arg(MAX_WRONG_TRIES)
            .query_async(&mut *conn)
            .await
            .map_err(|_| ())?;
        Ok(outcome == 1)
    }
}

/// A uniformly random six digit code (`000000` to `999999`, no modulo bias).
fn random_code() -> String {
    // The largest multiple of a million below 2^32: draws at or over it are dropped.
    const LIMIT: u32 = 4_294_000_000;
    let n = loop {
        let n = rand::random::<u32>();
        if n < LIMIT {
            break n % 1_000_000;
        }
    };
    format!("{n:0width$}", width = CODE_DIGITS)
}

/// Whether `code` has the shape of a code: six ASCII digits.
fn code_shape_ok(code: &str) -> bool {
    code.len() == CODE_DIGITS && code.bytes().all(|b| b.is_ascii_digit())
}

/// A cell number as the database holds it (`+` and 7 to 15 digits), from what a person typed:
/// `+27 73 555 0118`, `0027...`, `27...` (eleven digits) or a South African national number with
/// its leading zero (`073 555 0118`). Anything else is not a number we know.
pub(crate) fn normalize_cell(raw: &str) -> Option<String> {
    let text = raw.trim();
    if text.is_empty() || text.chars().count() > 32 {
        return None;
    }
    let mut digits = String::new();
    let mut plus = false;
    for (index, c) in text.char_indices() {
        match c {
            '0'..='9' => digits.push(c),
            '+' if index == 0 => plus = true,
            ' ' | '-' | '(' | ')' => {}
            _ => return None,
        }
    }
    let e164 = if plus {
        digits
    } else if let Some(rest) = digits.strip_prefix("00") {
        rest.to_owned()
    } else if let Some(rest) = digits.strip_prefix('0') {
        format!("27{rest}")
    } else if digits.starts_with("27") && digits.len() == 11 {
        digits
    } else {
        return None;
    };
    let valid = (7..=15).contains(&e164.len()) && !e164.starts_with('0');
    valid.then(|| format!("+{e164}"))
}

// ---- errors ---------------------------------------------------------------------------------

/// Why a portal request was refused. Every variant is a complete answer.
#[derive(Debug)]
pub enum TeamError {
    /// No live session (no cookie, an unknown or ended session, or the person left): 401.
    NotSignedIn,
    /// A mutation without the team site's `Origin`: 403.
    BadOrigin,
    /// The person's status does not open this route yet: 403.
    NotYet(Status),
    /// Redis, the database or the sign-in wiring is not there: 503.
    Unavailable,
}

impl IntoResponse for TeamError {
    fn into_response(self) -> Response {
        match self {
            TeamError::NotSignedIn => error_response(
                StatusCode::UNAUTHORIZED,
                "not_signed_in",
                "Sign in to continue.",
            ),
            TeamError::BadOrigin => error_response(
                StatusCode::FORBIDDEN,
                "bad_origin",
                "That request did not come from the Signal Story team site.",
            ),
            TeamError::NotYet(status) => (
                StatusCode::FORBIDDEN,
                Json(json!({
                    "error": "not_yet",
                    "message": "This is not open to you yet.",
                    "status": status.as_str(),
                })),
            )
                .into_response(),
            TeamError::Unavailable => unavailable(),
        }
    }
}

// ---- the signed-in person -------------------------------------------------------------------

/// The signed-in entrepreneur of a portal request. Put it among a route's arguments: the route
/// then answers 401 without a live session and 403 `bad_origin` for a mutation from another site.
#[derive(Debug, Clone)]
pub struct CurrentEntrepreneur {
    /// Who is signed in.
    pub id: Uuid,
    /// Where they are in their life with us, as stored right now.
    pub status: Status,
    session_id: Uuid,
    refreshed: bool,
}

impl CurrentEntrepreneur {
    /// `Ok` when the person's status is one of `allowed`, else `403 not_yet`. A route that is not
    /// open to every status calls this first, for example `require_status(&[Status::Trial,
    /// Status::Active])` on the call list.
    pub fn require_status(&self, allowed: &[Status]) -> Result<(), TeamError> {
        if allowed.contains(&self.status) {
            Ok(())
        } else {
            Err(TeamError::NotYet(self.status))
        }
    }

    /// The session this request signed in with.
    pub fn session_id(&self) -> Uuid {
        self.session_id
    }
}

impl FromRequestParts<EntrepreneurState> for CurrentEntrepreneur {
    type Rejection = TeamError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &EntrepreneurState,
    ) -> Result<Self, Self::Rejection> {
        if is_mutation(&parts.method) {
            let team = parts
                .extensions
                .get::<Arc<TeamAuth>>()
                .ok_or(TeamError::Unavailable)?;
            if !team.origin_ok(&parts.headers) {
                return Err(TeamError::BadOrigin);
            }
        }
        let session = find_session(state, &parts.headers).await?;
        let Some(session) = session else {
            return Err(TeamError::NotSignedIn);
        };
        // A person who left has no portal, whatever sessions they still hold.
        if session.status == Status::Left {
            return Err(TeamError::NotSignedIn);
        }
        let refreshed = slide(state, &session).await;
        Ok(Self {
            id: session.entrepreneur_id,
            status: session.status,
            session_id: session.id,
            refreshed,
        })
    }
}

/// Anything but a safe method.
fn is_mutation(method: &Method) -> bool {
    !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// The extractor of the shared [`TeamAuth`] (503 when the phase was mounted without one).
struct Team(Arc<TeamAuth>);

impl<S: Send + Sync> FromRequestParts<S> for Team {
    type Rejection = TeamError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        match parts.extensions.get::<Arc<TeamAuth>>() {
            Some(team) => Ok(Self(Arc::clone(team))),
            None => {
                tracing::error!("team portal route reached without a TeamAuth");
                Err(TeamError::Unavailable)
            }
        }
    }
}

struct FoundSession {
    id: Uuid,
    entrepreneur_id: Uuid,
    status: Status,
    last_seen_at: DateTime<Utc>,
}

/// The token in the request's `Cookie` header(s), when it has the shape of one.
fn cookie_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(name, _)| *name == COOKIE_NAME)
        .map(|(_, value)| value.to_owned())
        .filter(|value| token_shape_ok(value))
}

fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// The live session for the cookie in `headers`. `Ok(None)` for no cookie, an unknown token, an
/// ended session or an expired one.
async fn find_session(
    state: &EntrepreneurState,
    headers: &HeaderMap,
) -> Result<Option<FoundSession>, TeamError> {
    let Some(token) = cookie_token(headers) else {
        return Ok(None);
    };
    let row: Option<(Uuid, Uuid, DateTime<Utc>, String)> = sqlx::query_as(
        "SELECT s.id, s.entrepreneur_id, s.last_seen_at, e.status \
         FROM ss_team_sessions s \
         JOIN ss_entrepreneurs e ON e.id = s.entrepreneur_id \
         WHERE s.token_hash = $1 AND s.revoked_at IS NULL AND s.expires_at > $2",
    )
    .bind(token_hash(&token))
    .bind(state.clock.now())
    .fetch_optional(&state.pool)
    .await
    .map_err(|error| {
        tracing::error!(error = %error, "team session lookup failed");
        TeamError::Unavailable
    })?;
    Ok(row.and_then(|(id, entrepreneur_id, last_seen_at, status)| {
        Some(FoundSession {
            id,
            entrepreneur_id,
            status: Status::parse(&status)?,
            last_seen_at,
        })
    }))
}

/// Move a session's expiry on when it was last seen over [`SLIDE_AFTER`] ago. Returns whether it
/// moved. A failed write is not an error for the request: the next request tries again, because
/// `last_seen_at` did not change.
async fn slide(state: &EntrepreneurState, session: &FoundSession) -> bool {
    let now = state.clock.now();
    let idle = now - session.last_seen_at;
    if idle <= chrono::Duration::from_std(SLIDE_AFTER).unwrap_or(chrono::Duration::hours(1)) {
        return false;
    }
    let moved = sqlx::query(
        "UPDATE ss_team_sessions SET last_seen_at = $2, expires_at = $3 \
         WHERE id = $1 AND revoked_at IS NULL",
    )
    .bind(session.id)
    .bind(now)
    .bind(now + chrono::Duration::days(SESSION_DAYS))
    .execute(&state.pool)
    .await;
    match moved {
        Ok(done) => done.rows_affected() == 1,
        Err(error) => {
            tracing::warn!(error = %error, "team session could not slide");
            false
        }
    }
}

// ---- cookies and answers --------------------------------------------------------------------

fn session_cookie(token: &str) -> HeaderValue {
    let max_age = SESSION_DAYS * 24 * 3600;
    cookie_value(&format!(
        "{COOKIE_NAME}={token}; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age={max_age}"
    ))
}

fn clearing_cookie() -> HeaderValue {
    cookie_value(&format!(
        "{COOKIE_NAME}=; HttpOnly; Secure; SameSite=Lax; Path=/; Max-Age=0"
    ))
}

fn cookie_value(text: &str) -> HeaderValue {
    // The token is base64url and everything else is fixed text, so this is always a valid value.
    HeaderValue::from_str(text).unwrap_or_else(|_| HeaderValue::from_static(""))
}

/// Every answer of the team API says "do not store this": a signed-out person pressing back must
/// see the sign-in screen, not a cached page of private data.
async fn no_store(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

fn wrong_code() -> Response {
    error_response(
        StatusCode::UNAUTHORIZED,
        "wrong_code",
        "That code is not right. Ask for a new one.",
    )
}

fn limited(retry_after: u64) -> Response {
    too_many(
        "too_many_codes",
        "Too many codes for this number. Try again later.",
        retry_after,
    )
}

fn bad_request(code: &'static str, message: &'static str) -> Response {
    error_response(StatusCode::BAD_REQUEST, code, message)
}

// ---- POST /auth/code ------------------------------------------------------------------------

#[derive(Deserialize)]
struct CodeRequest {
    cell: String,
}

fn code_accepted() -> Response {
    (
        StatusCode::ACCEPTED,
        Json(json!({"status": "code_requested", "retryAfterSeconds": RESEND_GAP_SECS})),
    )
        .into_response()
}

async fn request_code(
    State(state): State<EntrepreneurState>,
    Team(team): Team,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if !team.origin_ok(&headers) {
        return TeamError::BadOrigin.into_response();
    }
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    // A malformed number takes the same road as a good one (same limits, same lookup, same 202).
    let raw = serde_json::from_slice::<CodeRequest>(&body)
        .map(|r| r.cell)
        .unwrap_or_default();
    let normalized = normalize_cell(&raw);
    let cell = normalized
        .clone()
        .unwrap_or_else(|| raw.trim().chars().take(64).collect());

    // 1. The address limit first, so a flood of different numbers cannot fill Redis.
    match team.count(&team.ip_hour_key(ip), 3600).await {
        Ok((count, _)) if count <= CODES_PER_IP_HOUR => {}
        Ok((_, left)) => return limited(left),
        Err(()) => return unavailable(),
    }
    // 2. One code per number per 30 seconds: SET NX on a short key.
    let first: Result<Option<String>, ()> = async {
        let mut conn = team.redis.get().await.map_err(|_| ())?;
        redis::cmd("SET")
            .arg(team.gap_key(&cell))
            .arg("1")
            .arg("NX")
            .arg("EX")
            .arg(RESEND_GAP_SECS)
            .query_async(&mut *conn)
            .await
            .map_err(|_| ())
    }
    .await;
    match first {
        Ok(Some(_)) => {}
        Ok(None) => {
            return too_many(
                "too_soon",
                "A code was just sent. Try again in 30 seconds.",
                RESEND_GAP_SECS,
            )
        }
        Err(()) => return unavailable(),
    }
    // 3. Codes per number per hour.
    match team.count(&team.cell_hour_key(&cell), 3600).await {
        Ok((count, _)) if count <= CODES_PER_NUMBER_HOUR => {}
        Ok((_, left)) => return limited(left),
        Err(()) => return unavailable(),
    }

    // Every well-formed number costs the same lookup; only a person on file who has not left
    // gets a code.
    let probe = normalized.as_deref().unwrap_or("+0");
    let person: Result<Option<(Uuid, String)>, sqlx::Error> = sqlx::query_as(
        "SELECT id, language FROM ss_entrepreneurs WHERE cell = $1 AND status <> 'left'",
    )
    .bind(probe)
    .fetch_optional(&state.pool)
    .await;
    let person = match person {
        Ok(person) => person.filter(|_| normalized.is_some()),
        Err(error) => {
            tracing::error!(error = %error, "team sign-in: person lookup failed");
            return unavailable();
        }
    };
    let Some((_, language)) = person else {
        tracing::info!("team sign-in: number is not on file, nothing sent");
        return code_accepted();
    };

    let Ok(code) = team.issue_code(&cell).await else {
        return unavailable();
    };
    let notices = Arc::clone(&state.ports.notices);
    let delivery = {
        let team = Arc::clone(&team);
        let cell = cell.clone();
        async move {
            if let Err(error) = notices.send_code(&cell, &code, &language).await {
                // The code is a secret; whatever the adapter put in its error, it is not logged.
                let text = error.to_string().replace(&code, "******");
                tracing::warn!(error = %text, "team sign-in: the code was not delivered");
                // A code that never left must not hold the person back (the hourly count
                // stays spent, so this cannot be used to ask for more than 5 an hour).
                team.release(&cell).await;
            }
        }
    };
    match team.delivery {
        Delivery::Inline => delivery.await,
        Delivery::Background => {
            tokio::spawn(delivery);
        }
    }
    code_accepted()
}

// ---- POST /auth/verify ----------------------------------------------------------------------

#[derive(Deserialize)]
struct VerifyRequest {
    cell: String,
    code: String,
}

async fn verify_code(
    State(state): State<EntrepreneurState>,
    Team(team): Team,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if !team.origin_ok(&headers) {
        return TeamError::BadOrigin.into_response();
    }
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let Ok(request) = serde_json::from_slice::<VerifyRequest>(&body) else {
        return bad_request("bad_request", "That request was not understood.");
    };
    match team.count(&team.ip_verify_key(ip), 60).await {
        Ok((count, _)) if count <= VERIFY_IP_PER_MINUTE => {}
        Ok((_, left)) => {
            return too_many("slow_down", "Too many requests. Try again shortly.", left)
        }
        Err(()) => return unavailable(),
    }
    // A number or a code of the wrong shape cannot be right; it is refused like a wrong code.
    let Some(cell) = normalize_cell(&request.cell) else {
        return wrong_code();
    };
    let code = request.code.trim();
    if !code_shape_ok(code) {
        return wrong_code();
    }
    // The check runs for every well-formed number, known or not: a stranger's answer is the
    // answer of a number with no live code.
    match team.check_code(&cell, code).await {
        Ok(true) => {}
        Ok(false) => return wrong_code(),
        Err(()) => return unavailable(),
    }
    match sign_in(&state, &cell).await {
        Ok(Some(done)) => {
            let mut response = Json(json!({
                "status": done.status.as_str(),
                "nextStep": done.next_step,
            }))
            .into_response();
            response
                .headers_mut()
                .insert(header::SET_COOKIE, session_cookie(&done.token));
            response
        }
        // Spent a code for a number that has since left: nothing to sign in to.
        Ok(None) => wrong_code(),
        Err(error) => {
            tracing::error!(error = %error, "team sign-in: could not make the session");
            unavailable()
        }
    }
}

struct SignedIn {
    token: String,
    status: Status,
    next_step: Option<&'static str>,
}

/// Make a session for the person holding `cell`. `Ok(None)` when nobody on file holds it any
/// more (or they left).
async fn sign_in(state: &EntrepreneurState, cell: &str) -> Result<Option<SignedIn>, sqlx::Error> {
    let person: Option<(Uuid, String)> =
        sqlx::query_as("SELECT id, status FROM ss_entrepreneurs WHERE cell = $1")
            .bind(cell)
            .fetch_optional(&state.pool)
            .await?;
    let Some((id, status)) = person else {
        return Ok(None);
    };
    let Some(status) = Status::parse(&status).filter(|s| *s != Status::Left) else {
        return Ok(None);
    };
    let now = state.clock.now();
    let token = URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>());
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO ss_team_sessions (entrepreneur_id, token_hash, last_seen_at, expires_at) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(token_hash(&token))
    .bind(now)
    .bind(now + chrono::Duration::days(SESSION_DAYS))
    .execute(&mut *tx)
    .await?;
    // The code proves they hold the number.
    sqlx::query(
        "UPDATE ss_entrepreneurs SET cell_confirmed_at = $2 \
         WHERE id = $1 AND cell_confirmed_at IS NULL",
    )
    .bind(id)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    // Bound what one person can hold: end the oldest live sessions past the limit.
    sqlx::query(
        "UPDATE ss_team_sessions SET revoked_at = $2 \
         WHERE entrepreneur_id = $1 AND revoked_at IS NULL AND id NOT IN ( \
             SELECT id FROM ss_team_sessions \
             WHERE entrepreneur_id = $1 AND revoked_at IS NULL \
             ORDER BY created_at DESC, id DESC LIMIT $3)",
    )
    .bind(id)
    .bind(now)
    .bind(MAX_LIVE_SESSIONS)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let needs_signature = needs_signature(&state.pool, id, status).await?;
    Ok(Some(SignedIn {
        token,
        status,
        next_step: lifecycle::next_step(status, needs_signature).map(NextStep::as_str),
    }))
}

/// Whether the newest agreement version is one this person has not signed (or they signed none).
async fn signature_missing(pool: &PgPool, id: Uuid) -> Result<bool, sqlx::Error> {
    let (latest, signed): (Option<i32>, Option<i32>) = sqlx::query_as(
        "SELECT (SELECT max(version) FROM ss_agreement_versions), \
                (SELECT max(version) FROM ss_agreement_signatures WHERE entrepreneur_id = $1)",
    )
    .bind(id)
    .fetch_one(pool)
    .await?;
    Ok(latest.is_some_and(|latest| signed.is_none_or(|signed| signed < latest)))
}

/// [`signature_missing`], skipped for people who are not asked to sign (applied, waiting, declined
/// and left), so their requests cost no extra statement.
async fn needs_signature(pool: &PgPool, id: Uuid, status: Status) -> Result<bool, sqlx::Error> {
    if matches!(
        status,
        Status::Applied | Status::Waiting | Status::Declined | Status::Left
    ) {
        return Ok(false);
    }
    signature_missing(pool, id).await
}

// ---- POST /auth/signout ---------------------------------------------------------------------

async fn sign_out(
    State(state): State<EntrepreneurState>,
    Team(team): Team,
    headers: HeaderMap,
) -> Response {
    if !team.origin_ok(&headers) {
        return TeamError::BadOrigin.into_response();
    }
    let session = match find_session(&state, &headers).await {
        Ok(session) => session,
        Err(error) => return error.into_response(),
    };
    if let Some(session) = session {
        // Everywhere: every live session of this person, on every device.
        let ended = sqlx::query(
            "UPDATE ss_team_sessions SET revoked_at = $2 \
             WHERE entrepreneur_id = $1 AND revoked_at IS NULL",
        )
        .bind(session.entrepreneur_id)
        .bind(state.clock.now())
        .execute(&state.pool)
        .await;
        if let Err(error) = ended {
            // Propagate: the person must know they are still signed in.
            tracing::error!(error = %error, "team sign-out failed");
            return unavailable();
        }
    }
    let mut response = StatusCode::NO_CONTENT.into_response();
    response
        .headers_mut()
        .insert(header::SET_COOKIE, clearing_cookie());
    response
}

// ---- GET and PATCH /me, POST /tips/seen -----------------------------------------------------

/// The signed-in person as the portal's session shows them.
async fn me_view(
    state: &EntrepreneurState,
    me: &CurrentEntrepreneur,
) -> Result<Value, sqlx::Error> {
    let (name, language, notify_whatsapp, tips_seen): (String, String, bool, Vec<String>) =
        sqlx::query_as(
            "SELECT name, language, notify_whatsapp, tips_seen FROM ss_entrepreneurs WHERE id = $1",
        )
        .bind(me.id)
        .fetch_one(&state.pool)
        .await?;
    let needs = needs_signature(&state.pool, me.id, me.status).await?;
    Ok(json!({
        "id": me.id,
        "name": name,
        "status": me.status.as_str(),
        "nextStep": lifecycle::next_step(me.status, needs).map(NextStep::as_str),
        "needsSignature": needs,
        "language": language,
        "notifyWhatsapp": notify_whatsapp,
        "tipsSeen": tips_seen,
    }))
}

fn me_response(view: Result<Value, sqlx::Error>) -> Response {
    match view {
        Ok(view) => Json(view).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "team /me failed");
            unavailable()
        }
    }
}

async fn get_me(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    headers: HeaderMap,
) -> Response {
    let mut response = me_response(me_view(&state, &me).await);
    // The session slid: send the cookie again so the browser's copy slides with it.
    if me.refreshed && response.status() == StatusCode::OK {
        if let Some(token) = cookie_token(&headers) {
            response
                .headers_mut()
                .insert(header::SET_COOKIE, session_cookie(&token));
        }
    }
    response
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct MeUpdate {
    language: Option<String>,
    notify_whatsapp: Option<bool>,
}

async fn patch_me(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let Ok(update) = serde_json::from_slice::<MeUpdate>(&body) else {
        return bad_request("bad_request", "That request was not understood.");
    };
    if update.language.is_none() && update.notify_whatsapp.is_none() {
        return bad_request("nothing_to_change", "Send a language or notifyWhatsapp.");
    }
    if update
        .language
        .as_deref()
        .is_some_and(|l| !matches!(l, "en" | "fr"))
    {
        return bad_request("bad_language", "Use en or fr.");
    }
    let saved = sqlx::query(
        "UPDATE ss_entrepreneurs SET language = COALESCE($2, language), \
         notify_whatsapp = COALESCE($3, notify_whatsapp) WHERE id = $1",
    )
    .bind(me.id)
    .bind(update.language)
    .bind(update.notify_whatsapp)
    .execute(&state.pool)
    .await;
    if let Err(error) = saved {
        tracing::error!(error = %error, "team /me update failed");
        return unavailable();
    }
    me_response(me_view(&state, &me).await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TipSeen {
    tip: String,
}

/// A tip id: 1 to 64 of letters, digits and `. _ : -`.
fn tip_ok(tip: &str) -> bool {
    (1..=64).contains(&tip.len())
        && tip
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b':' | b'-'))
}

async fn tip_seen(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let Ok(request) = serde_json::from_slice::<TipSeen>(&body) else {
        return bad_request("bad_request", "That request was not understood.");
    };
    if !tip_ok(&request.tip) {
        return bad_request("bad_tip", "That tip is not known.");
    }
    // Marking a tip twice changes nothing; past the cap nothing more is kept.
    let seen = sqlx::query(
        "UPDATE ss_entrepreneurs SET tips_seen = array_append(tips_seen, $2) \
         WHERE id = $1 AND NOT ($2 = ANY(tips_seen)) AND cardinality(tips_seen) < $3",
    )
    .bind(me.id)
    .bind(&request.tip)
    .bind(MAX_TIPS)
    .execute(&state.pool)
    .await;
    if let Err(error) = seen {
        tracing::error!(error = %error, "team tip update failed");
        return unavailable();
    }
    let tips: Result<Vec<String>, sqlx::Error> =
        sqlx::query_scalar("SELECT tips_seen FROM ss_entrepreneurs WHERE id = $1")
            .bind(me.id)
            .fetch_one(&state.pool)
            .await;
    match tips {
        Ok(tips) => Json(json!({"tipsSeen": tips})).into_response(),
        Err(error) => {
            tracing::error!(error = %error, "team tip read failed");
            unavailable()
        }
    }
}

// ---- registration ---------------------------------------------------------------------------

/// The HTTP routes of this module.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new()
        .route("/api/ss/team/auth/code", post(request_code))
        .route("/api/ss/team/auth/verify", post(verify_code))
        .route("/api/ss/team/auth/signout", post(sign_out))
        .route("/api/ss/team/me", get(get_me).patch(patch_me))
        .route("/api/ss/team/tips/seen", post(tip_seen))
        // Anyone on the internet can post here: the cap is checked while the body is read.
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(map_response(no_store))
}

/// Mount the whole phase for the team site: every route of the phase, with `team` in each
/// request (the sign-in routes and [`CurrentEntrepreneur`] read it) and `Cache-Control: no-store`
/// on every answer. The relay builds this once; tests build it over fakes.
pub fn team_router(state: EntrepreneurState, team: Arc<TeamAuth>) -> Router {
    super::routes()
        .layer(Extension(team))
        .layer(map_response(no_store))
        .with_state(state)
}

/// The scheduled jobs of this module. None: an ended or expired session is a row of a few bytes,
/// the sessions table has no index to find old rows by, and a person holds at most
/// [`MAX_LIVE_SESSIONS`] live ones.
pub fn jobs() -> Vec<Job> {
    Vec::new()
}
