//! The email sending check (Resend).
//!
//! * **Every check**: `GET /domains` must list the sending domain with status `verified`. Nothing
//!   is sent, so the 15-minute check costs no mail.
//! * **A sending-only key** (least privilege) cannot read domains: Resend answers 401
//!   `restricted_api_key`. That is not a bad key. The account is healthy with the note
//!   `key_send_only` ("Works for sending. Domain checks need a full access key."), and the connect
//!   proof below still runs, because sending is what that key is for. A key Resend does not know
//!   stays `key_rejected`.
//! * **On connect** (the saved key has not passed a check yet): after the domain is verified, one
//!   real test email goes to the admin who connected the account, subject "Signal Story test
//!   email". Resend must answer with an id.
//!
//! The sending domain is the connection's saved config `{"domain": "..."}` if there is one,
//! otherwise the domain of `SS_MAIL_FROM`, otherwise [`FALLBACK_DOMAIN`].
//!
//! Failure codes: `key_rejected`, `domain_not_verified`, `send_failed`, `unreachable`,
//! `sender_missing`, `base_url_invalid`, `check_failed` (the database could not answer).
//!
//! Cost shape: one request per check, one more on connect; the database work is the primary-key
//! read in [`probe::PgConnectLookup`].

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{json, Value};
use sqlx::PgPool;

use super::probe::{self, ConnectLookup, FixedConnect, PgConnectLookup, Reply};
use super::{CheckResult, ConnectionKind, HealthCheck};

/// Resend's API.
pub const DEFAULT_BASE: &str = "https://api.resend.com";
/// The variable that points the check somewhere else (tests).
pub const BASE_VAR: &str = "SS_RESEND_API_BASE";
/// The domain checked when neither the saved config nor `SS_MAIL_FROM` names one.
pub const FALLBACK_DOMAIN: &str = "ainative.ventures";
/// The subject of the test email.
pub const TEST_SUBJECT: &str = "Signal Story test email";

/// Checks Resend.
pub struct EmailSendingCheck {
    base: Option<String>,
    timeout: Duration,
    /// `SS_MAIL_FROM`, the sender of the test email.
    from: Option<String>,
    lookup: Arc<dyn ConnectLookup>,
}

impl EmailSendingCheck {
    /// A check against `base`.
    pub fn new(base: &str, from: Option<String>, lookup: Arc<dyn ConnectLookup>) -> Self {
        Self {
            base: probe::valid_base(base),
            timeout: probe::REQUEST_TIMEOUT,
            from,
            lookup,
        }
    }

    /// The deployed check: the real API unless `SS_RESEND_API_BASE` says otherwise, sending as
    /// `SS_MAIL_FROM`.
    pub fn from_pool(pool: PgPool, mail_from: Option<String>) -> Arc<dyn HealthCheck> {
        Arc::new(Self {
            base: probe::base_from_env(BASE_VAR, DEFAULT_BASE),
            timeout: probe::REQUEST_TIMEOUT,
            from: mail_from,
            lookup: Arc::new(PgConnectLookup::new(pool)),
        })
    }

    /// A check that never sends a test email (no database to ask).
    pub fn read_only(base: &str, from: Option<String>) -> Self {
        Self::new(base, from, Arc::new(FixedConnect(None)))
    }

    #[cfg(test)]
    fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }
}

/// The domain of `Name <user@domain>` or `user@domain`, lower case.
pub fn domain_of(sender: &str) -> Option<String> {
    let address = match sender.rsplit_once('<') {
        Some((_, rest)) => rest.trim_end().strip_suffix('>')?.trim(),
        None => sender.trim(),
    };
    let (_, domain) = address.rsplit_once('@')?;
    let domain = domain.trim().to_ascii_lowercase();
    probe::is_plain_name(&domain, 253).then_some(domain)
}

fn failed(code: &str) -> CheckResult {
    CheckResult::Failed {
        code: code.to_owned(),
    }
}

#[async_trait]
impl HealthCheck for EmailSendingCheck {
    fn kind(&self) -> ConnectionKind {
        ConnectionKind::EmailSending
    }

