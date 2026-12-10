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

/// Johannesburg calendar days from the day of the last activity to `today` (a Johannesburg
/// date): today minus that day, never negative. Activity at any time on 1 Dec and a sweep on
/// 15 Dec give 14.
pub fn idle_days(last_activity: DateTime<Utc>, today: NaiveDate) -> i64 {
    let last_day = last_activity.with_timezone(&Johannesburg).date_naive();
    (today - last_day).num_days().max(0)
}

/// Should this person be paused for no activity (`entrepreneurs.pause_after_days`)?
///
/// Only an `Active` person is ever auto-paused. Someone on a break, already paused, on trial,
/// or anywhere else in the lifecycle is not (the lifecycle table allows `Pause` only from
/// `Active` or `OnBreak`, and a break is never cut short by the sweep). The rule is the plan's:
/// pause when `today` minus the Johannesburg date of the last activity is at least `days`, so
/// with 14, activity on 1 Dec pauses at the 00:10 sweep on 15 Dec and not on 14 Dec. The time
/// of day of the last activity does not matter, only its calendar day.
pub fn should_pause(
    status: Status,
    last_activity: DateTime<Utc>,
    today: NaiveDate,
    days: u32,
) -> bool {
    status == Status::Active && idle_days(last_activity, today) >= i64::from(days)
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

/// Where the portal sends a signed-in entrepreneur first (`nextStep` in `GET /api/ss/team/me`
/// and in the sign-in answer). The portal's route guard allows only the screens of this step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NextStep {
    /// Applied and waiting for a decision ("We have your application").
    Sent,
    /// On the waiting list.
    Waiting,
    /// Turned down ("Not this time").
    Declined,
    /// Approved and has not signed the current agreement.
    Agreement,
    /// Approved and signed: lessons, quiz and the practice call.
    Training,
    /// In the working portal: trial, active, on a break or paused.
    Active,
}

impl NextStep {
    /// The text the API sends and the portal's `allowedFor` reads.
    pub fn as_str(self) -> &'static str {
        match self {
            NextStep::Sent => "sent",
            NextStep::Waiting => "waiting",
            NextStep::Declined => "declined",
            NextStep::Agreement => "agreement",
            NextStep::Training => "training",
            NextStep::Active => "active",
        }
    }
}

/// The step a person with this status is on. `needs_signature` is true when the newest agreement
/// version is not the one they signed (or they signed none). It moves only an `Approved` person
/// (their joining waits on the signature); a working person who has not signed a new version is
/// told by the `needsSignature` flag, not shut out of their calls.
///
/// `None` for `Left`: a person who left has no portal, so the caller answers 401.
pub fn next_step(status: Status, needs_signature: bool) -> Option<NextStep> {
    Some(match status {
        Status::Applied => NextStep::Sent,
        Status::Waiting => NextStep::Waiting,
        Status::Declined => NextStep::Declined,
        Status::Approved if needs_signature => NextStep::Agreement,
        Status::Approved => NextStep::Training,
        Status::Trial | Status::Active | Status::OnBreak | Status::Paused => NextStep::Active,
        Status::Left => return None,
    })
}

#[cfg(test)]
#[path = "lifecycle_tests.rs"]
mod tests;
