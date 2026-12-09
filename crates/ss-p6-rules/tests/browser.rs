//! Browser rules (P6-T17): the golden table, the address cap, site trust, the four checks, the gap and the pace.

use chrono::{DateTime, Utc};
use serde::Deserialize;
use ss_p6_rules::browser::{
    buy_address, checks, classify, first_failure, gap_for, known_actions, pace, site_trust_after,
    AddressBuy, Check, Ctx, Decision, Expected, Observed, Outcome, Pace, Refusal, Scope, SiteTrust,
    Slot, Window,
};
use std::path::PathBuf;
use std::time::Duration;
use uuid::Uuid;

#[derive(Debug, Deserialize)]
struct Row {
    key: String,
    decision: String,
    example_actions: Vec<String>,
    action_keys: Vec<String>,
    #[serde(default)]
    scheduling_actions: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Golden {
    rows: Vec<Row>,
}

fn golden() -> Golden {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
        .join("ui-refs")
        .join("fixtures")
        .join("admin")
        .join("browser-rules.golden.json");
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("cannot parse the golden table: {e}"))
}

fn decision_of(s: &str) -> Decision {
    Decision::parse(s).unwrap_or_else(|| panic!("golden decision {s} is not a Decision"))
}

#[test]
fn classify_matches_the_golden_table() {
    let rows = golden().rows;
    assert_eq!(rows.len(), 8);
    for row in &rows {
        let want = decision_of(&row.decision);
        // The row key, every alias and every board example phrase give the row's decision.
        assert_eq!(classify(&row.key, &Ctx::default()), want, "{}", row.key);
        assert!(
            row.action_keys.contains(&row.key),
            "{} must list itself",
            row.key
        );
        for a in row.action_keys.iter().chain(row.example_actions.iter()) {
            assert_eq!(classify(a, &Ctx::default()), want, "{a}");
        }
    }
    assert_eq!(
        classify("something_new", &Ctx::default()),
        Decision::AskAlways
    );
}

#[test]
fn unknown_and_empty_actions_ask_even_on_a_trusted_site() {
    let trusted = Ctx {
        site_trusted: true,
        ..Ctx::default()
    };
    for a in ["something_new", "", "   ", "Read a page and then delete it"] {
        assert_eq!(classify(a, &Ctx::default()), Decision::AskAlways, "{a:?}");
        assert_eq!(classify(a, &trusted), Decision::AskAlways, "{a:?} trusted");
    }
}

#[test]
fn action_names_ignore_case_and_outer_spaces() {
    assert_eq!(
        classify("  Schedule_Post ", &Ctx::default()),
        Decision::AskUntilTrusted
    );
    assert_eq!(
        classify(
            "SEND_POST_SCHEDULE",
            &Ctx {
                site_trusted: true,
                ..Ctx::default()
            }
        ),
        Decision::Go
    );
}

#[test]
fn address_cap_is_per_address_and_inclusive() {
    assert_eq!(buy_address(19_900, 20_000, 500_000), AddressBuy::Go);
    assert_eq!(buy_address(20_000, 20_000, 500_000), AddressBuy::Go);
    assert_eq!(buy_address(20_001, 20_000, 500_000), AddressBuy::Ask);
    assert_eq!(buy_address(9_900, 20_000, 9_899), AddressBuy::Ask); // balance too low
    assert_eq!(buy_address(9_900, 20_000, 9_900), AddressBuy::Go); // balance exactly enough
}

#[test]
fn address_buy_fails_closed_on_nonsense_money() {
    assert_eq!(buy_address(0, 20_000, 500_000), AddressBuy::Ask);
    assert_eq!(buy_address(-1, 20_000, 500_000), AddressBuy::Ask);
    assert_eq!(buy_address(100, -1, 500_000), AddressBuy::Ask);
    assert_eq!(buy_address(100, 20_000, -5), AddressBuy::Ask);
    assert_eq!(buy_address(i64::MAX, i64::MAX, i64::MAX), AddressBuy::Go);
    assert_eq!(
        buy_address(i64::MAX, i64::MAX - 1, i64::MAX),
        AddressBuy::Ask
    );
}

