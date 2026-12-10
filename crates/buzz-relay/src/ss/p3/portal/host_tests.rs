//! Proofs for the portal host: what it answers, the headers on every answer, and live events.
//!
//! Most tests drive a stand-in router (the routes the guard must hide, plus the ones it must let
//! through) wrapped by the production [`guard`], so they run anywhere. Two bind the real relay
//! router and the real Redis fan-out and are `#[ignore]` (they need Postgres and Redis): run them
//! with `BUZZ_TEST_DATABASE_URL` and `BUZZ_TEST_REDIS_URL` set and `--run-ignored all`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::response::Response;
use axum::routing::{any, get};
use axum::Router;
use futures_util::StreamExt;
use tower::ServiceExt;
use uuid::Uuid;

use super::host::{classify, guard, Target};
use super::sse::{
    self, portal_events, EventHub, PortalCaller, PortalEvent, PortalIdentity, SseState, HEARTBEAT,
    SESSION_RECHECK,
};
use crate::config::SsConfig;

const PORTAL: &str = "my.canary.test";
const PREVIEW: &str = "preview.canary.test";
const API: &str = "api.canary.test";

/// The policy from the plan, with the configured preview host.
const EXPECTED_CSP: &str = "default-src 'self'; img-src 'self' data: https://preview.canary.test; \
connect-src 'self'; form-action 'self' https://www.payfast.co.za https://sandbox.payfast.co.za; \
frame-ancestors 'none'; base-uri 'none'";

/// A portal folder with an index and one hashed asset.
fn portal_dir() -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("index.html"),
        "<!doctype html><title>Signal Story</title><div id=root></div>",
    )
    .unwrap();
    std::fs::create_dir_all(dir.path().join("assets/nested")).unwrap();
    std::fs::write(dir.path().join("assets/app.js"), "console.log('app')").unwrap();
    std::fs::write(dir.path().join("assets/app.css"), "body{margin:0}").unwrap();
    std::fs::write(dir.path().join("assets/nested/font.woff2"), "wOF2").unwrap();
    std::fs::write(dir.path().join("assets/.hidden"), "secret").unwrap();
    // A file next to the app that must never be reachable by walking out of `assets/`.
    std::fs::write(dir.path().join("secret.txt"), "not for owners").unwrap();
    dir
}

fn ss_config(dir: &Path) -> SsConfig {
    SsConfig::from_lookup(|key| match key {
        "SS_PORTAL_HOST" => Some(PORTAL.to_owned()),
        "SS_PREVIEW_HOST" => Some(PREVIEW.to_owned()),
        "SS_PORTAL_DIR" => Some(dir.display().to_string()),
        _ => None,
    })
    .expect("a valid portal configuration")
}

/// Routes that exist on the relay and must not be reachable on the portal host, plus the portal
/// routes that must be.
fn stand_in() -> Router {
    Router::new()
        .route("/api/ss/me", get(|| async { "admin: me" }))
        .route("/api/ss/admins", get(|| async { "admin: admins" }))
        .route("/hooks/payfast/ss", any(|| async { "hook: payfast" }))
        .route("/events", any(|| async { "nostr: events" }))
        .route("/", get(|| async { "relay: root" }))
        .route("/api/ss/portal/ping", any(|| async { "portal: ping" }))
        .route("/n/abc", get(|| async { "notice: abc" }))
}

fn request(method: Method, host: Option<&str>, uri: &str) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(host) = host {
        builder = builder.header(header::HOST, host);
    }
    builder.body(Body::empty()).expect("request")
}

async fn send(router: &Router, method: Method, host: &str, uri: &str) -> Response {
    router
        .clone()
        .oneshot(request(method, Some(host), uri))
        .await
        .expect("the router answers")
}

async fn body_text(response: Response) -> String {
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .expect("body");
    String::from_utf8_lossy(&bytes).into_owned()
}

fn header_of(response: &Response, name: header::HeaderName) -> String {
    response
        .headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned()
}

// ---- what the portal host answers -------------------------------------------------------------

