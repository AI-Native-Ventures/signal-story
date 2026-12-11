//! Leads: the list, one lead and adding one by hand.
//!
//! * `GET /api/ss/leads?stage=&whatsapp=&campaign=&location=&cursor=&limit=50`: one page of leads,
//!   newest activity first, the tab counts (first page only: a request with a `cursor` answers
//!   `counts: null`) and a `next` cursor. `stage` is a tab (`all`,
//!   `notContacted`, `offerSent`, `saidBuildIt`, `previewSent`, `withEntrepreneur`, `paying`,
//!   `lost`); the seven tabs add up to `all`. Needs `SeeHomePipelineNeeds`.
//! * `GET /api/ss/leads/{id}`: one lead and its stage history. Needs `SeeHomePipelineNeeds`.
//! * `POST /api/ss/leads { name, contactName, waNumber, email?, website?, industry, location }`:
//!   adds a lead, `201` with the lead, or `409 { error: "lead_exists", existingId }` when the
//!   number (in any format), the name and place already belong to a business. Needs
//!   `ApproveDailyList`.
//!
//! A prospect (Scout found it, nobody accepted it) never appears here: not in the rows, not in
//! the counts, not by id. Adding a lead for a business that is still a prospect accepts it.
//!
//! Tabs: the Leads board has seven tabs that add up to the total. "With an entrepreneur" is a
//! filter on top of the stages (an entrepreneur has the lead and it is not Paying or Lost), so a
//! lead an entrepreneur has counts only there. "Preview sent" also holds the leads that opened
//! the preview and have not paid (the board has no tab of their own).
//!
//! Cost shape: see `buzz_db::ss_businesses`. A page is one merged index scan (at most 7 x 51
//! index entries) and one grouped count, run on two connections at once, plus three set queries
//! over the page's ids for the WhatsApp words. Adding a lead is one insert and two appends.

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use chrono::{DateTime, TimeZone, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use buzz_core::ss::roles::Permission;
use buzz_db::ss_businesses::{
    self, AcceptedBy, After, Counts, LeadDetail, LeadFilter, LeadRow, ProspectIn, Source, Tab,
    Whatsapp,
};
use buzz_db::ss_stage_events::{self, NewEvent};

use super::activity::{self, Actor, Entry, Target};
use super::permission::{require, ApiError, CurrentAdmin};
use crate::whatsapp::policy::normalize_wa_id;

/// Rows in a page when the caller does not say.
pub const DEFAULT_LIMIT: i64 = 50;
/// The most rows one page may hold.
pub const MAX_LIMIT: i64 = 200;
/// The largest request body a leads route reads.
const MAX_BODY_BYTES: usize = 16 * 1024;
/// How many stage history lines one lead shows.
const HISTORY_LINES: i64 = 50;

/// An error body with extra fields (`existingId`, `currentStage`) beyond the usual two.
pub(super) fn conflict(code: &'static str, message: &'static str, extra: Value) -> Response {
    let mut body = json!({"error": code, "message": message});
    if let (Some(map), Value::Object(more)) = (body.as_object_mut(), extra) {
        map.extend(more);
    }
    (StatusCode::CONFLICT, Json(body)).into_response()
}

/// A request whose body does not hold up: `422` with the code a screen can show.
fn invalid(code: &'static str, message: &'static str) -> ApiError {
    ApiError {
        status: StatusCode::UNPROCESSABLE_ENTITY,
        code,
        message,
    }
}

/// The keyset cursor for a row: its time in microseconds and its id.
pub(super) fn encode_cursor(at: DateTime<Utc>, id: Uuid) -> String {
    format!("{}_{}", at.timestamp_micros(), id.simple())
}

/// Read a cursor made by [`encode_cursor`].
pub(super) fn decode_cursor(text: &str) -> Option<(DateTime<Utc>, Uuid)> {
    let (micros, id) = text.split_once('_')?;
    let at = Utc.timestamp_micros(micros.parse().ok()?).single()?;
    Some((at, Uuid::parse_str(id).ok()?))
}

/// A WhatsApp number as a person writes it: `079 555 0176` for a South African number, the plus
/// form for any other.
pub(super) fn display_phone(wa_id: &str) -> String {
    match wa_id.strip_prefix("27") {
        Some(rest) if wa_id.len() == 11 => {
            format!("0{} {} {}", &rest[..2], &rest[2..5], &rest[5..])
        }
        _ => format!("+{wa_id}"),
    }
}

#[derive(Debug, Deserialize)]
struct ListParams {
    stage: Option<String>,
    whatsapp: Option<String>,
    campaign: Option<String>,
    location: Option<String>,
    cursor: Option<String>,
    limit: Option<i64>,
}

fn row_view(row: &LeadRow, whatsapp: Option<Whatsapp>) -> Value {
    json!({
        "id": row.id,
        "name": row.name,
        "contactName": row.contact_name,
        "phone": row.wa_id.as_deref().map(display_phone),
        "location": row.location,
        "industryId": row.industry_id,
        "stage": Tab::of(&row.stage, row.entrepreneur_id.is_some()).as_str(),
        "pipelineStage": row.stage,
        "whatsapp": whatsapp.map(Whatsapp::as_str),
        "entrepreneurId": row.entrepreneur_id,
        "campaignId": row.campaign_id,
        "fitScore": row.fit_score,
        "stageChangedAt": row.stage_changed_at,
        "lastActivityAt": row.last_activity_at,
    })
}

fn counts_view(c: &Counts) -> Value {
    json!({
        "all": c.all,
        "notContacted": c.not_contacted,
        "offerSent": c.offer_sent,
        "saidBuildIt": c.said_build_it,
        "previewSent": c.preview_sent,
        "withEntrepreneur": c.with_entrepreneur,
        "paying": c.paying,
        "lost": c.lost,
    })
}

async fn list_leads(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    Query(params): Query<ListParams>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let tab = Tab::parse(params.stage.as_deref().unwrap_or(""))
        .ok_or_else(|| ApiError::bad_request("bad_stage", "That is not a lead tab."))?;
    let whatsapp = match params.whatsapp.as_deref().filter(|w| !w.is_empty()) {
        None => None,
        Some(w) => Some(Whatsapp::parse(w).ok_or_else(|| {
            ApiError::bad_request("bad_whatsapp", "That is not a WhatsApp status.")
        })?),
    };
    let campaign = match params.campaign.as_deref().filter(|c| !c.is_empty()) {
        None => None,
        Some(c) => Some(
            Uuid::parse_str(c)
                .map_err(|_| ApiError::bad_request("bad_campaign", "That is not a campaign id."))?,
        ),
    };
    let location = params
        .location
        .map(|l| l.trim().to_owned())
        .filter(|l| !l.is_empty());
    let after = match params.cursor.as_deref().filter(|c| !c.is_empty()) {
        None => None,
        Some(c) => {
            let (last_activity_at, id) = decode_cursor(c).ok_or_else(|| {
                ApiError::bad_request("bad_cursor", "That page marker is not valid.")
            })?;
            Some(After {
                last_activity_at,
                id,
            })
        }
    };
    let limit = params.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let filter = LeadFilter {
        campaign,
        location,
        whatsapp,
    };

    // The page and the counts do not depend on each other: two connections, run together. Only
    // the first page counts: a next page is asked for with a cursor and answers `counts: null`
    // (the client keeps the counts of the first page), so paging never re-counts the table.
    let (page, counts) = tokio::try_join!(
        async {
            let mut conn = pool.acquire().await?;
            ss_businesses::list_leads(&mut conn, tab, &filter, after, limit).await
        },
        async {
            if after.is_some() {
                return Ok(None);
            }
            let mut conn = pool.acquire().await?;
            ss_businesses::lead_counts(&mut conn, &filter)
                .await
                .map(Some)
        },
    )?;
    let mut rows = page;
    let more = i64::try_from(rows.len()).unwrap_or(i64::MAX) > limit;
    rows.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let statuses = {
        let mut conn = pool.acquire().await?;
        ss_businesses::whatsapp_status(&mut conn, &ids).await?
    };
    let next = match (more, rows.last()) {
        (true, Some(last)) => Some(encode_cursor(last.last_activity_at, last.id)),
        _ => None,
    };
    let views: Vec<Value> = rows
        .iter()
        .map(|row| {
            let status = statuses
                .iter()
                .find(|(id, _)| *id == row.id)
                .map(|(_, s)| *s);
            row_view(row, status)
        })
        .collect();
    Ok(Json(json!({
        "rows": views,
        "counts": counts.as_ref().map(counts_view),
        "next": next,
    })))
}

fn detail_view(
    lead: &LeadDetail,
    whatsapp: Option<Whatsapp>,
    history: &[ss_stage_events::StageEventRow],
) -> Value {
    json!({
        "id": lead.id,
        "name": lead.name,
        "contactName": lead.contact_name,
        "phone": lead.wa_id.as_deref().map(display_phone),
        "email": lead.email,
        "website": lead.website,
        "industryId": lead.industry_id,
        "businessTypeId": lead.business_type_id,
        "location": lead.location,
        "source": lead.source,
        "campaign": lead.campaign_id.map(|id| json!({"id": id, "name": lead.campaign_name})),
        "fit": {
            "score": lead.fit_score,
            "signals": lead.fit_signals,
            "ratingHundredths": lead.rating_hundredths,
            "reviewCount": lead.review_count,
        },
        "stage": Tab::of(&lead.stage, lead.entrepreneur_id.is_some()).as_str(),
        "pipelineStage": lead.stage,
        "lostReason": lead.lost_reason,
        "entrepreneurId": lead.entrepreneur_id,
        "whatsapp": whatsapp.map(Whatsapp::as_str),
        "language": lead.language,
        "foundAt": lead.created_at,
        "acceptedAt": lead.accepted_at,
        "stageChangedAt": lead.stage_changed_at,
        "lastActivityAt": lead.last_activity_at,
        "stageHistory": history.iter().map(|e| json!({
            "at": e.at,
            "from": e.from_stage,
            "to": e.to_stage,
            "actorKind": e.actor_kind,
            "evidenceKind": e.evidence_kind,
        })).collect::<Vec<_>>(),
    })
}

/// One lead as the detail route shows it, or `None` when there is no such lead.
async fn load_detail(pool: &PgPool, id: Uuid) -> Result<Option<Value>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    let Some(lead) = ss_businesses::get_lead(&mut conn, id).await? else {
        return Ok(None);
    };
    let whatsapp = ss_businesses::whatsapp_status(&mut conn, &[id])
        .await?
        .into_iter()
        .next()
        .map(|(_, w)| w);
    let history = ss_stage_events::history(&mut conn, id, HISTORY_LINES).await?;
    Ok(Some(detail_view(&lead, whatsapp, &history)))
}

