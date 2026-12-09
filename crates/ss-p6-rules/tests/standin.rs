//! Stand-in rules (P6-T16): who may stand in, when an approval is handed off, and when the 08:00 daily list and
//! the Sunday 20:00 posts go on their own. The four tests named in the brief come first, then the edges.

use ss_p6_rules::standin::{
    can_stand_in, changed_since_written, daily_list_decision, daily_list_due, handoff,
    posts_decision, Category, Day, Decision, Due, Handoff, HoldReason::*, ListState, PostsState,
    Role, SUNDAY,
};

/// A Johannesburg calendar day from "YYYY-MM-DD".
fn date(s: &str) -> Day {
    let mut it = s.split('-').map(|p| p.parse::<i64>().expect("number"));
    let (y, m, d) = (
        it.next().expect("year"),
        it.next().expect("month"),
        it.next().expect("day"),
    );
    Day::from_ymd(y, m as u32, d as u32).expect("valid date")
}

/// UTC seconds from "YYYY-MM-DDTHH:MM:SSZ".
fn utc(s: &str) -> i64 {
    let (d, t) = s.trim_end_matches('Z').split_once('T').expect("T");
    let mut it = t.split(':').map(|p| p.parse::<i64>().expect("number"));
    let (h, mi, sec) = (
        it.next().expect("h"),
        it.next().expect("m"),
        it.next().expect("s"),
    );
    date(d).0 * 86_400 + h * 3_600 + mi * 60 + sec
}

fn untouched() -> PostsState {
    PostsState {
        approved: false,
        changed_since_written: false,
        due_on: date("2026-12-13"),
    }
}

fn list() -> ListState {
    ListState {
        approved: false,
        changed_since_written: false,
        written_for: date("2026-12-10"),
    }
}

// ---- the brief's four tests ----

#[test]
fn who_can_stand_in() {
    assert!(
        can_stand_in(Role::Everything)
            && can_stand_in(Role::RunTheDay)
            && !can_stand_in(Role::SeeMoney)
    );
}

#[test]
fn money_never_handed_off() {
    assert_eq!(handoff(100_000, 120, Category::Money, true), Handoff::Wait);
    assert_eq!(handoff(119, 120, Category::General, true), Handoff::Wait);
    assert_eq!(handoff(121, 120, Category::General, true), Handoff::To);
    assert_eq!(handoff(121, 120, Category::General, false), Handoff::Wait); // nobody named
}

#[test]
fn daily_list_at_0800() {
    let s = list();
    let at = |z: &str, s: &ListState, send, named| daily_list_decision(s, utc(z), 480, send, named);
    assert_eq!(at("2026-12-10T05:59:59Z", &s, true, true), Decision::NotDue); // 07:59:59
    assert_eq!(at("2026-12-10T06:00:00Z", &s, true, true), Decision::Send); // 08:00:00
    let changed = ListState {
        changed_since_written: true,
        ..s
    };
    assert_eq!(
        at("2026-12-10T06:00:00Z", &changed, true, true),
        Decision::Hold(Changed)
    );
    assert_eq!(
        at("2026-12-10T06:00:00Z", &s, false, true),
        Decision::Hold(Setting)
    );
    assert_eq!(
        at("2026-12-10T06:00:00Z", &s, true, false),
        Decision::Hold(NoStandIn)
    );
    let approved = ListState {
        approved: true,
        ..s
    };
    assert_eq!(
        at("2026-12-10T06:00:00Z", &approved, true, true),
        Decision::NothingWaiting
    );
}

#[test]
fn posts_deadline_is_sunday_2000() {
    assert_eq!(
        posts_decision(
            &untouched(),
            utc("2026-12-13T17:59:59Z"),
            SUNDAY,
            1200,
            true,
            true
        ),
        Decision::NotDue
    );
    assert_eq!(
        posts_decision(
            &untouched(),
            utc("2026-12-13T18:00:00Z"),
            0,
            1200,
            true,
            true
        ),
        Decision::Schedule
    );
    // Monday is not the day
    assert_eq!(
        posts_decision(
            &untouched(),
            utc("2026-12-14T18:00:00Z"),
            0,
            1200,
            true,
            true
        ),
        Decision::NotDue
    );
}

