//! Home: `GET /api/ss/home`, the figures on the admin's first screen.
//!
//! The answer is one [`HomeVm`]: everything the Home board draws (the greeting, the six figure
//! tiles, the month's revenue line, what needs a person, the found-to-paying funnel, WhatsApp
//! sending, what the agents did today, the entrepreneurs, what is coming up, the newest clients
//! and the add-ons). In Phase 1 there is nothing to count yet, so the figures are zeros and the
//! lists are empty; the greeting, the date and the role-dependent parts are real.
//!
//! Later phases fill their own figures without touching this file's types or route: each one
//! writes a **provider**, a function that fills the fields it owns, and adds one line to
//! [`PROVIDERS`]. A provider reads one figure group with one grouped query (never a query per
//! row) and leaves every other field as it found it. Providers run one after the other, in the
//! order of the list, over the same [`HomeVm`].
//!
//! Money is shown only to admins whose role holds `SeeRevenue` (Everything). For the others the
//! money fields are `null` and a provider must leave them `null` ([`HomeContext::can_see_money`]),
//! so a role that may not see money never receives it: the screen hides the tiles because the
//! data is not there. The route itself needs `SeeHomePipelineNeeds` (Everything and Run the
//! day); See money gets `403 not_allowed`.
//!
//! Time is read from the shared clock and shown in Johannesburg (UTC+2 all year, no daylight
//! saving): the greeting's time of day, the date line and the month the chart is drawn for.
//!
//! Cost shape: the route runs one indexed lookup (the signed-in admin by primary key, 1 row) and
//! then each provider. Phase 1 has no provider, so a Home load is that one lookup. A provider
//! states its own cost shape in its own docs; the rule for all of them is one grouped statement
//! per figure group, set-based, keyset for any list, and a measured plan at 10 times the expected
//! size.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use buzz_core::ss::roles::Permission;
use chrono::{DateTime, Datelike, FixedOffset, NaiveDate, Offset, Timelike, Utc};
use serde::Serialize;
use sqlx::PgPool;

use super::invites::Clock;
use super::permission::{require, ApiError, CurrentAdmin};

/// Johannesburg is UTC+2 all year.
const SAST_OFFSET_SECS: i32 = 2 * 3_600;

/// The goal on the board's "Goal: 500" and "The road to 500".
pub const CLIENT_GOAL: i64 = 500;
/// What a pipeline owner is assumed to pay a month until Phase 2 reads `pipeline.assumed_plan_cents`.
pub const ASSUMED_PLAN_CENTS: i64 = 50_000;
/// How many of 100 pipeline owners usually join, until Phase 2 reads `pipeline.usual_close_percent`.
pub const USUAL_CLOSE_PERCENT: i64 = 30;
/// How long a preview may sit unopened before it goes to an entrepreneur, until Phase 2 reads
/// `outreach.ignored_hours`.
pub const IGNORED_HOURS: i64 = 72;

// ---- the answer -------------------------------------------------------------------------------

/// The time of day the greeting is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    /// Before 12:00.
    Morning,
    /// 12:00 to 17:59.
    Afternoon,
    /// 18:00 on.
    Evening,
}

/// Everything the Home screen draws.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeVm {
    /// The signed-in admin's first name.
    pub first_name: String,
    /// Johannesburg time of day.
    pub period: Period,
    /// Today as the page words it ("Monday 7 December"), in Johannesburg.
    pub date_label: String,
    /// The red count on "Needs a person" and in the greeting's line.
    pub needs_count: i64,
    /// The client count, the goal and this month's joins and leaves.
    pub clients: Clients,
    /// The monthly money. `null` when the admin's role may not see money.
    pub money: Option<Money>,
    /// The owners who said Build it and have not paid yet.
    pub pipeline: Pipeline,
    /// New monthly revenue this month, day by day. `null` when the role may not see money.
    pub revenue_chart: Option<RevenueChart>,
    /// The first few things that need a person, oldest first.
    pub needs: Vec<NeedRow>,
    /// Found to paying, the last 7 days.
    pub funnel: Funnel,
    /// WhatsApp sending. `null` until sending exists (Phase 2).
    pub sending: Option<Sending>,
    /// What each agent did today; a missing agent is not drawn.
    pub agent_lines: AgentLines,
    /// The entrepreneurs' figures and their table.
    pub entrepreneurs: Entrepreneurs,
    /// The next things on the calendar, soonest first.
    pub coming_up: Vec<ComingUp>,
    /// The newest clients, newest first.
    pub newest_clients: Vec<NewestClient>,
    /// What the add-ons bring in. `null` when the role may not see money.
    pub add_ons: Option<AddOns>,
}

