//! The Cloudflare check: the token is active and the zone is there.
//!
//! * `GET /user/tokens/verify`: `result.status` must be `active`, else `token_inactive`.
//! * `GET /zones?name={zone}`: exactly one zone must come back, else `zone_not_found`.
//!
//! The zone is the connection's saved config, `{"zone": "example.test"}`. The token is sent as a
//! bearer header only. No redirect is followed.
//!
//! Failure codes: `token_inactive`, `zone_not_found`, `unreachable`, `base_url_invalid`.
//!
//! Cost shape: two requests per check and no database work.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

use super::probe::{self, Reply};
use super::{CheckResult, ConnectionKind, HealthCheck};

/// Cloudflare's API.
pub const DEFAULT_BASE: &str = "https://api.cloudflare.com/client/v4";
/// The variable that points the check somewhere else (tests).
pub const BASE_VAR: &str = "SS_CLOUDFLARE_API_BASE";

/// Checks the Cloudflare account.
pub struct CloudflareCheck {
    base: Option<String>,
    timeout: Duration,
}

impl CloudflareCheck {
    /// A check against `base` (already cleaned by [`probe::valid_base`]).
    pub fn with_base(base: &str) -> Self {
        Self {
            base: probe::valid_base(base),
            timeout: probe::REQUEST_TIMEOUT,
        }
    }

    /// The deployed check: the real API unless `SS_CLOUDFLARE_API_BASE` says otherwise.
    pub fn from_env() -> Arc<dyn HealthCheck> {
        Arc::new(Self {
            base: probe::base_from_env(BASE_VAR, DEFAULT_BASE),
            timeout: probe::REQUEST_TIMEOUT,
        })
    }

    #[cfg(test)]
    fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

fn failed(code: &str) -> CheckResult {
    CheckResult::Failed {
        code: code.to_owned(),
    }
}

#[async_trait]
impl HealthCheck for CloudflareCheck {
    fn kind(&self) -> ConnectionKind {
        ConnectionKind::Cloudflare
    }

