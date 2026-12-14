//! Discovery campaigns: start one, watch it, pause, resume or cancel it, and accept what it found
//! (P2-T21).
//!
//! * `POST /api/ss/campaigns { name, typeIds, location, target, fitNote?, budgetCents,
//!   budgetApproved, parentId? }` starts a campaign and queues its first `scout_find_prospects`
//!   job (origin: the admin's approval of this campaign). `budgetApproved` must be `true`: the
//!   admin approving the budget is part of starting, so anything else is `422 budget_not_approved`
//!   and nothing is created.
//! * `GET /api/ss/campaigns?status=&cursor=&limit=`: newest first, keyset pages.
//! * `GET /api/ss/campaigns/{id}`: the campaign, what it found, the budget used, its search tags
//!   and the four tab counts.
//! * `GET /api/ss/campaigns/{id}/prospects?tab=all|strong|accepted|not_accepted&sort=fit&cursor=`:
//!   best fit first, keyset pages. A row says whether the business has a WhatsApp number, never
//!   the number.
//! * `POST /api/ss/campaigns/{id}/pause | resume | cancel`. Pause and cancel cancel the jobs no
//!   computer holds yet; a job a computer already holds finishes, and its next page is refused
//!   ([`page_allowed`]). Resume queues a fresh find job. Asking for the state a campaign is already
//!   in answers 200 and changes nothing; any other move that makes no sense is `409 wrong_status`.
//! * `POST /api/ss/campaigns/{id}/accept { ids }` (at most 500) accepts prospects of THIS campaign:
//!   one set-based update, one `lead.accepted` activity line and one stage history line per
//!   business that changed. Ids of another campaign are skipped and counted, ids already accepted
//!   are counted, and asking twice changes each row once.
//!
//! Every route needs `ApproveDailyList`.
//!
//! Rust seams other tasks call: [`continue_finding`] (the rule that queues the next find job while
//! a campaign is finding; the discovery task calls it after it records a page) and
//! [`page_allowed`] (whether a page may still be bought for this campaign).
//!
//! Cost shape: see `buzz_db::ss_campaigns`. Tab counts are one grouped query, a page is one
//! campaign range with a top-N sort, accept is one statement plus two set inserts.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use buzz_core::ss::clock::Clock;
use buzz_core::ss::jobs::JobInputs;
use buzz_core::ss::roles::Permission;
use buzz_db::ss_campaigns::{self as store, CampaignRow, ProspectRow, Tab, TabCounts};

use super::activity::{self, Actor, Entry, Target};
use super::jobs::{self, JobId, JobSpec, Origin};
use super::permission::{require, ApiError, CurrentAdmin};
use super::settings;
use super::threads::Cursor;

/// The activity lines this module writes. The activity log refuses a name it does not know.
pub const ACTIONS: [&str; 6] = [
    "campaign.started",
    "campaign.paused",
    "campaign.resumed",
    "campaign.cancelled",
    "campaign.completed",
    "lead.accepted",
];

/// The setting that says how good a fit counts as strong.
pub const STRONG_FIT_KEY: &str = "discovery.strong_fit_min";

/// The most prospects one accept call may name.
pub const MAX_ACCEPT_IDS: usize = 500;
/// Rows in a page when the caller does not say.
pub const DEFAULT_LIMIT: i64 = 50;
/// The most rows one page may hold.
pub const MAX_LIMIT: i64 = 200;
/// The most prospects a campaign may aim for.
pub const MAX_TARGET: i64 = 10_000;
/// The most business types a campaign may name.
pub const MAX_TYPE_IDS: usize = 50;
/// The largest budget one campaign may carry, in cents (R100,000).
pub const MAX_BUDGET_CENTS: i64 = 10_000_000;
/// The largest request body a campaign route reads (500 ids is about 20 KB).
const MAX_BODY_BYTES: usize = 64 * 1024;

const STATUSES: [&str; 4] = ["finding", "paused", "complete", "cancelled"];

/// What the routes hold.
#[derive(Clone)]
pub struct CampaignsState {
    /// The relay's database pool, running as `ss_app`.
    pub pool: PgPool,
    /// Where "now" comes from (the relay's clock, the test clock on dev and canary).
    pub clock: Arc<dyn Clock>,
}

