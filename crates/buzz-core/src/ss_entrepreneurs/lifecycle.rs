//! Entrepreneur lifecycle, training, practice, pause and trial rules.
//!
//! Pure: every date is passed in. Calendar days are Africa/Johannesburg days; where an
//! instant comes in, it is converted to a Johannesburg date here.

use chrono::{DateTime, Days, NaiveDate, Utc};
use chrono_tz::Africa::Johannesburg;

/// Where an entrepreneur is in their life with us (`ss_entrepreneurs.status`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// Applied, not yet decided.
    Applied,
    /// On the waiting list.
    Waiting,
    /// Turned down.
    Declined,
    /// Approved, joining (agreement and training to do).
    Approved,
    /// Making trial calls.
    Trial,
    /// Fully active.
    Active,
    /// On a break they asked for.
    OnBreak,
    /// Paused (no activity, or by an admin).
    Paused,
    /// Left. Terminal.
    Left,
}

impl Status {
    /// The stored text value.
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Applied => "applied",
            Status::Waiting => "waiting",
            Status::Declined => "declined",
            Status::Approved => "approved",
            Status::Trial => "trial",
            Status::Active => "active",
            Status::OnBreak => "on_break",
            Status::Paused => "paused",
            Status::Left => "left",
        }
    }

    /// Read a stored text value.
    pub fn parse(text: &str) -> Option<Status> {
        Some(match text {
            "applied" => Status::Applied,
            "waiting" => Status::Waiting,
            "declined" => Status::Declined,
            "approved" => Status::Approved,
            "trial" => Status::Trial,
            "active" => Status::Active,
            "on_break" => Status::OnBreak,
            "paused" => Status::Paused,
            "left" => Status::Left,
            _ => return None,
        })
    }
}

/// Something that happens to an entrepreneur.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Put on the waiting list.
    Waitlist,
    /// Approved to join.
    Approve,
    /// Turned down.
    Decline,
    /// A declined person applies again (the date gate is [`apply_again_from`]).
    ApplyAgain,
    /// Training done: trial calls begin.
    StartTrial,
    /// Trial passed: fully active.
    PassTrial,
    /// Starts a break.
    TakeBreak,
    /// Paused (no activity, or an admin).
    Pause,
    /// Back from a break, or resumed after a pause.
    Resume,
    /// Leaves for good.
    Leave,
}

/// An event that is not allowed from this status.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("illegal lifecycle move: {event:?} from {from:?}")]
pub struct Illegal {
    /// The status the person was in.
    pub from: Status,
    /// The event that was refused.
    pub event: Event,
}

/// Apply an event to a status. `Left` accepts nothing; `Declined` accepts only `ApplyAgain`.
pub fn transition(status: Status, event: Event) -> Result<Status, Illegal> {
    use Event as E;
    use Status as S;
    let next = match (status, event) {
        (S::Applied, E::Waitlist) => S::Waiting,
        (S::Applied | S::Waiting, E::Approve) => S::Approved,
        (S::Applied | S::Waiting, E::Decline) => S::Declined,
        (S::Declined, E::ApplyAgain) => S::Applied,
        (S::Approved, E::StartTrial) => S::Trial,
        (S::Trial, E::PassTrial) => S::Active,
        (S::Active, E::TakeBreak) => S::OnBreak,
        (S::Active | S::OnBreak, E::Pause) => S::Paused,
        (S::OnBreak | S::Paused, E::Resume) => S::Active,
        (S::Approved | S::Trial | S::Active | S::OnBreak | S::Paused, E::Leave) => S::Left,
        _ => {
            return Err(Illegal {
                from: status,
                event,
            })
        }
    };
    Ok(next)
}

/// How many more people fit under the cap. Only active people are counted by the caller
/// (joining people do not use a place).
pub fn room(cap: u32, active: u32) -> u32 {
    cap.saturating_sub(active)
}

/// The result of marking a quiz.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuizResult {
    /// Right answers.
    pub score: usize,
    /// Questions asked.
    pub total: usize,
    /// Whether `score` reached the pass mark.
    pub passed: bool,
    /// Zero-based indexes of the wrong answers, in order.
    pub wrong: Vec<usize>,
}

