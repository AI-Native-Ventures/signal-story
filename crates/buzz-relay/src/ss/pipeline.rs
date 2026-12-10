//! The Pipeline board: its data, and every move of a card.
//!
//! * `GET /api/ss/pipeline?period=30d&campaign=&entrepreneur=`: seven columns (count, move-on
//!   percent, stuck count and the five newest cards), where they stop, what is stuck and the
//!   By campaign figures. Needs `SeeHomePipelineNeeds`.
//! * `GET /api/ss/pipeline/columns/{stage}?cursor=&limit=`: one column, newest entry first, a page
//!   at a time. Needs `SeeHomePipelineNeeds`.
//! * `POST /api/ss/pipeline/move { businessId, to, expectedFrom }`: move a card by hand. Needs
//!   `ApproveDailyList`.
//! * `POST /api/ss/leads/{id}/lost { reason }`: mark a lead lost. Needs `ApproveDailyList`.
//!
//! In Rust: [`move_in_tx`] is the one place a card changes stage (the routes, the reply handler
//! and billing all call it), and [`on_enter`] registers what must happen in the same transaction
//! when a card enters a stage (Phase 3 registers the Designer job for Said Build it).
//!
//! What a move does, in the caller's transaction and all or nothing: lock the card, refuse when
//! it is no longer in the stage the caller saw (`stage_changed`), apply the rules of
//! `buzz_core::ss::stage` (a hand move into Paying or out of it is refused: only a payment sets
//! Paying and only billing leaves it), write the stage, append one `ss_stage_events` row, run the
//! stage's hooks, write the activity line `pipeline.card_moved { from, to }`. If a hook fails the
//! move is undone (a savepoint), even when the caller then commits.
//!
//! A hand move never writes an `ss_notice_consents` row: only the owner's own reply or the tick
//! on the pay screen can.
//!
//! Time: everything that depends on the calendar (the period, "stuck after 72 hours") reads the
//! [`Clock`] held in the state, never the system time. Board figures use the clock's global
//! time; a per-business test offset does not move a card on the board.
//!
//! Cost shape (500,000 leads, 2,000,000 stage events): see `buzz_db::ss_stage_events`. The four
//! board queries are independent and run on four connections at once.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock, RwLock};

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Duration, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use buzz_core::ss::clock::Clock;
use buzz_core::ss::roles::Permission;
use buzz_core::ss::stage::{self, Stage};
use buzz_db::ss_stage_events::{
    self, BoardFilter, CardAfter, CardRow, FunnelRow, NewEvent, StageEventRow,
};

use super::activity::{self, ActivityError, Actor, Entry, Target};
use super::leads::{conflict, decode_cursor, encode_cursor, DEFAULT_LIMIT, MAX_LIMIT};
use super::permission::{require, ApiError, CurrentAdmin};

/// Cards a column shows on the board before "more".
const CARDS_PER_COLUMN: i64 = 5;
/// The longest period the board accepts, in days.
const MAX_PERIOD_DAYS: i64 = 3650;
/// The largest request body a pipeline route reads.
const MAX_BODY_BYTES: usize = 8 * 1024;
/// The longest reason a lead can be lost for.
const MAX_REASON_CHARS: usize = 200;

/// `outreach.ignored_hours` when no row is stored (the setting's starting value).
const DEFAULT_IGNORED_HOURS: i64 = 72;
/// `pipeline.assumed_plan_cents` when no row is stored (R500 a month).
const DEFAULT_PLAN_CENTS: i64 = 50_000;

// ---- moving a card ---------------------------------------------------------------------------

/// Who moved a card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveActor {
    /// A signed-in admin, by hand.
    Admin(Uuid),
    /// One of the agents, and the admin who owns it.
    Agent {
        /// The agent's slug.
        slug: String,
        /// The admin who owns the agent.
        owner_admin_id: Uuid,
    },
    /// The business owner, by what they replied.
    Owner,
    /// An entrepreneur.
    Entrepreneur(Uuid),
    /// The system (billing, a webhook).
    System,
}

