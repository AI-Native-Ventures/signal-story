//! The design pipeline of the Outreach desk, relay side.
//!
//! An owner moves a lead to `approved_for_design` with a brief and an agent (the designer).
//! The designer claims it (`design next`), makes the design on Claude Design and reports the
//! canvas (`design ready`). The owner approves it, the designer claims the hosting
//! (`design host-next`) and reports the site (`design hosted`), which moves the lead to
//! `ready_to_show`. Contract: `docs/whatsapp-outreach.md`.
//!
//! This module owns the rules that are not plain storage: what a brief, a canvas address, a
//! site address and a reason may contain, who may do each step, the text of the Outreach
//! notices, and the reconciler that keeps the pipeline from stalling. Every state and every
//! timer is stored on the contact row ([`buzz_db::whatsapp_design`]), so a relay restart loses
//! nothing, and every notice that could not be posted stays queued and is tried again.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use nostr::{Event, PublicKey};
use serde::Deserialize;
use serde_json::{json, Value};

use buzz_core::tenant::CommunityId;
use buzz_core::whatsapp_stage::{derive_stage, WhatsappStage};
use buzz_core::TenantContext;
use buzz_db::whatsapp::{DeskFacts, WhatsappContact};
use buzz_db::whatsapp_design::{
    DesignExhausted, DesignMentionKind, DesignNoticeDue, DesignScope, Designer,
};

use super::desk::{self, LeadFacts};
use super::policy::{contact_label, e164};
use super::{channel, Access};
use crate::state::AppState;

/// Longest design note, in characters.
pub const MAX_NOTE_CHARS: usize = 4000;
/// Most links one brief carries.
pub const MAX_LINKS: usize = 8;
/// Longest link, canvas address or site address, in characters.
pub const MAX_URL_CHARS: usize = 500;
/// Longest failure reason, in characters.
pub const MAX_REASON_CHARS: usize = 500;
/// Most designers one `designers` answer lists.
pub const MAX_DESIGNERS: i64 = 200;
/// Most owners and admins one notice mentions.
const MAX_MENTIONED: i64 = 20;
/// Most rows one reconciler step handles per pass, so a pass is bounded.
const PASS_LIMIT: i64 = 50;
/// How often the reconciler looks. The time limits themselves are in
/// [`buzz_db::whatsapp_design`] and are compared against stored timestamps.
const TICK: Duration = Duration::from_secs(30);

/// Why a design command was refused.
#[derive(Debug, PartialEq, Eq)]
pub enum DesignError {
    /// The command is wrong: the plain reason is shown to whoever sent it.
    Invalid(String),
    /// The sender may not do this.
    Restricted(String),
    /// Something broke on the relay side.
    Internal(String),
}

impl DesignError {
    fn invalid(reason: impl std::fmt::Display) -> Self {
        Self::Invalid(reason.to_string())
    }

    fn restricted(reason: impl std::fmt::Display) -> Self {
        Self::Restricted(reason.to_string())
    }

    fn internal(reason: impl std::fmt::Display) -> Self {
        Self::Internal(reason.to_string())
    }
}

/// The brief that goes with a move to `approved_for_design`, as it arrives.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignBriefCommand {
    /// What the owner found on Google. Absent or `null` for none.
    #[serde(default)]
    pub note: Option<String>,
    /// Facebook, Instagram, TikTok or other addresses.
    #[serde(default)]
    pub links: Option<Vec<String>>,
    /// Hex pubkey of the agent that designs. Required.
    #[serde(default)]
    pub designer: Option<String>,
}

/// A checked [`DesignBriefCommand`].
#[derive(Debug, PartialEq, Eq)]
pub struct CleanBrief {
    /// The note, `None` when blank.
    pub note: Option<String>,
    /// Up to [`MAX_LINKS`] full web addresses.
    pub links: Vec<String>,
    /// The designer's pubkey.
    pub designer: [u8; 32],
}

/// The design steps that are sent on their own, each on a contact that is already in the
/// pipeline.
#[derive(Debug, PartialEq, Eq)]
pub enum DesignCommand {
    /// An owner or admin approves a finished design for hosting.
    Approve,
    /// The designer finished: the canvas address.
    Ready {
        /// `https://claude.ai/artifact/<id>` or `https://claude.ai/code/artifact/<id>`.
        canvas_url: String,
    },
    /// The designer could not finish.
    Failed {
        /// Why, at most [`MAX_REASON_CHARS`] characters.
        reason: String,
    },
    /// The designer put the approved design online: the site address.
    Hosted {
        /// An `https` address.
        site_url: String,
    },
    /// The designer could not put the design online.
    HostFailed {
        /// Why, at most [`MAX_REASON_CHARS`] characters.
        reason: String,
    },
}

impl DesignCommand {
    /// A stable name for the audit log.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Ready { .. } => "ready",
            Self::Failed { .. } => "failed",
            Self::Hosted { .. } => "hosted",
            Self::HostFailed { .. } => "host_failed",
        }
    }
}