// ---- errors --------------------------------------------------------------------------------

fn unprocessable(code: &'static str, message: &'static str) -> ApiError {
    ApiError {
        status: StatusCode::UNPROCESSABLE_ENTITY,
        code,
        message,
    }
}

fn wrong_status(current: &str) -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({
            "error": "wrong_status",
            "message": "This campaign cannot do that in its current state.",
            "status": current,
        })),
    )
        .into_response()
}

fn bad_cursor() -> ApiError {
    ApiError::bad_request("bad_cursor", "That page marker is not one we gave you.")
}

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

// ---- the rules other tasks call ------------------------------------------------------------

/// Queue the campaign's next find job: `n` is how many find jobs it has had, so a job that was
/// cancelled never blocks the one that replaces it.
async fn enqueue_find(
    tx: &mut PgConnection,
    campaign_id: Uuid,
    origin: Origin,
    now: DateTime<Utc>,
) -> Result<JobId, sqlx::Error> {
    let n = store::find_jobs_ever(tx, campaign_id).await?;
    jobs::enqueue(
        tx,
        JobSpec {
            inputs: JobInputs::ScoutFindProspects { campaign_id },
            dedupe_key: format!("campaign:{campaign_id}:find:{n}"),
            run_after: now,
            business_id: None,
            campaign_id: Some(campaign_id),
        },
        origin,
    )
    .await
}

/// Whether another page may still be bought for this campaign: it is finding, under its target
/// and under its budget. A job that was running when the campaign was paused or cancelled finishes
/// its page, and the discovery task asks this before the next one.
pub async fn page_allowed(conn: &mut PgConnection, campaign_id: Uuid) -> Result<bool, sqlx::Error> {
    let row: Option<(String, i32, i32, i64, i64)> = sqlx::query_as(
        "SELECT status, found_count, target, spent_cents, budget_cents FROM ss_campaigns WHERE id = $1",
    )
    .bind(campaign_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.is_some_and(|(status, found, target, spent, budget)| {
        status == "finding" && found < target && spent < budget
    }))
}

