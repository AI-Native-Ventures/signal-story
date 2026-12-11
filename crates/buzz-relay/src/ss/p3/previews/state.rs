//! The life of a preview: its states and the moves between them. Pure, no I/O.
//!
//! ```text
//! building -> held_back | ready | ready_test | closed
//! held_back -> sent | building | closed
//! ready -> sent | building | closed
//! ready_test -> ready | building | closed
//! sent -> opened | changes_asked | paid | closed
//! opened -> changes_asked | paid | closed
//! changes_asked -> held_back | ready | ready_test | sent | paid | closed
//! paid -> closed
//! closed -> (nothing)
//! ```
//!
//! `held_back` is a preview a person must look at before the owner sees it (`ready` ones are sent
//! by the Designer alone). `ready_test` is a finished preview made while test mode is on: nothing
//! is sent. `changes_asked` goes straight back to `sent` once the change is built and approved.
//! A paid preview never builds again, and a closed one never comes back: a new preview is a new
//! row.

use std::fmt;

/// Where a preview is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PreviewState {
    /// The Designer is working on it.
    Building,
    /// Finished but waiting for a person (see [`HeldReason`]).
    HeldBack,
    /// Finished and clean: the Designer may send it.
    Ready,
    /// Finished while test mode is on: nothing is sent.
    ReadyTest,
    /// The owner has the link.
    Sent,
    /// The owner opened the link.
    Opened,
    /// The owner asked for a change.
    ChangesAsked,
    /// The owner paid.
    Paid,
    /// Over: never shown again.
    Closed,
}

impl PreviewState {
    /// Every state, in the order of the life above.
    pub const ALL: [PreviewState; 9] = [
        PreviewState::Building,
        PreviewState::HeldBack,
        PreviewState::Ready,
        PreviewState::ReadyTest,
        PreviewState::Sent,
        PreviewState::Opened,
        PreviewState::ChangesAsked,
        PreviewState::Paid,
        PreviewState::Closed,
    ];

    /// The value stored in `ss_previews.state`.
    pub fn as_str(self) -> &'static str {
        match self {
            PreviewState::Building => "building",
            PreviewState::HeldBack => "held_back",
            PreviewState::Ready => "ready",
            PreviewState::ReadyTest => "ready_test",
            PreviewState::Sent => "sent",
            PreviewState::Opened => "opened",
            PreviewState::ChangesAsked => "changes_asked",
            PreviewState::Paid => "paid",
            PreviewState::Closed => "closed",
        }
    }

    /// Parse a stored state.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == text)
    }

    /// Whether the owner's link shows the site in this state. A held back, building or test
    /// preview is never visible to the owner.
    pub fn owner_can_see(self) -> bool {
        matches!(
            self,
            PreviewState::Sent
                | PreviewState::Opened
                | PreviewState::ChangesAsked
                | PreviewState::Paid
        )
    }
}

impl fmt::Display for PreviewState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a finished preview waits for a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HeldReason {
    /// The site check failed three times.
    LintFailed,
    /// The Designer's own check flagged something or it said it was unsure.
    SelfCheck,
    /// One in ten clean previews is looked at by a person.
    SpotCheck,
}

impl HeldReason {
    /// Every reason.
    pub const ALL: [HeldReason; 3] = [
        HeldReason::LintFailed,
        HeldReason::SelfCheck,
        HeldReason::SpotCheck,
    ];

    /// The value stored in `ss_previews.held_reason`.
    pub fn as_str(self) -> &'static str {
        match self {
            HeldReason::LintFailed => "lint_failed",
            HeldReason::SelfCheck => "self_check",
            HeldReason::SpotCheck => "spot_check",
        }
    }

    /// Parse a stored reason.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == text)
    }
}

/// A move the life of a preview does not allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a preview cannot go from {from} to {to}")]
pub struct IllegalTransition {
    /// Where it was.
    pub from: PreviewState,
    /// Where the caller wanted it.
    pub to: PreviewState,
}

