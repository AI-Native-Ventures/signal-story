//! Call list rules: who is due a call, what a call result does, who gets the call.
//!
//! Pure: every time is passed in (read from the Clock by the caller, never the system clock)
//! and calendar rules use Africa/Johannesburg. No database, no I/O.

use chrono::{DateTime, Datelike, Duration, NaiveTime, Utc, Weekday};
use chrono_tz::Africa::Johannesburg;
use uuid::Uuid;

use super::cents::pct_bps;
use super::commission::{Rules, Step};
use super::lifecycle::Status;

/// A trial person may hold at most this many waiting trial calls at once.
pub const TRIAL_MAX_WAITING: u32 = 2;

/// A call must be recorded within this many minutes of the call starting to count as in time.
pub const RECORD_WITHIN_MINUTES: i64 = 10;

/// What we know about one business, for deciding whether it is due a call.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Business {
    /// When the offer went out.
    pub offer_sent_at: Option<DateTime<Utc>>,
    /// When the owner replied to the offer (any reply). A replied offer is never due.
    pub offer_replied_at: Option<DateTime<Utc>>,
    /// When the preview went out.
    pub preview_sent_at: Option<DateTime<Utc>>,
    /// When the owner opened the preview.
    pub preview_opened_at: Option<DateTime<Utc>>,
    /// When the first payment landed. A paying client is never due.
    pub paid_at: Option<DateTime<Utc>>,
    /// When the owner asked to speak to a person.
    pub asked_for_person_at: Option<DateTime<Utc>>,
}

/// The waiting times, in hours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timers {
    /// Hours an offer may go unanswered (`outreach.ignored_hours`, 72).
    pub offer_hours: i64,
    /// Hours a preview may sit unopened or unpaid (72).
    pub preview_hours: i64,
}

/// Why a business is on the call list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The offer got no reply in time.
    OfferIgnored,
    /// The preview was not opened in time.
    PreviewUnopened,
    /// The preview was opened but not paid in time.
    PreviewUnpaid,
    /// The owner asked for a person.
    AskedForPerson,
}

impl Reason {
    /// The stored text value (`ss_calls.reason`).
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::OfferIgnored => "offer_ignored",
            Reason::PreviewUnopened => "preview_unopened",
            Reason::PreviewUnpaid => "preview_unpaid",
            Reason::AskedForPerson => "asked_for_person",
        }
    }
}

/// Is this business due a call now, and why?
///
/// - Paid: never.
/// - Asked for a person: due at once.
/// - Preview sent: due once `preview_hours` have passed (unopened or opened but unpaid).
/// - Otherwise an offer with no reply is due once `offer_hours` have passed.
///
/// A moment exactly on the limit is due (72h is due, 71h59m is not).
pub fn due(now: DateTime<Utc>, business: &Business, timers: &Timers) -> Option<Reason> {
    if business.paid_at.is_some() {
        return None;
    }
    if business.asked_for_person_at.is_some() {
        return Some(Reason::AskedForPerson);
    }
    if let Some(sent) = business.preview_sent_at {
        if now - sent < Duration::hours(timers.preview_hours) {
            return None;
        }
        return Some(if business.preview_opened_at.is_some() {
            Reason::PreviewUnpaid
        } else {
            Reason::PreviewUnopened
        });
    }
    let sent = business.offer_sent_at?;
    if business.offer_replied_at.is_some() {
        return None;
    }
    (now - sent >= Duration::hours(timers.offer_hours)).then_some(Reason::OfferIgnored)
}

/// Where a call is on the list (`ss_calls.state`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallState {
    /// Nobody free yet.
    WaitingUnassigned,
    /// Assigned, to be called.
    ToCall,
    /// The owner asked to be called back at a set time.
    CallBack,
    /// Finished.
    Done,
    /// Three no answers: off the list.
    LeftList,
}