#[test]
fn trusted_site_still_hands_over_credentials_and_payments() {
    let ctx = Ctx {
        site_trusted: true,
        ..Ctx::default()
    };
    assert_eq!(classify("credential_or_code", &ctx), Decision::HandOver);
    assert_eq!(classify("pay_other", &ctx), Decision::HandOver);
    assert_eq!(classify("send_post_schedule", &ctx), Decision::Go);
}

#[test]
fn trust_never_lifts_the_always_ask_or_the_capped_rows() {
    for scope in [Scope::SchedulingOnly, Scope::Anything] {
        let trusted = Ctx {
            site_trusted: true,
            scope,
        };
        for row in golden().rows {
            let before = classify(&row.key, &Ctx::default());
            let after = classify(&row.key, &trusted);
            if before == Decision::AskUntilTrusted {
                assert_eq!(after, Decision::Go, "{} {scope:?}", row.key);
            } else {
                assert_eq!(after, before, "{} {scope:?}", row.key);
            }
            // The aliases of the always-ask rows stay asking on a trusted site, both scopes.
            if before != Decision::AskUntilTrusted {
                for a in &row.action_keys {
                    assert_eq!(classify(a, &trusted), before, "{a} {scope:?}");
                }
            }
        }
    }
}

#[test]
fn trust_covers_only_scheduling_by_default_and_the_whole_row_when_widened() {
    let mut s = SiteTrust::new();
    for _ in 0..20 {
        s = site_trust_after(s, Outcome::ApprovedUnchanged, 20);
    }
    assert!(s.trusted);
    assert_eq!(s.scope, Scope::SchedulingOnly);
    assert_eq!(classify("schedule_post", &s.ctx()), Decision::Go);
    assert_eq!(classify("send_post_schedule", &s.ctx()), Decision::Go);
    assert_eq!(classify("Schedule a week of posts", &s.ctx()), Decision::Go);
    for ask in ["answer_review", "Answer a review"] {
        assert_eq!(classify(ask, &s.ctx()), Decision::AskUntilTrusted, "{ask}");
    }

    let mut wide = SiteTrust::with_scope(Scope::Anything);
    for _ in 0..20 {
        wide = site_trust_after(wide, Outcome::ApprovedUnchanged, 20);
    }
    assert!(wide.trusted);
    assert_eq!(classify("answer_review", &wide.ctx()), Decision::Go);
    assert_eq!(classify("schedule_post", &wide.ctx()), Decision::Go);
    for ask in ["change_settings", "delete", "remove_post"] {
        assert_eq!(classify(ask, &wide.ctx()), Decision::AskAlways, "{ask}");
    }
    assert_eq!(classify("pay_other", &wide.ctx()), Decision::HandOver);
}

#[test]
fn an_untrusted_site_asks_for_scheduling_whatever_the_scope() {
    for scope in [Scope::SchedulingOnly, Scope::Anything] {
        let ctx = Ctx {
            site_trusted: false,
            scope,
        };
        assert_eq!(classify("schedule_post", &ctx), Decision::AskUntilTrusted);
        assert_eq!(classify("answer_review", &ctx), Decision::AskUntilTrusted);
    }
}

#[test]
fn actions_that_are_not_on_the_board_are_unknown_and_ask() {
    for a in ["send_message", "post_now"] {
        for ctx in [
            Ctx::default(),
            Ctx {
                site_trusted: true,
                scope: Scope::Anything,
            },
        ] {
            assert_eq!(classify(a, &ctx), Decision::AskAlways, "{a}");
        }
    }
}

#[test]
fn the_scope_survives_every_answer() {
    for scope in [Scope::SchedulingOnly, Scope::Anything] {
        let mut s = SiteTrust::with_scope(scope);
        for out in [
            Outcome::ApprovedUnchanged,
            Outcome::Edited,
            Outcome::Rejected,
            Outcome::Mistake,
        ] {
            s = site_trust_after(s, out, 20);
            assert_eq!(s.scope, scope, "{out:?}");
        }
    }
}