/// The client count and this month's movement.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Clients {
    /// Paying clients now.
    pub paying: i64,
    /// The goal ("Goal: 500").
    pub goal: i64,
    /// Joined this month.
    pub joined_this_month: i64,
    /// Left this month.
    pub left_this_month: i64,
    /// Paying clients at the start of the month: the base the "stayed" share is taken from.
    pub month_start: i64,
}

/// The monthly money, in cents.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Money {
    /// What comes in each month.
    pub monthly_cents: i64,
    /// Of that, from plans.
    pub plans_cents: i64,
    /// Of that, from add-ons.
    pub add_ons_cents: i64,
    /// Owed to entrepreneurs this month.
    pub owed_cents: i64,
}

/// The pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pipeline {
    /// Owners who said Build it and are not paying yet.
    pub count: i64,
    /// What they would bring a month if all joined at the assumed plan. `null` without the money role.
    pub worth_cents: Option<i64>,
    /// What the usual share of them would bring, rounded to the nearest R500. `null` without the money role.
    pub expected_cents: Option<i64>,
    /// The plan price the worth assumes.
    pub assumed_plan_cents: i64,
    /// The share that usually join, in percent (30 is "3 in 10").
    pub usual_close_percent: i64,
}

/// One day's point on the revenue line: the new monthly revenue added so far this month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RevenuePoint {
    /// The day of the month, from 1.
    pub day: u32,
    /// Added so far, in cents.
    pub cents: i64,
}

/// The month's revenue line. One point per day that has passed, today last.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RevenueChart {
    /// The month's name ("December").
    pub month: String,
    /// How many days the month has.
    pub days: u32,
    /// Day 1 to today.
    pub points: Vec<RevenuePoint>,
}

/// One thing that needs a person (the same row the Needs screen draws).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeedRow {
    /// The row's id, for "Open".
    pub id: String,
    /// The kind in words ("Chat handed over").
    pub kind_label: String,
    /// `info` or `attention`.
    pub tone: String,
    /// Who it is about.
    pub name: String,
    /// One line of data.
    pub summary: String,
    /// Who has it.
    pub owner: NeedOwner,
    /// How long it has waited, in words ("2 hours").
    pub age: String,
}

/// Who holds a needs row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeedOwner {
    /// "Signal Story" or an entrepreneur's name.
    pub name: String,
    /// Whether it is an entrepreneur.
    pub entrepreneur: bool,
}

/// Found to paying, the last 7 days.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Funnel {
    /// Businesses found.
    pub found: i64,
    /// Offers sent.
    pub offers_sent: i64,
    /// Said Build it.
    pub said_build_it: i64,
    /// Previews ready.
    pub preview_ready: i64,
    /// Previews still being built.
    pub previews_building: i64,
    /// Opened the preview.
    pub opened: i64,
    /// Paid.
    pub paid: i64,
    /// Previews unopened for the ignored period that went to entrepreneurs.
    pub handed_to_entrepreneurs: i64,
    /// The ignored period, in hours.
    pub ignored_hours: i64,
}

/// WhatsApp sending today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sending {
    /// `healthy` or `needs_attention`.
    pub state: String,
    /// New chats sent today.
    pub sent_today: i64,
    /// Today's cap over all numbers.
    pub cap: i64,
    /// `green`, `yellow` or `red`.
    pub quality: String,
    /// Replies today.
    pub replies_today: i64,
    /// Blocked or reported this week.
    pub blocked_7d: i64,
    /// Opted out this week.
    pub opted_out_7d: i64,
    /// The sending numbers.
    pub numbers: Vec<SendingNumber>,
}

