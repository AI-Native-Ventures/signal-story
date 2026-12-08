//! WhatsApp outreach member commands: batches, owner decisions, sends and settings.
//!
//! These run after the ingest pipeline has verified the signature, timestamp, identity and
//! `MessagesWrite` scope. This module owns the role checks: only the owner or an admin can
//! decide a batch or change settings; owner, admins and members of the private Outreach
//! channel can prepare batches, send inside an open window, and take approved messages that
//! still wait out of the queue (that only ever shrinks what is sent).
//!
//! Commands are recorded in the relay's own tables (batch, message and contact rows), not as
//! stored events: the event is the request, the tables are the durable state, and every
//! command carries its own idempotency key (`batchId`, `requestId`).

use std::collections::HashSet;
use std::sync::Arc;

use chrono::{Duration, Utc};
use nostr::Event;
use serde::Deserialize;
use uuid::Uuid;

use buzz_core::kind::{
    KIND_WHATSAPP_BATCH, KIND_WHATSAPP_BATCH_DECISION, KIND_WHATSAPP_CONTACT_UPDATE,
    KIND_WHATSAPP_SAFETY_ACTION, KIND_WHATSAPP_SEND_REQUEST, KIND_WHATSAPP_SETTINGS,
    KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY,
};
use buzz_core::whatsapp_stage::{derive_stage, WhatsappStage};
use buzz_core::TenantContext;
use buzz_db::whatsapp::{
    BatchDecisionOutcome, CallBriefChange, CallCloser, DraftDecisionOutcome, NewOutboundMessage,
    RowEdit, SendNowOutcome, UnknownSendReplacement, WhatsappBatch, MAX_DAILY_NEW_CHAT_CAP,
    OWNER_PAUSE_REASON,
};
use buzz_db::whatsapp_design::{DesignMentionKind, DesignRequest};

use super::ingest::{IngestAuth, IngestError, IngestResult};
use crate::state::AppState;
use crate::whatsapp::connect::{company_pause_reason, sync_templates};
use crate::whatsapp::design::{self, DesignBriefCommand, DesignCommand, DesignError};
use crate::whatsapp::inbound::{load_lead_phone_lookup, LeadPhoneLookup, LeadPhoneMatch};
use crate::whatsapp::policy::{
    account_retry_error_codes, clean_title, contact_label, e164, is_contact_engagement_limit,
    normalize_wa_id, render_template, retry_scope_for_error_code, template_slot_count, window_open,
    FailureRetryScope, SEND_NOW_MAX_ROWS,
};
use crate::whatsapp::sender::{
    check_send, enqueue_send, safety_refusal, Enqueued, SendCommand, SendContext, TemplateRef,
};
use crate::whatsapp::{access_for, channel, parse_uuid, queue, Access};

const MAX_BATCH_ROWS: usize = 500;
const MAX_MATERIAL_LINKS: usize = 10;
const MAX_NOTE_CHARS: usize = 1000;
const MAX_ROW_REFUSALS_SHOWN: usize = 5;
const MAX_TEXT_CHARS: usize = 4096;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchRow {
    to: String,
    #[serde(default)]
    lead_id: Option<String>,
    /// Optional name for the contact, used only when WhatsApp has not reported one.
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    params: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BatchCommand {
    v: u8,
    batch_id: String,
    template: String,
    #[serde(default = "default_language")]
    language: String,
    rows: Vec<BatchRow>,
    #[serde(default)]
    material_links: Vec<String>,
    #[serde(default)]
    note: String,
}

fn default_language() -> String {
    "en".to_string()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RowEditCommand {
    idx: i32,
    params: Vec<String>,
}

/// The `decision` of a 47049 command that takes waiting messages out of the queue.
const QUEUE_REMOVAL_DECISION: &str = "remove_queued";

/// Take approved messages that still wait out of the queue (kind 47049, decision
/// `remove_queued`). Exactly one of `keep`, `remove` or `all` names the messages.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueRemovalCommand {
    v: u8,
    /// Narrow the command to one approved batch.
    #[serde(default)]
    batch_id: Option<String>,
    /// Industries or verticals to keep: every other waiting message leaves the queue.
    #[serde(default)]
    keep: Vec<String>,
    /// Industries or verticals to take out.
    #[serde(default)]
    remove: Vec<String>,
    /// Take every waiting message in scope out.
    #[serde(default)]
    all: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DecisionCommand {
    v: u8,
    /// Decide a batch ...
    #[serde(default)]
    batch_id: Option<String>,
    /// ... or one agent draft.
    #[serde(default)]
    draft_id: Option<String>,
    decision: String,
    #[serde(default)]
    drop_rows: Vec<i32>,
    #[serde(default)]
    edit_rows: Vec<RowEditCommand>,
    /// Edited text for a text draft.
    #[serde(default)]
    text: Option<String>,
    /// Edited parameters for a template draft.
    #[serde(default)]
    params: Option<Vec<String>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendTemplate {
    name: String,
    #[serde(default = "default_language")]
    language: String,
    #[serde(default)]
    params: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendRequestCommand {
    v: u8,
    request_id: String,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    thread_root: Option<String>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    template: Option<SendTemplate>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsCommand {
    v: u8,
    /// The manually controlled pause sent by current and older desktop clients.
    #[serde(default)]
    sending_paused: Option<bool>,
    #[serde(default)]
    daily_new_chat_cap: Option<i32>,
    #[serde(default)]
    sync_templates: Option<bool>,
    #[serde(default)]
    template_title: Option<TemplateTitleCommand>,
    /// Owner or admin recovery action for stored account-level Meta refusals. It never creates a
    /// new message row, so the original idempotency keys continue to fence the resend.
    #[serde(default)]
    resume_and_retry: bool,
    /// Owner or admin pause (or resume) of ONE number. The other numbers keep sending.
    #[serde(default)]
    number_pause: Option<NumberPauseCommand>,
    /// Owner or admin change of ONE number's daily cap on new chats.
    #[serde(default)]
    number_cap: Option<NumberCapCommand>,
}

impl SettingsCommand {
    fn is_empty(&self) -> bool {
        self.sending_paused.is_none()
            && self.daily_new_chat_cap.is_none()
            && self.sync_templates != Some(true)
            && self.template_title.is_none()
            && !self.resume_and_retry
            && self.number_pause.is_none()
            && self.number_cap.is_none()
    }
}

/// Set one number's daily cap.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NumberCapCommand {
    /// Connection id of the number.
    connection_id: String,
    /// New cap on NEW chats per day, 0 through 1000.
    daily_new_chat_cap: i32,
}

/// Pause or resume one number.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NumberPauseCommand {
    /// Connection id of the number.
    connection_id: String,
    /// `true` pauses the number, `false` resumes it.
    paused: bool,
}

/// Rename a template (owner or admin) or propose a better title (any Outreach member).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TemplateTitleCommand {
    /// Meta template name or the current title.
    template: String,
    #[serde(default = "default_language")]
    language: String,
    title: String,
    #[serde(default)]
    propose: bool,
}

/// Rename a contact, set its pipeline stage and/or change its call brief (kind 47052).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ContactUpdateCommand {
    v: u8,
    wa_id: String,
    /// One of the stages a person may set by hand.
    #[serde(default)]
    stage: Option<String>,
    /// `Some(Some(text))` sets the label, `Some(None)` (JSON `null`) clears it, absent leaves it.
    #[serde(default, deserialize_with = "present_or_null")]
    label: Option<Option<String>>,
    /// What the person who phones the business needs: a link, a note and who makes the call.
    /// Stored with the stage in one write, so a move to `ready_to_call` never lands without it.
    #[serde(default)]
    call_brief: Option<CallBriefCommand>,
    /// The brief of a website design: what the owner found, where else the business is on the
    /// web, and the agent that makes it. Goes with stage `approved_for_design` and is stored with
    /// it in one write.
    #[serde(default)]
    design_brief: Option<DesignBriefCommand>,
    /// `true`: an owner or admin approves the finished design for hosting. Sent on its own.
    #[serde(default)]
    design_approve: Option<bool>,
    /// The designer finished: the canvas address. Sent on its own.
    #[serde(default)]
    design_ready: Option<DesignReadyCommand>,
    /// The designer could not finish: why. Sent on its own.
    #[serde(default)]
    design_failed: Option<DesignReasonCommand>,
    /// The designer put the approved design online: the site address. Sent on its own.
    #[serde(default)]
    design_hosted: Option<DesignHostedCommand>,
    /// The designer could not put the design online: why. Sent on its own.
    #[serde(default)]
    design_host_failed: Option<DesignReasonCommand>,
    /// Message id whose inbound media download should be started again (the owner pressed
    /// Retry on a picture, sticker or voice note that could not be loaded). Sent on its own.
    #[serde(default)]
    retry_media: Option<String>,
    /// Failed outbound message whose safe recovery the owner requested. Account-wide failures
    /// resume all eligible rows together; temporary failures requeue only this row.
    #[serde(default)]
    retry_send: Option<String>,
    /// Owner-selected delayed retry for Meta's documented recipient engagement limit (131049).
    /// This is deliberately separate from `retrySend`: it never releases the row immediately.
    #[serde(default)]
    retry_later: Option<RetryLaterCommand>,
}

/// The designer's finished design.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DesignReadyCommand {
    /// `https://claude.ai/artifact/<id>` or `https://claude.ai/code/artifact/<id>`.
    canvas_url: String,
}

/// The designer's report of a design or hosting that failed.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DesignReasonCommand {
    /// Why, at most 500 characters.
    reason: String,
}

/// The designer's report of a site that is online.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DesignHostedCommand {
    /// An `https` address.
    site_url: String,
}

impl ContactUpdateCommand {
    /// A step of the design pipeline that is sent on its own.
    fn design_step(&self) -> Option<DesignCommand> {
        if self.design_approve == Some(true) {
            return Some(DesignCommand::Approve);
        }
        if let Some(ready) = &self.design_ready {
            return Some(DesignCommand::Ready {
                canvas_url: ready.canvas_url.clone(),
            });
        }
        if let Some(failed) = &self.design_failed {
            return Some(DesignCommand::Failed {
                reason: failed.reason.clone(),
            });
        }
        if let Some(hosted) = &self.design_hosted {
            return Some(DesignCommand::Hosted {
                site_url: hosted.site_url.clone(),
            });
        }
        self.design_host_failed
            .as_ref()
            .map(|failed| DesignCommand::HostFailed {
                reason: failed.reason.clone(),
            })
    }

    /// How many design steps this command names (a command may name only one).
    fn design_step_count(&self) -> usize {
        usize::from(self.design_approve.is_some())
            + usize::from(self.design_ready.is_some())
            + usize::from(self.design_failed.is_some())
            + usize::from(self.design_hosted.is_some())
            + usize::from(self.design_host_failed.is_some())
    }

    /// The command carries any part of the design pipeline.
    fn has_design(&self) -> bool {
        self.design_brief.is_some() || self.design_step_count() > 0
    }
}