/// Every request shape, decided by [`classify`]: the allow list is the whole list.
#[test]
fn portal_host_classifies_every_path_shape() {
    use Target::*;
    let get = Method::GET;
    let post = Method::POST;
    let assets = |parts: &[&str]| Asset(parts.iter().map(|s| (*s).to_owned()).collect());
    let table: Vec<(&Method, &str, Target)> = vec![
        // The owner API and notice links go to the routers, any method.
        (&get, "/api/ss/portal/events", PortalApi),
        (&post, "/api/ss/portal/auth/code", PortalApi),
        (&get, "/api/ss/portal/invoices/7.pdf", PortalApi),
        (&get, "/n/abc123", Notice),
        (&post, "/n/abc123", Notice),
        // Other API and hook paths are refused, whatever the method.
        (&get, "/api/ss/me", NotFound),
        (&get, "/api/ss/admins", NotFound),
        (&post, "/api/ss/admins", NotFound),
        (&get, "/api/ss/portal", NotFound),
        (&get, "/api", NotFound),
        (&get, "/api/", NotFound),
        (&post, "/hooks/payfast/ss", NotFound),
        (&get, "/hooks", NotFound),
        // The same paths spelled differently are refused too.
        (&get, "/API/ss/me", NotFound),
        (&get, "/Hooks/payfast/ss", NotFound),
        (&get, "//api/ss/me", NotFound),
        (&get, "/api//ss/me", NotFound),
        (&get, "/%61pi/ss/me", NotFound),
        (&get, "/api%2Fss%2Fme", NotFound),
        (&get, "/api/ss/portal%2Fevents", NotFound),
        (&get, "/api/ss/portal/../me", NotFound),
        (&get, "/api/ss/portal/%2e%2e/me", NotFound),
        (&get, "/api/ss/portal/./events", NotFound),
        (&get, "/api/ss/portal//events", NotFound),
        (&get, "/n/%2e%2e/api/ss/me", NotFound),
        (&get, "/p/%5cx", NotFound),
        (&get, "/p/%00", NotFound),
        (&get, "/p/%zz", NotFound),
        (&get, "/p/%ff", NotFound),
        // The app: any page is the shell, but only for reading.
        (&get, "/", Shell),
        (&get, "/p/abc", Shell),
        (&get, "/payments/INV-000142", Shell),
        (&get, "/favicon.ico", Shell),
        (&Method::HEAD, "/p/abc", Shell),
        (&post, "/", NotFound),
        (&post, "/p/abc", NotFound),
        (&post, "/events", NotFound),
        (&Method::PUT, "/anything", NotFound),
        (&Method::DELETE, "/anything", NotFound),
        // Assets.
        (&get, "/assets/app.js", assets(&["app.js"])),
        (
            &get,
            "/assets/nested/font.woff2",
            assets(&["nested", "font.woff2"]),
        ),
        (&Method::HEAD, "/assets/app.js", assets(&["app.js"])),
        (&get, "/assets", NotFound),
        (&get, "/assets/", NotFound),
        (&post, "/assets/app.js", NotFound),
        (&get, "/assets/../secret.txt", NotFound),
        (&get, "/assets/%2e%2e/secret.txt", NotFound),
        (&get, "/assets/..%2fsecret.txt", NotFound),
    ];
    for (method, path, expected) in table {
        assert_eq!(classify(method, path), expected, "{method} {path}");
    }
}

