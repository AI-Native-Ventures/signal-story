//! Earnings and statements over the facts port.
//!
//! This file holds the one join of the pure engines that every figure of this phase comes from: the
//! commission engine (`stream_lines`), absence (`reduce`), cover days (`business_pay`) and the live
//! credits and assignments in the database, over the billing facts of the facts port. The My
//! clients list, the Earnings card, the statements and the payout draft all read [`compute_full`]
//! (a month already approved is read back from the run's stored lines instead), so they cannot
//! disagree.
//!
//! The pure part ([`compute_full`]) takes everything it needs as plain data ([`Inputs`]), so it is
//! proved without a database. The loaders read the inputs in a fixed number of grouped statements
//! whatever the number of clients.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use buzz_core::ss::settings as registry;
use buzz_core::ss_entrepreneurs::absence::{
    self, absent_days_in_month, Event, Kind as AbsenceKind, LeaveRule, Window,
};
use buzz_core::ss_entrepreneurs::commission::{
    stream_lines, BaseRule, BusinessMonth, Credit, PaidRule, Rules, Step, StreamKind,
    SupportPeriod, UpgradeRule,
};
use buzz_core::ss_entrepreneurs::cover::{self, CoveredBy, Evidence};
use buzz_db::ss_entrepreneurs::clients as store;
use buzz_db::ss_entrepreneurs::rows::{AbsenceEventRow, CoverDayRow};
use chrono::{DateTime, Datelike, Duration, NaiveDate, TimeZone, Utc};
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use super::auth::CurrentEntrepreneur;
use super::clients::OPEN_TO;
use super::jobs::Job;
use super::ports::{BusinessBilling, FactsSource, PortError};
use super::EntrepreneurState;
use crate::ss::session::error_response;

/// The HTTP routes of this module: earnings and statements of the signed-in person.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new()
        .route("/api/ss/team/earnings", get(earnings))
        .route("/api/ss/team/earnings/clients", get(earnings_clients))
        .route("/api/ss/team/statements", get(statements))
        .route("/api/ss/team/statements/{month}", get(statement))
}

/// The scheduled jobs of this module (none).
pub fn jobs() -> Vec<Job> {
    Vec::new()
}

// ---- dates ----------------------------------------------------------------------------------

/// The Johannesburg calendar day of an instant (Africa/Johannesburg is UTC+2 all year).
pub(crate) fn johannesburg_day(at: DateTime<Utc>) -> NaiveDate {
    ss_billing::johannesburg_date(at)
}

/// The instant a Johannesburg day starts (midnight, UTC+2 all year).
pub(crate) fn day_start(day: NaiveDate) -> DateTime<Utc> {
    let midnight = day.and_hms_opt(0, 0, 0).unwrap_or_default();
    Utc.from_utc_datetime(&midnight) - Duration::hours(2)
}

/// The first day of the Johannesburg month holding `at`.
pub(crate) fn month_of(at: DateTime<Utc>) -> NaiveDate {
    let day = johannesburg_day(at);
    day.with_day(1).unwrap_or(day)
}

/// The first day of the month after the one starting on `month_start`.
pub(crate) fn next_month(month_start: NaiveDate) -> NaiveDate {
    let (year, month) = (month_start.year(), month_start.month());
    let (y, m) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    NaiveDate::from_ymd_opt(y, m, 1).unwrap_or(month_start)
}

// ---- settings -------------------------------------------------------------------------------

/// The settings the engines read, loaded in one statement.
#[derive(Debug, Clone)]
pub(crate) struct Cfg {
    /// The commission engine's rules.
    pub rules: Rules,
    /// `entrepreneurs.leave_commission`.
    pub leave_rule: LeaveRule,
    /// `entrepreneurs.cover_pays` is `support_only`: cover earns the support part only.
    pub cover_support_only: bool,
    /// `entrepreneurs.cover_paid_when` is `work_days`: cover counts on the cover person's work days.
    pub cover_work_days_only: bool,
    /// `support.max_clients`.
    pub max_clients: i64,
    /// `support.answer_within_hours` (Phase 3).
    pub answer_hours: i64,
    /// `payouts.day`: 0 is the last day of the month.
    pub pay_day: u32,
    /// `billing.cycle_day` (Phase 3).
    pub cycle_day: u32,
}

/// The keys [`Cfg`] reads.
pub(crate) const CFG_KEYS: [&str; 15] = [
    "commission.step_bps.brought_in",
    "commission.step_bps.got_yes",
    "commission.step_bps.got_payment",
    "support.pay_cents",
    "billing.month_days",
    "commission.upgrades",
    "commission.paid",
    "commission.base",
    "entrepreneurs.leave_commission",
    "entrepreneurs.cover_pays",
    "entrepreneurs.cover_paid_when",
    "support.max_clients",
    "support.answer_within_hours",
    "payouts.day",
    "billing.cycle_day",
];