impl CallState {
    /// The stored text value.
    pub fn as_str(self) -> &'static str {
        match self {
            CallState::WaitingUnassigned => "waiting_unassigned",
            CallState::ToCall => "to_call",
            CallState::CallBack => "call_back",
            CallState::Done => "done",
            CallState::LeftList => "left_list",
        }
    }
}

/// A call as it stands before a result is recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    /// Where it is on the list.
    pub state: CallState,
    /// Tries already used (no answers).
    pub tries_used: u32,
}

/// What the caller reports after a try.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallResult {
    /// The owner will pay: send the link.
    WillPay,
    /// The owner wants something changed. A note is required.
    WantsChange {
        /// What they want changed.
        note: Option<String>,
    },
    /// The owner asked to be called back at this time.
    CallBack {
        /// When to call back.
        at: DateTime<Utc>,
    },
    /// Nobody picked up.
    NoAnswer,
    /// The owner is not interested.
    NotInterested,
}

/// Something the server must do because of a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// Put the number on the stop list.
    StopList,
    /// Mark the lead lost.
    MarkLost,
    /// Send the start link in the chat.
    SendLink,
    /// Open a change request.
    ChangeRequest,
    /// Bring the call back at this time.
    ScheduleCallBack(DateTime<Utc>),
}

/// The outcome of recording a result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transition {
    /// The new state.
    pub state: CallState,
    /// Tries used after this result.
    pub tries_used: u32,
    /// What to do, in order.
    pub effects: Vec<Effect>,
}

/// Why a result was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordError {
    /// "Wants a change" needs a note saying what.
    WantsChangeNeedsNote,
    /// A call back must be at a future time.
    CallBackNotInFuture,
    /// The call is already done or off the list.
    AlreadyClosed,
    /// Nobody is assigned yet, so nobody can have called.
    NotAssigned,
}

/// Apply a result to a call. Only a no answer uses a try; the third no answer
/// (`max_tries`) takes the call off the list and marks the lead lost.
pub fn record(
    call: &Call,
    result: &CallResult,
    now: DateTime<Utc>,
    max_tries: u32,
) -> Result<Transition, RecordError> {
    match call.state {
        CallState::Done | CallState::LeftList => return Err(RecordError::AlreadyClosed),
        CallState::WaitingUnassigned => return Err(RecordError::NotAssigned),
        CallState::ToCall | CallState::CallBack => {}
    }
    let keep = call.tries_used;
    let done = |effects: Vec<Effect>| Transition {
        state: CallState::Done,
        tries_used: keep,
        effects,
    };
    match result {
        CallResult::WillPay => Ok(done(vec![Effect::SendLink])),
        CallResult::WantsChange { note } => {
            if note.as_deref().is_none_or(|text| text.trim().is_empty()) {
                return Err(RecordError::WantsChangeNeedsNote);
            }
            Ok(done(vec![Effect::ChangeRequest]))
        }
        CallResult::NotInterested => Ok(done(vec![Effect::StopList, Effect::MarkLost])),
        CallResult::CallBack { at } => {
            if *at <= now {
                return Err(RecordError::CallBackNotInFuture);
            }
            Ok(Transition {
                state: CallState::CallBack,
                tries_used: keep,
                effects: vec![Effect::ScheduleCallBack(*at)],
            })
        }
        CallResult::NoAnswer => {
            let used = keep.saturating_add(1);
            if used >= max_tries {
                Ok(Transition {
                    state: CallState::LeftList,
                    tries_used: used,
                    effects: vec![Effect::MarkLost],
                })
            } else {
                Ok(Transition {
                    state: CallState::ToCall,
                    tries_used: used,
                    effects: Vec::new(),
                })
            }
        }
    }
}

/// A call waiting for a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaitingCall<'a> {
    /// The business's area.
    pub area: &'a str,
    /// A trial call (`ss_calls.is_trial`): it goes only to people on trial. Every other call
    /// goes only to active people. The sweep decides which calls are trial calls.
    pub is_trial: bool,
}

