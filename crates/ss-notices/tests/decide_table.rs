//! The decide table. Every case is a row; the per kind loops walk
//! `NoticeKind::ALL` and `TEMPLATES`, so a kind appended by a later phase is
//! covered without editing this file.

use chrono::{DateTime, Utc};
use ss_notices::{decide, Ctx, Decision, NoticeKind, NoticeRules, Sent, SkipReason, TEMPLATES};

/// An instant written the way the boards write it: Johannesburg is +02:00.
fn at(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .expect("test instant")
        .with_timezone(&Utc)
}

fn ctx(kind: NoticeKind, now: &str, sent: &[Sent]) -> OwnedCtx {
    OwnedCtx {
        now: at(now),
        kind,
        consent: true,
        on_stop_list: false,
        test_mode: false,
        template_approved: true,
        already_seen: false,
        sent: sent.to_vec(),
    }
}

/// Owns the sent list so a test can tweak flags and then borrow it.
#[derive(Clone)]
struct OwnedCtx {
    now: DateTime<Utc>,
    kind: NoticeKind,
    consent: bool,
    on_stop_list: bool,
    test_mode: bool,
    template_approved: bool,
    already_seen: bool,
    sent: Vec<Sent>,
}

impl OwnedCtx {
    fn decide(&self) -> Decision {
        self.decide_with(&NoticeRules::default())
    }
    fn decide_with(&self, rules: &NoticeRules) -> Decision {
        decide(
            rules,
            &Ctx {
                now: self.now,
                kind: self.kind,
                consent: self.consent,
                on_stop_list: self.on_stop_list,
                test_mode: self.test_mode,
                template_approved: self.template_approved,
                already_seen: self.already_seen,
                sent_recently: &self.sent,
            },
        )
    }
}

fn sent(at_s: &str, opened: Option<&str>) -> Sent {
    sent_kind(NoticeKind::NewMessage, at_s, opened)
}

fn sent_code(at_s: &str) -> Sent {
    sent_kind(NoticeKind::SignInCode, at_s, None)
}

fn sent_kind(kind: NoticeKind, at_s: &str, opened: Option<&str>) -> Sent {
    Sent {
        kind,
        at: at(at_s),
        opened_at: opened.map(at),
    }
}

/// Kinds that go through the notice rules (everything but the sign in code).
fn notice_kinds() -> impl Iterator<Item = NoticeKind> {
    NoticeKind::ALL
        .iter()
        .copied()
        .filter(|k| *k != NoticeKind::SignInCode)
}

#[test]
fn default_rules_are_the_brief_values() {
    let r = NoticeRules::default();
    assert_eq!(r.max_per_day, 2);
    assert_eq!(r.second_after_minutes, 120);
    assert_eq!(r.quiet_from.to_string(), "18:00:00");
    assert_eq!(r.quiet_to.to_string(), "08:00:00");
}

#[test]
fn kinds_and_templates_line_up() {
    // One template row per kind, counted from the slices, never a fixed 5.
    assert_eq!(TEMPLATES.len(), NoticeKind::ALL.len());
    for kind in NoticeKind::ALL {
        let rows = TEMPLATES.iter().filter(|t| t.kind == *kind).count();
        assert_eq!(rows, 1, "{kind:?} needs exactly one template row");
    }
}

#[test]
fn critical_kinds_are_exactly_the_three_from_the_brief() {
    let mut critical: Vec<NoticeKind> = NoticeKind::ALL
        .iter()
        .copied()
        .filter(|k| k.is_critical())
        .collect();
    critical.sort_by_key(|k| format!("{k:?}"));
    assert_eq!(
        critical,
        vec![
            NoticeKind::PreviewReady,
            NoticeKind::Receipt,
            NoticeKind::WebsiteLive
        ]
    );
}

// ---------------------------------------------------------------- quiet hours

