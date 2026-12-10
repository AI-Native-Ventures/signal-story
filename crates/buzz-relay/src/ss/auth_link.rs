//! Sign-in by e-mailed link.
//!
//! * `POST /api/ss/auth/link { email }`: always `202` for a well-formed address, known or not.
//!   An admin gets a mail with `{origin}/auth/link?t=<token>`; a stranger gets nothing.
//! * `GET /auth/link?t=`: a page with an "Open Signal Story" button to `signalstory://auth?t=`.
//!   It never reads Redis and never uses the token, so a mail scanner that opens the link (Outlook
//!   Safe Links, Gmail) cannot spend it.
//! * `POST /api/ss/auth/exchange { token, devicePubkey, deviceName, platform, signature }`: the
//!   app spends the token. `200 { adminId, role }` or `401 { "error": "link_used_or_expired" }`.
//!   The signature is BIP-340 by the device key over `sha256("signalstory-auth:" + token)`, so
//!   the key that is registered is one the app holds.
//!
//! Token: 32 random bytes, base64url without padding (43 characters). Redis holds only a keyed
//! hash of it (`ss:auth-link:<hash>`), for 15 minutes, and it is spent with `GETDEL`: of two
//! exchanges at once exactly one gets the admin id.
//!
//! Limits (all keyed by hashes, so Redis never holds an address or an IP): a 30 second gap per
//! email, 5 links per email per hour, 20 asks a minute per IP (30 exchanges a minute per IP).
//! They run before the admin lookup and apply to every well-formed address alike, so a limit
//! answer says nothing about whether the address belongs to an admin.
//!
//! The token is never logged and never put in an activity line. The only places it appears are
//! the mail to the admin, the page the admin opens and the exchange request.

use std::net::{IpAddr, SocketAddr};
use std::str::FromStr;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, FromRequestParts, Query, State};
use axum::http::request::Parts;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use buzz_auth::{OpaqueRateLimitScope, RateLimiter};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::admins::{log_admin_event, normalize_email};
use super::email::sign_in_mail;
use super::session::{city_from, error_response, keyed_hash, Delivery, SsAuth};

/// Minimum seconds between two links to one address.
pub const RESEND_GAP_SECS: u64 = 30;
/// Links per address per hour.
pub const LINKS_PER_HOUR: u64 = 5;
/// Link requests per minute per IP.
const LINK_IP_PER_MINUTE: u64 = 20;
/// Exchanges per minute per IP.
const EXCHANGE_IP_PER_MINUTE: u64 = 30;

const LABEL_EMAIL: &[u8] = b"signalstory-auth-email-v1\0";
pub(super) const LABEL_IP: &[u8] = b"signalstory-auth-ip-v1\0";
const LABEL_TOKEN: &[u8] = b"signalstory-auth-token-v1\0";

/// What the device signs: `sha256` of this prefix plus the token.
const SIGNATURE_PREFIX: &str = "signalstory-auth:";

/// The page template; `__APP_LINK__` is replaced with the app link.
const LINK_PAGE: &str = include_str!("link_page.html");

/// Where the source address of a request comes from: Fly's `Fly-Client-IP` (set by Fly's edge),
/// else the socket peer. Used only for abuse limits, never for authorization.
pub(super) struct ClientIp(pub(super) IpAddr);

impl<S: Send + Sync> FromRequestParts<S> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let from_header = parts
            .headers
            .get("fly-client-ip")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<IpAddr>().ok());
        let ip = from_header
            .or_else(|| {
                parts
                    .extensions
                    .get::<ConnectInfo<SocketAddr>>()
                    .map(|c| c.0.ip())
            })
            .unwrap_or(IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED));
        Ok(Self(ip))
    }
}

/// The routes of this module. They are public (no signed request yet), so they sit outside
/// [`super::session::sign_in_layer`].
pub fn router(auth: Arc<SsAuth>) -> Router {
    Router::new()
        .route("/api/ss/auth/link", post(request_link))
        .route("/auth/link", get(link_page))
        .route("/api/ss/auth/exchange", post(exchange))
        // Anyone on the internet can post here, so the cap is checked while the body is read:
        // nothing past 16 KiB is buffered, parsed or lower-cased, and the rate limits (which run
        // after parsing) are never the only thing standing between a big body and the CPU.
        .layer(DefaultBodyLimit::max(MAX_PUBLIC_BODY_BYTES))
        .with_state(auth)
}