fn design_error(error: DesignError) -> IngestError {
    match error {
        DesignError::Invalid(reason) => invalid(reason),
        DesignError::Restricted(reason) => restricted(reason),
        DesignError::Internal(reason) => internal(reason),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RetryLaterCommand {
    message_id: String,
    days: i64,
}

/// Owner-maintained safety action (kind 47053). Phone is the only accepted identity today;
/// the database identity model is intentionally ready for future email and domain channels.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SafetyActionCommand {
    v: u8,
    action: String,
    wa_id: String,
    #[serde(default)]
    reason: Option<String>,
}

/// Owner recovery for a send that may have reached Meta before the relay lost its result.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnknownSendRecoveryCommand {
    v: u8,
    action: String,
    message_id: String,
    #[serde(default)]
    confirm: bool,
}

/// The call brief of a contact. Each field is absent to leave it alone, JSON `null` to clear
/// it, or a value to set it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CallBriefCommand {
    /// Where the prepared work is: a full `http` or `https` address.
    #[serde(default, deserialize_with = "present_or_null")]
    link: Option<Option<String>>,
    /// What the person who calls needs to know.
    #[serde(default, deserialize_with = "present_or_null")]
    note: Option<Option<String>>,
    /// Hex pubkey of the person who will make the call. Never an agent.
    #[serde(default, deserialize_with = "present_or_null")]
    assignee: Option<Option<String>>,
}

/// Tell an absent field (`None`) from an explicit `null` (`Some(None)`).
fn present_or_null<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// Longest owner label, in characters.
const MAX_LABEL_CHARS: usize = 120;
/// Longest call-brief link and note, in characters. The table refuses anything longer.
const MAX_CALL_LINK_CHARS: usize = 2000;
const MAX_CALL_NOTE_CHARS: usize = 2000;
/// Most people looked through when checking who a call may be given to.
const MAX_CALL_CLOSERS: i64 = 200;
/// The stages a person may set by hand, as the refusal names them.
const MANUAL_STAGE_NAMES: &str =
    "contacted, replied, wants_call, approved_for_design, design_ready, ready_to_show, shown, ready_to_call, call_booked, quote_sent, client or no_thanks";
const MAX_SAFETY_REASON_CHARS: usize = 500;

fn restricted(reason: impl std::fmt::Display) -> IngestError {
    IngestError::Rejected(format!("restricted: {reason}"))
}

fn invalid(reason: impl std::fmt::Display) -> IngestError {
    IngestError::Rejected(format!("invalid: {reason}"))
}

fn internal(reason: impl std::fmt::Display) -> IngestError {
    IngestError::Internal(format!("error: {reason}"))
}

fn parse<'a, T: Deserialize<'a>>(event: &'a Event) -> Result<T, IngestError> {
    serde_json::from_str(&event.content)
        .map_err(|error| invalid(format!("command content: {error}")))
}

fn ok(event: &Event, message: impl Into<String>) -> IngestResult {
    IngestResult {
        event_id: event.id.to_hex(),
        accepted: true,
        message: message.into(),
    }
}

fn check_version(v: u8) -> Result<(), IngestError> {
    if v == 1 {
        Ok(())
    } else {
        Err(invalid("v must be 1"))
    }
}

/// Route one WhatsApp command.
pub async fn handle(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    event: Event,
    auth: IngestAuth,
) -> Result<IngestResult, IngestError> {
    let access = access_for(state, tenant, auth.pubkey())
        .await
        .map_err(internal)?;
    let kind = u32::from(event.kind.as_u16());
    // A revoked WhatsApp entry stops everyone but the owner and admins from
    // preparing batches or sending, so a revoke takes effect on agents at once.
    if matches!(
        kind,
        KIND_WHATSAPP_BATCH | KIND_WHATSAPP_SEND_REQUEST | KIND_WHATSAPP_CONTACT_UPDATE
    ) && !access.is_owner_admin()
        && crate::handlers::company_access::access_revoked(
            state,
            tenant.community(),
            buzz_core::company_access::AccessCategory::Whatsapp,
        )
        .await
        .map_err(internal)?
    {
        return Err(restricted(
            "WhatsApp access was revoked by the owner; ask the owner to grant it again",
        ));
    }
    match kind {
        KIND_WHATSAPP_BATCH => handle_batch(tenant, state, &event, access).await,
        KIND_WHATSAPP_BATCH_DECISION => handle_decision(tenant, state, &event, access).await,
        KIND_WHATSAPP_SEND_REQUEST => handle_send(tenant, state, &event, access).await,
        KIND_WHATSAPP_SETTINGS => handle_settings(tenant, state, &event, access).await,
        KIND_WHATSAPP_CONTACT_UPDATE => handle_contact_update(tenant, state, &event, access).await,
        KIND_WHATSAPP_SAFETY_ACTION => handle_safety_action(tenant, state, &event, access).await,
        KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY => {
            handle_unknown_send_recovery(tenant, state, &event, access).await
        }
        _ => Err(invalid(format!("unknown WhatsApp command kind {kind}"))),
    }
}

/// Refusal text for one batch row, or `None` when the row can be sent.
pub fn row_refusal(contact: Option<&buzz_db::whatsapp::WhatsappContact>) -> Option<String> {
    let contact = contact?;
    if let Some(at) = contact.opted_out_at {
        return Some(format!("contact opted out on {}", at.format("%Y-%m-%d")));
    }
    if contact.paused_at.is_some() {
        return Some(format!(
            "contact is paused: {}",
            contact.pause_reason.as_deref().unwrap_or("blocked by Meta")
        ));
    }
    if contact.outbound_since_inbound >= 1 {
        return Some("already messaged with no reply yet".to_string());
    }
    None
}

fn valid_link(link: &str) -> bool {
    link.len() <= 2048
        && url::Url::parse(link)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.host_str().is_some())
}

async fn handle_batch(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    event: &Event,
    access: Access,
) -> Result<IngestResult, IngestError> {
    if !access.can_send() {
        return Err(restricted(
            "only the owner, admins, their agents and Outreach members can prepare batches",
        ));
    }
    let command: BatchCommand = parse(event)?;
    check_version(command.v)?;
    let community = tenant.community();
    let batch_id = parse_uuid(&command.batch_id, "batchId").map_err(invalid)?;
    // GUARD: a retry of a batch the relay already holds is answered before any row check.
    // Rows of a batch that has since been sent fail the one-message-in-a-row rule, so
    // without this early answer a CLI retry would see an error for work that succeeded.
    if state
        .db
        .whatsapp_get_batch(community, batch_id)
        .await
        .map_err(internal)?
        .is_some()
    {
        return Ok(ok(event, "duplicate: this batch was already received"));
    }
    if command.rows.is_empty() || command.rows.len() > MAX_BATCH_ROWS {
        return Err(invalid(format!(
            "a batch has 1 through {MAX_BATCH_ROWS} rows"
        )));
    }
    if command.material_links.len() > MAX_MATERIAL_LINKS
        || command.material_links.iter().any(|link| !valid_link(link))
    {
        return Err(invalid(format!(
            "materialLinks: up to {MAX_MATERIAL_LINKS} http(s) links"
        )));
    }
    if command.note.chars().count() > MAX_NOTE_CHARS {
        return Err(invalid(format!(
            "note is longer than {MAX_NOTE_CHARS} characters"
        )));
    }
    if state
        .db
        .whatsapp_get_connection(community)
        .await
        .map_err(internal)?
        .is_none()
    {
        return Err(restricted("no WhatsApp number is connected"));
    }
    let template = state
        .db
        .whatsapp_find_template(community, command.template.trim(), command.language.trim())
        .await
        .map_err(internal)?
        .ok_or_else(|| {
            invalid(format!(
                "template {} ({}) is not approved; run `colony whatsapp templates`",
                command.template, command.language
            ))
        })?;
    let slots = template_slot_count(&template.body);

    let now = Utc::now();
    let sender = event.pubkey.to_bytes().to_vec();
    let mut refusals: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut rows: Vec<NewOutboundMessage> = Vec::with_capacity(command.rows.len());
    let mut leads: Vec<(String, String)> = Vec::new();
    let mut names: Vec<(String, String)> = Vec::new();
    let mut lead_lookup: Option<LeadPhoneLookup> = None;
    for (index, row) in command.rows.iter().enumerate() {
        let label = format!("row {index} ({})", row.to.trim());
        let Some(wa_id) = normalize_wa_id(&row.to) else {
            refusals.push(format!("{label}: not a phone number"));
            continue;
        };
        if !seen.insert(wa_id.clone()) {
            refusals.push(format!("{label}: number appears twice in this batch"));
            continue;
        }
        if row.params.len() != slots {
            refusals.push(format!(
                "{label}: template needs {slots} parameter(s), got {}",
                row.params.len()
            ));
            continue;
        }
        let body = match render_template(&template.body, &row.params) {
            Ok(body) => body,
            Err(reason) => {
                refusals.push(format!("{label}: {reason}"));
                continue;
            }
        };
        let contact = state
            .db
            .whatsapp_get_contact(community, &wa_id)
            .await
            .map_err(internal)?;
        let existing_lead = contact
            .as_ref()
            .and_then(|contact| contact.lead_id.as_deref());
        let supplied_lead = row
            .lead_id
            .as_deref()
            .map(str::trim)
            .filter(|lead| !lead.is_empty());
        let resolved_lead = if existing_lead.is_none() && supplied_lead.is_none() {
            if lead_lookup.is_none() {
                lead_lookup = Some(
                    load_lead_phone_lookup(state, tenant)
                        .await
                        .map_err(internal)?,
                );
            }
            let Some(lead_lookup) = lead_lookup.as_ref() else {
                return Err(internal("batch contact lead lookup was not initialized"));
            };
            match lead_lookup.find_lead_by_phone(&wa_id) {
                LeadPhoneMatch::Unique(lead_id) => Some(lead_id),
                LeadPhoneMatch::None | LeadPhoneMatch::Ambiguous => None,
            }
        } else {
            None
        };
        let safety = state
            .db
            .whatsapp_send_safety(
                community,
                &wa_id,
                existing_lead.or(supplied_lead).or(resolved_lead.as_deref()),
            )
            .await
            .map_err(internal)?;
        if let Some(safety) = safety.as_ref() {
            refusals.push(format!("{label}: {}", safety_refusal(safety)));
            continue;
        }
        if let Some(reason) = row_refusal(contact.as_ref()) {
            refusals.push(format!("{label}: {reason}"));
            continue;
        }
        let new_chat = !window_open(contact.as_ref().and_then(|c| c.last_inbound_at), now);
        if existing_lead.is_none() {
            if let Some(lead) = supplied_lead.or(resolved_lead.as_deref()) {
                leads.push((wa_id.clone(), lead.to_string()));
            }
        }
        if let Some(name) = row.name.as_ref().filter(|name| !name.trim().is_empty()) {
            names.push((wa_id.clone(), name.trim().to_string()));
        }
        rows.push(NewOutboundMessage {
            id: Uuid::new_v4(),
            wa_id,
            kind: "template".to_string(),
            body,
            template_name: Some(template.name.clone()),
            template_language: Some(template.language.clone()),
            params: serde_json::json!(row.params),
            state: "held".to_string(),
            idempotency_key: format!("batch:{batch_id}:{index}"),
            batch_id: Some(batch_id),
            batch_idx: Some(index as i32),
            new_chat,
            sender_pubkey: sender.clone(),
        });
    }
    if !refusals.is_empty() {
        let shown = refusals
            .iter()
            .take(MAX_ROW_REFUSALS_SHOWN)
            .cloned()
            .collect::<Vec<_>>()
            .join("; ");
        let more = refusals.len().saturating_sub(MAX_ROW_REFUSALS_SHOWN);
        return Err(invalid(format!(
            "{} row(s) refused, nothing was saved: {shown}{}",
            refusals.len(),
            if more > 0 {
                format!("; and {more} more")
            } else {
                String::new()
            }
        )));
    }

    for row in &rows {
        state
            .db
            .whatsapp_ensure_contact(community, &row.wa_id, None)
            .await
            .map_err(internal)?;
        state
            .db
            .whatsapp_set_owner_if_unowned(community, &row.wa_id, &sender)
            .await
            .map_err(internal)?;
    }
    for (wa_id, name) in &names {
        state
            .db
            .whatsapp_set_name_if_blank(community, wa_id, name)
            .await
            .map_err(internal)?;
    }
    for (wa_id, lead) in &leads {
        state
            .db
            .whatsapp_set_lead(community, wa_id, lead)
            .await
            .map_err(internal)?;
    }
    let batch = WhatsappBatch {
        id: batch_id,
        created_by: sender.clone(),
        template_name: template.name.clone(),
        language: template.language.clone(),
        status: "pending".to_string(),
        note: command.note.trim().to_string(),
        material_links: serde_json::json!(command.material_links),
        decided_by: None,
        decided_at: None,
        created_at: now,
    };
    let inserted = state
        .db
        .whatsapp_insert_batch(community, &batch, event.id.as_bytes(), &rows)
        .await
        .map_err(internal)?;
    if !inserted {
        return Ok(ok(event, "duplicate: this batch was already received"));
    }
    channel::post_notice(
        state,
        tenant,
        "batch_pending",
        &format!(
            "Batch {} is waiting for approval: {} message(s), template {}. Nothing is sent until the owner or an admin approves it.",
            &batch_id.simple().to_string()[..8],
            rows.len(),
            template.name
        ),
    )
    .await;
    Ok(ok(
        event,
        format!("pending approval: {} row(s)", rows.len()),
    ))
}