/// The rule that keeps a finding campaign going: queue its next find job when none is open. Does
/// nothing unless the campaign is finding. A campaign that reached its target or spent its budget
/// is marked complete here instead. The campaign row is locked, so two callers take turns and the
/// second finds the job the first queued. Returns the job queued, if any.
pub async fn continue_finding(
    tx: &mut PgConnection,
    campaign_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<JobId>, ApiError> {
    let Some(campaign) = store::get_for_update(tx, campaign_id).await? else {
        return Ok(None);
    };
    if campaign.status != "finding" {
        return Ok(None);
    }
    if campaign.found_count >= campaign.target || campaign.spent_cents >= campaign.budget_cents {
        store::set_status(tx, campaign_id, "complete", Some(now)).await?;
        activity::record(
            tx,
            Entry {
                actor: Actor::system(),
                action: "campaign.completed",
                target: Target::new("campaign", campaign_id),
                details: json!({
                    "found": campaign.found_count,
                    "target": campaign.target,
                    "spentCents": campaign.spent_cents,
                    "budgetCents": campaign.budget_cents,
                }),
            },
        )
        .await?;
        return Ok(None);
    }
    if store::open_find_jobs(tx, campaign_id).await? > 0 {
        return Ok(None);
    }
    Ok(Some(
        enqueue_find(tx, campaign_id, Origin::Rule("campaign_page"), now).await?,
    ))
}

// ---- views ---------------------------------------------------------------------------------

/// The campaign as JSON (the discovery tools show the same shape to the Scout).
pub(crate) fn campaign_json(c: &CampaignRow) -> Value {
    json!({
        "id": c.id,
        "name": c.name,
        "typeIds": c.business_type_ids,
        "location": c.location,
        "target": c.target,
        "found": c.found_count,
        "fitNote": c.fit_note,
        "budgetCents": c.budget_cents,
        "budgetUsedCents": c.spent_cents,
        "budgetApprovedAt": c.budget_approved_at.map(rfc3339),
        "status": c.status,
        "tags": c.search_tags,
        "parentId": c.parent_id,
        "startedAt": rfc3339(c.started_at),
        "finishedAt": c.finished_at.map(rfc3339),
        "createdAt": rfc3339(c.created_at),
    })
}

fn counts_json(counts: TabCounts) -> Value {
    json!({
        "all": counts.all,
        "strong": counts.strong,
        "accepted": counts.accepted,
        "notAccepted": counts.not_accepted,
    })
}

/// How strong a fit must be, from the settings.
async fn strong_fit_min(conn: &mut PgConnection) -> Result<i16, ApiError> {
    let value = settings::get_conn(conn, STRONG_FIT_KEY)
        .await
        .map_err(|e| match e {
            settings::SettingError::Database(e) => ApiError::from(e),
            _ => ApiError::internal(),
        })?;
    Ok(value
        .as_i64()
        .and_then(|v| i16::try_from(v).ok())
        .unwrap_or(85))
}

async fn detail(conn: &mut PgConnection, campaign: &CampaignRow) -> Result<Value, ApiError> {
    let strong = strong_fit_min(conn).await?;
    let counts = store::tab_counts(conn, campaign.id, strong).await?;
    let mut view = campaign_json(campaign);
    if let Some(map) = view.as_object_mut() {
        map.insert("counts".to_owned(), counts_json(counts));
        map.insert("strongFitMin".to_owned(), json!(strong));
    }
    Ok(view)
}

fn prospect_json(row: &ProspectRow, strong: i16) -> Value {
    json!({
        "id": row.id,
        "name": row.name,
        "location": row.location,
        "website": row.website,
        "industryId": row.industry_id,
        "businessTypeId": row.business_type_id,
        "ratingHundredths": row.rating_hundredths,
        "reviewCount": row.review_count,
        "fit": row.fit_score,
        "fitLabel": match row.fit_score {
            Some(score) if score >= strong => "strong",
            Some(_) => "possible",
            None => "unscored",
        },
        "signals": row.fit_signals,
        "hasWhatsapp": row.has_whatsapp,
        "accepted": row.accepted_at.is_some(),
        "acceptedAt": row.accepted_at.map(rfc3339),
    })
}

// ---- routes --------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct NewBody {
    name: String,
    type_ids: Vec<String>,
    location: String,
    target: i64,
    #[serde(default)]
    fit_note: Option<String>,
    budget_cents: i64,
    budget_approved: bool,
    #[serde(default)]
    parent_id: Option<Uuid>,
}

async fn start(
    State(st): State<CampaignsState>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Response, ApiError> {
    require(&me, Permission::ApproveDailyList)?;
    let body: NewBody = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request(
            "bad_body",
            "Send name, typeIds, location, target, budgetCents and budgetApproved.",
        )
    })?;
    if !body.budget_approved {
        return Err(unprocessable(
            "budget_not_approved",
            "Approve the budget to start this campaign.",
        ));
    }
    let name = body.name.trim();
    if name.is_empty() || name.chars().count() > 200 || name.chars().any(char::is_control) {
        return Err(unprocessable(
            "invalid_name",
            "The name is 1 to 200 characters.",
        ));
    }
    let location = body.location.trim();
    if location.is_empty()
        || location.chars().count() > 200
        || location.chars().any(char::is_control)
    {
        return Err(unprocessable(
            "invalid_location",
            "The location is 1 to 200 characters.",
        ));
    }
    let mut type_ids: Vec<String> = Vec::new();
    for raw in &body.type_ids {
        let id = raw.trim();
        if id.is_empty() || id.chars().count() > 100 || id.chars().any(char::is_control) {
            return Err(unprocessable(
                "invalid_type_ids",
                "Each business type is 1 to 100 characters.",
            ));
        }
        if !type_ids.iter().any(|seen| seen == id) {
            type_ids.push(id.to_owned());
        }
    }
    if type_ids.is_empty() || type_ids.len() > MAX_TYPE_IDS {
        return Err(unprocessable(
            "invalid_type_ids",
            "Pick 1 to 50 business types.",
        ));
    }
    if !(1..=MAX_TARGET).contains(&body.target) {
        return Err(unprocessable(
            "invalid_target",
            "The target is 1 to 10,000 prospects.",
        ));
    }
    if !(1..=MAX_BUDGET_CENTS).contains(&body.budget_cents) {
        return Err(unprocessable(
            "invalid_budget",
            "The budget is a whole number of cents, at least 1.",
        ));
    }
    let fit_note = body
        .fit_note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());
    if fit_note.is_some_and(|n| n.chars().count() > 2000) {
        return Err(unprocessable(
            "invalid_fit_note",
            "The fit note is at most 2000 characters.",
        ));
    }

    let now = st.clock.now();
    let mut tx = st.pool.begin().await?;
    if let Some(parent) = body.parent_id {
        if !store::exists(&mut tx, parent).await? {
            return Err(unprocessable(
                "parent_not_found",
                "The campaign to start from does not exist.",
            ));
        }
    }
    let campaign = store::insert(
        &mut tx,
        &store::NewCampaign {
            name,
            business_type_ids: &type_ids,
            location,
            target: i32::try_from(body.target).unwrap_or(i32::MAX),
            fit_note,
            budget_cents: body.budget_cents,
            approved_by: me.id,
            // Scout starts from the business types; the discovery task widens them.
            search_tags: &type_ids,
            parent_id: body.parent_id,
            now,
        },
    )
    .await?;
    enqueue_find(
        &mut tx,
        campaign.id,
        Origin::AdminApproval {
            admin: me.id,
            approval: campaign.id,
        },
        now,
    )
    .await?;
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(me.id),
            action: "campaign.started",
            target: Target::new("campaign", campaign.id),
            details: json!({
                "name": campaign.name,
                "target": campaign.target,
                "budgetCents": campaign.budget_cents,
                "parentId": campaign.parent_id,
            }),
        },
    )
    .await?;
    let view = detail(&mut tx, &campaign).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(view)).into_response())
}