/// The largest body the public routes read. Every real body here is a few hundred bytes.
pub const MAX_PUBLIC_BODY_BYTES: usize = 16 * 1024;

/// A body the extractor refused: over the cap is 413, anything else unreadable is 400. Both use
/// the `{"error","message"}` shape and neither touches Redis or the database.
pub(super) fn body_refused(rejection: &BytesRejection) -> Response {
    if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
        error_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "body_too_large",
            "That request is too large.",
        )
    } else {
        bad_request("bad_request", "That request was not understood.")
    }
}

// ---- the token ------------------------------------------------------------------------------

/// A fresh token: 32 random bytes as 43 base64url characters.
pub(super) fn new_token() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

/// Whether `raw` has the shape of a token (43 base64url characters).
pub(super) fn token_shape_ok(raw: &str) -> bool {
    raw.len() == 43
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// What the per-IP limits count: an IPv4 address as it is, an IPv6 address by its /64 (one
/// customer gets a whole /64, so a client rotating inside it must not get a fresh allowance).
/// An IPv4-mapped IPv6 address counts as the IPv4 address.
pub(super) fn ip_bucket(ip: IpAddr) -> Vec<u8> {
    match ip.to_canonical() {
        IpAddr::V4(v4) => v4.octets().to_vec(),
        IpAddr::V6(v6) => v6.octets()[..8].to_vec(),
    }
}

fn token_key(hash_key: &[u8; 32], token: &str) -> String {
    format!(
        "ss:auth-link:{}",
        hex::encode(keyed_hash(hash_key, LABEL_TOKEN, &[token.as_bytes()]))
    )
}

fn gap_key(email_hash: &[u8; 32]) -> String {
    format!("ss:auth-gap:{}", hex::encode(email_hash))
}

/// The Redis key of the resend gap for `email` (exposed for tests, which clear it to send again).
#[cfg(test)]
pub(crate) fn gap_key_for(hash_key: &[u8; 32], email: &str) -> String {
    gap_key(&keyed_hash(hash_key, LABEL_EMAIL, &[email.as_bytes()]))
}

pub(super) fn unavailable() -> Response {
    error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        "unavailable",
        "Try again in a moment.",
    )
}

pub(super) fn too_many(code: &'static str, message: &'static str, retry_after: u64) -> Response {
    (
        StatusCode::TOO_MANY_REQUESTS,
        Json(json!({"error": code, "message": message, "retryAfterSeconds": retry_after})),
    )
        .into_response()
}

// ---- POST /api/ss/auth/link -----------------------------------------------------------------

#[derive(Deserialize)]
struct LinkRequest {
    email: String,
}

fn accepted() -> Response {
    (
        StatusCode::ACCEPTED,
        Json(json!({"status": "link_requested", "retryAfterSeconds": RESEND_GAP_SECS})),
    )
        .into_response()
}