#[test]
fn the_rust_table_is_in_the_golden_file_too() {
    // The reverse of classify_matches_the_golden_table: nothing is known in Rust only. Every golden alias and
    // scheduling action is known; and a name that is not in the golden file is unknown (asks).
    let rows = golden().rows;
    let golden_names: Vec<String> = rows
        .iter()
        .flat_map(|r| {
            r.action_keys
                .iter()
                .chain(r.example_actions.iter())
                .chain(r.scheduling_actions.iter())
        })
        .map(|s| s.to_lowercase())
        .collect();
    for name in known_actions() {
        assert!(
            golden_names.iter().any(|g| g == name),
            "{name} is known in Rust but not in the golden file"
        );
    }
    // Scheduling actions listed in the golden file lift on a trusted site under the default scope, and no
    // other action in the file does.
    let trusted = Ctx {
        site_trusted: true,
        ..Ctx::default()
    };
    let scheduling: Vec<String> = rows
        .iter()
        .flat_map(|r| r.scheduling_actions.iter().map(|s| s.to_lowercase()))
        .collect();
    assert_eq!(scheduling.len(), 3);
    for n in &golden_names {
        let lifted = classify(n, &trusted) == Decision::Go
            && classify(n, &Ctx::default()) == Decision::AskUntilTrusted;
        assert_eq!(lifted, scheduling.contains(n), "{n}");
    }
}

#[test]
fn twenty_clean_approvals_earn_site_trust_one_mistake_takes_it() {
    let mut s = SiteTrust::new();
    for _ in 0..19 {
        s = site_trust_after(s, Outcome::ApprovedUnchanged, 20);
    }
    assert!(!s.trusted);
    s = site_trust_after(s, Outcome::ApprovedUnchanged, 20);
    assert!(s.trusted);
    assert!(!site_trust_after(s, Outcome::Edited, 20).trusted);
}

#[test]
fn any_change_resets_the_count_and_a_trusted_site_stays_trusted_on_clean_approvals() {
    for bad in [Outcome::Edited, Outcome::Rejected, Outcome::Mistake] {
        let mut s = SiteTrust::new();
        for _ in 0..19 {
            s = site_trust_after(s, Outcome::ApprovedUnchanged, 20);
        }
        s = site_trust_after(s, bad, 20);
        assert!(!s.trusted, "{bad:?}");
        assert_eq!(s.clean_approvals, 0, "{bad:?}");
        // Starting over: 19 more is still not enough.
        for _ in 0..19 {
            s = site_trust_after(s, Outcome::ApprovedUnchanged, 20);
        }
        assert!(!s.trusted, "{bad:?} after 19");
    }
    let mut t = SiteTrust::new();
    for _ in 0..25 {
        t = site_trust_after(t, Outcome::ApprovedUnchanged, 20);
    }
    assert!(t.trusted);
}

#[test]
fn a_mistake_on_a_trusted_site_takes_trust_back_even_when_the_threshold_changes() {
    let mut s = SiteTrust::new();
    for _ in 0..3 {
        s = site_trust_after(s, Outcome::ApprovedUnchanged, 3);
    }
    assert!(s.trusted);
    assert!(!site_trust_after(s, Outcome::Mistake, 1).trusted);
}

#[test]
fn a_zero_threshold_never_earns_trust_and_counts_do_not_overflow() {
    let mut s = SiteTrust::new();
    for _ in 0..5 {
        s = site_trust_after(s, Outcome::ApprovedUnchanged, 0);
    }
    assert!(!s.trusted);
    let near_max = SiteTrust {
        trusted: false,
        clean_approvals: u32::MAX,
        scope: Scope::SchedulingOnly,
    };
    let _ = site_trust_after(near_max, Outcome::ApprovedUnchanged, 20);
}

fn expected() -> Expected {
    Expected {
        page_id: "pg_111".into(),
        content_hash: "h1".into(),
        layout: "fp1".into(),
        slots: vec!["Mon".into(), "Wed".into(), "Fri".into()],
    }
}

fn observed_ok() -> Observed {
    Observed {
        page_id: "pg_111".into(),
        content_hash: "h1".into(),
        already_scheduled: vec![],
        layout: "fp1".into(),
    }
}

fn first_fail(o: &Observed) -> Option<&'static str> {
    first_failure(&checks(o, &expected()))
}