#[test]
fn quiet_hours_table_in_johannesburg_for_every_kind() {
    // (now, expected). Johannesburg is +02:00 all year.
    let rows: &[(&str, Decision)] = &[
        (
            "2026-12-09T07:59:00+02:00",
            Decision::DeferUntil(at("2026-12-09T08:00:00+02:00")),
        ),
        ("2026-12-09T08:00:00+02:00", Decision::SendNow),
        ("2026-12-09T12:00:00+02:00", Decision::SendNow),
        ("2026-12-09T17:59:00+02:00", Decision::SendNow),
        (
            "2026-12-09T18:00:00+02:00",
            Decision::DeferUntil(at("2026-12-10T08:00:00+02:00")),
        ),
        (
            "2026-12-09T23:00:00+02:00",
            Decision::DeferUntil(at("2026-12-10T08:00:00+02:00")),
        ),
        (
            "2026-12-10T00:00:00+02:00",
            Decision::DeferUntil(at("2026-12-10T08:00:00+02:00")),
        ),
        (
            "2026-12-10T03:30:00+02:00",
            Decision::DeferUntil(at("2026-12-10T08:00:00+02:00")),
        ),
    ];
    for kind in notice_kinds() {
        for (now, want) in rows {
            assert_eq!(ctx(kind, now, &[]).decide(), *want, "{kind:?} at {now}");
        }
    }
}

#[test]
fn quiet_hours_are_read_in_johannesburg_not_utc() {
    // 17:59 JHB is 15:59Z, 18:00 JHB is 16:00Z.
    let c = ctx(NoticeKind::NewMessage, "2026-12-09T15:59:00Z", &[]);
    assert_eq!(c.decide(), Decision::SendNow);
    let c = ctx(NoticeKind::NewMessage, "2026-12-09T16:00:00Z", &[]);
    assert_eq!(
        c.decide(),
        Decision::DeferUntil(at("2026-12-10T08:00:00+02:00"))
    );
}

#[test]
fn day_boundary_23_30_utc_is_the_9th_in_johannesburg() {
    // 2026-12-08T23:30:00Z is 01:30 on 9 December in Johannesburg: quiet, so
    // the notice waits for 08:00 on the 9th (06:00Z), not the 8th or the 10th.
    let c = ctx(NoticeKind::PreviewReady, "2026-12-08T23:30:00Z", &[]);
    assert_eq!(
        c.decide(),
        Decision::DeferUntil(at("2026-12-09T08:00:00+02:00"))
    );
    assert_eq!(c.decide(), Decision::DeferUntil(at("2026-12-09T06:00:00Z")));
}

#[test]
fn the_daily_count_uses_the_johannesburg_day_not_the_utc_day() {
    // Two sends on 9 December Johannesburg time: 01:10 (23:10Z on the 8th)
    // and 08:10 (06:10Z). Counted by UTC day only one is on the 9th.
    let both_opened = [
        sent(
            "2026-12-09T01:10:00+02:00",
            Some("2026-12-09T01:11:00+02:00"),
        ),
        sent(
            "2026-12-09T08:10:00+02:00",
            Some("2026-12-09T08:11:00+02:00"),
        ),
    ];
    assert_eq!(at("2026-12-09T01:10:00+02:00"), at("2026-12-08T23:10:00Z"));
    let c = ctx(
        NoticeKind::NewMessage,
        "2026-12-09T11:00:00+02:00",
        &both_opened,
    );
    assert_eq!(c.decide(), Decision::Skip(SkipReason::DailyCap));

    // Two sends on the 8th (the second at 23:50 Johannesburg time) do not
    // count against the 9th.
    let yesterday = [
        sent(
            "2026-12-08T10:00:00+02:00",
            Some("2026-12-08T10:05:00+02:00"),
        ),
        sent(
            "2026-12-08T23:50:00+02:00",
            Some("2026-12-08T23:55:00+02:00"),
        ),
    ];
    let c = ctx(
        NoticeKind::NewMessage,
        "2026-12-09T09:00:00+02:00",
        &yesterday,
    );
    assert_eq!(c.decide(), Decision::SendNow);
}

// ------------------------------------------------------------ second notice

#[test]
fn second_notice_waits_120_minutes_after_an_unopened_first() {
    let first = [sent("2026-12-09T10:00:00+02:00", None)];
    for kind in notice_kinds() {
        // 90 minutes later: wait until first + 120 minutes.
        let c = ctx(kind, "2026-12-09T11:30:00+02:00", &first);
        assert_eq!(
            c.decide(),
            Decision::DeferUntil(at("2026-12-09T12:00:00+02:00")),
            "{kind:?}"
        );
        // 119 minutes: still waiting.
        let c = ctx(kind, "2026-12-09T11:59:00+02:00", &first);
        assert_eq!(
            c.decide(),
            Decision::DeferUntil(at("2026-12-09T12:00:00+02:00")),
            "{kind:?}"
        );
        // Exactly 120 minutes: go.
        let c = ctx(kind, "2026-12-09T12:00:00+02:00", &first);
        assert_eq!(c.decide(), Decision::SendNow, "{kind:?}");
    }
}

