//! The preview site origin: `SS_PREVIEW_HOST` serves a built website under a preview link (P3-T16).
//!
//! A built site is code made by an AI, so it must never run on the owner portal's origin. This
//! host is its own origin and answers one thing only:
//!
//! * `GET` and `HEAD` of `/{token}/{path}` serve one file of the preview's CURRENT version from
//!   the site store (`sites/{website_id}/v{n}/{path}`); a path that is empty or ends in `/` gets
//!   `index.html`, and `/{token}` (no slash) redirects to `/{token}/` so the pages' relative
//!   links stay under the token. Any other method is `405`.
//! * An unknown or malformed token is `404`; a link that was revoked (or of a closed preview) is
//!   `410`; a held back preview is `404` (invisible until a person sends it back, whatever its
//!   current version holds); a version that does not hold the file is `404`. A path with a `.` or `..` segment, an
//!   empty segment, a backslash or a control character is `404` before anything is read, in the
//!   raw and in the percent-decoded spelling alike, so token A can never reach token B's files.
//! * Only an extension on the allowlist ([`content_type_for_path`]) is served, with its own
//!   content type and `X-Content-Type-Options: nosniff`.
//! * The host sets no cookie and reads none: a `Set-Cookie` is removed from every response, and
//!   the `Cookie` header is never looked at.
//! * Every response on this host carries the same security headers (a strict content security
//!   policy, `noindex`, no referrer). A file is cached privately for 60 seconds; every other
//!   answer is not cached, so a revoked link stops working at once.
//! * `Range` is not supported: it is ignored (the whole file answers) and `Accept-Ranges: none`
//!   says so.
//!
//! Cost shape: one statement joining the token row, its preview, its website and its current
//! version (four primary-key probes), then one store read. No scan, no loop.
//!
//! Like the portal guard this is a layer over the whole router: a request for the preview host is
//! answered here and never reaches another route, and every other host is untouched.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{
    ACCEPT_RANGES, ALLOW, CACHE_CONTROL, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE,
    HOST, LOCATION, REFERRER_POLICY, SET_COOKIE, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderName, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::Router;
use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::token::{has_token_shape, hash};
use super::versions::{content_type_for_path, version_key, SiteStore};
use crate::config::{normalize_host, SsConfig};

/// The content security policy of every response on the preview host. A site may use its own
/// files and `data:` images, run only its own scripts and talk to nothing.
pub const CSP: &str = "default-src 'self' data:; script-src 'self'; connect-src 'none'; \
                       form-action 'none'; frame-ancestors 'none'";
/// `Cache-Control` of a served file.
pub const CACHE_FILE: &str = "private, max-age=60";
/// `Cache-Control` of every other answer.
const NO_STORE: &str = "no-store";
/// The longest raw path looked at.
const MAX_PATH_BYTES: usize = 1_024;
/// `X-Robots-Tag`.
const X_ROBOTS_TAG: HeaderName = HeaderName::from_static("x-robots-tag");

/// The token row, its preview, its website and the website's current version: all by primary key
/// (`$1` the sha256 of the token). The version number is `NULL` while there is no current version.
pub const ORIGIN_LOOKUP_SQL: &str = "SELECT t.revoked_at, p.state, w.id AS website_id, v.n \
     FROM ss_preview_tokens t \
     JOIN ss_previews p ON p.id = t.preview_id \
     JOIN ss_websites w ON w.id = p.website_id \
     LEFT JOIN ss_website_versions v ON v.id = w.current_version_id \
     WHERE t.token_hash = $1";

#[derive(Debug, sqlx::FromRow)]
struct Lookup {
    revoked_at: Option<DateTime<Utc>>,
    state: String,
    website_id: Uuid,
    n: Option<i32>,
}

