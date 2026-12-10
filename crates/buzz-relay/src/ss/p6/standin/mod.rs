//! Phase 6 stand-in: rules that act for an absent admin, and what is handed to the named stand-in.
//!
//! * [`engine::tick`] runs every 60 seconds under one advisory lock. It hands approvals the owner
//!   has not touched to the stand-in, sends the daily list at its deadline if nothing changed, and
//!   schedules the week's posts on their deadline day. Each rule runs once a day: the unique key
//!   `(kind, due_on)` of `ss_stand_in_runs` is the idempotence key.
//! * The rules themselves are pure functions in `ss_p6_rules::standin`. They fail closed: no stand-in
//!   named, a changed list, a hold setting or money means a person decides, with the reason kept.
//! * [`validate`] is the check behind `people.stand_in_admin_id`: the stand-in must be an active admin
//!   whose role can approve.
//! * `GET /api/ss/standin` is what the People screen reads.
//!
//! The engine runs against [`StandInPort`], so it does not know where the daily list and the
//! approvals live (Phase 2 and Phase 4 own them). The adapter that binds the port to those records
//! is P6-T35's.

mod api;
pub mod engine;
pub mod validate;

use axum::Router;
use sqlx::PgPool;

use super::Wiring;

pub use engine::{
    step, tick, ApproveOutcome, ApproveRequest, ListSnapshot, Next, OpenApproval, PostsSnapshot,
    StandInPort, Streak, TickError, TickReport,
};

/// The activity action written when a stand-in rule approves something on its own.
pub const ACTION_AUTO_APPROVED: &str = "standin.auto_approved";
/// The activity action written when an approval is handed to the stand-in.
pub const ACTION_HANDED_OFF: &str = "standin.handed_off";

/// The activity action written once when the tick keeps failing.
pub const ACTION_FAILING: &str = "standin.failing";

/// The admin routes of this area.
pub fn routes(pool: PgPool, wiring: &Wiring) -> Router {
    api::router(pool, wiring.standin_port.clone())
}