impl Cfg {
    /// Read every setting in one statement; a key with no stored row takes its default.
    pub(crate) async fn load(conn: &mut PgConnection) -> Result<Cfg, sqlx::Error> {
        let keys: Vec<String> = CFG_KEYS.iter().map(|k| (*k).to_owned()).collect();
        let stored: HashMap<String, Value> =
            buzz_db::ss_p6::rules_settings::latest_many(conn, &keys)
                .await?
                .into_iter()
                .map(|(key, _, value)| (key, value))
                .collect();
        let value = |key: &str| -> Value {
            stored
                .get(key)
                .cloned()
                .or_else(|| registry::def(key).map(|d| d.default.clone()))
                .unwrap_or(Value::Null)
        };
        let int = |key: &str| value(key).as_i64().unwrap_or(0);
        let text = |key: &str| value(key).as_str().unwrap_or_default().to_owned();
        let bps = |key: &str| u32::try_from(int(key)).unwrap_or(0);
        let rules = Rules {
            step_bps: [
                bps("commission.step_bps.brought_in"),
                bps("commission.step_bps.got_yes"),
                bps("commission.step_bps.got_payment"),
            ],
            support_cents: int("support.pay_cents"),
            month_days: u32::try_from(int("billing.month_days"))
                .unwrap_or(30)
                .max(1),
            upgrades: if text("commission.upgrades") == "never" {
                UpgradeRule::Never
            } else {
                UpgradeRule::WithSupport
            },
            paid: if text("commission.paid") == "first_month_only" {
                PaidRule::FirstMonthOnly
            } else {
                PaidRule::EveryMonth
            },
            base: if text("commission.base") == "plan_only" {
                BaseRule::PlanOnly
            } else {
                BaseRule::Joined
            },
        };
        Ok(Cfg {
            rules,
            leave_rule: if text("entrepreneurs.leave_commission") == "carries_on" {
                LeaveRule::CarriesOn
            } else {
                LeaveRule::Stops
            },
            cover_support_only: text("entrepreneurs.cover_pays") == "support_only",
            cover_work_days_only: text("entrepreneurs.cover_paid_when") != "every_day",
            max_clients: int("support.max_clients"),
            answer_hours: int("support.answer_within_hours"),
            pay_day: u32::try_from(int("payouts.day")).unwrap_or(0),
            cycle_day: u32::try_from(int("billing.cycle_day")).unwrap_or(25).max(1),
        })
    }
}

// ---- the join -------------------------------------------------------------------------------

/// Why a month could not be worked out.
#[derive(Debug, thiserror::Error)]
pub enum EarningsError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// The facts port failed.
    #[error("billing facts: {0}")]
    Port(#[from] PortError),
}

/// What kind of money a line is. The order is the order of a statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LineKind {
    /// Step commission.
    Commission,
    /// Flat support pay.
    Support,
    /// Pay for covering an absent colleague.
    Cover,
}

impl LineKind {
    /// The text stored in `ss_payout_lines.kind`.
    pub fn as_str(self) -> &'static str {
        match self {
            LineKind::Commission => "commission",
            LineKind::Support => "support",
            LineKind::Cover => "cover",
        }
    }
}

/// One line of one person's month: an amount from one client with its working.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Commission, support or cover.
    pub kind: LineKind,
    /// The client.
    pub business_id: Uuid,
    /// The amount after absence, in cents.
    pub cents: i64,
    /// The working, printed on a statement.
    pub basis: Value,
}

/// Everything [`compute`] needs, as plain data.
#[derive(Debug, Clone)]
pub(crate) struct Inputs {
    /// The settings.
    pub cfg: Cfg,
    /// The first day of the Johannesburg month.
    pub month_start: NaiveDate,
    /// Billing facts of the clients in play.
    pub billing: Vec<BusinessBilling>,
    /// Live credits held by people.
    pub credits: Vec<store::HeldCredit>,
    /// Primary assignments (people, not Success) of those clients, history included.
    pub primaries: Vec<store::AssignmentRow>,
    /// Absence events of the people in play.
    pub absence: Vec<AbsenceEventRow>,
    /// Live cover days of the clients in play, in the month.
    pub cover: Vec<CoverDayRow>,
    /// Work days (1 Monday to 7 Sunday) of the people who cover.
    pub work_days: HashMap<Uuid, Vec<i16>>,
}

fn step_of(text: &str) -> Option<Step> {
    match text {
        "brought_in" => Some(Step::BroughtIn),
        "got_yes" => Some(Step::GotYes),
        "got_payment" => Some(Step::GotPayment),
        _ => None,
    }
}

/// The event an absence row is. Within one day the order they were recorded in is kept.
fn event_of(row: &AbsenceEventRow) -> Option<Event> {
    let kind = match row.kind.as_str() {
        "break_start" => AbsenceKind::BreakStart {
            until: row.until.unwrap_or(NaiveDate::MAX),
        },
        "pause_start" => AbsenceKind::PauseStart,
        "resume" => AbsenceKind::Resume,
        "left" => AbsenceKind::Left,
        _ => return None,
    };
    let at = if johannesburg_day(row.created_at) == row.at {
        row.created_at
    } else {
        day_start(row.at)
    };
    Some(Event { at, kind })
}

/// The Johannesburg dates of a person's cover (noon of the day, so no zone edge moves it).
fn cover_instant(day: NaiveDate) -> DateTime<Utc> {
    day_start(day) + Duration::hours(12)
}