/// Check a design brief. Nothing is stored when any part is refused.
pub fn clean_brief(command: &DesignBriefCommand) -> Result<CleanBrief, DesignError> {
    let designer = command.designer.as_deref().ok_or_else(|| {
        DesignError::invalid(
            "designBrief.designer is required: the agent that will make the design",
        )
    })?;
    let designer = parse_pubkey(designer)?;
    let note = match command.note.as_deref() {
        None => None,
        Some(raw) => clean_note(raw)?,
    };
    let raw_links = command.links.as_deref().unwrap_or_default();
    if raw_links.len() > MAX_LINKS {
        return Err(DesignError::invalid(format!(
            "designBrief.links has more than {MAX_LINKS} addresses"
        )));
    }
    let mut links: Vec<String> = Vec::with_capacity(raw_links.len());
    for raw in raw_links {
        let link = clean_web_link(raw, "designBrief.links")?;
        if !links.contains(&link) {
            links.push(link);
        }
    }
    Ok(CleanBrief {
        note,
        links,
        designer,
    })
}

/// Read a 64 character hex pubkey.
fn parse_pubkey(raw: &str) -> Result<[u8; 32], DesignError> {
    let refusal = "designBrief.designer must be a 64 character hex pubkey";
    let bytes = hex::decode(raw.trim()).map_err(|_| DesignError::invalid(refusal))?;
    <[u8; 32]>::try_from(bytes.as_slice()).map_err(|_| DesignError::invalid(refusal))
}

/// Clean a design note. Line breaks stay; a blank note is no note; any other control character
/// is refused.
fn clean_note(raw: &str) -> Result<Option<String>, DesignError> {
    let unified = raw.replace("\r\n", "\n");
    let note = unified.trim();
    if note.is_empty() {
        return Ok(None);
    }
    if note.chars().count() > MAX_NOTE_CHARS {
        return Err(DesignError::invalid(format!(
            "designBrief.note is longer than {MAX_NOTE_CHARS} characters"
        )));
    }
    if note
        .chars()
        .any(|character| character.is_control() && character != '\n' && character != '\t')
    {
        return Err(DesignError::invalid(
            "designBrief.note has characters that cannot be shown",
        ));
    }
    Ok(Some(note.to_owned()))
}

/// Clean one brief link: a full `http` or `https` address with a host and no spaces.
fn clean_web_link(raw: &str, field: &str) -> Result<String, DesignError> {
    let link = raw.trim();
    let refusal = format!(
        "{field} must be full web addresses that start with http:// or https://, at most {MAX_URL_CHARS} characters each"
    );
    if link.is_empty()
        || link.chars().count() > MAX_URL_CHARS
        || link
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(DesignError::invalid(refusal));
    }
    let parsed = url::Url::parse(link).map_err(|_| DesignError::invalid(&refusal))?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none_or(str::is_empty) {
        return Err(DesignError::invalid(refusal));
    }
    Ok(link.to_owned())
}

/// Clean a canvas address: exactly `https://claude.ai/artifact/<id>` or
/// `https://claude.ai/code/artifact/<id>`, with no credentials, port, query or fragment. The
/// owner opens this address in a browser, so no other host and no other path is accepted.
pub fn clean_canvas_url(raw: &str) -> Result<String, DesignError> {
    let refusal =
        "canvasUrl must be https://claude.ai/artifact/<id> or https://claude.ai/code/artifact/<id>";
    let link = raw.trim();
    if link.is_empty()
        || link.chars().count() > MAX_URL_CHARS
        || link
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(DesignError::invalid(refusal));
    }
    let parsed = url::Url::parse(link).map_err(|_| DesignError::invalid(refusal))?;
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("claude.ai")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.port().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(DesignError::invalid(refusal));
    }
    let path = parsed.path().trim_matches('/');
    let segments: Vec<&str> = path.split('/').collect();
    let id = match segments.as_slice() {
        ["artifact", id] | ["code", "artifact", id] => *id,
        _ => return Err(DesignError::invalid(refusal)),
    };
    if id.is_empty()
        || !id.chars().all(|character| {
            character.is_ascii_alphanumeric() || character == '-' || character == '_'
        })
    {
        return Err(DesignError::invalid(refusal));
    }
    Ok(link.trim_end_matches('/').to_owned())
}

/// Clean a site address: `https` only, with a host, no credentials and no spaces.
pub fn clean_site_url(raw: &str) -> Result<String, DesignError> {
    let refusal = "siteUrl must be a full https:// address";
    let link = raw.trim();
    if link.is_empty()
        || link.chars().count() > MAX_URL_CHARS
        || link
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
    {
        return Err(DesignError::invalid(refusal));
    }
    let parsed = url::Url::parse(link).map_err(|_| DesignError::invalid(refusal))?;
    if parsed.scheme() != "https"
        || parsed.host_str().is_none_or(str::is_empty)
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err(DesignError::invalid(refusal));
    }
    Ok(link.to_owned())
}

/// Clean a failure reason: whitespace collapsed, 1 through [`MAX_REASON_CHARS`] characters.
pub fn clean_reason(raw: &str) -> Result<String, DesignError> {
    let reason = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if reason.is_empty() {
        return Err(DesignError::invalid("reason is empty"));
    }
    if reason.chars().count() > MAX_REASON_CHARS {
        return Err(DesignError::invalid(format!(
            "reason is longer than {MAX_REASON_CHARS} characters"
        )));
    }
    if reason.chars().any(char::is_control) {
        return Err(DesignError::invalid(
            "reason has characters that cannot be shown",
        ));
    }
    Ok(reason)
}

/// What the notice to the designer says when a design is asked for.
pub fn requested_text(business: &str, phone: &str) -> String {
    // A lead with no name yet is known by its number alone: do not print it twice.
    if business == phone {
        format!("Make the website design for {phone}. Run colony whatsapp design next.")
    } else {
        format!(
            "Make the website design for {business} ({phone}). Run colony whatsapp design next."
        )
    }
}