impl MoveActor {
    fn kind(&self) -> &'static str {
        match self {
            MoveActor::Admin(_) => "admin",
            MoveActor::Agent { .. } => "agent",
            MoveActor::Owner => "owner",
            MoveActor::Entrepreneur(_) => "entrepreneur",
            MoveActor::System => "system",
        }
    }

    fn id(&self) -> Option<String> {
        match self {
            MoveActor::Admin(id) | MoveActor::Entrepreneur(id) => Some(id.to_string()),
            MoveActor::Agent { slug, .. } => Some(slug.clone()),
            MoveActor::Owner | MoveActor::System => None,
        }
    }

    /// The activity log knows people, agents and the system. The owner's reply is recorded by the
    /// system (the stage event keeps the `owner` kind).
    fn activity_actor(&self) -> Actor {
        match self {
            MoveActor::Admin(id) => Actor::admin(*id),
            MoveActor::Agent {
                slug,
                owner_admin_id,
            } => Actor::agent(slug.clone(), *owner_admin_id),
            MoveActor::Entrepreneur(id) => Actor::Entrepreneur(*id),
            MoveActor::Owner | MoveActor::System => Actor::system(),
        }
    }
}

/// What proves a move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceKind {
    /// A message (the owner's reply, an offer going out).
    Message,
    /// An admin did it by hand.
    Manual,
    /// A payment.
    Payment,
    /// The system decided.
    System,
}

impl EvidenceKind {
    fn as_str(self) -> &'static str {
        match self {
            EvidenceKind::Message => "message",
            EvidenceKind::Manual => "manual",
            EvidenceKind::Payment => "payment",
            EvidenceKind::System => "system",
        }
    }
}

/// The proof of a move: its kind and, when there is one, what to look up (a message id, ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    /// What kind of proof.
    pub kind: EvidenceKind,
    /// The thing to look up.
    pub reference: Option<String>,
}

impl Evidence {
    /// An admin moved it by hand.
    pub fn manual() -> Self {
        Self {
            kind: EvidenceKind::Manual,
            reference: None,
        }
    }
}

/// One card move to make.
#[derive(Debug, Clone)]
pub struct Move {
    /// The business.
    pub business: Uuid,
    /// The stage it goes to.
    pub to: Stage,
    /// The stage the caller saw it in. When the card has moved since, nothing is done.
    pub expected_from: Stage,
    /// Who moves it.
    pub actor: MoveActor,
    /// What proves it.
    pub evidence: Evidence,
}

/// The stage event a move wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageEvent {
    /// The event's id.
    pub id: i64,
    /// The business that moved.
    pub business: Uuid,
    /// Where it was.
    pub from: Option<Stage>,
    /// Where it went.
    pub to: Stage,
    /// When (the transaction's time).
    pub at: DateTime<Utc>,
    /// The actor kind as stored.
    pub actor_kind: String,
    /// The actor id as stored.
    pub actor_id: Option<String>,
    /// The evidence kind as stored.
    pub evidence_kind: String,
    /// The evidence reference as stored.
    pub evidence_ref: Option<String>,
}

impl StageEvent {
    fn from_row(row: StageEventRow) -> Result<Self, MoveError> {
        let parse = |s: &str| Stage::parse(s).ok_or(MoveError::BadStoredStage);
        Ok(Self {
            id: row.id,
            business: row.business_id,
            from: row.from_stage.as_deref().map(parse).transpose()?,
            to: parse(&row.to_stage)?,
            at: row.at,
            actor_kind: row.actor_kind,
            actor_id: row.actor_id,
            evidence_kind: row.evidence_kind,
            evidence_ref: row.evidence_ref,
        })
    }
}

/// A hook refused or failed. Plain text for the log; the person sees only "something went wrong".
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct HookError(pub String);

/// Why a move was not made. Nothing was written.
#[derive(Debug, thiserror::Error)]
pub enum MoveError {
    /// The rules of the board refuse it (Paying, the same stage).
    #[error("move refused: {0:?}")]
    Rule(stage::MoveError),
    /// The card is not in the stage the caller saw.
    #[error("the card is now in {current:?}")]
    Stale {
        /// Where it is now.
        current: Stage,
    },
    /// There is no such lead (a prospect is not a card).
    #[error("no such lead")]
    NotFound,
    /// A stage hook failed, so the move was undone.
    #[error("a stage hook failed: {0}")]
    Hook(#[from] HookError),
    /// The stored stage is not one of the seven (the table's check makes this impossible).
    #[error("the stored stage is not a known stage")]
    BadStoredStage,
    /// The database failed.
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    /// The activity line could not be written.
    #[error("activity log error: {0}")]
    Activity(#[from] ActivityError),
}

type HookFuture<'a> = Pin<Box<dyn Future<Output = Result<(), HookError>> + Send + 'a>>;

/// What runs in the move's transaction when a card enters a stage. It gets the move's connection
/// and the event just written. A hook that returns an error undoes the move.
pub type Hook =
    Arc<dyn for<'a> Fn(&'a mut PgConnection, &'a StageEvent) -> HookFuture<'a> + Send + Sync>;

/// The hooks to run, by the stage a card enters.
#[derive(Clone, Default)]
pub struct Hooks {
    by_stage: Arc<RwLock<HashMap<Stage, Vec<Hook>>>>,
}

impl Hooks {
    /// An empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Run `hook` whenever a card enters `stage`.
    pub fn on_enter(&self, stage: Stage, hook: Hook) {
        self.by_stage
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .entry(stage)
            .or_default()
            .push(hook);
    }

    fn for_stage(&self, stage: Stage) -> Vec<Hook> {
        self.by_stage
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&stage)
            .cloned()
            .unwrap_or_default()
    }
}

static GLOBAL_HOOKS: OnceLock<Hooks> = OnceLock::new();

/// The hooks every [`move_in_tx`] runs.
pub fn global_hooks() -> &'static Hooks {
    GLOBAL_HOOKS.get_or_init(Hooks::new)
}

