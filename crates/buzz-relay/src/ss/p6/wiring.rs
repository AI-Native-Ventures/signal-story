//! What the Phase 6 routes get from the rest of the relay: where "now" comes from, who knows the
//! approvals and (when the owning phases are wired in) the stand-in port.
//!
//! [`Wiring::system`] is the plain production default: the real clock, no approvals known (so the
//! "seen" note fails closed) and no stand-in port (so no hand-over has happened and none is counted).
//! P6-T35 fills the last two with the adapters that read the owning phases' records.

use std::sync::Arc;

use buzz_core::ss::clock::{Clock, SystemClock};
use chrono::{DateTime, Utc};

use super::standin::StandInPort;
use super::trust::{ApprovalDirectory, NoApprovals};

/// The things the Phase 6 routes read from outside their own tables.
#[derive(Clone)]
pub struct Wiring {
    /// Every rule that reads "now" reads this, so the canary test clock moves it.
    pub clock: Arc<dyn Clock>,
    /// Which approvals exist.
    pub approvals: Arc<dyn ApprovalDirectory>,
    /// The stand-in's window onto the approvals, once wired.
    pub standin_port: Option<Arc<dyn StandInPort>>,
}

impl Wiring {
    /// The default: the system clock, no approvals known, no stand-in port.
    pub fn system() -> Self {
        Self::with_clock(Arc::new(SystemClock))
    }

    /// The default with another clock.
    pub fn with_clock(clock: Arc<dyn Clock>) -> Self {
        Self {
            clock,
            approvals: Arc::new(NoApprovals),
            standin_port: None,
        }
    }

    /// The default, reading "now" from the clock the sign-in routes already carry (a test moves it).
    pub fn from_invites_clock(clock: Arc<dyn crate::ss::invites::Clock>) -> Self {
        Self::with_clock(Arc::new(InvitesClock(clock)))
    }

    /// With these approvals known.
    pub fn with_approvals(mut self, approvals: Arc<dyn ApprovalDirectory>) -> Self {
        self.approvals = approvals;
        self
    }

    /// With this stand-in port.
    pub fn with_standin_port(mut self, port: Arc<dyn StandInPort>) -> Self {
        self.standin_port = Some(port);
        self
    }
}

/// The sign-in routes' clock, seen as the shared clock.
struct InvitesClock(Arc<dyn crate::ss::invites::Clock>);

impl Clock for InvitesClock {
    fn now(&self) -> DateTime<Utc> {
        self.0.now()
    }
}
