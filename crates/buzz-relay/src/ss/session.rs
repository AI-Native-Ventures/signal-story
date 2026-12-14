//! Who is asking: the shared sign-in state and the request layer that turns a signed request into
//! a [`CurrentAdmin`].
//!
//! Every admin request carries a NIP-98 event signed by the computer's device key (the key whose
//! public half was registered by the exchange in [`super::auth_link`]). [`sign_in_layer`]
//!
//! 1. checks the signature, the method, the URL (built from `SS_PUBLIC_ORIGIN`, never from the
//!    request's own `Host`) and the body hash, and claims the event id so a replay is refused;
//! 2. looks the device key up (`buzz_db::ss_admins::device_state`: two primary key reads);
//! 3. answers `401 device_signed_out` when the key was signed out or its admin was removed;
//! 4. otherwise puts the [`CurrentAdmin`] (with the role as stored right now) into the request.
//!
//! A request with no `Authorization` header, or with a key nobody registered, gets no admin, and
//! every route that asks for one answers `401 not_signed_in`: the routes fail closed.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use buzz_auth::Nip98ReplayGuard;
use buzz_core::ss::roles::Role;
use buzz_pubsub::rate_limiter::RedisRateLimiter;
use hmac::{Hmac, Mac};
use serde_json::json;
use sha2::Sha256;
use sqlx::PgPool;

use super::email::EmailSender;
use super::permission::CurrentAdmin;

/// The replay scope for Signal Story's signed requests.
const REPLAY_SCOPE: &str = "signalstory";

/// The largest request body the layer reads to check its hash (the admin routes refuse more than
/// 16 KiB anyway).
const MAX_SIGNED_BODY: usize = 16 * 1024;

/// How long a sign-in link works (and what the mail says: 15 minutes).
pub const LINK_TTL: Duration = Duration::from_secs(super::email::LINK_MINUTES * 60);

/// The longest city name kept from the edge header.
const MAX_CITY_CHARS: usize = 100;

/// Closes live sockets of a signed-out device, on every relay machine.
#[async_trait]
pub trait SocketCloser: Send + Sync {
    /// Close every live socket authenticated as `pubkey_hex` (64 hex characters) on this machine
    /// and tell the others. The outcome says how many this machine closed and whether the others
    /// were told (the device is signed out in the database either way, so its next request is
    /// refused).
    async fn close_device(&self, pubkey_hex: &str) -> CloseOutcome;
}

/// What [`SocketCloser::close_device`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloseOutcome {
    /// Sockets closed on this machine.
    pub closed: usize,
    /// Whether the message to the other relay machines was published.
    pub others_told: bool,
}

/// How the link mail is handed to the provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// Send after the response, so a known and an unknown address take the same time to answer.
    Background,
    /// Send before the response (tests read the mailer straight after the request).
    Inline,
}

/// Everything the Signal Story sign-in routes share.
pub struct SsAuth {
    /// The restricted `ss_app` pool.
    pub pool: PgPool,
    /// Redis for link tokens, resend gaps and counters.
    pub redis: deadpool_redis::Pool,
    /// The Redis rate limiter (the per-IP limit is the one Colony's admin e-mail sign-in uses).
    pub limiter: Arc<RedisRateLimiter>,
    /// Claims each signed request's event id once.
    pub replay: Arc<dyn Nip98ReplayGuard>,
    /// Sends the sign-in mail.
    pub mailer: Arc<dyn EmailSender>,
    /// Closes sockets of a signed-out device.
    pub closer: Arc<dyn SocketCloser>,
    /// `SS_PUBLIC_ORIGIN`. `None` turns sign-in off: no mail, no admin accepted.
    pub origin: Option<String>,
    /// Key for every hash kept in Redis (emails, IPs, tokens). `None` also turns sign-in off.
    pub hash_key: Option<[u8; 32]>,
    /// How long a sign-in link lives.
    pub link_ttl: Duration,
    /// When the mail is sent.
    pub delivery: Delivery,
    /// The connections routes and scheduler share this: pool, `SS_SECRETS_KEK` and the checks.
    pub connections: Arc<super::connections::ConnectionsState>,
    /// Where "now" comes from for invites (a test moves it to make an invite expire).
    pub clock: Arc<dyn super::invites::Clock>,
    /// The relay's calendar clock (the test clock on dev and canary): the same object the
    /// scheduler steps read, so route dates and windows follow the test clock. Campaigns,
    /// discovery and daily lists mount with this, never a fresh system clock.
    pub relay_clock: Arc<dyn buzz_core::ss::clock::Clock>,
}