/// The primary supporter of a client in the month and the periods a person supported it.
fn supporter_and_periods(
    primaries: &[&store::AssignmentRow],
    month_start: NaiveDate,
) -> (Option<Uuid>, Vec<SupportPeriod>) {
    let from = day_start(month_start);
    let to = day_start(next_month(month_start));
    let supporter = primaries
        .iter()
        .filter(|row| row.from_at < to && row.to_at.is_none_or(|end| end > from))
        .max_by_key(|row| row.from_at)
        .and_then(|row| row.entrepreneur_id);
    let periods = primaries
        .iter()
        .map(|row| SupportPeriod {
            started_on: johannesburg_day(row.from_at),
            ended_on: row.to_at.map(johannesburg_day),
        })
        .collect();
    (supporter, periods)
}

/// What [`compute_full`] works out.
#[derive(Debug, Clone, Default)]
pub(crate) struct Computed {
    /// Every person's lines, in statement order.
    pub lines: BTreeMap<Uuid, Vec<Line>>,
    /// What each person would earn in full over the month on each client, before absence: the
    /// base of a cover day. Keyed by (client, person).
    pub full_monthly: HashMap<(Uuid, Uuid), i64>,
}

/// The first day back of the absence of `person` that holds `day` (`None` when they are not
/// absent that day, or the absence has no end yet).
pub(crate) fn absence_ends(inputs: &Inputs, person: Uuid, day: NaiveDate) -> Option<NaiveDate> {
    let events: Vec<Event> = inputs
        .absence
        .iter()
        .filter(|row| row.entrepreneur_id == person)
        .filter_map(event_of)
        .collect();
    absence::windows(&events, inputs.cfg.leave_rule)
        .into_iter()
        .find(|window| window.contains(day))
        .map(|window| window.end)
        .filter(|end| *end != NaiveDate::MAX)
}

/// Every person's lines for the month, from `inputs`, with the by-product cover pay needs. With
/// `only`, just that person's lines (the other people's streams are still worked out, because
/// cover pay depends on them).
pub(crate) fn compute_full(inputs: &Inputs, only: Option<Uuid>) -> Computed {
    let cfg = &inputs.cfg;
    let month_days = cfg.rules.month_days;
    let month_start = inputs.month_start;

    let mut events: HashMap<Uuid, Vec<Event>> = HashMap::new();
    for row in &inputs.absence {
        if let Some(event) = event_of(row) {
            events.entry(row.entrepreneur_id).or_default().push(event);
        }
    }
    let mut windows: HashMap<Uuid, Vec<Window>> = HashMap::new();
    let mut windows_of = |person: Uuid| -> Vec<Window> {
        windows
            .entry(person)
            .or_insert_with(|| {
                absence::windows(
                    events.get(&person).map_or(&[][..], Vec::as_slice),
                    cfg.leave_rule,
                )
            })
            .clone()
    };

    let mut credits_by_business: HashMap<Uuid, Vec<Credit>> = HashMap::new();
    for held in &inputs.credits {
        if let Some(step) = step_of(&held.step) {
            credits_by_business
                .entry(held.business_id)
                .or_default()
                .push(Credit {
                    entrepreneur_id: held.entrepreneur_id,
                    step,
                });
        }
    }
    let mut primaries_by_business: HashMap<Uuid, Vec<&store::AssignmentRow>> = HashMap::new();
    for row in &inputs.primaries {
        primaries_by_business
            .entry(row.business_id)
            .or_default()
            .push(row);
    }

    let mut out: BTreeMap<Uuid, Vec<Line>> = BTreeMap::new();
    // What the person would have earned in full on one client: the base of a cover day.
    let mut full_monthly: HashMap<(Uuid, Uuid), i64> = HashMap::new();

    for billing in &inputs.billing {
        let empty: Vec<&store::AssignmentRow> = Vec::new();
        let primaries = primaries_by_business
            .get(&billing.business_id)
            .unwrap_or(&empty);
        let (supporter, support_periods) = supporter_and_periods(primaries, month_start);
        let month = BusinessMonth {
            business_id: billing.business_id,
            month_start,
            payments_in_month: billing.payments_in_month.clone(),
            items: billing.items.clone(),
            joined_on: billing.joined_on,
            support_periods,
            credits: credits_by_business
                .get(&billing.business_id)
                .cloned()
                .unwrap_or_default(),
            supporter,
        };
        for stream in stream_lines(&cfg.rules, &month) {
            let person = stream.entrepreneur_id;
            let absent = absent_days_in_month(&windows_of(person), month_start).min(month_days);
            let cents = absence::reduce(stream.monthly_cents, absent, month_days);
            let counts_for_cover = match stream.kind {
                StreamKind::Support => true,
                StreamKind::Commission => !cfg.cover_support_only,
            };
            if counts_for_cover {
                *full_monthly
                    .entry((billing.business_id, person))
                    .or_insert(0) += stream.monthly_cents;
            }
            if cents == 0 || only.is_some_and(|who| who != person) {
                continue;
            }
            let kind = match stream.kind {
                StreamKind::Commission => LineKind::Commission,
                StreamKind::Support => LineKind::Support,
            };
            out.entry(person).or_default().push(Line {
                kind,
                business_id: billing.business_id,
                cents,
                basis: json!({
                    "bps": stream.basis.bps,
                    "baseCents": stream.basis.base_cents,
                    "steps": stream.basis.steps.iter().map(|s| match s {
                        Step::BroughtIn => "brought_in",
                        Step::GotYes => "got_yes",
                        Step::GotPayment => "got_payment",
                    }).collect::<Vec<_>>(),
                    "monthlyCents": stream.monthly_cents,
                    "absentDays": absent,
                    "monthDays": month_days,
                }),
            });
        }
    }

    // Cover: one group per (client, person covered). The cap of cover days is per group.
    let mut groups: BTreeMap<(Uuid, Uuid), Vec<&CoverDayRow>> = BTreeMap::new();
    for row in &inputs.cover {
        groups
            .entry((row.business_id, row.covers_for_entrepreneur_id))
            .or_default()
            .push(row);
    }
    for ((business, absent_person), rows) in groups {
        let Some(&absent_monthly) = full_monthly.get(&(business, absent_person)) else {
            continue;
        };
        let evidence: Vec<Evidence> = rows
            .iter()
            .filter(|row| {
                if !cfg.cover_work_days_only {
                    return true;
                }
                let worked = inputs
                    .work_days
                    .get(&row.cover_entrepreneur_id)
                    .map_or(&[][..], Vec::as_slice);
                // A person who has not said which days they work is not held to any.
                worked.is_empty()
                    || worked.contains(
                        &i16::try_from(row.day.weekday().number_from_monday()).unwrap_or(0),
                    )
            })
            .map(|row| Evidence {
                who: row.cover_entrepreneur_id,
                business,
                at: cover_instant(row.day),
            })
            .collect();
        let days = cover::days_in_month(
            &evidence,
            &windows_of(absent_person),
            month_start,
            month_days,
        );
        let Ok(paid) = cover::business_pay(absent_monthly, CoveredBy::Another, month_days, &days)
        else {
            continue;
        };
        for (who, cents) in paid {
            if cents == 0 || only.is_some_and(|person| person != who) {
                continue;
            }
            let dates: Vec<NaiveDate> = days
                .iter()
                .filter(|day| day.who == who)
                .map(|day| day.day)
                .collect();
            out.entry(who).or_default().push(Line {
                kind: LineKind::Cover,
                business_id: business,
                cents,
                basis: json!({
                    "coversFor": absent_person,
                    "days": dates,
                    "perDayCents": cover::pay(absent_monthly, CoveredBy::Another, month_days),
                    "absentMonthlyCents": absent_monthly,
                }),
            });
        }
    }

    for lines in out.values_mut() {
        lines.sort_by_key(|a| (a.kind, a.business_id));
    }
    Computed {
        lines: out,
        full_monthly,
    }
}

