//! Who did something, and the activity line it leaves.
//!
//! THIN STUB. Task 7 replaces this module: it alters `audit_log` (actor kind and id, owner,
//! target, details; append-only) and `record` then writes there. Until then lines go to
//! `ss_activity_stub` (migration 1001), which Task 7 drops. Keep the two signatures below
//! (`Actor`, `record`) so callers do not change.

use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

use buzz_core::tenant::SS_COMMUNITY_ID;

/// What kind of party acted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActorKind {
    /// A signed-in admin.
    Person,
    /// One of the agents.
    Agent,
    /// The system itself (a scheduled check, a migration).
    System,
}

impl ActorKind {
    /// The value stored in the `actor_kind` column.
    pub fn as_str(self) -> &'static str {
        match self {
            ActorKind::Person => "person",
            ActorKind::Agent => "agent",
            ActorKind::System => "system",
        }
    }
}

/// Who did it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Actor {
    /// Person, agent or system.
    pub kind: ActorKind,
    /// The admin or agent id; `None` for the system.
    pub id: Option<Uuid>,
}

impl Actor {
    /// A signed-in admin.
    pub fn admin(id: Uuid) -> Self {
        Self {
            kind: ActorKind::Person,
            id: Some(id),
        }
    }

    /// An agent.
    pub fn agent(id: Uuid) -> Self {
        Self {
            kind: ActorKind::Agent,
            id: Some(id),
        }
    }

    /// The system itself.
    pub fn system() -> Self {
        Self {
            kind: ActorKind::System,
            id: None,
        }
    }
}

/// Write one activity line inside the caller's transaction.
///
/// Cost shape: one insert of one row. Never run it outside the transaction of the change it
/// describes: the change and its line commit or roll back together.
pub async fn record(
    conn: &mut PgConnection,
    actor: Actor,
    action: &str,
    details: Value,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_activity_stub (community_id, action, actor_kind, actor_id, details) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(SS_COMMUNITY_ID)
    .bind(action)
    .bind(actor.kind.as_str())
    .bind(actor.id)
    .bind(details)
    .execute(&mut *conn)
    .await?;
    Ok(())
}