async fn get_lead(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let id = Uuid::parse_str(&id).map_err(|_| ApiError::not_found())?;
    load_detail(&pool, id)
        .await?
        .map(Json)
        .ok_or_else(ApiError::not_found)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct AddBody {
    name: String,
    contact_name: String,
    wa_number: String,
    email: Option<String>,
    website: Option<String>,
    industry: String,
    location: String,
}

/// The text with its ends trimmed, or an error when it is empty or over `max` characters.
fn required(
    text: &str,
    max: usize,
    code: &'static str,
    message: &'static str,
) -> Result<String, ApiError> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > max {
        return Err(invalid(code, message));
    }
    Ok(text.to_owned())
}

/// The text trimmed, `None` when empty, an error when over `max` characters or when it has
/// whitespace inside or lacks what `must_hold` asks for.
fn optional_token(
    text: Option<&str>,
    max: usize,
    must_hold: impl Fn(&str) -> bool,
    code: &'static str,
    message: &'static str,
) -> Result<Option<String>, ApiError> {
    let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if text.chars().count() > max || text.chars().any(char::is_whitespace) || !must_hold(text) {
        return Err(invalid(code, message));
    }
    Ok(Some(text.to_owned()))
}

fn parse_add(body: &[u8]) -> Result<ProspectIn, ApiError> {
    let body: AddBody = serde_json::from_slice(body).map_err(|_| {
        ApiError::bad_request(
            "bad_body",
            "Send name, contactName, waNumber, industry and location.",
        )
    })?;
    let name = required(&body.name, 200, "name_required", "Give the business name.")?;
    let contact = required(
        &body.contact_name,
        200,
        "contact_name_required",
        "Give the name of the person to ask for.",
    )?;
    let wa_id = normalize_wa_id(&body.wa_number).ok_or_else(|| {
        invalid(
            "invalid_number",
            "That does not look like a WhatsApp number.",
        )
    })?;
    let industry = required(
        &body.industry,
        100,
        "industry_required",
        "Pick an industry.",
    )?;
    let location = required(&body.location, 200, "location_required", "Give the place.")?;
    let email = optional_token(
        body.email.as_deref(),
        254,
        |e| e.contains('@'),
        "invalid_email",
        "That does not look like an email address.",
    )?;
    let website = optional_token(
        body.website.as_deref(),
        300,
        |_| true,
        "invalid_website",
        "That does not look like a website address.",
    )?;
    let mut input = ProspectIn::new(name, Source::Manual);
    input.contact_name = Some(contact);
    input.wa_id = Some(wa_id);
    input.email = email;
    input.website = website;
    input.industry_id = Some(industry);
    input.location = Some(location);
    Ok(input)
}

