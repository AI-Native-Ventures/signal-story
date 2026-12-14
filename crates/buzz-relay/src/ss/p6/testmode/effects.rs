//! The twelve kinds of effect an agent's work can have on the outside world, and what is never
//! guarded.
//!
//! [`EffectKind`] is the Phase 6 list. Phase 2 (`buzz_core::ss::testmode`) owns [`Effect`], a four
//! value enum that [`testmode::decide`](buzz_core::ss::testmode::decide) takes; every kind maps to
//! one of those four through [`EffectKind::effect`], so the decision stays Phase 2's.

use buzz_core::ss::testmode::Effect;

/// A thing an agent does that leaves the building.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectKind {
    /// An offer sent to a business on WhatsApp.
    WhatsappOffer,
    /// A notice sent to a business on WhatsApp.
    WhatsappNotice,
    /// An email sent to a person (not a sign-in link, a code or an invite).
    EmailSend,
    /// A link to a website preview sent to an owner.
    PreviewLinkSend,
    /// A PayFast charge.
    PayfastCharge,
    /// A PayFast refund.
    PayfastRefund,
    /// A website put live.
    WebsiteLive,
    /// A website address bought.
    DomainBuy,
    /// A post scheduled on a social page.
    PostSchedule,
    /// A reply posted to a review.
    ReviewReplyPost,
    /// The monthly payout run.
    PayoutRun,
    /// A write to GitHub or Cloudflare.
    GithubOrCloudflareWrite,
}

impl EffectKind {
    /// Every kind, in the order the plan lists them.
    pub const ALL: [EffectKind; 12] = [
        EffectKind::WhatsappOffer,
        EffectKind::WhatsappNotice,
        EffectKind::EmailSend,
        EffectKind::PreviewLinkSend,
        EffectKind::PayfastCharge,
        EffectKind::PayfastRefund,
        EffectKind::WebsiteLive,
        EffectKind::DomainBuy,
        EffectKind::PostSchedule,
        EffectKind::ReviewReplyPost,
        EffectKind::PayoutRun,
        EffectKind::GithubOrCloudflareWrite,
    ];

    /// The stored name (`ss_test_effects.kind`).
    pub fn as_str(self) -> &'static str {
        match self {
            EffectKind::WhatsappOffer => "whatsapp_offer",
            EffectKind::WhatsappNotice => "whatsapp_notice",
            EffectKind::EmailSend => "email_send",
            EffectKind::PreviewLinkSend => "preview_link_send",
            EffectKind::PayfastCharge => "payfast_charge",
            EffectKind::PayfastRefund => "payfast_refund",
            EffectKind::WebsiteLive => "website_live",
            EffectKind::DomainBuy => "domain_buy",
            EffectKind::PostSchedule => "post_schedule",
            EffectKind::ReviewReplyPost => "review_reply_post",
            EffectKind::PayoutRun => "payout_run",
            EffectKind::GithubOrCloudflareWrite => "github_or_cloudflare_write",
        }
    }

    /// Read a stored name back.
    pub fn parse(text: &str) -> Option<EffectKind> {
        EffectKind::ALL.into_iter().find(|k| k.as_str() == text)
    }

    /// The Phase 2 effect this kind is decided as: a message to a person is a send, money moving is
    /// a charge, and putting something where the public can see it is a publish. The decision does
    /// not depend on the value today (all four follow the same two switches).
    pub fn effect(self) -> Effect {
        match self {
            EffectKind::WhatsappOffer
            | EffectKind::WhatsappNotice
            | EffectKind::EmailSend
            | EffectKind::PreviewLinkSend => Effect::SendWhatsapp,
            EffectKind::PayfastCharge
            | EffectKind::PayfastRefund
            | EffectKind::DomainBuy
            | EffectKind::PayoutRun => Effect::Charge,
            EffectKind::WebsiteLive
            | EffectKind::PostSchedule
            | EffectKind::ReviewReplyPost
            | EffectKind::GithubOrCloudflareWrite => Effect::PublishLive,
        }
    }
}

/// What test mode never stops: access. An admin who cannot sign in cannot switch test mode off, and
/// a health check that is faked proves nothing. These are not [`EffectKind`]s, and none of the code
/// that does them calls the guard (a source scan pins that).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// The e-mailed link that signs an admin in.
    SignInLink,
    /// A one-time sign-in code (e-mail or WhatsApp).
    SignInCode,
    /// The e-mail that invites a new admin.
    InviteEmail,
    /// A check that an outside account still works.
    HealthCheck,
}

impl Access {
    /// Every access kind.
    pub const ALL: [Access; 4] = [
        Access::SignInLink,
        Access::SignInCode,
        Access::InviteEmail,
        Access::HealthCheck,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_twelve_kinds_with_unique_names_that_read_back() {
        let mut names: Vec<_> = EffectKind::ALL.iter().map(|k| k.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 12);
        for kind in EffectKind::ALL {
            assert_eq!(EffectKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(EffectKind::parse("whatsapp"), None);
    }

    #[test]
    fn every_kind_maps_to_its_phase_two_effect() {
        // Messages to a person are sends, money moving is a charge, putting something where the
        // public can see it is a publish. All twelve mappings, so none can drift unnoticed.
        let want: [(EffectKind, Effect); 12] = [
            (EffectKind::WhatsappOffer, Effect::SendWhatsapp),
            (EffectKind::WhatsappNotice, Effect::SendWhatsapp),
            (EffectKind::EmailSend, Effect::SendWhatsapp),
            (EffectKind::PreviewLinkSend, Effect::SendWhatsapp),
            (EffectKind::PayfastCharge, Effect::Charge),
            (EffectKind::PayfastRefund, Effect::Charge),
            (EffectKind::DomainBuy, Effect::Charge),
            (EffectKind::PayoutRun, Effect::Charge),
            (EffectKind::WebsiteLive, Effect::PublishLive),
            (EffectKind::PostSchedule, Effect::PublishLive),
            (EffectKind::ReviewReplyPost, Effect::PublishLive),
            (EffectKind::GithubOrCloudflareWrite, Effect::PublishLive),
        ];
        assert_eq!(want.len(), EffectKind::ALL.len());
        for (kind, effect) in want {
            assert_eq!(kind.effect(), effect, "{kind:?}");
        }
    }
}