#[derive(Deserialize)]
struct ListQuery {
    status: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}

async fn list(
    State(st): State<CampaignsState>,
    me: CurrentAdmin,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ApproveDailyList)?;
    let status = match q.status.as_deref() {
        None | Some("") => None,
        Some(s) => Some(
            STATUSES
                .iter()
                .find(|known| **known == s)
                .copied()
                .ok_or_else(|| {
                    ApiError::bad_request("invalid_field", "That is not a campaign status.")
                })?,
        ),
    };
    let after = match q.cursor.as_deref() {
        None | Some("") => None,
        Some(c) => {
            let cursor = c.parse::<Cursor>().map_err(|()| bad_cursor())?;
            Some((cursor.at, cursor.id))
        }
    };
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let mut conn = st.pool.acquire().await?;
    let mut rows = store::list_page(&mut conn, status, after, limit + 1).await?;
    let next = if rows.len() as i64 > limit {
        rows.truncate(limit as usize);
        rows.last().map(|c| {
            Cursor {
                at: c.created_at,
                id: c.id,
            }
            .to_string()
        })
    } else {
        None
    };
    Ok(Json(json!({
        "campaigns": rows.iter().map(campaign_json).collect::<Vec<_>>(),
        "nextCursor": next,
    })))
}

async fn one(
    State(st): State<CampaignsState>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ApproveDailyList)?;
    let mut conn = st.pool.acquire().await?;
    let campaign = store::get(&mut conn, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok(Json(detail(&mut conn, &campaign).await?))
}

#[derive(Deserialize)]
struct ProspectsQuery {
    tab: Option<String>,
    sort: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}

fn encode_prospect_cursor(fit: Option<i16>, id: Uuid) -> String {
    format!("{}.{id}", fit.unwrap_or(-1))
}

fn decode_prospect_cursor(text: &str) -> Option<(i16, Uuid)> {
    let (fit, id) = text.split_once('.')?;
    let fit: i16 = fit.parse().ok()?;
    ((-1..=100).contains(&fit)).then_some(())?;
    Some((fit, Uuid::try_parse(id).ok()?))
}