/// What the notice to the owners says when a design is ready.
pub fn ready_text(business: &str, canvas_url: &str) -> String {
    format!("Design ready for {business}: {canvas_url}")
}

/// What the notice to the owners says when the design failed.
pub fn failed_text(business: &str, reason: &str) -> String {
    format!("Design failed for {business}: {reason}")
}

/// What the notice to the designer says when an approved design has to go online.
pub fn host_requested_text(business: &str) -> String {
    format!("Host the approved design for {business}: run colony whatsapp design host-next")
}

/// What the notice to the owners says when the site is online.
pub fn site_live_text(business: &str, site_url: &str) -> String {
    format!("Site live for {business}: {site_url}")
}

/// What the notice to the owners says when hosting failed.
pub fn host_failed_text(business: &str, reason: &str) -> String {
    format!("Hosting failed for {business}: {reason}")
}

/// The `designers` answer: the agents a design can be given to.
pub fn designers_view(designers: &[Designer]) -> Value {
    json!({
        "designers": designers
            .iter()
            .map(|designer| {
                json!({
                    "pubkey": designer.pubkey,
                    "role": "agent",
                    "name": designer
                        .display_name
                        .as_deref()
                        .map(str::trim)
                        .filter(|name| !name.is_empty()),
                })
            })
            .collect::<Vec<_>>(),
    })
}

/// One contact with everything the design steps read about it.
struct Loaded {
    contact: WhatsappContact,
    facts: DeskFacts,
    lead: Option<LeadFacts>,
    record: Option<desk::RecordFacts>,
}

impl Loaded {
    /// The stage the desk shows for the contact right now.
    fn stage(&self) -> WhatsappStage {
        derive_stage(&desk::stage_inputs(
            &self.contact,
            &self.facts,
            self.lead.as_ref(),
            self.record.as_ref(),
        ))
        .stage
    }

    /// What to call the business in a notice: the owner's name, else the lead's, else the
    /// WhatsApp profile name, else the number.
    fn business(&self) -> String {
        self.facts
            .label
            .as_deref()
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                self.lead
                    .as_ref()
                    .map(|lead| lead.business_name.trim().to_owned())
                    .filter(|name| !name.is_empty())
            })
            .unwrap_or_else(|| contact_label(&self.contact.display_name, &self.contact.wa_id))
    }

    /// The contact as a designer receives it: what the desk and the lead record hold, `null`
    /// where unknown, and the whole brief.
    fn for_designer(&self) -> Value {
        let details = self
            .lead
            .as_ref()
            .map(|lead| lead.details.clone())
            .unwrap_or_default();
        let name = self
            .facts
            .label
            .as_deref()
            .map(str::trim)
            .filter(|label| !label.is_empty())
            .map(str::to_owned)
            .or_else(|| {
                self.lead
                    .as_ref()
                    .map(|lead| lead.business_name.trim().to_owned())
                    .filter(|name| !name.is_empty())
            })
            .or_else(|| {
                let profile = self.contact.display_name.trim();
                profile
                    .chars()
                    .any(char::is_alphanumeric)
                    .then(|| profile.to_owned())
            });
        json!({
            "id": self.contact.wa_id,
            "phone": e164(&self.contact.wa_id),
            "businessName": name,
            "website": self.lead.as_ref().and_then(|lead| lead.website.clone()),
            "address": details.address,
            "category": details.category,
            "city": details.city,
            "googleMapsUrl": details.google_maps_url,
            "designBrief": desk::design_brief_view(&self.facts),
        })
    }
}

/// Read one contact with its desk facts and linked lead. `None` when it does not exist.
async fn load(
    state: &Arc<AppState>,
    community: CommunityId,
    wa_id: &str,
) -> Result<Option<Loaded>, String> {
    let Some(contact) = state
        .db
        .whatsapp_get_contact(community, wa_id)
        .await
        .map_err(|error| format!("whatsapp contact lookup failed: {error}"))?
    else {
        return Ok(None);
    };
    let data = desk::load(state, community, std::slice::from_ref(&contact)).await?;
    let facts = data.facts.get(wa_id).cloned().unwrap_or_default();
    let lead = contact
        .lead_id
        .as_deref()
        .and_then(|id| data.leads.get(id))
        .cloned();
    let record = contact
        .lead_id
        .as_deref()
        .and_then(|id| data.records.get(id))
        .copied();
    Ok(Some(Loaded {
        contact,
        facts,
        lead,
        record,
    }))
}

/// The agent a design is given to, when it may be: a member of the Outreach channel that is an
/// agent. A person, an agent outside the channel and a stranger are refused.
pub async fn require_designer(
    state: &Arc<AppState>,
    community: CommunityId,
    designer: &[u8; 32],
) -> Result<Designer, DesignError> {
    let settings = state
        .db
        .whatsapp_ensure_settings(community)
        .await
        .map_err(DesignError::internal)?;
    let wanted = hex::encode(designer);
    state
        .db
        .whatsapp_list_designers(community, settings.outreach_channel_id, MAX_DESIGNERS)
        .await
        .map_err(DesignError::internal)?
        .into_iter()
        .find(|candidate| candidate.pubkey == wanted)
        .ok_or_else(|| {
            DesignError::invalid(
                "designBrief.designer must be an agent that is a member of the Outreach channel. Add an agent to Outreach to design",
            )
        })
}

