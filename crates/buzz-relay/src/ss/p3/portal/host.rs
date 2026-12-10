//! The owner portal host: what the relay answers when the request is for `SS_PORTAL_HOST`.
//!
//! The portal host is the one address owners (and the AI-built previews' neighbours) can reach,
//! so it answers a short allow list and nothing else:
//!
//! - `/api/ss/portal/*` (the owner API, including the live events stream) and `/n/*` (links in
//!   notices) go to the routes registered for them;
//! - `GET` and `HEAD` of `/assets/*` serve the built app's hashed files;
//! - every other `GET` and `HEAD` serves the app shell (`index.html`, never cached);
//! - everything else is a plain 404: the admin API, webhooks, the Nostr endpoints, git. The
//!   admin API is not reachable from the owner's host. (A WebSocket upgrade on `/` is a `GET`
//!   of the app page, so it is answered with the shell, 200, and never reaches the relay.)
//!
//! The owner API is the other way round too: on any host except the portal host, `/api/ss/portal/*`
//! is a plain 404, so the owner routes and the live events are reachable from the portal host
//! only, with its headers.
//!
//! The decision is made on the decoded, normalised path, and a request for the API or a notice
//! link is only passed on when its raw path is already the canonical spelling, so no encoding
//! trick can make this layer and the router read one path two ways.
//!
//! Every response on this host, whoever produced it, carries the portal's security headers.
//!
//! Cost shape: a string comparison and a path scan per request; one file read for the shell or
//! an asset. No database.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::header::{CACHE_CONTROL, HOST};
use axum::http::{HeaderValue, Method};
use axum::middleware::{self, Next};
use axum::response::Response;
use axum::Router;

use super::csp::SecurityHeaders;
use super::static_files::{not_found, StaticFiles, NO_STORE};
use crate::config::{normalize_host, SsConfig};

/// What a request on the portal host is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// `/api/ss/portal/...`: the owner API. Passed to the routers.
    PortalApi,
    /// `/n/...`: a link from a notice. Passed to the routers.
    Notice,
    /// `/assets/...`: a hashed file of the built app, named by its decoded path segments.
    Asset(Vec<String>),
    /// Any other page of the app: the shell.
    Shell,
    /// Nothing is served here.
    NotFound,
}

/// Percent-decode `raw` to bytes. `None` for a malformed escape (a `%` not followed by two hex
/// digits).
fn percent_decode(raw: &str) -> Option<Vec<u8>> {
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
    Some(out)
}