/// What the path of a request names.
#[derive(Debug, PartialEq, Eq)]
enum Route {
    /// `/{token}`: go to `/{token}/`.
    Slash(String),
    /// A file of the token's site.
    File {
        /// The token.
        token: String,
        /// The path inside the site, no leading slash.
        path: String,
    },
    /// Nothing is served here.
    NotFound,
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Percent-decode one path segment strictly: a `%` not followed by two hex digits, or bytes that
/// are not UTF-8, make it `None`.
fn decode_segment(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = hex_value(*bytes.get(i + 1)?)?;
            let lo = hex_value(*bytes.get(i + 2)?)?;
            out.push(hi << 4 | lo);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// A decoded segment that may be part of a file path inside a site.
fn safe_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment.contains(['/', '\\', '\0'])
        && !segment.chars().any(char::is_control)
}

/// Read a raw request path (no query) into a [`Route`].
fn classify(raw_path: &str) -> Route {
    if raw_path.len() > MAX_PATH_BYTES {
        return Route::NotFound;
    }
    let Some(rest) = raw_path.strip_prefix('/') else {
        return Route::NotFound;
    };
    let (token, tail) = match rest.split_once('/') {
        Some((token, tail)) => (token, Some(tail)),
        None => (rest, None),
    };
    if !has_token_shape(token) {
        return Route::NotFound;
    }
    let Some(tail) = tail else {
        return Route::Slash(token.to_owned());
    };
    // `tail` is everything after `/{token}/`. Empty, or ending in a slash, names a folder.
    let folder = tail.is_empty() || tail.ends_with('/');
    let trimmed = tail.strip_suffix('/').unwrap_or(tail);
    let mut parts: Vec<String> = Vec::new();
    if !trimmed.is_empty() {
        for raw in trimmed.split('/') {
            match decode_segment(raw) {
                Some(segment) if safe_segment(&segment) => parts.push(segment),
                _ => return Route::NotFound,
            }
        }
    }
    if folder {
        parts.push("index.html".to_owned());
    }
    Route::File {
        token: token.to_owned(),
        path: parts.join("/"),
    }
}

/// The security headers every response on this host carries, and no cookie.
fn secure(response: &mut Response) {
    let headers = response.headers_mut();
    headers.remove(SET_COOKIE);
    headers.insert(CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP));
    headers.insert(X_ROBOTS_TAG, HeaderValue::from_static("noindex"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(ACCEPT_RANGES, HeaderValue::from_static("none"));
    if !headers.contains_key(CACHE_CONTROL) {
        headers.insert(CACHE_CONTROL, HeaderValue::from_static(NO_STORE));
    }
}

fn plain(status: StatusCode, text: &'static str) -> Response {
    let mut response = Response::new(Body::from(text));
    *response.status_mut() = status;
    response.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

/// The preview host's settings and what it reads from.
#[derive(Clone)]
pub struct PreviewOrigin {
    host: String,
    pool: PgPool,
    store: Arc<dyn SiteStore>,
}

impl std::fmt::Debug for PreviewOrigin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreviewOrigin")
            .field("host", &self.host)
            .finish_non_exhaustive()
    }
}

impl PreviewOrigin {
    /// An origin answering `host` (any spelling; it is normalised like the configured hosts).
    pub fn new(host: &str, pool: PgPool, store: Arc<dyn SiteStore>) -> Self {
        Self {
            host: normalize_host(host),
            pool,
            store,
        }
    }

    /// `None` when `SS_PREVIEW_HOST` is not set.
    pub fn from_config(ss: &SsConfig, pool: PgPool, store: Arc<dyn SiteStore>) -> Option<Self> {
        let host = ss.preview_host.as_deref()?;
        Some(Self::new(host, pool, store))
    }

    /// The origin of a running relay: its Phase 3 pool and its media storage as the site store.
    /// `None` when `SS_PREVIEW_HOST` is not set.
    pub fn from_state(state: &crate::state::AppState) -> Option<Self> {
        Self::from_config(
            &state.config.ss,
            state.db.ss_writer_pool().clone(),
            Arc::new(super::versions::MediaSiteStore(Arc::clone(
                &state.media_storage,
            ))),
        )
    }

    fn is_for_me(&self, request: &Request) -> bool {
        let raw = request
            .headers()
            .get(HOST)
            .and_then(|v| v.to_str().ok())
            .or_else(|| request.uri().authority().map(|a| a.as_str()));
        raw.is_some_and(|raw| normalize_host(raw) == self.host)
    }

    /// Answer a request for this host.
    pub async fn handle(&self, request: Request) -> Response {
        let method = request.method().clone();
        let mut response = self.answer(&method, request.uri().path()).await;
        if method == Method::HEAD {
            // The headers of the GET, without its body (the length stays as it would be).
            let length = response.headers().get(CONTENT_LENGTH).cloned();
            *response.body_mut() = Body::empty();
            if let Some(length) = length {
                response.headers_mut().insert(CONTENT_LENGTH, length);
            }
        }
        secure(&mut response);
        response
    }

