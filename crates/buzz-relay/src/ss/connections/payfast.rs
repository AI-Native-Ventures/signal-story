//! The PayFast check: a signed `GET /ping?testing=true` answers 200.
//!
//! PayFast is the account Colony already uses, so there is no key to type: the merchant id and
//! passphrase are Colony's (`PAYFAST_MERCHANT_ID`, `PAYFAST_PASSPHRASE`). The request carries the
//! headers `merchant-id`, `version: v1`, `timestamp` and `signature`, signed by the same code
//! Colony signs its recurring API calls with ([`crate::payfast::signed_api_headers`]).
//!
//! # Canary
//!
//! On canary the check always asks with `testing=true`, and a live merchant is refused: when
//! `SS_ENV=canary` and Colony is not in sandbox mode the check fails with `live_merchant_on_canary`
//! and makes no request at all, so canary never touches a live PayFast account.
//!
//! Failure codes: `signature_rejected`, `unreachable`, `live_merchant_on_canary`,
//! `not_configured` (no merchant id or passphrase), `base_url_invalid`.
//!
//! Cost shape: one request per check and no database work.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use zeroize::Zeroizing;

use super::probe::{self, Reply};
use super::{CheckResult, ConnectionKind, HealthCheck};
use crate::config::SsEnv;

/// PayFast's API.
pub const DEFAULT_BASE: &str = "https://api.payfast.co.za";
/// The variable that points the check somewhere else (tests).
pub const BASE_VAR: &str = "SS_PAYFAST_API_BASE";

/// Where "now" comes from (a test fixes it).
pub type NowFn = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

/// The merchant the check signs for.
pub struct Merchant {
    /// The merchant id.
    pub id: String,
    /// The passphrase bound into every signature.
    pub passphrase: Zeroizing<String>,
    /// Colony's sandbox switch (`COLONY_PAYMENTS_SANDBOX`).
    pub sandbox: bool,
}

/// Checks the PayFast account.
pub struct PayfastCheck {
    base: Option<String>,
    timeout: Duration,
    env: SsEnv,
    merchant: Option<Merchant>,
    now: NowFn,
}

impl PayfastCheck {
    /// A check against `base` for `merchant` in deployment `env`.
    pub fn new(base: &str, env: SsEnv, merchant: Option<Merchant>, now: NowFn) -> Self {
        Self {
            base: probe::valid_base(base),
            timeout: probe::REQUEST_TIMEOUT,
            env,
            merchant,
            now,
        }
    }

