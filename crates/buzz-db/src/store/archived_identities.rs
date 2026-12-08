//! Community-scoped archived identity persistence (NIP-IA).
//!
//! The `archived_identities` table stores a community-local UI visibility hint for
//! identity pubkeys. Archiving is not a ban: it does not affect membership,
//! relay access, or repository permissions.
//! All pubkey and event ID values are lowercase hex strings.

use buzz_core::CommunityId;
use buzz_datastore_tracing::datastore_span;
use chrono::{DateTime, Utc};
use sqlx::{PgPool, Row as _};

use crate::error::Result;
use crate::Db;

/// A single archived identity record.
#[derive(Debug, Clone)]
pub struct ArchivedIdentity {
    /// 64-char lowercase hex pubkey of the archived identity.
    pub pubkey: String,
    /// Consent path that authorized the archive: `"self"`, `"owner"`, or `"admin"`.
    pub consent_path: String,
    /// 64-char lowercase hex pubkey of the actor that requested the archive.
    pub actor: String,
    /// Optional human-readable archive reason.
    pub reason: Option<String>,
    /// Optional 64-char lowercase hex pubkey replacing this identity.
    pub replaced_by: Option<String>,
    /// Hex event ID of the archive request that created this row.
    pub request_event_id: String,
    /// When the identity was archived.
    pub archived_at: DateTime<Utc>,
}

/// Returns `true` if `pubkey` (64-char hex) is archived in `community_id`.
pub async fn is_archived(pool: &PgPool, community_id: CommunityId, pubkey: &str) -> Result<bool> {
    let mut connection = crate::observability::acquire_writer(
        pool,
        crate::observability::WriterOperation::EventWrite,
    )
    .await?;
    let row =
        sqlx::query("SELECT 1 FROM archived_identities WHERE community_id = $1 AND pubkey = $2")
            .bind(community_id.as_uuid())
            .bind(pubkey)
            .fetch_optional(&mut *connection)
            .await?;
    Ok(row.is_some())
}

/// Archives an identity in `community_id`.
///
/// Returns `true` if the row was inserted, `false` if the identity was already
/// archived in that community. Re-archiving is idempotent and does not mutate
/// the existing row.
#[allow(clippy::too_many_arguments)]
pub async fn archive(
    pool: &PgPool,
    community_id: CommunityId,
    pubkey: &str,
    consent_path: &str,
    actor: &str,
    reason: Option<&str>,
    replaced_by: Option<&str>,
    request_event_id: &str,
) -> Result<bool> {
    let mut connection = crate::observability::acquire_writer(
        pool,
        crate::observability::WriterOperation::EventWrite,
    )
    .await?;
    let result = sqlx::query(
        "INSERT INTO archived_identities \
         (community_id, pubkey, consent_path, actor, reason, replaced_by, request_event_id) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (community_id, pubkey) DO NOTHING",
    )
    .bind(community_id.as_uuid())
    .bind(pubkey)
    .bind(consent_path)
    .bind(actor)
    .bind(reason)
    .bind(replaced_by)
    .bind(request_event_id)
    .execute(&mut *connection)
    .await?;

    Ok(result.rows_affected() > 0)
}

/// Unarchives an identity from `community_id`.
///
/// Returns `true` if a row was deleted, `false` if the identity was not archived
/// in that community.
pub async fn unarchive(pool: &PgPool, community_id: CommunityId, pubkey: &str) -> Result<bool> {
    let mut connection = crate::observability::acquire_writer(
        pool,
        crate::observability::WriterOperation::EventWrite,
    )
    .await?;
    let result =
        sqlx::query("DELETE FROM archived_identities WHERE community_id = $1 AND pubkey = $2")
            .bind(community_id.as_uuid())
            .bind(pubkey)
            .execute(&mut *connection)
            .await?;

    Ok(result.rows_affected() > 0)
}

/// Returns all identities archived in `community_id`, ordered by archive time ascending.
pub async fn list_archived(
    pool: &PgPool,
    community_id: CommunityId,
) -> Result<Vec<ArchivedIdentity>> {
    let mut connection = crate::observability::acquire_writer(
        pool,
        crate::observability::WriterOperation::EventWrite,
    )
    .await?;
    let rows = sqlx::query(
        "SELECT pubkey, consent_path, actor, reason, replaced_by, request_event_id, archived_at \
         FROM archived_identities WHERE community_id = $1 ORDER BY archived_at ASC",
    )
    .bind(community_id.as_uuid())
    .fetch_all(&mut *connection)
    .await?;

    rows.into_iter()
        .map(row_to_archived_identity)
        .collect::<std::result::Result<Vec<_>, sqlx::Error>>()
        .map_err(crate::error::DbError::from)
}