    async fn check(&self, secret: Option<&str>, config: &Value) -> CheckResult {
        let Some(base) = &self.base else {
            return failed("base_url_invalid");
        };
        let Some(key) = secret else {
            return failed("key_rejected");
        };
        let Some(client) = probe::client(self.timeout) else {
            return failed("unreachable");
        };
        let domain = config
            .get("domain")
            .and_then(Value::as_str)
            .map(|d| d.trim().to_ascii_lowercase())
            .filter(|d| probe::is_plain_name(d, 253))
            .or_else(|| self.from.as_deref().and_then(domain_of))
            .unwrap_or_else(|| FALLBACK_DOMAIN.to_owned());

        // 1. Is the sending domain verified? A sending-only key cannot say: it is accepted as it is.
        let reply = probe::send(client.get(format!("{base}/domains")).bearer_auth(key)).await;
        let mut send_only = false;
        match reply {
            Reply::Unreachable => return failed("unreachable"),
            Reply::Answered { status, body } => {
                if probe::is_outage(status) {
                    return failed("unreachable");
                }
                if status == 401 && is_restricted_key(&body) {
                    send_only = true;
                } else if status != 200 {
                    return failed("key_rejected");
                } else {
                    let verified =
                        body.get("data")
                            .and_then(Value::as_array)
                            .is_some_and(|domains| {
                                domains.iter().any(|d| {
                                    d.get("name")
                                        .and_then(Value::as_str)
                                        .is_some_and(|n| n.eq_ignore_ascii_case(&domain))
                                        && d.get("status").and_then(Value::as_str)
                                            == Some("verified")
                                })
                            });
                    if !verified {
                        return failed("domain_not_verified");
                    }
                }
            }
        }
        let healthy = |extra: Value| {
            let mut detail = json!({"domain": domain});
            if send_only {
                detail["note"] = json!(SEND_ONLY_NOTE);
            }
            if let (Some(map), Some(extra)) = (detail.as_object_mut(), extra.as_object()) {
                map.extend(extra.clone());
            }
            CheckResult::Ok { detail }
        };

        // 2. On connect only: one real test email to the person who connected the account. The
        // proof is claimed in one statement, so a pass that was aborted mid-send is not repeated.
        let connecting = match self.lookup.begin_proof(ConnectionKind::EmailSending).await {
            Err(_) => return failed("check_failed"),
            Ok(None) => return healthy(json!({})),
            Ok(Some(connecting)) => connecting,
        };
        let Some(from) = self.from.as_deref() else {
            // Nothing was asked of Resend: give the proof back. If the mark cannot be cleared the
            // proof would be skipped for good, so that is a failed check, not a quiet success.
            if self
                .lookup
                .finish_proof(ConnectionKind::EmailSending, None)
                .await
                .is_err()
            {
                return failed("check_failed");
            }
            return failed("sender_missing");
        };
        let text = "This is a test from Signal Story. If you can read this, email sending works.";
        let html = format!("<p>{text}</p>");
        let (reply, not_sent) =
            probe::send_reporting(client.post(format!("{base}/emails")).bearer_auth(key).json(
                &json!({
                    "from": from,
                    "to": [connecting.admin_email],
                    "subject": TEST_SUBJECT,
                    "html": html,
                    "text": text,
                }),
            ))
            .await;
        let Reply::Answered { status, body } = reply else {
            // The connection could not be made: no mail went, so the mark is given back. Any other
            // silence: nobody knows if the mail went, so the mark stays and a retry sends no second one.
            if not_sent
                && self
                    .lookup
                    .finish_proof(ConnectionKind::EmailSending, None)
                    .await
                    .is_err()
            {
                return failed("check_failed");
            }
            return failed("unreachable");
        };
        let id = body.get("id").and_then(Value::as_str).unwrap_or_default();
        if status == 200 && !id.is_empty() {
            let sent = healthy(json!({"testEmail": "sent"}));
            if let CheckResult::Ok { detail } = &sent {
                if self
                    .lookup
                    .finish_proof(ConnectionKind::EmailSending, Some(detail.clone()))
                    .await
                    .is_err()
                {
                    return failed("check_failed");
                }
            }
            return sent;
        }
        // Resend answered and sent nothing: clear the mark so the proof is tried again.
        if self
            .lookup
            .finish_proof(ConnectionKind::EmailSending, None)
            .await
            .is_err()
        {
            return failed("check_failed");
        }
        if probe::is_outage(status) {
            failed("unreachable")
        } else if status == 401 || status == 403 {
            failed("key_rejected")
        } else {
            failed("send_failed")
        }
    }
}

