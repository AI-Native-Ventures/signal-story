//! P2-T33: the logo proxy against a local mock upstream. No real Logo.dev, no real token.

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use buzz_core::ss::roles::Role;
use serde_json::Value;
use tower::ServiceExt;
use uuid::Uuid;
use zeroize::Zeroizing;

use super::connections::probe::mock::{self, Answer, Mock};
use super::logo::{
    valid_domain, LogoState, TokenSource, CACHE_CONTROL, MAX_LOGO_BYTES, REQUESTS_PER_MINUTE,
};
use super::permission::CurrentAdmin;

const TOKEN: &str = "pk_logo_proxy_secret_0123456789";

struct Token(Option<&'static str>);

#[async_trait]
impl TokenSource for Token {
    async fn token(&self) -> Option<Zeroizing<String>> {
        self.0.map(|t| Zeroizing::new(t.to_owned()))
    }
}

fn admin(id: u128) -> CurrentAdmin {
    CurrentAdmin {
        id: Uuid::from_u128(id),
        role: Role::Everything,
        device_pubkey: "ab".repeat(32),
    }
}

struct Proxy {
    router: Router,
    mock: Mock,
}

async fn proxy_with(token: Option<&'static str>, timeout: Option<Duration>) -> Proxy {
    let (base, mock) = mock::start().await;
    let mut state = LogoState::new(Some(base), Arc::new(Token(token)));
    if let Some(timeout) = timeout {
        state = state.with_timeout(timeout);
    }
    let router = super::logo::router(Arc::new(state));
    Proxy { router, mock }
}

async fn proxy() -> Proxy {
    proxy_with(Some(TOKEN), None).await
}

struct Reply {
    status: StatusCode,
    headers: axum::http::HeaderMap,
    body: Vec<u8>,
}

impl Reply {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    fn code(&self) -> String {
        serde_json::from_slice::<Value>(&self.body)
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_owned))
            .unwrap_or_default()
    }
}

impl Proxy {
    async fn get_as(&self, who: Option<CurrentAdmin>, query: &str) -> Reply {
        let mut request = Request::builder()
            .uri(format!("/api/ss/logo{query}"))
            .body(Body::empty())
            .expect("request");
        if let Some(who) = who {
            request.extensions_mut().insert(who);
        }
        let response = self
            .router
            .clone()
            .oneshot(request)
            .await
            .expect("an answer");
        let status = response.status();
        let headers = response.headers().clone();
        let body = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("body")
            .to_vec();
        Reply {
            status,
            headers,
            body,
        }
    }

    async fn get(&self, domain: &str) -> Reply {
        let encoded: String = url::form_urlencoded::byte_serialize(domain.as_bytes()).collect();
        self.get_as(Some(admin(1)), &format!("?domain={encoded}"))
            .await
    }
}

fn png() -> Answer {
    Answer::image("image/png", "PNG-BYTES")
}

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Sink {
    type Writer = Sink;
    fn make_writer(&'a self) -> Sink {
        self.clone()
    }
}

