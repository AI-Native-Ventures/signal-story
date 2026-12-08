//! Pipeline stage of one WhatsApp contact (the Outreach desk). Pure rules, no I/O.
//!
//! The relay is the source of truth: it gathers the facts about a contact and calls
//! [`derive_stage`]; the apps only draw what comes back. Order of precedence:
//!
//! 1. Opted out: `stopped` (STOP, "Stop messages", unsubscribe ...) or `no_thanks` (a
//!    "No thanks" / "Not interested" answer). Both already block sending; only the label differs.
//! 2. `not_on_whatsapp`: the latest send failed with a Meta "undeliverable" code.
//! 3. A manual stage set by a person, unless a newer fact implies a later stage.
//! 4. Derived, latest first: `client`, `quote_sent`, `call_booked`, `no_thanks` (lead lost),
//!    `wants_call`, `replied`, `contacted`, `queued`, else `none`.
//!
//! `ready_to_call` sits between `wants_call` and `call_booked` and is only ever set by a person:
//! it says the preparation for the call is done and someone can now phone the business. No fact
//! implies it, so nothing moves a contact there automatically.
//!
//! The design pipeline adds four stages between `wants_call` and `ready_to_call`, in this order:
//! `approved_for_design`, `design_ready`, `ready_to_show`, `shown`. Like `ready_to_call` they are
//! only ever set by a person or by the design commands, so no fact implies them. A later reply or
//! tap never pulls a lead back out of them; a call booked after `shown` moves it on.
//!
//! A manual stage is never moved backwards automatically: a fact overrides it only when it is
//! strictly later on the ladder AND newer than the manual change.

use chrono::{DateTime, Utc};

/// Opt-out reason stored for STOP-like answers. Rows written before the desk hold the older text
/// `asked to stop`, which also reads as this.
pub const OPT_OUT_REASON_STOP: &str = "stop";
/// Opt-out reason stored for "No thanks" / "Not interested" answers.
pub const OPT_OUT_REASON_NO_THANKS: &str = "no_thanks";

/// Meta error codes that mean the recipient cannot receive on WhatsApp.
///
/// `131026` "Message undeliverable" (Cloud API error codes page): the recipient phone number is
/// not a WhatsApp phone number, or has not accepted the new Terms of Service, or uses an old
/// WhatsApp version. Meta documents no code that names "not on WhatsApp" alone, so this is the
/// closest signal and the only one used.
pub const NOT_ON_WHATSAPP_CODES: &[&str] = &["131026"];

/// `true` when a stored Meta error code means the number is not reachable on WhatsApp.
pub fn is_not_on_whatsapp_code(code: &str) -> bool {
    NOT_ON_WHATSAPP_CODES.contains(&code.trim())
}

/// Why a contact opted out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptOutKind {
    /// Asked to stop all messages.
    Stop,
    /// Said "No thanks" / "Not interested".
    NoThanks,
}

impl OptOutKind {
    /// Read the stored `opt_out_reason`. Anything but `no_thanks` (including old rows and a
    /// missing reason) reads as `Stop`.
    pub fn from_reason(reason: Option<&str>) -> Self {
        if reason.is_some_and(|r| r.trim() == OPT_OUT_REASON_NO_THANKS) {
            Self::NoThanks
        } else {
            Self::Stop
        }
    }

    /// The reason text to store.
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Stop => OPT_OUT_REASON_STOP,
            Self::NoThanks => OPT_OUT_REASON_NO_THANKS,
        }
    }
}

