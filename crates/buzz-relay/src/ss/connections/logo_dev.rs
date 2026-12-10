//! The Logo.dev check: the token fetches a logo (P2-T33).
//!
//! One small logo request for a fixed domain: `GET {base}/{domain}?token={token}&size=32&format=png&fallback=404`.
//! Logo.dev takes its publishable token in the query string, so unlike the other checks this call
//! carries the token in the URL it sends to Logo.dev. That URL is never logged, never returned and
//! never shown (the checks keep no request text), and the logo proxy ([`crate::ss::logo`]) is the only
//! way a screen gets a logo, so the token never reaches a browser.
//!
//! * 200: healthy.
//! * 401 or 403: `token_rejected`.
//! * An outage, a timeout, any other answer: `unreachable`.
//!
//! No redirect is followed. Cost shape: one request per check and no database work.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

use super::probe::{self, Reply};
use super::{CheckResult, ConnectionKind, HealthCheck};

/// The domain whose logo the check asks for. It is a fixed, well known one so a failure is the
/// token's or the service's, never the domain's.
pub const CHECK_DOMAIN: &str = "google.com";

/// Checks the Logo.dev token.
pub struct LogoDevCheck {
    base: Option<String>,
    timeout: Duration,
}

impl LogoDevCheck {
    /// A check against `base`.
    pub fn with_base(base: &str) -> Self {
        Self {
            base: probe::valid_base(base),
            timeout: probe::REQUEST_TIMEOUT,
        }
    }

    /// The deployed check: the real service unless `SS_LOGO_DEV_BASE` says otherwise.
    pub fn from_env() -> Arc<dyn HealthCheck> {
        Arc::new(Self {
            base: crate::ss::p2_config::logo_dev_base(),
            timeout: probe::REQUEST_TIMEOUT,
        })
    }

    /// A shorter wait, for the timeout test.
    #[cfg(test)]
    pub(crate) fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// The wait before a call counts as unanswered.
    #[cfg(test)]
    pub(crate) fn timeout(&self) -> Duration {
        self.timeout
    }
}

fn failed(code: &str) -> CheckResult {
    CheckResult::Failed {
        code: code.to_owned(),
    }
}

/// The Logo.dev address for `domain` with the token, at `size` pixels. `None` if `base` is not an
/// address. The token and the size are encoded, so nothing in them can change the path.
pub fn logo_url(base: &str, domain: &str, token: &str, size: u32) -> Option<url::Url> {
    let mut url = url::Url::parse(&format!("{base}/{domain}")).ok()?;
    url.query_pairs_mut()
        .append_pair("token", token)
        .append_pair("size", &size.to_string())
        .append_pair("format", "png")
        // An unknown domain answers 404 instead of a generated placeholder picture.
        .append_pair("fallback", "404");
    Some(url)
}

#[async_trait]
impl HealthCheck for LogoDevCheck {
    fn kind(&self) -> ConnectionKind {
        ConnectionKind::LogoDev
    }

    async fn check(&self, secret: Option<&str>, _config: &Value) -> CheckResult {
        let Some(base) = &self.base else {
            return failed("base_url_invalid");
        };
        let Some(token) = secret else {
            return failed("token_rejected");
        };
        let Some(url) = logo_url(base, CHECK_DOMAIN, token, 32) else {
            return failed("base_url_invalid");
        };
        let Some(client) = probe::client(self.timeout) else {
            return failed("unreachable");
        };
        match probe::send(client.get(url)).await {
            Reply::Unreachable => failed("unreachable"),
            Reply::Answered { status, .. } => match status {
                200 => CheckResult::Ok {
                    detail: json!({ "domain": CHECK_DOMAIN }),
                },
                401 | 403 => failed("token_rejected"),
                _ => failed("unreachable"),
            },
        }
    }
}