async fn request_link(
    State(auth): State<Arc<SsAuth>>,
    ClientIp(ip): ClientIp,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    // Sign-in is off until the origin and the hash key are set: say nothing different, send nothing.
    let Some((origin, hash_key)) = auth.ready() else {
        tracing::error!("signal story sign-in link asked for, but sign-in is not configured");
        return accepted();
    };
    // A malformed, removed, unknown or non-ASCII address takes the same road as a good one: the
    // same limits, the same lookup, the same 202. Only a real active admin gets a token and mail.
    let raw = serde_json::from_slice::<LinkRequest>(&body)
        .map(|r| r.email)
        .unwrap_or_default();
    let normalized = normalize_email(&raw);
    let email = normalized
        .clone()
        .unwrap_or_else(|| raw.trim().to_lowercase().chars().take(512).collect());

    let ip_hash = keyed_hash(hash_key, LABEL_IP, &[ip_bucket(ip).as_slice()]);
    let email_hash = keyed_hash(hash_key, LABEL_EMAIL, &[email.as_bytes()]);

    match auth
        .limiter
        .check_opaque(
            OpaqueRateLimitScope::SignalStoryLinkIp,
            &ip_hash,
            60,
            LINK_IP_PER_MINUTE,
        )
        .await
    {
        Ok(result) if result.allowed => {}
        Ok(result) => {
            return too_many(
                "slow_down",
                "Too many requests. Try again shortly.",
                result.reset_in_secs.max(1),
            )
        }
        Err(error) => {
            tracing::warn!(error = %error, "signal story link: rate limiter unavailable");
            return unavailable();
        }
    }

    // One link per address per 30 seconds: SET NX on a short key.
    let first: Result<Option<String>, ()> = async {
        let mut redis = auth.redis.get().await.map_err(|_| ())?;
        redis::cmd("SET")
            .arg(gap_key(&email_hash))
            .arg("1")
            .arg("NX")
            .arg("EX")
            .arg(RESEND_GAP_SECS)
            .query_async(&mut *redis)
            .await
            .map_err(|_| ())
    }
    .await;
    match first {
        Ok(Some(_)) => {}
        Ok(None) => {
            return too_many(
                "too_soon",
                "A link was just sent. Try again in 30 seconds.",
                RESEND_GAP_SECS,
            )
        }
        Err(()) => return unavailable(),
    }

    match auth
        .limiter
        .check_opaque(
            OpaqueRateLimitScope::SignalStoryLinkEmailHour,
            &email_hash,
            3600,
            LINKS_PER_HOUR,
        )
        .await
    {
        Ok(result) if result.allowed => {}
        Ok(result) => {
            return too_many(
                "too_many_links",
                "Too many links for this address. Try again later.",
                result.reset_in_secs.max(1),
            )
        }
        Err(error) => {
            tracing::warn!(error = %error, "signal story link: rate limiter unavailable");
            return unavailable();
        }
    }

    // Every well-formed address costs the same lookup, then only an admin gets a token and a mail.
    let admin = {
        let mut conn = match auth.pool.acquire().await {
            Ok(conn) => conn,
            Err(error) => {
                tracing::error!(error = %error, "signal story link: no database connection");
                return unavailable();
            }
        };
        // A badly formed address is looked up as a fixed unknown one and the result is dropped,
        // so it costs the same database time as any other.
        let probe = normalized.as_deref().unwrap_or("nobody@invalid.test");
        metrics::counter!(
            "buzz_ss_link_lookups_total",
            "kind" => if normalized.is_some() { "address" } else { "probe" }
        )
        .increment(1);
        match buzz_db::ss_admins::active_by_email(&mut conn, probe).await {
            Ok(admin) => admin,
            Err(error) => {
                tracing::error!(error = %error, "signal story link: admin lookup failed");
                return unavailable();
            }
        }
    };
    let admin = admin.filter(|_| normalized.is_some());
    let Some(admin) = admin else {
        tracing::info!("signal story link: address is not an admin, nothing sent");
        return accepted();
    };

    let token = new_token();
    let stored: Result<(), ()> = async {
        let mut redis = auth.redis.get().await.map_err(|_| ())?;
        redis::cmd("SET")
            .arg(token_key(hash_key, &token))
            .arg(admin.id.to_string())
            .arg("PX")
            .arg(u64::try_from(auth.link_ttl.as_millis()).unwrap_or(u64::MAX))
            .query_async::<()>(&mut *redis)
            .await
            .map_err(|_| ())
    }
    .await;
    if stored.is_err() {
        return unavailable();
    }

    let link = format!("{origin}/auth/link?t={token}");
    let (subject, html, text) = sign_in_mail(&link);
    let mailer = Arc::clone(&auth.mailer);
    let redis = auth.redis.clone();
    let gap = gap_key(&email_hash);
    let delivery = async move {
        match mailer.send(&email, &subject, &html, &text).await {
            Ok(_) => {
                metrics::counter!("buzz_ss_link_mail_total", "outcome" => "sent").increment(1);
            }
            Err(error) => {
                // The error carries no address, key or link. The person can ask again, and
                // right away: a mail that never left must not hold the 30 second gap (the
                // hourly count stays spent, so this cannot be used to send more than 5 an hour).
                metrics::counter!("buzz_ss_link_mail_total", "outcome" => "failed").increment(1);
                tracing::warn!(error = %error, "signal story sign-in mail was not sent");
                let released: Result<(), ()> = async {
                    let mut conn = redis.get().await.map_err(|_| ())?;
                    redis::cmd("DEL")
                        .arg(&gap)
                        .query_async::<()>(&mut *conn)
                        .await
                        .map_err(|_| ())
                }
                .await;
                if released.is_err() {
                    tracing::warn!("signal story sign-in: could not release the resend gap");
                }
            }
        }
    };
    match auth.delivery {
        Delivery::Inline => delivery.await,
        Delivery::Background => {
            tokio::spawn(delivery);
        }
    }
    accepted()
}

