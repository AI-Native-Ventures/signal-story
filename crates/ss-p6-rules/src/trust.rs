//! Trust: when an agent's kind of ask goes ahead on its own (P6-T14).
//!
//! Pure functions, no database. The keys and their order are the Autonomy board's ("How much they ask"):
//! eight kinds can be trusted, five always stay with the admin. Every rule here fails closed: an unknown key,
//! mode or bad number never trusts, it asks.
//!
//! Money is integer cents. Times are unix seconds (UTC). The caller turns the Africa/Johannesburg calendar
//! into seconds; the window here is exact: a row exactly `window_days` old is still inside.

use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Seconds in one day (Africa/Johannesburg has no daylight saving, so a day is always this long).
const DAY_SECONDS: i64 = 86_400;

/// The eight kinds of ask an admin can hand over, in the board's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApprovalType {
    /// Sending the daily list of offers.
    DailyListSend,
    /// Sending a preview to an owner.
    PreviewSend,
    /// Scheduling a week of posts.
    PostsSchedule,
    /// Answering a Google review.
    ReviewReply,
    /// Small changes a client asked for.
    SmallChange,
    /// Buying a website address (the R200 cap and the balance are checked by the caller in every mode).
    AddressBuy,
    /// Refunds up to and including the refund line.
    RefundSmall,
    /// Accepting an entrepreneur with a strong voice note.
    EntrepreneurAccept,
}

impl ApprovalType {
    /// Every trustable kind, in board order.
    pub const ALL: [ApprovalType; 8] = [
        ApprovalType::DailyListSend,
        ApprovalType::PreviewSend,
        ApprovalType::PostsSchedule,
        ApprovalType::ReviewReply,
        ApprovalType::SmallChange,
        ApprovalType::AddressBuy,
        ApprovalType::RefundSmall,
        ApprovalType::EntrepreneurAccept,
    ];

    /// The stored key.
    pub fn key(self) -> &'static str {
        match self {
            ApprovalType::DailyListSend => "daily_list_send",
            ApprovalType::PreviewSend => "preview_send",
            ApprovalType::PostsSchedule => "posts_schedule",
            ApprovalType::ReviewReply => "review_reply",
            ApprovalType::SmallChange => "small_change",
            ApprovalType::AddressBuy => "address_buy",
            ApprovalType::RefundSmall => "refund_small",
            ApprovalType::EntrepreneurAccept => "entrepreneur_accept",
        }
    }

    /// Parse a stored key. Unknown keys (including the always-admin keys) give `None`.
    pub fn from_key(key: &str) -> Option<ApprovalType> {
        ApprovalType::ALL.into_iter().find(|t| t.key() == key)
    }

    /// The mode a kind starts in: previews are spot checked, buying an address is trusted, the rest ask.
    pub fn default_mode(self) -> Mode {
        match self {
            ApprovalType::PreviewSend => Mode::SpotCheck,
            ApprovalType::AddressBuy => Mode::Trusted,
            _ => Mode::Ask,
        }
    }
}

/// The five kinds that always stay with the admin. They have no mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AlwaysAdmin {
    /// The monthly payout run.
    PayoutRun,
    /// Refunds over the refund line.
    RefundLarge,
    /// Prices, commission and billing rules.
    PriceCommissionChange,
    /// Removing an entrepreneur or a client.
    RemovePerson,
    /// An agent's instructions and budget.
    AgentInstructionsBudget,
}

impl AlwaysAdmin {
    /// All five, in board order.
    pub const ALL: [AlwaysAdmin; 5] = [
        AlwaysAdmin::PayoutRun,
        AlwaysAdmin::RefundLarge,
        AlwaysAdmin::PriceCommissionChange,
        AlwaysAdmin::RemovePerson,
        AlwaysAdmin::AgentInstructionsBudget,
    ];

