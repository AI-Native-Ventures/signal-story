//! P6-T14: trust rules. Pure functions, no database.

use ss_p6_rules::trust::ApprovalType::*;
use ss_p6_rules::trust::{
    after_event, decide, decide_always, default_mode, fold, refund_type, set_mode_always,
    AlwaysAdmin, ApprovalType, AutoReason, Decision, Event, Kind, Mode, Row, WithdrawTo,
};
use uuid::Uuid;

const NOW: i64 = 1_800_000_000;

fn days(n: i64) -> i64 {
    n * 86_400
}

fn row(at: i64) -> Row {
    Row::clean(at)
}

fn clean(n: usize) -> Vec<Row> {
    (0..n).map(|i| row(NOW - days(1) - i as i64)).collect()
}

fn edited(n: usize) -> Vec<Row> {
    (0..n)
        .map(|i| Row {
            changed_at: Some(NOW - days(2) - i as i64),
            ..row(NOW - days(2) - i as i64)
        })
        .collect()
}

fn rows_at(at: i64) -> Vec<Row> {
    vec![row(at)]
}

#[test]
fn always_admin_types_never_auto() {
    for k in AlwaysAdmin::ALL {
        assert!(matches!(decide_always(k, Mode::Trusted), Decision::Ask));
        assert!(matches!(decide_always(k, Mode::SpotCheck), Decision::Ask));
    }
    assert!(set_mode_always(AlwaysAdmin::PayoutRun, Mode::Trusted).is_err());
    assert!(set_mode_always(AlwaysAdmin::PayoutRun, Mode::SpotCheck).is_err());
    assert!(set_mode_always(AlwaysAdmin::PayoutRun, Mode::Ask).is_ok());
}

#[test]
fn refund_line_boundary() {
    assert_eq!(refund_type(49_999, 50_000), Kind::Trustable(RefundSmall));
    // the board says "Refunds under R500": exactly R500 is not under, so it asks
    assert_eq!(
        refund_type(50_000, 50_000),
        Kind::Always(AlwaysAdmin::RefundLarge)
    );
    assert_eq!(
        refund_type(50_001, 50_000),
        Kind::Always(AlwaysAdmin::RefundLarge)
    );
}

#[test]
fn refund_with_nonsense_money_fails_closed() {
    assert_eq!(
        refund_type(-1, 50_000),
        Kind::Always(AlwaysAdmin::RefundLarge)
    );
    assert_eq!(refund_type(100, -1), Kind::Always(AlwaysAdmin::RefundLarge));
    assert_eq!(
        refund_type(i64::MAX, i64::MAX),
        Kind::Always(AlwaysAdmin::RefundLarge)
    );
    assert_eq!(refund_type(0, 1), Kind::Trustable(RefundSmall));
    assert_eq!(refund_type(0, 0), Kind::Always(AlwaysAdmin::RefundLarge));
}

#[test]
fn spot_check_is_repeatable_and_about_one_in_ten() {
    let ids: Vec<Uuid> = (0..1000u128).map(Uuid::from_u128).collect();
    let asked = ids
        .iter()
        .filter(|i| matches!(decide(PreviewSend, Mode::SpotCheck, **i, 10), Decision::Ask))
        .count();
    assert!((70..=130).contains(&asked), "asked {asked}");
    assert_eq!(
        decide(PreviewSend, Mode::SpotCheck, ids[7], 10),
        decide(PreviewSend, Mode::SpotCheck, ids[7], 10)
    );
}

#[test]
fn spot_check_edges_fail_closed() {
    let id = Uuid::from_u128(5);
    assert_eq!(decide(PreviewSend, Mode::SpotCheck, id, 0), Decision::Ask);
    assert_eq!(decide(PreviewSend, Mode::SpotCheck, id, 1), Decision::Ask);
}

#[test]
fn modes_decide_as_named() {
    let id = Uuid::from_u128(1);
    for t in ApprovalType::ALL {
        assert_eq!(decide(t, Mode::Ask, id, 10), Decision::Ask);
        assert_eq!(
            decide(t, Mode::Trusted, id, 10),
            Decision::Auto {
                reason: AutoReason::Trusted
            }
        );
    }
    // a spot check that is not picked goes ahead, with its own reason
    let skipped = (0..1000u128)
        .map(Uuid::from_u128)
        .find(|i| decide(DailyListSend, Mode::SpotCheck, *i, 10) != Decision::Ask)
        .unwrap();
    assert_eq!(
        decide(DailyListSend, Mode::SpotCheck, skipped, 10),
        Decision::Auto {
            reason: AutoReason::SpotCheckSkipped
        }
    );
}

