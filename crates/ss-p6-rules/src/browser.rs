//! Browser rules: what an agent may do in the browser, the four checks before anything is posted, site trust
//! and the pace of work on a site. Pure functions over plain values (P6-T17).
//!
//! The decision table is the golden file `ui-refs/fixtures/admin/browser-rules.golden.json`, which reads the
//! same as the Browser rules board. Everything here fails closed: an action nobody listed asks, a number that
//! makes no sense asks or refuses, and an empty "expected" value never matches.
//!
//! Money is integer cents. Times are UTC instants; the work window is read in Johannesburg time (UTC+2, no
//! daylight saving), as every day boundary in Signal Story is.

use chrono::{DateTime, Utc, Weekday};
use std::time::Duration;
use uuid::Uuid;

/// What the agent does with one kind of browser action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Goes ahead.
    Go,
    /// Goes ahead only up to the per-address cap and the prepaid balance (see [`buy_address`]).
    GoUpToCap,
    /// Asks the admin, until the site has earned trust (see [`site_trust_after`]).
    AskUntilTrusted,
    /// Asks the admin every time, trusted site or not.
    AskAlways,
    /// Never done by an agent: it stops and hands the tab to a person.
    HandOver,
}

impl Decision {
    /// Reads a decision from its golden table spelling (`go`, `go_up_to_cap`, `ask_until_trusted`,
    /// `ask_always`, `hand_over`). Anything else is `None`.
    pub fn parse(s: &str) -> Option<Decision> {
        match s {
            "go" => Some(Decision::Go),
            "go_up_to_cap" => Some(Decision::GoUpToCap),
            "ask_until_trusted" => Some(Decision::AskUntilTrusted),
            "ask_always" => Some(Decision::AskAlways),
            "hand_over" => Some(Decision::HandOver),
            _ => None,
        }
    }

    /// The golden table spelling of this decision.
    pub fn as_str(self) -> &'static str {
        match self {
            Decision::Go => "go",
            Decision::GoUpToCap => "go_up_to_cap",
            Decision::AskUntilTrusted => "ask_until_trusted",
            Decision::AskAlways => "ask_always",
            Decision::HandOver => "hand_over",
        }
    }
}

/// What trust on a site covers (the "Only for" choice on the Sites board).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Scope {
    /// Only scheduling posts stop asking. Answering a review and every other send or post still asks.
    #[default]
    SchedulingOnly,
    /// Everything in the "Send, post or schedule" row stops asking. Change settings and Delete still ask
    /// every time, and passwords, codes and payments are still handed over.
    Anything,
}

/// What is known about the site when an action is classified.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ctx {
    /// The site has earned trust (twenty clean approvals by default).
    pub site_trusted: bool,
    /// What that trust covers. Read only when `site_trusted` is true.
    pub scope: Scope,
}

struct TableRow {
    key: &'static str,
    decision: Decision,
    /// Action keys the broker and the jobs send. The row key is always the first.
    action_keys: &'static [&'static str],
    /// The board's example phrases, lower case.
    examples: &'static [&'static str],
    /// The actions in this row that a [`Scope::SchedulingOnly`] trust may lift (keys and board phrases, lower
    /// case). Empty for every row except the until-trusted one.
    scheduling: &'static [&'static str],
}

