//! The logo proxy: `GET /api/ss/logo?domain=` (P2-T33, ruling R9).
//!
//! This is the only way a screen gets a logo. The relay asks Logo.dev for it with the sealed token
//! and hands the browser only the picture:
//!
//! * The token is opened from the `logo_dev` connection for each fetch, sent to Logo.dev in the
//!   request it makes, and never put in a response, a header, a log line or an error.
//! * A domain is checked before anything else is done with it ([`valid_domain`]); anything that is
//!   not a plain public-looking name (an address, `localhost`, a port, a path, a user) is refused
//!   with 422 `bad_domain` and nothing is asked of Logo.dev.
//! * A found logo is kept 7 days in memory, and a missing one for an hour, so a list of 5,000 clients
//!   asks Logo.dev once per domain. The response says `Cache-Control: private, max-age=86400`.
//! * Each admin may ask 120 times a minute (429 `slow_down` after that).
//! * The reply is read with a cap of 256 KiB and must be a raster image (no SVG: it can carry
//!   script). Redirects are not followed. The call times out after 10 seconds.
//!
//! * One HTTP client is built when the proxy starts and shared by every fetch (connection reuse).
//! * Logo.dev is asked with `fallback=404`, so a domain it has no logo for answers 404 (remembered
//!   as "no logo") instead of a generated placeholder picture that would be cached for 7 days.
//! * Concurrent misses for the same domain share one fetch (single flight): 40 rows of the same
//!   client list ask Logo.dev once, and all 40 get the same answer. A failed fetch is shared by the
//!   requests that were waiting on it but is not remembered afterwards.
//!
//! PER MACHINE. The caches, the single-flight table and the 120-a-minute allowance live in this
//! process. The canary runs two machines, so the allowance is per machine (an admin can reach 240 a
//! minute across both) and each machine fetches a domain once for itself. That is acceptable for a
//! logo: the sealed token is the only shared state and nothing here is a security limit.
//!
//! Cost shape: a cache hit is two in-memory reads. A miss is one `ss_connections` primary key read
//! (the sealed token) and one HTTP call, once per domain however many ask at once. No list or scan.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use axum::extract::{Query, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::Router;
use serde::Deserialize;
use sqlx::PgPool;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::connections::kinds::ConnectionKind;
use super::connections::logo_dev::logo_url;
use super::connections::{open_sealed, ConnectionsState};
use super::permission::{ApiError, CurrentAdmin};

/// The largest picture kept and returned.
pub const MAX_LOGO_BYTES: usize = 256 * 1024;
/// How long a found logo is kept.
pub const FOUND_TTL: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// How long "no logo for this domain" is kept.
pub const MISSING_TTL: Duration = Duration::from_secs(60 * 60);
/// What an admin may ask for in one minute.
pub const REQUESTS_PER_MINUTE: usize = 120;
/// How long Logo.dev has to answer.
pub const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
/// The size asked of Logo.dev, in pixels.
pub const LOGO_SIZE: u32 = 128;

/// `Cache-Control` on a logo.
pub const CACHE_CONTROL: &str = "private, max-age=86400";

/// The raster types a logo may be.
const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];

/// The domain as the proxy uses it (lower case), or `None` when it is not a plain domain name.
///
/// Accepted: `^[a-z0-9]([a-z0-9-]*[a-z0-9])?(\.[a-z0-9]([a-z0-9-]*[a-z0-9])?)+$`, at most 253
/// characters (upper case is lowered first), with a last part that is not all digits, so an IPv4
/// address such as `127.0.0.1` is refused. `localhost`, `[::1]`, a path, a port and a user name all
/// fail the pattern.
pub fn valid_domain(raw: &str) -> Option<String> {
    let domain = raw.to_ascii_lowercase();
    if domain.is_empty() || domain.len() > 253 {
        return None;
    }
    let labels: Vec<&str> = domain.split('.').collect();
    if labels.len() < 2 {
        return None;
    }
    for label in &labels {
        let bytes = label.as_bytes();
        let (Some(first), Some(last)) = (bytes.first(), bytes.last()) else {
            return None;
        };
        if bytes.len() > 63 {
            return None;
        }
        let edge = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit();
        if !edge(first) || !edge(last) {
            return None;
        }
        if !bytes.iter().all(|b| edge(b) || *b == b'-') {
            return None;
        }
    }
    // An address is not a name: the last part of a real domain has a letter in it.
    let tld = labels.last()?;
    if tld.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(domain)
}

/// Where the Logo.dev token comes from.
#[async_trait]
pub trait TokenSource: Send + Sync {
    /// The opened token, or `None` when Logo.dev is not connected (or the key cannot be opened).
    async fn token(&self) -> Option<Zeroizing<String>>;
}

