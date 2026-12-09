//! Tests for the call list rules. Local times are Johannesburg (UTC+2, no daylight saving).

use chrono::{DateTime, Duration, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::Africa::Johannesburg;
use uuid::Uuid;

use super::*;
use crate::ss_entrepreneurs::commission::{BaseRule, PaidRule, Rules, UpgradeRule};
use crate::ss_entrepreneurs::lifecycle::Status;

fn utc(y: i32, m: u32, d: u32, h: u32, min: u32, s: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(y, m, d, h, min, s)
        .single()
        .expect("valid time")
}

/// A Johannesburg wall-clock time as a UTC instant.
fn local(y: i32, m: u32, d: u32, h: u32, min: u32, s: u32) -> DateTime<Utc> {
    Johannesburg
        .with_ymd_and_hms(y, m, d, h, min, s)
        .single()
        .expect("valid local time")
        .with_timezone(&Utc)
}

fn timers() -> Timers {
    Timers {
        offer_hours: 72,
        preview_hours: 72,
    }
}

fn rules() -> Rules {
    Rules {
        step_bps: [1000, 1000, 1000],
        support_cents: 20_000,
        month_days: 30,
        upgrades: UpgradeRule::WithSupport,
        paid: PaidRule::EveryMonth,
        base: BaseRule::Joined,
    }
}

#[test]
fn offer_ignored_exactly_72h_is_due() {
    let now = utc(2026, 12, 12, 10, 0, 0);
    let offer = |ago: Duration| Business {
        offer_sent_at: Some(now - ago),
        ..Business::default()
    };
    assert_eq!(
        due(now, &offer(Duration::hours(72)), &timers()),
        Some(Reason::OfferIgnored)
    );
    assert_eq!(
        due(now, &offer(Duration::minutes(71 * 60 + 59)), &timers()),
        None
    );
    // A replied offer is never due.
    let replied = Business {
        offer_replied_at: Some(now - Duration::hours(80)),
        ..offer(Duration::hours(100))
    };
    assert_eq!(due(now, &replied, &timers()), None);
    // Nothing sent, nothing due.
    assert_eq!(due(now, &Business::default(), &timers()), None);
}

#[test]
fn preview_unopened_and_unpaid_are_due_at_72h() {
    let now = utc(2026, 12, 12, 10, 0, 0);
    let sent = Business {
        offer_sent_at: Some(now - Duration::hours(200)),
        preview_sent_at: Some(now - Duration::hours(72)),
        ..Business::default()
    };
    assert_eq!(due(now, &sent, &timers()), Some(Reason::PreviewUnopened));
    let opened = Business {
        preview_opened_at: Some(now - Duration::hours(50)),
        ..sent
    };
    assert_eq!(due(now, &opened, &timers()), Some(Reason::PreviewUnpaid));
    // 71h59m after the preview: not yet, even though the offer is long ignored.
    let early = Business {
        preview_sent_at: Some(now - Duration::minutes(71 * 60 + 59)),
        ..sent
    };
    assert_eq!(due(now, &early, &timers()), None);
}

#[test]
fn paid_is_never_due_and_asking_for_a_person_is_due_at_once() {
    let now = utc(2026, 12, 12, 10, 0, 0);
    let paid = Business {
        offer_sent_at: Some(now - Duration::hours(300)),
        preview_sent_at: Some(now - Duration::hours(100)),
        paid_at: Some(now - Duration::hours(1)),
        asked_for_person_at: Some(now - Duration::hours(2)),
        ..Business::default()
    };
    assert_eq!(due(now, &paid, &timers()), None);
    let asked = Business {
        asked_for_person_at: Some(now),
        ..Business::default()
    };
    assert_eq!(due(now, &asked, &timers()), Some(Reason::AskedForPerson));
}

fn call(tries_used: u32) -> Call {
    Call {
        state: CallState::ToCall,
        tries_used,
    }
}

#[test]
fn third_no_answer_leaves_the_list() {
    let now = utc(2026, 12, 12, 10, 0, 0);
    let third = record(&call(2), &CallResult::NoAnswer, now, 3).expect("recorded");
    assert_eq!(third.state, CallState::LeftList);
    assert_eq!(third.tries_used, 3);
    assert_eq!(third.effects, vec![Effect::MarkLost]);

    let second = record(&call(1), &CallResult::NoAnswer, now, 3).expect("recorded");
    assert_eq!(second.state, CallState::ToCall);
    assert_eq!(second.tries_used, 2);
    assert!(second.effects.is_empty());

    let back_at = now + Duration::hours(4);
    let back = record(&call(1), &CallResult::CallBack { at: back_at }, now, 3).expect("recorded");
    assert_eq!(back.state, CallState::CallBack);
    assert_eq!(back.tries_used, 1);
    assert_eq!(back.effects, vec![Effect::ScheduleCallBack(back_at)]);

    let no = record(&call(0), &CallResult::NotInterested, now, 3).expect("recorded");
    assert_eq!(no.state, CallState::Done);
    assert_eq!(no.effects, vec![Effect::StopList, Effect::MarkLost]);

    let pay = record(&call(0), &CallResult::WillPay, now, 3).expect("recorded");
    assert_eq!(pay.state, CallState::Done);
    assert_eq!(pay.effects, vec![Effect::SendLink]);
}

#[test]
fn wants_change_needs_a_note() {
    let now = utc(2026, 12, 12, 10, 0, 0);
    for note in [None, Some(String::new()), Some("   ".to_string())] {
        assert_eq!(
            record(&call(0), &CallResult::WantsChange { note }, now, 3),
            Err(RecordError::WantsChangeNeedsNote)
        );
    }
    let ok = record(
        &call(0),
        &CallResult::WantsChange {
            note: Some("Change the opening hours".to_string()),
        },
        now,
        3,
    )
    .expect("recorded");
    assert_eq!(ok.state, CallState::Done);
    assert_eq!(ok.effects, vec![Effect::ChangeRequest]);
}

#[test]
fn call_back_must_be_in_the_future_and_closed_calls_refuse_results() {
    let now = utc(2026, 12, 12, 10, 0, 0);
    assert_eq!(
        record(&call(0), &CallResult::CallBack { at: now }, now, 3),
        Err(RecordError::CallBackNotInFuture)
    );
    for state in [CallState::Done, CallState::LeftList] {
        let closed = Call {
            state,
            tries_used: 1,
        };
        assert_eq!(
            record(&closed, &CallResult::NoAnswer, now, 3),
            Err(RecordError::AlreadyClosed)
        );
    }
    // A call back can be tried again and again: it keeps its count.
    let waiting = Call {
        state: CallState::CallBack,
        tries_used: 2,
    };
    let again = record(&waiting, &CallResult::NoAnswer, now, 3).expect("recorded");
    assert_eq!(again.state, CallState::LeftList);
}

fn hours_all_week(from: u32, to: u32) -> Vec<Hours> {
    [
        Weekday::Mon,
        Weekday::Tue,
        Weekday::Wed,
        Weekday::Thu,
        Weekday::Fri,
        Weekday::Sat,
        Weekday::Sun,
    ]
    .into_iter()
    .map(|day| Hours {
        day,
        from: NaiveTime::from_hms_opt(from, 0, 0).expect("time"),
        to: NaiveTime::from_hms_opt(to, 0, 0).expect("time"),
    })
    .collect()
}

fn normal(area: &str) -> WaitingCall<'_> {
    WaitingCall {
        area,
        is_trial: false,
    }
}