// ---- GET /auth/link -------------------------------------------------------------------------

#[derive(Deserialize)]
struct LinkPageQuery {
    t: Option<String>,
}

/// The page the mail points at. It only builds the app link from the token in the URL: it
/// does not read Redis, does not look the token up and does not spend it.
async fn link_page(Query(query): Query<LinkPageQuery>) -> Response {
    render_link_page(
        query.t,
        "Your sign-in link is ready.",
        "signalstory://auth?t=",
        "This sign-in link is not complete. Ask for a new one in the Signal Story app.",
    )
}

/// The page both mailed links (sign-in and invite) open: a button to `{app_link_prefix}{token}`.
/// `lead` and `incomplete` are fixed texts chosen by the caller, never request input.
pub(super) fn render_link_page(
    token: Option<String>,
    lead: &str,
    app_link_prefix: &str,
    incomplete: &str,
) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'none'; style-src 'unsafe-inline'; img-src 'none'; base-uri 'none'; \
             form-action 'none'; frame-ancestors 'none'",
        ),
    );
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    // Only a token-shaped value goes into the page, so nothing else can be injected into it.
    let Some(token) = token.filter(|t| token_shape_ok(t)) else {
        return (
            StatusCode::BAD_REQUEST,
            headers,
            format!(
                "<!doctype html><meta charset=\"utf-8\"><title>Signal Story</title><p>{incomplete}</p>"
            ),
        )
            .into_response();
    };
    let page = LINK_PAGE
        .replace("__LEAD__", lead)
        .replace("__APP_LINK__", &format!("{app_link_prefix}{token}"));
    (StatusCode::OK, headers, page).into_response()
}

// ---- POST /api/ss/auth/exchange -------------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExchangeRequest {
    token: String,
    device_pubkey: String,
    device_name: String,
    platform: String,
    signature: String,
}

/// Looks only for the `inviteToken` field, to tell an invite exchange from a sign-in exchange.
#[derive(Deserialize)]
struct InvitePeek {
    #[serde(rename = "inviteToken")]
    invite_token: Option<serde::de::IgnoredAny>,
}

pub(super) fn link_used_or_expired() -> Response {
    error_response(
        StatusCode::UNAUTHORIZED,
        "link_used_or_expired",
        "This link was already used or has expired. Ask for a new one.",
    )
}

pub(super) fn bad_request(code: &'static str, message: &'static str) -> Response {
    error_response(StatusCode::BAD_REQUEST, code, message)
}