/// Where a business stands in the outreach pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WhatsappStage {
    /// Not in the pipeline.
    None,
    /// An approved outbound opener is waiting for its first send.
    Queued,
    /// An opener was sent.
    Contacted,
    /// They answered.
    Replied,
    /// They asked for a call.
    WantsCall,
    /// The owner approved a website design for them; an agent is making it. Set by hand only.
    ApprovedForDesign,
    /// The design exists and waits for the owner to approve it. Set by the designer agent.
    DesignReady,
    /// The approved design is online and can be shown to them. Set by the designer agent.
    ReadyToShow,
    /// The design was shown to them. Set by hand only.
    Shown,
    /// The preparation is done: a person can phone them now. Set by hand only.
    ReadyToCall,
    /// A call is booked.
    CallBooked,
    /// A quote was sent.
    QuoteSent,
    /// They are a client.
    Client,
    /// They said no thanks.
    NoThanks,
    /// They asked to stop.
    Stopped,
    /// The number is not on WhatsApp.
    NotOnWhatsapp,
}

impl WhatsappStage {
    /// Wire name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Queued => "queued",
            Self::Contacted => "contacted",
            Self::Replied => "replied",
            Self::WantsCall => "wants_call",
            Self::ApprovedForDesign => "approved_for_design",
            Self::DesignReady => "design_ready",
            Self::ReadyToShow => "ready_to_show",
            Self::Shown => "shown",
            Self::ReadyToCall => "ready_to_call",
            Self::CallBooked => "call_booked",
            Self::QuoteSent => "quote_sent",
            Self::Client => "client",
            Self::NoThanks => "no_thanks",
            Self::Stopped => "stopped",
            Self::NotOnWhatsapp => "not_on_whatsapp",
        }
    }

    /// A stage a person may set by hand. `queued`, `stopped` and `not_on_whatsapp` are facts;
    /// `none` is the absence of a stage.
    pub fn parse_manual(value: &str) -> Option<Self> {
        match value.trim() {
            "contacted" => Some(Self::Contacted),
            "replied" => Some(Self::Replied),
            "wants_call" => Some(Self::WantsCall),
            "approved_for_design" => Some(Self::ApprovedForDesign),
            "design_ready" => Some(Self::DesignReady),
            "ready_to_show" => Some(Self::ReadyToShow),
            "shown" => Some(Self::Shown),
            "ready_to_call" => Some(Self::ReadyToCall),
            "call_booked" => Some(Self::CallBooked),
            "quote_sent" => Some(Self::QuoteSent),
            "client" => Some(Self::Client),
            "no_thanks" => Some(Self::NoThanks),
            _ => None,
        }
    }

    /// Position on the ladder a fact must climb to override a manual stage. `no_thanks` sits
    /// level with `replied`: a newer positive tap or record progress revives it, a plain reply
    /// or another send does not.
    const fn rank(self) -> u8 {
        match self {
            Self::None | Self::Queued => 0,
            Self::Contacted => 1,
            Self::Replied | Self::NoThanks => 2,
            Self::WantsCall => 3,
            Self::ApprovedForDesign => 4,
            Self::DesignReady => 5,
            Self::ReadyToShow => 6,
            Self::Shown => 7,
            Self::ReadyToCall => 8,
            Self::CallBooked => 9,
            Self::QuoteSent => 10,
            Self::Client => 11,
            Self::Stopped | Self::NotOnWhatsapp => u8::MAX,
        }
    }
}

/// A fact that implies a stage, and when it happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fact {
    /// When the fact happened. `None` means unknown, which never overrides a manual stage.
    pub at: Option<DateTime<Utc>>,
}

impl Fact {
    /// A fact that happened at `at`.
    pub fn at(at: DateTime<Utc>) -> Self {
        Self { at: Some(at) }
    }
}

/// A stage set by a person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManualStage {
    /// The stage.
    pub stage: WhatsappStage,
    /// Hex pubkey of who set it.
    pub set_by: String,
    /// When it was set.
    pub at: DateTime<Utc>,
}