/// `GET /api/ss/me`, `/api/ss/admins` and `/hooks/payfast/ss` on the portal host all give 404,
/// while the same routes answer on any other host and the portal's own routes answer here.
#[tokio::test]
async fn portal_host_refuses_admin_api() {
    let dir = portal_dir();
    let router = guard(stand_in(), &ss_config(dir.path()));

    for path in ["/api/ss/me", "/api/ss/admins", "/hooks/payfast/ss"] {
        let on_portal = send(&router, Method::GET, PORTAL, path).await;
        assert_eq!(
            on_portal.status(),
            StatusCode::NOT_FOUND,
            "{path} on the portal host"
        );
        let elsewhere = send(&router, Method::GET, API, path).await;
        assert_eq!(
            elsewhere.status(),
            StatusCode::OK,
            "{path} on the api host is untouched"
        );
    }
    // Other methods and other doors: the hook, the Nostr endpoint, the relay root.
    for (method, path) in [
        (Method::POST, "/hooks/payfast/ss"),
        (Method::POST, "/events"),
        (Method::GET, "/events"),
    ] {
        let response = send(&router, method.clone(), PORTAL, path).await;
        assert_ne!(
            body_text(response).await,
            "hook: payfast",
            "{method} {path} reached the hook"
        );
    }
    let response = send(&router, Method::POST, PORTAL, "/events").await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    // The relay root answers the app shell here, never the relay.
    let root = send(&router, Method::GET, PORTAL, "/").await;
    assert_ne!(body_text(root).await, "relay: root");

    // What is allowed still gets through.
    let ping = send(&router, Method::GET, PORTAL, "/api/ss/portal/ping").await;
    assert_eq!(ping.status(), StatusCode::OK);
    assert_eq!(body_text(ping).await, "portal: ping");
    let post = send(&router, Method::POST, PORTAL, "/api/ss/portal/ping").await;
    assert_eq!(post.status(), StatusCode::OK);
    let notice = send(&router, Method::GET, PORTAL, "/n/abc").await;
    assert_eq!(body_text(notice).await, "notice: abc");

    // Spelling tricks do not reach the admin API either.
    for path in [
        "/API/ss/me",
        "//api/ss/me",
        "/api/ss/portal/../me",
        "/api/ss/portal/%2e%2e/me",
        "/%61pi/ss/me",
        "/api%2Fss%2Fme",
    ] {
        let response = send(&router, Method::GET, PORTAL, path).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
}

/// The guard only claims the configured host: other names, a missing host and look-alikes pass
/// through untouched; the right name matches in any case and with a trailing dot.
#[tokio::test]
async fn portal_host_matches_only_its_own_name() {
    let dir = portal_dir();
    let router = guard(stand_in(), &ss_config(dir.path()));

    for host in [
        "MY.CANARY.TEST",
        "my.canary.test.",
        " my.canary.test ",
        // A proxy that adds the default port is still the portal host.
        "my.canary.test:443",
        "My.Canary.Test:443",
        "my.canary.test.:443",
        "my.canary.test:80",
    ] {
        let response = send(&router, Method::GET, host, "/api/ss/me").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{host:?}");
    }
    for host in [
        "evil-my.canary.test",
        "my.canary.test.evil.example",
        "canary.test",
        "preview.canary.test",
        "my.canary.test:8443",
    ] {
        let response = send(&router, Method::GET, host, "/api/ss/me").await;
        assert_eq!(
            response.status(),
            StatusCode::OK,
            "{host:?} is not the portal host"
        );
    }
    let no_host = router
        .clone()
        .oneshot(request(Method::GET, None, "/api/ss/me"))
        .await
        .unwrap();
    assert_eq!(no_host.status(), StatusCode::OK);
    // A request with no Host header is not the portal: it never gets portal content.
    let body = body_text(no_host).await;
    assert_eq!(body, "admin: me");
    assert!(!body.contains("<div id=root>"));
    let no_host_root = router
        .clone()
        .oneshot(request(Method::GET, None, "/"))
        .await
        .unwrap();
    assert_eq!(body_text(no_host_root).await, "relay: root");
}

/// The owner API answers on the portal host only: any other host (the admin API host, the
/// preview host, no host) gets a plain 404 for `/api/ss/portal/*`, in any spelling, and the
/// rest of the relay is untouched there.
#[tokio::test]
async fn owner_api_is_404_on_every_other_host() {
    let dir = portal_dir();
    let identity = Arc::new(FakeIdentity::default());
    identity.add("s", Uuid::new_v4());
    // A catch-all owner route stands in for the parameterised routes later tasks add: if the
    // guard let a path through, this answers 200, so a path that slips by is seen, not hidden
    // behind the router's own 404.
    let owner_catch_all = Router::new().route(
        "/api/ss/portal/{*rest}",
        any(|| async { "portal: catch-all" }),
    );
    let router = guard(
        stand_in()
            .merge(owner_catch_all)
            .merge(sse::router(SseState::new(identity, None))),
        &ss_config(dir.path()),
    );
    for host in [API, PREVIEW, "canary.test", "my.canary.test:8443"] {
        for path in [
            "/api/ss/portal/ping",
            "/api/ss/portal/events",
            "/API/ss/portal/events",
            "/api/ss/portal/",
            "/api/ss/%70ortal/events",
            "/api/ss/portal",
            // A path that cannot be decoded is no way in either: the check reads as far as it
            // can, and what follows `/api/ss/portal` does not matter.
            "/api/ss/portal/%zz",
            "/api/ss/portal/%FF",
            "/api/ss/portal/events/%zz/x",
            "/api/ss/portal/a%",
            "/api/ss/portal/a%4",
            "/api/ss/%70ortal/%FF",
            "/API/ss/portal/%c3%28",
        ] {
            let response = send(&router, Method::GET, host, path).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND, "{host} {path}");
        }
        let mut with_token = events_request(Some("s"), Some("s"));
        with_token
            .headers_mut()
            .insert(header::HOST, host.parse().unwrap());
        let response = router.clone().oneshot(with_token).await.unwrap();
        assert_eq!(
            response.status(),
            StatusCode::NOT_FOUND,
            "{host} with a token"
        );
    }
    let no_host = router
        .clone()
        .oneshot(request(Method::GET, None, "/api/ss/portal/events"))
        .await
        .unwrap();
    assert_eq!(no_host.status(), StatusCode::NOT_FOUND);
    // The rest of the relay is untouched on those hosts.
    let other = send(&router, Method::GET, API, "/api/ss/me").await;
    assert_eq!(other.status(), StatusCode::OK);
    // And the portal host still reaches the events route with the portal headers.
    let on_portal = router
        .clone()
        .oneshot(events_request(Some("s"), None))
        .await
        .unwrap();
    assert_eq!(on_portal.status(), StatusCode::OK);
    assert_eq!(
        header_of(&on_portal, header::CONTENT_SECURITY_POLICY),
        EXPECTED_CSP
    );
}

/// On the portal host itself a path that cannot be decoded is a plain 404 with the portal
/// headers (never a 500, never passed on to a handler).
#[tokio::test]
async fn undecodable_paths_are_404_on_the_portal_host() {
    let dir = portal_dir();
    let router = guard(stand_in(), &ss_config(dir.path()));
    for path in [
        "/api/ss/portal/%zz",
        "/api/ss/portal/%FF",
        "/api/ss/portal/a%",
        "/n/%zz",
        "/n/%FF",
        "/assets/%zz",
        "/assets/%FF",
        "/p/%zz",
    ] {
        let response = send(&router, Method::GET, PORTAL, path).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        assert_eq!(
            header_of(&response, header::CONTENT_SECURITY_POLICY),
            EXPECTED_CSP,
            "{path}"
        );
    }
}