/// A time they take calls, in Johannesburg local time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hours {
    /// Day of the week.
    pub day: Weekday,
    /// From this time (inclusive).
    pub from: NaiveTime,
    /// Until this time (exclusive).
    pub to: NaiveTime,
}

/// A person who might take the call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// Their id.
    pub id: Uuid,
    /// Their lifecycle status. Only `Active` and `Trial` can ever be picked.
    pub status: Status,
    /// Their area.
    pub area: String,
    /// When they take calls. Nobody with no hours is ever picked.
    pub hours: Vec<Hours>,
    /// Calls waiting on them now.
    pub waiting: u32,
    /// Trial calls waiting on them now.
    pub waiting_trial: u32,
}

fn inside_hours(now: DateTime<Utc>, hours: &[Hours]) -> bool {
    let local = now.with_timezone(&Johannesburg);
    let (day, time) = (local.weekday(), local.time());
    hours
        .iter()
        .any(|window| window.day == day && time >= window.from && time < window.to)
}

fn same_area(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// Pick who gets a call, or `None` when nobody is free (the call then waits unassigned).
///
/// - A trial call goes only to people on trial, and each may hold at most
///   [`TRIAL_MAX_WAITING`] waiting trial calls.
/// - Any other call goes only to active people, never to someone on trial.
/// - Nobody on a break, paused or anywhere else is picked; nobody outside their hours
///   (Johannesburg weekday and time), and nobody with `max_waiting` calls already.
///
/// Among the rest: same area first, then fewest waiting, then the lowest id so the choice is
/// repeatable.
pub fn pick(
    now: DateTime<Utc>,
    call: &WaitingCall<'_>,
    candidates: &[Candidate],
    max_waiting: u32,
) -> Option<Uuid> {
    candidates
        .iter()
        .filter(|person| match (call.is_trial, person.status) {
            (true, Status::Trial) => person.waiting_trial < TRIAL_MAX_WAITING,
            (false, Status::Active) => true,
            _ => false,
        })
        .filter(|person| person.waiting < max_waiting)
        .filter(|person| inside_hours(now, &person.hours))
        .min_by_key(|person| {
            (
                !same_area(&person.area, call.area),
                person.waiting,
                person.id,
            )
        })
        .map(|person| person.id)
}

/// What a call might earn the person, as the board words it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EarnLabel {
    /// "Up to R..a month": the yes and the payment are both still to win.
    UpTo(i64),
    /// "R..a month if they pay": only the payment is left.
    IfPay(i64),
}

/// The earn label for a call, in cents a month, from the step settings and the plan price.
///
/// An ignored offer can still earn the yes and the payment steps (`UpTo`). Every other reason
/// has the business already in conversation, so only the payment step is left (`IfPay`).
pub fn earn_label(reason: Reason, rules: &Rules, plan_cents: i64) -> EarnLabel {
    let yes = rules.step_bps[Step::GotYes.index()];
    let payment = rules.step_bps[Step::GotPayment.index()];
    match reason {
        Reason::OfferIgnored => EarnLabel::UpTo(pct_bps(plan_cents, yes.saturating_add(payment))),
        Reason::PreviewUnopened | Reason::PreviewUnpaid | Reason::AskedForPerson => {
            EarnLabel::IfPay(pct_bps(plan_cents, payment))
        }
    }
}

/// Was the call recorded within ten minutes of starting? Exactly ten minutes counts; a
/// record dated before the call started does not.
pub fn recorded_in_time(started: DateTime<Utc>, recorded: DateTime<Utc>) -> bool {
    let gap = recorded - started;
    gap >= Duration::zero() && gap <= Duration::minutes(RECORD_WITHIN_MINUTES)
}

#[cfg(test)]
#[path = "call_rules_tests.rs"]
mod tests;