async fn prospects(
    State(st): State<CampaignsState>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
    Query(q): Query<ProspectsQuery>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ApproveDailyList)?;
    let tab = match q.tab.as_deref() {
        None | Some("") => Tab::All,
        Some(t) => Tab::parse(t).ok_or_else(|| {
            ApiError::bad_request(
                "invalid_field",
                "The tab is all, strong, accepted or not_accepted.",
            )
        })?,
    };
    if !matches!(q.sort.as_deref(), None | Some("") | Some("fit")) {
        return Err(ApiError::bad_request(
            "invalid_field",
            "Prospects are sorted by fit.",
        ));
    }
    let after = match q.cursor.as_deref() {
        None | Some("") => None,
        Some(c) => Some(decode_prospect_cursor(c).ok_or_else(bad_cursor)?),
    };
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let mut conn = st.pool.acquire().await?;
    if !store::exists(&mut conn, id).await? {
        return Err(ApiError::not_found());
    }
    let strong = strong_fit_min(&mut conn).await?;
    let mut rows = store::prospects_page(&mut conn, id, tab, strong, after, limit + 1).await?;
    let next = if rows.len() as i64 > limit {
        rows.truncate(limit as usize);
        rows.last()
            .map(|r| encode_prospect_cursor(r.fit_score, r.id))
    } else {
        None
    };
    // The counts ride on the first page only: later pages are the same list, further down.
    let counts = if after.is_none() {
        Some(counts_json(store::tab_counts(&mut conn, id, strong).await?))
    } else {
        None
    };
    Ok(Json(json!({
        "prospects": rows.iter().map(|r| prospect_json(r, strong)).collect::<Vec<_>>(),
        "counts": counts,
        "nextCursor": next,
    })))
}

/// The three moves of a running campaign.
#[derive(Clone, Copy)]
enum Move {
    Pause,
    Resume,
    Cancel,
}

impl Move {
    fn action(self) -> &'static str {
        match self {
            Move::Pause => "campaign.paused",
            Move::Resume => "campaign.resumed",
            Move::Cancel => "campaign.cancelled",
        }
    }

    fn target_status(self) -> &'static str {
        match self {
            Move::Pause => "paused",
            Move::Resume => "finding",
            Move::Cancel => "cancelled",
        }
    }

    /// Whether the move is allowed from `status` (a campaign already in the target status is
    /// handled before this).
    fn allowed_from(self, status: &str) -> bool {
        match self {
            Move::Pause => status == "finding",
            Move::Resume => status == "paused",
            Move::Cancel => matches!(status, "finding" | "paused"),
        }
    }
}

async fn transition(
    st: CampaignsState,
    me: CurrentAdmin,
    id: Uuid,
    mv: Move,
) -> Result<Response, ApiError> {
    require(&me, Permission::ApproveDailyList)?;
    let now = st.clock.now();
    let mut tx = st.pool.begin().await?;
    let campaign = store::get_for_update(&mut tx, id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if campaign.status == mv.target_status() {
        // Already there: nothing changes and nothing is written.
        let view = detail(&mut tx, &campaign).await?;
        return Ok(Json(view).into_response());
    }
    if !mv.allowed_from(&campaign.status) {
        return Ok(wrong_status(&campaign.status));
    }
    // Resuming a campaign that already found its target or spent its budget completes it
    // instead of finding again (the same rule `continue_finding` applies).
    if matches!(mv, Move::Resume)
        && (campaign.found_count >= campaign.target
            || campaign.spent_cents >= campaign.budget_cents)
    {
        store::set_status(&mut tx, id, "complete", Some(now)).await?;
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: "campaign.completed",
                target: Target::new("campaign", id),
                details: json!({
                    "found": campaign.found_count,
                    "target": campaign.target,
                    "spentCents": campaign.spent_cents,
                    "budgetCents": campaign.budget_cents,
                }),
            },
        )
        .await?;
        let updated = store::get(&mut tx, id)
            .await?
            .ok_or_else(ApiError::internal)?;
        let view = detail(&mut tx, &updated).await?;
        tx.commit().await?;
        return Ok(Json(view).into_response());
    }
    let finished = matches!(mv, Move::Cancel).then_some(now);
    store::set_status(&mut tx, id, mv.target_status(), finished).await?;
    let mut cancelled_jobs = 0;
    match mv {
        // Stopping takes back the jobs no computer holds; one a computer holds finishes its page.
        Move::Pause | Move::Cancel => {
            cancelled_jobs = store::cancel_queued_jobs(&mut tx, id, now).await?;
        }
        Move::Resume => {
            enqueue_find(
                &mut tx,
                id,
                Origin::AdminApproval {
                    admin: me.id,
                    approval: id,
                },
                now,
            )
            .await?;
        }
    }
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(me.id),
            action: mv.action(),
            target: Target::new("campaign", id),
            details: json!({"from": campaign.status, "cancelledJobs": cancelled_jobs}),
        },
    )
    .await?;
    let updated = store::get(&mut tx, id)
        .await?
        .ok_or_else(ApiError::internal)?;
    let view = detail(&mut tx, &updated).await?;
    tx.commit().await?;
    Ok(Json(view).into_response())
}