async fn handle_decision(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    event: &Event,
    access: Access,
) -> Result<IngestResult, IngestError> {
    if is_queue_removal(event) {
        return handle_queue_removal(tenant, state, event, access).await;
    }
    if !access.is_owner_admin() {
        return Err(restricted(
            "only the owner or an admin can decide a batch or a draft",
        ));
    }
    let command: DecisionCommand = parse(event)?;
    check_version(command.v)?;
    if command.draft_id.is_some() {
        return handle_draft_decision(tenant, state, event, command).await;
    }
    let community = tenant.community();
    let batch_id =
        parse_uuid(command.batch_id.as_deref().unwrap_or(""), "batchId").map_err(invalid)?;
    if command.decision == "send_now" {
        return handle_send_now(tenant, state, event, &command, batch_id).await;
    }
    let approve = match command.decision.as_str() {
        "approve" => true,
        "reject" => false,
        _ => return Err(invalid("decision must be approve, reject or send_now")),
    };
    let batch = state
        .db
        .whatsapp_get_batch(community, batch_id)
        .await
        .map_err(internal)?
        .ok_or_else(|| invalid("no such batch"))?;
    if approve {
        ensure_batch_template(tenant, state, &batch).await?;
    }
    let mut edits = Vec::with_capacity(command.edit_rows.len());
    if !command.edit_rows.is_empty() {
        let template = state
            .db
            .whatsapp_get_template(community, &batch.template_name, &batch.language)
            .await
            .map_err(internal)?
            .ok_or_else(|| invalid("the batch template is no longer approved"))?;
        for edit in &command.edit_rows {
            let body = render_template(&template.body, &edit.params)
                .map_err(|reason| invalid(format!("row {}: {reason}", edit.idx)))?;
            edits.push(RowEdit {
                idx: edit.idx,
                params: serde_json::json!(edit.params),
                body,
            });
        }
    }
    let outcome = state
        .db
        .whatsapp_decide_batch(
            community,
            batch_id,
            &event.pubkey.to_bytes(),
            approve,
            &command.drop_rows,
            &edits,
            Utc::now(),
        )
        .await
        .map_err(internal)?;
    let short = batch_id.simple().to_string()[..8].to_string();
    match outcome {
        BatchDecisionOutcome::NotFound => Err(invalid("no such batch")),
        BatchDecisionOutcome::NotPending => Err(IngestError::Rejected(
            "duplicate: this batch was already decided".into(),
        )),
        BatchDecisionOutcome::UnknownRow(idx) => Err(invalid(format!(
            "row {idx} is not a pending row of this batch"
        ))),
        BatchDecisionOutcome::Approved(ready) => {
            channel::post_notice(
                state,
                tenant,
                "batch_approved",
                &format!(
                    "Batch {short} approved: {ready} message(s) will be spread across 08:00 to 18:00 (Johannesburg) to fit today's daily cap."
                ),
            )
            .await;
            Ok(ok(event, format!("approved: {ready} row(s) ready")))
        }
        BatchDecisionOutcome::Rejected => {
            channel::post_notice(
                state,
                tenant,
                "batch_rejected",
                &format!("Batch {short} was rejected. Nothing was sent."),
            )
            .await;
            Ok(ok(event, "rejected"))
        }
    }
}

/// Whether a 47049 command asks to take waiting messages out of the queue. That one decision
/// only shrinks what will be sent, so it is open to every caller that may prepare a batch. Any
/// other content, readable or not, keeps the owner-or-admin check in front of everything else.
fn is_queue_removal(event: &Event) -> bool {
    serde_json::from_str::<serde_json::Value>(&event.content)
        .ok()
        .and_then(|content| {
            content
                .get("decision")
                .and_then(serde_json::Value::as_str)
                .map(|decision| decision == QUEUE_REMOVAL_DECISION)
        })
        .unwrap_or(false)
}

/// Take approved messages that still wait out of the queue, chosen by the industry or vertical
/// of their lead. Removed messages are never sent and nothing is ever put back, so the owner's
/// agents may do this when the owner asks; approving and sending stay with the owner.
async fn handle_queue_removal(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    event: &Event,
    access: Access,
) -> Result<IngestResult, IngestError> {
    if !access.can_send() {
        return Err(restricted(
            "only the owner, admins, their agents and Outreach members can take messages out of the queue",
        ));
    }
    let community = tenant.community();
    // A revoked WhatsApp entry stops agents here exactly as it stops them preparing batches.
    if !access.is_owner_admin()
        && crate::handlers::company_access::access_revoked(
            state,
            community,
            buzz_core::company_access::AccessCategory::Whatsapp,
        )
        .await
        .map_err(internal)?
    {
        return Err(restricted(
            "WhatsApp access was revoked by the owner; ask the owner to grant it again",
        ));
    }
    let command: QueueRemovalCommand = parse(event)?;
    check_version(command.v)?;
    let batch_id = match command.batch_id.as_deref() {
        Some(raw) => Some(parse_uuid(raw, "batchId").map_err(invalid)?),
        None => None,
    };
    let selection =
        queue::Selection::parse(&command.keep, &command.remove, command.all).map_err(invalid)?;
    let rows = queue::load(state, community, batch_id)
        .await
        .map_err(|error| match error {
            queue::LoadError::TooLarge => invalid(queue::TOO_LARGE),
            queue::LoadError::Internal(reason) => internal(reason),
        })?;
    // GUARD: a name that matches no waiting message refuses the whole command, so a mistyped
    // name in a keep list cannot empty the queue.
    let leaving = queue::plan(&rows, &selection).map_err(|unmatched| {
        invalid(format!(
            "no waiting message is in: {}. Waiting now: {}",
            unmatched.join(", "),
            queue::describe(&rows)
        ))
    })?;
    let reason = if access.is_owner_admin() {
        "removed from the queue by the owner or an admin"
    } else {
        "removed from the queue by the Outreach team"
    };
    let removed = state
        .db
        .whatsapp_remove_queued_rows(community, &leaving, reason)
        .await
        .map_err(internal)?;
    let gone: HashSet<Uuid> = leaving.iter().copied().collect();
    let staying: Vec<queue::LabelledRow> = rows
        .into_iter()
        .filter(|row| !gone.contains(&row.row.message_id))
        .collect();
    if removed > 0 {
        channel::post_notice(
            state,
            tenant,
            "queue_removed",
            &format!(
                "{removed} approved message(s) were taken out of the WhatsApp queue and will not be sent ({reason}). {} stay queued.",
                staying.len()
            ),
        )
        .await;
    }
    Ok(ok(
        event,
        format!(
            "removed {removed} waiting message(s); {} stay queued: {}",
            staying.len(),
            queue::describe(&staying)
        ),
    ))
}

/// Owner or admin releases the waiting rows of an already approved test batch (at most
/// [`SEND_NOW_MAX_ROWS`] rows): they skip the 08:00 to 18:00 window and the pacing gap and go
/// out at the next sender pass. The caller was already checked as owner or admin, which never
/// includes a managed agent. The cap, opt-outs, the quality stop and at-most-once stay.
async fn handle_send_now(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    event: &Event,
    command: &DecisionCommand,
    batch_id: Uuid,
) -> Result<IngestResult, IngestError> {
    if !command.drop_rows.is_empty() || !command.edit_rows.is_empty() {
        return Err(invalid("send_now takes no dropRows or editRows"));
    }
    let outcome = state
        .db
        .whatsapp_send_now_batch(tenant.community(), batch_id, SEND_NOW_MAX_ROWS, Utc::now())
        .await
        .map_err(internal)?;
    let short = batch_id.simple().to_string()[..8].to_string();
    match outcome {
        SendNowOutcome::NotFound => Err(invalid("no such batch")),
        SendNowOutcome::NotApproved => Err(invalid(
            "send_now needs an approved batch; approve it first",
        )),
        SendNowOutcome::TooManyRows(total) => Err(invalid(format!(
            "send_now is for tests of at most {SEND_NOW_MAX_ROWS} rows; this batch has {total}"
        ))),
        SendNowOutcome::NothingWaiting => Err(invalid("no row of this batch is waiting to send")),
        SendNowOutcome::Flagged(rows) => {
            channel::post_notice(
                state,
                tenant,
                "batch_send_now",
                &format!(
                    "Batch {short}: {rows} message(s) go out now, outside the 08:00 to 18:00 window. The daily cap still applies."
                ),
            )
            .await;
            Ok(ok(event, format!("send_now: {rows} row(s) released")))
        }
    }
}

/// Approving a batch sends real messages, so its template must still be approved on Meta.
/// The list is refreshed first (a failure falls back to the last sync); a template that is
/// gone or no longer approved leaves the batch pending and says so, instead of sending blind.
async fn ensure_batch_template(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    batch: &WhatsappBatch,
) -> Result<(), IngestError> {
    if let Err(error) = sync_templates(state, tenant).await {
        tracing::warn!("template refresh before batch approval failed: {error}");
    }
    let template = state
        .db
        .whatsapp_get_template(tenant.community(), &batch.template_name, &batch.language)
        .await
        .map_err(internal)?;
    if template
        .as_ref()
        .is_some_and(|template| template.status.eq_ignore_ascii_case("APPROVED"))
    {
        return Ok(());
    }
    let short = batch.id.simple().to_string()[..8].to_string();
    channel::post_notice(
        state,
        tenant,
        "template_missing",
        &format!(
            "Batch {short} was not approved: template {} ({}) is no longer approved on Meta.",
            batch.template_name, batch.language
        ),
    )
    .await;
    Err(invalid(format!(
        "template_missing: template {} ({}) is no longer approved on Meta; the batch stays pending, reject it and prepare a new one",
        batch.template_name, batch.language
    )))
}