/// Run `hook` in the transaction of every move into `stage`. Registered once at startup.
pub fn on_enter(stage: Stage, hook: Hook) {
    global_hooks().on_enter(stage, hook);
}

/// Options of one move beyond the card, the stage and who.
#[derive(Debug, Default, Clone)]
pub struct MoveOptions {
    /// Why a lead is lost (stored while it is Lost).
    pub lost_reason: Option<String>,
}

/// Move a card, in the caller's transaction, running the hooks registered with [`on_enter`].
pub async fn move_in_tx(conn: &mut PgConnection, mv: Move) -> Result<StageEvent, MoveError> {
    move_with(conn, mv, MoveOptions::default(), global_hooks()).await
}

/// [`move_in_tx`] with the options and the hooks given.
pub async fn move_with(
    conn: &mut PgConnection,
    mv: Move,
    options: MoveOptions,
    hooks: &Hooks,
) -> Result<StageEvent, MoveError> {
    let stored = ss_stage_events::lock_card(conn, mv.business)
        .await?
        .ok_or(MoveError::NotFound)?;
    let current = Stage::parse(&stored).ok_or(MoveError::BadStoredStage)?;
    if current != mv.expected_from {
        return Err(MoveError::Stale { current });
    }
    check_rules(current, &mv).map_err(MoveError::Rule)?;

    // A savepoint, so a failing hook undoes the move even if the caller goes on and commits.
    let mut inner = sqlx::Connection::begin(&mut *conn).await?;
    ss_stage_events::set_stage(
        &mut inner,
        mv.business,
        mv.to.as_str(),
        options.lost_reason.as_deref(),
    )
    .await?;
    let row = ss_stage_events::insert_event(
        &mut inner,
        &NewEvent {
            business_id: mv.business,
            from_stage: Some(current.as_str()),
            to_stage: mv.to.as_str(),
            actor_kind: mv.actor.kind(),
            actor_id: mv.actor.id(),
            evidence_kind: mv.evidence.kind.as_str(),
            evidence_ref: mv.evidence.reference.clone(),
        },
    )
    .await?;
    let event = StageEvent::from_row(row)?;
    for hook in hooks.for_stage(mv.to) {
        hook(&mut inner, &event).await?;
    }
    // Last, right before the commit: the activity line takes the log's chain lock.
    activity::record(
        &mut inner,
        Entry {
            actor: mv.actor.activity_actor(),
            action: "pipeline.card_moved",
            target: Target::new("business", mv.business),
            details: json!({"from": current.as_str(), "to": mv.to.as_str()}),
        },
    )
    .await?;
    inner.commit().await?;
    Ok(event)
}

/// The rules of the board for a move from `current`. A hand move (an admin, or manual evidence)
/// follows `can_hand_move`. Any other move needs a different stage; Paying is entered only with a
/// payment as the evidence and left only by the system (billing).
fn check_rules(current: Stage, mv: &Move) -> Result<(), stage::MoveError> {
    let by_hand =
        matches!(mv.actor, MoveActor::Admin(_)) || mv.evidence.kind == EvidenceKind::Manual;
    if by_hand {
        return stage::can_hand_move(current, mv.to);
    }
    if current == mv.to {
        return Err(stage::MoveError::SameStage);
    }
    if mv.to == Stage::Paying && mv.evidence.kind != EvidenceKind::Payment {
        return Err(stage::MoveError::PayingNeedsPayment);
    }
    if current == Stage::Paying && mv.actor != MoveActor::System {
        return Err(stage::MoveError::PayingIsOwnedByBilling);
    }
    Ok(())
}

