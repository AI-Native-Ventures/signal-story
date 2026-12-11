//! `decide_with_why` names the reason a notice waits, from the same pass that decides the time.

use chrono::{DateTime, Utc};
use ss_notices::{
    decide, decide_with_why, Ctx, Decision, DeferWhy, NoticeKind, NoticeRules, Sent, SkipReason,
};

fn at(s: &str) -> DateTime<Utc> {
    s.parse().expect("test instant")
}

fn ctx(kind: NoticeKind, now: &str, sent: &[Sent]) -> (DateTime<Utc>, NoticeKind, Vec<Sent>) {
    (at(now), kind, sent.to_vec())
}

fn run(
    case: &(DateTime<Utc>, NoticeKind, Vec<Sent>),
    stop_list: bool,
) -> (Decision, Option<DeferWhy>) {
    let rules = NoticeRules::default();
    let c = Ctx {
        now: case.0,
        kind: case.1,
        consent: true,
        on_stop_list: stop_list,
        test_mode: false,
        template_approved: true,
        already_seen: false,
        sent_recently: &case.2,
    };
    let answer = decide_with_why(&rules, &c);
    assert_eq!(
        answer.0,
        decide(&rules, &c),
        "decide is decide_with_why without the reason"
    );
    answer
}

#[test]
fn inside_quiet_hours_the_reason_is_quiet_hours() {
    // 17:30 UTC is 19:30 in Johannesburg.
    let (decision, why) = run(
        &ctx(NoticeKind::PreviewReady, "2026-12-10T17:30:00Z", &[]),
        false,
    );
    assert_eq!(decision, Decision::DeferUntil(at("2026-12-11T06:00:00Z")));
    assert_eq!(why, Some(DeferWhy::QuietHours));
}

#[test]
fn an_unopened_earlier_notice_is_the_reason_in_the_day() {
    let sent = [Sent {
        kind: NoticeKind::NewMessage,
        at: at("2026-12-10T08:00:00Z"),
        opened_at: None,
    }];
    let (decision, why) = run(
        &ctx(NoticeKind::PreviewReady, "2026-12-10T08:30:00Z", &sent),
        false,
    );
    assert_eq!(decision, Decision::DeferUntil(at("2026-12-10T10:00:00Z")));
    assert_eq!(why, Some(DeferWhy::WaitingForEarlier));
}

#[test]
fn a_wait_that_ends_in_quiet_hours_is_reported_as_quiet_hours() {
    // Sent 15:30 Johannesburg, unopened: the two hour gap ends 17:30 (fine), but sent at 16:30
    // the gap ends 18:30, inside quiet hours, so the notice goes at 08:00.
    let sent = [Sent {
        kind: NoticeKind::NewMessage,
        at: at("2026-12-10T14:30:00Z"),
        opened_at: None,
    }];
    let (decision, why) = run(
        &ctx(NoticeKind::PreviewReady, "2026-12-10T14:45:00Z", &sent),
        false,
    );
    assert_eq!(decision, Decision::DeferUntil(at("2026-12-11T06:00:00Z")));
    assert_eq!(why, Some(DeferWhy::QuietHours));
}

#[test]
fn a_critical_notice_at_the_cap_waits_and_says_it_is_the_cap() {
    let sent = [
        Sent {
            kind: NoticeKind::NewMessage,
            at: at("2026-12-10T06:00:00Z"),
            opened_at: Some(at("2026-12-10T06:05:00Z")),
        },
        Sent {
            kind: NoticeKind::NewMessage,
            at: at("2026-12-10T08:00:00Z"),
            opened_at: Some(at("2026-12-10T08:05:00Z")),
        },
    ];
    let (decision, why) = run(
        &ctx(NoticeKind::Receipt, "2026-12-10T10:00:00Z", &sent),
        false,
    );
    assert_eq!(decision, Decision::DeferUntil(at("2026-12-11T06:00:00Z")));
    assert_eq!(why, Some(DeferWhy::DailyCap));
}

#[test]
fn only_a_deferral_has_a_reason() {
    let (decision, why) = run(
        &ctx(NoticeKind::PreviewReady, "2026-12-10T08:00:00Z", &[]),
        false,
    );
    assert_eq!((decision, why), (Decision::SendNow, None));
    let (decision, why) = run(
        &ctx(NoticeKind::PreviewReady, "2026-12-10T08:00:00Z", &[]),
        true,
    );
    assert_eq!(
        (decision, why),
        (Decision::Skip(SkipReason::StopList), None)
    );
}