/// Reason recorded on an agent that was archived because its owner is no
/// longer in the company (removed, or left). Only rows carrying this reason are
/// restored when the owner is added back, so an agent someone archived by hand
/// stays archived.
pub const OWNER_DEPARTED_REASON: &str = "owner no longer in company";

/// Most agents handled for one owner in one pass. No real owner comes close;
/// the bound keeps one removal's work finite. A full page means more may
/// remain, and the caller says so instead of reporting success.
pub const OWNER_AGENTS_PASS_LIMIT: i64 = 500;

/// Archives the agents whose recorded owner is `owner_pubkey` (64-char hex) in
/// one statement and returns the pubkeys it archived, oldest agent first.
///
/// `consent_path` is `"admin"` when an admin removed the owner and `"owner"`
/// when the owner left by their own request.
///
/// Left alone: an agent that holds its own relay membership (an admin added it
/// by name, so it does not come and go with its owner) and an agent that is
/// already archived (its existing row, with its own reason, is kept). The
/// second rule also means a repeat pass moves on to agents not yet archived.
pub async fn archive_agents_of_owner(
    pool: &PgPool,
    community_id: CommunityId,
    owner_pubkey: &str,
    consent_path: &str,
    actor: &str,
    request_event_id: &str,
    limit: i64,
) -> Result<Vec<String>> {
    let mut connection = crate::observability::acquire_writer(
        pool,
        crate::observability::WriterOperation::EventWrite,
    )
    .await?;
    let rows = sqlx::query(
        "INSERT INTO archived_identities \
         (community_id, pubkey, consent_path, actor, reason, replaced_by, request_event_id) \
         SELECT u.community_id, encode(u.pubkey, 'hex'), $7::text, $3::text, $4::text, \
                NULL::text, $5::text \
         FROM users u \
         WHERE u.community_id = $1 \
           AND u.agent_owner_pubkey = decode($2::text, 'hex') \
           AND NOT EXISTS ( \
               SELECT 1 FROM relay_members m \
               WHERE m.community_id = u.community_id \
                 AND m.pubkey = encode(u.pubkey, 'hex')) \
           AND NOT EXISTS ( \
               SELECT 1 FROM archived_identities a \
               WHERE a.community_id = u.community_id \
                 AND a.pubkey = encode(u.pubkey, 'hex')) \
         ORDER BY u.created_at, u.pubkey \
         LIMIT $6 \
         ON CONFLICT (community_id, pubkey) DO NOTHING \
         RETURNING pubkey",
    )
    .bind(community_id.as_uuid())
    .bind(owner_pubkey)
    .bind(actor)
    .bind(OWNER_DEPARTED_REASON)
    .bind(request_event_id)
    .bind(limit)
    .bind(consent_path)
    .fetch_all(&mut *connection)
    .await?;

    rows.iter()
        .map(|row| row.try_get::<String, _>("pubkey"))
        .collect::<std::result::Result<Vec<_>, sqlx::Error>>()
        .map_err(crate::error::DbError::from)
}

/// Restores, in one statement, the agents of `owner_pubkey` (64-char hex) that
/// were archived because the owner was no longer in the company, and returns
/// their pubkeys.
///
/// Only rows carrying [`OWNER_DEPARTED_REASON`] are deleted, so an agent
/// archived for any other reason stays archived.
pub async fn restore_agents_of_owner(
    pool: &PgPool,
    community_id: CommunityId,
    owner_pubkey: &str,
    limit: i64,
) -> Result<Vec<String>> {
    let mut connection = crate::observability::acquire_writer(
        pool,
        crate::observability::WriterOperation::EventWrite,
    )
    .await?;
    let rows = sqlx::query(
        "DELETE FROM archived_identities \
         WHERE community_id = $1 \
           AND reason = $3 \
           AND pubkey IN ( \
               SELECT a.pubkey \
               FROM archived_identities a \
               JOIN users u \
                 ON u.community_id = a.community_id \
                AND encode(u.pubkey, 'hex') = a.pubkey \
               WHERE a.community_id = $1 \
                 AND a.reason = $3 \
                 AND u.agent_owner_pubkey = decode($2::text, 'hex') \
               ORDER BY a.archived_at, a.pubkey \
               LIMIT $4) \
         RETURNING pubkey",
    )
    .bind(community_id.as_uuid())
    .bind(owner_pubkey)
    .bind(OWNER_DEPARTED_REASON)
    .bind(limit)
    .fetch_all(&mut *connection)
    .await?;

    rows.iter()
        .map(|row| row.try_get::<String, _>("pubkey"))
        .collect::<std::result::Result<Vec<_>, sqlx::Error>>()
        .map_err(crate::error::DbError::from)
}