// ---- the board -------------------------------------------------------------------------------

/// What the pipeline routes hold.
#[derive(Clone)]
pub struct PipelineState {
    /// The restricted `ss_app` pool.
    pub pool: PgPool,
    /// Where "now" comes from (the system clock, or the test clock on dev and canary).
    pub clock: Arc<dyn Clock>,
    /// The hooks a hand move runs.
    pub hooks: Hooks,
}

/// The stages that wait for the owner: only these can be stuck.
const WAITING: [Stage; 3] = [Stage::OfferSent, Stage::PreviewSent, Stage::OpenedNotPaying];

/// Entered-and-moved-on counts of one column, from a funnel row (or the sum of rows).
fn entered_and_moved(row: &FunnelRow, stage: Stage) -> Option<(i64, i64)> {
    Some(match stage {
        Stage::NotContacted => (row.entered_not_contacted, row.moved_not_contacted),
        Stage::OfferSent => (row.entered_offer_sent, row.moved_offer_sent),
        Stage::SaidBuildIt => (row.entered_said_build_it, row.moved_said_build_it),
        Stage::PreviewSent => (row.entered_preview_sent, row.moved_preview_sent),
        Stage::OpenedNotPaying => (row.entered_opened_not_paying, row.moved_opened_not_paying),
        Stage::Paying | Stage::Lost => return None,
    })
}

/// `moved` of `entered` as a whole percent, rounded half up like
/// `buzz_core::ss::stage::move_on_percent`. `None` when nobody entered the column.
pub fn percent(moved: i64, entered: i64) -> Option<u8> {
    if entered <= 0 {
        return None;
    }
    // The board counts events of the period, so a business that entered before the period and
    // moved on inside it can make `moved` larger than `entered`: never show more than 100.
    let moved = u64::try_from(moved.max(0)).unwrap_or(0);
    let entered = u64::try_from(entered).unwrap_or(1);
    u8::try_from(((moved * 100 + entered / 2) / entered).min(100)).ok()
}

fn add(a: &mut FunnelRow, b: &FunnelRow) {
    a.entered_not_contacted += b.entered_not_contacted;
    a.entered_offer_sent += b.entered_offer_sent;
    a.entered_said_build_it += b.entered_said_build_it;
    a.entered_preview_sent += b.entered_preview_sent;
    a.entered_opened_not_paying += b.entered_opened_not_paying;
    a.entered_paying += b.entered_paying;
    a.moved_not_contacted += b.moved_not_contacted;
    a.moved_offer_sent += b.moved_offer_sent;
    a.moved_said_build_it += b.moved_said_build_it;
    a.moved_preview_sent += b.moved_preview_sent;
    a.moved_opened_not_paying += b.moved_opened_not_paying;
}

/// The period text (`7d`, `30d`, `90d`, any `<n>d`, or `all`) as a number of days.
fn parse_period(text: &str) -> Option<Option<i64>> {
    if text == "all" {
        return Some(None);
    }
    let days: i64 = text.strip_suffix('d')?.parse().ok()?;
    (1..=MAX_PERIOD_DAYS).contains(&days).then_some(Some(days))
}

#[derive(Debug, Deserialize)]
struct BoardParams {
    period: Option<String>,
    campaign: Option<String>,
    entrepreneur: Option<String>,
}

fn parse_filter(
    campaign: Option<&str>,
    entrepreneur: Option<&str>,
) -> Result<BoardFilter, ApiError> {
    let id = |text: Option<&str>, code: &'static str, message: &'static str| {
        text.filter(|t| !t.is_empty())
            .map(|t| Uuid::parse_str(t).map_err(|_| ApiError::bad_request(code, message)))
            .transpose()
    };
    Ok(BoardFilter {
        campaign: id(campaign, "bad_campaign", "That is not a campaign id.")?,
        entrepreneur: id(
            entrepreneur,
            "bad_entrepreneur",
            "That is not an entrepreneur id.",
        )?,
    })
}

/// A whole-number setting, or `default` when it was never changed. Read straight from the
/// versioned table so a key another task registers later reads the same.
async fn int_setting(conn: &mut PgConnection, key: &str, default: i64) -> Result<i64, sqlx::Error> {
    Ok(buzz_db::ss_settings::latest(conn, key)
        .await?
        .and_then(|(_, value)| value.as_i64())
        .unwrap_or(default))
}