/// One sending number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendingNumber {
    /// "Outreach number 1".
    pub name: String,
    /// Whose it is ("Signal Story").
    pub owner: String,
    /// New chats sent today.
    pub sent_today: i64,
    /// This number's cap today.
    pub cap: i64,
    /// `sending`, `cap_reached` or `starts_at`.
    pub state: String,
    /// When it starts, for `starts_at` ("08:00").
    pub starts_at: Option<String>,
}

/// One agent's line for today.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentLine {
    /// What it did, in a sentence.
    pub line: String,
    /// The figure beside it.
    pub value: i64,
    /// What the figure counts ("found", "offers sent").
    pub unit: String,
    /// The figure is money in cents ("R600").
    pub cents: bool,
    /// `running`, `done_for_today` or `needs_a_person`.
    pub state: String,
}

/// The six agents the board draws, in board order. A field is `None` until its phase fills it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentLines {
    /// Scout.
    pub scout: Option<AgentLine>,
    /// Messenger.
    pub messenger: Option<AgentLine>,
    /// Designer.
    pub designer: Option<AgentLine>,
    /// Publisher.
    pub publisher: Option<AgentLine>,
    /// Success.
    pub success: Option<AgentLine>,
    /// Bookkeeper.
    pub bookkeeper: Option<AgentLine>,
}

/// The entrepreneurs' figures and the first rows of their table.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entrepreneurs {
    /// Active entrepreneurs.
    pub active: i64,
    /// Calls waiting.
    pub calls_waiting: i64,
    /// Closed this month.
    pub closed_this_month: i64,
    /// Owed this month, in cents. `null` without the money role.
    pub owed_cents: Option<i64>,
    /// The first rows of the table.
    pub rows: Vec<EntrepreneurRow>,
}

/// One entrepreneur in the table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntrepreneurRow {
    /// The entrepreneur's id.
    pub id: String,
    /// "Thabo M.".
    pub name: String,
    /// Where they work ("Tembisa").
    pub area: String,
    /// Calls waiting for them.
    pub calls_waiting: i64,
    /// Closed this month.
    pub closed_this_month: i64,
    /// Their clients.
    pub clients: i64,
    /// Owed this month, in cents. `null` without the money role.
    pub owed_cents: Option<i64>,
}

/// One thing coming up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComingUp {
    /// A stable id.
    pub id: String,
    /// When, in words ("25 Dec", "Tomorrow", "Monday").
    pub when: String,
    /// What.
    pub title: String,
    /// One line more.
    pub detail: String,
}

/// One new client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewestClient {
    /// The client's id.
    pub id: String,
    /// When they joined, in words ("Today", "Sat").
    pub when: String,
    /// The business.
    pub name: String,
    /// One line: the plan and how they came.
    pub detail: String,
}

/// What the add-ons bring in.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddOns {
    /// Monthly add-on money, in cents.
    pub monthly_cents: i64,
    /// Clients with at least one add-on.
    pub clients_with_add_on: i64,
    /// The most popular add-on's name. `null` when none is taken.
    pub most_popular: Option<String>,
}

// ---- providers --------------------------------------------------------------------------------

/// What a provider may read about this request.
#[derive(Debug, Clone)]
pub struct HomeContext {
    /// The signed-in admin.
    pub admin_id: uuid::Uuid,
    /// Whether the admin's role holds `SeeRevenue`. A provider fills a money field only when this is true.
    pub can_see_money: bool,
    /// Now, from the relay's clock.
    pub now: DateTime<Utc>,
}

/// The boxed future a provider returns.
pub type ProviderFuture<'a> = Pin<Box<dyn Future<Output = Result<(), sqlx::Error>> + Send + 'a>>;