/// Decide one agent draft: approve (optionally with edited text or parameters) or reject.
/// Approval re-checks every send rule, because the world may have changed since the draft.
async fn handle_draft_decision(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    event: &Event,
    command: DecisionCommand,
) -> Result<IngestResult, IngestError> {
    let community = tenant.community();
    let draft_id =
        parse_uuid(command.draft_id.as_deref().unwrap_or(""), "draftId").map_err(invalid)?;
    if command.batch_id.is_some() || !command.drop_rows.is_empty() || !command.edit_rows.is_empty()
    {
        return Err(invalid(
            "a draft decision takes draftId, decision, and optionally text or params",
        ));
    }
    let approve = match command.decision.as_str() {
        "approve" => true,
        "reject" => false,
        _ => return Err(invalid("decision must be approve or reject")),
    };
    let message = state
        .db
        .whatsapp_get_message(community, draft_id)
        .await
        .map_err(internal)?
        .filter(|message| message.direction == "out")
        .ok_or_else(|| invalid("no such draft"))?;
    if message.state != "draft" {
        return Err(IngestError::Rejected(
            "duplicate: this draft was already decided".into(),
        ));
    }

    let mut edit: Option<(String, serde_json::Value)> = None;
    if approve {
        let settings = state
            .db
            .whatsapp_ensure_settings(community)
            .await
            .map_err(internal)?;
        let contact = state
            .db
            .whatsapp_get_contact(community, &message.wa_id)
            .await
            .map_err(internal)?;
        // The draft itself is counted as pending; every other pending message still is.
        let pending = state
            .db
            .whatsapp_count_pending_outbound(community, &message.wa_id)
            .await
            .map_err(internal)?
            .saturating_sub(1);
        let safety = state
            .db
            .whatsapp_send_safety(
                community,
                &message.wa_id,
                contact
                    .as_ref()
                    .and_then(|contact| contact.lead_id.as_deref()),
            )
            .await
            .map_err(internal)?;
        // The company counts as paused when the owner paused everything or no number can send.
        let connections = state
            .db
            .whatsapp_list_connections(community)
            .await
            .map_err(internal)?;
        let pause = company_pause_reason(&settings, &connections);
        let plan = check_send(&SendContext {
            contact: contact.as_ref(),
            send_paused: pause.is_some(),
            pause_reason: pause.as_deref(),
            pending_outbound: pending,
            now: Utc::now(),
            is_owner_admin: true,
            is_template: message.kind == "template",
            safety: safety.as_ref(),
        })
        .map_err(restricted)?;
        if plan.new_chat {
            return Err(restricted(
                "the 24 hour window closed; a new chat needs an approved batch",
            ));
        }
        match message.kind.as_str() {
            "text" => {
                if command.params.is_some() {
                    return Err(invalid("params only edit a template draft"));
                }
                if let Some(text) = command.text.as_deref() {
                    let text = text.trim();
                    if text.is_empty() || text.chars().count() > MAX_TEXT_CHARS {
                        return Err(invalid(format!(
                            "text must be 1 through {MAX_TEXT_CHARS} characters"
                        )));
                    }
                    edit = Some((text.to_string(), message.params.clone()));
                }
            }
            _ => {
                if command.text.is_some() {
                    return Err(invalid("text only edits a text draft"));
                }
                if let Some(params) = command.params.as_ref() {
                    let (Some(name), Some(language)) = (
                        message.template_name.as_deref(),
                        message.template_language.as_deref(),
                    ) else {
                        return Err(invalid("the draft has no template"));
                    };
                    let template = state
                        .db
                        .whatsapp_get_template(community, name, language)
                        .await
                        .map_err(internal)?
                        .ok_or_else(|| invalid("the draft template is no longer approved"))?;
                    let body = render_template(&template.body, params).map_err(invalid)?;
                    edit = Some((body, serde_json::json!(params)));
                }
            }
        }
    }

    let outcome = state
        .db
        .whatsapp_decide_draft(
            community,
            draft_id,
            approve,
            edit.as_ref().map(|(body, params)| (body.as_str(), params)),
        )
        .await
        .map_err(internal)?;
    match outcome {
        DraftDecisionOutcome::NotFound => Err(invalid("no such draft")),
        DraftDecisionOutcome::NotDraft => Err(IngestError::Rejected(
            "duplicate: this draft was already decided".into(),
        )),
        DraftDecisionOutcome::Approved => {
            channel::post_notice(
                state,
                tenant,
                "draft_approved",
                &format!("Draft to {} approved and queued.", e164(&message.wa_id)),
            )
            .await;
            Ok(ok(event, "approved: queued"))
        }
        DraftDecisionOutcome::Rejected => {
            channel::post_notice(
                state,
                tenant,
                "draft_rejected",
                &format!(
                    "Draft to {} rejected. It will not be sent.",
                    e164(&message.wa_id)
                ),
            )
            .await;
            Ok(ok(event, "rejected"))
        }
    }
}

async fn handle_send(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    event: &Event,
    access: Access,
) -> Result<IngestResult, IngestError> {
    if !access.can_send() {
        return Err(restricted(
            "only the owner, admins, their agents and Outreach members can send",
        ));
    }
    let command: SendRequestCommand = parse(event)?;
    check_version(command.v)?;
    let request_id = parse_uuid(&command.request_id, "requestId").map_err(invalid)?;
    let send = SendCommand {
        request_id,
        to: command.to,
        thread_root: command.thread_root,
        text: command.text,
        template: command.template.map(|template| TemplateRef {
            name: template.name,
            language: template.language,
            params: template.params,
        }),
    };
    match enqueue_send(state, tenant, access, &event.pubkey.to_bytes(), &send)
        .await
        .map_err(restricted)?
    {
        Enqueued::Queued(id) => Ok(ok(event, format!("queued: {id}"))),
        Enqueued::Draft(id) => Ok(ok(
            event,
            format!("draft pending approval: {id}. An owner or admin must approve it before it is sent."),
        )),
        Enqueued::Duplicate => Ok(ok(event, "duplicate: this request was already queued")),
    }
}

/// GUARD: only people who may reply on WhatsApp change a contact's stage or name; a plain member
/// is refused with a plain message.
fn require_contact_editor(access: Access) -> Result<(), IngestError> {
    if access.can_send() {
        Ok(())
    } else {
        Err(restricted(
            "only the owner, admins, their agents and Outreach members can change a contact's stage or name",
        ))
    }
}

/// Clean an owner label: collapse whitespace, 1 through 120 characters.
fn clean_label(raw: &str) -> Result<String, IngestError> {
    let label = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if label.is_empty() {
        return Err(invalid("label is empty; send null to clear it"));
    }
    if label.chars().count() > MAX_LABEL_CHARS {
        return Err(invalid(format!(
            "label is longer than {MAX_LABEL_CHARS} characters"
        )));
    }
    Ok(label)
}

