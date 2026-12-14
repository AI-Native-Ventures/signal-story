//! Phase 6 language: which language a person reads, which WhatsApp template goes to them, and the
//! English gloss of a message.
//!
//! This module only READS a person's language. Phase 4 stores a client's choice
//! (`ss_client_prefs.language`) and Phase 5 an entrepreneur's (`ss_entrepreneurs.language`); the
//! adapter over those tables is Task 39. No Phase 6 table holds a person's language and no Phase 6
//! route changes it. The one switch this area owns, `messages.read_english_with_original`, is a
//! Phase 6 setting changed through the Phase 1 settings route, so it is versioned and logged
//! like every other setting.
//!
//! The server does no AI and does not detect a language: a message is taken to be written in its
//! sender's chosen language. The English reading is written by an agent job (Task 33) and stored
//! through [`gloss::store`].
//!
//! Cost shape: one keyed read of the template table per send ([`template_for`]); gloss reads are
//! by a list of at most 50 message ids.

use std::sync::Arc;

use axum::Router;
use sqlx::PgPool;

/// The routes: the French summary and the gloss read.
pub mod api;
/// Store and read the English gloss of a message.
pub mod gloss;
/// Where a person's language comes from.
pub mod source;
/// Which WhatsApp template a send uses, and the French summary.
pub mod templates;

pub use gloss::{GlossError, GlossItem};
pub use source::{LanguageSource, NoAnswer, Subject};
pub use templates::{
    template_for, FrenchSummary, SyncedTemplates, TemplateChoice, TemplateRegistry, TemplateStatus,
};

/// A language Signal Story speaks to people in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Lang {
    /// English, the language of everything the admin app shows.
    En,
    /// French, for portals and WhatsApp templates Meta has approved in French.
    Fr,
}

impl Lang {
    /// The code stored in the database and sent over the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Fr => "fr",
        }
    }

    /// Read a stored code. Anything but `en` or `fr` is `None`.
    pub fn parse(text: &str) -> Option<Lang> {
        match text {
            "en" => Some(Lang::En),
            "fr" => Some(Lang::Fr),
            _ => None,
        }
    }
}

/// Why a language question could not be answered. The caller must not turn this into English: a
/// failure to ask is not an answer.
#[derive(Debug, thiserror::Error)]
pub enum LanguageError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// The activity line for a fall back could not be recorded.
    #[error("activity log error: {0}")]
    Activity(#[from] crate::ss::activity::ActivityError),
}

/// The language of `subject`: what the source says, or English when it has no answer.
///
/// A source that fails is an error, not English: sending English to someone who chose French
/// because a database read failed would be a silent wrong answer.
pub async fn get(source: &dyn LanguageSource, subject: Subject) -> Result<Lang, LanguageError> {
    Ok(source.language_of(subject).await?.unwrap_or(Lang::En))
}

/// What the language routes share.
#[derive(Clone)]
pub struct LangState {
    /// The restricted `ss_app` pool.
    pub pool: PgPool,
    /// Where a person's language comes from (the real adapter is Task 39).
    pub source: Arc<dyn LanguageSource>,
}

/// The admin routes of this area.
pub fn routes(pool: PgPool) -> Router {
    api::router(LangState {
        pool,
        source: Arc::new(NoAnswer),
    })
}

#[cfg(test)]
mod templates_fr_tests;

#[cfg(test)]
mod tests {
    use super::source::FakeLanguageSource;
    use super::*;
    use uuid::Uuid;

    fn client(n: u128) -> Subject {
        Subject::Client(Uuid::from_u128(n))
    }

    fn entrepreneur(n: u128) -> Subject {
        Subject::Entrepreneur(Uuid::from_u128(n))
    }

    /// Guard: `get` falls back to English only when the source has no answer, and the source's
    /// answer wins when it has one, for a client and for an entrepreneur.
    #[tokio::test]
    async fn lang_default_is_english_and_the_source_wins_when_it_answers() {
        let source = FakeLanguageSource::default();
        assert_eq!(get(&source, client(1)).await.unwrap(), Lang::En);
        source.set(client(1), Lang::Fr);
        assert_eq!(get(&source, client(1)).await.unwrap(), Lang::Fr);
        // The owner's language is not the entrepreneur's.
        assert_eq!(get(&source, entrepreneur(1)).await.unwrap(), Lang::En);
        source.set(entrepreneur(1), Lang::Fr);
        assert_eq!(get(&source, entrepreneur(1)).await.unwrap(), Lang::Fr);
        source.set(client(1), Lang::En);
        assert_eq!(get(&source, client(1)).await.unwrap(), Lang::En);
    }

    struct Broken;

    #[async_trait::async_trait]
    impl LanguageSource for Broken {
        async fn language_of(&self, _: Subject) -> Result<Option<Lang>, LanguageError> {
            Err(LanguageError::Database(sqlx::Error::PoolClosed))
        }
    }

    /// Guard: a source that fails is an error. Without it a broken read would speak English to
    /// someone who chose French.
    #[tokio::test]
    async fn lang_a_failing_source_is_an_error_never_english() {
        assert!(get(&Broken, client(1)).await.is_err());
    }

    #[test]
    fn lang_codes_round_trip() {
        for lang in [Lang::En, Lang::Fr] {
            assert_eq!(Lang::parse(lang.as_str()), Some(lang));
        }
        for bad in ["", "EN", "fr-FR", "zu"] {
            assert_eq!(Lang::parse(bad), None, "{bad:?}");
        }
    }
}