#[test]
fn checks_name_each_failure() {
    let ok = observed_ok();
    let all = checks(&ok, &expected());
    assert!(all.iter().all(|c| c.pass));
    assert_eq!(
        all.iter().map(|c| c.name).collect::<Vec<_>>(),
        ["page", "words_and_picture", "not_there_already", "layout"]
    );
    assert_eq!(first_fail(&ok), None);
    assert_eq!(
        first_fail(&Observed {
            page_id: "pg_222".into(),
            ..ok.clone()
        }),
        Some("page")
    );
    assert_eq!(
        first_fail(&Observed {
            content_hash: "h2".into(),
            ..ok.clone()
        }),
        Some("words_and_picture")
    );
    assert_eq!(
        first_fail(&Observed {
            already_scheduled: vec!["Mon".into()],
            ..ok.clone()
        }),
        Some("not_there_already")
    );
    assert_eq!(
        first_fail(&Observed {
            layout: "fp2".into(),
            ..ok
        }),
        Some("layout")
    );
}

#[test]
fn every_failing_check_is_reported_not_just_the_first() {
    let bad = Observed {
        page_id: "pg_222".into(),
        content_hash: "h2".into(),
        already_scheduled: vec!["Wed".into()],
        layout: "fp2".into(),
    };
    let all: [Check; 4] = checks(&bad, &expected());
    assert!(all.iter().all(|c| !c.pass));
    assert_eq!(first_failure(&all), Some("page"));
}

#[test]
fn other_days_already_scheduled_do_not_block_these_days() {
    let o = Observed {
        already_scheduled: vec!["Tue".into(), "Thu".into()],
        ..observed_ok()
    };
    assert_eq!(first_fail(&o), None);
}

fn with_slots(job: &[&str], page: &[&str]) -> Option<&'static str> {
    let exp = Expected {
        slots: job.iter().map(|s| s.to_string()).collect(),
        ..expected()
    };
    let obs = Observed {
        already_scheduled: page.iter().map(|s| s.to_string()).collect(),
        ..observed_ok()
    };
    first_failure(&checks(&obs, &exp))
}

#[test]
fn slots_match_whatever_the_spelling_or_case() {
    // The page says "mon", the job says "Mon": the same slot, so the job must ask.
    assert_eq!(with_slots(&["Mon"], &["mon"]), Some("not_there_already"));
    assert_eq!(
        with_slots(&["Mon"], &[" MONDAY "]),
        Some("not_there_already")
    );
    assert_eq!(
        with_slots(&["Monday 09:00"], &["mon 9:00"]),
        Some("not_there_already")
    );
    assert_eq!(
        with_slots(&["Mon, 15:00"], &["monday 15:00"]),
        Some("not_there_already")
    );
    // A day with no time on one side could be any time that day.
    assert_eq!(
        with_slots(&["Mon 09:00"], &["Mon"]),
        Some("not_there_already")
    );
    assert_eq!(
        with_slots(&["Mon"], &["Mon 09:00"]),
        Some("not_there_already")
    );
}

#[test]
fn different_slots_do_not_block() {
    assert_eq!(with_slots(&["Mon 09:00"], &["Mon 15:00"]), None);
    assert_eq!(with_slots(&["Mon 09:00"], &["Tue 09:00", "wed"]), None);
    assert_eq!(
        with_slots(&["Mon", "Wed", "Fri"], &["Tue", "Thu 10:00"]),
        None
    );
    assert_eq!(with_slots(&["Mon"], &[]), None);
}

#[test]
fn a_page_slot_that_cannot_be_read_counts_as_possibly_there_already() {
    for bad in [
        "14 Dec",
        "Mon 14 Dec",
        "tomorrow",
        "",
        "   ",
        "Mon 24:00",
        "Mon 9:5",
        "Mon 09:00 extra",
        "Monn",
        "2026-12-14T09:00",
    ] {
        assert_eq!(
            with_slots(&["Tue"], &[bad]),
            Some("not_there_already"),
            "{bad:?}"
        );
        // Even next to a readable slot that does not clash.
        assert_eq!(
            with_slots(&["Tue"], &["Mon", bad]),
            Some("not_there_already"),
            "{bad:?} with another"
        );
    }
}