// ---- loading --------------------------------------------------------------------------------

/// The inputs for a set of clients: everything except the billing facts, which the caller has.
async fn load_around(
    conn: &mut PgConnection,
    cfg: Cfg,
    month_start: NaiveDate,
    billing: Vec<BusinessBilling>,
) -> Result<Inputs, sqlx::Error> {
    let ids: Vec<Uuid> = billing.iter().map(|b| b.business_id).collect();
    let credits = store::live_credits_on(conn, &ids).await?;
    let primaries = store::primary_history_on(conn, &ids).await?;
    let cover = store::live_cover_days_on(conn, &ids, month_start, next_month(month_start)).await?;
    let mut people: BTreeSet<Uuid> = BTreeSet::new();
    people.extend(credits.iter().map(|c| c.entrepreneur_id));
    people.extend(primaries.iter().filter_map(|p| p.entrepreneur_id));
    people.extend(cover.iter().map(|c| c.cover_entrepreneur_id));
    people.extend(cover.iter().map(|c| c.covers_for_entrepreneur_id));
    let people: Vec<Uuid> = people.into_iter().collect();
    let absence = store::absence_events_of(conn, &people).await?;
    let coverers: Vec<Uuid> = cover
        .iter()
        .map(|c| c.cover_entrepreneur_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let work_days = store::work_days_of(conn, &coverers)
        .await?
        .into_iter()
        .collect();
    Ok(Inputs {
        cfg,
        month_start,
        billing,
        credits,
        primaries,
        absence,
        cover,
        work_days,
    })
}

/// The clients one person earns from in the month: where they hold a credit, supported it or
/// covered it.
pub(crate) async fn businesses_of_person(
    conn: &mut PgConnection,
    person: Uuid,
    month_start: NaiveDate,
) -> Result<Vec<Uuid>, sqlx::Error> {
    let mut ids: BTreeSet<Uuid> = BTreeSet::new();
    ids.extend(
        store::live_credits_of_person(conn, person)
            .await?
            .into_iter()
            .map(|c| c.business_id),
    );
    ids.extend(
        store::primary_assignments_of_person_between(
            conn,
            person,
            day_start(month_start),
            day_start(next_month(month_start)),
        )
        .await?
        .into_iter()
        .map(|a| a.business_id),
    );
    ids.extend(
        store::live_cover_days_of_cover(conn, person, month_start, next_month(month_start))
            .await?
            .into_iter()
            .map(|c| c.business_id),
    );
    Ok(ids.into_iter().collect())
}

/// The inputs for one person's month over exactly the clients in `businesses`.
pub(crate) async fn load_for_businesses(
    conn: &mut PgConnection,
    facts: &dyn FactsSource,
    cfg: Cfg,
    month_start: NaiveDate,
    businesses: &[Uuid],
) -> Result<Inputs, EarningsError> {
    let billing = if businesses.is_empty() {
        Vec::new()
    } else {
        facts.billing_for(month_start, businesses).await?
    };
    Ok(load_around(conn, cfg, month_start, billing).await?)
}

/// The inputs for everybody's month: every client with a paid payment in it, paged through the
/// facts port `PAGE` at a time.
pub(crate) async fn load_for_all(
    conn: &mut PgConnection,
    facts: &dyn FactsSource,
    cfg: Cfg,
    month_start: NaiveDate,
) -> Result<Inputs, EarningsError> {
    const PAGE: i64 = 1000;
    let mut billing: Vec<BusinessBilling> = Vec::new();
    let mut after: Option<Uuid> = None;
    loop {
        let page = facts.month_billing(month_start, after, PAGE).await?;
        let full = i64::try_from(page.len()).unwrap_or(0) >= PAGE;
        after = page.last().map(|b| b.business_id);
        billing.extend(page);
        if !full {
            break;
        }
    }
    Ok(load_around(conn, cfg, month_start, billing).await?)
}

// ---- one person's month ---------------------------------------------------------------------

/// The day a month is paid: `payout_day` of the month, 0 meaning its last day, and never later
/// than the last day (a 31 in February is the 28th).
pub(crate) fn pay_date(month_start: NaiveDate, payout_day: u32) -> NaiveDate {
    let last = next_month(month_start) - Duration::days(1);
    if payout_day == 0 {
        last
    } else {
        month_start
            .with_day(payout_day.min(last.day()))
            .unwrap_or(last)
    }
}

/// One line of a month as the portal shows it: worked out now, or read back from a run.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ViewLine {
    /// `commission`, `support`, `cover` or `adjustment`.
    pub kind: String,
    /// The client, when the line is for one.
    pub business_id: Option<Uuid>,
    /// The amount in cents.
    pub cents: i64,
    /// A line the run holds back (bank details missing).
    pub held: bool,
    /// For a late line, the month it should have been paid in.
    pub late_for: Option<NaiveDate>,
    /// The working behind the amount.
    pub basis: Value,
}