fn trial_call(area: &str) -> WaitingCall<'_> {
    WaitingCall {
        area,
        is_trial: true,
    }
}

fn person(n: u128, status: Status, area: &str, waiting: u32) -> Candidate {
    Candidate {
        id: Uuid::from_u128(n),
        status,
        area: area.to_string(),
        hours: hours_all_week(8, 18),
        waiting,
        waiting_trial: 0,
    }
}

#[test]
fn pick_prefers_active_same_area_inside_hours_with_fewest_waiting() {
    // 10:00 on a Saturday, Johannesburg.
    let now = local(2026, 12, 12, 10, 0, 0);
    let call = normal("Soweto");
    let mut on_break = person(1, Status::OnBreak, "Soweto", 0);
    on_break.hours = hours_all_week(8, 18);
    let mut late = person(2, Status::Active, "Soweto", 0);
    late.hours = hours_all_week(12, 18);
    let busy = person(3, Status::Active, "Soweto", 4);
    let free = person(4, Status::Active, "Soweto", 1);
    let elsewhere = person(5, Status::Active, "Durban", 0);
    let trial = person(6, Status::Trial, "Soweto", 0);
    let all = [on_break, late, busy, free, elsewhere, trial];
    assert_eq!(pick(now, &call, &all, 10), Some(Uuid::from_u128(4)));
    // Only the break and the late person are left: nobody free.
    assert_eq!(pick(now, &call, &all[..2], 10), None);
    // Same area beats a quieter person in another area.
    assert_eq!(pick(now, &call, &all[2..5], 10), Some(Uuid::from_u128(4)));
    // Nobody in the area: the active person in Durban takes it, ahead of the trial person.
    let other_area = normal("Cape Town");
    assert_eq!(
        pick(now, &other_area, &all[4..], 10),
        Some(Uuid::from_u128(5))
    );
    // No candidates at all.
    assert_eq!(pick(now, &call, &[], 10), None);
}