/// Which of the two requests to the designer a claim answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClaimKind {
    /// `design next`: make a design.
    Design,
    /// `design host-next`: put an approved design online.
    Host,
}

/// `design next` and `design host-next`: claim the oldest contact waiting for `caller`,
/// atomically, and return it with its whole brief, or `{"contact": null}` when nothing waits.
pub async fn claim_next(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    caller: &PublicKey,
    kind: ClaimKind,
    now: DateTime<Utc>,
) -> Result<Value, DesignError> {
    let community = tenant.community();
    let caller_key = caller.to_bytes();
    let claimed = match kind {
        ClaimKind::Design => {
            state
                .db
                .whatsapp_design_claim_next(community, caller_key.as_slice(), now)
                .await
        }
        ClaimKind::Host => {
            state
                .db
                .whatsapp_design_host_claim_next(community, caller_key.as_slice(), now)
                .await
        }
    }
    .map_err(DesignError::internal)?;
    let Some(wa_id) = claimed else {
        return Ok(json!({ "contact": Value::Null }));
    };
    let loaded = load(state, community, &wa_id)
        .await
        .map_err(DesignError::internal)?
        .ok_or_else(|| DesignError::internal("a claimed contact vanished"))?;
    Ok(json!({ "contact": loaded.for_designer() }))
}

/// Hex pubkeys of the owners and admins a notice mentions. A lookup failure is logged and
/// reads as nobody: the notice is still posted, only without the mention.
async fn owner_admin_mentions(state: &Arc<AppState>, community: CommunityId) -> Vec<String> {
    match state
        .db
        .whatsapp_list_owner_admins(community, MAX_MENTIONED)
        .await
    {
        Ok(list) => list,
        Err(error) => {
            tracing::warn!(%community, "whatsapp design owner lookup failed: {error}");
            Vec::new()
        }
    }
}

/// Microseconds since 1970 of a stored time, 0 when unset: part of what makes one notice
/// different from the next.
fn micros(at: Option<DateTime<Utc>>) -> i64 {
    at.map_or(0, |at| at.timestamp_micros())
}

/// Post the notice that tells the designer to make the design (or to host it).
async fn post_mention(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    wa_id: &str,
    kind: DesignMentionKind,
) -> bool {
    let loaded = match load(state, tenant.community(), wa_id).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => return true,
        Err(error) => {
            tracing::warn!(community = %tenant.community(), "whatsapp design mention lookup failed: {error}");
            return false;
        }
    };
    let Some(designer) = loaded.facts.design.designer.as_ref().map(hex::encode) else {
        return false;
    };
    let business = loaded.business();
    let run = &loaded.facts.design;
    let (name, text, try_id) = match kind {
        DesignMentionKind::Design => (
            "design_requested",
            requested_text(&business, &e164(wa_id)),
            format!("{}-{}", micros(run.requested_at), run.mentions),
        ),
        DesignMentionKind::Host => (
            "design_host_requested",
            host_requested_text(&business),
            format!("{}-{}", micros(run.approved_at), run.host_mentions),
        ),
    };
    channel::post_design_notice(state, tenant, name, wa_id, &[designer], &try_id, &text).await
}

/// Post one queued result notice to the owners and admins. Clears it once posted.
async fn post_pending(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    due: &DesignNoticeDue,
) -> bool {
    let community = tenant.community();
    let loaded = match load(state, community, &due.wa_id).await {
        Ok(Some(loaded)) => loaded,
        Ok(None) => {
            // The contact is gone: nothing left to announce.
            return state
                .db
                .whatsapp_design_clear_notice(community, &due.wa_id, &due.kind)
                .await
                .is_ok();
        }
        Err(error) => {
            tracing::warn!(%community, "whatsapp design notice lookup failed: {error}");
            return false;
        }
    };
    let run = &loaded.facts.design;
    let business = loaded.business();
    let text = match due.kind.as_str() {
        "design_ready" => ready_text(&business, run.canvas_url.as_deref().unwrap_or("")),
        "design_failed" => failed_text(&business, run.failed_reason.as_deref().unwrap_or("")),
        "site_live" => site_live_text(&business, run.site_url.as_deref().unwrap_or("")),
        "design_host_failed" => {
            host_failed_text(&business, run.host_failed_reason.as_deref().unwrap_or(""))
        }
        other => {
            tracing::warn!(%community, "whatsapp design notice of unknown kind {other}");
            return false;
        }
    };
    let mentions = owner_admin_mentions(state, community).await;
    let try_id = format!("{}-{}", micros(run.requested_at), micros(run.approved_at));
    let posted = channel::post_design_notice(
        state, tenant, &due.kind, &due.wa_id, &mentions, &try_id, &text,
    )
    .await;
    if posted {
        if let Err(error) = state
            .db
            .whatsapp_design_clear_notice(community, &due.wa_id, &due.kind)
            .await
        {
            // The notice is out; a failed clear only repeats it once, bounded by the tries.
            tracing::warn!(%community, "whatsapp design notice clear failed: {error}");
        }
    }
    posted
}

/// How a notice that was just caused by a command went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeOutcome {
    /// It is in Outreach.
    Posted,
    /// It could not be posted now; it stays queued and the reconciler tries again.
    Retrying,
    /// Nothing had to be posted (the designer already claimed the request).
    NotNeeded,
}