impl SsAuth {
    /// The production wiring: the relay's own pools, replay guard and rate limiter, Resend with the
    /// bootstrap key, and the connection manager as the socket closer. Sign-in is off (see the
    /// field docs) until `SS_PUBLIC_ORIGIN` is set and the account key exists.
    pub fn from_state(state: &Arc<crate::state::AppState>) -> Arc<Self> {
        Self::from_state_with_mailer(state, None)
    }

    /// [`Self::from_state`] with the mailer replaced (the test mailbox, when `SS_TEST_ENDPOINTS=1`). A
    /// replaced mailer is also called before the response, so a check that reads the mail right after
    /// asking for it finds it.
    pub fn from_state_with_mailer(
        state: &Arc<crate::state::AppState>,
        mailer: Option<Arc<dyn EmailSender>>,
    ) -> Arc<Self> {
        let delivery = if mailer.is_some() {
            Delivery::Inline
        } else {
            Delivery::Background
        };
        let ss = &state.config.ss;
        let host = ss
            .public_origin
            .as_deref()
            .and_then(|o| url::Url::parse(o).ok())
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_else(|| "localhost".to_owned());
        Arc::new(Self {
            pool: state.db.ss_writer_pool().clone(),
            redis: state.redis_pool.clone(),
            limiter: Arc::clone(&state.admission_rate_limiter),
            replay: Arc::clone(&state.nip98_replay),
            mailer: mailer.unwrap_or_else(|| {
                Arc::new(super::email::ResendSender::new(
                    // Config guarantees a sender whenever mail can be sent (see `SsConfig`); with
                    // sign-in off the mailer is never called.
                    ss.mail_from.clone().unwrap_or_default(),
                    Arc::new(super::email::BootstrapKey::new(
                        ss.bootstrap_resend_key.clone(),
                    )),
                ))
            }),
            closer: Arc::new(super::devices::RelaySocketCloser::new(
                Arc::clone(state),
                &host,
            )),
            origin: ss.public_origin.clone(),
            hash_key: state.config.accounts.account_kek().map(derive_hash_key),
            link_ttl: LINK_TTL,
            delivery,
            connections: super::connections::ConnectionsState::from_app_state(state),
            clock: Arc::new(super::invites::SystemClock),
            relay_clock: Arc::clone(&state.clock),
        })
    }

    /// The origin and the key, when sign-in is on.
    pub(crate) fn ready(&self) -> Option<(&str, &[u8; 32])> {
        Some((self.origin.as_deref()?, self.hash_key.as_ref()?))
    }
}

/// Every Signal Story route, wired the way the relay serves them: the admin routes (settings,
/// admins, devices, computers, agents, invites) behind [`sign_in_layer`], the public sign-in routes beside it. The relay and
/// the tests both build their router here, so a test exercises the real wiring.
pub fn routes(auth: Arc<SsAuth>) -> axum::Router {
    axum::Router::new()
        .merge(
            axum::Router::new()
                .merge(super::settings::router(auth.pool.clone()))
                .merge(super::admins::router(auth.pool.clone()))
                .merge(super::activity::router(auth.pool.clone()))
                .merge(super::connections::router(Arc::clone(&auth.connections)))
                .merge(super::devices::router(Arc::clone(&auth)))
                .merge(super::computers::router(auth.pool.clone()))
                .merge(super::agents::router(auth.pool.clone()))
                .merge(super::home::router(
                    auth.pool.clone(),
                    Arc::clone(&auth.clock),
                ))
                .merge(super::invites::admin_router(Arc::clone(&auth)))
                .merge(super::logo::router(Arc::new(
                    super::logo::LogoState::from_connections(&auth.connections),
                )))
                .merge(super::campaigns::router(
                    auth.pool.clone(),
                    Arc::clone(&auth.relay_clock),
                ))
                .merge(super::discovery::router(super::discovery::DiscoveryState {
                    pool: auth.pool.clone(),
                    clock: Arc::clone(&auth.relay_clock),
                    connections: Arc::clone(&auth.connections),
                    provider: None,
                    monthly_cap: super::p2_config::discovery_monthly_cap(),
                    search_base: None,
                    poll_base: None,
                }))
                .merge(super::daily_lists::router(
                    auth.pool.clone(),
                    Arc::clone(&auth.relay_clock),
                ))
                .merge(super::leads::routes(auth.pool.clone()))
                .merge(super::pipeline::routes(
                    auth.pool.clone(),
                    Arc::new(buzz_core::ss::clock::SystemClock),
                ))
                .merge(super::settings_messaging::router(
                    auth.pool.clone(),
                    Arc::new(buzz_core::ss::clock::SystemClock),
                ))
                .merge(super::stop_list::router(
                    auth.pool.clone(),
                    Arc::new(buzz_core::ss::clock::SystemClock),
                ))
                .merge(super::threads::router(
                    auth.pool.clone(),
                    Arc::new(buzz_core::ss::clock::SystemClock),
                ))
                .merge(super::p6::routes(
                    auth.pool.clone(),
                    &super::p6::Wiring::from_invites_clock(Arc::clone(&auth.clock)),
                ))
                .layer(axum::middleware::from_fn_with_state(
                    Arc::clone(&auth),
                    sign_in_layer,
                )),
        )
        .merge(super::invites::public_router(Arc::clone(&auth)))
        .merge(super::auth_link::router(auth))
}