    /// The stored key.
    pub fn key(self) -> &'static str {
        match self {
            AlwaysAdmin::PayoutRun => "payout_run",
            AlwaysAdmin::RefundLarge => "refund_large",
            AlwaysAdmin::PriceCommissionChange => "price_commission_change",
            AlwaysAdmin::RemovePerson => "remove_person",
            AlwaysAdmin::AgentInstructionsBudget => "agent_instructions_budget",
        }
    }

    /// Parse a stored key. Unknown keys give `None`.
    pub fn from_key(key: &str) -> Option<AlwaysAdmin> {
        AlwaysAdmin::ALL.into_iter().find(|t| t.key() == key)
    }
}

/// Either kind of ask, as returned where the answer depends on the data (refunds) or on a stored key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Can be trusted.
    Trustable(ApprovalType),
    /// Always asks the admin.
    Always(AlwaysAdmin),
}

impl Kind {
    /// Parse any known key. Unknown keys give `None`, and the caller must then ask.
    pub fn from_key(key: &str) -> Option<Kind> {
        ApprovalType::from_key(key)
            .map(Kind::Trustable)
            .or_else(|| AlwaysAdmin::from_key(key).map(Kind::Always))
    }
}

/// How much a kind of ask comes to the admin. Ordered by trust: `Ask` < `SpotCheck` < `Trusted`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Mode {
    /// Ask every time.
    Ask,
    /// About one in `spot_every` comes to the admin.
    SpotCheck,
    /// Goes ahead on its own.
    Trusted,
}

impl Mode {
    /// The stored key.
    pub fn key(self) -> &'static str {
        match self {
            Mode::Ask => "ask",
            Mode::SpotCheck => "spot_check",
            Mode::Trusted => "trusted",
        }
    }

    /// Parse a stored key. Unknown text gives `None`.
    pub fn parse(key: &str) -> Option<Mode> {
        [Mode::Ask, Mode::SpotCheck, Mode::Trusted]
            .into_iter()
            .find(|m| m.key() == key)
    }

    /// Read a stored value, treating anything unknown as `Ask` (fail closed).
    pub fn from_stored(key: &str) -> Mode {
        Mode::parse(key).unwrap_or(Mode::Ask)
    }
}

/// Why a decision went ahead without the admin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutoReason {
    /// The kind is trusted.
    Trusted,
    /// The kind is spot checked and this one was not picked.
    SpotCheckSkipped,
}

/// The answer for one ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// It comes to the admin.
    Ask,
    /// It goes ahead on its own, for this reason.
    Auto {
        /// Why it was not asked.
        reason: AutoReason,
    },
}

/// Decide one ask of a trustable kind. A spot check asks when
/// `u64::from_be_bytes(sha256(approval_id)[0..8]) % spot_every == 0`, so the same id always gets the same
/// answer. `spot_every` of 0 or 1 asks every time (fail closed).
pub fn decide(_kind: ApprovalType, mode: Mode, approval_id: Uuid, spot_every: u64) -> Decision {
    match mode {
        Mode::Ask => Decision::Ask,
        Mode::Trusted => Decision::Auto {
            reason: AutoReason::Trusted,
        },
        Mode::SpotCheck => {
            if spot_every <= 1 || spot_is_picked(approval_id, spot_every) {
                Decision::Ask
            } else {
                Decision::Auto {
                    reason: AutoReason::SpotCheckSkipped,
                }
            }
        }
    }
}

fn spot_is_picked(approval_id: Uuid, spot_every: u64) -> bool {
    let digest = Sha256::digest(approval_id.as_bytes());
    let mut first = [0u8; 8];
    first.copy_from_slice(&digest[..8]);
    u64::from_be_bytes(first) % spot_every == 0
}

/// Decide one ask of an always-admin kind. Whatever the mode, it asks.
pub fn decide_always(_kind: AlwaysAdmin, _mode: Mode) -> Decision {
    Decision::Ask
}