fn row_to_archived_identity(
    row: sqlx::postgres::PgRow,
) -> std::result::Result<ArchivedIdentity, sqlx::Error> {
    Ok(ArchivedIdentity {
        pubkey: row.try_get("pubkey")?,
        consent_path: row.try_get("consent_path")?,
        actor: row.try_get("actor")?,
        reason: row.try_get("reason")?,
        replaced_by: row.try_get("replaced_by")?,
        request_event_id: row.try_get("request_event_id")?,
        archived_at: row.try_get("archived_at")?,
    })
}

impl Db {
    /// Returns `true` if `pubkey` (64-char hex) is archived in `community_id`.
    #[datastore_span(name = "is_archived", system = "postgresql")]
    pub async fn is_archived(&self, community_id: CommunityId, pubkey: &str) -> Result<bool> {
        is_archived(&self.pool, community_id, pubkey).await
    }

    /// Archives an identity in `community_id`. Returns `true` if inserted,
    /// `false` if already archived.
    #[allow(clippy::too_many_arguments)]
    #[datastore_span(name = "archive", system = "postgresql")]
    pub async fn archive(
        &self,
        community_id: CommunityId,
        pubkey: &str,
        consent_path: &str,
        actor: &str,
        reason: Option<&str>,
        replaced_by: Option<&str>,
        request_event_id: &str,
    ) -> Result<bool> {
        archive(
            &self.pool,
            community_id,
            pubkey,
            consent_path,
            actor,
            reason,
            replaced_by,
            request_event_id,
        )
        .await
    }

    /// Unarchives an identity from `community_id`. Returns `true` if deleted,
    /// `false` if absent.
    #[datastore_span(name = "unarchive", system = "postgresql")]
    pub async fn unarchive(&self, community_id: CommunityId, pubkey: &str) -> Result<bool> {
        unarchive(&self.pool, community_id, pubkey).await
    }

    /// Returns all identities archived in `community_id`, ordered by archive
    /// time ascending.
    #[datastore_span(name = "list_archived", system = "postgresql")]
    pub async fn list_archived(&self, community_id: CommunityId) -> Result<Vec<ArchivedIdentity>> {
        list_archived(&self.pool, community_id).await
    }

    /// Archives the agents owned by `owner_pubkey` and returns the pubkeys it
    /// archived. See [`archive_agents_of_owner`].
    #[datastore_span(name = "archive_agents_of_owner", system = "postgresql")]
    pub async fn archive_agents_of_owner(
        &self,
        community_id: CommunityId,
        owner_pubkey: &str,
        consent_path: &str,
        actor: &str,
        request_event_id: &str,
        limit: i64,
    ) -> Result<Vec<String>> {
        archive_agents_of_owner(
            &self.pool,
            community_id,
            owner_pubkey,
            consent_path,
            actor,
            request_event_id,
            limit,
        )
        .await
    }

    /// Restores the agents of `owner_pubkey` that were archived because the
    /// owner was removed. See [`restore_agents_of_owner`].
    #[datastore_span(name = "restore_agents_of_owner", system = "postgresql")]
    pub async fn restore_agents_of_owner(
        &self,
        community_id: CommunityId,
        owner_pubkey: &str,
        limit: i64,
    ) -> Result<Vec<String>> {
        restore_agents_of_owner(&self.pool, community_id, owner_pubkey, limit).await
    }
}

#[cfg(test)]
mod postgres_tests {
    use super::*;

    async fn setup_pool() -> PgPool {
        PgPool::connect(&crate::test_support::database_url())
            .await
            .expect("connect to test DB")
    }