/// A keyed hash of `fields` under `label`, for Redis keys that must not reveal an email, an IP or
/// a token. Every field is length-prefixed so two different splits never collide.
pub(crate) fn keyed_hash(key: &[u8; 32], label: &[u8], fields: &[&[u8]]) -> [u8; 32] {
    // HMAC accepts a key of any length, so this cannot fail; the fallback keeps the
    // signature total without an `expect` on a production path.
    let mut mac = match <Hmac<Sha256> as hmac::digest::KeyInit>::new_from_slice(key) {
        Ok(mac) => mac,
        Err(_) => return [0; 32],
    };
    mac.update(label);
    for field in fields {
        mac.update(&(field.len() as u64).to_be_bytes());
        mac.update(field);
    }
    mac.finalize().into_bytes().into()
}

/// The key sign-in hashes emails, IPs and tokens with: derived from the account key under its
/// own label, so a leak of Redis hashes or a bug in one use cannot be turned against the account
/// key's other jobs.
pub(crate) fn derive_hash_key(account_kek: &[u8; 32]) -> [u8; 32] {
    keyed_hash(account_kek, b"signalstory-auth-hash-key-v1\0", &[])
}

/// The error body every Signal Story route answers with.
pub(crate) fn error_response(
    status: StatusCode,
    code: &'static str,
    message: &'static str,
) -> Response {
    (status, Json(json!({"error": code, "message": message}))).into_response()
}

fn signed_out() -> Response {
    error_response(
        StatusCode::UNAUTHORIZED,
        "device_signed_out",
        "This computer was signed out. Sign in again.",
    )
}

/// The city the edge reported, trimmed and bounded (`cf-ipcity`).
pub(crate) fn city_from(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get("cf-ipcity")?.to_str().ok()?.trim();
    if raw.is_empty() {
        return None;
    }
    Some(
        raw.chars()
            .filter(|c| !c.is_control())
            .take(MAX_CITY_CHARS)
            .collect(),
    )
}

