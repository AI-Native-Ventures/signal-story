//! Signal Story pipeline stages and the rules for moving between them. Pure, no I/O.

use std::collections::HashSet;

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

/// One column of the Pipeline board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    /// Accepted lead, nothing sent yet.
    NotContacted,
    /// The offer went out.
    OfferSent,
    /// The owner replied "Build it".
    SaidBuildIt,
    /// The preview was sent.
    PreviewSent,
    /// The owner opened the preview and has not paid.
    OpenedNotPaying,
    /// A paying client.
    Paying,
    /// Lost.
    Lost,
}

/// Why a hand move was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveError {
    /// A hand move into Paying: only a payment does that.
    PayingNeedsPayment,
    /// A hand move out of Paying: billing owns that stage.
    PayingIsOwnedByBilling,
    /// The card is already in that stage.
    SameStage,
}

/// What made the system move a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// The offer message went out.
    OfferSent,
    /// The owner replied "Build it".
    BuildItReply,
    /// The preview was sent.
    PreviewSent,
    /// The owner opened the preview.
    PreviewOpened,
    /// A payment was confirmed.
    PaymentConfirmed,
    /// The owner replied Stop.
    StopReply,
    /// The owner replied "No thanks" or "Not interested".
    NoThanksReply,
}

/// One time a business entered a stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    /// The business.
    pub business: Uuid,
    /// The stage it entered.
    pub stage: Stage,
}

impl Stage {
    /// Every stage, in board order.
    pub const ALL: [Stage; 7] = [
        Stage::NotContacted,
        Stage::OfferSent,
        Stage::SaidBuildIt,
        Stage::PreviewSent,
        Stage::OpenedNotPaying,
        Stage::Paying,
        Stage::Lost,
    ];

    /// The snake_case name stored in the database and sent over the API.
    pub fn as_str(self) -> &'static str {
        match self {
            Stage::NotContacted => "not_contacted",
            Stage::OfferSent => "offer_sent",
            Stage::SaidBuildIt => "said_build_it",
            Stage::PreviewSent => "preview_sent",
            Stage::OpenedNotPaying => "opened_not_paying",
            Stage::Paying => "paying",
            Stage::Lost => "lost",
        }
    }

    /// Parse a stored snake_case name. Anything else is `None`.
    pub fn parse(s: &str) -> Option<Stage> {
        Stage::ALL.into_iter().find(|st| st.as_str() == s)
    }

    /// The column before this one on the board, or `None` for the first column and for Lost
    /// (Lost is a side exit, not a step).
    fn previous(self) -> Option<Stage> {
        match self {
            Stage::NotContacted | Stage::Lost => None,
            Stage::OfferSent => Some(Stage::NotContacted),
            Stage::SaidBuildIt => Some(Stage::OfferSent),
            Stage::PreviewSent => Some(Stage::SaidBuildIt),
            Stage::OpenedNotPaying => Some(Stage::PreviewSent),
            Stage::Paying => Some(Stage::OpenedNotPaying),
        }
    }
}

impl serde::Serialize for Stage {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for Stage {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Stage::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("unknown stage: {s}")))
    }
}

/// Whether an admin may move a card by hand from `from` to `to`.
///
/// Any move between the other stages is allowed (including reopening a lost lead). Paying is
/// set only by a payment and left only by billing, so a hand move into or out of it is refused.
pub fn can_hand_move(from: Stage, to: Stage) -> Result<(), MoveError> {
    if from == to {
        Err(MoveError::SameStage)
    } else if from == Stage::Paying {
        Err(MoveError::PayingIsOwnedByBilling)
    } else if to == Stage::Paying {
        Err(MoveError::PayingNeedsPayment)
    } else {
        Ok(())
    }
}

/// Whether the system may move a card from `from` to `to` because of `cause`.
///
/// Each cause names its one target stage and the stages it may start from; a cause never moves a
/// card anywhere else, and never backwards. A card already in Paying or Lost is left alone by
/// replies (billing owns Paying; a person reopens Lost).
pub fn can_system_move(from: Stage, to: Stage, cause: Cause) -> bool {
    match cause {
        Cause::OfferSent => from == Stage::NotContacted && to == Stage::OfferSent,
        Cause::BuildItReply => {
            matches!(from, Stage::NotContacted | Stage::OfferSent) && to == Stage::SaidBuildIt
        }
        Cause::PreviewSent => from == Stage::SaidBuildIt && to == Stage::PreviewSent,
        Cause::PreviewOpened => from == Stage::PreviewSent && to == Stage::OpenedNotPaying,
        Cause::PaymentConfirmed => from != Stage::Paying && to == Stage::Paying,
        Cause::StopReply | Cause::NoThanksReply => {
            !matches!(from, Stage::Paying | Stage::Lost) && to == Stage::Lost
        }
    }
}