/// Everything the relay knows about one contact that bears on its stage.
#[derive(Clone, Debug, Default)]
pub struct StageInputs {
    /// The contact opted out, why, and when.
    pub opt_out: Option<(OptOutKind, DateTime<Utc>)>,
    /// The latest send failed with a not-on-WhatsApp code.
    pub not_on_whatsapp: Option<Fact>,
    /// The stage a person set.
    pub manual: Option<ManualStage>,
    /// Customer record is a client, or the linked lead is won.
    pub client: Option<Fact>,
    /// Customer record has a QuoteDrafted or QuoteAccepted entry.
    pub quote_sent: Option<Fact>,
    /// Customer record has a CallBooked entry.
    pub call_booked: Option<Fact>,
    /// The linked lead is lost.
    pub lost: Option<Fact>,
    /// Latest tap on the template's first quick-reply button.
    pub wants_call: Option<Fact>,
    /// Latest inbound message.
    pub replied: Option<Fact>,
    /// Latest outbound message that reached Meta.
    pub contacted: Option<Fact>,
    /// An approved outbound message waiting for its first send.
    pub queued: Option<Fact>,
}

/// Who decided the stage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StageSetBy {
    /// Computed from WhatsApp events and records.
    Auto,
    /// A person set it (hex pubkey).
    Manual(String),
}

impl StageSetBy {
    /// Wire value: `auto` or the hex pubkey.
    pub fn as_wire(&self) -> &str {
        match self {
            Self::Auto => "auto",
            Self::Manual(pubkey) => pubkey,
        }
    }
}

/// The stage of one contact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageResult {
    /// The stage.
    pub stage: WhatsappStage,
    /// Who decided it.
    pub set_by: StageSetBy,
    /// When it last changed, if known.
    pub changed_at: Option<DateTime<Utc>>,
}

/// The automatic stage from facts alone (rule 4), with the fact that implies it.
fn derive_auto(inputs: &StageInputs) -> Option<(WhatsappStage, Fact)> {
    [
        (WhatsappStage::Client, inputs.client),
        (WhatsappStage::QuoteSent, inputs.quote_sent),
        (WhatsappStage::CallBooked, inputs.call_booked),
        (WhatsappStage::NoThanks, inputs.lost),
        (WhatsappStage::WantsCall, inputs.wants_call),
        (WhatsappStage::Replied, inputs.replied),
        (WhatsappStage::Contacted, inputs.contacted),
        (WhatsappStage::Queued, inputs.queued),
    ]
    .into_iter()
    .find_map(|(stage, fact)| fact.map(|fact| (stage, fact)))
}