#[test]
fn defaults_follow_the_board() {
    for t in ApprovalType::ALL {
        let want = match t {
            PreviewSend => Mode::SpotCheck,
            AddressBuy => Mode::Trusted,
            _ => Mode::Ask,
        };
        assert_eq!(t.default_mode(), want, "{t:?}");
    }
}

#[test]
fn keys_are_in_board_order_and_round_trip() {
    let keys: Vec<&str> = ApprovalType::ALL.iter().map(|t| t.key()).collect();
    assert_eq!(
        keys,
        [
            "daily_list_send",
            "preview_send",
            "posts_schedule",
            "review_reply",
            "small_change",
            "address_buy",
            "refund_small",
            "entrepreneur_accept"
        ]
    );
    let always: Vec<&str> = AlwaysAdmin::ALL.iter().map(|t| t.key()).collect();
    assert_eq!(
        always,
        [
            "payout_run",
            "refund_large",
            "price_commission_change",
            "remove_person",
            "agent_instructions_budget"
        ]
    );
    for t in ApprovalType::ALL {
        assert_eq!(ApprovalType::from_key(t.key()), Some(t));
        assert_eq!(Kind::from_key(t.key()), Some(Kind::Trustable(t)));
    }
    for t in AlwaysAdmin::ALL {
        assert_eq!(AlwaysAdmin::from_key(t.key()), Some(t));
        assert_eq!(Kind::from_key(t.key()), Some(Kind::Always(t)));
    }
}

#[test]
fn unknown_key_or_mode_never_trusts() {
    assert_eq!(ApprovalType::from_key("payout_run"), None);
    assert_eq!(ApprovalType::from_key("nope"), None);
    assert_eq!(ApprovalType::from_key(""), None);
    assert_eq!(Kind::from_key("Daily_List_Send"), None);
    assert_eq!(Mode::parse("trusted"), Some(Mode::Trusted));
    assert_eq!(Mode::parse("spot_check"), Some(Mode::SpotCheck));
    assert_eq!(Mode::parse("ask"), Some(Mode::Ask));
    assert_eq!(Mode::parse("always"), None);
    assert_eq!(Mode::from_stored("garbage"), Mode::Ask);
    for m in [Mode::Ask, Mode::SpotCheck, Mode::Trusted] {
        assert_eq!(Mode::parse(m.key()), Some(m));
    }
}

#[test]
fn ready_needs_20_clean_approvals_in_30_days() {
    assert!(!fold(&clean(19), NOW, 30, 20).ready);
    assert!(fold(&clean(20), NOW, 30, 20).ready);
    assert!(!fold(&[clean(20), edited(1)].concat(), NOW, 30, 20).ready); // one change in the window
    assert_eq!(fold(&rows_at(NOW - days(30)), NOW, 30, 20).approvals, 1); // day 30 is inside
    assert_eq!(fold(&rows_at(NOW - days(31)), NOW, 30, 20).approvals, 0); // day 31 is outside
}

#[test]
fn fold_counts_each_kind_and_blocks_on_undo_or_complaint() {
    let at = Some(NOW - days(3));
    let mut rows = clean(20);
    rows.push(Row {
        undone_at: at,
        ..row(NOW - days(3))
    });
    rows.push(Row {
        complaint_at: at,
        ..row(NOW - days(3))
    });
    rows.push(Row {
        changed_at: at,
        ..row(NOW - days(3))
    });
    let r = fold(&rows, NOW, 30, 20);
    assert_eq!(
        (r.approvals, r.changed, r.undone, r.complaints),
        (23, 1, 1, 1)
    );
    assert!(!r.ready);
    for flag in 0..3 {
        let mut one = clean(20);
        one.push(Row {
            undone_at: (flag == 0).then_some(NOW - days(3)),
            complaint_at: (flag == 1).then_some(NOW - days(3)),
            changed_at: (flag == 2).then_some(NOW - days(3)),
            ..row(NOW - days(3))
        });
        assert!(!fold(&one, NOW, 30, 20).ready, "flag {flag}");
    }
}