#[test]
fn pick_follows_johannesburg_hours_and_the_waiting_cap() {
    let call = normal("Soweto");
    let mut only_morning = person(1, Status::Active, "Soweto", 0);
    only_morning.hours = vec![Hours {
        day: Weekday::Sat,
        from: NaiveTime::from_hms_opt(8, 0, 0).expect("time"),
        to: NaiveTime::from_hms_opt(12, 0, 0).expect("time"),
    }];
    let people = [only_morning];
    // 11:59:59 local is in; 12:00:00 local is out (the end is exclusive); 07:59:59 is out.
    assert!(pick(local(2026, 12, 12, 11, 59, 59), &call, &people, 10).is_some());
    assert!(pick(local(2026, 12, 12, 12, 0, 0), &call, &people, 10).is_none());
    assert!(pick(local(2026, 12, 12, 7, 59, 59), &call, &people, 10).is_none());
    // 22:30 UTC on Friday 11 Dec is 00:30 local on Saturday: the weekday is the local one.
    let mut after_midnight = person(3, Status::Active, "Soweto", 0);
    after_midnight.hours = vec![Hours {
        day: Weekday::Sat,
        from: NaiveTime::from_hms_opt(0, 0, 0).expect("time"),
        to: NaiveTime::from_hms_opt(6, 0, 0).expect("time"),
    }];
    assert!(pick(
        utc(2026, 12, 11, 22, 30, 0),
        &call,
        &[after_midnight.clone()],
        10
    )
    .is_some());
    assert!(pick(utc(2026, 12, 11, 22, 30, 0), &call, &people, 10).is_none());
    // 06:30 UTC on Saturday is 08:30 local.
    assert!(pick(utc(2026, 12, 12, 6, 30, 0), &call, &people, 10).is_some());
    // Someone at the waiting cap is not free.
    let full = [person(2, Status::Active, "Soweto", 10)];
    assert_eq!(pick(local(2026, 12, 12, 10, 0, 0), &call, &full, 10), None);
    let nine = [person(2, Status::Active, "Soweto", 9)];
    assert!(pick(local(2026, 12, 12, 10, 0, 0), &call, &nine, 10).is_some());
}

#[test]
fn a_trial_person_gets_at_most_two_waiting_trial_calls() {
    let now = local(2026, 12, 12, 10, 0, 0);
    let mut trial = person(1, Status::Trial, "Soweto", 2);
    trial.waiting_trial = 1;
    let call = trial_call("Soweto");
    assert_eq!(
        pick(now, &call, std::slice::from_ref(&trial), 10),
        Some(trial.id)
    );
    trial.waiting_trial = 2;
    assert_eq!(pick(now, &call, std::slice::from_ref(&trial), 10), None);
}

#[test]
fn pick_ties_break_on_the_lowest_id() {
    let now = local(2026, 12, 12, 10, 0, 0);
    let call = normal("soweto ");
    let people = [
        person(9, Status::Active, "Soweto", 1),
        person(7, Status::Active, "SOWETO", 1),
    ];
    assert_eq!(pick(now, &call, &people, 10), Some(Uuid::from_u128(7)));
}

#[test]
fn earn_label() {
    assert_eq!(
        super::earn_label(Reason::OfferIgnored, &rules(), 50_000),
        EarnLabel::UpTo(10_000)
    );
    assert_eq!(
        super::earn_label(Reason::PreviewUnopened, &rules(), 50_000),
        EarnLabel::IfPay(5_000)
    );
    assert_eq!(
        super::earn_label(Reason::AskedForPerson, &rules(), 50_000),
        EarnLabel::IfPay(5_000)
    );
    assert_eq!(
        super::earn_label(Reason::PreviewUnpaid, &rules(), 50_000),
        EarnLabel::IfPay(5_000)
    );
    // The label follows the step settings, not a fixed 10 percent.
    let mut rules = rules();
    rules.step_bps = [0, 1500, 2500];
    assert_eq!(
        super::earn_label(Reason::OfferIgnored, &rules, 50_000),
        EarnLabel::UpTo(20_000)
    );
    assert_eq!(
        super::earn_label(Reason::AskedForPerson, &rules, 50_000),
        EarnLabel::IfPay(12_500)
    );
}

#[test]
fn recorded_within_10_minutes() {
    let started = local(2026, 12, 12, 9, 0, 0);
    assert!(recorded_in_time(started, local(2026, 12, 12, 9, 10, 0)));
    assert!(!recorded_in_time(started, local(2026, 12, 12, 9, 10, 1)));
    assert!(recorded_in_time(started, started));
    // Recorded before it started is not in time.
    assert!(!recorded_in_time(started, local(2026, 12, 12, 8, 59, 59)));
}