#[test]
fn second_notice_goes_at_once_when_the_first_was_opened() {
    let first = [sent(
        "2026-12-09T10:00:00+02:00",
        Some("2026-12-09T10:05:00+02:00"),
    )];
    for kind in notice_kinds() {
        let c = ctx(kind, "2026-12-09T11:30:00+02:00", &first);
        assert_eq!(c.decide(), Decision::SendNow, "{kind:?}");
    }
}

#[test]
fn a_wait_that_lands_in_quiet_hours_moves_to_the_morning() {
    // First sent 16:30, unopened. At 17:00 the wait ends 18:30, which is quiet.
    let first = [sent("2026-12-09T16:30:00+02:00", None)];
    let c = ctx(NoticeKind::NewMessage, "2026-12-09T17:00:00+02:00", &first);
    assert_eq!(
        c.decide(),
        Decision::DeferUntil(at("2026-12-10T08:00:00+02:00"))
    );
}

#[test]
fn the_latest_unopened_notice_sets_the_wait() {
    // Two sends, both unopened (cap is 3 here so the second may go).
    let rules = NoticeRules {
        max_per_day: 3,
        ..NoticeRules::default()
    };
    let list = [
        sent("2026-12-09T08:30:00+02:00", None),
        sent("2026-12-09T10:30:00+02:00", None),
    ];
    let c = ctx(NoticeKind::NewMessage, "2026-12-09T11:00:00+02:00", &list);
    assert_eq!(
        c.decide_with(&rules),
        Decision::DeferUntil(at("2026-12-09T12:30:00+02:00"))
    );
    // The order of the list does not matter.
    let rev = [list[1], list[0]];
    let c = ctx(NoticeKind::NewMessage, "2026-12-09T11:00:00+02:00", &rev);
    assert_eq!(
        c.decide_with(&rules),
        Decision::DeferUntil(at("2026-12-09T12:30:00+02:00"))
    );
}

#[test]
fn an_old_unopened_notice_does_not_hold_a_new_one() {
    // Unopened yesterday and long past the wait.
    let old = [sent("2026-12-08T10:00:00+02:00", None)];
    let c = ctx(NoticeKind::NewMessage, "2026-12-09T09:00:00+02:00", &old);
    assert_eq!(c.decide(), Decision::SendNow);
}

// ----------------------------------------------------------------- daily cap

#[test]
fn third_notice_in_a_day_is_skipped_or_deferred_by_kind() {
    let two = [
        sent(
            "2026-12-09T08:30:00+02:00",
            Some("2026-12-09T08:35:00+02:00"),
        ),
        sent(
            "2026-12-09T10:30:00+02:00",
            Some("2026-12-09T10:35:00+02:00"),
        ),
    ];
    for kind in notice_kinds() {
        let c = ctx(kind, "2026-12-09T14:00:00+02:00", &two);
        let want = if kind.is_critical() {
            Decision::DeferUntil(at("2026-12-10T08:00:00+02:00"))
        } else {
            Decision::Skip(SkipReason::DailyCap)
        };
        assert_eq!(c.decide(), want, "{kind:?}");
    }
    // The three named in the brief, spelled out.
    assert_eq!(
        ctx(NoticeKind::NewMessage, "2026-12-09T14:00:00+02:00", &two).decide(),
        Decision::Skip(SkipReason::DailyCap)
    );
    for kind in [
        NoticeKind::PreviewReady,
        NoticeKind::Receipt,
        NoticeKind::WebsiteLive,
    ] {
        assert_eq!(
            ctx(kind, "2026-12-09T14:00:00+02:00", &two).decide(),
            Decision::DeferUntil(at("2026-12-10T08:00:00+02:00")),
            "{kind:?}"
        );
    }
}