/// The states a preview in `from` may move to.
pub fn next_states(from: PreviewState) -> &'static [PreviewState] {
    use PreviewState::*;
    match from {
        Building => &[HeldBack, Ready, ReadyTest, Closed],
        HeldBack => &[Sent, Building, Closed],
        Ready => &[Sent, Building, Closed],
        ReadyTest => &[Ready, Building, Closed],
        Sent => &[Opened, ChangesAsked, Paid, Closed],
        Opened => &[ChangesAsked, Paid, Closed],
        ChangesAsked => &[HeldBack, Ready, ReadyTest, Sent, Paid, Closed],
        Paid => &[Closed],
        Closed => &[],
    }
}

/// Check a move. A move to the same state is illegal too: a caller that wants "make sure it is
/// sent" reads the state first.
pub fn check(from: PreviewState, to: PreviewState) -> Result<(), IllegalTransition> {
    if next_states(from).contains(&to) {
        Ok(())
    } else {
        Err(IllegalTransition { from, to })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PreviewState::*;

    /// Every allowed move, written out a second time on purpose: the table above and this list
    /// are two statements of the same rule, and the test compares all 81 pairs against it.
    const ALLOWED: [(PreviewState, PreviewState); 27] = [
        (Building, HeldBack),
        (Building, Ready),
        (Building, ReadyTest),
        (Building, Closed),
        (HeldBack, Sent),
        (HeldBack, Building),
        (HeldBack, Closed),
        (Ready, Sent),
        (Ready, Building),
        (Ready, Closed),
        (ReadyTest, Ready),
        (ReadyTest, Building),
        (ReadyTest, Closed),
        (Sent, Opened),
        (Sent, ChangesAsked),
        (Sent, Paid),
        (Sent, Closed),
        (Opened, ChangesAsked),
        (Opened, Paid),
        (Opened, Closed),
        (ChangesAsked, HeldBack),
        (ChangesAsked, Ready),
        (ChangesAsked, ReadyTest),
        (ChangesAsked, Sent),
        (ChangesAsked, Paid),
        (ChangesAsked, Closed),
        (Paid, Closed),
    ];

    #[test]
    fn state_machine_table() {
        // The brief's walk: building -> held_back -> sent -> opened -> changes_asked -> sent.
        for (from, to) in [
            (Building, HeldBack),
            (HeldBack, Sent),
            (Sent, Opened),
            (Opened, ChangesAsked),
            (ChangesAsked, Sent),
        ] {
            assert_eq!(check(from, to), Ok(()), "{from} -> {to}");
        }
        // And the two the brief says are refused.
        assert_eq!(
            check(Paid, Building),
            Err(IllegalTransition {
                from: Paid,
                to: Building
            })
        );
        assert_eq!(
            check(Closed, Sent),
            Err(IllegalTransition {
                from: Closed,
                to: Sent
            })
        );

        // Every one of the 81 pairs against the second statement of the rule.
        for from in PreviewState::ALL {
            for to in PreviewState::ALL {
                let expected = ALLOWED.contains(&(from, to));
                assert_eq!(check(from, to).is_ok(), expected, "{from} -> {to}");
            }
        }
    }

    #[test]
    fn a_state_never_moves_to_itself_and_closed_is_final() {
        for state in PreviewState::ALL {
            assert!(check(state, state).is_err(), "{state} -> {state}");
        }
        assert!(next_states(Closed).is_empty());
    }

    #[test]
    fn names_round_trip() {
        for state in PreviewState::ALL {
            assert_eq!(PreviewState::parse(state.as_str()), Some(state));
        }
        assert_eq!(PreviewState::parse("Building"), None);
        for reason in HeldReason::ALL {
            assert_eq!(HeldReason::parse(reason.as_str()), Some(reason));
        }
    }

    #[test]
    fn only_a_sent_preview_is_visible_to_the_owner() {
        let visible: Vec<_> = PreviewState::ALL
            .into_iter()
            .filter(|s| s.owner_can_see())
            .collect();
        assert_eq!(visible, vec![Sent, Opened, ChangesAsked, Paid]);
    }
}