#[test]
fn reasons_and_states_use_the_stored_words() {
    assert_eq!(Reason::OfferIgnored.as_str(), "offer_ignored");
    assert_eq!(Reason::PreviewUnopened.as_str(), "preview_unopened");
    assert_eq!(Reason::PreviewUnpaid.as_str(), "preview_unpaid");
    assert_eq!(Reason::AskedForPerson.as_str(), "asked_for_person");
    assert_eq!(CallState::WaitingUnassigned.as_str(), "waiting_unassigned");
    assert_eq!(CallState::ToCall.as_str(), "to_call");
    assert_eq!(CallState::CallBack.as_str(), "call_back");
    assert_eq!(CallState::Done.as_str(), "done");
    assert_eq!(CallState::LeftList.as_str(), "left_list");
}

#[test]
fn trial_calls_go_only_to_trial_people_and_normal_calls_only_to_active_people() {
    let now = local(2026, 12, 12, 10, 0, 0);
    let active = person(1, Status::Active, "Soweto", 0);
    let trial = person(2, Status::Trial, "Soweto", 0);
    let both = [active.clone(), trial.clone()];
    assert_eq!(pick(now, &trial_call("Soweto"), &both, 10), Some(trial.id));
    assert_eq!(pick(now, &normal("Soweto"), &both, 10), Some(active.id));
    // No trial person free: a trial call waits, it never falls to an active person.
    assert_eq!(pick(now, &trial_call("Soweto"), &both[..1], 10), None);
    // No active person free: a normal call waits, it never falls to a trial person.
    assert_eq!(pick(now, &normal("Soweto"), &both[1..], 10), None);
}

#[test]
fn trial_call_prefers_same_area_inside_hours_with_fewest_waiting() {
    let now = local(2026, 12, 12, 10, 0, 0);
    let mut late = person(1, Status::Trial, "Soweto", 0);
    late.hours = hours_all_week(12, 18);
    let elsewhere = person(2, Status::Trial, "Durban", 0);
    let busier = person(3, Status::Trial, "Soweto", 1);
    let quiet = person(4, Status::Trial, "Soweto", 0);
    let all = [late, elsewhere, busier, quiet];
    assert_eq!(
        pick(now, &trial_call("Soweto"), &all, 10),
        Some(Uuid::from_u128(4))
    );
    assert_eq!(
        pick(now, &trial_call("Soweto"), &all[..3], 10),
        Some(Uuid::from_u128(3))
    );
    assert_eq!(
        pick(now, &trial_call("Soweto"), &all[..2], 10),
        Some(Uuid::from_u128(2))
    );
}

/// The Task 49 gate: Thabo M. (active) and Sipho N. (active, no activity) are on the books,
/// Nandi P. is on trial, and five test businesses have offers ignored for 72 hours. The
/// sweep gives Nandi P. the trial calls, two waiting at a time, never Thabo or Sipho.
#[test]
fn gate_sweep_gives_nandi_the_trial_calls_not_thabo_or_sipho() {
    let now = local(2026, 12, 4, 9, 0, 0);
    let (thabo, sipho, nandi) = (10, 11, 12);
    let mut nandi_row = person(nandi, Status::Trial, "Soweto", 0);
    let people = |nandi_row: &Candidate| {
        vec![
            person(thabo, Status::Active, "Soweto", 0),
            person(sipho, Status::Active, "Soweto", 0),
            nandi_row.clone(),
        ]
    };
    let mut given = Vec::new();
    for _ in 0..5 {
        let winner = pick(now, &trial_call("Soweto"), &people(&nandi_row), 10);
        if let Some(id) = winner {
            // The sweep records the assignment: one more trial call waiting on her.
            nandi_row.waiting += 1;
            nandi_row.waiting_trial += 1;
            given.push(id);
        }
    }
    // Two waiting at a time: the other three wait unassigned.
    assert_eq!(given, vec![Uuid::from_u128(nandi); 2]);
    // She records one: a place opens and the next trial call is hers.
    nandi_row.waiting -= 1;
    nandi_row.waiting_trial -= 1;
    assert_eq!(
        pick(now, &trial_call("Soweto"), &people(&nandi_row), 10),
        Some(Uuid::from_u128(nandi))
    );
    // Ordinary calls in the same sweep go to Thabo and Sipho, never to Nandi.
    let normal_winner = pick(now, &normal("Soweto"), &people(&nandi_row), 10);
    assert_eq!(normal_winner, Some(Uuid::from_u128(thabo)));
}

#[test]
fn a_call_nobody_has_yet_cannot_take_a_result() {
    let now = utc(2026, 12, 12, 10, 0, 0);
    let waiting = Call {
        state: CallState::WaitingUnassigned,
        tries_used: 0,
    };
    assert_eq!(
        record(&waiting, &CallResult::NoAnswer, now, 3),
        Err(RecordError::NotAssigned)
    );
}