/// The note a healthy account carries when its key can only send.
pub const SEND_ONLY_NOTE: &str = "key_send_only";

/// Resend's answer to a sending-only key on any call but a send: `{"name": "restricted_api_key"}`.
fn is_restricted_key(body: &Value) -> bool {
    body.get("name").and_then(Value::as_str) == Some("restricted_api_key")
}

#[cfg(test)]
mod tests {
    use super::super::probe::mock::{self, Answer};
    use super::super::probe::Connecting;
    use super::*;

    const KEY: &str = "re_0123456789abcdefghijklmnop";
    const FROM: &str = "Signal Story <no-reply@example.test>";

    fn verified() -> Answer {
        Answer::json(
            200,
            json!({"data": [
                {"name": "other.test", "status": "verified"},
                {"name": "example.test", "status": "verified"},
            ]}),
        )
    }

    fn check(base: &str, connecting: bool) -> EmailSendingCheck {
        let lookup = FixedConnect(connecting.then(|| Connecting {
            admin_email: "ada@example.test".to_owned(),
        }));
        EmailSendingCheck::new(base, Some(FROM.to_owned()), Arc::new(lookup))
    }

    #[test]
    fn the_sender_domain_is_read_from_the_from_line() {
        assert_eq!(
            domain_of("Signal Story <no-reply@Example.Test>").as_deref(),
            Some("example.test")
        );
        assert_eq!(domain_of("a@b.test").as_deref(), Some("b.test"));
        assert_eq!(domain_of("no at sign"), None);
        assert_eq!(domain_of("Name <a@b.test"), None);
    }

    #[tokio::test]
    async fn a_verified_domain_is_healthy_and_sends_no_mail() {
        let (base, mock) = mock::start().await;
        mock.on("GET /domains", verified());
        let result = check(&base, false).check(Some(KEY), &json!({})).await;
        assert_eq!(
            result,
            CheckResult::Ok {
                detail: json!({"domain": "example.test"})
            }
        );
        assert_eq!(mock.count("POST"), 0, "the 15-minute check sends nothing");
        assert_eq!(mock.requests().len(), 1);
    }

    #[tokio::test]
    async fn connect_sends_one_test_email_to_the_admin_who_connected() {
        let (base, mock) = mock::start().await;
        mock.on("GET /domains", verified());
        mock.on("POST /emails", Answer::json(200, json!({"id": "mail_1"})));
        let result = check(&base, true).check(Some(KEY), &json!({})).await;
        assert_eq!(
            result,
            CheckResult::Ok {
                detail: json!({"domain": "example.test", "testEmail": "sent"})
            }
        );
        let posts: Vec<_> = mock
            .requests()
            .into_iter()
            .filter(|r| r.method == "POST")
            .collect();
        assert_eq!(posts.len(), 1);
        let body: Value = serde_json::from_str(&posts[0].body).unwrap();
        assert_eq!(body["subject"], "Signal Story test email");
        assert_eq!(body["to"], json!(["ada@example.test"]));
        assert_eq!(body["from"], FROM);
    }

    #[tokio::test]
    async fn a_domain_that_is_missing_or_not_verified_sends_nothing() {
        for domains in [
            json!({"data": []}),
            json!({"data": [{"name": "example.test", "status": "pending"}]}),
            json!({"data": [{"name": "example.test", "status": "failed"}]}),
            json!({"data": [{"name": "other.test", "status": "verified"}]}),
            json!({}),
        ] {
            let (base, mock) = mock::start().await;
            mock.on("GET /domains", Answer::json(200, domains.clone()));
            mock.on("POST /emails", Answer::json(200, json!({"id": "x"})));
            let result = check(&base, true).check(Some(KEY), &json!({})).await;
            assert_eq!(result, failed("domain_not_verified"), "{domains}");
            assert_eq!(mock.count("POST"), 0);
        }
    }

    #[tokio::test]
    async fn a_refused_key_is_key_rejected() {
        for status in [401, 403] {
            let (base, mock) = mock::start().await;
            mock.on("GET /domains", Answer::json(status, json!({"name": "x"})));
            let result = check(&base, true).check(Some(KEY), &json!({})).await;
            assert_eq!(result, failed("key_rejected"));
            assert_eq!(mock.count("POST"), 0);
        }
        let result = check("http://127.0.0.1:1", false)
            .check(None, &json!({}))
            .await;
        assert_eq!(result, failed("key_rejected"));
    }