// ---- stand-in edges ----

#[test]
fn handoff_waits_at_exactly_the_minutes_and_for_bad_values() {
    // exactly the setting is not yet "after": fail closed
    assert_eq!(handoff(120, 120, Category::General, true), Handoff::Wait);
    assert_eq!(handoff(121, 120, Category::General, true), Handoff::To);
    // a clock that ran backwards, or a setting of zero or less, never hands off
    assert_eq!(handoff(-5, 120, Category::General, true), Handoff::Wait);
    assert_eq!(handoff(500, 0, Category::General, true), Handoff::Wait);
    assert_eq!(handoff(500, -1, Category::General, true), Handoff::Wait);
    // money waits at any age and with anyone named
    assert_eq!(handoff(i64::MAX, 1, Category::Money, true), Handoff::Wait);
    assert_eq!(handoff(i64::MAX, 1, Category::Money, false), Handoff::Wait);
}

// ---- 08:00 daily list edges ----

#[test]
fn daily_list_due_follows_johannesburg_time() {
    // 05:59:59Z is 07:59:59 in Johannesburg
    assert_eq!(
        daily_list_due(utc("2026-12-10T05:59:59Z"), 480),
        Due::NotDue
    );
    assert_eq!(daily_list_due(utc("2026-12-10T06:00:00Z"), 480), Due::Due);
    // Johannesburg midnight is 22:00Z the day before: minute 0 of the new day
    assert_eq!(daily_list_due(utc("2026-12-09T22:00:00Z"), 0), Due::Due);
    assert_eq!(daily_list_due(utc("2026-12-09T21:59:59Z"), 480), Due::Due); // 23:59:59 the 9th
    assert_eq!(
        daily_list_due(utc("2026-12-09T22:00:00Z"), 480),
        Due::NotDue
    ); // 00:00 the 10th
    assert_eq!(daily_list_due(utc("2026-12-10T21:59:59Z"), 1439), Due::Due);
    // a deadline outside the day is never due
    assert_eq!(
        daily_list_due(utc("2026-12-10T21:59:59Z"), 1440),
        Due::NotDue
    );
    assert_eq!(daily_list_due(utc("2026-12-10T21:59:59Z"), -1), Due::NotDue);
}

#[test]
fn daily_list_is_for_its_own_day_only() {
    let s = list();
    let at = |z: &str| daily_list_decision(&s, utc(z), 480, true, true);
    // 08:00 on the day after: an old list is never sent by a rule
    assert_eq!(at("2026-12-11T06:00:00Z"), Decision::NotDue);
    // 08:00 the day before: not its day yet
    assert_eq!(at("2026-12-09T06:00:00Z"), Decision::NotDue);
    // late on its own day still goes (the tick may have been down)
    assert_eq!(at("2026-12-10T15:00:00Z"), Decision::Send);
}

#[test]
fn daily_list_holds_say_why_in_a_fixed_order() {
    let due = utc("2026-12-10T06:00:00Z");
    let changed = ListState {
        changed_since_written: true,
        ..list()
    };
    // the owner's own "Hold it" is named first, then nobody named, then changed
    assert_eq!(
        daily_list_decision(&changed, due, 480, false, false),
        Decision::Hold(Setting)
    );
    assert_eq!(
        daily_list_decision(&changed, due, 480, true, false),
        Decision::Hold(NoStandIn)
    );
    assert_eq!(
        daily_list_decision(&changed, due, 480, true, true),
        Decision::Hold(Changed)
    );
}

