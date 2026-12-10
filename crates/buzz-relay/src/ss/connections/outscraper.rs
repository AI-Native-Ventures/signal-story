//! The Outscraper check: the key works and the account still has money (P2-T33).
//!
//! `GET {base}/profile/balance` with the key in the `X-API-KEY` header (Outscraper's documented
//! account call, https://docs.outscraper.com/endpoints/profile-balance/). It reads the account, so it
//! starts no search. The reply carries `balance` (a number, in the account's currency).
//!
//! * 401 or 403: `key_rejected`.
//! * 200 with a balance above zero: healthy, and the balance is kept in `detail` (`balance`).
//! * 200 with an `account_status` that is not an active one (`active` or `valid`): `account_not_active`,
//!   whatever the balance says (a suspended, closed or unrecognised account is not healthy).
//! * 200 on a **postpaid** account with an active status: healthy. A postpaid account is billed by invoice, so its balance
//!   can sit at zero or be left out while the account works. It is recognised by the account fields
//!   Outscraper sends for it: a filled `upcoming_invoice` (a prepaid account sends an empty one), a `collection_method` of `charge_automatically`
//!   or `send_invoice`, or an `account_status` with no `balance` at all. No balance is kept for it. A postpaid
//!   reply with no status is not trusted: it is `account_not_active`, not healthy.
//! * 200 on a prepaid account with a balance of zero or less: `no_balance`.
//! * An outage, a timeout, a reply that is neither of the above (no balance and not postpaid):
//!   `unreachable`.
//!
//! The key is sent only as a header (marked sensitive, so it is never printed by the HTTP client's
//! debug output), never in a URL. No redirect is followed.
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

/// The `x-api-key` value for `key`: marked sensitive, so the HTTP client's debug output and the
/// connection pool never print it. `None` when the key has characters a header cannot carry.
pub(crate) fn key_header(key: &str) -> Option<reqwest::header::HeaderValue> {
    let mut value = reqwest::header::HeaderValue::from_str(key).ok()?;
    value.set_sensitive(true);
    Some(value)
}

/// The account statuses Outscraper uses for a working account.
const ACTIVE_STATUSES: [&str; 2] = ["active", "valid"];

/// What the reply says about the account's standing: `Some(true)` for an active one, `Some(false)` for
/// any other status, `None` when it names none.
fn account_active(body: &Value) -> Option<bool> {
    let status = body.get("account_status")?.as_str()?.trim().to_lowercase();
    Some(ACTIVE_STATUSES.contains(&status.as_str()))
}

/// Whether the reply is a postpaid account's (see the module note).
fn is_postpaid(body: &Value) -> bool {
    // A prepaid account sends `upcoming_invoice: {}` (empty), so only a filled one counts.
    body.get("upcoming_invoice")
        .is_some_and(|invoice| match invoice {
            Value::Object(fields) => !fields.is_empty(),
            Value::Null => false,
            _ => true,
        })
        || body
            .get("collection_method")
            .and_then(Value::as_str)
            .is_some_and(|m| matches!(m, "charge_automatically" | "send_invoice"))
        || (body.get("balance").is_none()
            && body.get("account_status").and_then(Value::as_str).is_some())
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
        // The key header is marked sensitive: `bearer_auth` does this for the other checks, a plain
        // `.header` does not.
        let Some(key_header) = key_header(key) else {
            return failed("key_rejected");
        };
        let reply = probe::send(
            client
                .get(format!("{base}/profile/balance"))
                .header("x-api-key", key_header),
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
                // A status that is not an active one is never healthy, whatever the balance.
                let active = account_active(&body);
                if active == Some(false) {
                    return failed("account_not_active");
                }
                if is_postpaid(&body) {
                    // Billed by invoice, so there may be no balance to read: the status is the only proof
                    // the account works, and a reply without one is not trusted.
                    return if active == Some(true) {
                        CheckResult::Ok {
                            detail: json!({ "postpaid": true }),
                        }
                    } else {
                        failed("account_not_active")
                    };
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
