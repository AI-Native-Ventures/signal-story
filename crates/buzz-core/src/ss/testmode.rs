//! Test mode: agents do the work, but nothing leaves the building.
//!
//! Two switches exist, a global one and one per agent. Either one turns an
//! effect into a simulation. Phases 3 to 5 reuse this decision.

/// A thing an agent does that touches the outside world.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Effect {
    /// Send a WhatsApp message.
    SendWhatsapp,
    /// Pay for a search (Outscraper).
    PaidSearch,
    /// Publish a live website.
    PublishLive,
    /// Charge money.
    Charge,
}

impl Effect {
    /// Stable name for logs and activity rows.
    pub fn as_str(self) -> &'static str {
        match self {
            Effect::SendWhatsapp => "send_whatsapp",
            Effect::PaidSearch => "paid_search",
            Effect::PublishLive => "publish_live",
            Effect::Charge => "charge",
        }
    }
}

/// What to do with an effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Do it for real.
    Run,
    /// Pretend: record that it would have happened, touch nothing outside.
    Simulate,
}

/// Decide an effect. `global` is the global switch, `agent_on` is the switch of the
/// agent doing the effect (not any other agent's). Any switch on means Simulate.
///
/// `effect` makes every call site name what it is about to do. No effect has its own
/// rule today: all four follow the same two switches, so the answer does not depend on
/// it.
pub fn decide(global: bool, agent_on: bool, effect: Effect) -> Decision {
    let _ = effect;
    if global || agent_on {
        Decision::Simulate
    } else {
        Decision::Run
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Effect; 4] = [
        Effect::SendWhatsapp,
        Effect::PaidSearch,
        Effect::PublishLive,
        Effect::Charge,
    ];

    #[test]
    fn test_mode_matrix() {
        for e in ALL {
            assert_eq!(decide(true, false, e), Decision::Simulate, "global on");
            assert_eq!(decide(false, true, e), Decision::Simulate, "agent on");
            assert_eq!(decide(true, true, e), Decision::Simulate, "both on");
            assert_eq!(decide(false, false, e), Decision::Run, "both off");
        }
    }

    #[test]
    fn agent_switch_is_per_agent() {
        // Messenger on, Scout off, global off: the caller passes each agent's own switch.
        assert_eq!(
            decide(false, true, Effect::SendWhatsapp),
            Decision::Simulate
        );
        assert_eq!(decide(false, false, Effect::PaidSearch), Decision::Run);
    }

    #[test]
    fn effect_names_are_stable() {
        assert_eq!(Effect::SendWhatsapp.as_str(), "send_whatsapp");
        assert_eq!(Effect::PaidSearch.as_str(), "paid_search");
        assert_eq!(Effect::PublishLive.as_str(), "publish_live");
        assert_eq!(Effect::Charge.as_str(), "charge");
    }
}