/// Why a quiz could not be marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum QuizError {
    /// The answers do not line up with the key.
    #[error("expected {expected} answers, got {got}")]
    WrongLength {
        /// Questions in the key.
        expected: usize,
        /// Answers given.
        got: usize,
    },
    /// The key has no questions.
    #[error("the quiz has no questions")]
    EmptyKey,
}

/// Mark a quiz: one answer index per question against the key.
pub fn quiz(answers: &[u8], key: &[u8], pass_mark: usize) -> Result<QuizResult, QuizError> {
    if key.is_empty() {
        return Err(QuizError::EmptyKey);
    }
    if answers.len() != key.len() {
        return Err(QuizError::WrongLength {
            expected: key.len(),
            got: answers.len(),
        });
    }
    let wrong: Vec<usize> = answers
        .iter()
        .zip(key)
        .enumerate()
        .filter(|(_, (given, right))| given != right)
        .map(|(index, _)| index)
        .collect();
    let score = key.len() - wrong.len();
    Ok(QuizResult {
        score,
        total: key.len(),
        passed: score >= pass_mark,
        wrong,
    })
}

/// Did the practice call tick enough checks? `checks` holds one flag per check.
pub fn practice_passed(checks: &[bool], needed: usize) -> bool {
    checks.iter().filter(|ticked| **ticked).count() >= needed
}

/// Whole Johannesburg calendar days with no activity before `today`.
///
/// The day of the last activity and `today` itself are not counted: only the days in between,
/// which are over and had no recorded call or chat reply. Activity at 23:59 on the 17th and a
/// sweep on the 31st give 13 (the 18th to the 30th), never 14, so nobody is counted a day
/// early. Never negative. `today` is a Johannesburg date.
pub fn whole_idle_days(last_activity: DateTime<Utc>, today: NaiveDate) -> i64 {
    let last_day = last_activity.with_timezone(&Johannesburg).date_naive();
    (today - last_day).num_days().saturating_sub(1).max(0)
}

/// Should this person be paused for no activity (`entrepreneurs.pause_after_days`)?
///
/// Only an `Active` person is ever auto-paused. Someone on a break, already paused, on trial,
/// or anywhere else in the lifecycle is not (the lifecycle table allows `Pause` only from
/// `Active` or `OnBreak`, and a break is never cut short by the sweep). The person is paused
/// once [`whole_idle_days`] reaches `days`: with 14, activity on 1 Dec pauses on 16 Dec (the
/// 2nd to the 15th were idle) and not on 15 Dec.
pub fn should_pause(
    status: Status,
    last_activity: DateTime<Utc>,
    today: NaiveDate,
    days: u32,
) -> bool {
    status == Status::Active && whole_idle_days(last_activity, today) >= i64::from(days)
}

/// The checks on a voice note (Task 41 fills them; the server verifies quotes first).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VoiceChecks {
    /// Spoke clearly.
    pub clear: bool,
    /// Explained the offer.
    pub explained_offer: bool,
    /// Gave a price.
    pub gave_price: bool,
    /// Asked for a next step. Shown on the board but not part of the rating.
    pub asked_next_step: bool,
}

/// The rating chip on an application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rating {
    /// Clear, explained the offer and gave the price.
    Strong,
    /// Two of those three.
    Fair,
    /// Fewer than two.
    Weak,
}

/// Rate a voice note from its checks: clear, explained the offer, gave a price.
pub fn rating(checks: &VoiceChecks) -> Rating {
    let met = [checks.clear, checks.explained_offer, checks.gave_price]
        .into_iter()
        .filter(|ok| *ok)
        .count();
    match met {
        3 => Rating::Strong,
        2 => Rating::Fair,
        _ => Rating::Weak,
    }
}

/// The first day a declined person may apply again: `days` after the decline.
pub fn apply_again_from(declined_on: NaiveDate, days: u32) -> NaiveDate {
    declined_on
        .checked_add_days(Days::new(u64::from(days)))
        .unwrap_or(NaiveDate::MAX)
}

/// Has the trial got enough recorded calls (`entrepreneurs.trial_calls`, 5)?
pub fn trial_done(recorded: u32, needed: u32) -> bool {
    recorded >= needed
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