impl NoticeOutcome {
    /// The words a command answer adds about the notice.
    pub fn note(self, who: &str) -> Option<String> {
        match self {
            Self::Posted => Some(format!("{who} told in Outreach")),
            Self::Retrying => Some(format!(
                "the notice to {who} could not be posted now and will be tried again"
            )),
            Self::NotNeeded => None,
        }
    }
}

/// Tell the designer about the request that was just stored: take the mention (so the
/// reconciler does not post it too) and post it. A failed post leaves the request unclaimed,
/// and the reconciler posts again when its timer is due.
pub async fn announce(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    wa_id: &str,
    kind: DesignMentionKind,
    now: DateTime<Utc>,
) -> NoticeOutcome {
    let taken = match state
        .db
        .whatsapp_design_take_mentions(
            now,
            Some(DesignScope {
                community: tenant.community(),
                wa_id: Some(wa_id),
            }),
            1,
        )
        .await
    {
        Ok(taken) => taken,
        Err(error) => {
            tracing::warn!(community = %tenant.community(), "whatsapp design mention take failed: {error}");
            return NoticeOutcome::Retrying;
        }
    };
    if !taken.iter().any(|mention| mention.kind == kind) {
        return NoticeOutcome::NotNeeded;
    }
    if post_mention(state, tenant, wa_id, kind).await {
        NoticeOutcome::Posted
    } else {
        NoticeOutcome::Retrying
    }
}

/// Post the result notice a command just queued for `wa_id`, to the owners and admins.
pub async fn flush_notice(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    wa_id: &str,
    now: DateTime<Utc>,
) -> NoticeOutcome {
    let due = match state
        .db
        .whatsapp_design_take_notices(
            now,
            Some(DesignScope {
                community: tenant.community(),
                wa_id: Some(wa_id),
            }),
            1,
        )
        .await
    {
        Ok(due) => due,
        Err(error) => {
            tracing::warn!(community = %tenant.community(), "whatsapp design notice take failed: {error}");
            return NoticeOutcome::Retrying;
        }
    };
    let Some(due) = due.first() else {
        return NoticeOutcome::NotNeeded;
    };
    if post_pending(state, tenant, due).await {
        NoticeOutcome::Posted
    } else {
        NoticeOutcome::Retrying
    }
}

/// Run one design step sent on its own (approve, ready, failed, hosted, host failed) and say
/// what happened. `access` is the sender's access to Outreach, `actor` their key.
pub async fn run_command(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    access: Access,
    actor: &PublicKey,
    wa_id: &str,
    command: DesignCommand,
) -> Result<String, DesignError> {
    let community = tenant.community();
    let now = Utc::now();
    let actor_key = actor.to_bytes();
    let loaded = load(state, community, wa_id)
        .await
        .map_err(DesignError::internal)?
        .ok_or_else(|| DesignError::invalid("no such contact"))?;
    let mut notes: Vec<String> = Vec::new();
    match command {
        DesignCommand::Approve => {
            // GUARD: only a person who owns or administers the company approves a design, never
            // an agent (the designer would approve its own work) and never a plain member.
            if !access.is_owner_admin() {
                return Err(DesignError::restricted(
                    "only the owner or an admin can approve a design",
                ));
            }
            if loaded.stage() != WhatsappStage::DesignReady {
                return Err(DesignError::invalid(
                    "only a lead in Design Ready can be approved",
                ));
            }
            let stored = state
                .db
                .whatsapp_design_approve(community, wa_id, actor_key.as_slice(), now)
                .await
                .map_err(DesignError::internal)?;
            if !stored {
                let run = &loaded.facts.design;
                return Err(DesignError::invalid(if run.designer.is_none() {
                    "this lead has no designer: send it back to Approved for Design with one"
                } else if run.canvas_url.is_none() {
                    "there is no design to approve yet"
                } else if run.approved_at.is_some() && run.host_failed_reason.is_none() {
                    "this design is already approved"
                } else {
                    "this design cannot be approved now"
                }));
            }
            notes.push("design approved".to_owned());
            notes.extend(
                announce(state, tenant, wa_id, DesignMentionKind::Host, now)
                    .await
                    .note("the designer"),
            );
        }
        DesignCommand::Ready { canvas_url } => {
            let canvas_url = clean_canvas_url(&canvas_url)?;
            let stored = state
                .db
                .whatsapp_design_finish_ready(
                    community,
                    wa_id,
                    actor_key.as_slice(),
                    &canvas_url,
                    now,
                )
                .await
                .map_err(DesignError::internal)?;
            if !stored {
                return Err(designer_refusal(&loaded, &actor_key, Step::Design));
            }
            notes.push("design ready".to_owned());
            notes.extend(
                flush_notice(state, tenant, wa_id, now)
                    .await
                    .note("the owners"),
            );
        }
        DesignCommand::Failed { reason } => {
            let reason = clean_reason(&reason)?;
            let stored = state
                .db
                .whatsapp_design_finish_failed(community, wa_id, actor_key.as_slice(), &reason)
                .await
                .map_err(DesignError::internal)?;
            if !stored {
                return Err(designer_refusal(&loaded, &actor_key, Step::Design));
            }
            notes.push("design marked failed".to_owned());
            notes.extend(
                flush_notice(state, tenant, wa_id, now)
                    .await
                    .note("the owners"),
            );
        }
        DesignCommand::Hosted { site_url } => {
            let site_url = clean_site_url(&site_url)?;
            let stored = state
                .db
                .whatsapp_design_finish_hosted(
                    community,
                    wa_id,
                    actor_key.as_slice(),
                    &site_url,
                    now,
                )
                .await
                .map_err(DesignError::internal)?;
            if !stored {
                return Err(designer_refusal(&loaded, &actor_key, Step::Host));
            }
            notes.push("site live, ready to show".to_owned());
            notes.extend(
                flush_notice(state, tenant, wa_id, now)
                    .await
                    .note("the owners"),
            );
        }
        DesignCommand::HostFailed { reason } => {
            let reason = clean_reason(&reason)?;
            let stored = state
                .db
                .whatsapp_design_finish_host_failed(community, wa_id, actor_key.as_slice(), &reason)
                .await
                .map_err(DesignError::internal)?;
            if !stored {
                return Err(designer_refusal(&loaded, &actor_key, Step::Host));
            }
            notes.push("hosting marked failed".to_owned());
            notes.extend(
                flush_notice(state, tenant, wa_id, now)
                    .await
                    .note("the owners"),
            );
        }
    }
    Ok(notes.join(", "))
}