/// Set a contact's pipeline stage and/or label. Same access as replying on WhatsApp (owner,
/// admins, their agents such as Scout, Outreach members); a plain member is refused. `queued`,
/// `stopped` and `not_on_whatsapp` are facts and cannot be set. Every change is audited.
/// Marking a call booked also puts a `CallBooked` milestone on the customer record when one
/// exists and the caller may write it.
async fn handle_contact_update(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    event: &Event,
    access: Access,
) -> Result<IngestResult, IngestError> {
    require_contact_editor(access)?;
    let command: ContactUpdateCommand = parse(event)?;
    check_version(command.v)?;
    let community = tenant.community();
    let wa_id =
        normalize_wa_id(&command.wa_id).ok_or_else(|| invalid("waId must be a phone number"))?;
    // A step of the design pipeline is sent on its own: approve, ready, failed, hosted or
    // host failed. Who may do it, and in which state, is checked by the design module.
    if command.design_step_count() > 0 {
        if command.design_step_count() > 1
            || command.design_approve == Some(false)
            || command.stage.is_some()
            || command.label.is_some()
            || command.call_brief.is_some()
            || command.design_brief.is_some()
            || command.retry_media.is_some()
            || command.retry_send.is_some()
            || command.retry_later.is_some()
        {
            return Err(invalid(
                "a design step (designApprove, designReady, designFailed, designHosted or designHostFailed) is sent on its own",
            ));
        }
        let Some(step) = command.design_step() else {
            return Err(invalid("designApprove must be true"));
        };
        let step_name = step.name();
        let message = design::run_command(state, tenant, access, &event.pubkey, &wa_id, step)
            .await
            .map_err(design_error)?;
        design::audit_step(state, tenant, event, &wa_id, step_name)
            .await
            .map_err(design_error)?;
        return Ok(ok(event, message));
    }
    if let Some(retry_later) = command.retry_later.as_ref() {
        if command.stage.is_some()
            || command.label.is_some()
            || command.call_brief.is_some()
            || command.has_design()
            || command.retry_media.is_some()
            || command.retry_send.is_some()
        {
            return Err(invalid("retryLater is sent on its own"));
        }
        if !access.is_owner_admin() {
            return Err(restricted(
                "only the owner or an admin can schedule a WhatsApp retry",
            ));
        }
        if !matches!(retry_later.days, 3 | 7 | 14) {
            return Err(invalid("retryLater days must be 3, 7 or 14"));
        }
        let message_id =
            parse_uuid(&retry_later.message_id, "retryLater.messageId").map_err(invalid)?;
        let message = state
            .db
            .whatsapp_get_message(community, message_id)
            .await
            .map_err(internal)?
            .filter(|message| message.wa_id == wa_id && message.direction == "out")
            .ok_or_else(|| invalid("no such outbound message"))?;
        if message.state != "failed" || !is_contact_engagement_limit(message.error_code.as_deref())
        {
            return Err(invalid(
                "only Meta error 131049 can be retried later; it must still be a failed send",
            ));
        }
        let now = Utc::now();
        let scheduled = state
            .db
            .whatsapp_schedule_contact_retry(
                community,
                &wa_id,
                message_id,
                "131049",
                now + Duration::days(retry_later.days),
                now,
            )
            .await
            .map_err(internal)?;
        return Ok(ok(
            event,
            if scheduled {
                format!(
                    "retry scheduled in {} days; the contact stays paused until then",
                    retry_later.days
                )
            } else {
                "nothing to schedule: this retry was already scheduled or the contact is unavailable"
                    .to_string()
            },
        ));
    }
    if let Some(message_id) = command.retry_send.as_deref() {
        if command.stage.is_some()
            || command.label.is_some()
            || command.call_brief.is_some()
            || command.has_design()
            || command.retry_media.is_some()
            || command.retry_later.is_some()
        {
            return Err(invalid("retrySend is sent on its own"));
        }
        if !access.is_owner_admin() {
            return Err(restricted(
                "only the owner or an admin can retry a failed WhatsApp send",
            ));
        }
        let message_id = parse_uuid(message_id, "retrySend").map_err(invalid)?;
        let message = state
            .db
            .whatsapp_get_message(community, message_id)
            .await
            .map_err(internal)?
            .filter(|message| message.wa_id == wa_id && message.direction == "out")
            .ok_or_else(|| invalid("no such outbound message"))?;
        if message.state != "failed" {
            return Err(invalid(
                "nothing to retry: this message is not a definite failed send",
            ));
        }
        let error_code = message
            .error_code
            .as_deref()
            .ok_or_else(|| invalid("this failed send has no retryable Meta error code"))?;
        return match retry_scope_for_error_code(Some(error_code)) {
            FailureRetryScope::Account(_) => {
                let codes = account_retry_error_codes();
                let retried = state
                    .db
                    .whatsapp_resume_account_health_and_retry(community, &codes, Utc::now())
                    .await
                    .map_err(internal)?;
                Ok(ok(
                    event,
                    format!(
                        "resume requested: {retried} account-level failed message(s) requeued with their original idempotency keys"
                    ),
                ))
            }
            FailureRetryScope::Temporary => {
                let restarted = state
                    .db
                    .whatsapp_retry_failed_message(community, &wa_id, message_id, error_code)
                    .await
                    .map_err(internal)?;
                Ok(ok(
                    event,
                    if restarted {
                        "send requeued with its original idempotency key"
                    } else {
                        "nothing to retry: this message was already retried or the contact is unavailable"
                    },
                ))
            }
            FailureRetryScope::Never => Err(invalid(
                "this Meta refusal is not safe to retry; check the contact or template instead",
            )),
        };
    }
    if let Some(message_id) = command.retry_media.as_deref() {
        if command.stage.is_some()
            || command.label.is_some()
            || command.call_brief.is_some()
            || command.has_design()
            || command.retry_send.is_some()
            || command.retry_later.is_some()
        {
            return Err(invalid("retryMedia is sent on its own"));
        }
        let message_id = parse_uuid(message_id, "retryMedia").map_err(invalid)?;
        let media = state
            .db
            .whatsapp_get_media(community, message_id)
            .await
            .map_err(internal)?
            .filter(|media| media.wa_id == wa_id)
            .ok_or_else(|| invalid("no such media"))?;
        // The sender loop picks the row up on its next pass and downloads it again.
        let restarted = state
            .db
            .whatsapp_media_reset(community, media.message_id, Utc::now())
            .await
            .map_err(internal)?;
        return Ok(ok(
            event,
            if restarted {
                "media download restarted"
            } else {
                "nothing to retry: the file is not waiting for a retry"
            },
        ));
    }
    let stage = command
        .stage
        .as_deref()
        .map(|value| {
            WhatsappStage::parse_manual(value)
                .ok_or_else(|| invalid(format!("stage must be {MANUAL_STAGE_NAMES}")))
        })
        .transpose()?;
    let label = match &command.label {
        None => None,
        Some(None) => Some(None),
        Some(Some(text)) => Some(Some(clean_label(text)?)),
    };
    let brief = command
        .call_brief
        .as_ref()
        .map(clean_call_brief)
        .transpose()?;
    // A move to `approved_for_design` carries the brief of the design and the agent that makes
    // it, stored with the stage in one write. The brief goes with no other stage.
    let design_request = match (&command.design_brief, stage) {
        (Some(raw), Some(WhatsappStage::ApprovedForDesign)) => {
            Some(design::clean_brief(raw).map_err(design_error)?)
        }
        (None, Some(WhatsappStage::ApprovedForDesign)) => {
            return Err(invalid(
                "designBrief is required with stage approved_for_design: say which agent makes the design",
            ));
        }
        (Some(_), _) => {
            return Err(invalid("designBrief goes with stage approved_for_design"));
        }
        (None, _) => None,
    };
    if stage.is_none() && label.is_none() && brief.is_none() {
        return Err(invalid("nothing to change: set stage, label or callBrief"));
    }
    let contact = state
        .db
        .whatsapp_get_contact(community, &wa_id)
        .await
        .map_err(internal)?
        .ok_or_else(|| invalid("no such contact"))?;
    let desk = crate::whatsapp::desk::load(state, community, std::slice::from_ref(&contact))
        .await
        .map_err(internal)?;
    let lead = contact.lead_id.as_deref().and_then(|id| desk.leads.get(id));
    let record = contact
        .lead_id
        .as_deref()
        .and_then(|id| desk.records.get(id));
    let facts = desk.facts.get(&wa_id).cloned().unwrap_or_default();
    let current = derive_stage(&crate::whatsapp::desk::stage_inputs(
        &contact, &facts, lead, record,
    ));
    if stage.is_some() {
        // A fact would hide the new stage, so say so instead of accepting a change that shows nothing.
        if contact.opted_out_at.is_some()
            || matches!(
                current.stage,
                WhatsappStage::Stopped | WhatsappStage::NotOnWhatsapp
            )
        {
            return Err(restricted(
                "this business asked not to be messaged or is not on WhatsApp, so its stage cannot be changed",
            ));
        }
    }
    // GUARD: a call is only ever given to a person who can open Outreach. An agent, a plain
    // member and a stranger are refused before anything is stored.
    let new_assignee = brief.as_ref().and_then(|brief| brief.assignee).flatten();
    let assignee_closer = match new_assignee {
        Some(assignee) => Some(
            find_call_closer(state, community, &assignee)
                .await?
                .ok_or_else(|| {
                    invalid(
                        "callBrief.assignee must be a person who can open Outreach: the owner, an admin or an Outreach member. An agent cannot be given a call",
                    )
                })?,
        ),
        None => None,
    };
    // GUARD: a design is only ever given to an agent that is a member of the Outreach channel.
    // A person, an agent outside the channel and a stranger are refused before anything is
    // stored.
    let designer_profile = match &design_request {
        Some(request) => Some(
            design::require_designer(state, community, &request.designer)
                .await
                .map_err(design_error)?,
        ),
        None => None,
    };
    let now = Utc::now();
    let by = event.pubkey.to_bytes();
    let changed = state
        .db
        .whatsapp_set_contact_desk(
            community,
            &wa_id,
            stage.map(|stage| (stage.as_str(), by.as_slice(), now)),
            label.as_ref().map(|label| label.as_deref()),
            brief.as_ref().map(|brief| CallBriefChange {
                link: brief.link.as_ref().map(|link| link.as_deref()),
                note: brief.note.as_ref().map(|note| note.as_deref()),
                assignee: brief
                    .assignee
                    .as_ref()
                    .map(|assignee| assignee.as_ref().map(|key| key.as_slice())),
                by: by.as_slice(),
                at: now,
            }),
            design_request.as_ref().map(|request| DesignRequest {
                note: request.note.as_deref(),
                links: request.links.as_slice(),
                designer: request.designer.as_slice(),
            }),
        )
        .await
        .map_err(internal)?;
    if !changed {
        return Err(invalid("no such contact"));
    }
    audit_contact_update(
        state,
        tenant,
        event,
        &wa_id,
        stage,
        label.as_ref(),
        brief.as_ref(),
        design_request.as_ref(),
    )
    .await?;

    let mut notes = Vec::new();
    if let Some(stage) = stage {
        notes.push(format!("stage {}", stage.as_str()));
        if stage == WhatsappStage::CallBooked {
            // Only while the record does not show a booked call yet: marking it twice is one call.
            if let Some(party_id) = lead
                .filter(|_| record.is_some_and(|facts| facts.call_booked.is_none()))
                .map(|lead| lead.party_id.hyphenated().to_string())
            {
                match super::company_customers::record_call_booked(
                    tenant,
                    state,
                    event,
                    &event.pubkey,
                    &party_id,
                )
                .await?
                {
                    super::company_customers::CallBookedOutcome::Recorded => {
                        notes.push("call booked added to the customer record".to_owned());
                    }
                    super::company_customers::CallBookedOutcome::NotAllowed => {
                        notes.push(
                            "the customer record was not changed (not allowed for you)".to_owned(),
                        );
                    }
                }
            }
        }
    }
    match &label {
        Some(Some(label)) => notes.push(format!("name \"{label}\"")),
        Some(None) => notes.push("name cleared".to_owned()),
        None => {}
    }
    if let Some(brief) = &brief {
        match &brief.link {
            Some(Some(_)) => notes.push("call link set".to_owned()),
            Some(None) => notes.push("call link cleared".to_owned()),
            None => {}
        }
        match &brief.note {
            Some(Some(_)) => notes.push("call note set".to_owned()),
            Some(None) => notes.push("call note cleared".to_owned()),
            None => {}
        }
        match (&brief.assignee, &assignee_closer) {
            (Some(Some(_)), Some(closer)) => {
                notes.push(format!("call given to {}", closer_name(closer)));
            }
            (Some(None), _) => notes.push("call assignment cleared".to_owned()),
            _ => {}
        }
    }

    // Tell the designer about the new request: a notice that mentions them. The request is
    // already stored, so a failed post is not fatal: it stays unclaimed and the reconciler
    // posts it again when its timer is due.
    if let Some(designer) = &designer_profile {
        notes.push(format!(
            "design given to {}",
            designer
                .display_name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .unwrap_or("an agent")
        ));
        notes.extend(
            design::announce(state, tenant, &wa_id, DesignMentionKind::Design, now)
                .await
                .note("the designer"),
        );
    }

    // Tell the person who now has the call. Two moments count: the call was given to someone
    // new, or the lead became ready to call while a person already had it. Nobody is told
    // about their own change.
    let final_stage = stage.unwrap_or(current.stage);
    let became_ready =
        stage == Some(WhatsappStage::ReadyToCall) && current.stage != WhatsappStage::ReadyToCall;
    let final_assignee: Option<Vec<u8>> =
        brief.as_ref().and_then(|brief| brief.assignee).map_or_else(
            || facts.call_assignee.clone(),
            |change| change.map(|key| key.to_vec()),
        );
    if let Some(assignee) = final_assignee.as_deref() {
        let newly_given = facts.call_assignee.as_deref() != Some(assignee);
        if assignee != by.as_slice() && (newly_given || became_ready) {
            let final_link = brief
                .as_ref()
                .and_then(|brief| brief.link.clone())
                .unwrap_or_else(|| facts.call_brief_link.clone());
            let final_note = brief
                .as_ref()
                .and_then(|brief| brief.note.clone())
                .unwrap_or_else(|| facts.call_brief_note.clone());
            let business = match &label {
                Some(Some(label)) => label.clone(),
                _ => facts
                    .label
                    .clone()
                    .filter(|label| !label.trim().is_empty())
                    .or_else(|| lead.map(|lead| lead.business_name.clone()))
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| contact_label(&contact.display_name, &contact.wa_id)),
            };
            let giver = state
                .db
                .get_user(community, by.as_slice())
                .await
                .ok()
                .flatten()
                .and_then(|profile| profile.display_name)
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty());
            let text = call_assignment_text(&CallAssignment {
                ready: final_stage == WhatsappStage::ReadyToCall,
                business: &business,
                phone: &e164(&contact.wa_id),
                giver: giver.as_deref(),
                link: final_link.as_deref(),
                note: final_note.as_deref(),
            });
            let told =
                channel::post_call_assignment(state, tenant, &hex::encode(assignee), &wa_id, &text)
                    .await;
            notes.push(
                if told {
                    "they were told in Outreach"
                } else {
                    "the notice to them could not be posted, so tell them yourself"
                }
                .to_owned(),
            );
        }
    }
    Ok(ok(event, notes.join(", ")))
}

