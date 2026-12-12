//! Sending a one-time sign-in code on WhatsApp.
//!
//! [`CodeSender`] is the port the portal's sign-in (`portal::codes`) sends codes through. The real
//! one ([`WhatsappCodeSender`]) sends Meta's authentication template (`ss_signin_code`): the code is
//! the body's one parameter and, because Meta's authentication templates carry a copy-code button
//! that must be given the same code, the button's parameter too.
//!
//! A code is the person's own request, not agent work. So, unlike a notice:
//!
//! - it is sent to a stop-listed number (R10: the person asked for it);
//! - test mode does not hold it back;
//! - it is tried once. The person is waiting; if it fails they ask again after the 30 second gap.
//!
//! The code is never logged and never part of an error text.
//!
//! The real sender is registered with one line, `notices::whatsapp_sender::register`, which `p3::routes`
//! calls. Until one is installed [`installed`] answers [`CodeSendError::NotConfigured`] and nothing
//! is sent.
//!
//! # Cost shape
//!
//! One code is one Graph call and no database work beyond the cached number (see
//! `whatsapp_sender`).

use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use ss_notices::templates::{template_for, ButtonKind};
use ss_notices::NoticeKind;

use super::whatsapp_sender::{template_payload, Attempt, WhatsappCore};

/// Why a code was not sent. Plain text, never the code.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CodeSendError {
    /// No sender is installed (WhatsApp is not connected or not wired).
    #[error("no WhatsApp code sender is installed")]
    NotConfigured,
    /// WhatsApp or Meta refused or could not take it.
    #[error("the code could not be sent: {0}")]
    NotSent(String),
}

/// Sends a one-time sign-in code to a number.
#[async_trait]
pub trait CodeSender: Send + Sync {
    /// Send `code` to `cell` (WhatsApp id digits, for example `27825550142`).
    async fn send_code(&self, cell: &str, code: &str) -> Result<(), CodeSendError>;
}

/// The real code sender, over the same line and Graph call as the notice sender.
pub struct WhatsappCodeSender {
    core: WhatsappCore,
}

impl WhatsappCodeSender {
    /// A code sender over `core`.
    pub fn new(core: WhatsappCore) -> Self {
        Self { core }
    }
}

#[async_trait]
impl CodeSender for WhatsappCodeSender {
    async fn send_code(&self, cell: &str, code: &str) -> Result<(), CodeSendError> {
        let Some(template) = template_for(NoticeKind::SignInCode) else {
            return Err(CodeSendError::NotConfigured);
        };
        // Meta's authentication template: the code fills the body and is given again to the
        // copy-code button, which is a URL button with the code as its parameter.
        let button = template
            .button
            .filter(|b| b.kind == ButtonKind::CopyCode)
            .map(|_| code);
        let payload = template_payload(cell, template, &[code.to_owned()], button);
        match self.core.attempt(&payload).await {
            Attempt::Sent(_) => Ok(()),
            Attempt::Undeliverable => Err(CodeSendError::NotSent(
                "WhatsApp cannot deliver to this number".to_owned(),
            )),
            Attempt::Later(why)
            | Attempt::Unknown(why)
            | Attempt::ContactBlocked(why)
            | Attempt::Refused(why) => Err(CodeSendError::NotSent(why)),
            Attempt::Stuck { error, .. } => Err(CodeSendError::NotSent(error)),
        }
    }
}

static INSTALLED: OnceLock<Arc<dyn CodeSender>> = OnceLock::new();

/// Install the relay's code sender. Called once at startup; a second call is refused and returns
/// the sender it was given.
pub fn install(sender: Arc<dyn CodeSender>) -> Result<(), Arc<dyn CodeSender>> {
    INSTALLED.set(sender)
}

/// The installed sender, read at call time (the portal routes are mounted before or after
/// [`install`], in either order). Before one is installed it sends nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct InstalledCodeSender;

#[async_trait]
impl CodeSender for InstalledCodeSender {
    async fn send_code(&self, cell: &str, code: &str) -> Result<(), CodeSendError> {
        match INSTALLED.get() {
            Some(sender) => sender.send_code(cell, code).await,
            None => Err(CodeSendError::NotConfigured),
        }
    }
}