    async fn make_community(pool: &PgPool) -> CommunityId {
        let id = uuid::Uuid::new_v4();
        let host = format!("archive-test-{}.example", id.simple());
        sqlx::query("INSERT INTO communities (id, host) VALUES ($1, $2)")
            .bind(id)
            .bind(host)
            .execute(pool)
            .await
            .expect("insert test community");
        CommunityId::from_uuid(id)
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn archived_identity_state_is_community_scoped() {
        let pool = setup_pool().await;
        let community_a = make_community(&pool).await;
        let community_b = make_community(&pool).await;
        let pubkey = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let actor = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        let event_a = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
        let event_b = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";

        assert!(archive(
            &pool,
            community_a,
            pubkey,
            "self",
            actor,
            Some("community A"),
            None,
            event_a,
        )
        .await
        .expect("archive in community A"));

        assert!(is_archived(&pool, community_a, pubkey)
            .await
            .expect("is_archived in A"));
        assert!(!is_archived(&pool, community_b, pubkey)
            .await
            .expect("is_archived in B"));
        assert_eq!(
            list_archived(&pool, community_a)
                .await
                .expect("list A")
                .len(),
            1
        );
        assert!(list_archived(&pool, community_b)
            .await
            .expect("list B")
            .is_empty());
        assert!(!unarchive(&pool, community_b, pubkey)
            .await
            .expect("unarchive absent B"));
        assert!(is_archived(&pool, community_a, pubkey)
            .await
            .expect("B unarchive must not affect A"));

        assert!(archive(
            &pool,
            community_b,
            pubkey,
            "self",
            actor,
            Some("community B"),
            None,
            event_b,
        )
        .await
        .expect("archive same pubkey in community B"));
        assert!(unarchive(&pool, community_a, pubkey)
            .await
            .expect("unarchive A"));
        assert!(!is_archived(&pool, community_a, pubkey)
            .await
            .expect("A removed"));
        assert!(is_archived(&pool, community_b, pubkey)
            .await
            .expect("A unarchive must not affect B"));
    }

    /// Record a new agent owned by `owner` and return the agent's hex pubkey.
    async fn seed_agent(pool: &PgPool, community: CommunityId, owner: &[u8]) -> String {
        let agent = nostr::Keys::generate().public_key().to_bytes();
        crate::user::ensure_user(pool, community, owner)
            .await
            .expect("ensure owner");
        crate::user::ensure_user(pool, community, &agent)
            .await
            .expect("ensure agent");
        assert!(crate::user::set_agent_owner(pool, community, &agent, owner)
            .await
            .expect("set agent owner"));
        hex::encode(agent)
    }

    /// One pass archives at most `limit` agents and a repeat pass moves on to
    /// the rest, so a bounded pass can never strand an agent behind the ones it
    /// already archived. Restoring is bounded the same way, and both stay
    /// inside one owner and one community.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn owner_agent_passes_are_bounded_resumable_and_scoped() {
        let pool = setup_pool().await;
        let community = make_community(&pool).await;
        let other_community = make_community(&pool).await;
        let owner = nostr::Keys::generate().public_key().to_bytes();
        let other_owner = nostr::Keys::generate().public_key().to_bytes();
        let owner_hex = hex::encode(owner);
        let actor = "b".repeat(64);
        let request = "c".repeat(64);

        let mut owned = Vec::new();
        for _ in 0..3 {
            owned.push(seed_agent(&pool, community, &owner).await);
        }
        let others = seed_agent(&pool, community, &other_owner).await;
        let elsewhere = seed_agent(&pool, other_community, &owner).await;

        let first =
            archive_agents_of_owner(&pool, community, &owner_hex, "admin", &actor, &request, 2)
                .await
                .expect("first pass");
        assert_eq!(first.len(), 2, "a pass stops at its limit");
        let second =
            archive_agents_of_owner(&pool, community, &owner_hex, "admin", &actor, &request, 2)
                .await
                .expect("second pass");
        assert_eq!(second.len(), 1, "a repeat pass archives the rest");
        let third =
            archive_agents_of_owner(&pool, community, &owner_hex, "admin", &actor, &request, 2)
                .await
                .expect("third pass");
        assert!(third.is_empty(), "nothing is archived twice");

        let mut archived: Vec<String> = first.into_iter().chain(second).collect();
        archived.sort();
        owned.sort();
        assert_eq!(archived, owned, "exactly the owner's agents are archived");
        assert!(!is_archived(&pool, community, &others)
            .await
            .expect("other owner's agent"));
        assert!(!is_archived(&pool, other_community, &elsewhere)
            .await
            .expect("same owner, other community"));

        let restored_first = restore_agents_of_owner(&pool, community, &owner_hex, 2)
            .await
            .expect("first restore");
        assert_eq!(restored_first.len(), 2, "a restore stops at its limit");
        let restored_second = restore_agents_of_owner(&pool, community, &owner_hex, 2)
            .await
            .expect("second restore");
        assert_eq!(
            restored_second.len(),
            1,
            "a repeat restore handles the rest"
        );
        for agent in &owned {
            assert!(!is_archived(&pool, community, agent)
                .await
                .expect("restored agent"));
        }
    }
}
