//! WhatsApp outreach HTTP surface: secret intake, role filtered reads, and Meta's webhook.
//!
//! HTTP is used only where an event cannot work: the access token and app secret must not
//! travel as a stored event, and phone numbers plus opt-out state are private to the owner,
//! admins and the Outreach channel, so reads are filtered by role instead of fanned out.
//! Contract: `docs/whatsapp-outreach.md`.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Json, Response},
};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use buzz_db::whatsapp::{
    OutreachFlags, WhatsappBatch, WhatsappBusinessStop, WhatsappContact, WhatsappContactCursor,
    WhatsappMedia, WhatsappMessage, WhatsappSuppression, WhatsappTemplate,
};

use super::{api_error, api_error_with_code, gifs, internal_error};
use crate::state::AppState;
use crate::whatsapp::connect::{self, ConnectError};
use crate::whatsapp::design;
use crate::whatsapp::desk;
use crate::whatsapp::inbound::process_payload;
use crate::whatsapp::not_contacted;
use crate::whatsapp::numbers;
use crate::whatsapp::policy::{
    contact_label, e164, failure_can_retry, failure_summary_for_code, is_contact_engagement_limit,
    next_window_start, normalize_wa_id, retry_scope_for_error_code, verify_signature,
    verify_token_matches, window_closes_at, window_open, MAX_WEBHOOK_BODY_BYTES,
};
use crate::whatsapp::{access_for, queue, Access};

/// Route of the connect endpoint.
pub(crate) const CONNECT_PATH: &str = "/api/whatsapp/connect";
/// Route of the disconnect endpoint.
pub(crate) const DISCONNECT_PATH: &str = "/api/whatsapp/disconnect";
/// Route of the read endpoint.
pub(crate) const QUERY_PATH: &str = "/api/whatsapp/query";
/// Route that lists the numbers Meta shows for a WhatsApp account.
pub(crate) const NUMBERS_AVAILABLE_PATH: &str = "/api/whatsapp/numbers/available";
/// Route that adds numbers of one WhatsApp account.
pub(crate) const NUMBERS_ADD_PATH: &str = "/api/whatsapp/numbers/add";
/// Route that removes one number.
pub(crate) const NUMBERS_REMOVE_PATH: &str = "/api/whatsapp/numbers/remove";

const DEFAULT_LIST_LIMIT: i64 = 50;
/// Most contacts one `contacts` page returns, however large a `limit` is asked for.
const CONTACT_PAGE_MAX: i64 = 200;
/// Longest number a cursor may carry (E.164 allows 15 digits).
const MAX_CURSOR_WA_ID_LEN: usize = 15;
const MAX_SAFETY_CHECK_IDENTITIES: usize = 500;
const SIGNATURE_HEADER: &str = "x-hub-signature-256";
/// A desktop that knows the `queued` contact-stage enum sends this marker on every query.
/// Its absence means the relay must project the legacy-safe `none` stage.
pub(crate) const QUEUED_STAGE_CAPABILITY: &str = "whatsapp-outreach-stage-queued";
/// A client that knows the `ready_to_call` stage sends this marker. Without it the relay
/// answers `wants_call` for such a contact, which every installed desktop can show.
pub(crate) const READY_TO_CALL_STAGE_CAPABILITY: &str = "whatsapp-outreach-stage-ready-to-call";
/// A client that knows the four design stages (`approved_for_design`, `design_ready`,
/// `ready_to_show`, `shown`) sends this marker. Without it the relay answers `wants_call`.
pub(crate) const DESIGN_STAGE_CAPABILITY: &str = "whatsapp-outreach-stage-design";
/// Most people one `call_closers` answer lists.
const MAX_CALL_CLOSERS: i64 = 200;

type ApiResult = Result<Json<Value>, (StatusCode, Json<Value>)>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConnectRequest {
    access_token: String,
    phone_number_id: String,
    waba_id: String,
    app_secret: String,
}