/// Which half of the pipeline a designer step belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Design,
    Host,
}

/// The plain reason a designer's step was refused, read from the contact as it was before.
fn designer_refusal(loaded: &Loaded, actor: &[u8; 32], step: Step) -> DesignError {
    let run = &loaded.facts.design;
    let stage = loaded.facts.manual_stage.as_deref();
    let (waiting_stage, waiting_words) = match step {
        Step::Design => ("approved_for_design", "waiting for a design"),
        Step::Host => ("design_ready", "waiting to be put online"),
    };
    if stage != Some(waiting_stage) || loaded.stage() == WhatsappStage::Stopped {
        return DesignError::invalid(format!("this lead is not {waiting_words}"));
    }
    if run.designer.as_deref() != Some(actor.as_slice()) {
        return DesignError::restricted(
            "only the designer this lead was given to can finish this step",
        );
    }
    let (failed, claimed, claim_command) = match step {
        Step::Design => (
            run.failed_reason.is_some(),
            run.started_at.is_some(),
            "colony whatsapp design next",
        ),
        Step::Host => (
            run.host_failed_reason.is_some(),
            run.host_started_at.is_some(),
            "colony whatsapp design host-next",
        ),
    };
    if failed {
        return DesignError::invalid(
            "this step already failed; it stays stopped until the owner asks again",
        );
    }
    if !claimed {
        return DesignError::invalid(format!(
            "this lead is not claimed by you: run {claim_command} first"
        ));
    }
    DesignError::invalid("this step cannot be finished now")
}

/// Audit one design step the way every contact change is audited.
pub async fn audit_step(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    event: &Event,
    wa_id: &str,
    step: &str,
) -> Result<(), DesignError> {
    let Some(audit) = state.audit.as_ref() else {
        return Ok(());
    };
    audit
        .log(buzz_audit::NewAuditEntry {
            community_id: tenant.community(),
            action: buzz_audit::AuditAction::WhatsappContactUpdated,
            actor_pubkey: Some(event.pubkey.to_bytes().to_vec()),
            object_id: Some(wa_id.to_owned()),
            detail: json!({
                "command_event_id": event.id.to_hex(),
                "design": step,
            }),
        })
        .await
        .map_err(|error| DesignError::internal(format!("audit log: {error}")))?;
    Ok(())
}

/// What one reconciler pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReconcileReport {
    /// Runs that used all their tries and failed.
    pub exhausted: DesignExhausted,
    /// Mention notices taken (posted, or left to try again).
    pub mentioned: usize,
    /// Queued result notices taken (posted, or left to try again).
    pub noticed: usize,
}

/// The tenant of a community, when it still exists.
async fn tenant_of(state: &Arc<AppState>, community: CommunityId) -> Option<TenantContext> {
    match state.db.lookup_community_host(community).await {
        Ok(Some(host)) => Some(TenantContext::resolved(community, host)),
        Ok(None) => None,
        Err(error) => {
            tracing::warn!(%community, "whatsapp design tenant lookup failed: {error}");
            None
        }
    }
}

/// One reconciler pass over every company, with `now` as an argument so a test drives the time
/// limits with stored timestamps, never with sleeps:
///
/// 1. Runs that used all their tries and whose last try ran out of time FAIL with a stored
///    reason and a queued notice.
/// 2. Requests nobody claimed for ten minutes, and claims open for thirty, tell the designer
///    again and release the claim (at most three times in all).
/// 3. Queued result notices that could not be posted are posted again.
///
/// Every step reads stored timestamps, so a relay restart loses nothing, and every step is
/// bounded per pass.
pub async fn reconcile(
    state: &Arc<AppState>,
    now: DateTime<Utc>,
) -> Result<ReconcileReport, String> {
    reconcile_in(state, now, None).await
}