#[test]
fn fresh_event_on_an_old_approval_takes_ready_away() {
    // the review's case: 20 clean approvals, plus an approval from 35 days ago that drew a complaint today
    let old = NOW - days(35);
    for flag in 0..3 {
        let mut rows = clean(20);
        rows.push(Row {
            changed_at: (flag == 0).then_some(NOW),
            undone_at: (flag == 1).then_some(NOW),
            complaint_at: (flag == 2).then_some(NOW),
            ..row(old)
        });
        let r = fold(&rows, NOW, 30, 20);
        assert_eq!(r.approvals, 20, "the old approval itself is outside");
        assert_eq!(r.changed + r.undone + r.complaints, 1, "flag {flag}");
        assert!(!r.ready, "flag {flag}");
    }
}

#[test]
fn old_event_on_a_recent_approval_does_not_block() {
    // dated by the event: a complaint 40 days ago is outside the window even if the approval row is recent
    let mut rows = clean(20);
    rows.push(Row {
        complaint_at: Some(NOW - days(40)),
        ..row(NOW - days(1))
    });
    let r = fold(&rows, NOW, 30, 20);
    assert_eq!(r.complaints, 0);
    assert!(r.ready);
    // day 30 is inside, day 31 is outside, for events too
    let ev = |at| {
        let mut rows = clean(20);
        rows.push(Row {
            undone_at: Some(at),
            ..row(NOW - days(1))
        });
        fold(&rows, NOW, 30, 20)
    };
    assert_eq!(ev(NOW - days(30)).undone, 1);
    assert_eq!(ev(NOW - days(31)).undone, 0);
}

#[test]
fn mode_order_is_pinned() {
    // after_event lowers trust with min(), so this order is load-bearing
    assert!(Mode::Ask < Mode::SpotCheck && Mode::SpotCheck < Mode::Trusted);
}

#[test]
fn default_mode_is_also_a_free_function() {
    for t in ApprovalType::ALL {
        assert_eq!(default_mode(t), t.default_mode());
    }
}

#[test]
fn change_undo_or_complaint_takes_trust_back() {
    for e in [Event::Edited, Event::Undone, Event::Complaint] {
        assert_eq!(after_event(Mode::Trusted, e, WithdrawTo::Ask), Mode::Ask);
        assert_eq!(
            after_event(Mode::Trusted, e, WithdrawTo::SpotCheck),
            Mode::SpotCheck
        );
        assert_eq!(after_event(Mode::SpotCheck, e, WithdrawTo::Ask), Mode::Ask);
    }
    assert_eq!(
        after_event(Mode::Ask, Event::Edited, WithdrawTo::SpotCheck),
        Mode::Ask
    ); // never raises trust
    assert_eq!(
        after_event(Mode::SpotCheck, Event::Edited, WithdrawTo::SpotCheck),
        Mode::SpotCheck
    );
}

#[test]
fn a_kind_already_trusted_is_never_ready_to_trust() {
    use ss_p6_rules::trust::ready_to_trust;
    let clean_record = fold(&clean(31), NOW, 30, 20);
    assert!(clean_record.ready);
    assert!(ready_to_trust(&clean_record, Mode::Ask));
    assert!(ready_to_trust(&clean_record, Mode::SpotCheck));
    assert!(!ready_to_trust(&clean_record, Mode::Trusted));
    let short = fold(&clean(19), NOW, 30, 20);
    assert!(!ready_to_trust(&short, Mode::Ask));
}

#[test]
fn a_record_from_counts_is_ready_by_the_same_rule_as_the_fold() {
    use ss_p6_rules::trust::TypeRecord;
    for earn in [0_u32, 1, 20] {
        for approvals in [0_u32, 1, 19, 20, 21] {
            for (changed, undone, complaints) in [(0, 0, 0), (1, 0, 0), (0, 1, 0), (0, 0, 1)] {
                let rows: Vec<Row> = (0..approvals)
                    .map(|i| {
                        let mut r = row(NOW - days(1));
                        if i == 0 {
                            r.changed_at = (changed > 0).then_some(NOW - days(1));
                            r.undone_at = (undone > 0).then_some(NOW - days(1));
                            r.complaint_at = (complaints > 0).then_some(NOW - days(1));
                        }
                        r
                    })
                    .collect();
                if approvals == 0 {
                    continue;
                }
                let folded = fold(&rows, NOW, 30, earn);
                let counted = TypeRecord::from_counts(
                    folded.approvals,
                    folded.changed,
                    folded.undone,
                    folded.complaints,
                    earn,
                );
                assert_eq!(folded, counted, "earn {earn}, approvals {approvals}");
            }
        }
    }
    assert!(
        !TypeRecord::from_counts(0, 0, 0, 0, 0).ready,
        "an empty history is never ready"
    );
}