    /// The deployed check, signing for Colony's configured merchant.
    pub fn from_state(state: &crate::state::AppState) -> Arc<dyn HealthCheck> {
        let payments = &state.config.payments;
        let merchant = match (
            payments.payfast_merchant_id(),
            payments.payfast_passphrase(),
        ) {
            (Some(id), Some(passphrase)) => Some(Merchant {
                id: id.to_owned(),
                passphrase: Zeroizing::new(passphrase.to_owned()),
                sandbox: payments.payfast_sandbox(),
            }),
            _ => None,
        };
        Arc::new(Self {
            base: probe::base_from_env(BASE_VAR, DEFAULT_BASE),
            timeout: probe::REQUEST_TIMEOUT,
            env: state.config.ss.env,
            merchant,
            now: Arc::new(Utc::now),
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
impl HealthCheck for PayfastCheck {
    fn kind(&self) -> ConnectionKind {
        ConnectionKind::Payfast
    }

    async fn check(&self, _secret: Option<&str>, _config: &Value) -> CheckResult {
        let Some(merchant) = &self.merchant else {
            return failed("not_configured");
        };
        // Canary never touches a live merchant, and never asks without `testing=true`.
        if self.env == SsEnv::Canary && !merchant.sandbox {
            return failed("live_merchant_on_canary");
        }
        let testing = merchant.sandbox || self.env == SsEnv::Canary;
        let Some(base) = &self.base else {
            return failed("base_url_invalid");
        };
        let Some(client) = probe::client(self.timeout) else {
            return failed("unreachable");
        };
        let (timestamp, signature) =
            crate::payfast::signed_api_headers(&merchant.id, &merchant.passphrase, (self.now)());
        let url = if testing {
            format!("{base}/ping?testing=true")
        } else {
            format!("{base}/ping")
        };
        let reply = probe::send(
            client
                .get(url)
                .header("merchant-id", merchant.id.as_str())
                .header("version", "v1")
                .header("timestamp", timestamp)
                .header("signature", signature),
        )
        .await;
        match reply {
            Reply::Unreachable => failed("unreachable"),
            Reply::Answered { status, .. } => match status {
                200 => CheckResult::Ok {
                    detail: json!({"mode": if testing { "sandbox" } else { "live" }}),
                },
                s if probe::is_outage(s) => failed("unreachable"),
                _ => failed("signature_rejected"),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;

    use super::super::probe::mock::{self, Answer};
    use super::*;

    const PASSPHRASE: &str = "pf-passphrase-0123";

    fn merchant(sandbox: bool) -> Merchant {
        Merchant {
            id: "10000100".to_owned(),
            passphrase: Zeroizing::new(PASSPHRASE.to_owned()),
            sandbox,
        }
    }

    fn fixed_now() -> NowFn {
        Arc::new(|| Utc.with_ymd_and_hms(2026, 12, 10, 12, 32, 5).unwrap())
    }

    fn check(base: &str, env: SsEnv, sandbox: bool) -> PayfastCheck {
        PayfastCheck::new(base, env, Some(merchant(sandbox)), fixed_now())
    }

    #[tokio::test]
    async fn a_signed_ping_that_answers_200_is_healthy() {
        let (base, mock) = mock::start().await;
        mock.on("GET /ping", Answer::json(200, json!("PayFast API")));
        let result = check(&base, SsEnv::Dev, true).check(None, &json!({})).await;
        assert_eq!(
            result,
            CheckResult::Ok {
                detail: json!({"mode": "sandbox"})
            }
        );
        let seen = mock.requests();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].uri, "/ping?testing=true");
        assert_eq!(seen[0].method, "GET");
        let h = &seen[0].headers;
        assert_eq!(h.get("merchant-id").map(String::as_str), Some("10000100"));
        assert_eq!(h.get("version").map(String::as_str), Some("v1"));
        assert_eq!(
            h.get("timestamp").map(String::as_str),
            Some("2026-12-10T12:32:05+00:00")
        );
        // The signature is the one Colony's own signing code makes for these headers.
        let (_, expected) = crate::payfast::signed_api_headers(
            "10000100",
            PASSPHRASE,
            Utc.with_ymd_and_hms(2026, 12, 10, 12, 32, 5).unwrap(),
        );
        assert_eq!(h.get("signature"), Some(&expected));
        assert_eq!(expected.len(), 32);
    }

    #[tokio::test]
    async fn a_signature_that_changes_with_the_passphrase_or_time() {
        let at = Utc.with_ymd_and_hms(2026, 12, 10, 12, 32, 5).unwrap();
        let (_, a) = crate::payfast::signed_api_headers("10000100", "one", at);
        let (_, b) = crate::payfast::signed_api_headers("10000100", "two", at);
        let (_, c) = crate::payfast::signed_api_headers(
            "10000100",
            "one",
            at + chrono::Duration::seconds(1),
        );
        assert_ne!(a, b);
        assert_ne!(a, c);
    }

    #[tokio::test]
    async fn a_refused_signature_is_signature_rejected() {
        for status in [400, 401, 403] {
            let (base, mock) = mock::start().await;
            mock.on(
                "GET /ping",
                Answer::json(status, json!({"status": "failed"})),
            );
            let result = check(&base, SsEnv::Dev, true).check(None, &json!({})).await;
            assert_eq!(result, failed("signature_rejected"), "{status}");
        }
    }

    #[tokio::test]
    async fn an_outage_is_unreachable() {
        for status in [500, 503, 429] {
            let (base, mock) = mock::start().await;
            mock.on("GET /ping", Answer::json(status, json!({})));
            let result = check(&base, SsEnv::Dev, true).check(None, &json!({})).await;
            assert_eq!(result, failed("unreachable"), "{status}");
        }
    }

    #[tokio::test]
    async fn ten_seconds_without_an_answer_is_unreachable() {
        let (base, mock) = mock::start().await;
        mock.on("GET /ping", Answer::hang());
        let c = check(&base, SsEnv::Dev, true).with_timeout(Duration::from_millis(200));
        let started = std::time::Instant::now();
        assert_eq!(c.check(None, &json!({})).await, failed("unreachable"));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(
            check(&base, SsEnv::Dev, true).timeout,
            Duration::from_secs(10)
        );
    }

    #[tokio::test]
    async fn canary_refuses_a_live_merchant_and_makes_no_request() {
        let (base, mock) = mock::start().await;
        mock.on("GET /ping", Answer::json(200, json!({})));
        let result = check(&base, SsEnv::Canary, false)
            .check(None, &json!({}))
            .await;
        assert_eq!(result, failed("live_merchant_on_canary"));
        assert!(mock.requests().is_empty());
    }

    #[tokio::test]
    async fn canary_with_a_sandbox_merchant_always_asks_with_testing_true() {
        let (base, mock) = mock::start().await;
        mock.on("GET /ping", Answer::json(200, json!({})));
        let result = check(&base, SsEnv::Canary, true)
            .check(None, &json!({}))
            .await;
        assert!(matches!(result, CheckResult::Ok { .. }));
        assert_eq!(mock.requests()[0].uri, "/ping?testing=true");
    }

    #[tokio::test]
    async fn a_live_merchant_off_canary_asks_without_testing() {
        let (base, mock) = mock::start().await;
        mock.on("GET /ping", Answer::json(200, json!({})));
        let result = check(&base, SsEnv::Prod, false)
            .check(None, &json!({}))
            .await;
        assert_eq!(
            result,
            CheckResult::Ok {
                detail: json!({"mode": "live"})
            }
        );
        assert_eq!(mock.requests()[0].uri, "/ping");
    }

    #[tokio::test]
    async fn no_merchant_is_not_configured_and_asks_nothing() {
        let (base, mock) = mock::start().await;
        let c = PayfastCheck::new(&base, SsEnv::Dev, None, fixed_now());
        assert_eq!(c.check(None, &json!({})).await, failed("not_configured"));
        assert!(mock.requests().is_empty());
    }

    #[tokio::test]
    async fn the_passphrase_is_never_in_a_url_or_a_body() {
        let (base, mock) = mock::start().await;
        mock.on("GET /ping", Answer::json(200, json!({})));
        check(&base, SsEnv::Dev, true).check(None, &json!({})).await;
        for request in mock.requests() {
            assert!(!request.uri.contains(PASSPHRASE));
            assert!(!request.body.contains(PASSPHRASE));
            assert!(request.headers.values().all(|v| !v.contains(PASSPHRASE)));
        }
    }

    #[tokio::test]
    async fn a_bad_base_makes_no_request_and_fails_closed() {
        let c = check("http://api.example.test", SsEnv::Dev, true);
        assert_eq!(c.check(None, &json!({})).await, failed("base_url_invalid"));
    }
}