/// [`reconcile`] limited to one company (`Some`), for a test that shares its database with
/// others.
pub async fn reconcile_in(
    state: &Arc<AppState>,
    now: DateTime<Utc>,
    company: Option<CommunityId>,
) -> Result<ReconcileReport, String> {
    let scope = company.map(|community| DesignScope {
        community,
        wa_id: None,
    });
    let exhausted = state
        .db
        .whatsapp_design_exhaust(now, scope, PASS_LIMIT)
        .await
        .map_err(|error| format!("design exhaust failed: {error}"))?;
    let mentions = state
        .db
        .whatsapp_design_take_mentions(now, scope, PASS_LIMIT)
        .await
        .map_err(|error| format!("design mention take failed: {error}"))?;
    for mention in &mentions {
        let Some(tenant) = tenant_of(state, mention.community).await else {
            continue;
        };
        if !post_mention(state, &tenant, &mention.wa_id, mention.kind).await {
            tracing::warn!(
                community = %mention.community,
                "whatsapp design mention could not be posted; the timer tries again"
            );
        }
    }
    let notices = state
        .db
        .whatsapp_design_take_notices(now, scope, PASS_LIMIT)
        .await
        .map_err(|error| format!("design notice take failed: {error}"))?;
    for due in &notices {
        let Some(tenant) = tenant_of(state, due.community).await else {
            continue;
        };
        if !post_pending(state, &tenant, due).await {
            tracing::warn!(
                community = %due.community,
                "whatsapp design notice could not be posted; it stays queued"
            );
        }
    }
    Ok(ReconcileReport {
        exhausted,
        mentioned: mentions.len(),
        noticed: notices.len(),
    })
}