/// The golden table, in board order. `tests/browser.rs` reads the golden file and fails if a key, alias or
/// example phrase in it is missing here or decided differently.
const TABLE: [TableRow; 8] = [
    TableRow {
        key: "read_page",
        decision: Decision::Go,
        action_keys: &["read_page", "read_listing"],
        examples: &["a lead's facebook page", "a google listing"],
        scheduling: &[],
    },
    TableRow {
        key: "fill_without_send",
        decision: Decision::Go,
        action_keys: &["fill_without_send", "write_post_draft", "type_reply_draft"],
        examples: &["write a post", "type a reply"],
        scheduling: &[],
    },
    TableRow {
        key: "send_post_schedule",
        decision: Decision::AskUntilTrusted,
        action_keys: &["send_post_schedule", "schedule_post", "answer_review"],
        examples: &["schedule a week of posts", "answer a review"],
        scheduling: &[
            "send_post_schedule",
            "schedule_post",
            "schedule a week of posts",
        ],
    },
    TableRow {
        key: "change_settings",
        decision: Decision::AskAlways,
        action_keys: &[
            "change_settings",
            "change_opening_hours",
            "change_page_details",
        ],
        examples: &["opening hours on google", "page details"],
        scheduling: &[],
    },
    TableRow {
        key: "delete",
        decision: Decision::AskAlways,
        action_keys: &["delete", "remove_post", "remove_scheduled_post"],
        examples: &["remove a post", "remove a scheduled post"],
        scheduling: &[],
    },
    TableRow {
        key: "buy_address",
        decision: Decision::GoUpToCap,
        action_keys: &["buy_address", "buy_domain"],
        examples: &[
            "buy an address from the prepaid balance",
            "buy an address for up to r200",
        ],
        scheduling: &[],
    },
    TableRow {
        key: "pay_other",
        decision: Decision::HandOver,
        action_keys: &["pay_other", "enter_card", "new_subscription"],
        examples: &["a card form", "a new subscription"],
        scheduling: &[],
    },
    TableRow {
        key: "credential_or_code",
        decision: Decision::HandOver,
        action_keys: &["credential_or_code", "sign_in", "enter_code", "robot_check"],
        examples: &["sign in", "a code sent to your phone", "a robot check"],
        scheduling: &[],
    },
];

/// Every action name the table knows (row keys, action keys and board phrases, lower case). The golden file
/// must list each one; a test pins that in both directions.
pub fn known_actions() -> impl Iterator<Item = &'static str> {
    TABLE.iter().flat_map(|row| {
        std::iter::once(row.key)
            .chain(row.action_keys.iter().copied())
            .chain(row.examples.iter().copied())
            .chain(row.scheduling.iter().copied())
    })
}

/// The decision for one browser action, by its action key (or a board example phrase), read without regard
/// to case or outer spaces.
///
/// Job inputs should send keys, never text read from a page: a page string that equals a board phrase is
/// classified like that phrase (the golden table lists the phrases), and every other string asks.
///
/// An action nobody listed is [`Decision::AskAlways`], on a trusted site too: it never goes ahead on its own.
/// A trusted site lifts only the "until trusted" row, and only as far as its [`Scope`]: with
/// [`Scope::SchedulingOnly`] just scheduling goes ahead and answering a review still asks; with
/// [`Scope::Anything`] the whole row goes ahead. Changing settings and deleting still ask, buying an address
/// stays under the cap rule, and passwords, codes and payments are still handed over.
pub fn classify(action: &str, ctx: &Ctx) -> Decision {
    let name = action.trim().to_lowercase();
    let name = name.as_str();
    let found = TABLE.iter().find(|row| {
        row.key == name || row.action_keys.contains(&name) || row.examples.contains(&name)
    });
    match found {
        None => Decision::AskAlways,
        Some(row) if row.decision == Decision::AskUntilTrusted && ctx.site_trusted => {
            if ctx.scope == Scope::Anything || row.scheduling.contains(&name) {
                Decision::Go
            } else {
                Decision::AskUntilTrusted
            }
        }
        Some(row) => row.decision,
    }
}

/// The answer for buying a website address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressBuy {
    /// Within the per-address cap and covered by the prepaid balance.
    Go,
    /// Over the cap, over the balance, or the amounts make no sense: ask an admin.
    Ask,
}