/// A portal host configured with a default port or a trailing dot is the same host as its plain
/// spelling: the configuration and the `Host` header go through one normalisation.
#[tokio::test]
async fn configured_portal_host_is_normalised_like_the_header() {
    let dir = portal_dir();
    for configured in [
        "my.canary.test:443",
        "My.Canary.Test.",
        "MY.canary.test.:80",
    ] {
        let ss = SsConfig::from_lookup(|key| match key {
            "SS_PORTAL_HOST" => Some(configured.to_owned()),
            "SS_PREVIEW_HOST" => Some(PREVIEW.to_owned()),
            "SS_PORTAL_DIR" => Some(dir.path().to_string_lossy().into_owned()),
            _ => None,
        })
        .unwrap();
        let router = guard(stand_in(), &ss);
        for host in [PORTAL, "my.canary.test:443", "MY.CANARY.TEST."] {
            let response = send(&router, Method::GET, host, "/api/ss/me").await;
            assert_eq!(
                response.status(),
                StatusCode::NOT_FOUND,
                "configured {configured:?}, request for {host:?}"
            );
        }
        let other = send(&router, Method::GET, API, "/api/ss/me").await;
        assert_eq!(other.status(), StatusCode::OK, "configured {configured:?}");
    }
}

/// With no portal host configured the guard changes nothing.
#[tokio::test]
async fn portal_host_off_changes_nothing() {
    let off = SsConfig::from_lookup(|_| None).unwrap();
    let router = guard(stand_in(), &off);
    let response = send(&router, Method::GET, PORTAL, "/api/ss/me").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .is_none());
}

// ---- headers ---------------------------------------------------------------------------------

/// The header equals the plan's string with the configured preview host, on every kind of
/// answer: the shell, an asset, a 404 and a passed-through API answer.
#[tokio::test]
async fn csp_header_exact() {
    let dir = portal_dir();
    let router = guard(stand_in(), &ss_config(dir.path()));
    for (method, path) in [
        (Method::GET, "/"),
        (Method::GET, "/p/abc"),
        (Method::HEAD, "/p/abc"),
        (Method::GET, "/assets/app.js"),
        (Method::GET, "/assets/missing.js"),
        (Method::GET, "/api/ss/me"),
        (Method::POST, "/events"),
        (Method::GET, "/api/ss/portal/ping"),
        (Method::GET, "/n/abc"),
    ] {
        let response = send(&router, method.clone(), PORTAL, path).await;
        assert_eq!(
            header_of(&response, header::CONTENT_SECURITY_POLICY),
            EXPECTED_CSP,
            "{method} {path}"
        );
        assert_eq!(
            header_of(&response, header::REFERRER_POLICY),
            "no-referrer",
            "{method} {path}"
        );
        assert_eq!(
            header_of(
                &response,
                header::HeaderName::from_static("x-content-type-options")
            ),
            "nosniff",
            "{method} {path}"
        );
    }
    // Another host gets none of it.
    let other = send(&router, Method::GET, API, "/api/ss/me").await;
    assert!(other
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .is_none());
    // The policy is built from the preview host, not a constant.
    assert_eq!(
        super::csp::content_security_policy("pics.example.test"),
        EXPECTED_CSP.replace(PREVIEW, "pics.example.test")
    );
}

/// A handler that sets its own policy does not get to loosen the portal's.
#[tokio::test]
async fn handler_cannot_replace_the_policy() {
    let dir = portal_dir();
    let app = Router::new().route(
        "/api/ss/portal/loose",
        get(|| async {
            (
                [(header::CONTENT_SECURITY_POLICY, "default-src *")],
                "loose",
            )
        }),
    );
    let router = guard(app, &ss_config(dir.path()));
    let response = send(&router, Method::GET, PORTAL, "/api/ss/portal/loose").await;
    assert_eq!(
        header_of(&response, header::CONTENT_SECURITY_POLICY),
        EXPECTED_CSP
    );
}

// ---- the app ---------------------------------------------------------------------------------