/// Run the reconciler forever.
pub async fn run(state: Arc<AppState>) {
    tracing::info!("WhatsApp design reconciler started");
    loop {
        if let Err(error) = reconcile(&state, Utc::now()).await {
            tracing::error!("whatsapp design reconcile failed: {error}");
        }
        tokio::time::sleep(TICK).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal<T: std::fmt::Debug>(result: Result<T, DesignError>) -> String {
        match result {
            Err(DesignError::Invalid(reason)) => reason,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn brief(value: serde_json::Value) -> DesignBriefCommand {
        serde_json::from_value(value).expect("brief parses")
    }

    #[test]
    fn a_brief_needs_a_designer_and_keeps_note_and_links() {
        let key = "ab".repeat(32);
        let clean = clean_brief(&brief(json!({
            "note": "  Open since 1998.\r\nHas a Facebook page.  ",
            "links": [" https://facebook.com/acme ", "https://instagram.com/acme", "https://facebook.com/acme"],
            "designer": key,
        })))
        .expect("brief");
        assert_eq!(
            clean.note.as_deref(),
            Some("Open since 1998.\nHas a Facebook page.")
        );
        assert_eq!(
            clean.links,
            vec![
                "https://facebook.com/acme".to_owned(),
                "https://instagram.com/acme".to_owned()
            ],
            "trimmed, and a repeated address is kept once"
        );
        assert_eq!(clean.designer, [0xab; 32]);

        // Note and links are optional; the designer is not.
        let bare = clean_brief(&brief(
            json!({"designer": key, "note": null, "links": null}),
        ))
        .expect("bare brief");
        assert_eq!(bare.note, None);
        assert!(bare.links.is_empty());
        assert!(refusal(clean_brief(&brief(json!({"note": "x"})))).contains("designer is required"));
        let short = "ab".repeat(31);
        let long = "ab".repeat(33);
        for bad in ["abc", "zz", short.as_str(), long.as_str()] {
            assert!(
                refusal(clean_brief(&brief(json!({"designer": bad})))).contains("64 character hex"),
                "{bad}"
            );
        }
        // A blank note is no note.
        let blank = clean_brief(&brief(json!({"designer": key, "note": "  \n "}))).expect("blank");
        assert_eq!(blank.note, None);
    }

    #[test]
    fn a_brief_has_limits_on_note_links_and_their_shape() {
        let key = "ab".repeat(32);
        let at_limit = clean_brief(&brief(json!({
            "designer": key,
            "note": "x".repeat(MAX_NOTE_CHARS),
        })));
        assert!(at_limit.is_ok());
        assert!(refusal(clean_brief(&brief(json!({
            "designer": key,
            "note": "x".repeat(MAX_NOTE_CHARS + 1),
        }))))
        .contains("longer than 4000"));
        assert!(refusal(clean_brief(&brief(json!({
            "designer": key,
            "note": "bad\u{0}byte",
        }))))
        .contains("cannot be shown"));

        let eight: Vec<String> = (0..MAX_LINKS)
            .map(|index| format!("https://example.com/{index}"))
            .collect();
        assert_eq!(
            clean_brief(&brief(json!({"designer": key, "links": eight})))
                .expect("eight links")
                .links
                .len(),
            MAX_LINKS
        );
        let nine: Vec<String> = (0..=MAX_LINKS)
            .map(|index| format!("https://example.com/{index}"))
            .collect();
        assert!(
            refusal(clean_brief(&brief(json!({"designer": key, "links": nine}))))
                .contains("more than 8")
        );

        for bad in [
            "facebook.com/acme",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "mailto:someone@example.com",
            "https://",
            "https://example.com/a b",
            "",
        ] {
            assert!(
                refusal(clean_brief(&brief(
                    json!({"designer": key, "links": [bad]})
                )))
                .contains("full web addresses"),
                "{bad}"
            );
        }
        let long = format!("https://example.com/{}", "a".repeat(MAX_URL_CHARS));
        assert!(refusal(clean_brief(&brief(
            json!({"designer": key, "links": [long]})
        )))
        .contains("at most 500"));
    }

    #[test]
    fn a_canvas_is_a_claude_artifact_address_and_nothing_else() {
        // GUARD (R5): the owner opens this address, so only the two documented shapes pass.
        assert_eq!(
            clean_canvas_url("  https://claude.ai/artifact/abc-123_X  ").expect("canvas"),
            "https://claude.ai/artifact/abc-123_X"
        );
        assert_eq!(
            clean_canvas_url("https://claude.ai/code/artifact/0a1b2c3d-4e5f").expect("canvas"),
            "https://claude.ai/code/artifact/0a1b2c3d-4e5f"
        );
        assert_eq!(
            clean_canvas_url("https://claude.ai/artifact/abc/").expect("trailing slash"),
            "https://claude.ai/artifact/abc"
        );
        for bad in [
            "",
            "http://claude.ai/artifact/abc",
            "https://claude.ai/",
            "https://claude.ai/artifact/",
            "https://claude.ai/artifact",
            "https://claude.ai/chat/abc",
            "https://claude.ai/artifact/abc/extra",
            "https://claude.ai/code/abc",
            "https://claude.ai/artifact/abc?x=1",
            "https://claude.ai/artifact/abc#top",
            "https://claude.ai:8443/artifact/abc",
            "https://user@claude.ai/artifact/abc",
            "https://evil.example/artifact/abc",
            "https://claude.ai.evil.example/artifact/abc",
            "https://notclaude.ai/artifact/abc",
            "https://claude.ai/artifact/a b",
            "javascript:alert(1)",
            "claude.ai/artifact/abc",
        ] {
            assert!(
                refusal(clean_canvas_url(bad)).contains("canvasUrl must be"),
                "{bad}"
            );
        }
        let long = format!("https://claude.ai/artifact/{}", "a".repeat(MAX_URL_CHARS));
        assert!(clean_canvas_url(&long).is_err());
    }

    #[test]
    fn a_site_is_a_plain_https_address() {
        // GUARD (R8): https only.
        assert_eq!(
            clean_site_url(" https://acme.signalstory.co.za ").expect("site"),
            "https://acme.signalstory.co.za"
        );
        assert!(clean_site_url("https://acme.signalstory.co.za/home?x=1").is_ok());
        for bad in [
            "",
            "http://acme.signalstory.co.za",
            "acme.signalstory.co.za",
            "https://",
            "https://user:pass@acme.signalstory.co.za",
            "https://acme.signalstory.co.za/a b",
            "javascript:alert(1)",
            "ftp://acme.signalstory.co.za",
        ] {
            assert!(
                refusal(clean_site_url(bad)).contains("siteUrl must be"),
                "{bad}"
            );
        }
        let long = format!("https://example.com/{}", "a".repeat(MAX_URL_CHARS));
        assert!(clean_site_url(&long).is_err());
    }

    #[test]
    fn a_reason_is_one_short_line() {
        assert_eq!(
            clean_reason("  Design  is\nnot available \t here ").expect("reason"),
            "Design is not available here"
        );
        assert!(clean_reason("x".repeat(MAX_REASON_CHARS).as_str()).is_ok());
        assert!(
            refusal(clean_reason(&"x".repeat(MAX_REASON_CHARS + 1))).contains("longer than 500")
        );
        assert!(refusal(clean_reason("   ")).contains("reason is empty"));
        assert!(refusal(clean_reason("bad\u{0}byte")).contains("cannot be shown"));
    }

    #[test]
    fn the_notices_say_what_the_contract_says() {
        assert_eq!(
            requested_text("Acme Furniture", "+27821234567"),
            "Make the website design for Acme Furniture (+27821234567). Run colony whatsapp design next."
        );
        assert_eq!(
            requested_text("+27821234567", "+27821234567"),
            "Make the website design for +27821234567. Run colony whatsapp design next."
        );
        assert!(requested_text("Acme", "+27").contains("colony whatsapp design next"));
        assert_eq!(
            ready_text("Acme", "https://claude.ai/artifact/abc"),
            "Design ready for Acme: https://claude.ai/artifact/abc"
        );
        assert_eq!(
            failed_text("Acme", "No design"),
            "Design failed for Acme: No design"
        );
        assert_eq!(
            host_requested_text("Acme"),
            "Host the approved design for Acme: run colony whatsapp design host-next"
        );
        assert_eq!(
            site_live_text("Acme", "https://acme.signalstory.co.za"),
            "Site live for Acme: https://acme.signalstory.co.za"
        );
        assert_eq!(
            host_failed_text("Acme", "No DNS"),
            "Hosting failed for Acme: No DNS"
        );
    }

    #[test]
    fn the_designers_answer_has_the_closers_shape() {
        let view = designers_view(&[
            Designer {
                pubkey: "ab".repeat(32),
                display_name: Some(" Dana ".into()),
            },
            Designer {
                pubkey: "cd".repeat(32),
                display_name: Some("   ".into()),
            },
        ]);
        assert_eq!(view["designers"][0]["pubkey"], "ab".repeat(32));
        assert_eq!(view["designers"][0]["role"], "agent");
        assert_eq!(view["designers"][0]["name"], "Dana");
        assert_eq!(view["designers"][1]["name"], Value::Null);
    }

    #[test]
    fn a_notice_outcome_says_who_was_told() {
        assert_eq!(
            NoticeOutcome::Posted.note("the designer").as_deref(),
            Some("the designer told in Outreach")
        );
        assert!(NoticeOutcome::Retrying
            .note("the owners")
            .expect("note")
            .contains("will be tried again"));
        assert_eq!(NoticeOutcome::NotNeeded.note("the owners"), None);
    }
}
