//! P6-T14: trust rules. Pure functions, no database.

use ss_p6_rules::trust::ApprovalType::*;
use ss_p6_rules::trust::{
    after_event, decide, decide_always, fold, refund_type, set_mode_always, AlwaysAdmin,
    ApprovalType, AutoReason, Decision, Event, Kind, Mode, Row, WithdrawTo,
};
use uuid::Uuid;

const NOW: i64 = 1_800_000_000;

fn days(n: i64) -> i64 {
    n * 86_400
}

fn row(at: i64) -> Row {
    Row {
        at,
        changed: false,
        undone: false,
        complaint: false,
    }
}

fn clean(n: usize) -> Vec<Row> {
    (0..n).map(|i| row(NOW - days(1) - i as i64)).collect()
}

fn edited(n: usize) -> Vec<Row> {
    (0..n)
        .map(|i| Row {
            changed: true,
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
    assert_eq!(refund_type(50_000, 50_000), Kind::Trustable(RefundSmall)); // 'over R500' means above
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
        Kind::Trustable(RefundSmall)
    );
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
    let mut rows = clean(20);
    rows.push(Row {
        undone: true,
        ..row(NOW - days(3))
    });
    rows.push(Row {
        complaint: true,
        ..row(NOW - days(3))
    });
    rows.push(Row {
        changed: true,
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
            undone: flag == 0,
            complaint: flag == 1,
            changed: flag == 2,
            ..row(NOW - days(3))
        });
        assert!(!fold(&one, NOW, 30, 20).ready, "flag {flag}");
    }
}

#[test]
fn fold_ignores_old_changes_and_never_trusts_a_zero_bar() {
    let mut rows = clean(20);
    rows.push(Row {
        changed: true,
        ..row(NOW - days(31))
    });
    assert!(fold(&rows, NOW, 30, 20).ready);
    // earn_n of 0 must not make an empty history ready
    assert!(!fold(&[], NOW, 30, 0).ready);
    // a change dated in the future (clock skew) still blocks, and is not counted as an approval
    let mut skew = clean(20);
    skew.push(Row {
        changed: true,
        ..row(NOW + days(1))
    });
    let r = fold(&skew, NOW, 30, 20);
    assert_eq!(r.approvals, 20);
    assert!(!r.ready);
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
