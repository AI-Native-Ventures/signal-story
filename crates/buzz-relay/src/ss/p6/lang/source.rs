//! Where a person's language comes from.
//!
//! Phase 4 stores a client's choice and Phase 5 an entrepreneur's. This task only reads it,
//! through [`LanguageSource`]. The adapter over the real tables is Task 39; until it is wired the
//! routes use [`NoAnswer`], which never answers, and tests use `FakeLanguageSource`.

use async_trait::async_trait;
use uuid::Uuid;

use super::{Lang, LanguageError};

/// Whose language is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Subject {
    /// A client: the business id.
    Client(Uuid),
    /// An entrepreneur: their id. The owner of a client they look after is a different subject.
    Entrepreneur(Uuid),
}

/// A person's chosen language, if the source has one.
#[async_trait]
pub trait LanguageSource: Send + Sync {
    /// `Some(lang)` when the person chose one, `None` when the source has no answer (the caller
    /// then speaks English). A failure to ask is an error, never `None`.
    async fn language_of(&self, subject: Subject) -> Result<Option<Lang>, LanguageError>;
}

/// The source of a database that has no language adapter yet: it never answers.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoAnswer;

#[async_trait]
impl LanguageSource for NoAnswer {
    async fn language_of(&self, _subject: Subject) -> Result<Option<Lang>, LanguageError> {
        Ok(None)
    }
}

/// A source the test fills in.
#[cfg(test)]
#[derive(Debug, Default)]
pub struct FakeLanguageSource {
    answers: std::sync::Mutex<std::collections::HashMap<Subject, Lang>>,
}

#[cfg(test)]
impl FakeLanguageSource {
    /// Record that `subject` chose `lang`.
    pub fn set(&self, subject: Subject, lang: Lang) {
        self.answers
            .lock()
            .expect("the fake source lock")
            .insert(subject, lang);
    }
}

#[cfg(test)]
#[async_trait]
impl LanguageSource for FakeLanguageSource {
    async fn language_of(&self, subject: Subject) -> Result<Option<Lang>, LanguageError> {
        Ok(self
            .answers
            .lock()
            .expect("the fake source lock")
            .get(&subject)
            .copied())
    }
}