#[test]
fn a_job_slot_that_cannot_be_read_asks_too() {
    assert_eq!(with_slots(&["next week"], &[]), Some("not_there_already"));
    assert_eq!(
        with_slots(&["Mon", "?"], &["Tue"]),
        Some("not_there_already")
    );
}

#[test]
fn slot_parse_reads_the_board_spellings() {
    let want = |s: &str| Slot::parse(s).unwrap_or_else(|| panic!("{s} should parse"));
    assert_eq!(want("Mon, 15:00"), want("monday 15:00"));
    assert_eq!(want("Wed 15:00").minute, Some(15 * 60));
    assert_eq!(want("fri").minute, None);
    assert_eq!(want("sun 0:00").minute, Some(0));
    assert_eq!(want("sat 23:59").minute, Some(23 * 60 + 59));
    assert_eq!(Slot::parse("Mon 9"), None);
    assert_eq!(Slot::parse("Mon 9:00 am"), None);
}

#[test]
fn empty_expected_values_never_pass() {
    // Fail closed: if we cannot say which page or words are right, nothing can match them.
    let blank = Expected {
        page_id: String::new(),
        content_hash: String::new(),
        layout: String::new(),
        slots: vec![],
    };
    let o = Observed {
        page_id: String::new(),
        content_hash: String::new(),
        already_scheduled: vec![],
        layout: String::new(),
    };
    let all = checks(&o, &blank);
    let failed: Vec<&str> = all.iter().filter(|c| !c.pass).map(|c| c.name).collect();
    // Nothing scheduled at all is trivially "not there already"; the other three cannot match nothing.
    assert_eq!(failed, ["page", "words_and_picture", "layout"], "{all:?}");
    // No slots named and something already there: cannot prove it is not a repeat.
    let some = Observed {
        already_scheduled: vec!["Mon".into()],
        ..observed_ok()
    };
    let exp = Expected {
        slots: vec![],
        ..expected()
    };
    assert_eq!(
        first_failure(&checks(&some, &exp)),
        Some("not_there_already")
    );
}

#[test]
fn gap_is_between_2_and_5_minutes_and_repeatable() {
    let mut seen = std::collections::HashSet::new();
    for i in 0..1000u128 {
        let g = gap_for(Uuid::from_u128(i), 2, 5).as_secs();
        assert!((120..=300).contains(&g), "{g}");
        assert_eq!(g, gap_for(Uuid::from_u128(i), 2, 5).as_secs());
        seen.insert(g);
    }
    assert!(
        seen.len() > 50,
        "the gap should vary between runs, saw {}",
        seen.len()
    );
}

#[test]
fn gap_handles_equal_and_swapped_bounds() {
    assert_eq!(gap_for(Uuid::from_u128(7), 3, 3), Duration::from_secs(180));
    let g = gap_for(Uuid::from_u128(7), 5, 2).as_secs();
    assert!((120..=300).contains(&g));
    assert_eq!(gap_for(Uuid::from_u128(7), 0, 0), Duration::ZERO);
}

fn at(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .expect("time")
        .with_timezone(&Utc)
}

fn g() -> Duration {
    Duration::from_secs(180)
}

fn win(start: u32, end: u32) -> Window {
    Window {
        start_minute: start,
        end_minute: end,
    }
}

#[test]
fn pace_refusals() {
    assert_eq!(
        pace(
            at("2026-12-10T05:59:00Z"),
            None,
            g(),
            win(480, 1080),
            0,
            Some(20),
            false
        ),
        Pace::Refuse(Refusal::OutsideHours)
    ); // 07:59
    assert_eq!(
        pace(
            at("2026-12-10T06:00:00Z"),
            None,
            g(),
            win(480, 1080),
            0,
            Some(20),
            false
        ),
        Pace::Allow
    );
    assert_eq!(
        pace(
            at("2026-12-10T08:00:00Z"),
            None,
            g(),
            win(480, 1080),
            20,
            Some(20),
            false
        ),
        Pace::Refuse(Refusal::HourlyLimit)
    );
    assert_eq!(
        pace(
            at("2026-12-10T08:00:00Z"),
            None,
            g(),
            win(480, 1080),
            999,
            None,
            false
        ),
        Pace::Allow
    ); // No limit
    assert_eq!(
        pace(
            at("2026-12-10T08:00:00Z"),
            None,
            g(),
            win(480, 1080),
            0,
            Some(20),
            true
        ),
        Pace::Refuse(Refusal::SiteBusy)
    );
}