/// A validated change to a contact's call brief.
#[derive(Debug, PartialEq, Eq)]
struct CallBriefUpdate {
    link: Option<Option<String>>,
    note: Option<Option<String>>,
    assignee: Option<Option<[u8; 32]>>,
}

/// Check every field of a call-brief change. Nothing is stored when one of them is refused.
fn clean_call_brief(command: &CallBriefCommand) -> Result<CallBriefUpdate, IngestError> {
    let link = match &command.link {
        None => None,
        Some(None) => Some(None),
        Some(Some(raw)) => Some(Some(clean_call_link(raw)?)),
    };
    let note = match &command.note {
        None => None,
        Some(None) => Some(None),
        Some(Some(raw)) => Some(Some(clean_call_note(raw)?)),
    };
    let assignee = match &command.assignee {
        None => None,
        Some(None) => Some(None),
        Some(Some(raw)) => Some(Some(parse_call_assignee(raw)?)),
    };
    if link.is_none() && note.is_none() && assignee.is_none() {
        return Err(invalid("callBrief is empty: set link, note or assignee"));
    }
    Ok(CallBriefUpdate {
        link,
        note,
        assignee,
    })
}

/// Clean a call-brief link: a full `http` or `https` address with a host and no spaces.
fn clean_call_link(raw: &str) -> Result<String, IngestError> {
    let link = raw.trim();
    if link.is_empty() {
        return Err(invalid("callBrief.link is empty; send null to clear it"));
    }
    if link.chars().count() > MAX_CALL_LINK_CHARS {
        return Err(invalid(format!(
            "callBrief.link is longer than {MAX_CALL_LINK_CHARS} characters"
        )));
    }
    let web_address =
        "callBrief.link must be a full web address that starts with http:// or https://";
    if link
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(invalid(web_address));
    }
    let parsed = url::Url::parse(link).map_err(|_| invalid(web_address))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none_or(str::is_empty) {
        return Err(invalid(web_address));
    }
    Ok(link.to_owned())
}

/// Clean a call-brief note. Line breaks stay; any other control character is refused.
fn clean_call_note(raw: &str) -> Result<String, IngestError> {
    let unified = raw.replace("\r\n", "\n");
    let note = unified.trim();
    if note.is_empty() {
        return Err(invalid("callBrief.note is empty; send null to clear it"));
    }
    if note.chars().count() > MAX_CALL_NOTE_CHARS {
        return Err(invalid(format!(
            "callBrief.note is longer than {MAX_CALL_NOTE_CHARS} characters"
        )));
    }
    if note
        .chars()
        .any(|character| character.is_control() && character != '\n' && character != '\t')
    {
        return Err(invalid(
            "callBrief.note has characters that cannot be shown",
        ));
    }
    Ok(note.to_owned())
}

/// Read a call assignee: a 64 character hex pubkey.
fn parse_call_assignee(raw: &str) -> Result<[u8; 32], IngestError> {
    let refusal = "callBrief.assignee must be a 64 character hex pubkey";
    let bytes = hex::decode(raw.trim()).map_err(|_| invalid(refusal))?;
    <[u8; 32]>::try_from(bytes.as_slice()).map_err(|_| invalid(refusal))
}

/// The person `assignee` is when a call may be given to them, else `None`.
async fn find_call_closer(
    state: &Arc<AppState>,
    community: buzz_core::tenant::CommunityId,
    assignee: &[u8; 32],
) -> Result<Option<CallCloser>, IngestError> {
    let settings = state
        .db
        .whatsapp_ensure_settings(community)
        .await
        .map_err(internal)?;
    let wanted = hex::encode(assignee);
    Ok(state
        .db
        .whatsapp_list_call_closers(community, settings.outreach_channel_id, MAX_CALL_CLOSERS)
        .await
        .map_err(internal)?
        .into_iter()
        .find(|closer| closer.pubkey == wanted))
}

/// What to call a person in a note: their profile name, or a plain word when they have none.
fn closer_name(closer: &CallCloser) -> String {
    closer
        .display_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("a teammate")
        .to_owned()
}

/// What the Outreach notice to the person who got a call says.
struct CallAssignment<'a> {
    /// The lead is in `ready_to_call`.
    ready: bool,
    business: &'a str,
    phone: &'a str,
    /// Profile name of who gave the call, when they have one.
    giver: Option<&'a str>,
    link: Option<&'a str>,
    note: Option<&'a str>,
}

/// The text of the notice: what, who gave it, then the link and the note when there are any.
fn call_assignment_text(assignment: &CallAssignment<'_>) -> String {
    let headline = if assignment.ready {
        "Ready to call"
    } else {
        "Lead given to you"
    };
    // A lead with no name yet is known by its number alone: do not print it twice.
    let mut text = if assignment.business == assignment.phone {
        format!("{headline}: {}.", assignment.phone)
    } else {
        format!(
            "{headline}: {} ({}).",
            assignment.business, assignment.phone
        )
    };
    text.push_str(&match assignment.giver {
        Some(giver) => format!(" {giver} gave you this call."),
        None => " This call was given to you.".to_owned(),
    });
    if let Some(link) = assignment.link {
        text.push_str(&format!("\nLink: {link}"));
    }
    if let Some(note) = assignment.note {
        text.push_str(&format!("\nBrief: {note}"));
    }
    text
}

fn clean_safety_reason(raw: &str) -> Result<String, IngestError> {
    let reason = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if reason.is_empty() {
        return Err(invalid("reason is required"));
    }
    if reason.chars().count() > MAX_SAFETY_REASON_CHARS {
        return Err(invalid(format!(
            "reason is longer than {MAX_SAFETY_REASON_CHARS} characters"
        )));
    }
    Ok(reason)
}

/// Add or undo a durable opt-out or never-contact decision. The event is owner-only because a
/// mistaken release is more harmful than an extra hold, and every effective change is audited.
async fn handle_safety_action(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    event: &Event,
    access: Access,
) -> Result<IngestResult, IngestError> {
    if !access.is_owner_admin() {
        return Err(restricted(
            "only the owner or an admin can change WhatsApp safety entries",
        ));
    }
    let command: SafetyActionCommand = parse(event)?;
    check_version(command.v)?;
    let wa_id =
        normalize_wa_id(&command.wa_id).ok_or_else(|| invalid("waId must be a phone number"))?;
    let community = tenant.community();
    let actor = event.pubkey.to_bytes();
    let (changed, object_action, message) = match command.action.as_str() {
        "never_contact_add" => {
            let reason = clean_safety_reason(command.reason.as_deref().unwrap_or(""))?;
            let changed = state
                .db
                .whatsapp_add_never_contact(community, &wa_id, &reason, &actor)
                .await
                .map_err(internal)?;
            (
                changed,
                "never_contact_add",
                if changed {
                    format!("never-contact entry added for {}", e164(&wa_id))
                } else {
                    "duplicate: this never-contact entry is already active".to_string()
                },
            )
        }
        "never_contact_undo" => {
            if command.reason.is_some() {
                return Err(invalid("never_contact_undo takes no reason"));
            }
            let changed = state
                .db
                .whatsapp_undo_suppression(community, &wa_id, "never_contact", &actor, Utc::now())
                .await
                .map_err(internal)?;
            (
                changed,
                "never_contact_undo",
                if changed {
                    format!("never-contact entry undone for {}", e164(&wa_id))
                } else {
                    "duplicate: no active never-contact entry for this number".to_string()
                },
            )
        }
        "opt_out_undo" => {
            if command.reason.is_some() {
                return Err(invalid("opt_out_undo takes no reason"));
            }
            let changed = state
                .db
                .whatsapp_undo_suppression(community, &wa_id, "opt_out", &actor, Utc::now())
                .await
                .map_err(internal)?;
            (
                changed,
                "opt_out_undo",
                if changed {
                    format!("opt-out undone for {}", e164(&wa_id))
                } else {
                    "duplicate: no active opt-out for this number".to_string()
                },
            )
        }
        _ => {
            return Err(invalid(
                "action must be never_contact_add, never_contact_undo or opt_out_undo",
            ));
        }
    };
    if changed {
        audit_outreach_safety(state, tenant, event, &wa_id, object_action).await?;
        channel::post_notice(state, tenant, "outreach_safety", &message).await;
    }
    Ok(ok(event, message))
}

/// Check, mark delivered, or explicitly resend an unknown outcome. No action in this handler
/// calls Meta to guess a status; only its durable webhook-known state is shown to the owner.
async fn handle_unknown_send_recovery(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    event: &Event,
    access: Access,
) -> Result<IngestResult, IngestError> {
    if !access.is_owner_admin() {
        return Err(restricted(
            "only the owner or an admin can resolve an unknown WhatsApp send",
        ));
    }
    let command: UnknownSendRecoveryCommand = parse(event)?;
    check_version(command.v)?;
    let message_id = parse_uuid(&command.message_id, "messageId").map_err(invalid)?;
    let community = tenant.community();
    let actor = event.pubkey.to_bytes();
    match command.action.as_str() {
        "check_status" => {
            if command.confirm {
                return Err(invalid("check_status does not take confirm"));
            }
            let message = state
                .db
                .whatsapp_check_unknown_send(community, message_id, &actor, Utc::now())
                .await
                .map_err(internal)?
                .ok_or_else(|| invalid("this message is not an unresolved unknown send outcome"))?;
            audit_unknown_send_recovery(state, tenant, event, message_id, "check_status").await?;
            Ok(ok(
                event,
                format!(
                    "relay record is still unconfirmed for {}; check the provider or phone before marking delivered or resending",
                    e164(&message.wa_id)
                ),
            ))
        }
        "mark_delivered" => {
            if !command.confirm {
                return Err(invalid("mark_delivered requires confirm: true"));
            }
            let changed = state
                .db
                .whatsapp_mark_unknown_send_delivered(community, message_id, &actor, Utc::now())
                .await
                .map_err(internal)?;
            if !changed {
                return Err(IngestError::Rejected(
                    "duplicate: this unknown send was already resolved".into(),
                ));
            }
            audit_unknown_send_recovery(state, tenant, event, message_id, "mark_delivered").await?;
            channel::post_notice(
                state,
                tenant,
                "unknown_send_recovery",
                "Owner marked an unknown send as delivered after confirmation.",
            )
            .await;
            Ok(ok(event, "unknown send marked delivered"))
        }
        "resend" => {
            if !command.confirm {
                return Err(invalid("resend requires confirm: true"));
            }
            let message = state
                .db
                .whatsapp_get_message(community, message_id)
                .await
                .map_err(internal)?
                .filter(|message| message.direction == "out" && message.state == "unconfirmed")
                .ok_or_else(|| invalid("this message is not an unresolved unknown send outcome"))?;
            let contact = state
                .db
                .whatsapp_get_contact(community, &message.wa_id)
                .await
                .map_err(internal)?;
            if let Some(safety) = state
                .db
                .whatsapp_send_safety(
                    community,
                    &message.wa_id,
                    contact
                        .as_ref()
                        .and_then(|contact| contact.lead_id.as_deref()),
                )
                .await
                .map_err(internal)?
            {
                return Err(restricted(safety_refusal(&safety)));
            }
            let replacement = state
                .db
                .whatsapp_create_unknown_send_replacement(community, message_id, &actor, Utc::now())
                .await
                .map_err(internal)?
                .ok_or_else(|| {
                    IngestError::Rejected(
                        "duplicate: this unknown send was already resolved".into(),
                    )
                })?;
            let replacement = match replacement {
                UnknownSendReplacement::Created(replacement) => replacement,
                UnknownSendReplacement::Existing(_) => {
                    return Err(IngestError::Rejected(
                        "duplicate: this unknown send already has a replacement".into(),
                    ));
                }
            };
            audit_unknown_send_recovery(state, tenant, event, message_id, "resend").await?;
            channel::post_notice(
                state,
                tenant,
                "unknown_send_recovery",
                "Owner confirmed a new replacement for an unknown send. The original remains unconfirmed.",
            )
            .await;
            Ok(ok(
                event,
                format!("replacement queued as new message {replacement}"),
            ))
        }
        _ => Err(invalid(
            "action must be check_status, mark_delivered or resend",
        )),
    }
}