    async fn check(&self, secret: Option<&str>, config: &Value) -> CheckResult {
        let Some(base) = &self.base else {
            return failed("base_url_invalid");
        };
        let Some(token) = secret else {
            return failed("token_inactive");
        };
        let Some(client) = probe::client(self.timeout) else {
            return failed("unreachable");
        };

        // 1. Is the token active?
        let verify = probe::send(
            client
                .get(format!("{base}/user/tokens/verify"))
                .bearer_auth(token),
        )
        .await;
        match &verify {
            Reply::Unreachable => return failed("unreachable"),
            Reply::Answered { status, body } => {
                if probe::is_outage(*status) {
                    return failed("unreachable");
                }
                let active = *status == 200
                    && body.pointer("/result/status").and_then(Value::as_str) == Some("active");
                if !active {
                    return failed("token_inactive");
                }
            }
        }

        // 2. Is the zone there, exactly once?
        let zone = config
            .get("zone")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or_default();
        if !probe::is_plain_name(zone, 253) {
            return failed("zone_not_found");
        }
        let Ok(mut url) = url::Url::parse(&format!("{base}/zones")) else {
            return failed("base_url_invalid");
        };
        url.query_pairs_mut().append_pair("name", zone);
        match probe::send(client.get(url).bearer_auth(token)).await {
            Reply::Unreachable => failed("unreachable"),
            Reply::Answered { status, body } => {
                if probe::is_outage(status) {
                    return failed("unreachable");
                }
                if status == 401 || status == 403 {
                    return failed("token_inactive");
                }
                let found = body
                    .get("result")
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0);
                if status == 200 && found == 1 {
                    CheckResult::Ok {
                        detail: json!({"zone": zone}),
                    }
                } else {
                    failed("zone_not_found")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::probe::mock::{self, Answer};
    use super::*;

    const TOKEN: &str = "cf_token_0123456789abcdef";

    fn active() -> Answer {
        Answer::json(
            200,
            json!({"success": true, "result": {"id": "t1", "status": "active"}}),
        )
    }

    fn one_zone() -> Answer {
        Answer::json(
            200,
            json!({"success": true, "result": [{"id": "z1", "name": "example.test"}]}),
        )
    }

    async fn run(mock_setup: impl FnOnce(&mock::Mock)) -> (CheckResult, mock::Mock) {
        let (base, mock) = mock::start().await;
        mock_setup(&mock);
        let check = CloudflareCheck::with_base(&base);
        let result = check
            .check(Some(TOKEN), &json!({"zone": "example.test"}))
            .await;
        (result, mock)
    }

    #[tokio::test]
    async fn an_active_token_and_one_zone_is_healthy() {
        let (result, mock) = run(|m| {
            m.on("GET /user/tokens/verify", active());
            m.on("GET /zones", one_zone());
        })
        .await;
        assert_eq!(
            result,
            CheckResult::Ok {
                detail: json!({"zone": "example.test"})
            }
        );
        let seen = mock.requests();
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].uri, "/zones?name=example.test");
        assert_eq!(
            seen[0].headers.get("authorization").map(String::as_str),
            Some("Bearer cf_token_0123456789abcdef")
        );
    }

    #[tokio::test]
    async fn an_inactive_or_refused_token_is_token_inactive() {
        for answer in [
            Answer::json(200, json!({"result": {"status": "disabled"}})),
            Answer::json(200, json!({"result": {"status": "expired"}})),
            Answer::json(401, json!({"success": false})),
            Answer::json(403, json!({"success": false})),
        ] {
            let (result, mock) = run(|m| {
                m.on("GET /user/tokens/verify", answer);
                m.on("GET /zones", one_zone());
            })
            .await;
            assert_eq!(result, failed("token_inactive"));
            assert_eq!(mock.count("GET"), 1, "the zone is not asked about");
        }
    }

    #[tokio::test]
    async fn no_zone_or_two_zones_is_zone_not_found() {
        for zones in [json!([]), json!([{"id": "a"}, {"id": "b"}])] {
            let (result, _) = run(|m| {
                m.on("GET /user/tokens/verify", active());
                m.on("GET /zones", Answer::json(200, json!({"result": zones})));
            })
            .await;
            assert_eq!(result, failed("zone_not_found"));
        }
    }

    #[tokio::test]
    async fn a_missing_or_odd_zone_is_zone_not_found_without_asking() {
        let (base, mock) = mock::start().await;
        mock.on("GET /user/tokens/verify", active());
        let check = CloudflareCheck::with_base(&base);
        for config in [
            json!({}),
            json!({"zone": ""}),
            json!({"zone": "a/b"}),
            json!({"zone": "x.test&name=y"}),
        ] {
            let result = check.check(Some(TOKEN), &config).await;
            assert_eq!(result, failed("zone_not_found"), "{config}");
        }
        // The request line carries the query (`/zones?name=...`), so match the path by prefix: an exact
        // comparison with "/zones" is true of every request and proves nothing.
        assert!(
            mock.requests().iter().all(|r| !r.uri.starts_with("/zones")),
            "a zone name that is not plain was sent to Cloudflare"
        );
        // Only the token verification went out, once per attempt.
        assert_eq!(mock.requests().len(), 4);
    }

    #[tokio::test]
    async fn a_provider_outage_is_unreachable() {
        let (result, _) = run(|m| {
            m.on("GET /user/tokens/verify", Answer::json(503, json!({})));
        })
        .await;
        assert_eq!(result, failed("unreachable"));
    }

    #[tokio::test]
    async fn ten_seconds_without_an_answer_is_unreachable() {
        let (base, mock) = mock::start().await;
        mock.on("GET /user/tokens/verify", Answer::hang());
        let check = CloudflareCheck::with_base(&base).with_timeout(Duration::from_millis(200));
        let started = std::time::Instant::now();
        let result = check
            .check(Some(TOKEN), &json!({"zone": "example.test"}))
            .await;
        assert_eq!(result, failed("unreachable"));
        assert!(started.elapsed() < Duration::from_secs(5));
        let real = CloudflareCheck::with_base(&base);
        assert_eq!(real.timeout, Duration::from_secs(10));
    }

    #[tokio::test]
    async fn a_refused_connection_is_unreachable() {
        let check = CloudflareCheck::with_base("http://127.0.0.1:1");
        let result = check
            .check(Some(TOKEN), &json!({"zone": "example.test"}))
            .await;
        assert_eq!(result, failed("unreachable"));
    }

    #[tokio::test]
    async fn the_token_is_never_in_a_url_or_a_body() {
        let (_, mock) = run(|m| {
            m.on("GET /user/tokens/verify", active());
            m.on("GET /zones", one_zone());
        })
        .await;
        for request in mock.requests() {
            assert!(!request.uri.contains(TOKEN), "{}", request.uri);
            assert!(!request.body.contains(TOKEN));
        }
    }

    #[tokio::test]
    async fn a_redirect_is_not_followed() {
        let (base, mock) = mock::start().await;
        let (other, other_mock) = mock::start().await;
        // The first host answers 302 to the second: the second must see nothing.
        mock.on(
            "GET /user/tokens/verify",
            Answer::redirect(&format!("{other}/user/tokens/verify")),
        );
        other_mock.on("GET /user/tokens/verify", active());
        let check = CloudflareCheck::with_base(&base);
        let result = check
            .check(Some(TOKEN), &json!({"zone": "example.test"}))
            .await;
        assert_eq!(result, failed("token_inactive"));
        assert!(other_mock.requests().is_empty());
    }

    #[tokio::test]
    async fn a_bad_base_makes_no_request_and_fails_closed() {
        let check = CloudflareCheck::with_base("http://api.example.test");
        let result = check
            .check(Some(TOKEN), &json!({"zone": "example.test"}))
            .await;
        assert_eq!(result, failed("base_url_invalid"));
    }

    #[test]
    fn it_checks_the_cloudflare_kind() {
        assert_eq!(
            CloudflareCheck::with_base("https://x.example.test").kind(),
            ConnectionKind::Cloudflare
        );
    }
}
