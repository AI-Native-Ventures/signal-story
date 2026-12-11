//! Phase 6 language: the English gloss of a message (`ss_message_gloss`) and what the WhatsApp
//! template table says about French templates.
//!
//! Cost shape: [`glosses`] reads at most 50 message ids a call, each one a primary key probe of
//! `ss_messages` and one of `ss_message_gloss`, whatever the two tables hold. [`put_gloss`] is one
//! upsert by primary key. [`template_status`] and [`french_counts`] read the templates of the one
//! Signal Story community (a few dozen rows: Colony's Meta sync) with one range scan of its
//! primary key prefix each.

use chrono::{DateTime, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

/// The most message ids one gloss read takes.
pub const MAX_GLOSS_IDS: usize = 50;

/// One requested message with its gloss, if any.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct GlossRow {
    /// The message.
    pub message_id: Uuid,
    /// The business the message is about (its thread's business).
    pub business_id: Uuid,
    /// What was written, as stored.
    pub original: String,
    /// The language the message was taken to be in (`en` or `fr`), when a gloss row exists.
    pub lang: Option<String>,
    /// The English reading, once the job has written it.
    pub english: Option<String>,
}

/// The messages of `thread_id` among `ids` (at most [`MAX_GLOSS_IDS`]), in the order asked, each
/// with its gloss row when there is one. An id that is not in this thread is left out.
pub async fn glosses(
    conn: &mut PgConnection,
    thread_id: Uuid,
    ids: &[Uuid],
) -> Result<Vec<GlossRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT m.id AS message_id, m.business_id, m.body AS original, g.lang, g.english \
         FROM unnest($2::uuid[]) WITH ORDINALITY AS i (id, ord) \
         JOIN ss_messages m ON m.id = i.id AND m.thread_id = $1 \
         LEFT JOIN ss_message_gloss g ON g.message_id = m.id \
         ORDER BY i.ord",
    )
    .bind(thread_id)
    .bind(ids)
    .fetch_all(&mut *conn)
    .await
}

/// Store the English reading of a message. A second write for the same message replaces the
/// first (the gloss is run again) and keeps its first `created_at`. `english` is `None` for a
/// message written in English or while the job has not finished.
pub async fn put_gloss(
    conn: &mut PgConnection,
    message_id: Uuid,
    lang: &str,
    english: Option<&str>,
    job_id: Option<Uuid>,
    at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_message_gloss (message_id, lang, english, job_id, created_at) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (message_id) DO UPDATE \
         SET lang = EXCLUDED.lang, english = EXCLUDED.english, job_id = EXCLUDED.job_id",
    )
    .bind(message_id)
    .bind(lang)
    .bind(english)
    .bind(job_id)
    .bind(at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The Meta status text of the French template named `name` (`offer_fr`), upper case, or `None`
/// when no such template was synced. An approved row wins when the same name is on two accounts.
pub async fn template_status(
    conn: &mut PgConnection,
    community_id: Uuid,
    name: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT upper(status) FROM whatsapp_templates \
         WHERE community_id = $1 AND name = $2 AND language ILIKE 'fr%' \
         ORDER BY (upper(status) = 'APPROVED') DESC LIMIT 1",
    )
    .bind(community_id)
    .bind(name)
    .fetch_optional(&mut *conn)
    .await
}

/// How many English templates there are, and how many of them have an approved French one
/// (`<name>_fr`). One grouped query over the community's templates.
pub async fn french_counts(
    conn: &mut PgConnection,
    community_id: Uuid,
) -> Result<(i64, i64), sqlx::Error> {
    sqlx::query_as(
        "WITH english AS ( \
             SELECT DISTINCT name FROM whatsapp_templates \
             WHERE community_id = $1 AND language ILIKE 'en%'), \
         french AS ( \
             SELECT DISTINCT name FROM whatsapp_templates \
             WHERE community_id = $1 AND language ILIKE 'fr%' AND upper(status) = 'APPROVED') \
         SELECT count(*), count(f.name) \
         FROM english e LEFT JOIN french f ON f.name = e.name || '_fr'",
    )
    .bind(community_id)
    .fetch_one(&mut *conn)
    .await
}
