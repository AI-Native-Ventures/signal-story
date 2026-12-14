//! Tests for the lifecycle, quiz, practice, pause and trial rules.

use chrono::{NaiveDate, TimeZone, Utc};
use chrono_tz::Africa::Johannesburg;

use super::*;

const ALL_STATUS: [Status; 9] = [
    Status::Applied,
    Status::Waiting,
    Status::Declined,
    Status::Approved,
    Status::Trial,
    Status::Active,
    Status::OnBreak,
    Status::Paused,
    Status::Left,
];

const ALL_EVENTS: [Event; 10] = [
    Event::Waitlist,
    Event::Approve,
    Event::Decline,
    Event::ApplyAgain,
    Event::StartTrial,
    Event::PassTrial,
    Event::TakeBreak,
    Event::Pause,
    Event::Resume,
    Event::Leave,
];

fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).expect("valid date")
}

#[test]
fn legal_path_applied_approved_trial_active() {
    let approved = transition(Status::Applied, Event::Approve).expect("approve");
    assert_eq!(approved, Status::Approved);
    let trial = transition(approved, Event::StartTrial).expect("trial");
    assert_eq!(trial, Status::Trial);
    assert_eq!(transition(trial, Event::PassTrial), Ok(Status::Active));
    // Waiting list on the way.
    let waiting = transition(Status::Applied, Event::Waitlist).expect("waitlist");
    assert_eq!(transition(waiting, Event::Approve), Ok(Status::Approved));
    assert_eq!(transition(waiting, Event::Decline), Ok(Status::Declined));
}

#[test]
fn declined_cannot_become_active() {
    for event in ALL_EVENTS {
        let result = transition(Status::Declined, event);
        if event == Event::ApplyAgain {
            assert_eq!(result, Ok(Status::Applied));
        } else {
            assert_eq!(
                result,
                Err(Illegal {
                    from: Status::Declined,
                    event
                })
            );
        }
    }
    // And no skipping the steps on the way in.
    assert!(transition(Status::Applied, Event::PassTrial).is_err());
    assert!(transition(Status::Applied, Event::StartTrial).is_err());
    assert!(transition(Status::Approved, Event::PassTrial).is_err());
    assert!(transition(Status::Waiting, Event::StartTrial).is_err());
}

#[test]
fn left_is_terminal() {
    for event in ALL_EVENTS {
        assert!(transition(Status::Left, event).is_err(), "{event:?}");
    }
    // Everyone who has joined can leave; an applicant cannot "leave".
    for from in [
        Status::Approved,
        Status::Trial,
        Status::Active,
        Status::OnBreak,
        Status::Paused,
    ] {
        assert_eq!(transition(from, Event::Leave), Ok(Status::Left));
    }
    for from in [Status::Applied, Status::Waiting, Status::Declined] {
        assert!(transition(from, Event::Leave).is_err());
    }
}

#[test]
fn active_to_break_or_paused_and_back_is_legal() {
    let on_break = transition(Status::Active, Event::TakeBreak).expect("break");
    assert_eq!(on_break, Status::OnBreak);
    assert_eq!(transition(on_break, Event::Resume), Ok(Status::Active));
    let paused = transition(Status::Active, Event::Pause).expect("pause");
    assert_eq!(paused, Status::Paused);
    assert_eq!(transition(paused, Event::Resume), Ok(Status::Active));
    // Cannot take a break while on trial, or resume when nothing is paused.
    assert!(transition(Status::Trial, Event::TakeBreak).is_err());
    assert!(transition(Status::Active, Event::Resume).is_err());
}

#[test]
fn status_text_round_trips() {
    for status in ALL_STATUS {
        assert_eq!(Status::parse(status.as_str()), Some(status));
    }
    assert_eq!(Status::parse("on_break"), Some(Status::OnBreak));
    assert_eq!(Status::parse("nope"), None);
}

#[test]
fn room_counts_active_only() {
    // Cap 6, 3 active (3 more may be joining): the board says "Room for 3 more".
    assert_eq!(room(6, 3), 3);
    assert_eq!(room(3, 3), 0);
    assert_eq!(room(3, 5), 0);
}