    #[tokio::test]
    async fn a_send_that_fails_is_send_failed() {
        for (status, body) in [
            (422, json!({"message": "bad"})),
            (400, json!({})),
            (200, json!({})),
            (200, json!({"id": ""})),
        ] {
            let (base, mock) = mock::start().await;
            mock.on("GET /domains", verified());
            mock.on("POST /emails", Answer::json(status, body));
            let result = check(&base, true).check(Some(KEY), &json!({})).await;
            assert_eq!(result, failed("send_failed"), "{status}");
        }
    }

    #[tokio::test]
    async fn a_send_refused_for_the_key_is_key_rejected_and_an_outage_is_unreachable() {
        for (status, code) in [(401, "key_rejected"), (503, "unreachable")] {
            let (base, mock) = mock::start().await;
            mock.on("GET /domains", verified());
            mock.on("POST /emails", Answer::json(status, json!({})));
            let result = check(&base, true).check(Some(KEY), &json!({})).await;
            assert_eq!(result, failed(code));
        }
    }

    #[tokio::test]
    async fn the_saved_domain_wins_and_a_bad_one_is_ignored() {
        let (base, mock) = mock::start().await;
        mock.on(
            "GET /domains",
            Answer::json(
                200,
                json!({"data": [{"name": "mine.test", "status": "verified"}]}),
            ),
        );
        let c = check(&base, false);
        let ok = c.check(Some(KEY), &json!({"domain": "Mine.Test"})).await;
        assert_eq!(
            ok,
            CheckResult::Ok {
                detail: json!({"domain": "mine.test"})
            }
        );
        // A saved domain with odd characters is ignored: the sender's domain is used instead.
        let odd = c.check(Some(KEY), &json!({"domain": "mine.test/x"})).await;
        assert_eq!(odd, failed("domain_not_verified"));
    }

    #[tokio::test]
    async fn with_no_sender_a_connect_cannot_send() {
        let (base, mock) = mock::start().await;
        mock.on(
            "GET /domains",
            Answer::json(
                200,
                json!({"data": [{"name": FALLBACK_DOMAIN, "status": "verified"}]}),
            ),
        );
        let lookup = FixedConnect(Some(Connecting {
            admin_email: "ada@example.test".to_owned(),
        }));
        let c = EmailSendingCheck::new(&base, None, Arc::new(lookup));
        assert_eq!(
            c.check(Some(KEY), &json!({})).await,
            failed("sender_missing")
        );
        assert_eq!(mock.count("POST"), 0);
    }

    #[tokio::test]
    async fn ten_seconds_without_an_answer_is_unreachable() {
        let (base, mock) = mock::start().await;
        mock.on("GET /domains", Answer::hang());
        let c = check(&base, false).with_timeout(Duration::from_millis(200));
        let started = std::time::Instant::now();
        assert_eq!(c.check(Some(KEY), &json!({})).await, failed("unreachable"));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(check(&base, false).timeout, Duration::from_secs(10));
    }

    #[tokio::test]
    async fn the_key_is_never_in_a_url_or_a_body() {
        let (base, mock) = mock::start().await;
        mock.on("GET /domains", verified());
        mock.on("POST /emails", Answer::json(200, json!({"id": "m"})));
        check(&base, true).check(Some(KEY), &json!({})).await;
        let seen = mock.requests();
        assert_eq!(seen.len(), 2);
        for request in seen {
            assert!(!request.uri.contains(KEY), "{}", request.uri);
            assert!(!request.body.contains(KEY));
            assert_eq!(
                request.headers.get("authorization").map(String::as_str),
                Some(format!("Bearer {KEY}").as_str())
            );
        }
    }

    fn restricted() -> Answer {
        Answer::json(
            401,
            json!({"statusCode": 401, "name": "restricted_api_key",
                   "message": "This API key is restricted to only send emails"}),
        )
    }