fn lead_exists(id: Uuid) -> Response {
    conflict(
        "lead_exists",
        "This business already exists in Leads.",
        json!({ "existingId": id }),
    )
}

async fn add_lead(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Response, ApiError> {
    // Who you are, then what your role allows, only then what you sent.
    require(&me, Permission::ApproveDailyList)?;
    let mut input = parse_add(&body)?;
    input.accepted_by = Some(AcceptedBy::Admin(me.id));

    let mut tx = pool.begin().await?;
    let found = ss_businesses::upsert_prospect(&mut tx, &input).await?;
    let mut promoted = false;
    if !found.created {
        if found.accepted {
            return Ok(lead_exists(found.id));
        }
        // Scout found it and nobody accepted it: adding it by hand accepts it.
        match ss_businesses::accept_prospect(&mut tx, found.id, me.id, &input).await {
            Ok(true) => promoted = true,
            Ok(false) => return Ok(lead_exists(found.id)),
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                // The number belongs to another business: that is the existing one.
                drop(tx);
                let mut conn = pool.acquire().await?;
                let wa_id = input.wa_id.as_deref().unwrap_or_default();
                return match ss_businesses::lead_id_by_wa_id(&mut conn, wa_id).await? {
                    Some(id) => Ok(lead_exists(id)),
                    None => Err(ApiError::internal()),
                };
            }
            Err(e) => return Err(e.into()),
        }
    }
    ss_stage_events::insert_event(
        &mut tx,
        &NewEvent {
            business_id: found.id,
            from_stage: None,
            to_stage: "not_contacted",
            actor_kind: "admin",
            actor_id: Some(me.id.to_string()),
            evidence_kind: "manual",
            evidence_ref: None,
        },
    )
    .await?;
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(me.id),
            action: "lead.added",
            target: Target::new("business", found.id),
            details: json!({"source": "manual", "promoted": promoted}),
        },
    )
    .await?;
    tx.commit().await?;
    let view = load_detail(&pool, found.id)
        .await?
        .ok_or_else(ApiError::internal)?;
    Ok((StatusCode::CREATED, Json(view)).into_response())
}

