//! Signal Story activity lines on the same hash chain as every other audit entry.
//!
//! A line is appended inside the caller's transaction, so the change it describes and its line
//! commit or roll back together. The chain, its per-community lock and its hash are the ones
//! [`crate::AuditService`] uses; the activity columns (migration 1003) are part of the hash.

use sqlx::{PgConnection, PgPool, Row};
use uuid::Uuid;

use buzz_core::CommunityId;

use crate::{
    action::AuditAction,
    entry::{ActivityFields, AuditEntry},
    error::AuditError,
    hash::{compute_hash, to_storage_precision},
    service::{lock_key, row_to_audit_entry},
};

/// Rows read per round trip by [`verify_chain`]: memory stays flat however long the chain is.
const VERIFY_BATCH: i64 = 1000;

/// Input for [`append_activity`].
#[derive(Debug, Clone, PartialEq)]
pub struct NewActivityEntry {
    /// The community whose chain gets the line. Server-resolved, like every community id here.
    pub community_id: CommunityId,
    /// Dotted action name, for example `admin.signed_in`.
    pub action: String,
    /// Who did it and to what.
    pub fields: ActivityFields,
    /// What the action carried. Never a secret: it is stored verbatim and shown to admins.
    pub detail: serde_json::Value,
}

/// Append one activity line to the community's chain inside the caller's transaction and return
/// the new row's `id`.
///
/// Cost shape: one advisory lock, one primary-key lookup for the chain head, one insert.
///
/// The per-community chain lock is a transaction lock: it is held until the caller commits or
/// rolls back, and it is the same lock `AuditService::log` takes, so the two never interleave.
/// Callers should therefore record last, right before they commit, so the lock is held briefly
/// and no other lock is taken while holding it. `conn` must be in a READ COMMITTED transaction
/// (the default): a snapshot older than the lock would not see the head and the insert would
/// fail on the primary key instead of corrupting the chain.
pub async fn append_activity(
    conn: &mut PgConnection,
    entry: NewActivityEntry,
) -> Result<i64, AuditError> {
    let community_id = *entry.community_id.as_uuid();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(lock_key(&community_id))
        .execute(&mut *conn)
        .await?;

    // One round trip: the chain head (if any) and the database clock. The line's time comes from
    // the database, not the relay, so two relay machines with different clocks still stamp lines
    // in commit order (the lock is held to commit), which keeps keyset pages stable.
    let head = sqlx::query(
        "SELECT h.seq, h.hash, h.created_at AS prev_at, clock_timestamp() AS now \
         FROM (SELECT 1) one \
         LEFT JOIN LATERAL ( \
             SELECT seq, hash, created_at FROM audit_log WHERE community_id = $1 ORDER BY seq DESC LIMIT 1 \
         ) h ON true",
    )
    .bind(community_id)
    .fetch_one(&mut *conn)
    .await?;
    let prev_seq: i64 = head.get::<Option<i64>, _>("seq").unwrap_or(0);
    let prev_hash: Option<Vec<u8>> = head.get("hash");
    let now: chrono::DateTime<chrono::Utc> = head.get("now");
    // Never earlier than the line before it, even if the database clock was stepped back.
    let prev_at: Option<chrono::DateTime<chrono::Utc>> = head.get("prev_at");
    let stamped = prev_at.map_or(now, |prev| prev.max(now));

    let mut audit_entry = AuditEntry {
        community_id,
        seq: prev_seq + 1,
        hash: Vec::new(),
        prev_hash,
        action: AuditAction::Activity(entry.action),
        actor_pubkey: None,
        object_id: None,
        detail: entry.detail,
        // The database clock, read after the lock: created_at never runs backwards along the chain.
        created_at: to_storage_precision(stamped),
        activity: Some(entry.fields),
    };
    audit_entry.hash = compute_hash(&audit_entry)?.to_vec();
    let fields = audit_entry
        .activity
        .as_ref()
        .expect("activity fields were set above");

    let id: i64 = sqlx::query_scalar(
        "INSERT INTO audit_log \
             (community_id, seq, hash, prev_hash, action, detail, created_at, \
              actor_kind, actor_id, owner_admin_id, target_kind, target_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
         RETURNING id",
    )
    .bind(audit_entry.community_id)
    .bind(audit_entry.seq)
    .bind(&audit_entry.hash)
    .bind(audit_entry.prev_hash.as_deref())
    .bind(audit_entry.action.as_str())
    .bind(&audit_entry.detail)
    .bind(audit_entry.created_at)
    .bind(&fields.actor_kind)
    .bind(fields.actor_id.as_deref())
    .bind(fields.owner_admin_id)
    .bind(&fields.target_kind)
    .bind(&fields.target_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(id)
}

/// Verify one community's whole chain, activity columns included. Returns how many entries were
/// checked (`0` for an empty chain). Fails with the sequence number of the first entry whose hash
/// does not match its row, whose `prev_hash` does not match the entry before it, or that follows
/// a gap in `seq`.
///
/// Cost shape: one pass over the chain by primary key, `VERIFY_BATCH` rows per round trip. It is
/// an operator check, not a request path.
pub async fn verify_chain(pool: &PgPool, community: Uuid) -> Result<u64, AuditError> {
    let mut checked: u64 = 0;
    let mut last: Option<(i64, Vec<u8>)> = None;
    loop {
        let after = last.as_ref().map_or(0, |(seq, _)| *seq);
        let rows = sqlx::query(
            "SELECT community_id, seq, hash, prev_hash, action, actor_pubkey, object_id, detail, \
                    created_at, actor_kind, actor_id, owner_admin_id, target_kind, target_id \
             FROM audit_log WHERE community_id = $1 AND seq > $2 ORDER BY seq ASC LIMIT $3",
        )
        .bind(community)
        .bind(after)
        .bind(VERIFY_BATCH)
        .fetch_all(pool)
        .await?;
        if rows.is_empty() {
            return Ok(checked);
        }
        for row in &rows {
            let entry = row_to_audit_entry(row)?;
            match &last {
                None => {
                    if entry.seq != 1 || entry.prev_hash.is_some() {
                        return Err(AuditError::ChainViolation { seq: entry.seq });
                    }
                }
                Some((prev_seq, prev_hash)) => {
                    if entry.seq != prev_seq + 1
                        || entry.prev_hash.as_deref() != Some(prev_hash.as_slice())
                    {
                        return Err(AuditError::ChainViolation { seq: entry.seq });
                    }
                }
            }
            if compute_hash(&entry)?.as_slice() != entry.hash.as_slice() {
                return Err(AuditError::HashMismatch { seq: entry.seq });
            }
            last = Some((entry.seq, entry.hash));
            checked += 1;
        }
    }
}