/// One person's month, whole.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MonthView {
    /// The first day of the month.
    pub month: NaiveDate,
    /// The day it is paid.
    pub pay_date: NaiveDate,
    /// The state of the month's run when it is approved or paid (the lines are the run's stored
    /// lines, never worked out again); `None` while the month is open.
    pub frozen_as: Option<String>,
    /// Step commission.
    pub commission_cents: i64,
    /// Flat support pay, cover not included.
    pub support_cents: i64,
    /// Pay for covering a colleague.
    pub cover_cents: i64,
    /// Adjustments (a refund taken back is negative).
    pub adjustment_cents: i64,
    /// Everything: commission, support, cover and adjustments, held lines included.
    pub total_cents: i64,
    /// The part of the total a run holds back.
    pub held_cents: i64,
    /// The lines, in statement order.
    pub lines: Vec<ViewLine>,
}

/// Add lines up. The one place a month's totals come from, so the card, the statement and the
/// per client list cannot disagree.
pub(crate) fn summarize(
    month: NaiveDate,
    pay_date: NaiveDate,
    frozen_as: Option<String>,
    lines: Vec<ViewLine>,
) -> MonthView {
    let of = |kind: &str| -> i64 {
        lines
            .iter()
            .filter(|line| line.kind == kind)
            .map(|line| line.cents)
            .sum()
    };
    let (commission_cents, support_cents, cover_cents, adjustment_cents) = (
        of("commission"),
        of("support"),
        of("cover"),
        of("adjustment"),
    );
    MonthView {
        month,
        pay_date,
        frozen_as,
        commission_cents,
        support_cents,
        cover_cents,
        adjustment_cents,
        total_cents: lines.iter().map(|line| line.cents).sum(),
        held_cents: lines
            .iter()
            .filter(|line| line.held)
            .map(|line| line.cents)
            .sum(),
        lines,
    }
}

fn view_of_computed(line: Line) -> ViewLine {
    ViewLine {
        kind: line.kind.as_str().to_owned(),
        business_id: Some(line.business_id),
        cents: line.cents,
        held: false,
        late_for: None,
        basis: line.basis,
    }
}