/// Append the change to the tamper-evident audit log. A failure is returned, not logged away:
/// the command is safe to retry because setting the same stage or label twice changes nothing.
#[allow(clippy::too_many_arguments)]
async fn audit_contact_update(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    event: &Event,
    wa_id: &str,
    stage: Option<WhatsappStage>,
    label: Option<&Option<String>>,
    brief: Option<&CallBriefUpdate>,
    design_request: Option<&design::CleanBrief>,
) -> Result<(), IngestError> {
    let Some(audit) = state.audit.as_ref() else {
        return Ok(());
    };
    audit
        .log(buzz_audit::NewAuditEntry {
            community_id: tenant.community(),
            action: buzz_audit::AuditAction::WhatsappContactUpdated,
            actor_pubkey: Some(event.pubkey.to_bytes().to_vec()),
            object_id: Some(wa_id.to_owned()),
            detail: serde_json::json!({
                "command_event_id": event.id.to_hex(),
                "stage": stage.map(WhatsappStage::as_str),
                "label_set": label.map(|label| label.is_some()),
                "call_brief": brief.map(|brief| serde_json::json!({
                    "link_set": brief.link.as_ref().map(Option::is_some),
                    "note_set": brief.note.as_ref().map(Option::is_some),
                    "assignee": brief
                        .assignee
                        .as_ref()
                        .map(|assignee| assignee.as_ref().map(hex::encode)),
                })),
                "design_request": design_request.map(|request| serde_json::json!({
                    "designer": hex::encode(request.designer),
                    "note_set": request.note.is_some(),
                    "links": request.links.len(),
                })),
            }),
        })
        .await
        .map_err(|error| internal(format!("audit log: {error}")))?;
    Ok(())
}

/// Append an owner-controlled suppression or undo to the tamper-evident audit log.
async fn audit_outreach_safety(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    event: &Event,
    wa_id: &str,
    action: &str,
) -> Result<(), IngestError> {
    let Some(audit) = state.audit.as_ref() else {
        return Ok(());
    };
    audit
        .log(buzz_audit::NewAuditEntry {
            community_id: tenant.community(),
            action: buzz_audit::AuditAction::WhatsappOutreachSafetyChanged,
            actor_pubkey: Some(event.pubkey.to_bytes().to_vec()),
            object_id: Some(wa_id.to_owned()),
            detail: serde_json::json!({
                "command_event_id": event.id.to_hex(),
                "action": action,
            }),
        })
        .await
        .map_err(|error| internal(format!("audit log: {error}")))?;
    Ok(())
}

/// Append each unknown-send recovery action to the tamper-evident audit log.
async fn audit_unknown_send_recovery(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    event: &Event,
    message_id: Uuid,
    action: &str,
) -> Result<(), IngestError> {
    let Some(audit) = state.audit.as_ref() else {
        return Ok(());
    };
    audit
        .log(buzz_audit::NewAuditEntry {
            community_id: tenant.community(),
            action: buzz_audit::AuditAction::WhatsappUnknownSendRecovery,
            actor_pubkey: Some(event.pubkey.to_bytes().to_vec()),
            object_id: Some(message_id.to_string()),
            detail: serde_json::json!({
                "command_event_id": event.id.to_hex(),
                "action": action,
            }),
        })
        .await
        .map_err(|error| internal(format!("audit log: {error}")))?;
    Ok(())
}

/// Append a tamper-evident record for an owner-controlled account-wide sending change.
async fn audit_sending_pause(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    event: &Event,
    paused: bool,
    number: Option<Uuid>,
) -> Result<(), IngestError> {
    let Some(audit) = state.audit.as_ref() else {
        return Ok(());
    };
    audit
        .log(buzz_audit::NewAuditEntry {
            community_id: tenant.community(),
            action: buzz_audit::AuditAction::WhatsappSendingPauseChanged,
            actor_pubkey: Some(event.pubkey.to_bytes().to_vec()),
            object_id: Some(match number {
                Some(connection_id) => format!("whatsapp-number:{connection_id}"),
                None => "whatsapp-sending".to_string(),
            }),
            detail: serde_json::json!({
                "command_event_id": event.id.to_hex(),
                "paused": paused,
                "reason": if paused { Some(OWNER_PAUSE_REASON) } else { None::<&str> },
            }),
        })
        .await
        .map_err(|error| internal(format!("audit log: {error}")))?;
    Ok(())
}