/// `/p/abc` serves the index with no-store; `/assets/app.js` is immutable; a missing asset is a
/// 404, never the index; nothing outside `assets/` or hidden is served.
#[tokio::test]
async fn spa_fallback_and_cache() {
    let dir = portal_dir();
    let router = guard(stand_in(), &ss_config(dir.path()));

    for path in ["/p/abc", "/", "/payments/INV-000142", "/some/deep/link"] {
        let response = send(&router, Method::GET, PORTAL, path).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(
            header_of(&response, header::CACHE_CONTROL),
            "no-store",
            "{path}"
        );
        assert_eq!(
            header_of(&response, header::CONTENT_TYPE),
            "text/html; charset=utf-8"
        );
        assert!(
            body_text(response).await.contains("<div id=root>"),
            "{path}"
        );
    }

    let js = send(&router, Method::GET, PORTAL, "/assets/app.js").await;
    assert_eq!(js.status(), StatusCode::OK);
    assert_eq!(
        header_of(&js, header::CACHE_CONTROL),
        "public, max-age=31536000, immutable"
    );
    assert_eq!(
        header_of(&js, header::CONTENT_TYPE),
        "text/javascript; charset=utf-8"
    );
    assert_eq!(body_text(js).await, "console.log('app')");
    let css = send(&router, Method::GET, PORTAL, "/assets/app.css").await;
    assert_eq!(
        header_of(&css, header::CONTENT_TYPE),
        "text/css; charset=utf-8"
    );
    let font = send(&router, Method::GET, PORTAL, "/assets/nested/font.woff2").await;
    assert_eq!(font.status(), StatusCode::OK);
    assert_eq!(header_of(&font, header::CONTENT_TYPE), "font/woff2");

    // HEAD: headers and length, no body.
    let head = send(&router, Method::HEAD, PORTAL, "/assets/app.js").await;
    assert_eq!(head.status(), StatusCode::OK);
    assert_eq!(header_of(&head, header::CONTENT_LENGTH), "18");
    assert_eq!(body_text(head).await, "");

    // A missing asset is a 404 that is not the index and is not cached.
    let missing = send(&router, Method::GET, PORTAL, "/assets/gone.js").await;
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    assert_eq!(header_of(&missing, header::CACHE_CONTROL), "no-store");
    assert!(!body_text(missing).await.contains("<div id=root>"));

    // Nothing outside `assets/`, nothing hidden, no folder.
    for path in [
        "/assets/../secret.txt",
        "/assets/%2e%2e/secret.txt",
        "/assets/..%2fsecret.txt",
        "/assets/.hidden",
        "/assets/nested",
        "/assets/nested/",
        "/assets/%2ehidden",
        // A Windows drive-relative name (`C:x`) replaces the whole path when pushed onto one;
        // a colon is never part of a built file name, so it is refused in any spelling.
        "/assets/C:x",
        "/assets/c%3Ax",
        "/assets/C%3a/Windows/win.ini",
        "/assets/nested/C:x",
        "/assets/a%5Cb",
        "/assets/a%5cb.js",
        "/assets/..%5Csecret.txt",
    ] {
        let response = send(&router, Method::GET, PORTAL, path).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        assert!(
            !body_text(response).await.contains("not for owners"),
            "{path}"
        );
    }
}

/// A symbolic link in the build output that points outside `assets/` is never followed out: the
/// file behind it is a 404, while a link that stays inside the folder still works.
#[cfg(unix)]
#[tokio::test]
async fn an_asset_link_cannot_leave_the_assets_folder() {
    let dir = portal_dir();
    std::os::unix::fs::symlink(
        dir.path().join("secret.txt"),
        dir.path().join("assets/outside.txt"),
    )
    .unwrap();
    std::os::unix::fs::symlink(dir.path(), dir.path().join("assets/up")).unwrap();
    std::os::unix::fs::symlink("app.js", dir.path().join("assets/inside.js")).unwrap();
    let router = guard(stand_in(), &ss_config(dir.path()));

    for path in ["/assets/outside.txt", "/assets/up/secret.txt"] {
        let response = send(&router, Method::GET, PORTAL, path).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        assert!(
            !body_text(response).await.contains("not for owners"),
            "{path}"
        );
    }
    // A file whose name holds a colon exists on Unix, and is still refused: on Windows the same
    // name would replace the whole path, so no platform serves it.
    std::fs::write(dir.path().join("assets/c:x"), "colon").unwrap();
    for path in ["/assets/c:x", "/assets/c%3Ax"] {
        let response = send(&router, Method::GET, PORTAL, path).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
    let inside = send(&router, Method::GET, PORTAL, "/assets/inside.js").await;
    assert_eq!(inside.status(), StatusCode::OK);
    assert_eq!(body_text(inside).await, "console.log('app')");
}

/// The index is read per request: a release that replaces the file is served at once, and a
/// folder that lost its index answers 503 rather than a stale page.
#[tokio::test]
async fn shell_follows_the_folder() {
    let dir = portal_dir();
    let router = guard(stand_in(), &ss_config(dir.path()));
    std::fs::write(dir.path().join("index.html"), "second release").unwrap();
    let response = send(&router, Method::GET, PORTAL, "/p/x").await;
    assert_eq!(body_text(response).await, "second release");
    std::fs::remove_file(dir.path().join("index.html")).unwrap();
    let response = send(&router, Method::GET, PORTAL, "/p/x").await;
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        header_of(&response, header::CONTENT_SECURITY_POLICY),
        EXPECTED_CSP
    );
}

// ---- live events -----------------------------------------------------------------------------

