//! Signal Story notice rules.
//!
//! Pure Rust, no I/O. This crate is the one place that decides whether, and
//! when, a notice may go to a person on WhatsApp, how a South African cell
//! number is written, and which WhatsApp templates exist.
//!
//! Extending it (Phases 4 and 5): add a variant to [`NoticeKind`], add it to
//! [`NoticeKind::ALL`], say whether it is critical in
//! [`NoticeKind::is_critical`], then append one [`TemplateDef`] row to
//! [`TEMPLATES`]. The table tests walk those lists, so a new kind is covered
//! without editing a test.

pub mod decide;
pub mod hours;
pub mod phone;
pub mod templates;

pub use decide::{decide, decide_with_why, Ctx, Decision, DeferWhy, NoticeRules, Sent, SkipReason};
pub use phone::{normalise_za_cell, PhoneError};
pub use templates::{template_for, TemplateDef, TEMPLATES};

/// What a notice is about. One variant per WhatsApp template.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoticeKind {
    /// The new website preview is ready to look at.
    PreviewReady,
    /// Someone at Signal Story answered the owner's question.
    NewMessage,
    /// A payment was received. Carries the invoice as a document.
    Receipt,
    /// The paid website is now live.
    WebsiteLive,
    /// A one-time sign in code. Requested by the person, never a notice.
    SignInCode,
    /// A business wrote to an entrepreneur: "You have a new message from {name} at Signal Story
    /// about {business}." (Phase 5).
    EntrepreneurMessage,
}

impl NoticeKind {
    /// Every kind. Append new kinds here, one line each.
    pub const ALL: &'static [NoticeKind] = &[
        NoticeKind::PreviewReady,
        NoticeKind::NewMessage,
        NoticeKind::Receipt,
        NoticeKind::WebsiteLive,
        NoticeKind::SignInCode,
        NoticeKind::EntrepreneurMessage,
    ];

    /// A critical notice is not dropped when the daily cap is reached: it
    /// waits for the next morning instead.
    pub fn is_critical(self) -> bool {
        match self {
            NoticeKind::PreviewReady | NoticeKind::Receipt | NoticeKind::WebsiteLive => true,
            NoticeKind::NewMessage | NoticeKind::SignInCode | NoticeKind::EntrepreneurMessage => {
                false
            }
        }
    }
}