/// Compute the stage of one contact.
pub fn derive_stage(inputs: &StageInputs) -> StageResult {
    let auto = |stage, changed_at| StageResult {
        stage,
        set_by: StageSetBy::Auto,
        changed_at,
    };
    if let Some((kind, at)) = inputs.opt_out {
        return auto(
            match kind {
                OptOutKind::Stop => WhatsappStage::Stopped,
                OptOutKind::NoThanks => WhatsappStage::NoThanks,
            },
            Some(at),
        );
    }
    if let Some(fact) = inputs.not_on_whatsapp {
        return auto(WhatsappStage::NotOnWhatsapp, fact.at);
    }
    let derived = derive_auto(inputs);
    let Some(manual) = &inputs.manual else {
        return match derived {
            Some((stage, fact)) => auto(stage, fact.at),
            None => auto(WhatsappStage::None, None),
        };
    };
    if let Some((stage, fact)) = derived {
        let later = stage.rank() > manual.stage.rank();
        let newer = fact.at.is_some_and(|at| at > manual.at);
        if later && newer {
            return auto(stage, fact.at);
        }
    }
    StageResult {
        stage: manual.stage,
        set_by: StageSetBy::Manual(manual.set_by.clone()),
        changed_at: Some(manual.at),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn t(day: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 10, day, 9, 0, 0)
            .single()
            .expect("time")
    }

    fn manual(stage: WhatsappStage, day: u32) -> Option<ManualStage> {
        Some(ManualStage {
            stage,
            set_by: "ab".repeat(32),
            at: t(day),
        })
    }

    #[test]
    fn nothing_known_is_not_in_the_pipeline() {
        let result = derive_stage(&StageInputs::default());
        assert_eq!(result.stage, WhatsappStage::None);
        assert_eq!(result.set_by, StageSetBy::Auto);
    }

    #[test]
    fn derived_stage_is_the_latest_fact_first() {
        let mut i = StageInputs {
            contacted: Some(Fact::at(t(1))),
            ..Default::default()
        };
        assert_eq!(derive_stage(&i).stage, WhatsappStage::Contacted);
        i.replied = Some(Fact::at(t(2)));
        assert_eq!(derive_stage(&i).stage, WhatsappStage::Replied);
        i.wants_call = Some(Fact::at(t(3)));
        assert_eq!(derive_stage(&i).stage, WhatsappStage::WantsCall);
        i.lost = Some(Fact::at(t(3)));
        assert_eq!(derive_stage(&i).stage, WhatsappStage::NoThanks);
        i.call_booked = Some(Fact::at(t(4)));
        assert_eq!(derive_stage(&i).stage, WhatsappStage::CallBooked);
        i.quote_sent = Some(Fact::at(t(5)));
        assert_eq!(derive_stage(&i).stage, WhatsappStage::QuoteSent);
        i.client = Some(Fact::at(t(6)));
        assert_eq!(derive_stage(&i).stage, WhatsappStage::Client);
    }

    #[test]
    fn queued_is_the_lowest_automatic_stage_and_is_not_manual() {
        // GUARD: an approved, unsent opener belongs in the pipeline until the first send, but
        // every contact, reply, and manually selected stage remains more authoritative.
        let mut i = StageInputs {
            queued: Some(Fact::at(t(1))),
            ..Default::default()
        };
        assert_eq!(derive_stage(&i).stage, WhatsappStage::Queued);

        i.contacted = Some(Fact::at(t(2)));
        assert_eq!(derive_stage(&i).stage, WhatsappStage::Contacted);

        i.replied = Some(Fact::at(t(3)));
        assert_eq!(derive_stage(&i).stage, WhatsappStage::Replied);

        i.contacted = None;
        i.replied = None;
        i.queued = None;
        assert_eq!(derive_stage(&i).stage, WhatsappStage::None);

        let manual_contacted = StageInputs {
            queued: Some(Fact::at(t(9))),
            manual: manual(WhatsappStage::Contacted, 2),
            ..Default::default()
        };
        assert_eq!(
            derive_stage(&manual_contacted).stage,
            WhatsappStage::Contacted
        );
        assert_eq!(WhatsappStage::parse_manual("queued"), None);
    }

    #[test]
    fn no_thanks_and_stopped_are_told_apart_by_the_reason() {
        // GUARD: both opt out; the stage label comes from the stored reason.
        let no_thanks = StageInputs {
            opt_out: Some((OptOutKind::from_reason(Some("no_thanks")), t(2))),
            replied: Some(Fact::at(t(2))),
            ..Default::default()
        };
        assert_eq!(derive_stage(&no_thanks).stage, WhatsappStage::NoThanks);
        let stopped = StageInputs {
            opt_out: Some((OptOutKind::from_reason(Some("stop")), t(2))),
            ..Default::default()
        };
        assert_eq!(derive_stage(&stopped).stage, WhatsappStage::Stopped);
        // Rows written before the desk, and rows with no reason, read as stopped.
        for old in [Some("asked to stop"), None, Some("")] {
            assert_eq!(OptOutKind::from_reason(old), OptOutKind::Stop);
        }
    }

    #[test]
    fn an_opt_out_beats_everything_else() {
        let i = StageInputs {
            opt_out: Some((OptOutKind::Stop, t(7))),
            not_on_whatsapp: Some(Fact::at(t(8))),
            manual: manual(WhatsappStage::Client, 9),
            client: Some(Fact::at(t(9))),
            ..Default::default()
        };
        assert_eq!(derive_stage(&i).stage, WhatsappStage::Stopped);
    }

    #[test]
    fn not_on_whatsapp_beats_a_manual_stage_and_the_derived_ones() {
        let i = StageInputs {
            not_on_whatsapp: Some(Fact::at(t(8))),
            manual: manual(WhatsappStage::Contacted, 9),
            contacted: Some(Fact::at(t(1))),
            ..Default::default()
        };
        assert_eq!(derive_stage(&i).stage, WhatsappStage::NotOnWhatsapp);
    }

    #[test]
    fn manual_stage_wins_over_an_older_or_equal_fact() {
        // GUARD: stage precedence. A card the owner moved stays put until a newer event arrives.
        let mut i = StageInputs {
            manual: manual(WhatsappStage::CallBooked, 5),
            wants_call: Some(Fact::at(t(3))),
            replied: Some(Fact::at(t(3))),
            ..Default::default()
        };
        let r = derive_stage(&i);
        assert_eq!(r.stage, WhatsappStage::CallBooked);
        assert_eq!(r.set_by, StageSetBy::Manual("ab".repeat(32)));
        assert_eq!(r.changed_at, Some(t(5)));
        // Same instant is not newer.
        i.manual = manual(WhatsappStage::Contacted, 3);
        assert_eq!(derive_stage(&i).stage, WhatsappStage::Contacted);
    }

    #[test]
    fn a_newer_fact_that_implies_a_later_stage_overrides_a_manual_one() {
        let i = StageInputs {
            manual: manual(WhatsappStage::Contacted, 3),
            wants_call: Some(Fact::at(t(5))),
            replied: Some(Fact::at(t(5))),
            ..Default::default()
        };
        let r = derive_stage(&i);
        assert_eq!(r.stage, WhatsappStage::WantsCall);
        assert_eq!(r.set_by, StageSetBy::Auto);
        assert_eq!(r.changed_at, Some(t(5)));
    }

    #[test]
    fn a_manual_stage_never_moves_backwards_automatically() {
        for (manual_stage, fact_inputs) in [
            (
                WhatsappStage::WantsCall,
                StageInputs {
                    replied: Some(Fact::at(t(9))),
                    contacted: Some(Fact::at(t(9))),
                    ..Default::default()
                },
            ),
            (
                WhatsappStage::Client,
                StageInputs {
                    quote_sent: Some(Fact::at(t(9))),
                    ..Default::default()
                },
            ),
            (
                WhatsappStage::Replied,
                StageInputs {
                    contacted: Some(Fact::at(t(9))),
                    ..Default::default()
                },
            ),
        ] {
            let i = StageInputs {
                manual: manual(manual_stage, 2),
                ..fact_inputs
            };
            assert_eq!(derive_stage(&i).stage, manual_stage, "{manual_stage:?}");
        }
    }

    #[test]
    fn a_fact_with_no_time_never_overrides_a_manual_stage() {
        let i = StageInputs {
            manual: manual(WhatsappStage::Contacted, 2),
            client: Some(Fact { at: None }),
            ..Default::default()
        };
        assert_eq!(derive_stage(&i).stage, WhatsappStage::Contacted);
        // Without a manual stage it still reads as client.
        let i = StageInputs {
            client: Some(Fact { at: None }),
            ..Default::default()
        };
        assert_eq!(derive_stage(&i).stage, WhatsappStage::Client);
    }

    #[test]
    fn a_manual_no_thanks_is_revived_only_by_a_positive_signal() {
        let base = StageInputs {
            manual: manual(WhatsappStage::NoThanks, 2),
            ..Default::default()
        };
        let plain_reply = StageInputs {
            replied: Some(Fact::at(t(5))),
            contacted: Some(Fact::at(t(5))),
            ..base.clone()
        };
        assert_eq!(derive_stage(&plain_reply).stage, WhatsappStage::NoThanks);
        let tap = StageInputs {
            wants_call: Some(Fact::at(t(5))),
            ..base
        };
        assert_eq!(derive_stage(&tap).stage, WhatsappStage::WantsCall);
    }

    #[test]
    fn ready_to_call_holds_until_a_newer_later_fact() {
        // GUARD: `ready_to_call` is above `wants_call` and below `call_booked` on the ladder.
        // A new "call me" tap or reply must not pull the contact back out of it, and a call
        // booked afterwards must move it on.
        let ready = StageInputs {
            manual: manual(WhatsappStage::ReadyToCall, 5),
            wants_call: Some(Fact::at(t(7))),
            replied: Some(Fact::at(t(7))),
            contacted: Some(Fact::at(t(8))),
            ..Default::default()
        };
        let held = derive_stage(&ready);
        assert_eq!(held.stage, WhatsappStage::ReadyToCall);
        assert_eq!(held.set_by, StageSetBy::Manual("ab".repeat(32)));
        assert_eq!(held.changed_at, Some(t(5)));

        // A call booked before the hand-set stage does not override it.
        let older_booking = StageInputs {
            call_booked: Some(Fact::at(t(4))),
            ..ready.clone()
        };
        assert_eq!(
            derive_stage(&older_booking).stage,
            WhatsappStage::ReadyToCall
        );

        let booked = StageInputs {
            call_booked: Some(Fact::at(t(9))),
            ..ready
        };
        let moved = derive_stage(&booked);
        assert_eq!(moved.stage, WhatsappStage::CallBooked);
        assert_eq!(moved.set_by, StageSetBy::Auto);
    }

    #[test]
    fn no_fact_alone_implies_ready_to_call() {
        // Every fact set, no manual stage: the result is never `ready_to_call`.
        let all = StageInputs {
            wants_call: Some(Fact::at(t(3))),
            replied: Some(Fact::at(t(3))),
            contacted: Some(Fact::at(t(2))),
            queued: Some(Fact::at(t(1))),
            ..Default::default()
        };
        assert_eq!(derive_stage(&all).stage, WhatsappStage::WantsCall);
    }

    #[test]
    fn the_design_stages_sit_between_wants_call_and_ready_to_call_in_ladder_order() {
        // GUARD: R1 ladder order. Every later stage must rank strictly above the one before it,
        // so a fact only moves a lead forward past a manual stage, never back.
        let ladder = [
            WhatsappStage::None,
            WhatsappStage::Contacted,
            WhatsappStage::Replied,
            WhatsappStage::WantsCall,
            WhatsappStage::ApprovedForDesign,
            WhatsappStage::DesignReady,
            WhatsappStage::ReadyToShow,
            WhatsappStage::Shown,
            WhatsappStage::ReadyToCall,
            WhatsappStage::CallBooked,
            WhatsappStage::QuoteSent,
            WhatsappStage::Client,
        ];
        for pair in ladder.windows(2) {
            assert!(
                pair[0].rank() < pair[1].rank(),
                "{} must rank below {}",
                pair[0].as_str(),
                pair[1].as_str()
            );
        }
        // The documented names are exactly these strings.
        assert_eq!(
            WhatsappStage::ApprovedForDesign.as_str(),
            "approved_for_design"
        );
        assert_eq!(WhatsappStage::DesignReady.as_str(), "design_ready");
        assert_eq!(WhatsappStage::ReadyToShow.as_str(), "ready_to_show");
        assert_eq!(WhatsappStage::Shown.as_str(), "shown");
    }

    #[test]
    fn a_reply_or_tap_after_a_design_stage_does_not_move_the_lead_back() {
        // GUARD: a reply (`replied`) or a "call me" tap (`wants_call`) is below every design
        // stage, so a newer one never pulls the lead out of the design pipeline.
        for design in [
            WhatsappStage::ApprovedForDesign,
            WhatsappStage::DesignReady,
            WhatsappStage::ReadyToShow,
            WhatsappStage::Shown,
        ] {
            let inputs = StageInputs {
                manual: manual(design, 5),
                wants_call: Some(Fact::at(t(7))),
                replied: Some(Fact::at(t(8))),
                contacted: Some(Fact::at(t(9))),
                ..Default::default()
            };
            let held = derive_stage(&inputs);
            assert_eq!(held.stage, design, "{}", design.as_str());
            assert_eq!(held.set_by, StageSetBy::Manual("ab".repeat(32)));
            assert_eq!(held.changed_at, Some(t(5)));
        }
    }

    #[test]
    fn a_booked_call_after_shown_moves_the_lead_to_call_booked() {
        let shown = StageInputs {
            manual: manual(WhatsappStage::Shown, 5),
            call_booked: Some(Fact::at(t(9))),
            ..Default::default()
        };
        let moved = derive_stage(&shown);
        assert_eq!(moved.stage, WhatsappStage::CallBooked);
        assert_eq!(moved.set_by, StageSetBy::Auto);
        // A call booked BEFORE the lead was marked shown does not override it.
        let older = StageInputs {
            manual: manual(WhatsappStage::Shown, 5),
            call_booked: Some(Fact::at(t(4))),
            ..Default::default()
        };
        assert_eq!(derive_stage(&older).stage, WhatsappStage::Shown);
        // A quote or a client record after a design stage moves it on too.
        let client = StageInputs {
            manual: manual(WhatsappStage::DesignReady, 5),
            client: Some(Fact::at(t(9))),
            ..Default::default()
        };
        assert_eq!(derive_stage(&client).stage, WhatsappStage::Client);
    }

    #[test]
    fn an_opt_out_beats_every_design_stage() {
        for design in [
            WhatsappStage::ApprovedForDesign,
            WhatsappStage::DesignReady,
            WhatsappStage::ReadyToShow,
            WhatsappStage::Shown,
        ] {
            let stopped = StageInputs {
                opt_out: Some((OptOutKind::Stop, t(7))),
                manual: manual(design, 9),
                ..Default::default()
            };
            assert_eq!(derive_stage(&stopped).stage, WhatsappStage::Stopped);
            let no_thanks = StageInputs {
                opt_out: Some((OptOutKind::NoThanks, t(7))),
                manual: manual(design, 9),
                ..Default::default()
            };
            assert_eq!(derive_stage(&no_thanks).stage, WhatsappStage::NoThanks);
            let undeliverable = StageInputs {
                not_on_whatsapp: Some(Fact::at(t(7))),
                manual: manual(design, 9),
                ..Default::default()
            };
            assert_eq!(
                derive_stage(&undeliverable).stage,
                WhatsappStage::NotOnWhatsapp
            );
        }
    }

    #[test]
    fn no_fact_alone_implies_a_design_stage() {
        // Every fact set, no manual stage: the result is never one of the design stages.
        let all = StageInputs {
            client: None,
            wants_call: Some(Fact::at(t(3))),
            replied: Some(Fact::at(t(3))),
            contacted: Some(Fact::at(t(2))),
            queued: Some(Fact::at(t(1))),
            ..Default::default()
        };
        let stage = derive_stage(&all).stage;
        assert_eq!(stage, WhatsappStage::WantsCall);
        assert!(!matches!(
            stage,
            WhatsappStage::ApprovedForDesign
                | WhatsappStage::DesignReady
                | WhatsappStage::ReadyToShow
                | WhatsappStage::Shown
        ));
    }

    #[test]
    fn only_deskable_stages_can_be_set_by_hand() {
        for ok in [
            "contacted",
            "replied",
            "wants_call",
            "approved_for_design",
            "design_ready",
            "ready_to_show",
            "shown",
            "ready_to_call",
            "call_booked",
            "quote_sent",
            "client",
            "no_thanks",
        ] {
            let stage = WhatsappStage::parse_manual(ok).expect(ok);
            assert_eq!(stage.as_str(), ok);
        }
        for bad in [
            "queued",
            "stopped",
            "not_on_whatsapp",
            "none",
            "",
            "Client",
            "won",
        ] {
            assert_eq!(WhatsappStage::parse_manual(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_the_documented_meta_code_means_not_on_whatsapp() {
        assert!(is_not_on_whatsapp_code("131026"));
        assert!(is_not_on_whatsapp_code(" 131026 "));
        for other in ["131049", "131048", "130472", "190", "", "1310260"] {
            assert!(!is_not_on_whatsapp_code(other), "{other}");
        }
    }
}