fn card_view(card: &CardRow, stuck: bool) -> Value {
    json!({
        "id": card.id,
        "name": card.name,
        "industryId": card.industry_id,
        "location": card.location,
        "stageChangedAt": card.stage_changed_at,
        "lastActivityAt": card.last_activity_at,
        "entrepreneurId": card.entrepreneur_id,
        "stuck": stuck,
    })
}

fn card_is_stuck(card: &CardRow, now: DateTime<Utc>, hours: i64) -> bool {
    Stage::parse(&card.stage).is_some_and(|stage| {
        stage::is_stuck(
            stage,
            card.stage_changed_at,
            now,
            u32::try_from(hours).unwrap_or(u32::MAX),
        )
    })
}

async fn board(
    State(state): State<PipelineState>,
    me: CurrentAdmin,
    Query(params): Query<BoardParams>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let period = params
        .period
        .as_deref()
        .filter(|p| !p.is_empty())
        .unwrap_or("30d");
    let days = parse_period(period)
        .ok_or_else(|| ApiError::bad_request("bad_period", "Use 7d, 30d, 90d or all."))?;
    let filter = parse_filter(params.campaign.as_deref(), params.entrepreneur.as_deref())?;
    let now = state.clock.now();
    let since = days.map(|d| now - Duration::days(d));
    let pool = &state.pool;

    let (hours, plan_cents) = {
        let mut conn = pool.acquire().await?;
        (
            int_setting(&mut conn, "outreach.ignored_hours", DEFAULT_IGNORED_HOURS)
                .await?
                .clamp(1, 720),
            int_setting(&mut conn, "pipeline.assumed_plan_cents", DEFAULT_PLAN_CENTS).await?,
        )
    };
    let stuck_before = now - Duration::hours(hours);

    // Four independent reads, four connections, run together.
    let (counts, stuck, cards, funnel) = tokio::try_join!(
        async {
            let mut conn = pool.acquire().await?;
            ss_stage_events::column_counts(&mut conn, filter).await
        },
        async {
            let mut conn = pool.acquire().await?;
            ss_stage_events::stuck_counts(&mut conn, filter, stuck_before).await
        },
        async {
            let mut conn = pool.acquire().await?;
            ss_stage_events::top_cards(&mut conn, filter, CARDS_PER_COLUMN).await
        },
        async {
            let mut conn = pool.acquire().await?;
            ss_stage_events::funnel(&mut conn, filter, since).await
        },
    )?;
    let campaign_ids: Vec<Uuid> = funnel.iter().filter_map(|r| r.campaign_id).collect();
    let names = {
        let mut conn = pool.acquire().await?;
        ss_stage_events::campaign_names(&mut conn, &campaign_ids).await?
    };

    let count_of = |stage: Stage| {
        counts
            .iter()
            .find(|(s, _)| s == stage.as_str())
            .map_or(0, |(_, n)| *n)
    };
    let stuck_of = |stage: Stage| {
        stuck
            .iter()
            .find(|(s, _)| s == stage.as_str())
            .map_or(0, |(_, n)| *n)
    };
    let mut total = FunnelRow::default();
    for row in &funnel {
        add(&mut total, row);
    }
    let move_on = |stage: Stage| {
        entered_and_moved(&total, stage).and_then(|(entered, moved)| percent(moved, entered))
    };

    let columns: Vec<Value> = Stage::ALL
        .iter()
        .map(|&stage| {
            let count = count_of(stage);
            let shown: Vec<Value> = cards
                .iter()
                .filter(|c| c.stage == stage.as_str())
                .map(|c| card_view(c, card_is_stuck(c, now, hours)))
                .collect();
            json!({
                "stage": stage,
                "count": count,
                "moveOnPercent": move_on(stage),
                "stuck": WAITING.contains(&stage).then(|| stuck_of(stage)),
                "more": count > i64::try_from(shown.len()).unwrap_or(i64::MAX),
                "cards": shown,
            })
        })
        .collect();

    // Where they stop: the share of each waiting column that did not move on, biggest first.
    let mut stops: Vec<(&str, u8)> = [
        ("offerNotAnswered", Stage::OfferSent),
        ("openedNotPaid", Stage::OpenedNotPaying),
        ("previewNotOpened", Stage::PreviewSent),
    ]
    .into_iter()
    .filter_map(|(reason, stage)| move_on(stage).map(|p| (reason, 100 - p)))
    .collect();
    stops.sort_by_key(|(_, p)| std::cmp::Reverse(*p));
    let where_they_stop: Vec<Value> = stops
        .iter()
        .map(|(reason, p)| json!({"reason": reason, "percent": p}))
        .collect();

    let stuck_blocks: Vec<Value> = [
        ("offerIgnored", Stage::OfferSent),
        ("previewUnopened", Stage::PreviewSent),
        ("openedQuiet", Stage::OpenedNotPaying),
    ]
    .iter()
    .map(|(kind, stage)| json!({"kind": kind, "count": stuck_of(*stage)}))
    .collect();

    let mut campaigns: Vec<(Option<(String, String)>, &FunnelRow)> = funnel
        .iter()
        .map(|row| {
            let named = row.campaign_id.and_then(|id| {
                names
                    .iter()
                    .find(|(n, _, _)| *n == id)
                    .map(|(_, name, place)| (name.clone(), place.clone()))
            });
            (named, row)
        })
        .collect();
    // Campaigns by what they found, biggest first; the row for businesses no campaign found last.
    campaigns.sort_by(|(a_name, a), (b_name, b)| {
        a.campaign_id
            .is_none()
            .cmp(&b.campaign_id.is_none())
            .then(b.entered_not_contacted.cmp(&a.entered_not_contacted))
            .then(a_name.cmp(b_name))
    });
    let by_campaign: Vec<Value> = campaigns
        .iter()
        .map(|(named, row)| {
            let build_it = (row.entered_offer_sent > 0).then(|| {
                // One decimal, like the board: 5.8 for 22 of 380.
                let tenths = ((row.moved_offer_sent * 1000 + row.entered_offer_sent / 2)
                    / row.entered_offer_sent)
                    .min(1000);
                tenths as f64 / 10.0
            });
            json!({
                "id": row.campaign_id,
                "name": named.as_ref().map(|(n, _)| n),
                "place": named.as_ref().map(|(_, p)| p),
                "found": row.entered_not_contacted,
                "offersSent": row.entered_offer_sent,
                "saidBuildIt": row.entered_said_build_it,
                "buildItPercent": build_it,
                // Phases 3 and 4 fill these.
                "previews": Value::Null,
                "paying": Value::Null,
                "offerToPayingPercent": Value::Null,
                "costPerClient": Value::Null,
            })
        })
        .collect();

    let in_pipeline = count_of(Stage::SaidBuildIt)
        + count_of(Stage::PreviewSent)
        + count_of(Stage::OpenedNotPaying);
    Ok(Json(json!({
        "period": period,
        "inPipeline": in_pipeline,
        "monthlyValueCents": in_pipeline.saturating_mul(plan_cents),
        "columns": columns,
        "whereTheyStop": where_they_stop,
        "stuck": stuck_blocks,
        "totals": {
            "found": total.entered_not_contacted,
            "offersSent": total.entered_offer_sent,
            "saidBuildIt": total.entered_said_build_it,
        },
        "byCampaign": by_campaign,
        // Phase 4 fills this.
        "keeping": Value::Null,
    })))
}