    async fn answer(&self, method: &Method, raw_path: &str) -> Response {
        if *method != Method::GET && *method != Method::HEAD {
            let mut response = plain(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed");
            response
                .headers_mut()
                .insert(ALLOW, HeaderValue::from_static("GET, HEAD"));
            return response;
        }
        let (token, path) = match classify(raw_path) {
            Route::NotFound => return plain(StatusCode::NOT_FOUND, "Not found"),
            Route::Slash(token) => {
                let mut response = plain(StatusCode::PERMANENT_REDIRECT, "");
                if let Ok(location) = HeaderValue::from_str(&format!("/{token}/")) {
                    response.headers_mut().insert(LOCATION, location);
                }
                return response;
            }
            Route::File { token, path } => (token, path),
        };
        let Some(content_type) = content_type_for_path(&path) else {
            return plain(StatusCode::NOT_FOUND, "Not found");
        };
        let found: Result<Option<Lookup>, sqlx::Error> = sqlx::query_as(ORIGIN_LOOKUP_SQL)
            .bind(&hash(&token)[..])
            .fetch_optional(&self.pool)
            .await;
        let lookup = match found {
            Ok(Some(lookup)) => lookup,
            Ok(None) => return plain(StatusCode::NOT_FOUND, "Not found"),
            Err(error) => {
                tracing::error!(%error, "the preview origin could not read a link");
                return plain(StatusCode::SERVICE_UNAVAILABLE, "Try again in a moment");
            }
        };
        if lookup.revoked_at.is_some() || lookup.state == "closed" {
            return plain(StatusCode::GONE, "This preview link is no longer available");
        }
        if lookup.state == "held_back" {
            return plain(StatusCode::NOT_FOUND, "Not found");
        }
        let Some(n) = lookup.n else {
            return plain(StatusCode::NOT_FOUND, "Not found");
        };
        match self
            .store
            .get(&version_key(lookup.website_id, n, &path))
            .await
        {
            Ok(Some(bytes)) => {
                let length = bytes.len();
                let mut response = Response::new(Body::from(bytes));
                let headers = response.headers_mut();
                headers.insert(CONTENT_TYPE, HeaderValue::from_static(content_type));
                headers.insert(CACHE_CONTROL, HeaderValue::from_static(CACHE_FILE));
                headers.insert(CONTENT_LENGTH, HeaderValue::from(length));
                response
            }
            Ok(None) => plain(StatusCode::NOT_FOUND, "Not found"),
            Err(error) => {
                tracing::error!(%error, "the preview origin could not read a file");
                plain(StatusCode::SERVICE_UNAVAILABLE, "Try again in a moment")
            }
        }
    }
}

async fn layer(State(origin): State<PreviewOrigin>, request: Request, next: Next) -> Response {
    if origin.is_for_me(&request) {
        origin.handle(request).await
    } else {
        next.run(request).await
    }
}

/// Put the preview origin in front of `router`. It wraps every route and the fallback, so
/// nothing else is reachable on the preview host; every other host passes through untouched.
pub fn guard(router: Router, origin: Option<PreviewOrigin>) -> Router {
    match origin {
        Some(origin) => router.layer(middleware::from_fn_with_state(origin, layer)),
        None => router,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token() -> String {
        "A".repeat(43)
    }

    #[test]
    fn a_path_is_a_file_under_the_token() {
        let t = token();
        assert_eq!(
            classify(&format!("/{t}/index.html")),
            Route::File {
                token: t.clone(),
                path: "index.html".into()
            }
        );
        assert_eq!(
            classify(&format!("/{t}/assets/p1.jpg")),
            Route::File {
                token: t.clone(),
                path: "assets/p1.jpg".into()
            }
        );
        // A folder, and the root of the token, are the index.
        assert_eq!(
            classify(&format!("/{t}/")),
            Route::File {
                token: t.clone(),
                path: "index.html".into()
            }
        );
        assert_eq!(
            classify(&format!("/{t}/shop/")),
            Route::File {
                token: t.clone(),
                path: "shop/index.html".into()
            }
        );
        assert_eq!(classify(&format!("/{t}")), Route::Slash(t));
    }

    #[test]
    fn traversal_in_any_spelling_is_not_found() {
        let t = token();
        let other = "B".repeat(43);
        for tail in [
            format!("../{other}/index.html"),
            format!("%2e%2e/{other}/index.html"),
            format!("%2E%2E/{other}/index.html"),
            format!(".%2e/{other}/index.html"),
            "a/../index.html".to_owned(),
            "./index.html".to_owned(),
            "a//index.html".to_owned(),
            "..%2findex.html".to_owned(),
            "a%2f..%2findex.html".to_owned(),
            "a%5c..%5cindex.html".to_owned(),
            "a\\b.html".to_owned(),
            "%00.html".to_owned(),
            "%0a.html".to_owned(),
            "bad%zz.html".to_owned(),
            "%ff.html".to_owned(),
        ] {
            assert_eq!(classify(&format!("/{t}/{tail}")), Route::NotFound, "{tail}");
        }
    }

    #[test]
    fn a_path_without_a_token_shape_is_not_found() {
        assert_eq!(classify("/index.html"), Route::NotFound);
        assert_eq!(classify("/"), Route::NotFound);
        assert_eq!(classify(""), Route::NotFound);
        assert_eq!(
            classify(&format!("/{}/x.html", "a".repeat(42))),
            Route::NotFound
        );
        assert_eq!(
            classify(&format!("/{}/{}", token(), "a".repeat(2_000))),
            Route::NotFound
        );
    }
}