pub(super) fn is_hex64(raw: &str) -> bool {
    raw.len() == 64 && raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether `signature_hex` is the device key's BIP-340 signature over
/// `sha256("signalstory-auth:" + token)`.
fn device_signature_ok(token: &str, device_pubkey: &str, signature_hex: &str) -> bool {
    signature_over_ok(SIGNATURE_PREFIX, token, device_pubkey, signature_hex)
}

/// Whether `signature_hex` is the device key's BIP-340 signature over `sha256(prefix + token)`.
/// Sign-in and invite exchanges use different prefixes, so a signature made for one is never
/// accepted for the other.
pub(super) fn signature_over_ok(
    prefix: &str,
    token: &str,
    device_pubkey: &str,
    signature_hex: &str,
) -> bool {
    use nostr::secp256k1::{schnorr::Signature, Message};
    let digest: [u8; 32] = Sha256::digest(format!("{prefix}{token}").as_bytes()).into();
    let Ok(public) = nostr::PublicKey::from_hex(device_pubkey) else {
        return false;
    };
    let Ok(xonly) = public.xonly() else {
        return false;
    };
    let Ok(signature) = Signature::from_str(signature_hex) else {
        return false;
    };
    nostr::SECP256K1
        .verify_schnorr(&signature, &Message::from_digest(digest), &xonly)
        .is_ok()
}

/// The per-IP limit on exchanges (sign-in and invite share it): `Err` is the answer to send.
pub(super) async fn check_exchange_ip(
    auth: &SsAuth,
    hash_key: &[u8; 32],
    ip: IpAddr,
) -> Result<(), Response> {
    let ip_hash = keyed_hash(hash_key, LABEL_IP, &[ip_bucket(ip).as_slice()]);
    match auth
        .limiter
        .check_opaque(
            OpaqueRateLimitScope::SignalStoryExchangeIp,
            &ip_hash,
            60,
            EXCHANGE_IP_PER_MINUTE,
        )
        .await
    {
        Ok(result) if result.allowed => Ok(()),
        Ok(result) => Err(too_many(
            "slow_down",
            "Too many requests. Try again shortly.",
            result.reset_in_secs.max(1),
        )),
        Err(error) => {
            tracing::warn!(error = %error, "signal story exchange: rate limiter unavailable");
            Err(unavailable())
        }
    }
}

async fn exchange(
    State(auth): State<Arc<SsAuth>>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let Some((_, hash_key)) = auth.ready() else {
        return link_used_or_expired();
    };
    // An invite exchange names `inviteToken`; it is handled with the invite rules.
    if serde_json::from_slice::<InvitePeek>(&body).is_ok_and(|peek| peek.invite_token.is_some()) {
        return super::invites::exchange_invite(&auth, ip, &headers, &body).await;
    }
    let Ok(request) = serde_json::from_slice::<ExchangeRequest>(&body) else {
        return bad_request("bad_request", "That request was not understood.");
    };
    let device_name = request.device_name.trim();
    if !is_hex64(&request.device_pubkey)
        || !matches!(request.platform.as_str(), "macos" | "windows")
        || device_name.is_empty()
        || device_name.chars().count() > 100
        || device_name.chars().any(char::is_control)
        || request.signature.len() != 128
    {
        return bad_request("bad_request", "That request was not understood.");
    }

    if let Err(refusal) = check_exchange_ip(&auth, hash_key, ip).await {
        return refusal;
    }

    // A token that is the wrong shape cannot be in Redis; a wrong signature does not spend a
    // good token (only the holder of the token and a real device key gets that far).
    if !token_shape_ok(&request.token) {
        return link_used_or_expired();
    }
    if !device_signature_ok(&request.token, &request.device_pubkey, &request.signature) {
        return error_response(
            StatusCode::UNAUTHORIZED,
            "bad_signature",
            "The device did not sign the link.",
        );
    }

    // Spend the token. GETDEL is atomic: of two exchanges at once, one gets the admin id.
    let spent: Result<Option<String>, ()> = async {
        let mut redis = auth.redis.get().await.map_err(|_| ())?;
        redis::cmd("GETDEL")
            .arg(token_key(hash_key, &request.token))
            .query_async(&mut *redis)
            .await
            .map_err(|_| ())
    }
    .await;
    let admin_id = match spent {
        Ok(Some(raw)) => match Uuid::parse_str(&raw) {
            Ok(id) => id,
            Err(_) => return link_used_or_expired(),
        },
        Ok(None) => return link_used_or_expired(),
        Err(()) => return unavailable(),
    };

    let city = city_from(&headers);
    let result = register(
        &auth,
        admin_id,
        &request.device_pubkey,
        device_name,
        &request.platform,
        city.as_deref(),
    )
    .await;
    match result {
        Ok(Registered::SignedIn { role }) => (
            StatusCode::OK,
            Json(json!({"adminId": admin_id, "role": role})),
        )
            .into_response(),
        Ok(Registered::NoLongerAdmin) => link_used_or_expired(),
        Ok(Registered::DeviceBelongsToAnother) => error_response(
            StatusCode::CONFLICT,
            "device_in_use",
            "This computer is already signed in as someone else. Sign them out there first.",
        ),
        Err(error) => {
            tracing::error!(error = %error, "signal story exchange: database error");
            error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "Something went wrong. Ask for a new link.",
            )
        }
    }
}

enum Registered {
    SignedIn { role: String },
    NoLongerAdmin,
    DeviceBelongsToAnother,
}