#[test]
fn the_cap_beats_the_wait_and_a_critical_defer_ignores_quiet_hours() {
    // Two unopened sends, third asked 20 minutes after the second.
    let two = [
        sent("2026-12-09T09:00:00+02:00", None),
        sent("2026-12-09T10:00:00+02:00", None),
    ];
    let c = ctx(NoticeKind::NewMessage, "2026-12-09T10:20:00+02:00", &two);
    assert_eq!(c.decide(), Decision::Skip(SkipReason::DailyCap));
    let c = ctx(NoticeKind::Receipt, "2026-12-09T10:20:00+02:00", &two);
    assert_eq!(
        c.decide(),
        Decision::DeferUntil(at("2026-12-10T08:00:00+02:00"))
    );
    // Asked at 07:00 the next morning the count has reset (new day) and the
    // quiet window still holds the notice until 08:00.
    let c = ctx(NoticeKind::Receipt, "2026-12-10T07:00:00+02:00", &two);
    assert_eq!(
        c.decide(),
        Decision::DeferUntil(at("2026-12-10T08:00:00+02:00"))
    );
    let c = ctx(NoticeKind::Receipt, "2026-12-10T08:00:00+02:00", &two);
    assert_eq!(c.decide(), Decision::SendNow);
}

#[test]
fn one_sent_today_is_under_the_cap() {
    let one = [sent(
        "2026-12-09T09:00:00+02:00",
        Some("2026-12-09T09:01:00+02:00"),
    )];
    for kind in notice_kinds() {
        assert_eq!(
            ctx(kind, "2026-12-09T14:00:00+02:00", &one).decide(),
            Decision::SendNow,
            "{kind:?}"
        );
    }
}

#[test]
fn custom_rules_are_honoured() {
    use chrono::NaiveTime;
    let rules = NoticeRules {
        max_per_day: 1,
        quiet_from: NaiveTime::from_hms_opt(20, 0, 0).expect("time"),
        quiet_to: NaiveTime::from_hms_opt(6, 0, 0).expect("time"),
        second_after_minutes: 30,
    };
    // 19:00 is outside this quiet window, 20:00 is inside, 05:59 is inside.
    assert_eq!(
        ctx(NoticeKind::NewMessage, "2026-12-09T19:00:00+02:00", &[]).decide_with(&rules),
        Decision::SendNow
    );
    assert_eq!(
        ctx(NoticeKind::NewMessage, "2026-12-09T20:00:00+02:00", &[]).decide_with(&rules),
        Decision::DeferUntil(at("2026-12-10T06:00:00+02:00"))
    );
    assert_eq!(
        ctx(NoticeKind::NewMessage, "2026-12-09T05:59:00+02:00", &[]).decide_with(&rules),
        Decision::DeferUntil(at("2026-12-09T06:00:00+02:00"))
    );
    // Cap of one.
    let one = [sent(
        "2026-12-09T09:00:00+02:00",
        Some("2026-12-09T09:01:00+02:00"),
    )];
    assert_eq!(
        ctx(NoticeKind::NewMessage, "2026-12-09T12:00:00+02:00", &one).decide_with(&rules),
        Decision::Skip(SkipReason::DailyCap)
    );
    // Wait of 30 minutes.
    let unopened = [sent("2026-12-09T09:00:00+02:00", None)];
    assert_eq!(
        ctx(
            NoticeKind::NewMessage,
            "2026-12-09T09:10:00+02:00",
            &unopened
        )
        .decide_with(&NoticeRules {
            max_per_day: 5,
            ..rules
        }),
        Decision::DeferUntil(at("2026-12-09T09:30:00+02:00"))
    );
}

// ---------------------------------------------------------------- skip rules

#[test]
fn stop_list_skips_every_kind_except_the_sign_in_code() {
    for kind in notice_kinds() {
        let mut c = ctx(kind, "2026-12-09T12:00:00+02:00", &[]);
        c.on_stop_list = true;
        assert_eq!(c.decide(), Decision::Skip(SkipReason::StopList), "{kind:?}");
    }
    let mut c = ctx(NoticeKind::SignInCode, "2026-12-09T12:00:00+02:00", &[]);
    c.on_stop_list = true;
    assert_eq!(c.decide(), Decision::SendNow);
}

#[test]
fn sign_in_code_goes_at_23_00_and_over_the_cap() {
    let c = ctx(NoticeKind::SignInCode, "2026-12-09T23:00:00+02:00", &[]);
    assert_eq!(c.decide(), Decision::SendNow);

    let many = [
        sent("2026-12-09T08:30:00+02:00", None),
        sent("2026-12-09T09:30:00+02:00", None),
        sent("2026-12-09T10:30:00+02:00", None),
    ];
    let c = ctx(NoticeKind::SignInCode, "2026-12-09T23:00:00+02:00", &many);
    assert_eq!(c.decide(), Decision::SendNow);
}