/// Stand-in sessions and preview tokens: the cookie `ss_portal=<token>` or the header
/// `X-Preview-Token: <token>`, each mapped to a business and a "still valid" flag.
#[derive(Default)]
struct FakeIdentity {
    tokens: Mutex<HashMap<String, (Uuid, bool)>>,
}

impl FakeIdentity {
    fn add(&self, token: &str, business: Uuid) {
        self.tokens
            .lock()
            .unwrap()
            .insert(token.to_owned(), (business, true));
    }

    fn end(&self, token: &str) {
        if let Some(entry) = self.tokens.lock().unwrap().get_mut(token) {
            entry.1 = false;
        }
    }
}

#[async_trait]
impl PortalIdentity for FakeIdentity {
    async fn resolve(&self, headers: &HeaderMap) -> Option<PortalCaller> {
        let from_cookie = headers
            .get(header::COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|c| c.split("; ").find_map(|p| p.strip_prefix("ss_portal=")));
        let from_preview = headers.get("x-preview-token").and_then(|v| v.to_str().ok());
        let token = from_cookie.or(from_preview)?;
        let (business_id, valid) = *self.tokens.lock().unwrap().get(token)?;
        valid.then(|| PortalCaller {
            business_id,
            credential: token.to_owned(),
        })
    }

    async fn is_still_valid(&self, caller: &PortalCaller) -> bool {
        self.tokens
            .lock()
            .unwrap()
            .get(&caller.credential)
            .is_some_and(|(_, valid)| *valid)
    }
}

fn events_request(cookie: Option<&str>, preview: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::GET)
        .uri("/api/ss/portal/events")
        .header(header::HOST, PORTAL);
    if let Some(token) = cookie {
        builder = builder.header(header::COOKIE, format!("ss_portal={token}"));
    }
    if let Some(token) = preview {
        builder = builder.header("x-preview-token", token);
    }
    builder.body(Body::empty()).unwrap()
}

/// The text of the next chunk of an event stream, or `None` when it ended.
async fn next_chunk<S>(stream: &mut S) -> Option<String>
where
    S: futures_util::Stream<Item = Result<axum::body::Bytes, axum::Error>> + Unpin,
{
    stream
        .next()
        .await
        .map(|chunk| String::from_utf8_lossy(&chunk.expect("chunk")).into_owned())
}

/// 401 with no session and no token, and with credentials nobody issued; 200 for a session
/// cookie and for a preview token. With no identity source wired (the state of the relay before
/// sessions exist) every request is refused.
#[tokio::test]
async fn sse_needs_session_or_token() {
    let business = Uuid::new_v4();
    let identity = Arc::new(FakeIdentity::default());
    identity.add("good-session", business);
    identity.add("good-preview", business);
    let router = sse::router(SseState::new(identity, None));

    let none = router
        .clone()
        .oneshot(events_request(None, None))
        .await
        .unwrap();
    assert_eq!(none.status(), StatusCode::UNAUTHORIZED);
    let body = body_text(none).await;
    assert!(body.contains("signed_out"), "{body}");
    for (cookie, preview) in [(Some("nope"), None), (None, Some("nope"))] {
        let response = router
            .clone()
            .oneshot(events_request(cookie, preview))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    for (cookie, preview) in [(Some("good-session"), None), (None, Some("good-preview"))] {
        let response = router
            .clone()
            .oneshot(events_request(cookie, preview))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            header_of(&response, header::CONTENT_TYPE),
            "text/event-stream"
        );
    }

    let closed = sse::router(SseState::new(Arc::new(sse::NoIdentity), None));
    let response = closed
        .oneshot(events_request(Some("good-session"), None))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

/// The events route is reachable through the portal host's guard, with the portal headers.
#[tokio::test]
async fn sse_route_passes_the_portal_guard() {
    let dir = portal_dir();
    let business = Uuid::new_v4();
    let identity = Arc::new(FakeIdentity::default());
    identity.add("s", business);
    let router = guard(
        sse::router(SseState::new(identity, None)),
        &ss_config(dir.path()),
    );
    let response = router
        .clone()
        .oneshot(events_request(Some("s"), None))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        header_of(&response, header::CONTENT_SECURITY_POLICY),
        EXPECTED_CSP
    );
    let refused = router.oneshot(events_request(None, None)).await.unwrap();
    assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(
        header_of(&refused, header::CONTENT_SECURITY_POLICY),
        EXPECTED_CSP
    );
}

