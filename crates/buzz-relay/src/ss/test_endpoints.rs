//! Test-only endpoints, present only when `SS_TEST_ENDPOINTS=1`.
//!
//! The relay refuses to start with that flag unless `SS_ENV` is exactly `dev` (see `SsConfig`), so
//! these routes cannot exist on canary or prod. What they do:
//!
//! * the relay's sign-in mailer is replaced by a [`TestMailbox`], so no real mail leaves the
//!   machine and the end to end checks can read the mail they asked for;
//! * `GET /api/ss/test/last-mail[?to=<address>]` returns the newest mail (for `to`, when given):
//!   `{ "to", "subject", "text", "link" }`, where `link` is the `https://.../auth/link?t=<token>`
//!   from the sign-in mail, or `null`. `404 { "error": "no_mail" }` when there is none.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use super::email::{EmailSender, MailError};

/// How many mails the mailbox keeps; the oldest is dropped first, so memory stays bounded.
const KEEP: usize = 50;

/// One mail the relay was asked to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SentMail {
    /// The recipient, as the relay addressed it (lower case).
    pub to: String,
    /// The subject line.
    pub subject: String,
    /// The plain-text body.
    pub text: String,
}

/// An [`EmailSender`] that keeps the last few mails in memory instead of sending them.
#[derive(Debug, Default)]
pub struct TestMailbox {
    sent: Mutex<VecDeque<SentMail>>,
}

impl TestMailbox {
    /// The newest mail, or the newest to `to` (compared without regard to case).
    pub fn last(&self, to: Option<&str>) -> Option<SentMail> {
        let sent = self.sent.lock().ok()?;
        sent.iter()
            .rev()
            .find(|mail| to.is_none_or(|to| mail.to.eq_ignore_ascii_case(to.trim())))
            .cloned()
    }
}

#[async_trait]
impl EmailSender for TestMailbox {
    async fn send(
        &self,
        to: &str,
        subject: &str,
        _html: &str,
        text: &str,
    ) -> Result<String, MailError> {
        let Ok(mut sent) = self.sent.lock() else {
            return Err(MailError::Transport);
        };
        if sent.len() >= KEEP {
            sent.pop_front();
        }
        sent.push_back(SentMail {
            to: to.to_ascii_lowercase(),
            subject: subject.to_owned(),
            text: text.to_owned(),
        });
        Ok("test-mail".to_owned())
    }
}

/// The sign-in link in a mail's plain text: the first word that has the `/auth/link?t=<43 token
/// characters>` shape, as the relay builds it.
pub fn link_in(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|word| {
            word.split_once("/auth/link?t=")
                .is_some_and(|(origin, token)| {
                    (origin.starts_with("http://") || origin.starts_with("https://"))
                        && token.len() == 43
                        && token
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                })
        })
        .map(str::to_owned)
}

#[derive(Deserialize)]
struct LastMailQuery {
    to: Option<String>,
}

async fn last_mail(
    State(mailbox): State<Arc<TestMailbox>>,
    Query(query): Query<LastMailQuery>,
) -> Response {
    match mailbox.last(query.to.as_deref()) {
        Some(mail) => Json(json!({
            "to": mail.to,
            "subject": mail.subject,
            "link": link_in(&mail.text),
            "text": mail.text,
        }))
        .into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({"error": "no_mail"}))).into_response(),
    }
}

/// The test routes over `mailbox`. Mounted only when `SS_TEST_ENDPOINTS=1`.
pub fn router(mailbox: Arc<TestMailbox>) -> Router {
    Router::new()
        .route("/api/ss/test/last-mail", get(last_mail))
        .with_state(mailbox)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    const TOKEN: &str = "Ab3-_Ab3-_Ab3-_Ab3-_Ab3-_Ab3-_Ab3-_Ab3-_Ab3";

    async fn get_json(app: Router, uri: &str) -> (StatusCode, serde_json::Value) {
        let response = app
            .oneshot(Request::get(uri).body(Body::empty()).expect("request"))
            .await
            .expect("response");
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("body");
        (status, serde_json::from_slice(&bytes).expect("json"))
    }

    #[test]
    fn the_link_is_found_by_its_shape_only() {
        assert_eq!(TOKEN.len(), 43);
        let link = format!("http://localhost:5741/auth/link?t={TOKEN}");
        let text = format!("Sign in\n\n{link}\n\nIf you did not ask, ignore this.\n");
        assert_eq!(link_in(&text), Some(link));
        for bad in [
            "no link here".to_owned(),
            format!("ftp://x.test/auth/link?t={TOKEN}"),
            "https://x.test/auth/link?t=short".to_owned(),
            format!("https://x.test/auth/link?t={TOKEN}x"),
            format!("https://x.test/other?t={TOKEN}"),
        ] {
            assert_eq!(link_in(&bad), None, "{bad}");
        }
    }

    #[tokio::test]
    async fn the_mailbox_keeps_the_newest_mail_and_filters_by_address() {
        let mailbox = Arc::new(TestMailbox::default());
        assert_eq!(mailbox.last(None), None);
        mailbox
            .send("Ada@Example.test", "s1", "", "first")
            .await
            .expect("sent");
        mailbox
            .send("grace@example.test", "s2", "", "second")
            .await
            .expect("sent");
        assert_eq!(mailbox.last(None).expect("mail").text, "second");
        assert_eq!(
            mailbox.last(Some("ADA@example.test")).expect("mail").text,
            "first"
        );
        assert_eq!(mailbox.last(Some("nobody@example.test")), None);
    }

    #[tokio::test]
    async fn the_mailbox_is_bounded() {
        let mailbox = TestMailbox::default();
        for i in 0..(KEEP + 20) {
            mailbox
                .send("a@example.test", "s", "", &format!("{i}"))
                .await
                .expect("sent");
        }
        assert_eq!(mailbox.sent.lock().expect("lock").len(), KEEP);
        assert_eq!(
            mailbox.last(None).expect("mail").text,
            format!("{}", KEEP + 19)
        );
    }

    #[tokio::test]
    async fn last_mail_answers_the_link_the_subject_and_a_404_when_empty() {
        let mailbox = Arc::new(TestMailbox::default());
        let app = router(Arc::clone(&mailbox));
        let (status, body) = get_json(app.clone(), "/api/ss/test/last-mail").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["error"], "no_mail");

        let link = format!("http://localhost:5741/auth/link?t={TOKEN}");
        mailbox
            .send(
                "ada@example.test",
                "Sign in to Signal Story",
                "",
                &format!("Hello\n\n{link}\n"),
            )
            .await
            .expect("sent");
        let (status, body) =
            get_json(app.clone(), "/api/ss/test/last-mail?to=ADA@example.test").await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["link"], link);
        assert_eq!(body["to"], "ada@example.test");
        assert_eq!(body["subject"], "Sign in to Signal Story");

        let (status, _) = get_json(app, "/api/ss/test/last-mail?to=nobody@example.test").await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
}
