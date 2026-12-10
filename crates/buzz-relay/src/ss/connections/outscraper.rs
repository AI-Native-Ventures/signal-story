//! The Outscraper check: the key works and the account still has money (P2-T33).
//!
//! `GET {base}/profile/balance` with the key in the `X-API-KEY` header (Outscraper's documented
//! account call, https://docs.outscraper.com/endpoints/profile-balance/). It reads the account, so it
//! starts no search. The reply carries `balance` (a number, in the account's currency).
//!
//! * 401 or 403: `key_rejected`.
//! * 200 with a balance of zero or less: `no_balance`.
//! * 200 with a balance above zero: healthy, and the balance is kept in `detail` (`balance`).
//! * An outage, a timeout, a reply without a readable balance: `unreachable`.
//!
//! The key is sent only as a header, never in a URL. No redirect is followed.
//!
//! Cost shape: one request per check and no database work.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};

use super::probe::{self, Reply};
use super::{CheckResult, ConnectionKind, HealthCheck};

/// Checks the Outscraper account.
pub struct OutscraperCheck {
    base: Option<String>,
    timeout: Duration,
}

impl OutscraperCheck {
    /// A check against `base`.
    pub fn with_base(base: &str) -> Self {
        Self {
            base: probe::valid_base(base),
            timeout: probe::REQUEST_TIMEOUT,
        }
    }

    /// The deployed check: the real API unless `SS_OUTSCRAPER_API_BASE` says otherwise.
    pub fn from_env() -> Arc<dyn HealthCheck> {
        Arc::new(Self {
            base: crate::ss::p2_config::outscraper_base(),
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

#[async_trait]
impl HealthCheck for OutscraperCheck {
    fn kind(&self) -> ConnectionKind {
        ConnectionKind::Outscraper
    }

    async fn check(&self, secret: Option<&str>, _config: &Value) -> CheckResult {
        let Some(base) = &self.base else {
            return failed("base_url_invalid");
        };
        let Some(key) = secret else {
            return failed("key_rejected");
        };
        let Some(client) = probe::client(self.timeout) else {
            return failed("unreachable");
        };
        let reply = probe::send(
            client
                .get(format!("{base}/profile/balance"))
                .header("x-api-key", key),
        )
        .await;
        match reply {
            Reply::Unreachable => failed("unreachable"),
            Reply::Answered { status, body } => {
                if probe::is_outage(status) {
                    return failed("unreachable");
                }
                if status == 401 || status == 403 {
                    return failed("key_rejected");
                }
                if status != 200 {
                    return failed("unreachable");
                }
                match body.get("balance").and_then(Value::as_f64) {
                    Some(balance) if balance > 0.0 => CheckResult::Ok {
                        detail: json!({ "balance": balance }),
                    },
                    Some(_) => failed("no_balance"),
                    None => failed("unreachable"),
                }
            }
        }
    }
}