#[derive(Debug, Deserialize)]
struct ColumnParams {
    cursor: Option<String>,
    limit: Option<i64>,
    campaign: Option<String>,
    entrepreneur: Option<String>,
}

async fn column(
    State(state): State<PipelineState>,
    me: CurrentAdmin,
    Path(stage): Path<String>,
    Query(params): Query<ColumnParams>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let stage = Stage::parse(&stage).ok_or_else(ApiError::not_found)?;
    let filter = parse_filter(params.campaign.as_deref(), params.entrepreneur.as_deref())?;
    let after = match params.cursor.as_deref().filter(|c| !c.is_empty()) {
        None => None,
        Some(c) => {
            let (stage_changed_at, id) = decode_cursor(c).ok_or_else(|| {
                ApiError::bad_request("bad_cursor", "That page marker is not valid.")
            })?;
            Some(CardAfter {
                stage_changed_at,
                id,
            })
        }
    };
    let limit = params.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let now = state.clock.now();
    let (page, hours) = {
        let mut conn = state.pool.acquire().await?;
        let hours = int_setting(&mut conn, "outreach.ignored_hours", DEFAULT_IGNORED_HOURS)
            .await?
            .clamp(1, 720);
        (
            ss_stage_events::column_page(&mut conn, stage.as_str(), filter, after, limit).await?,
            hours,
        )
    };
    let mut cards = page;
    let more = i64::try_from(cards.len()).unwrap_or(i64::MAX) > limit;
    cards.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    let next = match (more, cards.last()) {
        (true, Some(last)) => Some(encode_cursor(last.stage_changed_at, last.id)),
        _ => None,
    };
    let shown: Vec<Value> = cards
        .iter()
        .map(|c| card_view(c, card_is_stuck(c, now, hours)))
        .collect();
    Ok(Json(json!({"stage": stage, "cards": shown, "next": next})))
}