/// One person's month: a month whose run is approved or paid is read back from the run's stored
/// lines (never worked out again, so a later change of a rate cannot move it); any other month is
/// worked out now from the engine over exactly the clients the person earns from.
pub(crate) async fn month(
    conn: &mut PgConnection,
    facts: &dyn FactsSource,
    person: Uuid,
    month_start: NaiveDate,
) -> Result<MonthView, EarningsError> {
    if let Some(run) = store::run_of_month(conn, month_start)
        .await?
        .filter(|run| run.state != "draft")
    {
        let lines = store::run_lines_of_person(conn, run.id, person)
            .await?
            .into_iter()
            .map(|row| ViewLine {
                kind: row.kind,
                business_id: row.business_id,
                cents: row.cents,
                held: row.state == "held",
                late_for: row.late_for,
                basis: row.basis,
            })
            .collect();
        return Ok(summarize(month_start, run.pay_date, Some(run.state), lines));
    }
    let cfg = Cfg::load(conn).await?;
    let pay = pay_date(month_start, cfg.pay_day);
    let businesses = businesses_of_person(conn, person, month_start).await?;
    let inputs = load_for_businesses(conn, facts, cfg, month_start, &businesses).await?;
    let lines = compute_full(&inputs, Some(person))
        .lines
        .remove(&person)
        .unwrap_or_default()
        .into_iter()
        .map(view_of_computed)
        .collect();
    Ok(summarize(month_start, pay, None, lines))
}

/// Everybody's lines of a month, worked out now: the payout draft's input (Task 37), built from
/// the same engine as [`month`] so the Earnings card and the payout cannot disagree. Also the pay
/// date of the month.
#[allow(dead_code)] // The payout draft builder of Task 37 calls this; the tests of this task do too.
pub(crate) async fn month_all(
    conn: &mut PgConnection,
    facts: &dyn FactsSource,
    month_start: NaiveDate,
) -> Result<(NaiveDate, BTreeMap<Uuid, Vec<Line>>), EarningsError> {
    let cfg = Cfg::load(conn).await?;
    let pay = pay_date(month_start, cfg.pay_day);
    let inputs = load_for_all(conn, facts, cfg, month_start).await?;
    Ok((pay, compute_full(&inputs, None).lines))
}

/// What one client adds to a month.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClientTotals {
    /// The client.
    pub business_id: Uuid,
    /// Step commission from it.
    pub commission_cents: i64,
    /// Support pay from it.
    pub support_cents: i64,
    /// Cover pay from it.
    pub cover_cents: i64,
    /// All three and the adjustments on it.
    pub total_cents: i64,
}

/// A month's lines grouped by client, largest first (ties by id). Lines with no client
/// (adjustments with no client) are left out.
pub(crate) fn by_client(lines: &[ViewLine]) -> Vec<ClientTotals> {
    let mut grouped: BTreeMap<Uuid, ClientTotals> = BTreeMap::new();
    for line in lines {
        let Some(business_id) = line.business_id else {
            continue;
        };
        let entry = grouped.entry(business_id).or_insert(ClientTotals {
            business_id,
            commission_cents: 0,
            support_cents: 0,
            cover_cents: 0,
            total_cents: 0,
        });
        match line.kind.as_str() {
            "commission" => entry.commission_cents += line.cents,
            "support" => entry.support_cents += line.cents,
            "cover" => entry.cover_cents += line.cents,
            _ => {}
        }
        entry.total_cents += line.cents;
    }
    let mut out: Vec<ClientTotals> = grouped.into_values().collect();
    out.sort_by(|a, b| {
        b.total_cents
            .cmp(&a.total_cents)
            .then(a.business_id.cmp(&b.business_id))
    });
    out
}

// ---- the portal routes ----------------------------------------------------------------------

#[derive(Debug, serde::Deserialize)]
struct MonthQuery {
    month: Option<String>,
    limit: Option<usize>,
    cursor: Option<String>,
}

fn unavailable(error: &dyn std::fmt::Display, what: &str) -> Response {
    tracing::error!(error = %error, "{what}");
    error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        "unavailable",
        "Try again in a moment.",
    )
}

fn month_text(month: NaiveDate) -> String {
    month.format("%Y-%m").to_string()
}

/// The refusal a month text that is not a real, past month gets.
fn bad_month() -> Response {
    error_response(
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_month",
        "Pick a month like 2026-12, no later than this one.",
    )
}

/// A `YYYY-MM` month no later than the current one (`Err` is a bad month text).
fn parse_month(text: Option<&str>, current: NaiveDate) -> Result<NaiveDate, ()> {
    let Some(text) = text.filter(|t| !t.is_empty()) else {
        return Ok(current);
    };
    let parsed = NaiveDate::parse_from_str(&format!("{text}-01"), "%Y-%m-%d").map_err(|_| ())?;
    if parsed > current || text.len() != 7 {
        return Err(());
    }
    Ok(parsed)
}

