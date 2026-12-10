//! Phase 6 trust: earned trust per kind of ask, its ledger and its withdrawal.
//!
//! Eight kinds of ask can be trusted and five always stay with an admin (the keys and the rules are
//! `ss_p6_rules::trust`). This area owns what needs the database:
//!
//! * [`decide`]: should this ask come to an admin? A trusted kind goes ahead on its own and its
//!   automatic approval is written to the ledger in the same transaction, so it counts in the record.
//! * [`record`]: write what happened to an approval to the ledger. An edit, an undo or a complaint
//!   also takes trust back, and the withdrawal, the ledger row and the `trust.withdrawn` activity line
//!   are one transaction: trust is never withdrawn without its row.
//! * the routes: the Autonomy page, changing a mode, where trust goes back to, "opened this card" and
//!   the tools grid.
//!
//! Cost shape: every call a person makes is a handful of keyed statements; the Autonomy page is one
//! grouped read of the last window of the ledger (see `buzz_db::ss_p6::trust::fold`).

mod api;
mod decide;
mod ledger;
mod tools;

use async_trait::async_trait;
use axum::Router;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::Wiring;

pub use decide::{decide, decide_at, Decision};
pub(crate) use ledger::setting_value;
pub use ledger::{record, Outcome, OutcomeKind, Recorded, TrustError, Withdrawn};

/// The activity action written when an admin changes a mode.
pub const ACTION_MODE_CHANGED: &str = "trust.mode_changed";
/// The activity action written when trust is taken back.
pub const ACTION_WITHDRAWN: &str = "trust.withdrawn";

/// Which approvals exist, as the phases that own them know it. Phase 6 keeps no approval record of
/// its own, so "this card was opened" (`POST /api/ss/approvals/{id}/seen`) asks the owner before it
/// writes anything: an id nobody owns is a 404 and no row.
#[async_trait]
pub trait ApprovalDirectory: Send + Sync {
    /// Whether `approval_id` is an approval somebody owns.
    async fn exists(&self, conn: &mut PgConnection, approval_id: Uuid) -> anyhow::Result<bool>;
}

/// The directory used until the owning phases are wired in (P6-T35): it knows no approval, so
/// "seen" answers 404 and writes nothing. Failing closed keeps the table from filling with ids that
/// belong to nothing.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoApprovals;

#[async_trait]
impl ApprovalDirectory for NoApprovals {
    async fn exists(&self, _conn: &mut PgConnection, _approval_id: Uuid) -> anyhow::Result<bool> {
        Ok(false)
    }
}

/// The admin routes of this area.
pub fn routes(pool: PgPool, wiring: &Wiring) -> Router {
    api::router(pool, wiring.clock.clone(), wiring.approvals.clone())
}