/// The leads routes. Every one needs a [`CurrentAdmin`] from the sign-in layer.
pub fn routes(pool: PgPool) -> Router {
    Router::new()
        .route("/api/ss/leads", get(list_leads).post(add_lead))
        .route("/api/ss/leads/{id}", get(get_lead))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_round_trips() {
        let at = Utc
            .timestamp_micros(1_765_000_000_123_456)
            .single()
            .unwrap();
        let id = Uuid::new_v4();
        let text = encode_cursor(at, id);
        assert_eq!(decode_cursor(&text), Some((at, id)));
        assert_eq!(decode_cursor("nope"), None);
        assert_eq!(decode_cursor("12_zz"), None);
        assert_eq!(decode_cursor("x_00000000000000000000000000000000"), None);
    }

    #[test]
    fn phones_show_the_way_people_write_them() {
        assert_eq!(display_phone("27795550176"), "079 555 0176");
        assert_eq!(display_phone("447911123456"), "+447911123456");
        assert_eq!(display_phone("2779555"), "+2779555");
    }

    #[test]
    fn add_body_is_checked() {
        let ok = br#"{"name":" Sunrise Upholstery ","contactName":"Vusi","waNumber":"079 555 0176",
            "industry":"upholstery","location":"Soweto","email":"v@example.test"}"#;
        let input = parse_add(ok).expect("a good body");
        assert_eq!(input.name, "Sunrise Upholstery");
        assert_eq!(input.wa_id.as_deref(), Some("27795550176"));
        for (body, code) in [
            (
                r#"{"name":"","contactName":"V","waNumber":"0795550176","industry":"i","location":"l"}"#,
                "name_required",
            ),
            (
                r#"{"name":"N","contactName":" ","waNumber":"0795550176","industry":"i","location":"l"}"#,
                "contact_name_required",
            ),
            (
                r#"{"name":"N","contactName":"V","waNumber":"abc","industry":"i","location":"l"}"#,
                "invalid_number",
            ),
            (
                r#"{"name":"N","contactName":"V","waNumber":"0795550176","industry":"","location":"l"}"#,
                "industry_required",
            ),
            (
                r#"{"name":"N","contactName":"V","waNumber":"0795550176","industry":"i","location":""}"#,
                "location_required",
            ),
            (
                r#"{"name":"N","contactName":"V","waNumber":"0795550176","industry":"i","location":"l","email":"nope"}"#,
                "invalid_email",
            ),
            (
                r#"{"name":"N","contactName":"V","waNumber":"0795550176","industry":"i","location":"l","website":"a b"}"#,
                "invalid_website",
            ),
        ] {
            let err = parse_add(body.as_bytes()).expect_err(body);
            assert_eq!(
                (err.status, err.code),
                (StatusCode::UNPROCESSABLE_ENTITY, code)
            );
        }
        let err = parse_add(br#"{"name":"N"}"#).expect_err("missing fields");
        assert_eq!(err.code, "bad_body");
        let err = parse_add(
            br#"{"name":"N","contactName":"V","waNumber":"0795550176","industry":"i","location":"l","stage":"paying"}"#,
        )
        .expect_err("unknown field");
        assert_eq!(err.code, "bad_body");
    }
}