/// Setting an always-admin kind to anything but `Ask` is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlwaysAdminRefusal {
    /// The kind that was refused.
    pub kind: AlwaysAdmin,
    /// The mode that was asked for.
    pub mode: Mode,
}

impl std::fmt::Display for AlwaysAdminRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} always stays with the admin and cannot be set to {}",
            self.kind.key(),
            self.mode.key()
        )
    }
}

impl std::error::Error for AlwaysAdminRefusal {}

/// Validate a mode change for an always-admin kind: only `Ask` is allowed.
pub fn set_mode_always(kind: AlwaysAdmin, mode: Mode) -> Result<Mode, AlwaysAdminRefusal> {
    if mode == Mode::Ask {
        Ok(Mode::Ask)
    } else {
        Err(AlwaysAdminRefusal { kind, mode })
    }
}

/// Which kind a refund is. Up to and including the line is `RefundSmall`; above it is `RefundLarge`.
/// Both amounts are integer cents. A negative amount or a negative line is nonsense and goes to the admin.
pub fn refund_type(amount_cents: i64, line_cents: i64) -> Kind {
    if amount_cents < 0 || line_cents < 0 || amount_cents > line_cents {
        Kind::Always(AlwaysAdmin::RefundLarge)
    } else {
        Kind::Trustable(ApprovalType::RefundSmall)
    }
}

/// One approval in a kind's history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// When it was approved, unix seconds.
    pub at: i64,
    /// The admin changed it before it went out.
    pub changed: bool,
    /// It was undone afterwards.
    pub undone: bool,
    /// A client or owner complained about it.
    pub complaint: bool,
}

/// What the last `window_days` say about one kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeRecord {
    /// Approvals in the window (a row exactly `window_days` old counts).
    pub approvals: u32,
    /// Of those, how many were changed.
    pub changed: u32,
    /// Of those, how many were undone.
    pub undone: u32,
    /// Of those, how many drew a complaint.
    pub complaints: u32,
    /// At least `earn_n` approvals and no change, undo or complaint.
    pub ready: bool,
}

/// Fold a kind's history into its record. One pass, O(rows).
///
/// Rows older than the window are ignored. A row dated after `now` (clock skew) is not counted as an
/// approval, but a change, undo or complaint on it still counts against trust (fail closed). `earn_n` of 0
/// still needs at least one approval, so an empty history is never ready.
pub fn fold(rows: &[Row], now: i64, window_days: u32, earn_n: u32) -> TypeRecord {
    let start = now.saturating_sub(i64::from(window_days).saturating_mul(DAY_SECONDS));
    let mut r = TypeRecord {
        approvals: 0,
        changed: 0,
        undone: 0,
        complaints: 0,
        ready: false,
    };
    for row in rows.iter().filter(|row| row.at >= start) {
        if row.at <= now {
            r.approvals += 1;
        }
        r.changed += u32::from(row.changed);
        r.undone += u32::from(row.undone);
        r.complaints += u32::from(row.complaint);
    }
    r.ready = r.approvals >= earn_n.max(1) && r.changed == 0 && r.undone == 0 && r.complaints == 0;
    r
}

/// Something that takes trust back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The admin changed something the agent did.
    Edited,
    /// The admin undid something the agent did.
    Undone,
    /// A client or owner complained.
    Complaint,
}

/// Where trust goes back to (the board's "It goes back to": Ask every time or Spot check).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WithdrawTo {
    /// Ask every time.
    Ask,
    /// Spot check.
    SpotCheck,
}

impl WithdrawTo {
    fn mode(self) -> Mode {
        match self {
            WithdrawTo::Ask => Mode::Ask,
            WithdrawTo::SpotCheck => Mode::SpotCheck,
        }
    }
}

/// The mode after an event. Any event lowers the mode to at most `withdraw_to`; it never raises it.
pub fn after_event(mode: Mode, _event: Event, withdraw_to: WithdrawTo) -> Mode {
    mode.min(withdraw_to.mode())
}