#[test]
fn quiz_pass_mark_is_6_of_8() {
    let key = [0, 1, 2, 3, 0, 1, 2, 3];
    let all = quiz(&key, &key, 6).expect("marked");
    assert!(all.passed);
    assert_eq!((all.score, all.total), (8, 8));
    assert!(all.wrong.is_empty());

    // 6 right passes: questions 2 and 5 wrong.
    let mut six = key;
    six[2] = 3;
    six[5] = 0;
    let result = quiz(&six, &key, 6).expect("marked");
    assert!(result.passed);
    assert_eq!(result.score, 6);
    assert_eq!(result.wrong, vec![2, 5]);

    // 5 right fails and names the wrong ones.
    let mut five = six;
    five[7] = 0;
    let result = quiz(&five, &key, 6).expect("marked");
    assert!(!result.passed);
    assert_eq!(result.score, 5);
    assert_eq!(result.wrong, vec![2, 5, 7]);
}

#[test]
fn quiz_wrong_length_is_an_error() {
    let key = [0, 1, 2, 3, 0, 1, 2, 3];
    assert_eq!(
        quiz(&key[..7], &key, 6),
        Err(QuizError::WrongLength {
            expected: 8,
            got: 7
        })
    );
    assert_eq!(
        quiz(&[0; 9], &key, 6),
        Err(QuizError::WrongLength {
            expected: 8,
            got: 9
        })
    );
    assert_eq!(quiz(&[], &[], 6), Err(QuizError::EmptyKey));
}

#[test]
fn practice_needs_3_of_4_checks() {
    assert!(practice_passed(&[true, true, true, false], 3));
    assert!(practice_passed(&[true, true, true, true], 3));
    assert!(!practice_passed(&[true, true, false, false], 3));
    assert!(!practice_passed(&[], 3));
}

#[test]
fn pause_at_14_days_of_no_activity() {
    // Last activity Tuesday 1 Dec, 10:00 Johannesburg: 14 days on 15 Dec, 13 on 14 Dec.
    let last = Johannesburg
        .with_ymd_and_hms(2026, 12, 1, 10, 0, 0)
        .single()
        .expect("time")
        .with_timezone(&Utc);
    assert_eq!(idle_days(last, date(2026, 12, 14)), 13);
    assert_eq!(idle_days(last, date(2026, 12, 15)), 14);
    assert!(should_pause(Status::Active, last, date(2026, 12, 15), 14));
    assert!(!should_pause(Status::Active, last, date(2026, 12, 14), 14));
    assert!(should_pause(Status::Active, last, date(2026, 12, 20), 14));
    // Active today or in the future: never negative.
    assert_eq!(idle_days(last, date(2026, 12, 1)), 0);
    assert_eq!(idle_days(last, date(2026, 11, 20)), 0);
}

/// Task 49 gate: Sipho N. is active with no activity since the clock started on Tuesday
/// 1 December at 09:00; at 00:10 on 15 December he is paused at 14 days, not before.
#[test]
fn gate_sipho_is_paused_at_14_days_on_15_dec_at_00_10() {
    let last = Johannesburg
        .with_ymd_and_hms(2026, 12, 1, 9, 0, 0)
        .single()
        .expect("time")
        .with_timezone(&Utc);
    let sweep_date = |d: u32| {
        Johannesburg
            .with_ymd_and_hms(2026, 12, d, 0, 10, 0)
            .single()
            .expect("time")
            .date_naive()
    };
    assert!(!should_pause(Status::Active, last, sweep_date(14), 14));
    assert!(should_pause(Status::Active, last, sweep_date(15), 14));
}

#[test]
fn the_day_counts_not_the_time_of_day() {
    // Last activity 23:59 and 00:05 on 1 Dec both pause at the 15 Dec sweep: the plan rule is
    // the calendar day difference.
    for (h, m) in [(23, 59), (0, 5)] {
        let last = Johannesburg
            .with_ymd_and_hms(2026, 12, 1, h, m, 0)
            .single()
            .expect("time")
            .with_timezone(&Utc);
        assert!(should_pause(Status::Active, last, date(2026, 12, 15), 14));
        assert!(!should_pause(Status::Active, last, date(2026, 12, 14), 14));
    }
}

