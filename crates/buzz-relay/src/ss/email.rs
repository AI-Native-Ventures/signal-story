//! Sending Signal Story mail (sign-in links) through Resend.
//!
//! [`EmailSender`] is the one seam the sign-in routes use, so tests swap in a fake that records
//! mail instead of sending it. [`ResendSender`] is the real one. Where its API key comes from is a
//! second seam ([`ResendKeySource`]): the sealed `email_sending` connection is the home of the
//! key once a person connects it (a later task adds that source), and until then
//! `SS_BOOTSTRAP_RESEND_KEY` is used ([`BootstrapKey`]). With no key the sender answers
//! [`MailError::Unconfigured`] and makes no request.
//!
//! The key is never logged, never put in an error and never returned: the only place it leaves
//! this module is the `Authorization` header of the request to Resend.

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::json;
use zeroize::Zeroizing;

/// Resend's production API.
pub const RESEND_API_BASE: &str = "https://api.resend.com";

/// A request to Resend may take this long in total, so a slow provider cannot hold a request
/// worker open.
const SEND_TIMEOUT: Duration = Duration::from_secs(10);

/// Why a mail was not sent. Carries no address, key or body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MailError {
    /// No sending key is available yet.
    #[error("mail sending is not configured")]
    Unconfigured,
    /// Resend refused the mail (the status code is the only detail kept).
    #[error("the mail provider refused the mail (status {0})")]
    Provider(u16),
    /// Resend could not be reached or did not answer in time.
    #[error("the mail provider could not be reached")]
    Transport,
}

/// Sends one mail. Returns the provider's id for it.
#[async_trait]
pub trait EmailSender: Send + Sync {
    /// Send `html` and `text` (the same message twice) to `to` with `subject`.
    async fn send(
        &self,
        to: &str,
        subject: &str,
        html: &str,
        text: &str,
    ) -> Result<String, MailError>;
}

/// Where the Resend key comes from.
#[async_trait]
pub trait ResendKeySource: Send + Sync {
    /// The key to use right now, or `None` when there is none.
    async fn key(&self) -> Option<Zeroizing<String>>;
}

/// The key from `SS_BOOTSTRAP_RESEND_KEY`: used only while the `email_sending` connection is not
/// connected.
pub struct BootstrapKey(Option<Zeroizing<String>>);

impl BootstrapKey {
    /// Wrap the configured key (`None` when the variable is unset).
    pub fn new(key: Option<String>) -> Self {
        Self(key.map(Zeroizing::new))
    }
}

impl std::fmt::Debug for BootstrapKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_some() {
            "BootstrapKey(<set>)"
        } else {
            "BootstrapKey(<unset>)"
        })
    }
}

#[async_trait]
impl ResendKeySource for BootstrapKey {
    async fn key(&self) -> Option<Zeroizing<String>> {
        self.0.clone()
    }
}

/// The real sender: one HTTPS request to Resend per mail.
pub struct ResendSender {
    client: Option<reqwest::Client>,
    base: String,
    from: String,
    keys: Arc<dyn ResendKeySource>,
}

impl ResendSender {
    /// A sender that mails as `from` using whatever key `keys` hands out.
    pub fn new(from: String, keys: Arc<dyn ResendKeySource>) -> Self {
        Self::with_base(RESEND_API_BASE.to_owned(), from, keys)
    }

    /// The same against another base URL (tests point it at a local server).
    pub fn with_base(base: String, from: String, keys: Arc<dyn ResendKeySource>) -> Self {
        // No default client on failure: a default has no timeout, and a send that can hang
        // forever is worse than one that is refused. Without a client every send fails as
        // `Transport` (and is counted as a failed mail).
        let client = reqwest::Client::builder()
            .timeout(SEND_TIMEOUT)
            .build()
            .map_err(|error| {
                tracing::error!(error = %error, "signal story mail client could not be built");
            })
            .ok();
        Self {
            client,
            base,
            from,
            keys,
        }
    }
}

#[async_trait]
impl EmailSender for ResendSender {
    async fn send(
        &self,
        to: &str,
        subject: &str,
        html: &str,
        text: &str,
    ) -> Result<String, MailError> {
        let Some(key) = self.keys.key().await else {
            return Err(MailError::Unconfigured);
        };
        let Some(client) = &self.client else {
            return Err(MailError::Transport);
        };
        let response = client
            .post(format!("{}/emails", self.base))
            .bearer_auth(key.as_str())
            .json(&json!({
                "from": self.from,
                "to": [to],
                "subject": subject,
                "html": html,
                "text": text,
            }))
            .send()
            .await
            // The reqwest error can carry the URL; keep none of it.
            .map_err(|_| MailError::Transport)?;
        let status = response.status();
        if !status.is_success() {
            return Err(MailError::Provider(status.as_u16()));
        }
        let body: serde_json::Value = response.json().await.map_err(|_| MailError::Transport)?;
        Ok(body["id"].as_str().unwrap_or_default().to_owned())
    }
}