#[test]
fn sign_in_code_is_exempt_from_consent_and_already_seen() {
    // Ruling R44: the person asked for this code on this number, and the
    // request is the consent. Consent false, on the stop list, at 23:00, over
    // the cap, already seen: still SendNow.
    let many = [
        sent("2026-12-09T08:30:00+02:00", None),
        sent("2026-12-09T09:30:00+02:00", None),
    ];
    let mut c = ctx(NoticeKind::SignInCode, "2026-12-09T23:00:00+02:00", &many);
    c.consent = false;
    c.already_seen = true;
    c.on_stop_list = true;
    assert_eq!(c.decide(), Decision::SendNow);

    // Consent false on its own.
    let mut c = ctx(NoticeKind::SignInCode, "2026-12-09T12:00:00+02:00", &[]);
    c.consent = false;
    assert_eq!(c.decide(), Decision::SendNow);

    // Every other kind still needs consent (the exemption is not generic).
    for kind in notice_kinds() {
        let mut c = ctx(kind, "2026-12-09T12:00:00+02:00", &[]);
        c.consent = false;
        assert_eq!(
            c.decide(),
            Decision::Skip(SkipReason::NoConsent),
            "{kind:?}"
        );
    }
}

#[test]
fn sign_in_code_in_test_mode_is_skipped_never_sent() {
    // The code is exempt from the stop list, quiet hours, the cap and consent,
    // but not from test mode: no live send. The caller shows it in the test log.
    let mut c = ctx(NoticeKind::SignInCode, "2026-12-09T12:00:00+02:00", &[]);
    c.test_mode = true;
    assert_eq!(c.decide(), Decision::Skip(SkipReason::TestMode));

    // Test mode wins over every exemption at once.
    let mut c = ctx(NoticeKind::SignInCode, "2026-12-09T23:00:00+02:00", &[]);
    c.test_mode = true;
    c.consent = false;
    c.on_stop_list = true;
    c.already_seen = true;
    assert_eq!(c.decide(), Decision::Skip(SkipReason::TestMode));
}