/// Buying a website address: goes ahead only when the price is within the cap (inclusive, per address) and
/// the prepaid balance covers it. All amounts are integer cents. A price of zero or less, or a negative cap or
/// balance, asks.
pub fn buy_address(price_cents: i64, cap_cents: i64, balance_cents: i64) -> AddressBuy {
    if price_cents <= 0 || cap_cents < 0 || balance_cents < 0 {
        return AddressBuy::Ask;
    }
    if price_cents <= cap_cents && price_cents <= balance_cents {
        AddressBuy::Go
    } else {
        AddressBuy::Ask
    }
}

/// How an admin answered one thing the agent asked on a site.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Approved exactly as the agent asked.
    ApprovedUnchanged,
    /// Approved after the admin changed it.
    Edited,
    /// Turned down or skipped.
    Rejected,
    /// Something went wrong afterwards (a wrong page, a wrong post, a stop reply).
    Mistake,
}

/// Where a site stands on trust.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SiteTrust {
    /// The agent no longer asks for the "until trusted" row on this site.
    pub trusted: bool,
    /// Approvals in a row with no change.
    pub clean_approvals: u32,
    /// What the trust covers once earned. The admin's choice: it is never changed by an answer.
    pub scope: Scope,
}

impl SiteTrust {
    /// A new site: not trusted, nothing counted.
    pub fn new() -> SiteTrust {
        SiteTrust {
            trusted: false,
            clean_approvals: 0,
            scope: Scope::SchedulingOnly,
        }
    }

    /// The same, with the admin's choice of what trust covers.
    pub fn with_scope(scope: Scope) -> SiteTrust {
        SiteTrust {
            scope,
            ..SiteTrust::new()
        }
    }

    /// The context to classify an action on this site.
    pub fn ctx(&self) -> Ctx {
        Ctx {
            site_trusted: self.trusted,
            scope: self.scope,
        }
    }
}

impl Default for SiteTrust {
    fn default() -> Self {
        SiteTrust::new()
    }
}

/// The trust state after one more answer. `earn_n` clean approvals in a row earn trust; anything else (an edit,
/// a rejection, a mistake) takes trust back and starts the count again, and the scope is kept. `earn_n` of zero
/// never earns trust.
///
/// Taking trust back is always on. The Sites board draws "One mistake takes it back" as a switch, but this rule
/// has no way to turn it off, so a stored switch would have no effect.
///
/// A rejection resets trust like an edit. That is stricter than the board needs (a rejection is neither an
/// approval nor a mistake) and fails closed.
pub fn site_trust_after(state: SiteTrust, outcome: Outcome, earn_n: u32) -> SiteTrust {
    match outcome {
        Outcome::ApprovedUnchanged => {
            let clean_approvals = state.clean_approvals.saturating_add(1);
            SiteTrust {
                trusted: state.trusted || (earn_n > 0 && clean_approvals >= earn_n),
                clean_approvals,
                scope: state.scope,
            }
        }
        Outcome::Edited | Outcome::Rejected | Outcome::Mistake => {
            SiteTrust::with_scope(state.scope)
        }
    }
}

/// What the agent sees in the browser right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Observed {
    /// The page number it is on.
    pub page_id: String,
    /// A hash of the words and picture it is about to post.
    pub content_hash: String,
    /// The slots already scheduled on the page, as the broker read them (see [`Slot::parse`]).
    pub already_scheduled: Vec<String>,
    /// A fingerprint of the page layout.
    pub layout: String,
}

/// What the approved job says it should be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expected {
    /// The client's page number.
    pub page_id: String,
    /// The hash of the words and picture the client approved.
    pub content_hash: String,
    /// The layout fingerprint from the last good run.
    pub layout: String,
    /// The slots this job is about to schedule (see [`Slot::parse`]).
    pub slots: Vec<String>,
}

/// One scheduled slot on a page: a weekday and, when it is known, the minute after midnight (Johannesburg).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// The weekday.
    pub weekday: Weekday,
    /// Minutes after midnight, 0 to 1439, or `None` when only the day is known.
    pub minute: Option<u32>,
}

