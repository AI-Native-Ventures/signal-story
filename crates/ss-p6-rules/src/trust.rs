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
    /// Refunds under the refund line (strictly below it).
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
    /// Refunds at or over the refund line (exactly the line asks too).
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
///
/// This decides the mode only. Integration contract: `AddressBuy` is `Trusted` by default, but the R200 cap and
/// the prepaid balance are checked in every mode, so the caller must also pass `browser::buy_address` and ask
/// when that says Ask. A `Trusted` answer here is never enough on its own for a purchase.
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

/// Which kind a refund is. The board says "Refunds under R500", so a small refund is strictly below the line:
/// exactly the line is `RefundLarge` and asks. Both amounts are integer cents. A negative amount or a
/// negative line is nonsense and goes to the admin.
pub fn refund_type(amount_cents: i64, line_cents: i64) -> Kind {
    if amount_cents >= 0 && amount_cents < line_cents {
        Kind::Trustable(ApprovalType::RefundSmall)
    } else {
        Kind::Always(AlwaysAdmin::RefundLarge)
    }
}

/// One approval in a kind's history. Each thing that happened to it is dated by when it happened, not by
/// when the approval was given: a complaint today on an approval from 35 days ago is a fresh complaint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Row {
    /// When it was approved, unix seconds.
    pub at: i64,
    /// When the admin changed it, if they did.
    pub changed_at: Option<i64>,
    /// When it was undone, if it was.
    pub undone_at: Option<i64>,
    /// When a client or owner complained about it, if they did.
    pub complaint_at: Option<i64>,
}

impl Row {
    /// A clean approval: nothing happened to it.
    pub fn clean(at: i64) -> Row {
        Row {
            at,
            changed_at: None,
            undone_at: None,
            complaint_at: None,
        }
    }
}

/// What the last `window_days` say about one kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypeRecord {
    /// Approvals in the window (a row exactly `window_days` old counts).
    pub approvals: u32,
    /// Changes that happened in the window, whatever the approval's age.
    pub changed: u32,
    /// Undos that happened in the window, whatever the approval's age.
    pub undone: u32,
    /// Complaints that happened in the window, whatever the approval's age.
    pub complaints: u32,
    /// At least `earn_n` approvals and no change, undo or complaint.
    pub ready: bool,
}

impl TypeRecord {
    /// A record from counts someone else already added up (the database sums them), with `ready`
    /// worked out by the one rule [`fold`] uses: at least `earn_n` approvals (never fewer than one)
    /// and no change, undo or complaint.
    pub fn from_counts(
        approvals: u32,
        changed: u32,
        undone: u32,
        complaints: u32,
        earn_n: u32,
    ) -> Self {
        TypeRecord {
            approvals,
            changed,
            undone,
            complaints,
            ready: approvals >= earn_n.max(1) && changed == 0 && undone == 0 && complaints == 0,
        }
    }
}

/// Fold a kind's history into its record. One pass, O(rows).
///
/// Approvals are counted by their own time and changes, undos and complaints by theirs, each against the
/// same window, so a change or complaint inside the window blocks "ready" whatever the age of the approval
/// it belongs to. An approval dated after `now` (clock skew) is not counted, but an event dated after `now`
/// still counts against trust (fail closed). `earn_n` of 0 still needs at least one approval, so an empty
/// history is never ready.
pub fn fold(rows: &[Row], now: i64, window_days: u32, earn_n: u32) -> TypeRecord {
    let start = now.saturating_sub(i64::from(window_days).saturating_mul(DAY_SECONDS));
    let mut r = TypeRecord {
        approvals: 0,
        changed: 0,
        undone: 0,
        complaints: 0,
        ready: false,
    };
    let inside = |at: Option<i64>| at.is_some_and(|t| t >= start);
    for row in rows {
        if row.at >= start && row.at <= now {
            r.approvals += 1;
        }
        r.changed += u32::from(inside(row.changed_at));
        r.undone += u32::from(inside(row.undone_at));
        r.complaints += u32::from(inside(row.complaint_at));
    }
    TypeRecord::from_counts(r.approvals, r.changed, r.undone, r.complaints, earn_n)
}

/// Whether to offer "trust it" for a kind: its record is ready and it is not trusted already. A kind in
/// `Ask` or `SpotCheck` with a clean record is ready; a kind already `Trusted` never is, however clean.
pub fn ready_to_trust(record: &TypeRecord, mode: Mode) -> bool {
    record.ready && mode != Mode::Trusted
}

/// The mode a kind starts in, as a free function: `default_mode(kind)` is `kind.default_mode()`.
pub fn default_mode(kind: ApprovalType) -> Mode {
    kind.default_mode()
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
///
/// This leans on the derived order `Ask < SpotCheck < Trusted` (pinned by a test). The event is not read
/// today because the board treats a change, an undo and a complaint the same; it stays in the signature so
/// the three can split later without touching callers.
pub fn after_event(mode: Mode, _event: Event, withdraw_to: WithdrawTo) -> Mode {
    mode.min(withdraw_to.mode())
}