/// How long a sign-in link works, in the words of the mail.
pub const LINK_MINUTES: u64 = 15;

/// The subject, HTML and plain text of the sign-in mail for `link`, in the words of the Sign in
/// email board: "Sign in to Signal Story", "This link works once, for 15 minutes.", a "Sign in"
/// button and "If you did not ask for this, ignore this email."
pub fn sign_in_mail(link: &str) -> (String, String, String) {
    let subject = "Sign in to Signal Story".to_owned();
    let safe = html_escape(link);
    let html = format!(
        "<!doctype html><html lang=\"en\"><body style=\"margin:0;padding:32px;background:#FFFFFF;\
         font-family:'DM Sans',system-ui,sans-serif;color:#0B0B0E\">\
         <div style=\"max-width:400px\">\
         <p style=\"font-weight:600;font-size:17px;margin:0 0 20px\">Signal Story</p>\
         <h1 style=\"margin:0 0 8px;font-size:28px;line-height:34px;font-weight:700\">\
         Sign in to Signal Story</h1>\
         <p style=\"margin:0 0 20px;font-size:15px;line-height:22px\">\
         This link works once, for {LINK_MINUTES} minutes.</p>\
         <a href=\"{safe}\" style=\"display:inline-block;padding:11px 24px;border-radius:10px;\
         background:#FF6709;color:#0B0B0E;font-size:14px;font-weight:700;text-decoration:none\">\
         Sign in</a>\
         <p style=\"margin:20px 0 0;font-size:14px;line-height:20px;color:#4B4B54\">\
         If you did not ask for this, ignore this email.</p></div></body></html>"
    );
    let text = format!(
        "Sign in to Signal Story\n\nThis link works once, for {LINK_MINUTES} minutes.\n\n{link}\n\n\
         If you did not ask for this, ignore this email.\n"
    );
    (subject, html, text)
}

/// "7 days", or "1 day", for the invite mail.
fn days_text(days: i64) -> String {
    if days == 1 {
        "1 day".to_owned()
    } else {
        format!("{days} days")
    }
}

/// The subject, HTML and plain text of the invite mail for `link`, in the words of the Invite
/// email board: "<name> invited you to run Signal Story", "This invite works for 7 days.", an
/// "Accept invite" button and "If you did not ask for this, ignore this email." `days` is how long
/// the inviting admin chose (7 on the board).
pub fn invite_mail(inviter_name: &str, link: &str, days: i64) -> (String, String, String) {
    // The name is typed by a person: no line breaks in the subject, and it is escaped in the HTML.
    let name: String = inviter_name.chars().filter(|c| !c.is_control()).collect();
    let heading = format!("{name} invited you to run Signal Story");
    let safe_heading = html_escape(&heading);
    let safe_link = html_escape(link);
    let works = format!("This invite works for {}.", days_text(days));
    let html = format!(
        "<!doctype html><html lang=\"en\"><body style=\"margin:0;padding:32px;background:#FFFFFF;\
         font-family:'DM Sans',system-ui,sans-serif;color:#0B0B0E\">\
         <div style=\"max-width:520px\">\
         <p style=\"font-weight:600;font-size:17px;margin:0 0 28px\">Signal Story</p>\
         <h1 style=\"margin:0 0 12px;font-size:28px;line-height:34px;font-weight:700\">\
         {safe_heading}</h1>\
         <p style=\"margin:0 0 28px;font-size:15px;line-height:22px\">{works}</p>\
         <a href=\"{safe_link}\" style=\"display:inline-block;padding:10px 20px;border-radius:10px;\
         background:#FF6709;color:#0B0B0E;font-size:14px;font-weight:700;text-decoration:none\">\
         Accept invite</a>\
         <p style=\"margin:32px 0 0;padding-top:20px;border-top:1px solid #E2E2E7;font-size:13px;\
         line-height:18px;color:#4B4B54\">\
         If you did not ask for this, ignore this email.</p></div></body></html>"
    );
    let text = format!(
        "{heading}\n\n{works}\n\n{link}\n\n\
         If you did not ask for this, ignore this email.\n"
    );
    (heading, html, text)
}

