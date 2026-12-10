//! Which WhatsApp template a send uses, and the French summary the Messages settings screen shows.
//!
//! French is sent only through a template Meta has approved in French. Free text is never sent to
//! a business (WhatsApp only allows it inside a 24 hour window the business opened), so when the
//! French template is not approved the send uses the English template instead and the activity
//! log says so.
//!
//! Naming: the French template of an English template `offer` is `offer_fr`, in Meta's language
//! `fr`. The state comes from Colony's Meta sync (`whatsapp_templates`) through
//! [`TemplateRegistry`]; the real adapter is [`SyncedTemplates`].
//!
//! Cost shape: [`template_for`] is one keyed read of the synced templates per send, plus one
//! activity line when it falls back. [`TemplateRegistry::french_summary`] is one grouped query
//! over a few dozen rows.

use async_trait::async_trait;
use buzz_core::tenant::SS_COMMUNITY_ID;
use serde_json::json;
use sqlx::PgPool;

use super::{Lang, LanguageError};
use crate::ss::activity::{self, Actor, Entry, Target};

/// What Meta says about a template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateStatus {
    /// Meta approved it: it may be sent.
    Approved,
    /// Meta has not decided yet.
    InReview,
    /// Meta refused it, paused it or turned it off.
    Rejected,
}

impl TemplateStatus {
    /// Read Meta's status text (any case). Anything that is not an approval or a wait is a refusal.
    pub fn from_meta(text: &str) -> TemplateStatus {
        match text.trim().to_ascii_uppercase().as_str() {
            "APPROVED" => TemplateStatus::Approved,
            "PENDING" | "IN_REVIEW" | "IN_APPEAL" | "SUBMITTED" => TemplateStatus::InReview,
            _ => TemplateStatus::Rejected,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            TemplateStatus::Approved => "approved",
            TemplateStatus::InReview => "in_review",
            TemplateStatus::Rejected => "rejected",
        }
    }
}

/// How many English templates have an approved French one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrenchSummary {
    /// English templates with an approved French template.
    pub approved: i64,
    /// English templates.
    pub total: i64,
}

/// What Meta approved, as the template registry knows it.
#[async_trait]
pub trait TemplateRegistry: Send + Sync {
    /// The status of the French template called `name` (for example `offer_fr`), or `None` when
    /// it was never synced.
    async fn french_status(&self, name: &str) -> Result<Option<TemplateStatus>, LanguageError>;

    /// How many English templates have an approved French one.
    async fn french_summary(&self) -> Result<FrenchSummary, LanguageError>;
}

/// The registry over Colony's Meta sync (`whatsapp_templates`) for the Signal Story community.
#[derive(Clone)]
pub struct SyncedTemplates {
    pool: PgPool,
}

impl SyncedTemplates {
    /// Read the templates through `pool`.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl TemplateRegistry for SyncedTemplates {
    async fn french_status(&self, name: &str) -> Result<Option<TemplateStatus>, LanguageError> {
        let mut conn = self.pool.acquire().await?;
        let status =
            buzz_db::ss_p6::language::template_status(&mut conn, SS_COMMUNITY_ID, name).await?;
        Ok(status.as_deref().map(TemplateStatus::from_meta))
    }

    async fn french_summary(&self) -> Result<FrenchSummary, LanguageError> {
        let mut conn = self.pool.acquire().await?;
        let (total, approved) =
            buzz_db::ss_p6::language::french_counts(&mut conn, SS_COMMUNITY_ID).await?;
        Ok(FrenchSummary { approved, total })
    }
}

/// The template a send will use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateChoice {
    /// The template name to send.
    pub name: String,
    /// The language of that template.
    pub lang: Lang,
    /// French was wanted, Meta has not approved it, and the English template is used instead.
    pub fell_back: bool,
}

/// The name of the French template for an English template.
pub fn french_name(kind: &str) -> String {
    format!("{kind}_fr")
}

/// The template to send `kind` (the English template's name) to a person who reads `lang`.
///
/// French only when the registry says Meta approved `<kind>_fr`. Otherwise the English template,
/// with `fell_back` set and the activity line `template.fell_back_to_english`. A registry or log
/// failure is an error: the send is not made in a language nobody chose.
pub async fn template_for(
    registry: &dyn TemplateRegistry,
    pool: &PgPool,
    kind: &str,
    lang: Lang,
) -> Result<TemplateChoice, LanguageError> {
    if lang == Lang::En {
        return Ok(TemplateChoice {
            name: kind.to_owned(),
            lang: Lang::En,
            fell_back: false,
        });
    }
    let french = french_name(kind);
    let status = registry.french_status(&french).await?;
    if status == Some(TemplateStatus::Approved) {
        return Ok(TemplateChoice {
            name: french,
            lang: Lang::Fr,
            fell_back: false,
        });
    }
    let mut tx = pool.begin().await?;
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::system(),
            action: "template.fell_back_to_english",
            target: Target::new("template", kind),
            details: json!({
                "template": kind,
                "wanted": "fr",
                "frenchStatus": status.map_or("missing", TemplateStatus::as_str),
            }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(TemplateChoice {
        name: kind.to_owned(),
        lang: Lang::En,
        fell_back: true,
    })
}

/// A registry the test fills in.
#[cfg(test)]
#[derive(Debug, Default)]
pub struct FakeTemplateRegistry {
    statuses: std::sync::Mutex<std::collections::HashMap<String, TemplateStatus>>,
    total: std::sync::atomic::AtomicI64,
}

#[cfg(test)]
impl FakeTemplateRegistry {
    /// Say what Meta decided about the French template of English template `kind`.
    pub fn set_french(&self, kind: &str, status: TemplateStatus) {
        self.statuses
            .lock()
            .expect("the fake registry lock")
            .insert(french_name(kind), status);
    }

    /// Say how many English templates there are.
    pub fn set_total(&self, total: i64) {
        self.total.store(total, std::sync::atomic::Ordering::SeqCst);
    }
}

#[cfg(test)]
#[async_trait]
impl TemplateRegistry for FakeTemplateRegistry {
    async fn french_status(&self, name: &str) -> Result<Option<TemplateStatus>, LanguageError> {
        Ok(self
            .statuses
            .lock()
            .expect("the fake registry lock")
            .get(name)
            .copied())
    }

    async fn french_summary(&self) -> Result<FrenchSummary, LanguageError> {
        let approved = self
            .statuses
            .lock()
            .expect("the fake registry lock")
            .values()
            .filter(|s| **s == TemplateStatus::Approved)
            .count() as i64;
        Ok(FrenchSummary {
            approved,
            total: self.total.load(std::sync::atomic::Ordering::SeqCst),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_status_text_maps_to_three_states() {
        assert_eq!(
            TemplateStatus::from_meta("APPROVED"),
            TemplateStatus::Approved
        );
        assert_eq!(
            TemplateStatus::from_meta(" approved "),
            TemplateStatus::Approved
        );
        assert_eq!(
            TemplateStatus::from_meta("PENDING"),
            TemplateStatus::InReview
        );
        assert_eq!(
            TemplateStatus::from_meta("IN_APPEAL"),
            TemplateStatus::InReview
        );
        for refused in ["REJECTED", "PAUSED", "DISABLED", "", "SOMETHING_NEW"] {
            assert_eq!(
                TemplateStatus::from_meta(refused),
                TemplateStatus::Rejected,
                "{refused}"
            );
        }
    }

    #[test]
    fn the_french_name_is_the_english_name_with_fr() {
        assert_eq!(french_name("offer"), "offer_fr");
    }
}