/// The sealed token of the `logo_dev` connection.
pub struct SealedToken {
    pool: PgPool,
    kek: Option<Arc<Zeroizing<[u8; 32]>>>,
}

#[async_trait]
impl TokenSource for SealedToken {
    async fn token(&self) -> Option<Zeroizing<String>> {
        let kek = self.kek.as_deref()?;
        let row: Result<Option<(Vec<u8>, String)>, sqlx::Error> = sqlx::query_as(
            "SELECT sealed_secret, kek_id FROM ss_connections \
             WHERE kind = $1 AND status <> 'not_connected' AND sealed_secret IS NOT NULL",
        )
        .bind(ConnectionKind::LogoDev.as_str())
        .fetch_optional(&self.pool)
        .await;
        match row {
            Ok(Some((stored, kek_id))) => {
                open_sealed(kek, ConnectionKind::LogoDev, &kek_id, &stored).ok()
            }
            Ok(None) => None,
            Err(error) => {
                tracing::warn!(%error, "could not read the logo token");
                None
            }
        }
    }
}

/// One kept logo.
pub struct Logo {
    content_type: String,
    bytes: Vec<u8>,
}

/// What the proxy shares between requests.
pub struct LogoState {
    base: Option<String>,
    tokens: Arc<dyn TokenSource>,
    found: moka::sync::Cache<String, Arc<Logo>>,
    missing: moka::sync::Cache<String, ()>,
    asked: Mutex<HashMap<Uuid, VecDeque<Instant>>>,
    /// Fetches in flight, one per domain: a second request for the same domain waits for the first.
    flights: Mutex<HashMap<String, Arc<tokio::sync::OnceCell<Outcome>>>>,
    /// The one client every fetch uses. `None` when it could not be built: every fetch then fails.
    client: Option<reqwest::Client>,
}

/// What a shared fetch came to, as every waiting request sees it.
#[derive(Clone)]
enum Outcome {
    Found(Arc<Logo>),
    Missing,
    Failed,
}

fn build_client(timeout: Duration) -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .ok()
}

impl LogoState {
    /// A proxy asking `base` (already cleaned) with the token from `tokens`.
    pub fn new(base: Option<String>, tokens: Arc<dyn TokenSource>) -> Self {
        Self {
            base,
            tokens,
            // Bounded by weight (kilobytes): about 64 MB of pictures at most.
            found: moka::sync::Cache::builder()
                .max_capacity(64 * 1024)
                .weigher(|_, logo: &Arc<Logo>| {
                    u32::try_from(logo.bytes.len() / 1024 + 1).unwrap_or(u32::MAX)
                })
                .time_to_live(FOUND_TTL)
                .build(),
            missing: moka::sync::Cache::builder()
                .max_capacity(20_000)
                .time_to_live(MISSING_TTL)
                .build(),
            asked: Mutex::new(HashMap::new()),
            flights: Mutex::new(HashMap::new()),
            client: build_client(FETCH_TIMEOUT),
        }
    }

    /// The deployed proxy: Logo.dev unless `SS_LOGO_DEV_BASE` says otherwise, the sealed token of the
    /// `logo_dev` connection.
    pub fn from_connections(connections: &ConnectionsState) -> Self {
        Self::new(
            super::p2_config::logo_dev_base(),
            Arc::new(SealedToken {
                pool: connections.pool.clone(),
                kek: connections.kek.clone(),
            }),
        )
    }

    /// A shorter wait, for the timeout test.
    #[cfg(test)]
    pub(crate) fn with_timeout(mut self, timeout: Duration) -> Self {
        self.client = build_client(timeout);
        self
    }

    /// Count one request for `admin` and say whether it is within the minute's allowance.
    fn allow(&self, admin: Uuid, now: Instant) -> bool {
        let Ok(mut asked) = self.asked.lock() else {
            return false;
        };
        let window = asked.entry(admin).or_default();
        while window
            .front()
            .is_some_and(|at| now.duration_since(*at) >= Duration::from_secs(60))
        {
            window.pop_front();
        }
        if window.len() >= REQUESTS_PER_MINUTE {
            return false;
        }
        window.push_back(now);
        true
    }
}

/// What asking Logo.dev came to.
enum Fetched {
    Found(Logo),
    Missing,
    Failed,
}

