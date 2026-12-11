//! The English gloss of a message: store it (Task 33's job writes it) and read it back with the
//! original beside it.
//!
//! The text is an agent's words: it is stored and shown as text. Nothing here parses it or acts on
//! it, so an instruction inside a gloss is only ever text on a screen.
//!
//! Which messages are English: a message with a gloss row of language `en` (the rule that makes
//! gloss jobs records English as `en` with no text), or, when it has no row, a message whose
//! sender's source answer is English. A French message whose job has not finished yet has
//! `english: null` and `sameAsOriginal: false`, so the screen shows the original only.
//!
//! Cost shape: one statement for at most [`MAX_IDS`] ids (primary key probes), one source answer
//! for the thread's business.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::source::{LanguageSource, Subject};
use super::{Lang, LanguageError};

/// The most message ids one read takes.
pub const MAX_IDS: usize = buzz_db::ss_p6::language::MAX_GLOSS_IDS;

/// The longest English text stored for one message (the column's check).
pub const MAX_ENGLISH_CHARS: usize = 20_000;

/// One message with its English reading beside the original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlossItem {
    /// The message.
    pub message_id: Uuid,
    /// What was written.
    pub original: String,
    /// The English reading. `None` while the job has not finished.
    pub english: Option<String>,
    /// The message is English already: the English is the original.
    pub same_as_original: bool,
}

/// Why a gloss could not be stored or read.
#[derive(Debug, thiserror::Error)]
pub enum GlossError {
    /// Nothing, or more than [`MAX_IDS`], was asked for.
    #[error("ask for between 1 and {MAX_IDS} messages")]
    BadCount,
    /// The English text is empty or longer than [`MAX_ENGLISH_CHARS`].
    #[error("the English text must be between 1 and {MAX_ENGLISH_CHARS} characters")]
    BadText,
    /// No message has that id.
    #[error("no such message")]
    NoSuchMessage,
    /// The language question failed.
    #[error(transparent)]
    Language(#[from] LanguageError),
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// Store the English reading of a message. `english` is the agent's text for a French message;
/// for a message written in English it is ignored and the row only records the language. Storing
/// again for the same message replaces the reading (the job was run again).
pub async fn store(
    pool: &PgPool,
    message_id: Uuid,
    lang: Lang,
    english: Option<&str>,
    job_id: Option<Uuid>,
    now: DateTime<Utc>,
) -> Result<(), GlossError> {
    let text = match (lang, english) {
        (Lang::En, _) | (_, None) => None,
        (Lang::Fr, Some(text)) => {
            let text = text.trim();
            if text.is_empty() || text.chars().count() > MAX_ENGLISH_CHARS {
                return Err(GlossError::BadText);
            }
            Some(text)
        }
    };
    let mut conn = pool.acquire().await?;
    buzz_db::ss_p6::language::put_gloss(&mut conn, message_id, lang.as_str(), text, job_id, now)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(db) if db.is_foreign_key_violation() => GlossError::NoSuchMessage,
            _ => GlossError::Database(e),
        })?;
    Ok(())
}

/// The messages of `thread_id` among `ids`, in the order asked, with their English beside them.
/// An id that is not in the thread is left out.
pub async fn read(
    pool: &PgPool,
    source: &dyn LanguageSource,
    thread_id: Uuid,
    ids: &[Uuid],
) -> Result<Vec<GlossItem>, GlossError> {
    if ids.is_empty() || ids.len() > MAX_IDS {
        return Err(GlossError::BadCount);
    }
    let rows = {
        let mut conn = pool.acquire().await?;
        buzz_db::ss_p6::language::glosses(&mut conn, thread_id, ids).await?
    };
    // One answer per business (a thread has one), asked only when some message has no row.
    let mut answers: HashMap<Uuid, Option<Lang>> = HashMap::new();
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let lang = match row.lang.as_deref() {
            Some(code) => Lang::parse(code),
            None => match answers.get(&row.business_id) {
                Some(answer) => *answer,
                None => {
                    let answer = source.language_of(Subject::Client(row.business_id)).await?;
                    answers.insert(row.business_id, answer);
                    answer
                }
            },
        };
        let same = lang == Some(Lang::En);
        items.push(GlossItem {
            message_id: row.message_id,
            english: if same {
                Some(row.original.clone())
            } else {
                row.english
            },
            original: row.original,
            same_as_original: same,
        });
    }
    Ok(items)
}