impl Slot {
    /// Reads a slot from the spellings the boards and jobs use: a weekday name or short name, then an
    /// optional 24 hour time, in any case, split by spaces or commas. `Mon`, `monday`, `Monday 09:00`,
    /// `mon 9:00` and `Mon, 15:00` all parse. Anything else (a date, extra words, `24:00`, `9:5`) is `None`.
    pub fn parse(s: &str) -> Option<Slot> {
        let lower = s.trim().to_lowercase();
        let mut parts = lower
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|p| !p.is_empty());
        let weekday = match parts.next()? {
            "mon" | "monday" => Weekday::Mon,
            "tue" | "tues" | "tuesday" => Weekday::Tue,
            "wed" | "weds" | "wednesday" => Weekday::Wed,
            "thu" | "thur" | "thurs" | "thursday" => Weekday::Thu,
            "fri" | "friday" => Weekday::Fri,
            "sat" | "saturday" => Weekday::Sat,
            "sun" | "sunday" => Weekday::Sun,
            _ => return None,
        };
        let minute = match parts.next() {
            None => None,
            Some(time) => Some(parse_time(time)?),
        };
        if parts.next().is_some() {
            return None;
        }
        Some(Slot { weekday, minute })
    }

    /// Whether two slots can be the same post: the same weekday, and the same minute unless one side does
    /// not say a time (a day with no time could be any time that day).
    pub fn overlaps(&self, other: &Slot) -> bool {
        self.weekday == other.weekday
            && match (self.minute, other.minute) {
                (Some(a), Some(b)) => a == b,
                _ => true,
            }
    }
}

fn parse_time(s: &str) -> Option<u32> {
    let (h, m) = s.split_once(':')?;
    let digits = |x: &str| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit());
    if !digits(h) || !digits(m) || h.len() > 2 || m.len() != 2 {
        return None;
    }
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// One of the four checks before anything is posted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Check {
    /// `page`, `words_and_picture`, `not_there_already` or `layout`.
    pub name: &'static str,
    /// The check passed.
    pub pass: bool,
}

fn same(observed: &str, expected: &str) -> bool {
    !expected.is_empty() && observed == expected
}

fn not_there_already(on_page: &[String], job: &[String]) -> bool {
    if job.is_empty() {
        return on_page.is_empty();
    }
    let Some(job_slots) = job
        .iter()
        .map(|s| Slot::parse(s))
        .collect::<Option<Vec<Slot>>>()
    else {
        return false;
    };
    let Some(page_slots) = on_page
        .iter()
        .map(|s| Slot::parse(s))
        .collect::<Option<Vec<Slot>>>()
    else {
        return false;
    };
    !page_slots
        .iter()
        .any(|p| job_slots.iter().any(|j| p.overlaps(j)))
}

/// The four checks, always in this order: page, words and picture, not there already, layout. Every check is
/// worked out, so the admin sees all that failed. An empty expected value never matches.
///
/// "Not there already" compares typed [`Slot`]s, not strings, so `mon` and `Mon`, or `Monday 09:00` and
/// `mon 9:00`, are the same slot. A slot on the page that cannot be read counts as possibly there already, and
/// so does one of the job's own slots that cannot be read: the check fails and the job asks. Nothing counts as
/// already scheduled when nothing is scheduled; when the job names no slots, any scheduled slot fails the check
/// because a repeat cannot be ruled out.
pub fn checks(observed: &Observed, expected: &Expected) -> [Check; 4] {
    let not_there = not_there_already(&observed.already_scheduled, &expected.slots);
    [
        Check {
            name: "page",
            pass: same(&observed.page_id, &expected.page_id),
        },
        Check {
            name: "words_and_picture",
            pass: same(&observed.content_hash, &expected.content_hash),
        },
        Check {
            name: "not_there_already",
            pass: not_there,
        },
        Check {
            name: "layout",
            pass: same(&observed.layout, &expected.layout),
        },
    ]
}