    /// Guard: a sending-only key is not a rejected key. Without the `restricted_api_key` test the
    /// 401 would read as `key_rejected` and a least-privilege key could never connect.
    #[tokio::test]
    async fn a_sending_only_key_is_healthy_with_a_note_and_connect_still_sends() {
        let (base, mock) = mock::start().await;
        mock.on("GET /domains", restricted());
        mock.on("POST /emails", Answer::json(200, json!({"id": "mail_1"})));
        let result = check(&base, true).check(Some(KEY), &json!({})).await;
        assert_eq!(
            result,
            CheckResult::Ok {
                detail: json!({"domain": "example.test", "note": "key_send_only", "testEmail": "sent"})
            }
        );
        assert_eq!(mock.count("POST"), 1, "sending is what the key is for");
    }

    #[tokio::test]
    async fn a_sending_only_key_after_connect_is_healthy_and_sends_no_mail() {
        let (base, mock) = mock::start().await;
        mock.on("GET /domains", restricted());
        let result = check(&base, false).check(Some(KEY), &json!({})).await;
        assert_eq!(
            result,
            CheckResult::Ok {
                detail: json!({"domain": "example.test", "note": "key_send_only"})
            }
        );
        assert_eq!(mock.count("POST"), 0);
    }

    /// A full access key still gets the domain check (no note), and a key Resend does not know is
    /// still rejected, whatever the 401 body says.
    #[tokio::test]
    async fn a_full_key_gets_the_domain_check_and_a_bad_key_is_still_rejected() {
        let (base, mock) = mock::start().await;
        mock.on("GET /domains", verified());
        let ok = check(&base, false).check(Some(KEY), &json!({})).await;
        assert_eq!(
            ok,
            CheckResult::Ok {
                detail: json!({"domain": "example.test"})
            }
        );
        for body in [
            json!({"name": "invalid_api_key", "message": "API key is invalid"}),
            json!({"name": "missing_api_key"}),
            json!({}),
        ] {
            let (base, mock) = mock::start().await;
            mock.on("GET /domains", Answer::json(401, body.clone()));
            let result = check(&base, true).check(Some(KEY), &json!({})).await;
            assert_eq!(result, failed("key_rejected"), "{body}");
            assert_eq!(mock.count("POST"), 0);
        }
    }

    /// A lookup whose database is down.
    struct Down;

    #[async_trait]
    impl ConnectLookup for Down {
        async fn pending(
            &self,
            _: ConnectionKind,
        ) -> Result<Option<super::super::probe::Connecting>, super::super::probe::LookupError>
        {
            Err(super::super::probe::LookupError("database".to_owned()))
        }
    }

    /// Guard: a database that cannot answer is a failed check, never "no connect proof due".
    #[tokio::test]
    async fn a_database_that_cannot_answer_fails_the_check() {
        let (base, mock) = mock::start().await;
        mock.on("GET /domains", verified());
        let c = EmailSendingCheck::new(&base, Some(FROM.to_owned()), Arc::new(Down));
        assert_eq!(c.check(Some(KEY), &json!({})).await, failed("check_failed"));
        assert_eq!(mock.count("POST"), 0);
    }

    /// Guard: with no sender address the proof is given back; if that cannot be done the check fails
    /// instead of reading as "sender_missing" while the mark skips the proof for good.
    #[tokio::test]
    async fn a_missing_sender_gives_the_proof_back_or_fails_when_it_cannot() {
        let (base, mock) = mock::start().await;
        mock.on("GET /domains", verified());
        let back = Arc::new(super::super::probe::RecordingProof::new(false));
        let c = EmailSendingCheck::new(&base, None, back.clone());
        assert_eq!(
            c.check(Some(KEY), &json!({"domain": "example.test"})).await,
            failed("sender_missing")
        );
        assert_eq!(*back.finished.lock().unwrap(), vec![None]);
        let stuck = Arc::new(super::super::probe::RecordingProof::new(true));
        let c = EmailSendingCheck::new(&base, None, stuck);
        assert_eq!(
            c.check(Some(KEY), &json!({"domain": "example.test"})).await,
            failed("check_failed")
        );
        assert_eq!(mock.count("POST"), 0);
    }

    #[tokio::test]
    async fn a_bad_base_makes_no_request_and_fails_closed() {
        let c = check("http://api.example.test", false);
        assert_eq!(
            c.check(Some(KEY), &json!({})).await,
            failed("base_url_invalid")
        );
    }
}