#[test]
fn the_window_closes_at_18_00_johannesburg() {
    let w = win(480, 1080);
    assert_eq!(
        pace(at("2026-12-10T15:59:00Z"), None, g(), w, 0, None, false),
        Pace::Allow
    ); // 17:59
    assert_eq!(
        pace(at("2026-12-10T16:00:00Z"), None, g(), w, 0, None, false),
        Pace::Refuse(Refusal::OutsideHours)
    ); // 18:00
       // Late evening UTC is after midnight in Johannesburg: 22:30Z is 00:30 next day.
    assert_eq!(
        pace(at("2026-12-10T22:30:00Z"), None, g(), w, 0, None, false),
        Pace::Refuse(Refusal::OutsideHours)
    );
}

#[test]
fn a_bad_window_refuses() {
    let now = at("2026-12-10T08:00:00Z");
    for w in [win(600, 600), win(0, 1441), win(1500, 1600)] {
        assert_eq!(
            pace(now, None, g(), w, 0, None, false),
            Pace::Refuse(Refusal::OutsideHours),
            "{w:?}"
        );
    }
    assert_eq!(
        pace(now, None, g(), win(0, 1440), 0, None, false),
        Pace::Allow
    );
}

#[test]
fn the_gap_between_two_posts_makes_the_agent_wait() {
    let now = at("2026-12-10T08:00:00Z");
    let w = win(480, 1080);
    assert_eq!(
        pace(
            now,
            Some(at("2026-12-10T07:58:00Z")),
            g(),
            w,
            1,
            Some(20),
            false
        ),
        Pace::Wait { secs: 60 }
    );
    assert_eq!(
        pace(
            now,
            Some(at("2026-12-10T07:57:00Z")),
            g(),
            w,
            1,
            Some(20),
            false
        ),
        Pace::Allow
    );
    assert_eq!(
        pace(
            now,
            Some(at("2026-12-10T07:00:00Z")),
            g(),
            w,
            1,
            Some(20),
            false
        ),
        Pace::Allow
    );
    // Part seconds round up so the agent never goes early.
    assert_eq!(
        pace(
            at("2026-12-10T08:00:00.500Z"),
            Some(at("2026-12-10T07:58:00Z")),
            g(),
            w,
            1,
            Some(20),
            false
        ),
        Pace::Wait { secs: 60 }
    );
}

#[test]
fn a_last_post_in_the_future_still_waits() {
    let now = at("2026-12-10T08:00:00Z");
    assert_eq!(
        pace(
            now,
            Some(at("2026-12-10T08:05:00Z")),
            g(),
            win(480, 1080),
            0,
            None,
            false
        ),
        Pace::Wait { secs: 480 }
    );
}

#[test]
fn refusals_come_before_waits_and_hours_come_first() {
    let w = win(480, 1080);
    let recent = Some(at("2026-12-10T07:59:30Z"));
    let now = at("2026-12-10T08:00:00Z");
    assert_eq!(
        pace(now, recent, g(), w, 20, Some(20), false),
        Pace::Refuse(Refusal::HourlyLimit)
    );
    assert_eq!(
        pace(now, recent, g(), w, 0, Some(20), true),
        Pace::Refuse(Refusal::SiteBusy)
    );
    assert_eq!(
        pace(
            at("2026-12-10T05:00:00Z"),
            recent,
            g(),
            w,
            20,
            Some(20),
            true
        ),
        Pace::Refuse(Refusal::OutsideHours)
    );
    // A limit of zero never allows anything.
    assert_eq!(
        pace(now, None, g(), w, 0, Some(0), false),
        Pace::Refuse(Refusal::HourlyLimit)
    );
}