#[test]
fn pause_counts_johannesburg_days_not_utc_days() {
    // 23:30 UTC on 30 Nov is 01:30 on 1 Dec in Johannesburg, so 1 Dec is the last active day.
    let last = Utc
        .with_ymd_and_hms(2026, 11, 30, 23, 30, 0)
        .single()
        .expect("time");
    assert!(should_pause(Status::Active, last, date(2026, 12, 15), 14));
    assert!(!should_pause(Status::Active, last, date(2026, 12, 14), 14));
}

#[test]
fn a_person_on_break_is_never_paused() {
    let last = Utc
        .with_ymd_and_hms(2026, 6, 1, 8, 0, 0)
        .single()
        .expect("time");
    let today = date(2026, 12, 15);
    for status in ALL_STATUS {
        assert_eq!(
            should_pause(status, last, today, 14),
            status == Status::Active,
            "{status:?}"
        );
    }
}

#[test]
fn rating_from_checks() {
    let all = VoiceChecks {
        clear: true,
        explained_offer: true,
        gave_price: true,
        asked_next_step: false,
    };
    assert_eq!(rating(&all), Rating::Strong);
    assert_eq!(
        rating(&VoiceChecks {
            gave_price: false,
            ..all
        }),
        Rating::Fair
    );
    assert_eq!(
        rating(&VoiceChecks {
            clear: false,
            gave_price: false,
            ..all
        }),
        Rating::Weak
    );
    assert_eq!(rating(&VoiceChecks::default()), Rating::Weak);
    // Asking for a next step is shown but never lifts the rating.
    assert_eq!(
        rating(&VoiceChecks {
            clear: true,
            explained_offer: false,
            gave_price: false,
            asked_next_step: true
        }),
        Rating::Weak
    );
}

#[test]
fn apply_again_after_30_days() {
    assert_eq!(apply_again_from(date(2026, 12, 9), 30), date(2027, 1, 8));
    assert_eq!(apply_again_from(date(2026, 12, 9), 0), date(2026, 12, 9));
    // Leap day: 1 Feb 2028 plus 30 is 2 Mar 2028.
    assert_eq!(apply_again_from(date(2028, 2, 1), 30), date(2028, 3, 2));
}

#[test]
fn trial_done_after_5_recorded_calls() {
    assert!(!trial_done(4, 5));
    assert!(trial_done(5, 5));
    assert!(trial_done(6, 5));
}

#[test]
fn next_step_follows_the_status_and_the_signature() {
    assert_eq!(next_step(Status::Applied, false), Some(NextStep::Sent));
    assert_eq!(next_step(Status::Waiting, false), Some(NextStep::Waiting));
    assert_eq!(next_step(Status::Declined, false), Some(NextStep::Declined));
    assert_eq!(next_step(Status::Approved, true), Some(NextStep::Agreement));
    assert_eq!(next_step(Status::Approved, false), Some(NextStep::Training));
    for status in [
        Status::Trial,
        Status::Active,
        Status::OnBreak,
        Status::Paused,
    ] {
        // A new agreement version does not shut a working person out of their calls.
        assert_eq!(
            next_step(status, true),
            Some(NextStep::Active),
            "{status:?}"
        );
        assert_eq!(
            next_step(status, false),
            Some(NextStep::Active),
            "{status:?}"
        );
    }
    assert_eq!(next_step(Status::Left, true), None);
    assert_eq!(next_step(Status::Left, false), None);
}

#[test]
fn next_step_text_is_what_the_portal_reads() {
    let texts: Vec<&str> = [
        NextStep::Sent,
        NextStep::Waiting,
        NextStep::Declined,
        NextStep::Agreement,
        NextStep::Training,
        NextStep::Active,
    ]
    .into_iter()
    .map(NextStep::as_str)
    .collect();
    assert_eq!(
        texts,
        [
            "sent",
            "waiting",
            "declined",
            "agreement",
            "training",
            "active"
        ]
    );
}
