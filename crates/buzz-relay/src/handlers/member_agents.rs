//! What happens to a member's agents when the member is removed from the
//! company, leaves it, or comes back.
//!
//! An agent signs in through its owner's membership (NIP-OA), so once the
//! owner is removed the agent can no longer connect. It would still be listed
//! everywhere a person picks someone: mentions, new chats, channel member
//! lists, search. Archiving (NIP-IA) is the relay's existing, reversible way
//! to take an identity off those lists, and clients already honour it.
//!
//! The rows change in one statement. The kind:13535 snapshot is the list
//! clients read, so a snapshot that could not be published is returned to the
//! caller as an error. The per-agent kind:8002 and kind:8003 notices only
//! announce a change the snapshot already carries, so a failed notice is
//! logged and the pass goes on.

use std::sync::Arc;

use tracing::{info, warn};

use buzz_core::tenant::TenantContext;
use buzz_db::archived_identities::{OWNER_AGENTS_PASS_LIMIT, OWNER_DEPARTED_REASON};

use crate::handlers::side_effects::{
    publish_nipia_archival_list, publish_nipia_archived, publish_nipia_unarchived,
};
use crate::state::AppState;

/// Reason carried by the notice that restores an agent.
const OWNER_RETURNED_REASON: &str = "owner added back to company";

/// When a pass publishes the kind:13535 snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Snapshot {
    /// Only when the pass archived or restored at least one agent.
    WhenChanged,
    /// Even when nothing changed. Used when a removal is repeated, so a
    /// snapshot that failed to publish the first time is published now.
    Always,
}

/// How a member stopped being in the company.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Departure {
    /// An admin or the owner removed them (kind 9031).
    Removed,
    /// They left by their own request (NIP-43 leave).
    Left,
}

impl Departure {
    /// The NIP-IA consent path recorded on the archive: an admin acted, or the
    /// agents' own owner did.
    fn consent_path(self) -> &'static str {
        match self {
            Self::Removed => "admin",
            Self::Left => "owner",
        }
    }
}

/// Archives the agents of a member who is no longer in the company and
/// returns how many it archived.
///
/// Does nothing on an open relay: there a member who is off the roster can
/// still connect, and so can their agents.
pub(super) async fn archive_agents_of_departed_member(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    departure: Departure,
    actor_hex: &str,
    owner_hex: &str,
    request_event_id: &str,
    snapshot: Snapshot,
) -> Result<usize, String> {
    if !state.config.require_relay_membership {
        return Ok(0);
    }

    let archived = state
        .db
        .archive_agents_of_owner(
            tenant.community(),
            owner_hex,
            departure.consent_path(),
            actor_hex,
            request_event_id,
            OWNER_AGENTS_PASS_LIMIT,
        )
        .await
        .map_err(|e| format!("database error: {e}"))?;

    for agent_hex in &archived {
        if let Err(e) = publish_nipia_archived(
            tenant,
            state,
            agent_hex,
            departure.consent_path(),
            actor_hex,
            request_event_id,
            "",
            Some(OWNER_DEPARTED_REASON),
            None,
        )
        .await
        {
            warn!(error = %e, agent = %agent_hex, "failed to publish NIP-IA archived notice");
        }
    }

    if !archived.is_empty() || snapshot == Snapshot::Always {
        publish_nipia_archival_list(tenant, state)
            .await
            .map_err(|e| format!("the archive list could not be published: {e}"))?;
    }

    info!(
        actor = %actor_hex,
        owner = %owner_hex,
        archived = archived.len(),
        "agents of a departed member archived"
    );

    if page_is_full(archived.len()) {
        return Err(format!(
            "{OWNER_AGENTS_PASS_LIMIT} agents were archived and more may remain: an admin must send the removal again"
        ));
    }
    Ok(archived.len())
}

/// Restores the agents that were archived when `owner_hex` was removed or
/// left, and returns how many it restored. An agent archived for any other reason stays
/// archived.
pub(super) async fn restore_agents_of_returning_member(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    actor_hex: &str,
    owner_hex: &str,
    request_event_id: &str,
) -> Result<usize, String> {
    let restored = state
        .db
        .restore_agents_of_owner(tenant.community(), owner_hex, OWNER_AGENTS_PASS_LIMIT)
        .await
        .map_err(|e| format!("database error: {e}"))?;

    for agent_hex in &restored {
        if let Err(e) = publish_nipia_unarchived(
            tenant,
            state,
            agent_hex,
            "admin",
            actor_hex,
            request_event_id,
            "",
            Some(OWNER_RETURNED_REASON),
        )
        .await
        {
            warn!(error = %e, agent = %agent_hex, "failed to publish NIP-IA unarchived notice");
        }
    }

    if !restored.is_empty() {
        publish_nipia_archival_list(tenant, state)
            .await
            .map_err(|e| format!("the archive list could not be published: {e}"))?;
        info!(
            actor = %actor_hex,
            owner = %owner_hex,
            restored = restored.len(),
            "agents of a returning member restored"
        );
    }

    if page_is_full(restored.len()) {
        return Err(format!(
            "{OWNER_AGENTS_PASS_LIMIT} agents were restored and more may remain: add the member again"
        ));
    }
    Ok(restored.len())
}

/// True when a pass handled as many agents as one pass may, so more may remain.
fn page_is_full(handled: usize) -> bool {
    i64::try_from(handled).is_ok_and(|handled| handled >= OWNER_AGENTS_PASS_LIMIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_removal_is_recorded_as_the_admins_act_and_a_leave_as_the_owners() {
        assert_eq!(Departure::Removed.consent_path(), "admin");
        assert_eq!(Departure::Left.consent_path(), "owner");
    }

    #[test]
    fn only_a_full_page_reports_that_more_may_remain() {
        let limit = usize::try_from(OWNER_AGENTS_PASS_LIMIT).expect("limit fits usize");
        assert!(!page_is_full(0));
        assert!(!page_is_full(limit - 1));
        assert!(page_is_full(limit));
    }
}