fn html_escape(raw: &str) -> String {
    raw.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::extract::State;
    use axum::http::{HeaderMap, StatusCode};
    use axum::routing::post;
    use axum::{Json, Router};
    use serde_json::Value;
    use std::sync::Mutex;

    type Seen = Arc<Mutex<Vec<(Option<String>, Value)>>>;

    /// A local stand-in for Resend that records what it was sent and answers `status`.
    async fn fake_resend(status: StatusCode) -> (String, Seen) {
        let seen: Seen = Arc::default();
        async fn handler(
            State((seen, status)): State<(Seen, StatusCode)>,
            headers: HeaderMap,
            Json(body): Json<Value>,
        ) -> (StatusCode, Json<Value>) {
            let auth = headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            seen.lock().expect("seen").push((auth, body));
            (status, Json(serde_json::json!({"id": "mail_1"})))
        }
        let app = Router::new()
            .route("/emails", post(handler))
            .with_state((seen.clone(), status));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("addr"));
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        (base, seen)
    }

    fn sender(base: String, key: Option<&str>) -> ResendSender {
        ResendSender::with_base(
            base,
            "Signal Story <no-reply@example.invalid>".to_owned(),
            Arc::new(BootstrapKey::new(key.map(str::to_owned))),
        )
    }

    #[tokio::test]
    async fn sends_one_request_with_the_key_in_the_header_only() {
        let (base, seen) = fake_resend(StatusCode::OK).await;
        let id = sender(base, Some("re_test_key"))
            .send("ada@example.test", "Hello", "<p>hi</p>", "hi")
            .await
            .expect("sent");
        assert_eq!(id, "mail_1");
        let seen = seen.lock().expect("seen");
        assert_eq!(seen.len(), 1);
        let (auth, body) = &seen[0];
        assert_eq!(auth.as_deref(), Some("Bearer re_test_key"));
        assert_eq!(body["from"], "Signal Story <no-reply@example.invalid>");
        assert_eq!(body["to"], serde_json::json!(["ada@example.test"]));
        assert_eq!(body["subject"], "Hello");
        assert_eq!(body["text"], "hi");
        assert!(!body.to_string().contains("re_test_key"));
    }

    #[tokio::test]
    async fn no_key_means_no_request() {
        let (base, seen) = fake_resend(StatusCode::OK).await;
        let result = sender(base, None)
            .send("ada@example.test", "s", "h", "t")
            .await;
        assert_eq!(result, Err(MailError::Unconfigured));
        assert!(seen.lock().expect("seen").is_empty());
    }

    #[tokio::test]
    async fn a_refusal_keeps_only_the_status() {
        let (base, _seen) = fake_resend(StatusCode::UNPROCESSABLE_ENTITY).await;
        let result = sender(base, Some("re_test_key"))
            .send("ada@example.test", "s", "h", "t")
            .await;
        assert_eq!(result, Err(MailError::Provider(422)));
        let err = result.clone().unwrap_err();
        let shown = format!("{result:?} {err}");
        assert!(!shown.contains("re_test_key") && !shown.contains("ada@example.test"));
    }

    #[tokio::test]
    async fn an_unreachable_provider_is_a_transport_error() {
        let result = sender("http://127.0.0.1:1".to_owned(), Some("k"))
            .send("ada@example.test", "s", "h", "t")
            .await;
        assert_eq!(result, Err(MailError::Transport));
    }

    #[test]
    fn the_mail_uses_the_board_words_and_escapes_the_link() {
        let (subject, html, text) = sign_in_mail("https://x.example/auth/link?t=abc&u=\"<");
        assert_eq!(subject, "Sign in to Signal Story");
        for words in [
            "This link works once, for 15 minutes.",
            "If you did not ask for this, ignore this email.",
        ] {
            assert!(html.contains(words) && text.contains(words), "{words}");
        }
        assert!(text.contains("https://x.example/auth/link?t=abc&u=\"<"));
        assert!(html.contains("t=abc&amp;u=&quot;&lt;"));
        assert!(!html.contains("u=\"<"));
    }

    #[test]
    fn the_invite_mail_uses_the_board_words_and_the_chosen_days() {
        let (subject, html, text) =
            invite_mail("Ada <b>", "https://x.example/auth/invite?t=a&u=\"<", 7);
        assert_eq!(subject, "Ada <b> invited you to run Signal Story");
        for words in [
            "This invite works for 7 days.",
            "If you did not ask for this, ignore this email.",
        ] {
            assert!(html.contains(words) && text.contains(words), "{words}");
        }
        assert!(html.contains("Accept invite"));
        assert!(
            html.contains("Ada &lt;b&gt; invited you"),
            "the name is escaped"
        );
        assert!(html.contains("t=a&amp;u=&quot;&lt;"));
        let (_, _, one) = invite_mail("Ada", "https://x.example/l", 1);
        assert!(one.contains("This invite works for 1 day."));
        let (_, _, thirty) = invite_mail("Ada", "https://x.example/l", 30);
        assert!(thirty.contains("This invite works for 30 days."));
        let (subject, _, _) = invite_mail("Ada\nBcc: x", "https://x.example/l", 7);
        assert!(!subject.contains('\n'));
    }

    #[test]
    fn the_key_never_shows_in_debug() {
        let shown = format!("{:?}", BootstrapKey::new(Some("re_secret".to_owned())));
        assert!(!shown.contains("re_secret"));
    }
}