/// Register the device and write `admin.signed_in`, in one transaction.
async fn register(
    auth: &SsAuth,
    admin_id: Uuid,
    pubkey: &str,
    name: &str,
    platform: &str,
    city: Option<&str>,
) -> Result<Registered, super::activity::ActivityError> {
    let mut tx = auth.pool.begin().await?;
    let Some(admin) = buzz_db::ss_admins::get(&mut tx, admin_id).await? else {
        return Ok(Registered::NoLongerAdmin);
    };
    if admin.status != "active" {
        return Ok(Registered::NoLongerAdmin);
    }
    if !buzz_db::ss_admins::register_device(&mut tx, pubkey, admin.id, name, platform, city).await?
    {
        return Ok(Registered::DeviceBelongsToAnother);
    }
    log_admin_event(
        &mut tx,
        admin.id,
        admin.id,
        "admin.signed_in",
        json!({"devicePubkey": pubkey, "deviceName": name, "platform": platform}),
    )
    .await?;
    tx.commit().await?;
    Ok(Registered::SignedIn { role: admin.role })
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::Keys;

    /// An IPv6 client gets one allowance per /64, an IPv4 client one per address, and a mapped
    /// IPv4 address is the IPv4 address.
    #[test]
    fn the_ip_limit_counts_an_ipv6_client_by_its_slash_64() {
        let a: IpAddr = "2001:db8:1:2:aaaa:bbbb:cccc:dddd".parse().unwrap();
        let same_64: IpAddr = "2001:db8:1:2:1:2:3:4".parse().unwrap();
        let other_64: IpAddr = "2001:db8:1:3:aaaa:bbbb:cccc:dddd".parse().unwrap();
        assert_eq!(ip_bucket(a), ip_bucket(same_64));
        assert_ne!(ip_bucket(a), ip_bucket(other_64));

        let v4: IpAddr = "203.0.113.9".parse().unwrap();
        let mapped: IpAddr = "::ffff:203.0.113.9".parse().unwrap();
        let next_v4: IpAddr = "203.0.113.10".parse().unwrap();
        assert_eq!(ip_bucket(v4), ip_bucket(mapped));
        assert_ne!(ip_bucket(v4), ip_bucket(next_v4));
    }

    #[test]
    fn a_token_is_43_url_safe_characters_and_never_repeats() {
        let a = new_token();
        let b = new_token();
        assert_eq!(a.len(), 43);
        assert!(token_shape_ok(&a));
        assert_ne!(a, b);
    }

    #[test]
    fn token_shape_refuses_everything_else() {
        for bad in [
            "",
            "short",
            &"a".repeat(42),
            &"a".repeat(44),
            &format!("{}=", "a".repeat(42)),
            &format!("{}\"", "a".repeat(42)),
            &format!("{}<", "a".repeat(42)),
            &format!("{} ", "a".repeat(42)),
        ] {
            assert!(!token_shape_ok(bad), "{bad:?}");
        }
        assert!(token_shape_ok(
            &"a-_Z9".repeat(9).chars().take(43).collect::<String>()
        ));
    }

    #[test]
    fn the_redis_key_is_a_keyed_hash_not_the_token() {
        let key = [3u8; 32];
        let token = new_token();
        let stored = token_key(&key, &token);
        assert!(!stored.contains(&token));
        assert_ne!(stored, token_key(&[4u8; 32], &token));
        assert_eq!(stored.len(), "ss:auth-link:".len() + 64);
    }

    fn sign(keys: &Keys, token: &str) -> String {
        use nostr::secp256k1::Message;
        let digest: [u8; 32] =
            Sha256::digest(format!("{SIGNATURE_PREFIX}{token}").as_bytes()).into();
        keys.sign_schnorr(&Message::from_digest(digest)).to_string()
    }

    #[test]
    fn the_device_signature_binds_the_key_and_the_token() {
        let keys = Keys::generate();
        let other = Keys::generate();
        let token = new_token();
        let sig = sign(&keys, &token);
        let pubkey = keys.public_key().to_hex();
        assert!(device_signature_ok(&token, &pubkey, &sig));
        assert!(
            !device_signature_ok(&new_token(), &pubkey, &sig),
            "other token"
        );
        assert!(
            !device_signature_ok(&token, &other.public_key().to_hex(), &sig),
            "other key"
        );
        assert!(!device_signature_ok(&token, &pubkey, &"0".repeat(128)));
        assert!(!device_signature_ok(&token, &pubkey, "zz"));
        assert!(!device_signature_ok(&token, "not hex", &sig));
    }

    #[tokio::test]
    async fn the_link_page_builds_the_app_link_and_refuses_odd_tokens() {
        let token = new_token();
        let response = link_page(Query(LinkPageQuery {
            t: Some(token.clone()),
        }))
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers().clone();
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("body");
        let page = String::from_utf8(bytes.to_vec()).expect("utf8");
        assert!(page.contains(&format!("href=\"signalstory://auth?t={token}\"")));
        assert!(page.contains(">Open Signal Story</a>"));
        assert!(!page.contains("__APP_LINK__"));

        for t in [
            None,
            Some("x".to_owned()),
            Some(format!("{}\"><script>", "a".repeat(30))),
        ] {
            let response = link_page(Query(LinkPageQuery { t })).await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        }
    }
}