/// Turn a NIP-98 signed request into a [`CurrentAdmin`] in the request's extensions. See the
/// module docs. Run it over every route that asks for a `CurrentAdmin`; never over the sign-in
/// routes themselves.
pub async fn sign_in_layer(
    State(auth): State<Arc<SsAuth>>,
    request: Request,
    next: Next,
) -> Response {
    let (mut parts, body) = request.into_parts();
    let has_nostr_header = parts
        .headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("Nostr "));
    let Some((origin, _)) = auth.ready() else {
        return next.run(Request::from_parts(parts, body)).await;
    };
    if !has_nostr_header {
        return next.run(Request::from_parts(parts, body)).await;
    }

    let bytes = match axum::body::to_bytes(body, MAX_SIGNED_BODY).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return error_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                "body_too_large",
                "That request is too large.",
            )
        }
    };
    let path_and_query = parts
        .uri
        .path_and_query()
        .map(|p| p.as_str().to_owned())
        .unwrap_or_else(|| parts.uri.path().to_owned());
    let url = format!("{origin}{path_and_query}");
    let verified = crate::api::bridge::verify_bridge_auth_with_options(
        &parts.headers,
        parts.method.as_str(),
        &url,
        (!bytes.is_empty()).then_some(&bytes[..]),
        true,
        !bytes.is_empty(),
    );
    let verified = match verified {
        Ok(verified) => verified,
        Err(_) => {
            return error_response(
                StatusCode::UNAUTHORIZED,
                "invalid_signature",
                "That request was not signed correctly.",
            )
        }
    };
    let event_id = nostr::EventId::from_byte_array(verified.event_id_bytes);
    match auth
        .replay
        .try_mark_in_scope(REPLAY_SCOPE, &event_id, buzz_auth::DEFAULT_REPLAY_TTL_SECS)
        .await
    {
        Ok(true) => {}
        Ok(false) => {
            return error_response(
                StatusCode::UNAUTHORIZED,
                "replayed_request",
                "That request was already used.",
            )
        }
        Err(error) => {
            tracing::warn!(error = %error, "signal story replay guard failed; refusing fail-closed");
            // The caller did nothing wrong: our Redis is down, so say so (503), not 401.
            return error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                "replay_check_unavailable",
                "Try again in a moment.",
            );
        }
    }

    let device = verified.pubkey.to_hex();
    let state = {
        let mut conn = match auth.pool.acquire().await {
            Ok(conn) => conn,
            Err(error) => {
                tracing::error!(error = %error, "signal story sign-in: no database connection");
                return super::permission::ApiError::internal().into_response();
            }
        };
        match buzz_db::ss_admins::device_state(&mut conn, &device).await {
            Ok(state) => state,
            Err(error) => {
                return super::permission::ApiError::from(error).into_response();
            }
        }
    };
    if let Some(state) = state {
        if state.revoked || state.admin_status != "active" {
            return signed_out();
        }
        // An unknown role text fails closed: the request carries no admin.
        if let Some(role) = Role::parse(&state.role) {
            parts.extensions.insert(CurrentAdmin {
                id: state.admin_id,
                role,
                device_pubkey: device.clone(),
            });
            let city = city_from(&parts.headers);
            if let Ok(mut conn) = auth.pool.acquire().await {
                if let Err(error) =
                    buzz_db::ss_admins::touch_device(&mut conn, &device, city.as_deref()).await
                {
                    // Not worth failing the request, but never silent.
                    tracing::warn!(error = %error, "could not note device use");
                }
            }
        }
    }
    next.run(Request::from_parts(parts, Body::from(bytes)))
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hashing key is derived from the account key, never the account key itself.
    #[test]
    fn the_hash_key_is_derived_not_the_account_key() {
        let kek = [9u8; 32];
        let derived = derive_hash_key(&kek);
        assert_ne!(derived, kek);
        assert_eq!(derived, derive_hash_key(&kek), "deterministic");
        assert_ne!(
            derived,
            derive_hash_key(&[10u8; 32]),
            "follows the account key"
        );
    }

    #[test]
    fn keyed_hash_separates_fields_and_labels() {
        let key = [7u8; 32];
        let a = keyed_hash(&key, b"label", &[b"ab", b"c"]);
        let b = keyed_hash(&key, b"label", &[b"a", b"bc"]);
        let c = keyed_hash(&key, b"other", &[b"ab", b"c"]);
        let d = keyed_hash(&[8u8; 32], b"label", &[b"ab", b"c"]);
        assert_ne!(a, b, "field boundaries matter");
        assert_ne!(a, c, "labels matter");
        assert_ne!(a, d, "the key matters");
        assert_eq!(a, keyed_hash(&key, b"label", &[b"ab", b"c"]));
    }

    #[test]
    fn city_is_trimmed_bounded_and_clean() {
        let mut headers = HeaderMap::new();
        assert_eq!(city_from(&headers), None);
        headers.insert("cf-ipcity", "  Cape Town ".parse().expect("header"));
        assert_eq!(city_from(&headers).as_deref(), Some("Cape Town"));
        headers.insert("cf-ipcity", "".parse().expect("header"));
        assert_eq!(city_from(&headers), None);
        headers.insert("cf-ipcity", "x".repeat(500).parse().expect("header"));
        assert_eq!(city_from(&headers).map(|c| c.chars().count()), Some(100));
    }
}