/// A comment line every 25 seconds and not before (paused clock, no network).
#[tokio::test(start_paused = true)]
async fn sse_heartbeat_every_25s() {
    let business = Uuid::new_v4();
    let identity = Arc::new(FakeIdentity::default());
    identity.add("s", business);
    // The router (and the hub in its state) outlives the stream, as the relay's does.
    let router = sse::router(SseState::new(identity, None));
    let response = router
        .clone()
        .oneshot(events_request(Some("s"), None))
        .await
        .unwrap();
    let mut stream = response.into_body().into_data_stream();

    let first = next_chunk(&mut stream).await.expect("the opening frame");
    assert!(
        first.starts_with(": connected") || first.starts_with(":connected"),
        "{first:?}"
    );

    let just_before = HEARTBEAT - Duration::from_secs(1);
    for round in 1..=3 {
        let early = tokio::time::timeout(just_before, stream.next()).await;
        assert!(
            early.is_err(),
            "round {round}: a frame arrived before 25 seconds"
        );
        let beat = tokio::time::timeout(Duration::from_secs(2), next_chunk(&mut stream))
            .await
            .unwrap_or_else(|_| panic!("round {round}: no heartbeat at 25 seconds"))
            .expect("the stream is open");
        assert!(beat.contains("heartbeat"), "round {round}: {beat:?}");
    }
}

