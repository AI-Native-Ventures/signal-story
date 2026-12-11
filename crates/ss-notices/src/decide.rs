//! The one place that decides whether, and when, a notice may go.

use chrono::{DateTime, Duration, NaiveTime, Utc};

use crate::hours::{in_quiet_hours, local_date, next_quiet_end, tomorrow_at};
use crate::NoticeKind;

/// The tunable numbers behind [`decide`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoticeRules {
    /// Most notices one person gets in one Johannesburg day.
    pub max_per_day: u32,
    /// Quiet hours start (Johannesburg time).
    pub quiet_from: NaiveTime,
    /// Quiet hours end (Johannesburg time).
    pub quiet_to: NaiveTime,
    /// Minutes to wait after an unopened notice before sending the next.
    pub second_after_minutes: u32,
}

/// A time of day. Only called with the fixed literals below, which are valid;
/// the midnight fallback exists because a `const fn` cannot panic usefully and
/// production code must not unwrap. The test `default_rules_are_the_brief_values`
/// fails if a literal here is ever out of range, so a bad value cannot hide.
const fn hm(hour: u32, min: u32) -> NaiveTime {
    match NaiveTime::from_hms_opt(hour, min, 0) {
        Some(t) => t,
        None => NaiveTime::MIN,
    }
}

impl Default for NoticeRules {
    /// Two a day, quiet from 18:00 to 08:00, two hours between notices.
    fn default() -> Self {
        NoticeRules {
            max_per_day: 2,
            quiet_from: hm(18, 0),
            quiet_to: hm(8, 0),
            second_after_minutes: 120,
        }
    }
}

/// A notice that already went to this person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sent {
    /// What it was about. [`decide`] ignores [`NoticeKind::SignInCode`] entries
    /// when counting the daily cap and the gap between notices, so the caller
    /// may pass every recent send without filtering.
    pub kind: NoticeKind,
    /// When it was sent.
    pub at: DateTime<Utc>,
    /// When the person opened it, if they did.
    pub opened_at: Option<DateTime<Utc>>,
}

/// Everything [`decide`] looks at. Built by the caller, so this crate does no
/// I/O and never reads the clock.
#[derive(Debug, Clone, Copy)]
pub struct Ctx<'a> {
    /// The current instant.
    pub now: DateTime<Utc>,
    /// What the notice is about.
    pub kind: NoticeKind,
    /// The person agreed to notices.
    pub consent: bool,
    /// The number is on the stop list.
    pub on_stop_list: bool,
    /// Test mode is on: nothing real goes out.
    pub test_mode: bool,
    /// Meta approved the template for this kind.
    pub template_approved: bool,
    /// The person already saw this in the portal.
    pub already_seen: bool,
    /// Messages already sent to this person, in any order. Sign in code
    /// entries are ignored for the cap and the gap (see [`Sent::kind`]).
    pub sent_recently: &'a [Sent],
}

/// Why a notice is dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    /// The person has not agreed to notices.
    NoConsent,
    /// The number is on the stop list.
    StopList,
    /// Test mode is on.
    TestMode,
    /// Meta has not approved the template.
    TemplateNotApproved,
    /// The person already saw it.
    AlreadySeen,
    /// The daily cap is reached and the notice is not critical.
    DailyCap,
}

/// The answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    /// Send it now.
    SendNow,
    /// Do not send yet. Ask again at this instant.
    DeferUntil(DateTime<Utc>),
    /// Never send this one.
    Skip(SkipReason),
}

/// Why a notice was deferred. Returned with the answer by [`decide_with_why`], so a caller that
/// stores the reason never re-derives it from the same inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeferWhy {
    /// The daily cap is reached and this critical notice waits for the next morning.
    DailyCap,
    /// An earlier notice is unopened and younger than the gap.
    WaitingForEarlier,
    /// The time it may go falls inside quiet hours.
    QuietHours,
}

/// Decide whether a notice may go now, later, or never.
///
/// Order of the checks:
///
/// 1. A sign in code is exempt from the stop list, quiet hours, the daily cap
///    and consent (ruling R44). The reason: the person asked for that one code
///    on that number, and the request is the consent for an authentication
///    message. It is not exempt from test mode (Skip(TestMode), so no live
///    send; the caller shows the code in the test log) or from the approved
///    template check, and it is never "already seen".
/// 2. Every other kind is skipped, in this order, for the stop list, missing
///    consent, test mode, an unapproved template, or because the person
///    already saw it.
/// 3. At the daily cap (counted in Johannesburg days) a critical kind waits
///    for the next morning and any other kind is skipped.
/// 4. Otherwise the notice waits while an earlier unopened notice is younger
///    than `second_after_minutes`, and never goes inside quiet hours.
pub fn decide(rules: &NoticeRules, ctx: &Ctx) -> Decision {
    decide_with_why(rules, ctx).0
}

/// [`decide`], and for a deferral the reason that made it wait. The reason is `Some` exactly when
/// the decision is [`Decision::DeferUntil`].
pub fn decide_with_why(rules: &NoticeRules, ctx: &Ctx) -> (Decision, Option<DeferWhy>) {
    if ctx.kind == NoticeKind::SignInCode {
        // Exemptions: stop list, quiet hours, daily cap, consent (see above).
        if ctx.test_mode {
            return (Decision::Skip(SkipReason::TestMode), None);
        }
        if !ctx.template_approved {
            return (Decision::Skip(SkipReason::TemplateNotApproved), None);
        }
        return (Decision::SendNow, None);
    }

    // Codes never count toward the cap or the gap for real notices.
    let earlier = || {
        ctx.sent_recently
            .iter()
            .filter(|s| s.kind != NoticeKind::SignInCode)
    };

    if ctx.on_stop_list {
        return (Decision::Skip(SkipReason::StopList), None);
    }
    if !ctx.consent {
        return (Decision::Skip(SkipReason::NoConsent), None);
    }
    if ctx.test_mode {
        return (Decision::Skip(SkipReason::TestMode), None);
    }
    if !ctx.template_approved {
        return (Decision::Skip(SkipReason::TemplateNotApproved), None);
    }
    if ctx.already_seen {
        return (Decision::Skip(SkipReason::AlreadySeen), None);
    }

    let today = local_date(ctx.now);
    let sent_today = earlier().filter(|s| local_date(s.at) == today).count();
    if u32::try_from(sent_today).map_or(true, |n| n >= rules.max_per_day) {
        return if ctx.kind.is_critical() {
            (
                Decision::DeferUntil(tomorrow_at(ctx.now, rules.quiet_to)),
                Some(DeferWhy::DailyCap),
            )
        } else {
            (Decision::Skip(SkipReason::DailyCap), None)
        };
    }

    // Wait for the latest earlier notice that is still unopened and younger
    // than the gap.
    let gap = Duration::minutes(i64::from(rules.second_after_minutes));
    let mut earliest = ctx.now;
    for s in earlier().filter(|s| s.opened_at.is_none()) {
        let ready = s.at + gap;
        if ready > earliest {
            earliest = ready;
        }
    }

    let mut why = DeferWhy::WaitingForEarlier;
    if in_quiet_hours(earliest, rules.quiet_from, rules.quiet_to) {
        earliest = next_quiet_end(earliest, rules.quiet_to);
        why = DeferWhy::QuietHours;
    }

    if earliest <= ctx.now {
        (Decision::SendNow, None)
    } else {
        (Decision::DeferUntil(earliest), Some(why))
    }
}