// ---- moving by hand --------------------------------------------------------------------------

/// A move the board refuses, or fails, as the route answers it.
enum MoveFailure {
    Api(ApiError),
    Stale(Stage),
    Rule(stage::MoveError),
}

impl From<ApiError> for MoveFailure {
    fn from(e: ApiError) -> Self {
        MoveFailure::Api(e)
    }
}

impl From<sqlx::Error> for MoveFailure {
    fn from(e: sqlx::Error) -> Self {
        MoveFailure::Api(e.into())
    }
}

impl From<MoveError> for MoveFailure {
    fn from(e: MoveError) -> Self {
        match e {
            MoveError::Rule(rule) => MoveFailure::Rule(rule),
            MoveError::Stale { current } => MoveFailure::Stale(current),
            MoveError::NotFound => MoveFailure::Api(ApiError::not_found()),
            other => {
                tracing::error!(error = %other, "signal story card move failed");
                MoveFailure::Api(ApiError::internal())
            }
        }
    }
}

impl IntoResponse for MoveFailure {
    fn into_response(self) -> Response {
        match self {
            MoveFailure::Api(e) => e.into_response(),
            MoveFailure::Stale(current) => conflict(
                "stage_changed",
                "Someone moved this card. Look at it again.",
                json!({ "currentStage": current }),
            ),
            MoveFailure::Rule(rule) => {
                let (code, message) = match rule {
                    stage::MoveError::PayingNeedsPayment => (
                        "paying_needs_payment",
                        "A card moves to Paying when the payment arrives.",
                    ),
                    stage::MoveError::PayingIsOwnedByBilling => (
                        "paying_is_owned_by_billing",
                        "A paying client leaves Paying through billing.",
                    ),
                    stage::MoveError::SameStage => ("same_stage", "The card is already there."),
                };
                conflict(code, message, json!({}))
            }
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct MoveBody {
    business_id: Uuid,
    to: Stage,
    expected_from: Stage,
}

async fn move_card(
    State(state): State<PipelineState>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Json<Value>, MoveFailure> {
    require(&me, Permission::ApproveDailyList)?;
    let body: MoveBody = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request(
            "bad_body",
            "Send businessId, to and expectedFrom (stage names like offer_sent).",
        )
    })?;
    let mut tx = state.pool.begin().await?;
    let event = move_with(
        &mut tx,
        Move {
            business: body.business_id,
            to: body.to,
            expected_from: body.expected_from,
            actor: MoveActor::Admin(me.id),
            evidence: Evidence::manual(),
        },
        MoveOptions::default(),
        &state.hooks,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(event_view(&event)))
}

fn event_view(event: &StageEvent) -> Value {
    json!({
        "stage": event.to,
        "event": {
            "id": event.id,
            "businessId": event.business,
            "from": event.from,
            "to": event.to,
            "at": event.at,
        },
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LostBody {
    reason: String,
}

async fn mark_lost(
    State(state): State<PipelineState>,
    me: CurrentAdmin,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, MoveFailure> {
    require(&me, Permission::ApproveDailyList)?;
    let id = Uuid::parse_str(&id).map_err(|_| ApiError::not_found())?;
    let body: LostBody = serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("bad_body", "Send {\"reason\": ...}."))?;
    let reason = body.reason.trim().to_owned();
    if reason.is_empty() || reason.chars().count() > MAX_REASON_CHARS {
        return Err(ApiError {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: "reason_required",
            message: "Say why the lead is lost.",
        }
        .into());
    }
    let mut tx = state.pool.begin().await?;
    // The lead is lost from wherever it is now: read the stage under the card's lock.
    let stored = ss_stage_events::lock_card(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let current = Stage::parse(&stored).ok_or_else(ApiError::internal)?;
    let event = move_with(
        &mut tx,
        Move {
            business: id,
            to: Stage::Lost,
            expected_from: current,
            actor: MoveActor::Admin(me.id),
            evidence: Evidence::manual(),
        },
        MoveOptions {
            lost_reason: Some(reason),
        },
        &state.hooks,
    )
    .await?;
    tx.commit().await?;
    Ok(Json(event_view(&event)))
}

/// The pipeline routes. Every one needs a [`CurrentAdmin`] from the sign-in layer. A hand move
/// runs the hooks registered with [`on_enter`].
pub fn routes(pool: PgPool, clock: Arc<dyn Clock>) -> Router {
    routes_with_hooks(pool, clock, global_hooks().clone())
}

/// [`routes`] with the hooks given (a test passes its own set).
pub fn routes_with_hooks(pool: PgPool, clock: Arc<dyn Clock>, hooks: Hooks) -> Router {
    Router::new()
        .route("/api/ss/pipeline", get(board))
        .route("/api/ss/pipeline/columns/{stage}", get(column))
        .route("/api/ss/pipeline/move", post(move_card))
        .route("/api/ss/leads/{id}/lost", post(mark_lost))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(PipelineState { pool, clock, hooks })
}

#[cfg(test)]
mod tests {
    use super::*;
    use buzz_core::ss::stage::{move_on_percent, Entry as StageEntry};

    #[test]
    fn periods_parse() {
        assert_eq!(parse_period("30d"), Some(Some(30)));
        assert_eq!(parse_period("7d"), Some(Some(7)));
        assert_eq!(parse_period("all"), Some(None));
        for bad in ["", "0d", "-1d", "30", "d", "30days", "3651d", "1.5d"] {
            assert_eq!(parse_period(bad), None, "{bad}");
        }
    }

    /// The counts-based percent is the pure rule's percent, wherever there is something to count.
    #[test]
    fn percent_matches_the_pure_rule() {
        for (entered, moved) in [
            (100, 15),
            (3, 1),
            (3, 2),
            (1, 1),
            (7, 7),
            (846, 127),
            (200, 0),
        ] {
            let ids: Vec<Uuid> = (0..entered).map(|_| Uuid::new_v4()).collect();
            let mut events: Vec<StageEntry> = ids
                .iter()
                .map(|b| StageEntry {
                    business: *b,
                    stage: Stage::OfferSent,
                })
                .collect();
            events.extend(ids.iter().take(moved).map(|b| StageEntry {
                business: *b,
                stage: Stage::SaidBuildIt,
            }));
            assert_eq!(
                percent(i64::try_from(moved).unwrap(), i64::from(entered)),
                Some(move_on_percent(&events, Stage::SaidBuildIt)),
                "{moved} of {entered}"
            );
        }
        assert_eq!(percent(0, 0), None);
        // More moved on in the period than entered in it (they entered earlier): never over 100.
        assert_eq!(percent(15, 10), Some(100));
        assert_eq!(percent(1_000_000, 1), Some(100));
    }

    #[test]
    fn rules_for_hand_and_system_moves() {
        let admin = |to| Move {
            business: Uuid::nil(),
            to,
            expected_from: Stage::OfferSent,
            actor: MoveActor::Admin(Uuid::nil()),
            evidence: Evidence::manual(),
        };
        assert_eq!(check_rules(Stage::OfferSent, &admin(Stage::Lost)), Ok(()));
        assert_eq!(
            check_rules(Stage::OfferSent, &admin(Stage::Paying)),
            Err(stage::MoveError::PayingNeedsPayment)
        );
        assert_eq!(
            check_rules(Stage::Paying, &admin(Stage::Lost)),
            Err(stage::MoveError::PayingIsOwnedByBilling)
        );
        assert_eq!(
            check_rules(Stage::OfferSent, &admin(Stage::OfferSent)),
            Err(stage::MoveError::SameStage)
        );
        let system = |to, kind, actor| Move {
            business: Uuid::nil(),
            to,
            expected_from: Stage::OpenedNotPaying,
            actor,
            evidence: Evidence {
                kind,
                reference: None,
            },
        };
        assert_eq!(
            check_rules(
                Stage::OpenedNotPaying,
                &system(Stage::Paying, EvidenceKind::Payment, MoveActor::System)
            ),
            Ok(())
        );
        // Only a payment sets Paying, whoever asks.
        assert_eq!(
            check_rules(
                Stage::OpenedNotPaying,
                &system(Stage::Paying, EvidenceKind::Message, MoveActor::Owner)
            ),
            Err(stage::MoveError::PayingNeedsPayment)
        );
        // Only the system (billing) leaves Paying.
        assert_eq!(
            check_rules(
                Stage::Paying,
                &system(Stage::Lost, EvidenceKind::Message, MoveActor::Owner)
            ),
            Err(stage::MoveError::PayingIsOwnedByBilling)
        );
        assert_eq!(
            check_rules(
                Stage::Paying,
                &system(Stage::Lost, EvidenceKind::System, MoveActor::System)
            ),
            Ok(())
        );
    }
}