/// The names of the clients a set of lines mention.
async fn client_names(
    conn: &mut PgConnection,
    lines: &[ViewLine],
) -> Result<HashMap<Uuid, String>, sqlx::Error> {
    let ids: Vec<Uuid> = lines
        .iter()
        .filter_map(|line| line.business_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(store::cards(conn, &ids)
        .await?
        .into_iter()
        .map(|card| (card.id, card.name))
        .collect())
}

/// What a month looks like on the Earnings card. The support tile is support plus cover (cover is
/// support work done for a colleague), with `coverCents` showing what is inside it.
fn view_json(
    view: &MonthView,
    names: &HashMap<Uuid, String>,
    covered: &HashMap<Uuid, String>,
) -> Value {
    json!({
        "month": month_text(view.month),
        "payDate": view.pay_date,
        "state": view.frozen_as.as_deref().unwrap_or("open"),
        "frozen": view.frozen_as.is_some(),
        "commissionCents": view.commission_cents,
        "supportCents": view.support_cents + view.cover_cents,
        "coverCents": view.cover_cents,
        "adjustmentCents": view.adjustment_cents,
        "totalCents": view.total_cents,
        "heldCents": view.held_cents,
        "lines": view.lines.iter().map(|line| {
            let covers_for = line.basis.get("coversFor")
                .and_then(Value::as_str)
                .and_then(|id| Uuid::parse_str(id).ok());
            json!({
                "kind": line.kind,
                "businessId": line.business_id,
                "name": line.business_id.and_then(|id| names.get(&id)),
                "cents": line.cents,
                "held": line.held,
                "lateFor": line.late_for,
                "coversForName": covers_for.and_then(|id| covered.get(&id)),
                "basis": line.basis,
            })
        }).collect::<Vec<_>>(),
    })
}

async fn names_for_view(
    conn: &mut PgConnection,
    view: &MonthView,
) -> Result<(HashMap<Uuid, String>, HashMap<Uuid, String>), sqlx::Error> {
    let names = client_names(conn, &view.lines).await?;
    let covered: Vec<Uuid> = view
        .lines
        .iter()
        .filter_map(|line| line.basis.get("coversFor").and_then(Value::as_str))
        .filter_map(|id| Uuid::parse_str(id).ok())
        .collect();
    let covered = if covered.is_empty() {
        HashMap::new()
    } else {
        store::names_of(conn, &covered).await?.into_iter().collect()
    };
    Ok((names, covered))
}

async fn month_body(
    state: &EntrepreneurState,
    person: Uuid,
    wanted: Option<&str>,
) -> Result<(MonthView, Value), Response> {
    let current = month_of(state.clock.now());
    let month_start = parse_month(wanted, current).map_err(|()| bad_month())?;
    let mut conn = state
        .pool
        .acquire()
        .await
        .map_err(|e| unavailable(&e, "earnings: no connection"))?;
    let view = month(&mut conn, state.ports.facts.as_ref(), person, month_start)
        .await
        .map_err(|e| unavailable(&e, "earnings: month"))?;
    let (names, covered) = names_for_view(&mut conn, &view)
        .await
        .map_err(|e| unavailable(&e, "earnings: names"))?;
    let body = view_json(&view, &names, &covered);
    Ok((view, body))
}

async fn earnings(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Query(query): Query<MonthQuery>,
) -> Response {
    if let Err(refused) = me.require_status(&OPEN_TO) {
        return refused.into_response();
    }
    match month_body(&state, me.id, query.month.as_deref()).await {
        Ok((_, body)) => Json(body).into_response(),
        Err(response) => response,
    }
}

async fn earnings_clients(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Query(query): Query<MonthQuery>,
) -> Response {
    if let Err(refused) = me.require_status(&OPEN_TO) {
        return refused.into_response();
    }
    let limit = query.limit.unwrap_or(50).clamp(1, 100);
    let after = match query.cursor.as_deref() {
        None | Some("") => None,
        Some(text) => match super::clients::parse_cursor(text) {
            Some(parsed) => Some(parsed),
            None => {
                return error_response(
                    StatusCode::BAD_REQUEST,
                    "bad_cursor",
                    "That page is not valid.",
                )
            }
        },
    };
    let (view, _) = match month_body(&state, me.id, query.month.as_deref()).await {
        Ok(done) => done,
        Err(response) => return response,
    };
    let rows = by_client(&view.lines);
    let count = rows.len();
    let page: Vec<&ClientTotals> = rows
        .iter()
        .filter(|row| {
            after.is_none_or(|(total, id)| {
                (std::cmp::Reverse(row.total_cents), row.business_id)
                    > (std::cmp::Reverse(total), id)
            })
        })
        .take(limit + 1)
        .collect();
    let has_more = page.len() > limit;
    let shown: Vec<&ClientTotals> = page.into_iter().take(limit).collect();
    let ids: Vec<Uuid> = shown.iter().map(|row| row.business_id).collect();
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(e) => return unavailable(&e, "earnings clients: no connection"),
    };
    let names: HashMap<Uuid, String> = match store::cards(&mut conn, &ids).await {
        Ok(cards) => cards.into_iter().map(|card| (card.id, card.name)).collect(),
        Err(e) => return unavailable(&e, "earnings clients: names"),
    };
    let next_cursor = if has_more {
        shown
            .last()
            .map(|row| format!("{}:{}", row.total_cents, row.business_id))
    } else {
        None
    };
    Json(json!({
        "month": month_text(view.month),
        "count": count,
        "clients": shown.iter().map(|row| json!({
            "businessId": row.business_id,
            "name": names.get(&row.business_id),
            "commissionCents": row.commission_cents,
            "supportCents": row.support_cents + row.cover_cents,
            "coverCents": row.cover_cents,
            "totalCents": row.total_cents,
        })).collect::<Vec<_>>(),
        "nextCursor": next_cursor,
    }))
    .into_response()
}