#[test]
fn an_approved_list_is_never_sent_again() {
    let approved = ListState {
        approved: true,
        changed_since_written: true,
        ..list()
    };
    for z in [
        "2026-12-10T05:00:00Z",
        "2026-12-10T06:00:00Z",
        "2026-12-12T06:00:00Z",
    ] {
        assert_eq!(
            daily_list_decision(&approved, utc(z), 480, false, false),
            Decision::NothingWaiting
        );
    }
}

// ---- Sunday 20:00 posts edges ----

#[test]
fn johannesburg_calendar_is_what_the_tests_assume() {
    assert_eq!(date("2026-12-13").weekday(), SUNDAY);
    assert_eq!(date("2026-12-14").weekday(), 1);
    assert_eq!(date("2026-12-10").weekday(), 4);
    assert_eq!(date("1970-01-01").0, 0);
    assert_eq!(Day::of(utc("2026-12-12T22:00:00Z")), date("2026-12-13")); // Jo midnight
    assert_eq!(Day::of(utc("2026-12-12T21:59:59Z")), date("2026-12-12"));
    assert!(Day::from_ymd(2026, 2, 30).is_none());
    assert!(Day::from_ymd(2026, 13, 1).is_none());
    assert!(Day::from_ymd(2028, 2, 29).is_some());
    assert!(Day::from_ymd(2027, 2, 29).is_none());
}

#[test]
fn posts_decision_holds_and_skips() {
    let go = utc("2026-12-13T18:00:00Z");
    let changed = PostsState {
        changed_since_written: true,
        ..untouched()
    };
    assert_eq!(
        posts_decision(&changed, go, SUNDAY, 1200, true, true),
        Decision::Hold(Changed)
    );
    assert_eq!(
        posts_decision(&untouched(), go, SUNDAY, 1200, false, true),
        Decision::Hold(Setting)
    );
    assert_eq!(
        posts_decision(&untouched(), go, SUNDAY, 1200, true, false),
        Decision::Hold(NoStandIn)
    );
    let approved = PostsState {
        approved: true,
        ..untouched()
    };
    assert_eq!(
        posts_decision(&approved, go, SUNDAY, 1200, true, true),
        Decision::NothingWaiting
    );
}

#[test]
fn posts_need_their_own_sunday_and_a_real_weekday() {
    let go = utc("2026-12-13T18:00:00Z");
    // the next Sunday is not this week's deadline
    assert_eq!(
        posts_decision(
            &untouched(),
            utc("2026-12-20T18:00:00Z"),
            SUNDAY,
            1200,
            true,
            true
        ),
        Decision::NotDue
    );
    // the state's day must really be the deadline weekday
    let monday = PostsState {
        due_on: date("2026-12-14"),
        ..untouched()
    };
    assert_eq!(
        posts_decision(
            &monday,
            utc("2026-12-14T18:00:00Z"),
            SUNDAY,
            1200,
            true,
            true
        ),
        Decision::NotDue
    );
    // a weekday outside 0..=6 never fires
    assert_eq!(
        posts_decision(&untouched(), go, 7, 1200, true, true),
        Decision::NotDue
    );
    // late on the Sunday still goes
    assert_eq!(
        posts_decision(
            &untouched(),
            utc("2026-12-13T21:59:59Z"),
            SUNDAY,
            1200,
            true,
            true
        ),
        Decision::Schedule
    );
}

// ---- "nothing changed" ----

#[test]
fn nothing_changed_means_no_touch_at_or_after_the_write() {
    let w = 1_000;
    assert!(!changed_since_written(w, None, None, None));
    assert!(!changed_since_written(w, Some(999), Some(500), Some(0)));
    assert!(changed_since_written(w, Some(1_001), None, None)); // admin edit
    assert!(changed_since_written(w, None, Some(1_001), None)); // stop list
    assert!(changed_since_written(w, None, None, Some(1_001))); // client change
                                                                // the same second counts as a change: fail closed
    assert!(changed_since_written(w, Some(1_000), None, None));
}