/// The name of the first check that failed, in check order, or `None` when all passed.
pub fn first_failure(all: &[Check]) -> Option<&'static str> {
    all.iter().find(|c| !c.pass).map(|c| c.name)
}

fn mix(mut x: u64) -> u64 {
    // splitmix64 finaliser: spreads close ids over the whole range.
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// The gap between two posts on one run: a whole number of seconds between `min_minutes` and `max_minutes`
/// (both inclusive), the same for the same run id every time. Bounds given the wrong way round are swapped.
pub fn gap_for(run_id: Uuid, min_minutes: u32, max_minutes: u32) -> Duration {
    let (lo, hi) = if min_minutes <= max_minutes {
        (min_minutes, max_minutes)
    } else {
        (max_minutes, min_minutes)
    };
    let lo_secs = u64::from(lo) * 60;
    let span = (u64::from(hi) - u64::from(lo)) * 60 + 1;
    let bits = run_id.as_u128();
    let h = mix(mix(bits as u64) ^ (bits >> 64) as u64);
    Duration::from_secs(lo_secs + h % span)
}

/// The hours the agent may work in the browser, as minutes after midnight in Johannesburg time. The start is
/// inclusive and the end exclusive: `480..1080` is 08:00 up to, not including, 18:00. A window that wraps past
/// midnight (start after end) is allowed. An empty window or a minute past 1440 refuses all work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    /// First minute of work.
    pub start_minute: u32,
    /// First minute with no work.
    pub end_minute: u32,
}

/// Why the agent may not go now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Outside the work hours.
    OutsideHours,
    /// The site's hourly limit is used up.
    HourlyLimit,
    /// Another job is working on the site.
    SiteBusy,
}

/// Whether the agent may act now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pace {
    /// Go.
    Allow,
    /// Wait this many whole seconds (rounded up) for the gap since the last post, then ask again.
    Wait {
        /// Seconds to wait.
        secs: u64,
    },
    /// Not now.
    Refuse(Refusal),
}

const JOHANNESBURG_OFFSET_SECS: i64 = 2 * 3600;

fn in_window(now: DateTime<Utc>, w: Window) -> bool {
    if w.start_minute > 1440 || w.end_minute > 1440 || w.start_minute == w.end_minute {
        return false;
    }
    let local = now.timestamp() + JOHANNESBURG_OFFSET_SECS;
    let minute = (local.rem_euclid(86_400) / 60) as u32;
    if w.start_minute < w.end_minute {
        minute >= w.start_minute && minute < w.end_minute
    } else {
        minute >= w.start_minute || minute < w.end_minute
    }
}

/// Whether the agent may act on a site now. Checked in this order: work hours, hourly limit (`None` is no
/// limit, `Some(0)` allows nothing), a job already on the site, then the gap since the last post.
/// The wait is whole seconds rounded up, and saturates at `u64::MAX` for a gap beyond any real setting (the
/// plan caps the gap at 120 minutes).
pub fn pace(
    now: DateTime<Utc>,
    last_post_at: Option<DateTime<Utc>>,
    gap: Duration,
    window: Window,
    hour_count: u32,
    hourly_limit: Option<u32>,
    site_busy: bool,
) -> Pace {
    if !in_window(now, window) {
        return Pace::Refuse(Refusal::OutsideHours);
    }
    if hourly_limit.is_some_and(|limit| hour_count >= limit) {
        return Pace::Refuse(Refusal::HourlyLimit);
    }
    if site_busy {
        return Pace::Refuse(Refusal::SiteBusy);
    }
    if let Some(last) = last_post_at {
        let ready_us = i128::from(last.timestamp_micros()) + gap.as_micros() as i128;
        let remaining_us = ready_us - i128::from(now.timestamp_micros());
        if remaining_us > 0 {
            let secs = (remaining_us + 999_999) / 1_000_000;
            return Pace::Wait {
                secs: u64::try_from(secs).unwrap_or(u64::MAX),
            };
        }
    }
    Pace::Allow
}