fn connect_error(error: ConnectError) -> (StatusCode, Json<Value>) {
    let status = match &error {
        ConnectError::NotConfigured => StatusCode::SERVICE_UNAVAILABLE,
        ConnectError::Invalid(_) => StatusCode::BAD_REQUEST,
        ConnectError::AlreadyConnected => StatusCode::CONFLICT,
        // Not 404: the desktop reads a 404 from `numbers/available` as "this relay is too old".
        ConnectError::TokenRejected
        | ConnectError::GraphUnavailable
        | ConnectError::WabaNotVisible => StatusCode::BAD_GATEWAY,
        ConnectError::NumberNotFound => StatusCode::NOT_FOUND,
        ConnectError::Internal(reason) => {
            tracing::error!("whatsapp connect failed: {reason}");
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    api_error_with_code(status, &error.message(), error.code())
}

async fn require_owner_admin(
    state: &Arc<AppState>,
    tenant: &buzz_core::TenantContext,
    pubkey: &nostr::PublicKey,
) -> Result<(), (StatusCode, Json<Value>)> {
    let access = access_for(state, tenant, pubkey)
        .await
        .map_err(|reason| internal_error(&reason))?;
    if access.is_owner_admin() {
        Ok(())
    } else {
        Err(api_error(
            StatusCode::FORBIDDEN,
            "only the owner or an admin can do this",
        ))
    }
}

/// `POST /api/whatsapp/connect`: owner or admin connects the company's number.
pub async fn connect_number(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult {
    let (tenant, pubkey) = gifs::authenticate(&state, &headers, CONNECT_PATH, &body).await?;
    require_owner_admin(&state, &tenant, &pubkey).await?;
    let request: ConnectRequest = serde_json::from_slice(&body)
        .map_err(|_| api_error(StatusCode::BAD_REQUEST, "invalid WhatsApp connect JSON"))?;
    let input = connect::validate_input(
        &request.access_token,
        &request.phone_number_id,
        &request.waba_id,
        &request.app_secret,
    )
    .map_err(connect_error)?;
    let status = connect::connect(&state, &tenant, &pubkey, input)
        .await
        .map_err(connect_error)?;
    tracing::info!(community = %tenant.community(), "whatsapp number connected");
    Ok(Json(status))
}

/// `POST /api/whatsapp/disconnect`: owner or admin removes the number and its secrets.
pub async fn disconnect_number(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult {
    let (tenant, pubkey) = gifs::authenticate(&state, &headers, DISCONNECT_PATH, &body).await?;
    require_owner_admin(&state, &tenant, &pubkey).await?;
    let status = connect::disconnect(&state, &tenant)
        .await
        .map_err(connect_error)?;
    tracing::info!(community = %tenant.community(), "whatsapp number disconnected");
    Ok(Json(status))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AvailableRequest {
    #[serde(default)]
    waba_id: Option<String>,
    /// Several accounts in one call. `wabaId` still works and may be combined with it.
    #[serde(default)]
    waba_ids: Vec<String>,
    #[serde(default)]
    access_token: Option<String>,
}

/// `POST /api/whatsapp/numbers/available`: owner or admin lists the numbers Meta shows for a
/// WhatsApp account, or for every account that already has a number in Colony.
pub async fn available_numbers(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult {
    let (tenant, pubkey) =
        gifs::authenticate(&state, &headers, NUMBERS_AVAILABLE_PATH, &body).await?;
    require_owner_admin(&state, &tenant, &pubkey).await?;
    // An empty body is the same as `{}`: list every connected account.
    let request: AvailableRequest = if body.iter().all(u8::is_ascii_whitespace) {
        AvailableRequest {
            waba_id: None,
            waba_ids: Vec::new(),
            access_token: None,
        }
    } else {
        serde_json::from_slice(&body)
            .map_err(|_| api_error(StatusCode::BAD_REQUEST, "invalid WhatsApp numbers JSON"))?
    };
    let input = numbers::validate_available_input(
        request.waba_id.as_deref(),
        &request.waba_ids,
        request.access_token.as_deref(),
    )
    .map_err(connect_error)?;
    let accounts = numbers::available_numbers(&state, &tenant, input)
        .await
        .map_err(connect_error)?;
    Ok(Json(accounts))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AddNumbersRequest {
    waba_id: String,
    phone_number_ids: Vec<String>,
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    app_secret: Option<String>,
}

/// `POST /api/whatsapp/numbers/add`: owner or admin adds numbers of one WhatsApp account.
pub async fn add_numbers(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult {
    let (tenant, pubkey) = gifs::authenticate(&state, &headers, NUMBERS_ADD_PATH, &body).await?;
    require_owner_admin(&state, &tenant, &pubkey).await?;
    let request: AddNumbersRequest = serde_json::from_slice(&body)
        .map_err(|_| api_error(StatusCode::BAD_REQUEST, "invalid WhatsApp add-numbers JSON"))?;
    let input = numbers::validate_add_input(
        &request.waba_id,
        &request.phone_number_ids,
        request.access_token.as_deref(),
        request.app_secret.as_deref(),
    )
    .map_err(connect_error)?;
    let results = numbers::add_numbers(&state, &tenant, &pubkey, input)
        .await
        .map_err(connect_error)?;
    tracing::info!(community = %tenant.community(), "whatsapp numbers added");
    Ok(Json(results))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RemoveNumberRequest {
    connection_id: String,
}

/// `POST /api/whatsapp/numbers/remove`: owner or admin removes one number. The company's other
/// numbers, and the message history, are left alone.
pub async fn remove_number(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult {
    let (tenant, pubkey) = gifs::authenticate(&state, &headers, NUMBERS_REMOVE_PATH, &body).await?;
    require_owner_admin(&state, &tenant, &pubkey).await?;
    let request: RemoveNumberRequest = serde_json::from_slice(&body).map_err(|_| {
        api_error(
            StatusCode::BAD_REQUEST,
            "invalid WhatsApp remove-number JSON",
        )
    })?;
    let connection_id = Uuid::parse_str(request.connection_id.trim())
        .map_err(|_| api_error(StatusCode::BAD_REQUEST, "connectionId must be a UUID"))?;
    let status = numbers::remove_number(&state, &tenant, connection_id)
        .await
        .map_err(connect_error)?;
    tracing::info!(community = %tenant.community(), "whatsapp number removed");
    Ok(Json(status))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueryRequest {
    what: String,
    #[serde(default)]
    refresh: bool,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    batch_id: Option<String>,
    #[serde(default)]
    wa_id: Option<String>,
    #[serde(default)]
    limit: Option<i64>,
    /// `templates` only: the number whose account's templates to return.
    #[serde(default)]
    connection_id: Option<String>,
    /// `contacts` only: the `nextCursor` of the previous page. Absent means the first page.
    #[serde(default)]
    before: Option<String>,
    /// `not_contacted` only: filters business name, phone and active list name.
    #[serde(default)]
    search: Option<String>,
    /// `contacts` only: also answer with true stage counts over every contact. Off by default
    /// because it reads the whole contact list.
    #[serde(default)]
    counts: bool,
    /// Opt in to rows still waiting for a batch approval. Apps that do not send it never
    /// see a held row, so an older app cannot label one as approved.
    #[serde(default)]
    include_held: bool,
    /// New clients opt in to enum values introduced after desktop-v3.0.37. This is additive so
    /// older clients simply omit it and receive the legacy-safe projection.
    #[serde(default)]
    capabilities: Vec<String>,
    /// Caller-provided candidate identities for a privacy-preserving safety preflight. The
    /// response only echoes candidates that are currently suppressed, never the whole ledger.
    #[serde(default)]
    identities: Vec<SafetyCheckIdentity>,
}

/// One prospective identity submitted by Discovery or a list builder. The persistent ledger is
/// broader than WhatsApp, so these names intentionally remain channel-neutral.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SafetyCheckIdentity {
    kind: String,
    value: String,
}

/// The later stage names this caller said it can read. Each marker is independent, so an
/// installed desktop that only knows `queued` keeps getting exactly what it got before.
fn stage_support(request: &QueryRequest) -> desk::StageSupport {
    let advertised = |marker: &str| {
        request
            .capabilities
            .iter()
            .any(|capability| capability == marker)
    };
    desk::StageSupport {
        queued: advertised(QUEUED_STAGE_CAPABILITY),
        ready_to_call: advertised(READY_TO_CALL_STAGE_CAPABILITY),
        design: advertised(DESIGN_STAGE_CAPABILITY),
    }
}

fn normalize_suppression_identity(
    kind: &str,
    value: &str,
) -> Result<(String, String), &'static str> {
    match kind.trim().to_ascii_lowercase().as_str() {
        "phone" => normalize_wa_id(value)
            .map(|value| ("phone".to_string(), value))
            .ok_or("phone value must be a phone number"),
        "email" => {
            let value = value.trim().to_ascii_lowercase();
            if value.is_empty()
                || value.len() > 320
                || value.contains(char::is_whitespace)
                || value.matches('@').count() != 1
            {
                return Err("email value must be a valid email address");
            }
            Ok(("email".to_string(), value))
        }
        "domain" => {
            let value = value.trim().trim_end_matches('.').to_ascii_lowercase();
            if value.is_empty()
                || value.len() > 320
                || value.contains(char::is_whitespace)
                || value.contains('/')
                || !value.contains('.')
            {
                return Err("domain value must be a hostname");
            }
            Ok(("domain".to_string(), value))
        }
        _ => Err("identity kind must be phone, email or domain"),
    }
}

fn suppression_view(suppression: &WhatsappSuppression) -> Value {
    json!({
        "id": suppression.id.to_string(),
        "identityKind": suppression.identity_kind,
        "identityValue": suppression.identity_value,
        "scope": suppression.scope,
        "reason": suppression.reason,
        "matchedRule": suppression.matched_rule,
        "source": suppression.source,
        "createdAt": suppression.created_at.to_rfc3339(),
        "undoneAt": suppression.undone_at.map(|at| at.to_rfc3339()),
    })
}

fn business_stop_view(stop: &WhatsappBusinessStop) -> Value {
    json!({
        "businessId": stop.business_id,
        "sourceWaId": stop.source_wa_id,
        "reason": stop.reason,
        "matchedRule": stop.matched_rule,
        "createdAt": stop.created_at.to_rfc3339(),
    })
}

fn template_view(template: &WhatsappTemplate) -> Value {
    connect::template_json(template)
}

/// One word for where the contact stands, so a contact whose only row still waits for a
/// batch approval is never reported as sent.
fn outreach_status(contact: &WhatsappContact, flags: &OutreachFlags) -> &'static str {
    if contact.opted_out_at.is_some() {
        "opted_out"
    } else if contact.last_inbound_at.is_some() {
        "replied"
    } else if flags.sent {
        "sent"
    } else if flags.queued {
        "queued"
    } else if flags.awaiting_approval {
        "waiting_for_approval"
    } else {
        "none"
    }
}

fn contact_view(
    contact: &WhatsappContact,
    now: chrono::DateTime<Utc>,
    flags: &OutreachFlags,
) -> Value {
    let open = window_open(contact.last_inbound_at, now);
    json!({
        "waId": contact.wa_id,
        "e164": e164(&contact.wa_id),
        "outreachStatus": outreach_status(contact, flags),
        "awaitingApproval": flags.awaiting_approval,
        "hasSentOutbound": flags.sent,
        // A contact with no usable name yet (outbound only, no profile name, or a name such as
        // ".") shows its number rather than an empty string or punctuation.
        "displayName": contact_label(&contact.display_name, &contact.wa_id),
        "leadId": contact.lead_id,
        "ownerPubkey": contact.owner_pubkey.as_ref().map(hex::encode),
        "threadRootEventId": contact.thread_root_event_id.as_ref().map(hex::encode),
        "lastInboundAt": contact.last_inbound_at.map(|at| at.to_rfc3339()),
        "windowOpen": open,
        "windowClosesAt": window_closes_at(contact.last_inbound_at).map(|at| at.to_rfc3339()),
        "optedOut": contact.opted_out_at.is_some(),
        "paused": contact.paused_at.is_some(),
        "pauseReason": contact.pause_reason,
        "unanswered": contact.last_inbound_at.is_some_and(|inbound| {
            contact.opted_out_at.is_none()
                && contact.last_outbound_at.is_none_or(|outbound| outbound < inbound)
        }),
    })
}

/// Additive safety fields for a linked business stop. Older desktops ignore the fields while
/// the desktop safety slice can make the active stop visible in the existing chat row.
fn with_business_stop(mut view: Value, business_stop: Option<&WhatsappBusinessStop>) -> Value {
    if let Some(object) = view.as_object_mut() {
        object.insert(
            "businessOutreachStopped".to_string(),
            json!(business_stop.is_some()),
        );
        object.insert(
            "businessStopReason".to_string(),
            business_stop
                .map(|stop| json!(stop.reason))
                .unwrap_or(Value::Null),
        );
    }
    view
}

/// The display number of each of the company's numbers, by connection id.
async fn number_labels(
    state: &Arc<AppState>,
    community: buzz_core::tenant::CommunityId,
) -> Result<HashMap<Uuid, Option<String>>, (StatusCode, Json<Value>)> {
    let connections = state
        .db
        .whatsapp_list_connections(community)
        .await
        .map_err(|error| internal_error(&format!("whatsapp query: {error}")))?;
    Ok(connections
        .into_iter()
        .map(|connection| (connection.id, connection.display_phone_number))
        .collect())
}

/// Additive: the number a contact talks to. `numberId` is its connection id and `fromNumber` the
/// number as people see it; both are `null` for a contact with no number (or whose number was
/// removed). Older apps ignore both.
fn with_number(
    mut view: Value,
    contact: &WhatsappContact,
    numbers: &HashMap<Uuid, Option<String>>,
) -> Value {
    let number = contact
        .connection_id
        .and_then(|id| numbers.get(&id).map(|display| (id, display)));
    if let Some(object) = view.as_object_mut() {
        object.insert(
            "numberId".to_string(),
            number
                .map(|(id, _)| json!(id.to_string()))
                .unwrap_or(Value::Null),
        );
        object.insert(
            "fromNumber".to_string(),
            number
                .and_then(|(_, display)| display.clone())
                .map(Value::from)
                .unwrap_or(Value::Null),
        );
    }
    view
}

/// Add the Outreach desk fields (stage, label, business ...) to a contact view. Additive:
/// older apps ignore them; `displayName` is the owner's label when one is set.
fn with_desk(
    mut view: Value,
    contact: &WhatsappContact,
    desk: &desk::DeskData,
    support: desk::StageSupport,
) -> Value {
    let facts = desk.facts.get(&contact.wa_id).cloned().unwrap_or_default();
    let lead_id = contact.lead_id.as_deref();
    let fields = desk::desk_fields_for_capability(
        contact,
        &facts,
        lead_id.and_then(|id| desk.leads.get(id)),
        lead_id.and_then(|id| desk.records.get(id)),
        support,
    );
    if let Some(object) = view.as_object_mut() {
        object.extend(fields);
    }
    view
}

/// The delivery state the app understands. Rows of a pending batch are `held` and approved
/// rows waiting for the send window are `ready`; both read as queued (the app has no other
/// word for "will go out"), with `awaitingApproval` telling them apart. A `skipped` row is a
/// failure with its reason.
fn client_state(state: &str) -> &str {
    match state {
        "held" | "ready" => "queued",
        "skipped" => "failed",
        // The released app has no `received` state and rejects the whole thread for it. An
        // inbound message has been seen by definition, which is what `read` means there.
        "received" => "read",
        other => other,
    }
}

/// When an approved (`ready`) row is expected to go out, so the app can say so. A row the
/// owner released with `send_now` reports that moment; any other new chat waits for the next
/// send window (cap-aware pacing and the daily cap can still delay it); a row that is
/// not a new chat goes out at the next sender pass. `None` for every other state.
fn sends_at(message: &WhatsappMessage, now: chrono::DateTime<Utc>) -> Option<String> {
    if message.state != "ready" {
        return None;
    }
    let at = match message.send_after {
        Some(released) => released,
        None if message.new_chat => next_window_start(now),
        None => now,
    };
    Some(at.to_rfc3339())
}

fn message_view(message: &WhatsappMessage, now: chrono::DateTime<Utc>) -> Value {
    let error_text = message.error_text.clone().or_else(|| {
        message
            .skip_reason
            .clone()
            .filter(|_| message.state == "skipped")
    });
    let state = client_state(&message.state);
    let retry_scope = (state == "failed")
        .then(|| retry_scope_for_error_code(message.error_code.as_deref()).wire())
        .flatten();
    let failure_summary = (state == "failed")
        .then(|| failure_summary_for_code(message.error_code.as_deref()))
        .flatten();
    json!({
        "id": message.id.to_string(),
        "direction": message.direction,
        "kind": message.kind,
        "text": message.body,
        "templateName": message.template_name,
        "state": state,
        "awaitingApproval": message.state == "held",
        "errorCode": message.error_code,
        "errorText": error_text,
        "failureSummary": failure_summary,
        "retryScope": retry_scope,
        "canRetry": state == "failed" && failure_can_retry(message.error_code.as_deref()),
        "canRetryLater": state == "failed" && is_contact_engagement_limit(message.error_code.as_deref()),
        "eventId": message.event_id.as_ref().map(hex::encode),
        "senderPubkey": message.sender_pubkey.as_ref().map(hex::encode),
        "waId": message.wa_id,
        "createdAt": message.created_at.to_rfc3339(),
        "sendsAt": sends_at(message, now),
    })
}

/// How the app and agents see the media of an inbound message. `url` is set once the file is
/// stored (it is served from the community's media host and needs the member's media
/// authorization like any other file). `state` is `stored`, `pending`, `failed`, `gone` or
/// `none` (a location or contact card has nothing to download). `canRetry` is true when the
/// owner may press Retry.
pub(crate) fn media_view(media: &WhatsappMedia, base: &str) -> Value {
    let text = |key: &str| media.media.get(key).and_then(Value::as_str);
    let stored = media.stored.as_ref();
    let stored_text = |key: &str| stored.and_then(|s| s.get(key)).and_then(Value::as_str);
    let state = media.state.as_deref().unwrap_or("none");
    let label = crate::whatsapp::channel::media_label(media);
    let caption = text("caption");
    let description = match caption {
        Some(caption) => format!("Customer sent a {label} with the caption: {caption}"),
        None => format!("Customer sent a {label}"),
    };
    let mut view = json!({
        "type": crate::whatsapp::channel::media_kind(media),
        "state": state,
        "url": crate::whatsapp::channel::media_link(media, base),
        "mime": stored_text("mime").or_else(|| text("mime")),
        "size": stored.and_then(|s| s.get("size")).and_then(Value::as_u64),
        "opaque": stored
            .and_then(|s| s.get("opaque"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        "caption": caption,
        "filename": text("filename"),
        "animated": media.media.get("animated").and_then(Value::as_bool).unwrap_or(false),
        "error": media.error,
        "canRetry": state == "failed" && media.error.as_deref() != Some("too_large")
            && media.error.as_deref() != Some("no_media_id"),
        "description": description,
    });
    if let Some(object) = view.as_object_mut() {
        for key in ["latitude", "longitude", "name", "address", "contacts"] {
            if let Some(value) = media.media.get(key) {
                object.insert(key.to_owned(), value.clone());
            }
        }
    }
    view
}

/// The `contacts` and `inbox` answer: each contact with its outreach status.
#[allow(dead_code)] // Test-only Nostr handlers use the conservative default projection.
pub(crate) async fn contacts_view(
    state: &Arc<AppState>,
    community: buzz_core::tenant::CommunityId,
    contacts: &[WhatsappContact],
    now: chrono::DateTime<Utc>,
) -> Result<Value, (StatusCode, Json<Value>)> {
    // Non-HTTP callers do not carry desktop capability markers. Keep their projection safe for
    // a strict older parser rather than assuming the current desktop is installed everywhere.
    contacts_view_for_capability(state, community, contacts, now, desk::StageSupport::LEGACY).await
}

/// Contact view with an explicit wire-compatibility projection. HTTP callers use this rather
/// than the internal default so an installed desktop only sees enum values it advertised.
async fn contacts_view_for_capability(
    state: &Arc<AppState>,
    community: buzz_core::tenant::CommunityId,
    contacts: &[WhatsappContact],
    now: chrono::DateTime<Utc>,
    support: desk::StageSupport,
) -> Result<Value, (StatusCode, Json<Value>)> {
    let ids: Vec<String> = contacts.iter().map(|c| c.wa_id.clone()).collect();
    let flags = state
        .db
        .whatsapp_outreach_flags(community, &ids)
        .await
        .map_err(|error| internal_error(&format!("whatsapp query: {error}")))?;
    let business_stops = state
        .db
        .whatsapp_business_stops_for_contacts(community, &ids)
        .await
        .map_err(|error| internal_error(&format!("whatsapp query: {error}")))?;
    let desk = desk::load(state, community, contacts)
        .await
        .map_err(|reason| internal_error(&reason))?;
    let numbers = number_labels(state, community).await?;
    Ok(json!({
        "contacts": contacts
            .iter()
            .map(|c| {
                let flags = flags.get(&c.wa_id).copied().unwrap_or_default();
                with_number(
                    with_desk(
                        with_business_stop(
                            contact_view(c, now, &flags),
                            business_stops.get(&c.wa_id),
                        ),
                        c,
                        &desk,
                        support,
                    ),
                    c,
                    &numbers,
                )
            })
            .collect::<Vec<_>>(),
    }))
}

/// The opaque cursor of a contact page: the sort time in microseconds and the number of the
/// last contact, hex encoded so a client cannot mistake it for something it may build.
fn encode_contact_cursor(cursor: &WhatsappContactCursor) -> String {
    hex::encode(format!("{}.{}", cursor.at.timestamp_micros(), cursor.wa_id))
}

/// The cursor a page was started from, or `None` when `raw` is not one this relay issued.
fn decode_contact_cursor(raw: &str) -> Option<WhatsappContactCursor> {
    let text = String::from_utf8(hex::decode(raw).ok()?).ok()?;
    let (micros, wa_id) = text.split_once('.')?;
    let at = chrono::DateTime::from_timestamp_micros(micros.parse().ok()?)?;
    if wa_id.is_empty()
        || wa_id.len() > MAX_CURSOR_WA_ID_LEN
        || !wa_id.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    Some(WhatsappContactCursor {
        at,
        wa_id: wa_id.to_owned(),
    })
}

/// The `contacts` answer: one page of contacts (most recently active first) with `nextCursor`,
/// the cursor of the next page or `null` on the last. When `counts` is set it also carries the
/// stage counts over every contact of the community (`stageCounts`, `failedNotContacted`,
/// `totalContacts`, `countsTruncated`). Every added field is additive.
pub(crate) async fn contacts_page_view(
    state: &Arc<AppState>,
    community: buzz_core::tenant::CommunityId,
    limit: i64,
    before: Option<&str>,
    counts: bool,
    now: chrono::DateTime<Utc>,
    support: desk::StageSupport,
) -> Result<Value, (StatusCode, Json<Value>)> {
    let cursor = before
        .map(|raw| {
            decode_contact_cursor(raw).ok_or_else(|| {
                api_error(
                    StatusCode::BAD_REQUEST,
                    "before is not a cursor this relay issued",
                )
            })
        })
        .transpose()?;
    let page_limit = limit.clamp(1, CONTACT_PAGE_MAX);
    // One row more than the page tells whether another page exists.
    let mut contacts = state
        .db
        .whatsapp_list_contacts_page(community, page_limit + 1, cursor.as_ref())
        .await
        .map_err(|error| internal_error(&format!("whatsapp query: {error}")))?;
    let more = contacts.len() as i64 > page_limit;
    contacts.truncate(page_limit as usize);
    let next_cursor = contacts
        .last()
        .filter(|_| more)
        .map(|last| encode_contact_cursor(&last.cursor()));
    let mut view = contacts_view_for_capability(state, community, &contacts, now, support).await?;
    if let Some(object) = view.as_object_mut() {
        object.insert("nextCursor".to_owned(), json!(next_cursor));
        if counts {
            let counted = desk::stage_counts(state, community, support)
                .await
                .map_err(|reason| internal_error(&reason))?;
            object.extend(counted.fields());
        }
    }
    Ok(view)
}

/// The `thread` answer: the contact and every message of the conversation, oldest first,
/// including rows still waiting for a batch approval.
#[allow(dead_code)] // Test-only Nostr handlers use the conservative default projection.
pub(crate) async fn thread_view(
    state: &Arc<AppState>,
    community: buzz_core::tenant::CommunityId,
    wa_id: &str,
    limit: i64,
    include_held: bool,
    now: chrono::DateTime<Utc>,
) -> Result<Value, (StatusCode, Json<Value>)> {
    // See `contacts_view`: callers without a capability marker must get legacy-safe stages.
    thread_view_for_capability(
        state,
        community,
        wa_id,
        limit,
        include_held,
        now,
        desk::StageSupport::LEGACY,
    )
    .await
}

/// Thread view with the caller's explicitly advertised enum support.
pub(crate) async fn thread_view_for_capability(
    state: &Arc<AppState>,
    community: buzz_core::tenant::CommunityId,
    wa_id: &str,
    limit: i64,
    include_held: bool,
    now: chrono::DateTime<Utc>,
    support: desk::StageSupport,
) -> Result<Value, (StatusCode, Json<Value>)> {
    let db_error = |error: buzz_db::DbError| internal_error(&format!("whatsapp query: {error}"));
    let contact = state
        .db
        .whatsapp_get_contact(community, wa_id)
        .await
        .map_err(db_error)?
        .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "no such contact"))?;
    let mut messages = state
        .db
        .whatsapp_list_thread(community, wa_id, limit)
        .await
        .map_err(db_error)?;
    if !include_held {
        messages.retain(|message| message.state != "held");
    }
    messages.reverse();
    let flags = state
        .db
        .whatsapp_outreach_flags(community, std::slice::from_ref(&contact.wa_id))
        .await
        .map_err(db_error)?;
    let flags = flags.get(&contact.wa_id).copied().unwrap_or_default();
    let business_stops = state
        .db
        .whatsapp_business_stops_for_contacts(community, std::slice::from_ref(&contact.wa_id))
        .await
        .map_err(db_error)?;
    let desk = desk::load(state, community, std::slice::from_ref(&contact))
        .await
        .map_err(|reason| internal_error(&reason))?;
    let ids: Vec<Uuid> = messages.iter().map(|message| message.id).collect();
    let media = state
        .db
        .whatsapp_media_for_messages(community, &ids)
        .await
        .map_err(db_error)?;
    let media_base = if media.is_empty() {
        String::new()
    } else {
        let host = state
            .db
            .lookup_community_host(community)
            .await
            .map_err(db_error)?
            .unwrap_or_default();
        crate::api::media::media_base_url_for_tenant(&state.config.relay_url, &host)
    };
    let numbers = number_labels(state, community).await?;
    Ok(json!({
        "contact": with_number(
            with_desk(
                with_business_stop(
                    contact_view(&contact, now, &flags),
                    business_stops.get(&contact.wa_id),
                ),
                &contact,
                &desk,
                support,
            ),
            &contact,
            &numbers,
        ),
        "messages": messages
            .iter()
            .map(|message| {
                let mut view = message_view(message, now);
                if let (Some(media), Some(object)) = (media.get(&message.id), view.as_object_mut()) {
                    object.insert("media".to_owned(), media_view(media, &media_base));
                }
                view
            })
            .collect::<Vec<_>>(),
    }))
}

fn row_counts(rows: &[WhatsappMessage]) -> Value {
    let count = |states: &[&str]| {
        rows.iter()
            .filter(|row| states.contains(&row.state.as_str()))
            .count()
    };
    json!({
        "total": rows.len(),
        "ready": count(&["held", "ready", "queued", "sending"]),
        "sent": count(&["sent", "delivered", "read"]),
        "failed": count(&["failed", "unconfirmed", "skipped"]),
        "dropped": count(&["dropped"]),
    })
}

fn batch_view(batch: &WhatsappBatch, rows: &[WhatsappMessage]) -> Value {
    json!({
        "batchId": batch.id.to_string(),
        "status": batch.status,
        "createdBy": hex::encode(&batch.created_by),
        "template": batch.template_name,
        "language": batch.language,
        "note": batch.note,
        "materialLinks": batch.material_links,
        "decidedBy": batch.decided_by.as_ref().map(hex::encode),
        "decidedAt": batch.decided_at.map(|at| at.to_rfc3339()),
        "rows": row_counts(rows),
        "createdAt": batch.created_at.to_rfc3339(),
    })
}

/// The `call_closers` answer: the people a lead can be given to for its call. `name` is `null`
/// while the person has no profile name.
fn call_closers_view(closers: &[buzz_db::whatsapp::CallCloser]) -> Value {
    json!({
        "closers": closers
            .iter()
            .map(|closer| {
                json!({
                    "pubkey": closer.pubkey,
                    "role": closer.role,
                    "name": closer
                        .display_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|name| !name.is_empty()),
                })
            })
            .collect::<Vec<_>>(),
    })
}

fn limit_of(request: &QueryRequest) -> i64 {
    request.limit.unwrap_or(DEFAULT_LIST_LIMIT).clamp(1, 200)
}

/// The `templates` answer. With a number: exactly its account's templates, each with its own
/// status, category, language and title. Without one: the merged list (one entry per name and
/// language) with, on each entry, the numbers that have it and what Meta says there.
pub(crate) async fn templates_view(
    state: &Arc<AppState>,
    community: buzz_core::tenant::CommunityId,
    connection_id: Option<&str>,
) -> Result<Value, (StatusCode, Json<Value>)> {
    let db_error = |error: buzz_db::DbError| internal_error(&format!("whatsapp query: {error}"));
    if let Some(raw) = connection_id {
        let connection_id = Uuid::parse_str(raw.trim())
            .map_err(|_| api_error(StatusCode::BAD_REQUEST, "connectionId must be a UUID"))?;
        let connection = state
            .db
            .whatsapp_get_connection_by_id(community, connection_id)
            .await
            .map_err(db_error)?
            .ok_or_else(|| {
                api_error_with_code(
                    StatusCode::NOT_FOUND,
                    &ConnectError::NumberNotFound.message(),
                    ConnectError::NumberNotFound.code(),
                )
            })?;
        let templates = state
            .db
            .whatsapp_list_templates_for_waba(community, &connection.waba_id)
            .await
            .map_err(db_error)?;
        return Ok(json!({
            "connectionId": connection.id.to_string(),
            "templates": templates.iter().map(template_view).collect::<Vec<_>>(),
        }));
    }
    let templates = state
        .db
        .whatsapp_list_templates(community)
        .await
        .map_err(db_error)?;
    let rows = state
        .db
        .whatsapp_list_template_statuses(community)
        .await
        .map_err(db_error)?;
    let connections = state
        .db
        .whatsapp_list_connections(community)
        .await
        .map_err(db_error)?;
    Ok(json!({
        "templates": connect::merged_templates_json(&templates, &rows, &connections),
    }))
}

/// `POST /api/whatsapp/query`: role filtered reads. See the contract for each `what`.
pub async fn query(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult {
    let (tenant, pubkey) = gifs::authenticate(&state, &headers, QUERY_PATH, &body).await?;
    let request: QueryRequest = serde_json::from_slice(&body)
        .map_err(|_| api_error(StatusCode::BAD_REQUEST, "invalid WhatsApp query JSON"))?;
    let access = access_for(&state, &tenant, &pubkey)
        .await
        .map_err(|reason| internal_error(&reason))?;
    let community = tenant.community();
    let db_error = |error: buzz_db::DbError| internal_error(&format!("whatsapp query: {error}"));
    let now = Utc::now();
    let support = stage_support(&request);

    let private = |access: Access| -> Result<(), (StatusCode, Json<Value>)> {
        if access.can_read_private() {
            Ok(())
        } else {
            Err(api_error(
                StatusCode::FORBIDDEN,
                "only the owner, admins, their agents and Outreach members can read this",
            ))
        }
    };

    match request.what.as_str() {
        "status" => {
            let mut status = connect::status_view(&state, &tenant)
                .await
                .map_err(|reason| internal_error(&reason))?;
            // Account-health recovery is an owner/admin affordance. Older and plain-member
            // desktops tolerate omitted optional fields, while owners retain the full status.
            if !access.is_owner_admin() {
                if let Some(object) = status.as_object_mut() {
                    object.remove("accountRetryCount");
                    object.remove("sendHealth");
                    object.remove("healthSummary");
                }
            }
            Ok(Json(status))
        }
        "templates" => {
            if request.refresh {
                if !access.is_owner_admin() {
                    return Err(api_error(
                        StatusCode::FORBIDDEN,
                        "only the owner or an admin can refresh templates",
                    ));
                }
                connect::sync_templates(&state, &tenant)
                    .await
                    .map_err(|reason| {
                        api_error_with_code(
                            StatusCode::BAD_GATEWAY,
                            &reason,
                            "whatsapp_template_sync",
                        )
                    })?;
            }
            Ok(Json(
                templates_view(&state, community, request.connection_id.as_deref()).await?,
            ))
        }
        "batches" => {
            private(access)?;
            let batches = state
                .db
                .whatsapp_list_batches(community, request.state.as_deref(), limit_of(&request))
                .await
                .map_err(db_error)?;
            let mut out = Vec::with_capacity(batches.len());
            for batch in &batches {
                let rows = state
                    .db
                    .whatsapp_list_batch_rows(community, batch.id)
                    .await
                    .map_err(db_error)?;
                out.push(batch_view(batch, &rows));
            }
            Ok(Json(json!({ "batches": out })))
        }
        "batch" => {
            private(access)?;
            let batch_id = request
                .batch_id
                .as_deref()
                .and_then(|id| Uuid::parse_str(id.trim()).ok())
                .ok_or_else(|| api_error(StatusCode::BAD_REQUEST, "batchId must be a UUID"))?;
            let batch = state
                .db
                .whatsapp_get_batch(community, batch_id)
                .await
                .map_err(db_error)?
                .ok_or_else(|| api_error(StatusCode::NOT_FOUND, "no such batch"))?;
            let rows = state
                .db
                .whatsapp_list_batch_rows(community, batch_id)
                .await
                .map_err(db_error)?;
            let mut detail = batch_view(&batch, &rows);
            let mut row_views = Vec::with_capacity(rows.len());
            for row in &rows {
                let lead = state
                    .db
                    .whatsapp_get_contact(community, &row.wa_id)
                    .await
                    .map_err(db_error)?
                    .and_then(|contact| contact.lead_id);
                row_views.push(json!({
                    "idx": row.batch_idx,
                    "to": e164(&row.wa_id),
                    "leadId": lead,
                    "params": row.params,
                    "preview": row.body,
                    "state": row.state,
                    "skipReason": row.skip_reason,
                    "sendsAt": sends_at(row, now),
                }));
            }
            detail["rows"] = Value::Array(row_views);
            detail["counts"] = row_counts(&rows);
            Ok(Json(detail))
        }
        "call_closers" => {
            private(access)?;
            let settings = state
                .db
                .whatsapp_ensure_settings(community)
                .await
                .map_err(db_error)?;
            let closers = state
                .db
                .whatsapp_list_call_closers(
                    community,
                    settings.outreach_channel_id,
                    MAX_CALL_CLOSERS,
                )
                .await
                .map_err(db_error)?;
            Ok(Json(call_closers_view(&closers)))
        }
        "designers" => {
            private(access)?;
            let settings = state
                .db
                .whatsapp_ensure_settings(community)
                .await
                .map_err(db_error)?;
            let designers = state
                .db
                .whatsapp_list_designers(
                    community,
                    settings.outreach_channel_id,
                    design::MAX_DESIGNERS,
                )
                .await
                .map_err(db_error)?;
            Ok(Json(design::designers_view(&designers)))
        }
        // `design next` and `design host-next` claim the oldest waiting contact of the caller
        // and return it in the same step, so the claim and the answer cannot come apart. Only
        // the designer a contact was given to ever gets it.
        "design_next" | "design_host_next" => {
            private(access)?;
            let kind = if request.what == "design_next" {
                design::ClaimKind::Design
            } else {
                design::ClaimKind::Host
            };
            design::claim_next(&state, &tenant, &pubkey, kind, now)
                .await
                .map(Json)
                .map_err(|error| match error {
                    design::DesignError::Invalid(reason) => {
                        api_error(StatusCode::BAD_REQUEST, &reason)
                    }
                    design::DesignError::Restricted(reason) => {
                        api_error(StatusCode::FORBIDDEN, &reason)
                    }
                    design::DesignError::Internal(reason) => internal_error(&reason),
                })
        }
        "queue" => {
            private(access)?;
            let batch_id = match request.batch_id.as_deref() {
                Some(raw) => Some(Uuid::parse_str(raw.trim()).map_err(|_| {
                    api_error(StatusCode::BAD_REQUEST, "batchId must be a UUID")
                })?),
                None => None,
            };
            let rows = queue::load(&state, community, batch_id)
                .await
                .map_err(|error| match error {
                    queue::LoadError::TooLarge => {
                        api_error(StatusCode::BAD_REQUEST, queue::TOO_LARGE)
                    }
                    queue::LoadError::Internal(reason) => internal_error(&reason),
                })?;
            Ok(Json(queue::summary_view(&rows)))
        }
        "drafts" => {
            private(access)?;
            let drafts = state
                .db
                .whatsapp_list_drafts(community, limit_of(&request))
                .await
                .map_err(db_error)?;
            Ok(Json(json!({
                "drafts": drafts
                    .iter()
                    .map(|draft| {
                        let mut view = message_view(draft, now);
                        view["to"] = json!(e164(&draft.wa_id));
                        view["params"] = draft.params.clone();
                        view
                    })
                .collect::<Vec<_>>(),
            })))
        }
        "safety_check" => {
            // Discovery agents may use this while saving candidates, even when they are not
            // Outreach members. The projection below only returns values the caller supplied,
            // with no reason or source, so it cannot disclose the wider suppression ledger.
            if request.identities.len() > MAX_SAFETY_CHECK_IDENTITIES {
                return Err(api_error(
                    StatusCode::BAD_REQUEST,
                    "identities has at most 500 entries",
                ));
            }
            let mut requested = Vec::with_capacity(request.identities.len());
            for identity in &request.identities {
                let (kind, value) = normalize_suppression_identity(&identity.kind, &identity.value)
                    .map_err(|reason| api_error(StatusCode::BAD_REQUEST, reason))?;
                requested.push((identity.kind.trim().to_ascii_lowercase(), identity.value.trim().to_owned(), kind, value));
            }
            let canonical: Vec<(String, String)> = requested
                .iter()
                .map(|(_, _, kind, value)| (kind.clone(), value.clone()))
                .collect();
            let active = state
                .db
                .whatsapp_match_active_suppressions(community, &canonical)
                .await
                .map_err(db_error)?;
            let active: HashSet<(String, String)> = active
                .into_iter()
                .map(|row| (row.identity_kind, row.identity_value))
                .collect();
            let matches = requested
                .into_iter()
                .filter(|(_, _, kind, value)| active.contains(&(kind.clone(), value.clone())))
                .map(|(kind, value, _, _)| json!({ "kind": kind, "value": value }))
                .collect::<Vec<_>>();
            Ok(Json(json!({ "matches": matches })))
        }
        "suppressions" => {
            if !access.is_owner_admin() {
                return Err(api_error(
                    StatusCode::FORBIDDEN,
                    "only the owner or an admin can read WhatsApp safety entries",
                ));
            }
            let suppressions = state
                .db
                .whatsapp_list_active_suppressions(community, limit_of(&request))
                .await
                .map_err(db_error)?;
            let business_stops = state
                .db
                .whatsapp_list_business_stops(community, limit_of(&request))
                .await
                .map_err(db_error)?;
            Ok(Json(json!({
                "suppressions": suppressions.iter().map(suppression_view).collect::<Vec<_>>(),
                "businessStops": business_stops.iter().map(business_stop_view).collect::<Vec<_>>(),
            })))
        }
        "unknown_sends" => {
            if !access.is_owner_admin() {
                return Err(api_error(
                    StatusCode::FORBIDDEN,
                    "only the owner or an admin can read unknown WhatsApp sends",
                ));
            }
            let messages = state
                .db
                .whatsapp_list_unknown_sends(community, limit_of(&request))
                .await
                .map_err(db_error)?;
            Ok(Json(json!({
                "unknownSends": messages.iter().map(|message| message_view(message, now)).collect::<Vec<_>>(),
            })))
        }
        "contacts" => {
            private(access)?;
            Ok(Json(
                contacts_page_view(
                    &state,
                    community,
                    limit_of(&request),
                    request.before.as_deref(),
                    request.counts,
                    now,
                    support,
                )
                .await?,
            ))
        }
        "inbox" => {
            private(access)?;
            let contacts = state
                .db
                .whatsapp_list_inbox(community, limit_of(&request))
                .await
                .map_err(db_error)?;
            Ok(Json(
                contacts_view_for_capability(
                    &state,
                    community,
                    &contacts,
                    now,
                    support,
                )
                .await?,
            ))
        }
        "thread" => {
            private(access)?;
            let wa_id = request
                .wa_id
                .as_deref()
                .and_then(normalize_wa_id)
                .ok_or_else(|| api_error(StatusCode::BAD_REQUEST, "waId must be a phone number"))?;
            Ok(Json(
                thread_view_for_capability(
                    &state,
                    community,
                    &wa_id,
                    limit_of(&request),
                    request.include_held,
                    now,
                    support,
                )
                .await?,
            ))
        }
        "not_contacted" => {
            private(access)?;
            let result = not_contacted::page(
                &state,
                community,
                limit_of(&request),
                request.before.as_deref(),
                request.search.as_deref(),
            )
            .await
            .map_err(|error| match error {
                not_contacted::QueryError::BadRequest(reason) => {
                    api_error(StatusCode::BAD_REQUEST, &reason)
                }
                not_contacted::QueryError::Internal(reason) => internal_error(&reason),
            })?;
            Ok(Json(result))
        }
        _ => Err(api_error(
            StatusCode::BAD_REQUEST,
            "unknown query: use status, templates, batches, batch, queue, drafts, safety_check, suppressions, unknown_sends, contacts, inbox, thread or not_contacted",
        )),
    }
}

/// Query string of Meta's subscription verification request.
#[derive(Deserialize)]
pub struct VerifyQuery {
    #[serde(rename = "hub.mode")]
    mode: Option<String>,
    #[serde(rename = "hub.verify_token")]
    verify_token: Option<String>,
    #[serde(rename = "hub.challenge")]
    challenge: Option<String>,
}

fn not_found() -> (StatusCode, Json<Value>) {
    api_error(StatusCode::NOT_FOUND, "not found")
}

async fn bind_connection(
    state: &Arc<AppState>,
    headers: &HeaderMap,
    id_str: &str,
) -> Result<
    (
        buzz_core::TenantContext,
        buzz_db::whatsapp::WhatsappConnection,
    ),
    (StatusCode, Json<Value>),
> {
    let connection_id = Uuid::parse_str(id_str).map_err(|_| not_found())?;
    let raw_host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    // The host, not the URL, decides the company: another company's connection id is a 404.
    let tenant = crate::tenant::bind_community(&state.db, raw_host)
        .await
        .map_err(|_| not_found())?;
    let connection = state
        .db
        .whatsapp_get_connection_by_id(tenant.community(), connection_id)
        .await
        .map_err(|_| not_found())?
        .ok_or_else(not_found)?;
    Ok((tenant, connection))
}

/// `GET /hooks/whatsapp/{id}`: Meta's subscription verification.
pub async fn webhook_verify(
    State(state): State<Arc<AppState>>,
    Path(id_str): Path<String>,
    Query(query): Query<VerifyQuery>,
    headers: HeaderMap,
) -> Result<Response, (StatusCode, Json<Value>)> {
    let (_, connection) = bind_connection(&state, &headers, &id_str).await?;
    let token_ok = query
        .verify_token
        .as_deref()
        .is_some_and(|token| verify_token_matches(token, &connection.verify_token_hash));
    match (query.mode.as_deref(), token_ok, query.challenge) {
        (Some("subscribe"), true, Some(challenge)) if challenge.len() <= 256 => Ok((
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            challenge,
        )
            .into_response()),
        _ => Err(api_error(StatusCode::FORBIDDEN, "verification failed")),
    }
}

/// `POST /hooks/whatsapp/{id}`: messages and delivery statuses from Meta.
pub async fn webhook_receive(
    State(state): State<Arc<AppState>>,
    Path(id_str): Path<String>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> ApiResult {
    let (tenant, connection) = bind_connection(&state, &headers, &id_str).await?;
    if body.len() > MAX_WEBHOOK_BODY_BYTES {
        return Err(api_error(
            StatusCode::PAYLOAD_TOO_LARGE,
            "webhook body too large",
        ));
    }
    let Some(kek) = state.config.accounts.account_kek() else {
        return Err(api_error(
            StatusCode::SERVICE_UNAVAILABLE,
            "whatsapp is not configured",
        ));
    };
    let app_secret = connect::open_app_secret(kek, *tenant.community().as_uuid(), &connection)
        .map_err(|reason| {
            tracing::error!("whatsapp webhook could not open the app secret: {reason}");
            api_error(StatusCode::INTERNAL_SERVER_ERROR, "internal server error")
        })?;
    let signature = headers
        .get(SIGNATURE_HEADER)
        .and_then(|value| value.to_str().ok());
    if !verify_signature(app_secret.as_bytes(), &body, signature) {
        tracing::warn!(community = %tenant.community(), "whatsapp webhook signature rejected");
        return Err(api_error(StatusCode::UNAUTHORIZED, "authentication failed"));
    }
    let payload: Value = serde_json::from_slice(&body)
        .map_err(|_| api_error(StatusCode::BAD_REQUEST, "invalid JSON body"))?;
    match process_payload(&state, &tenant, &connection, &payload).await {
        Ok(()) => Ok(Json(json!({ "ok": true }))),
        Err(reason) => {
            // 500 makes Meta redeliver; deduplication by message id keeps that safe.
            tracing::error!(community = %tenant.community(), "whatsapp webhook processing failed: {reason}");
            Err(api_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "processing failed, will be retried",
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_stage_capability_defaults_to_the_legacy_projection() {
        // GUARD: desktop-v3.0.37 sends no capability marker and rejects `stage: queued`.
        // This is the request seam that feeds `desk_fields_for_capability` for contacts,
        // inboxes and threads.
        let legacy: QueryRequest = serde_json::from_value(serde_json::json!({
            "what": "contacts"
        }))
        .expect("legacy query parses");
        assert_eq!(stage_support(&legacy), desk::StageSupport::LEGACY);

        let current: QueryRequest = serde_json::from_value(serde_json::json!({
            "what": "contacts",
            "capabilities": [QUEUED_STAGE_CAPABILITY]
        }))
        .expect("current query parses");
        assert!(stage_support(&current).queued);
    }

    #[test]
    fn ready_to_call_is_only_named_to_a_caller_that_asked_for_it() {
        // GUARD: desktops from v3.0.38 through v3.0.78 send the `queued` marker alone and show
        // an unfamiliar stage as "Not contacted". Knowing `queued` must not imply knowing
        // `ready_to_call`. This is the request seam that feeds the contact, inbox, thread and
        // count projections.
        let queued_only: QueryRequest = serde_json::from_value(serde_json::json!({
            "what": "contacts",
            "capabilities": [QUEUED_STAGE_CAPABILITY]
        }))
        .expect("query parses");
        assert_eq!(
            stage_support(&queued_only),
            desk::StageSupport {
                queued: true,
                ready_to_call: false,
                design: false,
            }
        );

        let current: QueryRequest = serde_json::from_value(serde_json::json!({
            "what": "contacts",
            "capabilities": [
                QUEUED_STAGE_CAPABILITY,
                READY_TO_CALL_STAGE_CAPABILITY,
                DESIGN_STAGE_CAPABILITY
            ]
        }))
        .expect("query parses");
        assert_eq!(stage_support(&current), desk::StageSupport::CURRENT);

        // An agent's CLI names only the stage it needs.
        let cli: QueryRequest = serde_json::from_value(serde_json::json!({
            "what": "contacts",
            "capabilities": [READY_TO_CALL_STAGE_CAPABILITY]
        }))
        .expect("query parses");
        assert_eq!(
            stage_support(&cli),
            desk::StageSupport {
                queued: false,
                ready_to_call: true,
                design: false,
            }
        );
    }

    #[test]
    fn the_design_stages_are_only_named_to_a_caller_that_asked_for_them() {
        // GUARD (R11): knowing `queued` and `ready_to_call` must not imply knowing the design
        // stages. The marker is the request seam that feeds the contact, inbox, thread and
        // count projections.
        assert_eq!(DESIGN_STAGE_CAPABILITY, "whatsapp-outreach-stage-design");
        let earlier: QueryRequest = serde_json::from_value(serde_json::json!({
            "what": "contacts",
            "capabilities": [QUEUED_STAGE_CAPABILITY, READY_TO_CALL_STAGE_CAPABILITY]
        }))
        .expect("query parses");
        assert!(!stage_support(&earlier).design);
        let design_only: QueryRequest = serde_json::from_value(serde_json::json!({
            "what": "contacts",
            "capabilities": [DESIGN_STAGE_CAPABILITY]
        }))
        .expect("query parses");
        assert_eq!(
            stage_support(&design_only),
            desk::StageSupport {
                queued: false,
                ready_to_call: false,
                design: true,
            }
        );
    }

    #[test]
    fn contacts_paging_and_counts_are_opt_in_request_fields() {
        let plain: QueryRequest = serde_json::from_value(serde_json::json!({
            "what": "contacts", "limit": 200
        }))
        .expect("an older desktop's query still parses");
        assert!(plain.before.is_none());
        assert!(!plain.counts);
        let paged: QueryRequest = serde_json::from_value(serde_json::json!({
            "what": "contacts", "before": "abcd", "counts": true
        }))
        .expect("a paged counting query parses");
        assert_eq!(paged.before.as_deref(), Some("abcd"));
        assert!(paged.counts);
    }

    #[test]
    fn a_contact_cursor_round_trips_and_keeps_microseconds() {
        let at = chrono::DateTime::from_timestamp_micros(1_790_000_123_456_789).expect("time");
        let cursor = WhatsappContactCursor {
            at,
            wa_id: "27821234567".to_owned(),
        };
        let encoded = encode_contact_cursor(&cursor);
        assert!(encoded.bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_eq!(decode_contact_cursor(&encoded), Some(cursor));
    }

    #[test]
    fn a_malformed_contact_cursor_is_refused() {
        let good = encode_contact_cursor(&WhatsappContactCursor {
            at: chrono::DateTime::from_timestamp_micros(1_790_000_000_000_000).expect("time"),
            wa_id: "27821234567".to_owned(),
        });
        assert!(decode_contact_cursor(&good).is_some());
        for bad in [
            String::new(),
            "not hex".to_owned(),
            // Odd length hex.
            good[..good.len() - 1].to_owned(),
            // Valid hex of bytes that are not UTF-8.
            "ff".to_owned(),
            hex::encode("no separator"),
            hex::encode("abc.27821234567"),
            hex::encode("1790000000000000."),
            hex::encode("1790000000000000.2782x234567"),
            hex::encode("1790000000000000.2782123456789012345"),
            // Out of the representable time range.
            hex::encode("9223372036854775807.27821234567"),
        ] {
            assert_eq!(decode_contact_cursor(&bad), None, "{bad:?}");
        }
    }

    #[test]
    fn every_stored_state_reads_as_a_state_the_app_parses() {
        // The app's parser accepts exactly these; anything else turns the whole thread into an error.
        const APP_STATES: [&str; 9] = [
            "draft",
            "rejected",
            "queued",
            "sending",
            "sent",
            "delivered",
            "read",
            "failed",
            "unconfirmed",
        ];
        for stored in [
            "held",
            "ready",
            "skipped",
            "draft",
            "rejected",
            "queued",
            "sending",
            "sent",
            "delivered",
            "read",
            "failed",
            "unconfirmed",
            // GUARD: an inbound reply is stored as `received`; the released 3.0.18 app throws
            // "invalid WhatsApp message state" for the whole thread unless it reads as `read`.
            "received",
        ] {
            assert!(
                APP_STATES.contains(&client_state(stored)),
                "{stored} -> {}",
                client_state(stored)
            );
        }
        assert_eq!(client_state("held"), "queued");
        assert_eq!(client_state("skipped"), "failed");
        assert_eq!(client_state("received"), "read");
    }

    #[test]
    fn a_dot_profile_name_shows_the_number_in_the_contact_view() {
        // GUARD: `contact_view` uses `contact_label`, so a name with no letter or digit is
        // shown as the number.
        let mut contact = WhatsappContact {
            wa_id: "27821234567".into(),
            display_name: ".".into(),
            lead_id: None,
            owner_pubkey: None,
            thread_root_event_id: None,
            last_inbound_at: None,
            last_outbound_at: None,
            outbound_since_inbound: 0,
            opted_out_at: None,
            opt_out_reason: None,
            paused_at: None,
            pause_reason: None,
            retry_after: None,
            created_at: Utc::now(),
            connection_id: None,
        };
        let view = contact_view(&contact, Utc::now(), &OutreachFlags::default());
        assert_eq!(view["displayName"], "+27821234567");
        contact.display_name = "Thabo".into();
        let view = contact_view(&contact, Utc::now(), &OutreachFlags::default());
        assert_eq!(view["displayName"], "Thabo");
    }

    fn message(state: &str, idx: i32) -> WhatsappMessage {
        WhatsappMessage {
            id: Uuid::new_v4(),
            wa_id: "27821234567".into(),
            direction: "out".into(),
            kind: "template".into(),
            body: "Hi".into(),
            template_name: Some("intro".into()),
            template_language: Some("en".into()),
            params: json!(["x"]),
            state: state.into(),
            skip_reason: None,
            wamid: None,
            error_code: None,
            error_text: None,
            event_id: None,
            batch_id: None,
            batch_idx: Some(idx),
            new_chat: true,
            send_after: None,
            sender_pubkey: None,
            sent_at: None,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn only_ready_rows_say_when_they_go_out() {
        use chrono::TimeZone;
        // 03:00 UTC is 05:00 in Johannesburg: the next window opens at 06:00 UTC.
        let night = Utc
            .with_ymd_and_hms(2026, 10, 29, 3, 0, 0)
            .single()
            .expect("time");
        let mut ready = message("ready", 0);
        assert_eq!(
            sends_at(&ready, night).as_deref(),
            Some("2026-10-29T06:00:00+00:00")
        );
        ready.new_chat = false;
        assert_eq!(
            sends_at(&ready, night).as_deref(),
            Some("2026-10-29T03:00:00+00:00")
        );
        // Released by the owner: the release moment, not the window.
        ready.new_chat = true;
        ready.send_after = Some(night + chrono::Duration::minutes(1));
        assert_eq!(
            sends_at(&ready, night).as_deref(),
            Some("2026-10-29T03:01:00+00:00")
        );
        for state in ["held", "queued", "sending", "sent", "failed", "draft"] {
            assert_eq!(sends_at(&message(state, 1), night), None, "{state}");
        }
    }

    #[test]
    fn batch_row_counts_group_the_states() {
        let rows = vec![
            message("held", 0),
            message("ready", 1),
            message("sent", 2),
            message("read", 3),
            message("failed", 4),
            message("unconfirmed", 5),
            message("dropped", 6),
        ];
        let counts = row_counts(&rows);
        assert_eq!(counts["total"], 7);
        assert_eq!(counts["ready"], 2);
        assert_eq!(counts["sent"], 2);
        assert_eq!(counts["failed"], 2);
        assert_eq!(counts["dropped"], 1);
    }

    #[test]
    fn a_contact_whose_only_row_waits_for_approval_is_not_sent() {
        let contact = WhatsappContact {
            wa_id: "27821234567".into(),
            display_name: String::new(),
            lead_id: None,
            owner_pubkey: None,
            thread_root_event_id: None,
            last_inbound_at: None,
            last_outbound_at: None,
            outbound_since_inbound: 0,
            opted_out_at: None,
            opt_out_reason: None,
            paused_at: None,
            pause_reason: None,
            retry_after: None,
            created_at: Utc::now(),
            connection_id: None,
        };
        let waiting = OutreachFlags {
            awaiting_approval: true,
            ..OutreachFlags::default()
        };
        assert_eq!(outreach_status(&contact, &waiting), "waiting_for_approval");
        let queued = OutreachFlags {
            queued: true,
            ..OutreachFlags::default()
        };
        assert_eq!(outreach_status(&contact, &queued), "queued");
        let sent = OutreachFlags {
            sent: true,
            ..OutreachFlags::default()
        };
        assert_eq!(outreach_status(&contact, &sent), "sent");
        assert_eq!(outreach_status(&contact, &OutreachFlags::default()), "none");
        let replied = WhatsappContact {
            last_inbound_at: Some(Utc::now()),
            ..contact.clone()
        };
        assert_eq!(outreach_status(&replied, &waiting), "replied");
        let opted_out = WhatsappContact {
            opted_out_at: Some(Utc::now()),
            ..contact
        };
        assert_eq!(outreach_status(&opted_out, &sent), "opted_out");
    }

    #[test]
    fn contact_view_never_exposes_more_than_the_contract() {
        let contact = WhatsappContact {
            wa_id: "27821234567".into(),
            display_name: "Thabo".into(),
            lead_id: Some("lead".into()),
            owner_pubkey: Some(vec![1; 32]),
            thread_root_event_id: None,
            last_inbound_at: Some(Utc::now()),
            last_outbound_at: None,
            outbound_since_inbound: 0,
            opted_out_at: None,
            opt_out_reason: None,
            paused_at: None,
            pause_reason: None,
            retry_after: None,
            created_at: Utc::now(),
            connection_id: None,
        };
        let view = contact_view(&contact, Utc::now(), &OutreachFlags::default());
        assert_eq!(view["e164"], "+27821234567");
        assert_eq!(view["windowOpen"], true);
        assert_eq!(view["unanswered"], true);
        assert_eq!(view["optedOut"], false);
    }

    #[test]
    fn a_business_stop_is_an_additive_contact_field() {
        let contact = WhatsappContact {
            wa_id: "27821234567".into(),
            display_name: "Thabo".into(),
            lead_id: Some("business-1".into()),
            owner_pubkey: None,
            thread_root_event_id: None,
            last_inbound_at: None,
            last_outbound_at: None,
            outbound_since_inbound: 0,
            opted_out_at: None,
            opt_out_reason: None,
            paused_at: None,
            pause_reason: None,
            retry_after: None,
            created_at: Utc::now(),
            connection_id: None,
        };
        let stop = WhatsappBusinessStop {
            business_id: "business-1".into(),
            source_wa_id: "27821230000".into(),
            reason: "contact opted out".into(),
            matched_rule: Some("en_stop".into()),
            created_at: Utc::now(),
        };
        let stopped = with_business_stop(
            contact_view(&contact, Utc::now(), &OutreachFlags::default()),
            Some(&stop),
        );
        assert_eq!(stopped["businessOutreachStopped"], true);
        assert_eq!(stopped["businessStopReason"], "contact opted out");

        let clear = with_business_stop(
            contact_view(&contact, Utc::now(), &OutreachFlags::default()),
            None,
        );
        assert_eq!(clear["businessOutreachStopped"], false);
        assert!(clear["businessStopReason"].is_null());
    }

    #[test]
    fn safety_check_identities_are_canonical_and_strict() {
        assert_eq!(
            normalize_suppression_identity(" phone ", "+27 82 123 4567"),
            Ok(("phone".into(), "27821234567".into()))
        );
        assert_eq!(
            normalize_suppression_identity("email", "  OWNER@Example.COM "),
            Ok(("email".into(), "owner@example.com".into()))
        );
        assert_eq!(
            normalize_suppression_identity("domain", "Example.COM."),
            Ok(("domain".into(), "example.com".into()))
        );
        for (kind, value) in [
            ("phone", "not-a-phone"),
            ("email", "no-at-sign"),
            ("domain", "localhost"),
            ("domain", "bad host.example"),
            ("address", "x"),
        ] {
            assert!(
                normalize_suppression_identity(kind, value).is_err(),
                "{kind}:{value}"
            );
        }
    }

    #[test]
    fn connect_requests_never_print_secrets_in_errors() {
        for error in [
            ConnectError::NotConfigured,
            ConnectError::TokenRejected,
            ConnectError::GraphUnavailable,
            ConnectError::Internal("secret-looking-detail".into()),
        ] {
            assert!(!error.message().contains("secret-looking-detail"));
        }
    }

    fn media_record(
        kind: &str,
        state: Option<&str>,
        stored: Option<Value>,
        error: Option<&str>,
    ) -> WhatsappMedia {
        WhatsappMedia {
            message_id: Uuid::nil(),
            wa_id: "27821234567".into(),
            media: json!({"type": kind, "caption": "look"}),
            state: state.map(str::to_owned),
            stored,
            attempts: 0,
            retry_at: None,
            error: error.map(str::to_owned),
            linked: false,
            event_id: None,
            created_at: Utc::now(),
        }
    }

    #[test]
    fn a_stored_sticker_is_served_with_its_url_for_the_app_and_agents() {
        let sha = "ab".repeat(32);
        let media = media_record(
            "sticker",
            Some("stored"),
            Some(
                json!({"sha256": sha, "ext": "webp", "mime": "image/webp", "size": 900, "opaque": false}),
            ),
            None,
        );
        let view = media_view(&media, "https://acme.example/media");
        assert_eq!(view["type"], "sticker");
        assert_eq!(view["state"], "stored");
        assert_eq!(
            view["url"],
            format!("https://acme.example/media/{sha}.webp")
        );
        assert_eq!(view["mime"], "image/webp");
        assert_eq!(view["canRetry"], false);
        assert_eq!(
            view["description"],
            "Customer sent a sticker with the caption: look"
        );
    }

    #[test]
    fn a_failed_download_offers_retry_unless_retrying_cannot_help() {
        let retryable = media_record("image", Some("failed"), None, Some("timeout"));
        let view = media_view(&retryable, "https://acme.example/media");
        assert_eq!(
            (view["state"].as_str(), view["url"].is_null()),
            (Some("failed"), true)
        );
        assert_eq!(view["canRetry"], true);
        for (state, error) in [
            ("failed", "too_large"),
            ("failed", "no_media_id"),
            ("gone", "not_found"),
            ("pending", "timeout"),
        ] {
            let view = media_view(&media_record("image", Some(state), None, Some(error)), "b");
            assert_eq!(view["canRetry"], false, "{state} {error}");
        }
    }

    #[test]
    fn a_location_has_no_download_state_and_keeps_its_coordinates() {
        let mut place = media_record("location", None, None, None);
        place.media = json!({"type": "location", "latitude": -26.2, "longitude": 28.04, "name": "Guest House"});
        let view = media_view(&place, "b");
        assert_eq!(view["state"], "none");
        assert_eq!(view["latitude"], -26.2);
        assert_eq!(view["name"], "Guest House");
        assert!(view["url"].is_null());
    }

    #[test]
    fn number_refusals_map_to_statuses_the_desktop_can_tell_apart() {
        // GUARD: the desktop reads a 404 from `numbers/available` as "this relay is too old", so
        // an account Meta refuses to show must never answer 404.
        let (status, Json(body)) = connect_error(ConnectError::WabaNotVisible);
        assert_eq!(status, StatusCode::BAD_GATEWAY);
        assert_eq!(body["code"], "whatsapp_waba_not_visible");
        assert!(body["error"]
            .as_str()
            .is_some_and(|text| text.contains("system user")));
        let (status, Json(body)) = connect_error(ConnectError::NumberNotFound);
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["code"], "whatsapp_number_not_found");
        // The first number's connect keeps its old answer.
        let (status, Json(body)) = connect_error(ConnectError::AlreadyConnected);
        assert_eq!(status, StatusCode::CONFLICT);
        assert_eq!(body["code"], "whatsapp_already_connected");
    }

    #[test]
    fn a_contact_view_names_the_number_it_talks_to() {
        let number = Uuid::new_v4();
        let mut numbers = HashMap::new();
        numbers.insert(number, Some("+27 61 534 0627".to_string()));
        let mut contact = WhatsappContact {
            wa_id: "27821234567".to_owned(),
            display_name: "Thabo".to_owned(),
            lead_id: None,
            owner_pubkey: None,
            thread_root_event_id: None,
            last_inbound_at: None,
            last_outbound_at: None,
            outbound_since_inbound: 0,
            opted_out_at: None,
            opt_out_reason: None,
            paused_at: None,
            pause_reason: None,
            retry_after: None,
            created_at: Utc::now(),
            connection_id: Some(number),
        };
        let view = with_number(json!({}), &contact, &numbers);
        assert_eq!(view["numberId"], number.to_string());
        assert_eq!(view["fromNumber"], "+27 61 534 0627");
        // No number, or a number that was removed, reads as null for both.
        contact.connection_id = None;
        let view = with_number(json!({}), &contact, &numbers);
        assert_eq!(view["numberId"], Value::Null);
        assert_eq!(view["fromNumber"], Value::Null);
        contact.connection_id = Some(Uuid::new_v4());
        let view = with_number(json!({}), &contact, &numbers);
        assert_eq!(view["numberId"], Value::Null);
        assert_eq!(view["fromNumber"], Value::Null);
        // A number with no display name yet still has an id.
        let mut unnamed = HashMap::new();
        unnamed.insert(number, None);
        contact.connection_id = Some(number);
        let view = with_number(json!({}), &contact, &unnamed);
        assert_eq!(view["numberId"], number.to_string());
        assert_eq!(view["fromNumber"], Value::Null);
    }
}