/// A stream ends once its credential stops standing, within one recheck period; before that
/// it is open and carries events for its own business only.
#[tokio::test(start_paused = true)]
async fn sse_closes_on_sign_out() {
    let mine = Uuid::new_v4();
    let theirs = Uuid::new_v4();
    let identity = Arc::new(FakeIdentity::default());
    identity.add("s", mine);
    let state = SseState::new(Arc::clone(&identity) as Arc<dyn PortalIdentity>, None);
    let hub: EventHub = state.hub().clone();
    let response = sse::router(state)
        .oneshot(events_request(Some("s"), None))
        .await
        .unwrap();
    let mut stream = response.into_body().into_data_stream();
    next_chunk(&mut stream).await.expect("the opening frame");

    // Another business's event is not delivered; this one's is.
    hub.deliver(PortalEvent {
        business_id: theirs,
        kind: "message.new".to_owned(),
        data: r#"{"who":"them"}"#.to_owned(),
    });
    hub.deliver(PortalEvent {
        business_id: mine,
        kind: "message.new".to_owned(),
        data: r#"{"who":"me"}"#.to_owned(),
    });
    let frame = next_chunk(&mut stream).await.expect("my event");
    assert!(frame.contains("event: message.new"), "{frame:?}");
    assert!(frame.contains(r#"data: {"who":"me"}"#), "{frame:?}");
    assert!(!frame.contains("them"), "{frame:?}");

    // Signed out: the stream is still open until the next check, then it ends.
    identity.end("s");
    let still_open =
        tokio::time::timeout(SESSION_RECHECK - Duration::from_secs(1), stream.next()).await;
    assert!(still_open.is_err(), "the stream ended before the recheck");
    let ended = tokio::time::timeout(Duration::from_secs(2), stream.next())
        .await
        .expect("the stream ends within one recheck period");
    assert!(
        ended.is_none(),
        "the stream should be closed, got {ended:?}"
    );
}

/// A reader that falls behind the hub is closed (it reconnects and rereads), never fed a gap.
#[tokio::test(start_paused = true)]
async fn sse_slow_reader_is_closed_not_gapped() {
    let business = Uuid::new_v4();
    let identity = Arc::new(FakeIdentity::default());
    identity.add("s", business);
    let state = SseState::new(identity, None);
    let hub = state.hub().clone();
    let response = sse::router(state)
        .oneshot(events_request(Some("s"), None))
        .await
        .unwrap();
    let mut stream = response.into_body().into_data_stream();
    next_chunk(&mut stream).await.expect("the opening frame");
    for i in 0..2_000 {
        hub.deliver(PortalEvent {
            business_id: business,
            kind: "tick".to_owned(),
            data: i.to_string(),
        });
    }
    let mut frames = 0;
    while let Some(chunk) = stream.next().await {
        chunk.expect("chunk");
        frames += 1;
        assert!(frames < 2_000, "the stream never reported the gap");
    }
}

// ---- Redis and the real router ---------------------------------------------------------------

fn redis_url() -> String {
    std::env::var("BUZZ_TEST_REDIS_URL").unwrap_or_else(|_| "redis://127.0.0.1:6379".to_owned())
}

fn redis_pool() -> deadpool_redis::Pool {
    deadpool_redis::Config::from_url(redis_url())
        .create_pool(Some(deadpool_redis::Runtime::Tokio1))
        .expect("redis pool")
}

mod redis_tests {
    use std::time::Instant;

    use super::*;

    /// Publish reaches an open stream in under a second, and with two relay machines (two hubs,
    /// two Redis connections) both deliver. A different business's event reaches neither.
    #[tokio::test]
    #[ignore = "requires Redis"]
    async fn sse_delivers_within_1s() {
        let business = Uuid::new_v4();
        let other = Uuid::new_v4();
        let identity = Arc::new(FakeIdentity::default());
        identity.add("s", business);
        let redis = redis_pool();

        // Two machines: separate hubs, separate listeners, the same Redis.
        let machines: Vec<Router> = (0..2)
            .map(|_| {
                sse::router(SseState::new(
                    Arc::clone(&identity) as Arc<dyn PortalIdentity>,
                    Some(redis_url()),
                ))
            })
            .collect();
        let mut streams = Vec::new();
        for machine in &machines {
            let response = machine
                .clone()
                .oneshot(events_request(Some("s"), None))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let mut stream = response.into_body().into_data_stream();
            next_chunk(&mut stream).await.expect("the opening frame");
            streams.push(stream);
        }

        // Wait until both listeners are subscribed: a publish reports how many clients got it.
        let mut ready = false;
        for _ in 0..100 {
            let receivers = portal_events::publish(&redis, other, "warmup", &serde_json::json!({}))
                .await
                .expect("publish");
            if receivers >= 2 {
                ready = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(ready, "both listeners should be subscribed");

        let started = Instant::now();
        portal_events::publish(
            &redis,
            business,
            "message.new",
            &serde_json::json!({"thread": 7}),
        )
        .await
        .expect("publish");
        for (i, stream) in streams.iter_mut().enumerate() {
            let frame = tokio::time::timeout(Duration::from_secs(1), next_chunk(stream))
                .await
                .unwrap_or_else(|_| panic!("machine {i} did not deliver within 1 second"))
                .expect("open stream");
            assert!(
                frame.contains("event: message.new"),
                "machine {i}: {frame:?}"
            );
            assert!(frame.contains(r#"{"thread":7}"#), "machine {i}: {frame:?}");
            assert!(
                !frame.contains("warmup"),
                "machine {i} got another business's event: {frame:?}"
            );
        }
        let took = started.elapsed();
        assert!(took < Duration::from_secs(1), "took {took:?}");
    }

    /// The publish helper refuses names and sizes that would break the stream.
    #[tokio::test]
    #[ignore = "requires Redis"]
    async fn publish_refuses_bad_kinds_and_huge_payloads() {
        let redis = redis_pool();
        let id = Uuid::new_v4();
        for bad in ["", "Has Space", "line\nbreak", &"x".repeat(41)] {
            let err = portal_events::publish(&redis, id, bad, &serde_json::json!({}))
                .await
                .unwrap_err();
            assert!(
                matches!(err, portal_events::PublishError::BadKind(_)),
                "{bad:?}"
            );
        }
        let big = serde_json::json!({"x": "y".repeat(sse::MAX_PAYLOAD_BYTES)});
        let err = portal_events::publish(&redis, id, "ok", &big)
            .await
            .unwrap_err();
        assert!(matches!(err, portal_events::PublishError::TooLarge(_)));
    }

    /// The one test here that also needs Postgres sits in `postgres_tests`, the module name the
    /// Postgres CI lane selects by.
    mod postgres_tests {
        use super::*;

        /// The real relay router, with the portal host on: the admin API and the hook are 404 on the
        /// portal host and answer as before on the API host; the headers are on every portal answer.
        #[tokio::test]
        #[ignore = "requires Postgres and Redis"]
        async fn the_real_router_hides_the_admin_api_on_the_portal_host() {
            use crate::ss::test_support::TestDb;

            let dir = portal_dir();
            let db = TestDb::new().await;
            let mut state =
                crate::state::tests::test_state_with_database_pool(db.app.clone()).await;
            {
                let state = Arc::get_mut(&mut state).expect("the test state is not shared yet");
                let config = Arc::make_mut(&mut state.config);
                config.ss = ss_config(dir.path());
                state.redis_pool = redis_pool();
            }
            let router = crate::router::build_router(state);

            for path in [
                "/api/ss/me",
                "/api/ss/admins",
                "/api/ss/settings/computers.takeover_minutes",
            ] {
                let on_portal = send(&router, Method::GET, PORTAL, path).await;
                assert_eq!(
                    on_portal.status(),
                    StatusCode::NOT_FOUND,
                    "{path} on the portal host"
                );
                assert_eq!(
                    header_of(&on_portal, header::CONTENT_SECURITY_POLICY),
                    EXPECTED_CSP
                );
            }
            for (method, path) in [
                (Method::POST, "/hooks/payfast/ss"),
                (Method::POST, "/hooks/anything"),
                (Method::POST, "/events"),
                (Method::POST, "/query"),
            ] {
                let on_portal = send(&router, method.clone(), PORTAL, path).await;
                assert_eq!(on_portal.status(), StatusCode::NOT_FOUND, "{method} {path}");
            }
            // The same admin route on another host is the real route: it asks for a sign-in.
            let on_api = send(&router, Method::GET, API, "/api/ss/admins").await;
            assert_eq!(on_api.status(), StatusCode::UNAUTHORIZED);
            // The app shell and assets come from the folder.
            let shell = send(&router, Method::GET, PORTAL, "/p/abc").await;
            assert_eq!(shell.status(), StatusCode::OK);
            assert_eq!(header_of(&shell, header::CACHE_CONTROL), "no-store");
            // The events route is on the portal host and refuses a request with no session.
            let events = router
                .clone()
                .oneshot(events_request(None, None))
                .await
                .unwrap();
            assert_eq!(events.status(), StatusCode::UNAUTHORIZED);
        }
    }
}