async fn pause(
    State(st): State<CampaignsState>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    transition(st, me, id, Move::Pause).await
}

async fn resume(
    State(st): State<CampaignsState>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    transition(st, me, id, Move::Resume).await
}

async fn cancel(
    State(st): State<CampaignsState>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
) -> Result<Response, ApiError> {
    transition(st, me, id, Move::Cancel).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AcceptBody {
    ids: Vec<Uuid>,
}

async fn accept(
    State(st): State<CampaignsState>,
    me: CurrentAdmin,
    Path(id): Path<Uuid>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ApproveDailyList)?;
    let body: AcceptBody = serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("bad_body", "Send { ids } with business ids."))?;
    let mut ids = body.ids;
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Err(unprocessable("ids_required", "Pick at least one prospect."));
    }
    if ids.len() > MAX_ACCEPT_IDS {
        return Err(unprocessable(
            "too_many_ids",
            "Accept at most 500 prospects at a time.",
        ));
    }
    let mut tx = st.pool.begin().await?;
    if !store::exists(&mut tx, id).await? {
        return Err(ApiError::not_found());
    }
    let changed = store::accept(&mut tx, id, &ids, me.id, st.clock.now()).await?;
    let in_campaign = store::count_in_campaign(&mut tx, id, &ids).await?;
    if !changed.is_empty() {
        store::insert_accept_events(&mut tx, &changed, me.id).await?;
    }
    // One line per business that changed, in id order, written as one batch: one chain lock,
    // one head read and ONE insert statement for all of them (the 2s bar at 500 ids).
    let mut lines = changed.clone();
    lines.sort_unstable();
    let entries: Vec<Entry<'_>> = lines
        .into_iter()
        .map(|business| Entry {
            actor: Actor::admin(me.id),
            action: "lead.accepted",
            target: Target::new("business", business),
            details: json!({"campaignId": id}),
        })
        .collect();
    activity::record_many(&mut tx, entries).await?;
    tx.commit().await?;
    let accepted = changed.len() as i64;
    Ok(Json(json!({
        "accepted": accepted,
        "alreadyAccepted": in_campaign - accepted,
        "skipped": ids.len() as i64 - in_campaign,
    })))
}

/// The campaign routes. Every one needs a `CurrentAdmin` from the sign-in layer.
pub fn router(pool: PgPool, clock: Arc<dyn Clock>) -> Router {
    Router::new()
        .route("/api/ss/campaigns", get(list).post(start))
        .route("/api/ss/campaigns/{id}", get(one))
        .route("/api/ss/campaigns/{id}/prospects", get(prospects))
        .route("/api/ss/campaigns/{id}/pause", post(pause))
        .route("/api/ss/campaigns/{id}/resume", post(resume))
        .route("/api/ss/campaigns/{id}/cancel", post(cancel))
        .route("/api/ss/campaigns/{id}/accept", post(accept))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(CampaignsState { pool, clock })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prospect_cursor_round_trips() {
        let id = Uuid::new_v4();
        assert_eq!(
            decode_prospect_cursor(&encode_prospect_cursor(Some(92), id)),
            Some((92, id))
        );
        assert_eq!(
            decode_prospect_cursor(&encode_prospect_cursor(None, id)),
            Some((-1, id))
        );
        assert_eq!(decode_prospect_cursor("101.x"), None);
        assert_eq!(decode_prospect_cursor("nope"), None);
        assert_eq!(decode_prospect_cursor(&format!("500.{id}")), None);
    }

    #[test]
    fn the_moves_follow_the_status_table() {
        assert!(Move::Pause.allowed_from("finding"));
        assert!(!Move::Pause.allowed_from("complete"));
        assert!(Move::Resume.allowed_from("paused"));
        assert!(!Move::Resume.allowed_from("cancelled"));
        assert!(Move::Cancel.allowed_from("paused"));
        assert!(!Move::Cancel.allowed_from("complete"));
    }
}