/// Guard: an address, a host name with no dot, a port, a path, a user name: none reaches Logo.dev.
#[tokio::test]
async fn bad_domains_refused() {
    let p = proxy().await;
    for bad in [
        "127.0.0.1",
        "localhost",
        "10.0.0.1",
        "[::1]",
        "a.b/../c",
        "x.co.za@evil.example",
        "evil.example:8080",
    ] {
        let reply = p.get(bad).await;
        assert_eq!(reply.status, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        assert_eq!(reply.code(), "bad_domain", "{bad}");
    }
    // Nothing at all, and an empty value, are the same refusal.
    let none = p.get_as(Some(admin(1)), "").await;
    assert_eq!(none.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(none.code(), "bad_domain");
    assert_eq!(p.get("").await.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        p.mock.requests().is_empty(),
        "the upstream saw {:?}",
        p.mock
            .requests()
            .iter()
            .map(|r| r.uri.clone())
            .collect::<Vec<_>>()
    );
}

#[test]
fn the_domain_rule_matches_the_pattern() {
    for good in [
        "example.co.za",
        "a-b.example.com",
        "x1.y2.z3.example",
        "EXAMPLE.CO.ZA",
        "a.b",
    ] {
        assert_eq!(
            valid_domain(good),
            Some(good.to_ascii_lowercase()),
            "{good}"
        );
    }
    let too_long = format!("{}.com", "a".repeat(250));
    let label_64 = format!("{}.com", "a".repeat(64));
    for bad in [
        "",
        "example",
        ".example.com",
        "example..com",
        "example.com.",
        "-a.example.com",
        "a-.example.com",
        "a_b.example.com",
        "exa mple.com",
        "example.com/x",
        "example.com?x=1",
        "example.com#x",
        "user@example.com",
        "example.com:80",
        "127.0.0.1",
        "1.2.3.4",
        "0x7f.0.0.1",
        "[::1]",
        "münchen.de",
        too_long.as_str(),
        label_64.as_str(),
    ] {
        // 0x7f.0.0.1 has a letter in its first label only; its last part is numeric.
        assert_eq!(valid_domain(bad), None, "{bad:?}");
    }
    // 253 characters is the longest allowed.
    let longest = format!(
        "{}.{}.{}.{}",
        "a".repeat(63),
        "b".repeat(63),
        "c".repeat(63),
        "d".repeat(61)
    );
    assert_eq!(longest.len(), 253);
    assert!(valid_domain(&longest).is_some());
    assert!(valid_domain(&format!("{longest}x")).is_none());
}

/// Guard: the token goes to Logo.dev in the URL it is given, and nowhere else: not in a response
/// header, a body, an error, or a log line.
#[tokio::test]
async fn token_never_leaves() {
    let sink = Sink::default();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_max_level(tracing::Level::TRACE)
        .with_writer(sink.clone())
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);

    let p = proxy().await;
    p.mock.on("GET /example.co.za", png());
    p.mock.on(
        "GET /broken.co.za",
        Answer::json(500, serde_json::json!({})),
    );
    p.mock
        .on("GET /svg.co.za", Answer::image("image/svg+xml", "<svg/>"));
    let ok = p.get("example.co.za").await;
    let broken = p.get("broken.co.za").await;
    let svg = p.get("svg.co.za").await;
    let missing = p.get("missing.co.za").await;
    drop(guard);

    assert_eq!(ok.status, StatusCode::OK);
    assert_eq!(broken.status, StatusCode::BAD_GATEWAY);
    assert_eq!(svg.status, StatusCode::BAD_GATEWAY);
    assert_eq!(missing.status, StatusCode::NOT_FOUND);

    let seen = p.mock.requests();
    assert!(!seen.is_empty());
    assert!(
        seen[0].uri.contains(&format!("token={TOKEN}")),
        "the upstream URL carries the token: {}",
        seen[0].uri
    );
    for reply in [&ok, &broken, &svg, &missing] {
        assert!(!reply.text().contains(TOKEN));
        for (name, value) in &reply.headers {
            assert!(
                !value.to_str().unwrap_or_default().contains(TOKEN),
                "header {name}"
            );
            assert!(!name.as_str().contains("token"));
        }
    }
    let logs = String::from_utf8_lossy(&sink.0.lock().unwrap()).into_owned();
    // The capture must have caught something, or "no token in the logs" proves nothing: the failed
    // fetches above each log a line (with their domain and status, never the URL).
    assert!(
        logs.contains("logo service did not give a logo") && logs.contains("broken.co.za"),
        "the log capture is empty or missed the fetch warnings: {logs}"
    );
    assert!(!logs.contains(TOKEN), "a log line has the token: {logs}");
    assert!(
        !logs.contains("token="),
        "a log line has the upstream query: {logs}"
    );
}

/// Guard: a second request for a domain is answered from memory.
#[tokio::test]
async fn second_request_is_cached() {
    let p = proxy().await;
    p.mock.on("GET /example.co.za", png());
    let first = p.get("example.co.za").await;
    let second = p.get("EXAMPLE.co.za").await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(first.body, second.body);
    assert_eq!(p.mock.requests().len(), 1, "the upstream hit count stays 1");
    for reply in [&first, &second] {
        assert_eq!(reply.headers[header::CACHE_CONTROL], CACHE_CONTROL);
        assert_eq!(
            reply.headers[header::CACHE_CONTROL],
            "private, max-age=86400"
        );
        assert_eq!(reply.headers[header::CONTENT_TYPE], "image/png");
        assert_eq!(reply.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }
    // A missing logo is remembered too (for a shorter time), so a list of unknown sites asks once each.
    p.get("nothing.co.za").await;
    p.get("nothing.co.za").await;
    assert_eq!(p.mock.requests().len(), 2);
    // A failure is not remembered: the next request asks again.
    p.mock
        .on("GET /flaky.co.za", Answer::json(503, serde_json::json!({})));
    assert_eq!(p.get("flaky.co.za").await.status, StatusCode::BAD_GATEWAY);
    p.mock.on("GET /flaky.co.za", png());
    assert_eq!(p.get("flaky.co.za").await.status, StatusCode::OK);
}

/// Guard: only a signed-in admin gets a logo, and each has 120 requests a minute of their own.
#[tokio::test]
async fn only_a_signed_in_admin_and_120_a_minute() {
    let p = proxy().await;
    p.mock.on("GET /example.co.za", png());
    let anonymous = p.get_as(None, "?domain=example.co.za").await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    assert!(p.mock.requests().is_empty());

    for n in 0..REQUESTS_PER_MINUTE {
        let reply = p.get_as(Some(admin(1)), "?domain=example.co.za").await;
        assert_eq!(reply.status, StatusCode::OK, "request {n}");
    }
    let over = p.get_as(Some(admin(1)), "?domain=example.co.za").await;
    assert_eq!(over.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(over.code(), "slow_down");
    // Another admin still has their own allowance.
    let other = p.get_as(Some(admin(2)), "?domain=example.co.za").await;
    assert_eq!(other.status, StatusCode::OK);
    // Refused domains count too: they are requests.
    for _ in 0..REQUESTS_PER_MINUTE {
        p.get_as(Some(admin(3)), "?domain=127.0.0.1").await;
    }
    let spent = p.get_as(Some(admin(3)), "?domain=example.co.za").await;
    assert_eq!(spent.status, StatusCode::TOO_MANY_REQUESTS);
}

/// Guard: what Logo.dev sends back is checked before it is kept or returned.
#[tokio::test]
async fn upstream_answers_are_checked() {
    let p = proxy().await;
    p.mock.on(
        "GET /svg.co.za",
        Answer::image("image/svg+xml", "<svg onload=x/>"),
    );
    p.mock.on(
        "GET /html.co.za",
        Answer::image("text/html", "<script>x</script>"),
    );
    p.mock
        .on("GET /empty.co.za", Answer::image("image/png", ""));
    p.mock.on(
        "GET /huge.co.za",
        Answer::image("image/png", &"x".repeat(MAX_LOGO_BYTES + 1)),
    );
    p.mock.on(
        "GET /jpeg.co.za",
        Answer::image("image/jpeg; charset=binary", "JPEG"),
    );
    for domain in ["svg.co.za", "html.co.za", "empty.co.za", "huge.co.za"] {
        let reply = p.get(domain).await;
        assert_eq!(reply.status, StatusCode::BAD_GATEWAY, "{domain}");
        assert_eq!(reply.code(), "logo_unavailable", "{domain}");
    }
    let jpeg = p.get("jpeg.co.za").await;
    assert_eq!(jpeg.status, StatusCode::OK);
    assert_eq!(jpeg.headers[header::CONTENT_TYPE], "image/jpeg");
}

#[tokio::test]
async fn no_token_a_slow_upstream_and_a_redirect_are_all_a_clean_502() {
    // Logo.dev not connected: nothing is asked.
    let none = proxy_with(None, None).await;
    none.mock.on("GET /example.co.za", png());
    let reply = none.get("example.co.za").await;
    assert_eq!(reply.status, StatusCode::BAD_GATEWAY);
    assert!(none.mock.requests().is_empty());

    // No answer in time.
    let slow = proxy_with(Some(TOKEN), Some(Duration::from_millis(200))).await;
    slow.mock.on("GET /example.co.za", Answer::hang());
    let started = std::time::Instant::now();
    assert_eq!(
        slow.get("example.co.za").await.status,
        StatusCode::BAD_GATEWAY
    );
    assert!(started.elapsed() < Duration::from_secs(5));

    // A redirect is not followed, so the token is never replayed to another host.
    let first = proxy().await;
    let (other, other_mock) = mock::start().await;
    first.mock.on(
        "GET /example.co.za",
        Answer::redirect(&format!("{other}/example.co.za")),
    );
    other_mock.on("GET /example.co.za", png());
    assert_eq!(
        first.get("example.co.za").await.status,
        StatusCode::BAD_GATEWAY
    );
    assert!(other_mock.requests().is_empty());
}

/// Guard: Logo.dev is asked with `fallback=404`, so an unknown domain is a 404 (kept as "no logo")
/// and never a generated placeholder that would be cached as if it were the real logo.
#[tokio::test]
async fn the_upstream_request_asks_for_a_404_when_there_is_no_logo() {
    let p = proxy().await;
    p.mock.on("GET /example.co.za", png());
    p.get("example.co.za").await;
    let seen = p.mock.requests();
    assert_eq!(seen.len(), 1);
    assert!(
        seen[0].uri.contains("fallback=404"),
        "the upstream URL has no fallback=404: {}",
        seen[0].uri.replace(TOKEN, "TOKEN")
    );
}

/// Guard: twenty requests for the same new domain at once reach Logo.dev once, and all twenty get
/// the picture. Without the single flight all twenty would fetch before the first one filled the
/// cache. A different domain is not held up behind it.
#[tokio::test]
async fn concurrent_requests_for_one_domain_share_one_fetch() {
    let p = Arc::new(proxy().await);
    p.mock
        .on("GET /busy.co.za", png().after(Duration::from_millis(300)));
    p.mock.on("GET /other.co.za", png());
    let mut tasks = Vec::new();
    for _ in 0..20 {
        let p = Arc::clone(&p);
        tasks.push(tokio::spawn(async move { p.get("busy.co.za").await }));
    }
    let other = p.get("other.co.za").await;
    assert_eq!(other.status, StatusCode::OK);
    for task in tasks {
        let reply = task.await.expect("task");
        assert_eq!(reply.status, StatusCode::OK);
        assert_eq!(reply.body, b"PNG-BYTES");
    }
    let busy: Vec<_> = p
        .mock
        .requests()
        .into_iter()
        .filter(|r| r.uri.starts_with("/busy.co.za"))
        .collect();
    assert_eq!(busy.len(), 1, "one upstream call for twenty requests");
}

/// A failed shared fetch reaches the requests that were waiting on it, and is not remembered.
#[tokio::test]
async fn a_failed_shared_fetch_is_not_remembered() {
    let p = Arc::new(proxy().await);
    p.mock.on(
        "GET /down.co.za",
        Answer::json(503, serde_json::json!({})).after(Duration::from_millis(200)),
    );
    let mut tasks = Vec::new();
    for _ in 0..5 {
        let p = Arc::clone(&p);
        tasks.push(tokio::spawn(async move { p.get("down.co.za").await }));
    }
    for task in tasks {
        assert_eq!(task.await.expect("task").status, StatusCode::BAD_GATEWAY);
    }
    assert_eq!(p.mock.requests().len(), 1);
    p.mock.on("GET /down.co.za", png());
    assert_eq!(p.get("down.co.za").await.status, StatusCode::OK);
}