/// Fills the Home fields one phase owns. It runs one grouped statement per figure group and
/// writes only its own fields.
pub type Provider = for<'a> fn(&'a PgPool, &'a HomeContext, &'a mut HomeVm) -> ProviderFuture<'a>;

/// Every provider, in the order they run. A later phase adds one line here and nothing else:
/// `crate::ss::p2::home::fill,`. Phase 1 has none, so Home shows zeros.
pub const PROVIDERS: &[Provider] = &[];

// ---- building ---------------------------------------------------------------------------------

fn sast() -> FixedOffset {
    // 2 hours is inside the valid range; UTC is only the type-satisfying fallback.
    FixedOffset::east_opt(SAST_OFFSET_SECS).unwrap_or_else(|| Utc.fix())
}

/// The time of day for an hour (0 to 23) in Johannesburg.
pub fn period_for_hour(hour: u32) -> Period {
    match hour {
        0..=11 => Period::Morning,
        12..=17 => Period::Afternoon,
        _ => Period::Evening,
    }
}

/// How many days `month` of `year` has.
fn days_in_month(year: i32, month: u32) -> u32 {
    let (next_year, next_month) = if month == 12 {
        (year + 1, 1)
    } else {
        (year, month + 1)
    };
    match (
        NaiveDate::from_ymd_opt(year, month, 1),
        NaiveDate::from_ymd_opt(next_year, next_month, 1),
    ) {
        (Some(first), Some(next)) => u32::try_from((next - first).num_days()).unwrap_or(31),
        _ => 31,
    }
}

/// The first word of a name, or the part of the email before the `@` when the name is blank.
pub fn first_name(name: &str, email: &str) -> String {
    name.split_whitespace()
        .next()
        .map(str::to_owned)
        .unwrap_or_else(|| email.split('@').next().unwrap_or("").to_owned())
}

/// The Home answer with Phase 1's figures: zeros and empty lists, and the parts that are real
/// today (who, when, and what the role may see). Providers fill the rest.
pub fn base_vm(first_name: String, now: DateTime<Utc>, can_see_money: bool) -> HomeVm {
    let local = now.with_timezone(&sast());
    let days = days_in_month(local.year(), local.month());
    let points = (1..=local.day())
        .map(|day| RevenuePoint { day, cents: 0 })
        .collect();
    HomeVm {
        first_name,
        period: period_for_hour(local.hour()),
        date_label: local.format("%A %-d %B").to_string(),
        needs_count: 0,
        clients: Clients {
            goal: CLIENT_GOAL,
            ..Clients::default()
        },
        money: can_see_money.then(Money::default),
        pipeline: Pipeline {
            count: 0,
            worth_cents: can_see_money.then_some(0),
            expected_cents: can_see_money.then_some(0),
            assumed_plan_cents: ASSUMED_PLAN_CENTS,
            usual_close_percent: USUAL_CLOSE_PERCENT,
        },
        revenue_chart: can_see_money.then(|| RevenueChart {
            month: local.format("%B").to_string(),
            days,
            points,
        }),
        needs: Vec::new(),
        funnel: Funnel {
            ignored_hours: IGNORED_HOURS,
            ..Funnel::default()
        },
        sending: None,
        agent_lines: AgentLines::default(),
        entrepreneurs: Entrepreneurs {
            owed_cents: can_see_money.then_some(0),
            ..Entrepreneurs::default()
        },
        coming_up: Vec::new(),
        newest_clients: Vec::new(),
        add_ons: can_see_money.then(AddOns::default),
    }
}

/// Build the answer: the base, then every provider in order.
pub async fn build(
    pool: &PgPool,
    ctx: &HomeContext,
    first_name: String,
    providers: &[Provider],
) -> Result<HomeVm, sqlx::Error> {
    let mut vm = base_vm(first_name, ctx.now, ctx.can_see_money);
    for provider in providers {
        provider(pool, ctx, &mut vm).await?;
    }
    Ok(vm)
}

// ---- the route --------------------------------------------------------------------------------

#[derive(Clone)]
struct HomeState {
    pool: PgPool,
    clock: Arc<dyn Clock>,
}