/// How many frozen months the list shows.
const STATEMENTS_SHOWN: i64 = 24;

async fn statements(State(state): State<EntrepreneurState>, me: CurrentEntrepreneur) -> Response {
    if let Err(refused) = me.require_status(&OPEN_TO) {
        return refused.into_response();
    }
    let current = month_of(state.clock.now());
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(e) => return unavailable(&e, "statements: no connection"),
    };
    let frozen = match store::statement_months_of(&mut conn, me.id, STATEMENTS_SHOWN).await {
        Ok(rows) => rows,
        Err(e) => return unavailable(&e, "statements: frozen months"),
    };
    let mut rows: Vec<Value> = Vec::new();
    // The month in progress comes from the engine, unless its run is already approved or
    // paid. A frozen month in which this person has no lines never reaches `frozen` (that
    // list groups stored lines), so it is read from the run itself here: a zero-line frozen
    // month is an approved statement with a zero total, never the live month relabelled open.
    if !frozen.iter().any(|row| row.month == current) {
        let run = match store::run_of_month(&mut conn, current).await {
            Ok(run) => run,
            Err(e) => return unavailable(&e, "statements: this month's run"),
        };
        match run.filter(|run| run.state != "draft") {
            Some(run) => {
                let lines = match store::run_lines_of_person(&mut conn, run.id, me.id).await {
                    Ok(lines) => lines,
                    Err(e) => return unavailable(&e, "statements: this month's lines"),
                };
                rows.push(json!({
                    "month": month_text(current),
                    "payDate": run.pay_date,
                    "state": run.state,
                    "totalCents": lines.iter().map(|line| line.cents).sum::<i64>(),
                }));
            }
            None => match month(&mut conn, state.ports.facts.as_ref(), me.id, current).await {
                Ok(view) => rows.push(json!({
                    "month": month_text(view.month),
                    "payDate": view.pay_date,
                    "state": "open",
                    "totalCents": view.total_cents,
                })),
                Err(e) => return unavailable(&e, "statements: this month"),
            },
        }
    }
    rows.extend(frozen.iter().map(|row| {
        json!({
            "month": month_text(row.month),
            "payDate": row.pay_date,
            "state": row.state,
            "totalCents": row.total_cents,
        })
    }));
    Json(json!({ "statements": rows })).into_response()
}

async fn statement(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Path(month): Path<String>,
) -> Response {
    if let Err(refused) = me.require_status(&OPEN_TO) {
        return refused.into_response();
    }
    match month_body(&state, me.id, Some(&month)).await {
        Ok((_, body)) => Json(body).into_response(),
        Err(response) => response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn pay_date_is_last_day() {
        // payouts.day = 0 is the last day of the month.
        assert_eq!(pay_date(day(2026, 12, 1), 0), day(2026, 12, 31));
        assert_eq!(pay_date(day(2027, 2, 1), 0), day(2027, 2, 28));
        assert_eq!(pay_date(day(2028, 2, 1), 0), day(2028, 2, 29));
        assert_eq!(pay_date(day(2026, 11, 1), 0), day(2026, 11, 30));
        // A day of the month is that day, never past the end of a short month.
        assert_eq!(pay_date(day(2026, 12, 1), 25), day(2026, 12, 25));
        assert_eq!(pay_date(day(2027, 2, 1), 31), day(2027, 2, 28));
    }

    #[test]
    fn the_month_text_must_be_a_real_month_not_after_this_one() {
        let current = day(2026, 12, 1);
        assert_eq!(parse_month(None, current).ok(), Some(current));
        assert_eq!(
            parse_month(Some("2026-11"), current).ok(),
            Some(day(2026, 11, 1))
        );
        for bad in ["2027-01", "2026-13", "2026-1", "december", "2026-12-01"] {
            assert!(parse_month(Some(bad), current).is_err(), "{bad}");
        }
    }

    fn line(kind: &str, business: u128, cents: i64) -> ViewLine {
        ViewLine {
            kind: kind.to_owned(),
            business_id: Some(Uuid::from_u128(business)),
            cents,
            held: false,
            late_for: None,
            basis: Value::Null,
        }
    }

    #[test]
    fn totals_add_up_the_same_way_whichever_way_they_are_cut() {
        let lines = vec![
            line("commission", 1, 5333),
            line("commission", 2, 32000),
            line("support", 2, 10667),
            line("cover", 3, 333),
            line("cover", 3, 333),
            line("cover", 1, 2667),
        ];
        let view = summarize(day(2026, 12, 1), day(2026, 12, 31), None, lines.clone());
        assert_eq!(
            (view.commission_cents, view.support_cents, view.cover_cents),
            (37333, 10667, 3333)
        );
        assert_eq!(view.total_cents, 51333);
        let clients = by_client(&lines);
        assert_eq!(
            clients.iter().map(|c| c.total_cents).sum::<i64>(),
            view.total_cents
        );
        assert_eq!(clients[0].business_id, Uuid::from_u128(2));
        assert_eq!(clients[0].total_cents, 42667);
    }
}