#[test]
fn test_mode_never_produces_a_live_send_for_any_kind() {
    let nows = [
        "2026-12-09T03:00:00+02:00",
        "2026-12-09T07:59:00+02:00",
        "2026-12-09T08:00:00+02:00",
        "2026-12-09T12:00:00+02:00",
        "2026-12-09T18:00:00+02:00",
        "2026-12-09T23:00:00+02:00",
    ];
    let two = [
        sent(
            "2026-12-09T08:30:00+02:00",
            Some("2026-12-09T08:35:00+02:00"),
        ),
        sent("2026-12-09T10:30:00+02:00", None),
    ];
    let lists: [&[Sent]; 2] = [&[], &two];
    let flags = [false, true];
    for kind in NoticeKind::ALL {
        for now in nows {
            for list in lists {
                for consent in flags {
                    for stop in flags {
                        for approved in flags {
                            for seen in flags {
                                let mut c = ctx(*kind, now, list);
                                c.test_mode = true;
                                c.consent = consent;
                                c.on_stop_list = stop;
                                c.template_approved = approved;
                                c.already_seen = seen;
                                assert!(
                                    matches!(c.decide(), Decision::Skip(_)),
                                    "{kind:?} at {now} gave {:?}",
                                    c.decide()
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    // With nothing else wrong the reason is TestMode, for every kind.
    for kind in NoticeKind::ALL {
        let mut c = ctx(*kind, "2026-12-09T12:00:00+02:00", &[]);
        c.test_mode = true;
        assert_eq!(c.decide(), Decision::Skip(SkipReason::TestMode), "{kind:?}");
    }
}

#[test]
fn earlier_sign_in_codes_do_not_block_or_defer_a_real_notice() {
    // Three unopened codes today: past the cap of two and inside the 120 minute
    // gap if they were counted.
    let codes = [
        sent_code("2026-12-09T09:00:00+02:00"),
        sent_code("2026-12-09T09:30:00+02:00"),
        sent_code("2026-12-09T10:00:00+02:00"),
    ];
    for kind in notice_kinds() {
        let c = ctx(kind, "2026-12-09T10:10:00+02:00", &codes);
        assert_eq!(c.decide(), Decision::SendNow, "{kind:?}");
    }

    // Mixed: codes plus one real unopened notice. Only the real one counts, so
    // the cap (2) is not reached and the gap runs from the real notice.
    let mixed = [
        sent_code("2026-12-09T09:00:00+02:00"),
        sent_code("2026-12-09T09:30:00+02:00"),
        sent("2026-12-09T09:45:00+02:00", None),
        sent_code("2026-12-09T10:00:00+02:00"),
    ];
    let c = ctx(NoticeKind::NewMessage, "2026-12-09T10:10:00+02:00", &mixed);
    assert_eq!(
        c.decide(),
        Decision::DeferUntil(at("2026-12-09T11:45:00+02:00"))
    );

    // Two real notices still hit the cap even with codes in the list.
    let capped = [
        sent_code("2026-12-09T08:00:00+02:00"),
        sent(
            "2026-12-09T08:30:00+02:00",
            Some("2026-12-09T08:31:00+02:00"),
        ),
        sent(
            "2026-12-09T09:30:00+02:00",
            Some("2026-12-09T09:31:00+02:00"),
        ),
    ];
    let c = ctx(NoticeKind::NewMessage, "2026-12-09T12:00:00+02:00", &capped);
    assert_eq!(c.decide(), Decision::Skip(SkipReason::DailyCap));
}

#[test]
fn sign_in_code_still_needs_an_approved_template() {
    let mut c = ctx(NoticeKind::SignInCode, "2026-12-09T12:00:00+02:00", &[]);
    c.template_approved = false;
    assert_eq!(c.decide(), Decision::Skip(SkipReason::TemplateNotApproved));
}

#[test]
fn no_consent_gives_skip_no_consent() {
    for kind in notice_kinds() {
        let mut c = ctx(kind, "2026-12-09T12:00:00+02:00", &[]);
        c.consent = false;
        assert_eq!(
            c.decide(),
            Decision::Skip(SkipReason::NoConsent),
            "{kind:?}"
        );
    }
}

#[test]
fn test_mode_gives_skip_test_mode() {
    for kind in notice_kinds() {
        let mut c = ctx(kind, "2026-12-09T12:00:00+02:00", &[]);
        c.test_mode = true;
        assert_eq!(c.decide(), Decision::Skip(SkipReason::TestMode), "{kind:?}");
    }
}

#[test]
fn unapproved_template_gives_skip_template_not_approved() {
    for kind in notice_kinds() {
        let mut c = ctx(kind, "2026-12-09T12:00:00+02:00", &[]);
        c.template_approved = false;
        assert_eq!(
            c.decide(),
            Decision::Skip(SkipReason::TemplateNotApproved),
            "{kind:?}"
        );
    }
}

#[test]
fn already_seen_gives_skip_already_seen() {
    for kind in notice_kinds() {
        let mut c = ctx(kind, "2026-12-09T12:00:00+02:00", &[]);
        c.already_seen = true;
        assert_eq!(
            c.decide(),
            Decision::Skip(SkipReason::AlreadySeen),
            "{kind:?}"
        );
    }
}

#[test]
fn a_skip_beats_every_defer() {
    // 20:00 is quiet, but a stopped number is skipped, not deferred.
    for kind in notice_kinds() {
        let mut c = ctx(kind, "2026-12-09T20:00:00+02:00", &[]);
        c.on_stop_list = true;
        assert_eq!(c.decide(), Decision::Skip(SkipReason::StopList), "{kind:?}");

        let mut c = ctx(kind, "2026-12-09T20:00:00+02:00", &[]);
        c.consent = false;
        assert_eq!(
            c.decide(),
            Decision::Skip(SkipReason::NoConsent),
            "{kind:?}"
        );
    }
}

#[test]
fn skip_reasons_have_a_fixed_order() {
    // Everything wrong at once: the stop list is named first.
    let mut c = ctx(NoticeKind::NewMessage, "2026-12-09T12:00:00+02:00", &[]);
    c.on_stop_list = true;
    c.consent = false;
    c.test_mode = true;
    c.template_approved = false;
    c.already_seen = true;
    assert_eq!(c.decide(), Decision::Skip(SkipReason::StopList));
    c.on_stop_list = false;
    assert_eq!(c.decide(), Decision::Skip(SkipReason::NoConsent));
    c.consent = true;
    assert_eq!(c.decide(), Decision::Skip(SkipReason::TestMode));
    c.test_mode = false;
    assert_eq!(c.decide(), Decision::Skip(SkipReason::TemplateNotApproved));
    c.template_approved = true;
    assert_eq!(c.decide(), Decision::Skip(SkipReason::AlreadySeen));
    c.already_seen = false;
    assert_eq!(c.decide(), Decision::SendNow);
}