/// The one query of the route: the admin's own name by primary key. The cost-shape test runs `EXPLAIN` on this same string.
pub(crate) const ADMIN_NAME_SQL: &str = "SELECT name, email::text FROM ss_admins WHERE id = $1";

async fn get_home(
    State(state): State<HomeState>,
    me: CurrentAdmin,
) -> Result<Json<HomeVm>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    // One primary key lookup: the admin's own name.
    let row: Option<(String, String)> = sqlx::query_as(ADMIN_NAME_SQL)
        .bind(me.id)
        .fetch_optional(&state.pool)
        .await?;
    let (name, email) = row.ok_or_else(ApiError::not_signed_in)?;
    let ctx = HomeContext {
        admin_id: me.id,
        can_see_money: me.role.allows(Permission::SeeRevenue),
        now: state.clock.now(),
    };
    let vm = build(&state.pool, &ctx, first_name(&name, &email), PROVIDERS).await?;
    Ok(Json(vm))
}

/// The Home route. It needs a [`CurrentAdmin`] from the sign-in layer.
pub fn router(pool: PgPool, clock: Arc<dyn Clock>) -> Router {
    Router::new()
        .route("/api/ss/home", get(get_home))
        .with_state(HomeState { pool, clock })
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(h: u32, m: u32) -> DateTime<Utc> {
        // 7 December 2026 at h:m UTC.
        Utc.with_ymd_and_hms(2026, 12, 7, h, m, 0)
            .single()
            .expect("a valid time")
    }

    #[test]
    fn the_greeting_follows_johannesburg_time_not_utc() {
        // 09:59 UTC is 11:59 in Johannesburg (morning); 10:00 UTC is 12:00 (afternoon).
        assert_eq!(
            base_vm("Ada".into(), at(9, 59), true).period,
            Period::Morning
        );
        assert_eq!(
            base_vm("Ada".into(), at(10, 0), true).period,
            Period::Afternoon
        );
        // 15:59 UTC is 17:59 (afternoon); 16:00 UTC is 18:00 (evening).
        assert_eq!(
            base_vm("Ada".into(), at(15, 59), true).period,
            Period::Afternoon
        );
        assert_eq!(
            base_vm("Ada".into(), at(16, 0), true).period,
            Period::Evening
        );
        // 22:00 UTC on the 7th is 00:00 on the 8th in Johannesburg: morning, and the next day.
        let late = base_vm("Ada".into(), at(22, 0), true);
        assert_eq!(late.period, Period::Morning);
        assert_eq!(late.date_label, "Tuesday 8 December");
    }

    #[test]
    fn the_date_line_is_the_boards_wording() {
        assert_eq!(
            base_vm("Ada".into(), at(8, 0), true).date_label,
            "Monday 7 December"
        );
    }

    #[test]
    fn phase_one_is_zeros_and_empty_lists() {
        let vm = base_vm("Ada".into(), at(8, 0), true);
        assert_eq!(vm.needs_count, 0);
        assert_eq!(
            vm.clients,
            Clients {
                goal: 500,
                ..Clients::default()
            }
        );
        assert!(vm.needs.is_empty() && vm.coming_up.is_empty() && vm.newest_clients.is_empty());
        assert!(vm.entrepreneurs.rows.is_empty());
        assert_eq!(vm.funnel.found, 0);
        assert!(vm.sending.is_none());
        assert_eq!(vm.agent_lines, AgentLines::default());
        let chart = vm.revenue_chart.expect("the money role gets the chart");
        assert_eq!((chart.month.as_str(), chart.days), ("December", 31));
        // Day 1 to day 7 (today), all zero.
        assert_eq!(chart.points.len(), 7);
        assert!(chart.points.iter().all(|p| p.cents == 0));
        assert_eq!(chart.points.last().map(|p| p.day), Some(7));
    }

    #[test]
    fn a_role_without_the_money_view_gets_no_money_at_all() {
        let vm = base_vm("Thabo".into(), at(8, 0), false);
        assert!(vm.money.is_none() && vm.revenue_chart.is_none() && vm.add_ons.is_none());
        assert!(vm.pipeline.worth_cents.is_none() && vm.pipeline.expected_cents.is_none());
        assert!(vm.entrepreneurs.owed_cents.is_none());
        let json = serde_json::to_value(&vm).expect("serializes");
        // The money fields are present and null, so a client cannot mistake them for zero.
        assert!(
            json["money"].is_null() && json["revenueChart"].is_null() && json["addOns"].is_null()
        );
        assert!(json["pipeline"]["worthCents"].is_null());
        assert!(json["entrepreneurs"]["owedCents"].is_null());
    }

    #[test]
    fn the_answer_uses_camel_case_names() {
        let json = serde_json::to_value(base_vm("Ada".into(), at(8, 0), true)).expect("serializes");
        for key in [
            "firstName",
            "period",
            "dateLabel",
            "needsCount",
            "clients",
            "money",
            "pipeline",
            "revenueChart",
            "needs",
            "funnel",
            "sending",
            "agentLines",
            "entrepreneurs",
            "comingUp",
            "newestClients",
            "addOns",
        ] {
            assert!(json.get(key).is_some(), "missing {key}");
        }
        assert_eq!(json["period"], "morning");
        assert_eq!(json["clients"]["joinedThisMonth"], 0);
        assert_eq!(json["funnel"]["ignoredHours"], 72);
    }

    #[test]
    fn a_name_gives_its_first_word_and_a_blank_name_gives_the_email_start() {
        assert_eq!(first_name("Ada Lovelace", "ada@example.test"), "Ada");
        assert_eq!(first_name("  ", "ada@example.test"), "ada");
        assert_eq!(first_name("Thabo", "t@example.test"), "Thabo");
    }

    #[test]
    fn months_have_the_right_number_of_days() {
        assert_eq!(days_in_month(2026, 12), 31);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2028, 2), 29);
        assert_eq!(days_in_month(2026, 11), 30);
    }

    fn fake_provider<'a>(
        _pool: &'a PgPool,
        ctx: &'a HomeContext,
        vm: &'a mut HomeVm,
    ) -> ProviderFuture<'a> {
        Box::pin(async move {
            vm.needs_count = 5;
            vm.clients.paying = 42;
            if ctx.can_see_money {
                if let Some(money) = vm.money.as_mut() {
                    money.monthly_cents = 2_750_000;
                }
            }
            Ok(())
        })
    }

    fn second_provider<'a>(
        _pool: &'a PgPool,
        _ctx: &'a HomeContext,
        vm: &'a mut HomeVm,
    ) -> ProviderFuture<'a> {
        // Runs after the first: it sees what the first wrote.
        Box::pin(async move {
            vm.clients.joined_this_month = vm.clients.paying / 4;
            Ok(())
        })
    }

    #[tokio::test]
    async fn providers_run_in_order_and_only_write_their_own_fields() {
        // A pool that never connects: the fake providers do not touch it.
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://localhost/unused")
            .expect("a lazy pool");
        let ctx = HomeContext {
            admin_id: uuid::Uuid::nil(),
            can_see_money: true,
            now: at(8, 0),
        };
        let providers: &[Provider] = &[fake_provider, second_provider];
        let vm = build(&pool, &ctx, "Ada".into(), providers)
            .await
            .expect("builds");
        assert_eq!(vm.needs_count, 5);
        assert_eq!(vm.clients.paying, 42);
        assert_eq!(vm.clients.joined_this_month, 10);
        assert_eq!(vm.money.expect("money").monthly_cents, 2_750_000);
        // Untouched fields keep Phase 1's values.
        assert_eq!(vm.funnel.found, 0);
        assert!(vm.sending.is_none());
        // Without any provider the answer is the base.
        let none = build(&pool, &ctx, "Ada".into(), &[]).await.expect("builds");
        assert_eq!(none.needs_count, 0);
        assert_eq!(none.clients.paying, 0);
    }
}