/// Percent-decode `raw`, never failing: a malformed escape is kept as typed and bytes that are
/// not UTF-8 become U+FFFD.
fn percent_decode_lossy(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped = (bytes[i] == b'%')
            .then(|| {
                let hi = hex_value(*bytes.get(i + 1)?)?;
                let lo = hex_value(*bytes.get(i + 2)?)?;
                Some(hi << 4 | lo)
            })
            .flatten();
        match escaped {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Decide what a request is for, from its method and raw path (no query).
pub fn classify(method: &Method, raw_path: &str) -> Target {
    if !raw_path.starts_with('/') {
        return Target::NotFound;
    }
    let Some(decoded) = percent_decode(raw_path).and_then(|b| String::from_utf8(b).ok()) else {
        return Target::NotFound;
    };
    if decoded.contains(['\\', '\0']) || decoded.chars().any(char::is_control) {
        return Target::NotFound;
    }
    let segments: Vec<&str> = decoded.split('/').filter(|s| !s.is_empty()).collect();
    if segments.iter().any(|s| *s == "." || *s == "..") {
        return Target::NotFound;
    }
    // The raw path is the canonical spelling of the decoded one: nothing was encoded, no empty
    // segment, no stray slash except one trailing slash.
    let canonical = {
        let joined = format!("/{}", segments.join("/"));
        raw_path == joined || raw_path == format!("{joined}/")
    };

    let first = segments.first().copied().unwrap_or("");
    let can_read = matches!(*method, Method::GET | Method::HEAD);

    if first.eq_ignore_ascii_case("api") || first.eq_ignore_ascii_case("hooks") {
        let owner_api = first == "api"
            && segments.get(1) == Some(&"ss")
            && segments.get(2) == Some(&"portal")
            && segments.len() >= 4;
        return if owner_api && canonical {
            Target::PortalApi
        } else {
            Target::NotFound
        };
    }
    if first == "n" && segments.len() >= 2 {
        return if canonical {
            Target::Notice
        } else {
            Target::NotFound
        };
    }
    if !can_read {
        return Target::NotFound;
    }
    if first == "assets" {
        return if segments.len() >= 2 {
            Target::Asset(segments[1..].iter().map(|s| (*s).to_owned()).collect())
        } else {
            Target::NotFound
        };
    }
    Target::Shell
}

/// Whether a `Host` value names `host` (a configured host, already in the
/// [`normalize_host`] spelling): the name matches in any case, with a trailing dot, and with the
/// default port of either scheme (`:443`, `:80`) that a proxy may add. Any other port is another
/// address and does not match.
fn names_host(raw: &str, host: &str) -> bool {
    normalize_host(raw) == host
}

/// The portal host's settings, built once from the configuration.
#[derive(Debug, Clone)]
pub struct PortalHost {
    host: String,
    headers: SecurityHeaders,
    files: StaticFiles,
}

impl PortalHost {
    /// `None` when `SS_PORTAL_HOST` is not set. Configuration validation guarantees the preview
    /// host and folder are present whenever the portal host is.
    pub fn from_config(ss: &SsConfig) -> Option<Arc<Self>> {
        let host = ss.portal_host.clone()?;
        let preview_host = ss.preview_host.as_deref()?;
        let dir = ss.portal_dir.clone()?;
        Some(Arc::new(Self::new(host, preview_host, dir)?))
    }

    /// A portal host answering `host`, whose pictures may come from `preview_host`, serving the
    /// app in `dir`.
    pub fn new(host: String, preview_host: &str, dir: std::path::PathBuf) -> Option<Self> {
        Some(Self {
            host: host.to_ascii_lowercase(),
            headers: SecurityHeaders::new(preview_host)?,
            files: StaticFiles::new(dir),
        })
    }

    /// Whether `request` was addressed to the portal host (the `Host` header, or the URI's
    /// authority over HTTP/2). See [`names_host`].
    fn is_for_me(&self, request: &Request) -> bool {
        let raw = request
            .headers()
            .get(HOST)
            .and_then(|v| v.to_str().ok())
            .or_else(|| request.uri().authority().map(|a| a.as_str()));
        raw.is_some_and(|raw| names_host(raw, &self.host))
    }

    async fn handle(&self, request: Request, next: Next) -> Response {
        let head = request.method() == Method::HEAD;
        let target = classify(request.method(), request.uri().path());
        let mut response = match target {
            Target::PortalApi | Target::Notice => next.run(request).await,
            Target::Shell => self.files.index(head).await,
            Target::Asset(segments) => self.files.asset(&segments, head).await,
            Target::NotFound => not_found(),
        };
        self.headers.apply(response.headers_mut());
        // A handler that did not say how to cache its answer must not have it cached.
        if !response.headers().contains_key(CACHE_CONTROL) {
            response
                .headers_mut()
                .insert(CACHE_CONTROL, HeaderValue::from_static(NO_STORE));
        }
        response
    }
}

async fn guard_layer(
    State(host): State<Arc<PortalHost>>,
    request: Request,
    next: Next,
) -> Response {
    if host.is_for_me(&request) {
        host.handle(request, next).await
    } else if is_owner_api_path(request.uri().path()) {
        // The owner API (and the live events) answer on the portal host only.
        not_found()
    } else {
        next.run(request).await
    }
}

/// Whether `raw_path` is under the owner API, in any spelling the router could read as such: the
/// decoded path is checked, case-insensitively, so an encoded or upper-case spelling is no way in.
///
/// A path that cannot be decoded (a `%` not followed by two hex digits, bytes that are not UTF-8)
/// is read as far as it goes: a bad escape stays as typed and a bad byte becomes a replacement
/// character. Whatever follows `/api/ss/portal` therefore cannot make the check give up and let
/// the request through, which matters once owner routes take path parameters.
fn is_owner_api_path(raw_path: &str) -> bool {
    let decoded = percent_decode_lossy(raw_path);
    let segments: Vec<&str> = decoded.split('/').filter(|s| !s.is_empty()).collect();
    matches!(
        segments.as_slice(),
        [a, b, c, ..] if a.eq_ignore_ascii_case("api")
            && b.eq_ignore_ascii_case("ss")
            && c.eq_ignore_ascii_case("portal")
    )
}

/// Put the portal host rules in front of `router`, when `SS_PORTAL_HOST` is set. The rules wrap
/// every route and the fallback, so nothing is left reachable by accident. A request for any
/// other host passes through untouched.
pub fn guard(router: Router, ss: &SsConfig) -> Router {
    match PortalHost::from_config(ss) {
        Some(host) => router.layer(middleware::from_fn_with_state(host, guard_layer)),
        None => router,
    }
}
