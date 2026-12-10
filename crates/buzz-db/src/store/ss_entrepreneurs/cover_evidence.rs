//! Cover day evidence: the one writer of `ss_cover_days`.
//!
//! A person who covers for someone away earns for each (day, business) on which they have
//! evidence: a call they recorded, a chat reply to the client, a change they made. Tasks 30 and 32
//! call [`note`] when they see such an event. A day counts once however much evidence there is, so
//! [`note`] is safe to call again for the same day, and safe to call from two requests at once.
//!
//! Cost shape: one read of `ss_support_assignments` by business (a handful of rows, through its
//! indexes) to find who is being covered, one advisory lock, one read of one
//! (day, business, cover) key through `ss_cover_days_live_idx` and at most one insert, whose
//! trigger repeats that key read. About six index probes, whatever the size of the table.

use chrono::NaiveDate;
use sqlx::{Connection, PgConnection};
use uuid::Uuid;

/// What kind of evidence a cover day rests on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoverKind {
    /// The cover person recorded a call.
    Call,
    /// The cover person made a change for the client.
    Change,
    /// The cover person answered the client's question in chat.
    Question,
}

impl CoverKind {
    /// The text stored in `ss_cover_days.kind`.
    pub fn as_str(self) -> &'static str {
        match self {
            CoverKind::Call => "call",
            CoverKind::Change => "change",
            CoverKind::Question => "question",
        }
    }
}

/// Note that `cover` did something for `business` on `day` that counts as covering.
///
/// Who is being covered comes from the open cover assignment of that business on that day (the
/// `ss_support_assignments` row of kind `cover` for `cover`). When `cover` is not covering anyone
/// for that business on that day, nothing is written and the result is `None`: ordinary work
/// is not cover. Otherwise the result is the new row's id, or `None` when the day was already
/// noted for this person and business.
///
/// `day` is the Johannesburg day. `evidence_ref` is the id of the call attempt, change or message.
pub async fn note(
    conn: &mut PgConnection,
    day: NaiveDate,
    business: Uuid,
    cover: Uuid,
    kind: CoverKind,
    evidence_ref: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    let covers_for: Option<Uuid> = sqlx::query_scalar(
        "SELECT covers_for FROM ss_support_assignments \
         WHERE business_id = $1 AND kind = 'cover' AND entrepreneur_id = $2 \
           AND from_at < (($3::date + 1)::timestamp AT TIME ZONE 'Africa/Johannesburg') \
           AND (to_at IS NULL OR to_at > ($3::date::timestamp AT TIME ZONE 'Africa/Johannesburg')) \
         ORDER BY from_at DESC LIMIT 1",
    )
    .bind(business)
    .bind(cover)
    .bind(day)
    .fetch_optional(&mut *conn)
    .await?;
    match covers_for {
        Some(covers_for) => {
            note_for(conn, day, business, cover, covers_for, kind, evidence_ref).await
        }
        None => Ok(None),
    }
}

/// [`note`] when the caller already knows whom `cover` is covering for.
///
/// Locking: the (day, business, cover) advisory lock is a transaction lock. On a bare connection
/// this function opens its own transaction and the lock is released when it returns. Inside a
/// caller's transaction it runs in a savepoint, and releasing a savepoint does NOT release the
/// lock: it is held until the caller's own transaction commits or rolls back. A caller already in
/// a transaction should therefore call this late in it, and never while holding a lock that
/// another path takes after this one (two paths taking the same two locks in opposite orders can
/// deadlock).
pub async fn note_for(
    conn: &mut PgConnection,
    day: NaiveDate,
    business: Uuid,
    cover: Uuid,
    covers_for: Uuid,
    kind: CoverKind,
    evidence_ref: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    // The lock is a transaction lock, so lock and insert must share one transaction: on a bare
    // connection each statement would be its own transaction and the lock would be gone before the
    // insert. `begin` makes a transaction here, or a savepoint when the caller already has one.
    // Same key as the insert trigger, so two callers for one (day, business, cover) are served one
    // after the other and the second one finds the first one's row.
    let mut tx = conn.begin().await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended( \
             'ss_cover_days:' || $1::date::text || ':' || $2::uuid::text || ':' || $3::uuid::text, 0))",
    )
    .bind(day)
    .bind(business)
    .bind(cover)
    .execute(&mut *tx)
    .await?;
    let noted = sqlx::query_scalar(
        "INSERT INTO ss_cover_days \
             (day, business_id, cover_entrepreneur_id, covers_for_entrepreneur_id, kind, evidence_ref) \
         SELECT $1::date, $2::uuid, $3::uuid, $4::uuid, $5::text, $6::uuid \
         WHERE NOT EXISTS ( \
             SELECT 1 FROM ss_cover_days c \
             WHERE c.day = $1::date AND c.business_id = $2::uuid \
               AND c.cover_entrepreneur_id = $3::uuid AND c.reverses_id IS NULL \
               AND NOT EXISTS (SELECT 1 FROM ss_cover_days r WHERE r.reverses_id = c.id)) \
         RETURNING id",
    )
    .bind(day)
    .bind(business)
    .bind(cover)
    .bind(covers_for)
    .bind(kind.as_str())
    .bind(evidence_ref)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(noted)
}

#[cfg(test)]
mod tests {
    use super::CoverKind;

    #[test]
    fn kinds_are_the_texts_the_table_checks() {
        assert_eq!(CoverKind::Call.as_str(), "call");
        assert_eq!(CoverKind::Change.as_str(), "change");
        assert_eq!(CoverKind::Question.as_str(), "question");
    }
}