async fn handle_settings(
    tenant: &TenantContext,
    state: &Arc<AppState>,
    event: &Event,
    access: Access,
) -> Result<IngestResult, IngestError> {
    let command: SettingsCommand = parse(event)?;
    check_version(command.v)?;
    if command.resume_and_retry
        && (command.daily_new_chat_cap.is_some()
            || command.sync_templates.is_some()
            || command.template_title.is_some()
            || command.sending_paused.is_some()
            || command.number_pause.is_some()
            || command.number_cap.is_some())
    {
        return Err(invalid("resumeAndRetry is sent on its own"));
    }
    if command.sending_paused.is_some()
        && (command.daily_new_chat_cap.is_some()
            || command.sync_templates.is_some()
            || command.template_title.is_some()
            || command.number_pause.is_some()
            || command.number_cap.is_some())
    {
        return Err(invalid("sendingPaused is sent on its own"));
    }
    if command.number_pause.is_some()
        && (command.daily_new_chat_cap.is_some()
            || command.sync_templates.is_some()
            || command.template_title.is_some()
            || command.number_cap.is_some())
    {
        return Err(invalid("numberPause is sent on its own"));
    }
    if command.number_cap.is_some()
        && (command.daily_new_chat_cap.is_some()
            || command.sync_templates.is_some()
            || command.template_title.is_some())
    {
        return Err(invalid("numberCap is sent on its own"));
    }
    let community = tenant.community();
    let proposing_only = command.daily_new_chat_cap.is_none()
        && command.sync_templates != Some(true)
        && command.template_title.as_ref().is_some_and(|t| t.propose)
        && !command.resume_and_retry
        && command.number_pause.is_none()
        && command.number_cap.is_none()
        && command.sending_paused.is_none();
    // GUARD: only the owner or an admin changes settings or renames; any member who can send
    // may only PROPOSE a template title.
    if proposing_only {
        if !access.can_send() {
            return Err(restricted(
                "only the owner, admins, their agents and Outreach members can propose a title",
            ));
        }
    } else if !access.is_owner_admin() {
        return Err(restricted(
            "only the owner or an admin can change WhatsApp settings",
        ));
    }
    if command.is_empty() {
        return Err(invalid(
            "nothing to change: set sendingPaused, numberPause, numberCap, dailyNewChatCap, syncTemplates, templateTitle or resumeAndRetry",
        ));
    }
    let mut changes = Vec::new();
    if let Some(paused) = command.sending_paused {
        state
            .db
            .whatsapp_set_owner_send_paused(community, paused, &event.pubkey.to_bytes(), Utc::now())
            .await
            .map_err(internal)?;
        audit_sending_pause(state, tenant, event, paused, None).await?;
        changes.push(if paused {
            "sending paused by owner".to_string()
        } else {
            "owner sending pause cleared".to_string()
        });
    }
    if let Some(pause) = command.number_pause.as_ref() {
        let connection_id =
            parse_uuid(&pause.connection_id, "numberPause.connectionId").map_err(invalid)?;
        let changed = state
            .db
            .whatsapp_set_number_owner_paused(
                community,
                connection_id,
                pause.paused,
                &event.pubkey.to_bytes(),
                Utc::now(),
            )
            .await
            .map_err(internal)?;
        if !changed {
            return Err(invalid("no such number"));
        }
        audit_sending_pause(state, tenant, event, pause.paused, Some(connection_id)).await?;
        changes.push(if pause.paused {
            "number paused by owner".to_string()
        } else {
            "number resumed by owner".to_string()
        });
    }
    if let Some(change) = command.number_cap.as_ref() {
        let connection_id =
            parse_uuid(&change.connection_id, "numberCap.connectionId").map_err(invalid)?;
        let cap = change.daily_new_chat_cap;
        if !(0..=MAX_DAILY_NEW_CHAT_CAP).contains(&cap) {
            return Err(invalid(format!(
                "numberCap.dailyNewChatCap must be 0 through {MAX_DAILY_NEW_CHAT_CAP}"
            )));
        }
        let number = state
            .db
            .whatsapp_get_connection_by_id(community, connection_id)
            .await
            .map_err(internal)?
            .ok_or_else(|| invalid("no such number"))?;
        state
            .db
            .whatsapp_set_number_daily_cap(community, connection_id, cap)
            .await
            .map_err(internal)?;
        channel::post_notice(
            state,
            tenant,
            "cap_changed",
            &format!(
                "Daily cap on new chats for {} is now {cap}.",
                number
                    .display_phone_number
                    .as_deref()
                    .unwrap_or("a WhatsApp number")
            ),
        )
        .await;
        changes.push(format!("number cap {cap}"));
    }
    if let Some(cap) = command.daily_new_chat_cap {
        if !(0..=MAX_DAILY_NEW_CHAT_CAP).contains(&cap) {
            return Err(invalid(format!(
                "dailyNewChatCap must be 0 through {MAX_DAILY_NEW_CHAT_CAP}"
            )));
        }
        state
            .db
            .whatsapp_set_daily_cap(community, cap)
            .await
            .map_err(internal)?;
        channel::post_notice(
            state,
            tenant,
            "cap_changed",
            &format!("Daily cap on new chats is now {cap} for every number."),
        )
        .await;
        changes.push(format!("cap {cap}"));
    }
    if command.sync_templates == Some(true) {
        let count = sync_templates(state, tenant).await.map_err(restricted)?;
        changes.push(format!("{count} template(s) synced"));
    }
    if let Some(rename) = command.template_title.as_ref() {
        let title = clean_title(&rename.title).ok_or_else(|| invalid("title is empty"))?;
        let template = state
            .db
            .whatsapp_find_template(community, rename.template.trim(), rename.language.trim())
            .await
            .map_err(internal)?
            .ok_or_else(|| invalid("no such template (use its title or Meta name)"))?;
        if rename.propose {
            state
                .db
                .whatsapp_propose_template_title(
                    community,
                    &template.name,
                    &template.language,
                    &title,
                    &event.pubkey.to_bytes(),
                )
                .await
                .map_err(internal)?;
            channel::post_notice(
                state,
                tenant,
                "template_title_proposed",
                &format!(
                    "Proposed title for \"{}\": \"{title}\". The owner or an admin can accept it.",
                    template.title
                ),
            )
            .await;
            changes.push(format!("proposed title \"{title}\""));
        } else {
            state
                .db
                .whatsapp_set_template_title(community, &template.name, &template.language, &title)
                .await
                .map_err(internal)?;
            changes.push(format!("title \"{title}\""));
        }
    }
    if command.resume_and_retry {
        let codes = account_retry_error_codes();
        let retried = state
            .db
            .whatsapp_resume_account_health_and_retry(community, &codes, Utc::now())
            .await
            .map_err(internal)?;
        changes.push(if retried == 0 {
            "nothing to retry: no eligible account-level failed messages".to_string()
        } else {
            format!(
                "resume requested: {retried} failed message(s) requeued with their original idempotency keys"
            )
        });
    }
    Ok(ok(event, changes.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use buzz_db::whatsapp::WhatsappContact;
    use chrono::TimeZone;

    fn refusal<T: std::fmt::Debug>(result: Result<T, IngestError>) -> String {
        match result {
            Err(IngestError::Rejected(reason)) => reason,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    #[test]
    fn a_call_link_is_a_full_web_address_and_nothing_else() {
        // GUARD: the link is shown as a clickable address on the desk and in a notice, so
        // only `http` and `https` with a host pass. `javascript:` and bare words do not.
        assert_eq!(
            clean_call_link("  https://preview.example/acme?v=2 ").expect("link"),
            "https://preview.example/acme?v=2"
        );
        assert!(clean_call_link("http://localhost:3000/demo").is_ok());
        for bad in [
            "preview.example/acme",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "mailto:someone@example.com",
            "https://",
            "https://preview.example/a b",
            "https://preview.example/a\nb",
        ] {
            let reason = refusal(clean_call_link(bad));
            assert!(reason.contains("full web address"), "{bad}: {reason}");
        }
        assert!(refusal(clean_call_link("   ")).contains("link is empty"));
        let long = format!(
            "https://preview.example/{}",
            "a".repeat(MAX_CALL_LINK_CHARS)
        );
        assert!(refusal(clean_call_link(&long)).contains("longer than 2000"));
    }

    #[test]
    fn a_call_note_keeps_its_lines_and_has_a_length() {
        assert_eq!(
            clean_call_note("  Preview ready.\r\nWants the booking page.  ").expect("note"),
            "Preview ready.\nWants the booking page."
        );
        assert!(refusal(clean_call_note(" \n ")).contains("note is empty"));
        assert!(clean_call_note(&"x".repeat(MAX_CALL_NOTE_CHARS)).is_ok());
        assert!(
            refusal(clean_call_note(&"x".repeat(MAX_CALL_NOTE_CHARS + 1)))
                .contains("longer than 2000")
        );
        assert!(refusal(clean_call_note("bad\u{0}byte")).contains("cannot be shown"));
    }

    #[test]
    fn a_call_brief_change_reads_absent_null_and_value_apart() {
        let parse = |content: serde_json::Value| {
            serde_json::from_value::<ContactUpdateCommand>(content).expect("command parses")
        };
        // Absent: the brief is not touched at all.
        let plain = parse(serde_json::json!({"v": 1, "waId": "27821234567", "stage": "client"}));
        assert!(plain.call_brief.is_none());

        let key = "ab".repeat(32);
        let command = parse(serde_json::json!({
            "v": 1,
            "waId": "27821234567",
            "callBrief": {"link": null, "assignee": key}
        }));
        let update = clean_call_brief(command.call_brief.as_ref().expect("brief")).expect("clean");
        assert_eq!(
            update,
            CallBriefUpdate {
                link: Some(None),
                note: None,
                assignee: Some(Some([0xab; 32])),
            }
        );

        let empty = parse(serde_json::json!({"v": 1, "waId": "27821234567", "callBrief": {}}));
        assert!(
            refusal(clean_call_brief(empty.call_brief.as_ref().expect("brief")))
                .contains("callBrief is empty")
        );
        let short = "ab".repeat(31);
        let long = "ab".repeat(33);
        for bad in ["abc", "zz", short.as_str(), long.as_str()] {
            assert!(
                refusal(parse_call_assignee(bad)).contains("64 character hex pubkey"),
                "{bad}"
            );
        }
    }

    #[test]
    fn the_call_notice_says_what_who_and_carries_the_brief() {
        let full = call_assignment_text(&CallAssignment {
            ready: true,
            business: "Acme Furniture",
            phone: "+27821234567",
            giver: Some("Basheer"),
            link: Some("https://preview.example/acme"),
            note: Some("Wants the booking page first."),
        });
        assert_eq!(
            full,
            "Ready to call: Acme Furniture (+27821234567). Basheer gave you this call.\n\
             Link: https://preview.example/acme\n\
             Brief: Wants the booking page first."
        );
        // No name for the lead or the giver, nothing attached, and not ready yet.
        let bare = call_assignment_text(&CallAssignment {
            ready: false,
            business: "+27821234567",
            phone: "+27821234567",
            giver: None,
            link: None,
            note: None,
        });
        assert_eq!(
            bare,
            "Lead given to you: +27821234567. This call was given to you."
        );
    }

    fn contact() -> WhatsappContact {
        WhatsappContact {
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
            created_at: Utc
                .with_ymd_and_hms(2026, 10, 1, 8, 0, 0)
                .single()
                .expect("time"),
            connection_id: None,
        }
    }

    #[test]
    fn rows_to_blocked_contacts_are_refused_with_a_reason() {
        assert_eq!(row_refusal(None), None);
        assert_eq!(row_refusal(Some(&contact())), None);
        let mut opted = contact();
        opted.opted_out_at = Some(
            Utc.with_ymd_and_hms(2026, 10, 20, 8, 0, 0)
                .single()
                .expect("time"),
        );
        assert_eq!(
            row_refusal(Some(&opted)).as_deref(),
            Some("contact opted out on 2026-10-20")
        );
        let mut paused = contact();
        paused.paused_at = Some(Utc::now());
        assert!(row_refusal(Some(&paused))
            .expect("refusal")
            .starts_with("contact is paused"));
        let mut waiting = contact();
        waiting.outbound_since_inbound = 1;
        assert_eq!(
            row_refusal(Some(&waiting)).as_deref(),
            Some("already messaged with no reply yet")
        );
    }

    #[test]
    fn only_people_who_may_reply_can_edit_a_contact() {
        // GUARD: `require_contact_editor`. A plain member is refused with a plain message.
        assert!(require_contact_editor(Access::OwnerAdmin).is_ok());
        assert!(require_contact_editor(Access::Outreach).is_ok());
        let IngestError::Rejected(reason) =
            require_contact_editor(Access::Member).expect_err("a plain member is refused")
        else {
            panic!("a refusal is a rejection");
        };
        assert!(
            reason.contains("only the owner, admins, their agents and Outreach members"),
            "{reason}"
        );
    }

    #[test]
    fn contact_update_commands_parse_absent_and_null_labels_apart() {
        let both: ContactUpdateCommand =
            serde_json::from_str(r#"{"v":1,"waId":"27821234567","stage":"client","label":"X"}"#)
                .expect("both");
        assert_eq!(both.label, Some(Some("X".to_string())));
        let clear: ContactUpdateCommand =
            serde_json::from_str(r#"{"v":1,"waId":"27821234567","label":null}"#).expect("clear");
        assert_eq!(clear.label, Some(None));
        let absent: ContactUpdateCommand =
            serde_json::from_str(r#"{"v":1,"waId":"27821234567","stage":"client"}"#)
                .expect("absent");
        assert_eq!(absent.label, None);
        assert!(clean_label("   ").is_err());
        assert_eq!(clean_label("  Plane   Tree ").expect("clean"), "Plane Tree");
        assert!(clean_label(&"x".repeat(121)).is_err());
    }

    #[test]
    fn material_links_must_be_http_urls() {
        assert!(valid_link("https://horizon.example/brochure.pdf"));
        assert!(valid_link("http://example.com/a"));
        assert!(!valid_link("javascript:alert(1)"));
        assert!(!valid_link("ftp://example.com/a"));
        assert!(!valid_link("not a url"));
        assert!(!valid_link(&format!(
            "https://example.com/{}",
            "a".repeat(3000)
        )));
    }

    #[test]
    fn commands_parse_the_documented_shapes() {
        let batch: BatchCommand = serde_json::from_str(
            r#"{"v":1,"batchId":"6f1f4f7a-3c3a-4e0e-9b55-0b6c3f6f9a11","template":"intro","rows":[{"to":"+27821234567","leadId":"x","params":["Thabo"]}]}"#,
        )
        .expect("batch");
        assert_eq!(batch.language, "en");
        assert_eq!(batch.rows[0].params, vec!["Thabo".to_string()]);
        let decision: DecisionCommand = serde_json::from_str(
            r#"{"v":1,"batchId":"6f1f4f7a-3c3a-4e0e-9b55-0b6c3f6f9a11","decision":"approve","dropRows":[3],"editRows":[{"idx":2,"params":["N"]}]}"#,
        )
        .expect("decision");
        assert_eq!(decision.drop_rows, vec![3]);
        assert_eq!(decision.edit_rows[0].idx, 2);
        let send: SendRequestCommand = serde_json::from_str(
            r#"{"v":1,"requestId":"6f1f4f7a-3c3a-4e0e-9b55-0b6c3f6f9a11","threadRoot":"ab","text":"hi"}"#,
        )
        .expect("send");
        assert_eq!(send.thread_root.as_deref(), Some("ab"));
        let settings: SettingsCommand =
            serde_json::from_str(r#"{"v":1,"dailyNewChatCap":45}"#).expect("settings");
        assert_eq!(settings.daily_new_chat_cap, Some(45));
        assert_eq!(e164("27821234567"), "+27821234567");
    }

    #[test]
    fn safety_and_unknown_send_commands_require_the_documented_shape() {
        let safety: SafetyActionCommand = serde_json::from_str(
            r#"{"v":1,"action":"never_contact_add","waId":"27821234567","reason":"owner request"}"#,
        )
        .expect("safety command");
        assert_eq!(safety.action, "never_contact_add");
        assert_eq!(safety.reason.as_deref(), Some("owner request"));
        assert_eq!(
            clean_safety_reason("  keep   this  number  private ").expect("reason"),
            "keep this number private"
        );
        assert!(clean_safety_reason("   ").is_err());
        assert!(clean_safety_reason(&"x".repeat(MAX_SAFETY_REASON_CHARS + 1)).is_err());

        let recovery: UnknownSendRecoveryCommand = serde_json::from_str(&format!(
            r#"{{"v":1,"action":"resend","messageId":"{}","confirm":true}}"#,
            Uuid::new_v4()
        ))
        .expect("recovery command");
        assert_eq!(recovery.action, "resend");
        assert!(recovery.confirm);
    }

    #[test]
    fn settings_command_accepts_the_desktop_owner_pause_field() {
        // GUARD: `handle_settings` uses this typed field to reach the durable owner-pause
        // write. Removing the field makes serde ignore the old desktop payload and this fails.
        let settings: SettingsCommand =
            serde_json::from_str(r#"{"v":1,"sendingPaused":true}"#).expect("settings");
        assert_eq!(settings.sending_paused, Some(true));
        assert!(!settings.is_empty());
    }
}