async fn fetch(state: &LogoState, domain: &str) -> Fetched {
    let Some(base) = &state.base else {
        return Fetched::Failed;
    };
    let Some(token) = state.tokens.token().await else {
        return Fetched::Failed;
    };
    let Some(url) = logo_url(base, domain, &token, LOGO_SIZE) else {
        return Fetched::Failed;
    };
    let Some(client) = &state.client else {
        return Fetched::Failed;
    };
    // The URL carries the token. Nothing below logs it, and a transport error is reduced to a kind.
    let mut response = match client.get(url).send().await {
        Ok(response) => response,
        Err(error) => {
            tracing::warn!(
                domain,
                timeout = error.is_timeout(),
                connect = error.is_connect(),
                "logo request failed"
            );
            return Fetched::Failed;
        }
    };
    let status = response.status().as_u16();
    if status == 404 {
        return Fetched::Missing;
    }
    if status != 200 {
        tracing::warn!(domain, status, "logo service did not give a logo");
        return Fetched::Failed;
    }
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            v.split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    if !IMAGE_TYPES.contains(&content_type.as_str()) {
        tracing::warn!(domain, "logo service gave something that is not a picture");
        return Fetched::Failed;
    }
    let mut bytes = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                if bytes.len() + chunk.len() > MAX_LOGO_BYTES {
                    tracing::warn!(domain, "logo is too big");
                    return Fetched::Failed;
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(None) => break,
            Err(_) => return Fetched::Failed,
        }
    }
    if bytes.is_empty() {
        return Fetched::Failed;
    }
    Fetched::Found(Logo {
        content_type,
        bytes,
    })
}

fn refuse(status: StatusCode, code: &'static str, message: &'static str) -> Response {
    ApiError {
        status,
        code,
        message,
    }
    .into_response()
}

fn picture(logo: &Logo) -> Response {
    let mut response = (StatusCode::OK, logo.bytes.clone()).into_response();
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&logo.content_type) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(CACHE_CONTROL),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

#[derive(Deserialize)]
struct LogoQuery {
    domain: Option<String>,
}

async fn logo_route(
    State(state): State<Arc<LogoState>>,
    me: CurrentAdmin,
    Query(query): Query<LogoQuery>,
) -> Response {
    if !state.allow(me.id, Instant::now()) {
        return refuse(
            StatusCode::TOO_MANY_REQUESTS,
            "slow_down",
            "Too many logo requests. Try again in a minute.",
        );
    }
    let Some(domain) = query.domain.as_deref().and_then(valid_domain) else {
        return refuse(
            StatusCode::UNPROCESSABLE_ENTITY,
            "bad_domain",
            "That is not a website address.",
        );
    };
    if let Some(logo) = state.found.get(&domain) {
        return picture(&logo);
    }
    if state.missing.get(&domain).is_some() {
        return refuse(
            StatusCode::NOT_FOUND,
            "no_logo",
            "There is no logo for that address.",
        );
    }
    match fetch_once(&state, &domain).await {
        Outcome::Found(logo) => picture(&logo),
        Outcome::Missing => refuse(
            StatusCode::NOT_FOUND,
            "no_logo",
            "There is no logo for that address.",
        ),
        Outcome::Failed => refuse(
            StatusCode::BAD_GATEWAY,
            "logo_unavailable",
            "Logos are not available right now.",
        ),
    }
}

/// One fetch per domain at a time. The first request for a domain starts the fetch and fills the
/// caches; requests that arrive while it runs wait for it and share its answer. The entry is removed
/// when the fetch is over, so a failure is not remembered and the next request asks again.
async fn fetch_once(state: &LogoState, domain: &str) -> Outcome {
    let cell = match state.flights.lock() {
        Ok(mut flights) => Arc::clone(flights.entry(domain.to_owned()).or_default()),
        Err(_) => return Outcome::Failed,
    };
    let outcome = cell
        .get_or_init(|| async {
            // A request that was waiting behind an earlier flight may find the answer already kept.
            if let Some(logo) = state.found.get(domain) {
                return Outcome::Found(logo);
            }
            match fetch(state, domain).await {
                Fetched::Found(logo) => {
                    let logo = Arc::new(logo);
                    state.found.insert(domain.to_owned(), Arc::clone(&logo));
                    Outcome::Found(logo)
                }
                Fetched::Missing => {
                    state.missing.insert(domain.to_owned(), ());
                    Outcome::Missing
                }
                Fetched::Failed => Outcome::Failed,
            }
        })
        .await
        .clone();
    if let Ok(mut flights) = state.flights.lock() {
        if flights
            .get(domain)
            .is_some_and(|current| Arc::ptr_eq(current, &cell))
        {
            flights.remove(domain);
        }
    }
    outcome
}

/// `GET /api/ss/logo?domain=`. Needs a signed-in admin (any role).
pub fn router(state: Arc<LogoState>) -> Router {
    Router::new()
        .route("/api/ss/logo", get(logo_route))
        .with_state(state)
}