/// Percent of businesses that entered the column before `next` and also entered `next`, rounded
/// to the nearest whole number. Each business counts once however many times it entered.
/// Returns 0 when nobody entered the earlier column, and for the first column and Lost, which
/// have no earlier column.
pub fn move_on_percent(entered: &[Entry], next: Stage) -> u8 {
    let Some(prev) = next.previous() else {
        return 0;
    };
    let in_prev: HashSet<Uuid> = entered
        .iter()
        .filter(|e| e.stage == prev)
        .map(|e| e.business)
        .collect();
    if in_prev.is_empty() {
        return 0;
    }
    let moved: HashSet<Uuid> = entered
        .iter()
        .filter(|e| e.stage == next && in_prev.contains(&e.business))
        .map(|e| e.business)
        .collect();
    let (num, den) = (moved.len() as u64, in_prev.len() as u64);
    // Round half up in integers; num <= den so the result is at most 100.
    ((num * 100 + den / 2) / den) as u8
}

/// The hours a card may wait in a waiting column before it counts as stuck, until the setting
/// `outreach.ignored_hours` says otherwise. The one place this default is written.
pub const DEFAULT_IGNORED_HOURS: u32 = 72;

/// Whether a card has waited in `stage` for more than `hours` since `entered_at`.
///
/// Only the stages that wait on the owner can be stuck: Offer sent, Preview sent and Opened, not
/// paying. The hours come from the caller (setting `outreach.ignored_hours`, 72 by default).
/// Exactly `hours` is not yet stuck; one second more is.
pub fn is_stuck(stage: Stage, entered_at: DateTime<Utc>, now: DateTime<Utc>, hours: u32) -> bool {
    matches!(
        stage,
        Stage::OfferSent | Stage::PreviewSent | Stage::OpenedNotPaying
    ) && now - entered_at > Duration::hours(i64::from(hours))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    const ALL: [Stage; 7] = [
        Stage::NotContacted,
        Stage::OfferSent,
        Stage::SaidBuildIt,
        Stage::PreviewSent,
        Stage::OpenedNotPaying,
        Stage::Paying,
        Stage::Lost,
    ];

    #[test]
    fn stage_names_are_snake_case() {
        for s in ALL {
            let json = serde_json::to_string(&s).unwrap();
            assert_eq!(json, format!("\"{}\"", s.as_str()));
            assert_eq!(serde_json::from_str::<Stage>(&json).unwrap(), s);
            assert_eq!(Stage::parse(s.as_str()), Some(s));
        }
        assert_eq!(Stage::OpenedNotPaying.as_str(), "opened_not_paying");
        assert_eq!(Stage::SaidBuildIt.as_str(), "said_build_it");
        assert_eq!(Stage::parse("nope"), None);
        assert!(serde_json::from_str::<Stage>("\"nope\"").is_err());
    }

    #[test]
    fn hand_moves() {
        assert_eq!(can_hand_move(Stage::OfferSent, Stage::Lost), Ok(()));
        assert_eq!(can_hand_move(Stage::Lost, Stage::OfferSent), Ok(()));
        for from in ALL {
            for to in ALL {
                let got = can_hand_move(from, to);
                let want = if from == to {
                    Err(MoveError::SameStage)
                } else if from == Stage::Paying {
                    Err(MoveError::PayingIsOwnedByBilling)
                } else if to == Stage::Paying {
                    Err(MoveError::PayingNeedsPayment)
                } else {
                    Ok(())
                };
                assert_eq!(got, want, "{from:?} -> {to:?}");
            }
        }
    }

    #[test]
    fn system_moves_go_forward() {
        for from in ALL {
            let ok = can_system_move(from, Stage::SaidBuildIt, Cause::BuildItReply);
            let want = matches!(from, Stage::NotContacted | Stage::OfferSent);
            assert_eq!(ok, want, "build it from {from:?}");
        }
        // A Build it reply never moves a card anywhere else.
        for from in ALL {
            for to in ALL {
                if to != Stage::SaidBuildIt {
                    assert!(!can_system_move(from, to, Cause::BuildItReply));
                }
            }
        }
        assert!(!can_system_move(
            Stage::PreviewSent,
            Stage::SaidBuildIt,
            Cause::BuildItReply
        ));
    }

    #[test]
    fn system_moves_other_causes() {
        assert!(can_system_move(
            Stage::NotContacted,
            Stage::OfferSent,
            Cause::OfferSent
        ));
        assert!(!can_system_move(
            Stage::PreviewSent,
            Stage::OfferSent,
            Cause::OfferSent
        ));
        assert!(can_system_move(
            Stage::SaidBuildIt,
            Stage::PreviewSent,
            Cause::PreviewSent
        ));
        assert!(can_system_move(
            Stage::PreviewSent,
            Stage::OpenedNotPaying,
            Cause::PreviewOpened
        ));
        assert!(!can_system_move(
            Stage::SaidBuildIt,
            Stage::OpenedNotPaying,
            Cause::PreviewOpened
        ));
        assert!(can_system_move(
            Stage::OpenedNotPaying,
            Stage::Paying,
            Cause::PaymentConfirmed
        ));
        assert!(!can_system_move(
            Stage::Paying,
            Stage::Paying,
            Cause::PaymentConfirmed
        ));
        assert!(can_system_move(
            Stage::OfferSent,
            Stage::Lost,
            Cause::StopReply
        ));
        assert!(can_system_move(
            Stage::SaidBuildIt,
            Stage::Lost,
            Cause::NoThanksReply
        ));
        // Billing owns Paying and a lost card stays lost until a person reopens it.
        assert!(!can_system_move(
            Stage::Paying,
            Stage::Lost,
            Cause::StopReply
        ));
        assert!(!can_system_move(Stage::Lost, Stage::Lost, Cause::StopReply));
    }

    fn entries(offer: usize, build_it: usize) -> Vec<Entry> {
        let ids: Vec<Uuid> = (0..offer).map(|_| Uuid::new_v4()).collect();
        let mut v: Vec<Entry> = ids
            .iter()
            .map(|b| Entry {
                business: *b,
                stage: Stage::OfferSent,
            })
            .collect();
        v.extend(ids.iter().take(build_it).map(|b| Entry {
            business: *b,
            stage: Stage::SaidBuildIt,
        }));
        v
    }

    #[test]
    fn move_on_percent_basic() {
        assert_eq!(move_on_percent(&entries(100, 15), Stage::SaidBuildIt), 15);
        assert_eq!(move_on_percent(&[], Stage::SaidBuildIt), 0);
        assert_eq!(move_on_percent(&entries(100, 0), Stage::SaidBuildIt), 0);
        assert_eq!(move_on_percent(&entries(3, 1), Stage::SaidBuildIt), 33);
        assert_eq!(move_on_percent(&entries(3, 2), Stage::SaidBuildIt), 67);
        // The first column has nothing before it.
        assert_eq!(move_on_percent(&entries(10, 5), Stage::NotContacted), 0);
    }

    #[test]
    fn move_on_percent_counts_each_business_once() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let e = vec![
            Entry {
                business: a,
                stage: Stage::OfferSent,
            },
            Entry {
                business: a,
                stage: Stage::OfferSent,
            },
            Entry {
                business: b,
                stage: Stage::OfferSent,
            },
            Entry {
                business: a,
                stage: Stage::SaidBuildIt,
            },
            Entry {
                business: a,
                stage: Stage::SaidBuildIt,
            },
        ];
        assert_eq!(move_on_percent(&e, Stage::SaidBuildIt), 50);
        // A business that skipped the earlier stage does not push the figure over 100.
        let skip = vec![
            Entry {
                business: a,
                stage: Stage::OfferSent,
            },
            Entry {
                business: a,
                stage: Stage::SaidBuildIt,
            },
            Entry {
                business: b,
                stage: Stage::SaidBuildIt,
            },
        ];
        assert_eq!(move_on_percent(&skip, Stage::SaidBuildIt), 100);
    }

    #[test]
    fn stuck_boundary() {
        let now = Utc::now();
        let ago = |s: i64| now - Duration::seconds(s);
        let h72 = 72 * 3600;
        assert!(is_stuck(Stage::OfferSent, ago(h72 + 1), now, 72));
        assert!(!is_stuck(Stage::OfferSent, ago(h72 - 1), now, 72));
        assert!(!is_stuck(Stage::OfferSent, ago(h72), now, 72));
        // The hours come from the argument.
        assert!(is_stuck(Stage::OfferSent, ago(h72 + 1), now, 48));
        assert!(!is_stuck(Stage::OfferSent, ago(h72 + 1), now, 96));
        // Stages that wait on the owner can be stuck; the others never are.
        assert!(is_stuck(Stage::PreviewSent, ago(h72 + 1), now, 72));
        assert!(is_stuck(
            Stage::OpenedNotPaying,
            ago(7 * 24 * 3600 + 1),
            now,
            168
        ));
        for s in [
            Stage::NotContacted,
            Stage::SaidBuildIt,
            Stage::Paying,
            Stage::Lost,
        ] {
            assert!(!is_stuck(s, ago(h72 * 10), now, 72), "{s:?}");
        }
        // A clock that reads before the entry is not stuck.
        assert!(!is_stuck(
            Stage::OfferSent,
            now + Duration::hours(1),
            now,
            72
        ));
    }
}
