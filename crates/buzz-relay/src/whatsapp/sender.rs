//! Sending: the rules for one send, the durable queue, and the worker that calls Graph.
//!
//! Safety properties (AGENTS.md rules 1 and 5):
//! * one idempotency key is at most one row, and one row is at most one Graph send;
//! * a row is leased (`sending`) BEFORE Graph is called. A crash between the Graph call and
//!   the record leaves the lease to expire into `unconfirmed`, and an unconfirmed row is
//!   never sent again by the relay;
//! * a pending batch is `held` and the worker only ever reads `queued` and `ready` rows;
//! * a failed Colony post after a successful send is retried from the database, not lost.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration as StdDuration;

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use buzz_core::tenant::{CommunityId, TenantContext};
use buzz_db::whatsapp::{
    NewOutboundMessage, WhatsappAccountFailure, WhatsappConnection, WhatsappContact,
    WhatsappMessage, WhatsappSendSafety, SEND_REQUEST_IDEMPOTENCY_PREFIX,
};

use super::connect::{
    company_pause_reason, note_token_expired, open_access_token, refresh_phone_info, sync_templates,
};
use super::graph::{GraphError, SendRequest};
use super::inbound::{load_lead_phone_lookup, LeadPhoneLookup, LeadPhoneMatch};
use super::policy::{
    account_retry_error_codes, classify_failure_code, decide_new_chat, decide_owner_send_now, e164,
    normalize_wa_id, render_template, sast_day_start, stored_template_params, window_open,
    FailureKind, NewChatDecision,
};
use super::{channel, Access};
use crate::state::AppState;

const TICK: StdDuration = StdDuration::from_secs(5);
const LEASE_SECS: i64 = 120;
const SENDABLE_PER_TICK: i64 = 25;
const CONTACT_LEAD_LINKS_PER_TICK: i64 = 25;
const UNPOSTED_PER_TICK: i64 = 25;
const CONTACT_LEAD_LINK_RETRY: Duration = Duration::hours(1);
const PHONE_REFRESH_EVERY: Duration = Duration::minutes(30);
const TEMPLATE_RESYNC_EVERY: Duration = Duration::hours(6);
const MAX_TEXT_CHARS: usize = 4096;

/// Colony's gap between two paced new-chat sends: 20 to 360 seconds.
const COLONY_GAP_SECS: (i64, i64) = (20, 360);

fn paced_new_chat_decision(
    now: DateTime<Utc>,
    last_new_chat_at: Option<DateTime<Utc>>,
    sent_today: i64,
    cap: i32,
    row_id: &Uuid,
) -> NewChatDecision {
    decide_new_chat(
        now,
        last_new_chat_at,
        sent_today,
        cap,
        row_id,
        COLONY_GAP_SECS,
    )
}

/// What a send turned out to be.
#[derive(Debug, PartialEq, Eq)]
pub struct SendPlan {
    /// `text` or `template`.
    pub kind: &'static str,
    /// Counts to the daily cap.
    pub new_chat: bool,
}

/// Facts the send rules look at.
pub struct SendContext<'a> {
    /// The contact, if we have ever seen them.
    pub contact: Option<&'a WhatsappContact>,
    /// All sending is stopped for the company.
    pub send_paused: bool,
    /// Why.
    pub pause_reason: Option<&'a str>,
    /// Messages to this contact already queued or being sent.
    pub pending_outbound: i64,
    /// Now.
    pub now: DateTime<Utc>,
    /// The sender is an owner or admin.
    pub is_owner_admin: bool,
    /// The message is a template (otherwise free text).
    pub is_template: bool,
    /// A durable direct or business-scoped safety fence for this recipient.
    pub safety: Option<&'a WhatsappSendSafety>,
}

/// Plain refusal text for an active durable safety fence.
pub fn safety_refusal(safety: &WhatsappSendSafety) -> String {
    match safety.scope.as_str() {
        "never_contact" => format!("never-contact entry: {}", safety.reason),
        "business_stop" => "outreach stopped for the whole business: ".to_string() + &safety.reason,
        "opt_out" => format!("contact opted out: {}", safety.reason),
        _ => format!("outreach safety hold: {}", safety.reason),
    }
}

/// The rules for one send. Returns the plain reason when the send is refused.
pub fn check_send(ctx: &SendContext<'_>) -> Result<SendPlan, String> {
    if ctx.send_paused {
        return Err(format!(
            "sending is paused: {}",
            ctx.pause_reason.unwrap_or("see the status")
        ));
    }
    if let Some(safety) = ctx.safety {
        return Err(safety_refusal(safety));
    }
    if let Some(contact) = ctx.contact {
        if let Some(at) = contact.opted_out_at {
            return Err(format!("contact opted out on {}", at.format("%Y-%m-%d")));
        }
        if contact.paused_at.is_some() {
            return Err(format!(
                "contact is paused: {}",
                contact.pause_reason.as_deref().unwrap_or("blocked by Meta")
            ));
        }
        if contact.outbound_since_inbound >= 1 || ctx.pending_outbound > 0 {
            return Err("one message at a time: wait for a reply before sending another".into());
        }
    } else if ctx.pending_outbound > 0 {
        return Err("one message at a time: wait for a reply before sending another".into());
    }
    let open = window_open(ctx.contact.and_then(|c| c.last_inbound_at), ctx.now);
    if !ctx.is_template {
        if !open {
            return Err("outside the 24 hour window: only a template can be sent".into());
        }
        return Ok(SendPlan {
            kind: "text",
            new_chat: false,
        });
    }
    let new_chat = !open;
    if new_chat && !ctx.is_owner_admin {
        return Err("new chats need an approved batch".into());
    }
    Ok(SendPlan {
        kind: "template",
        new_chat,
    })
}

/// Template reference of a send request.
#[derive(Debug, Clone)]
pub struct TemplateRef {
    /// Template name.
    pub name: String,
    /// Language code.
    pub language: String,
    /// Body parameters.
    pub params: Vec<String>,
}

/// A validated `47050` command.
#[derive(Debug, Clone)]
pub struct SendCommand {
    /// Idempotency key chosen by the sender.
    pub request_id: Uuid,
    /// Recipient number.
    pub to: Option<String>,
    /// Or the contact's thread root (hex event id).
    pub thread_root: Option<String>,
    /// Free text.
    pub text: Option<String>,
    /// Or a template.
    pub template: Option<TemplateRef>,
}

/// Outcome of a queued send.
#[derive(Debug, PartialEq, Eq)]
pub enum Enqueued {
    /// Queued with this message id: the sender was an owner or admin, who is the approval.
    Queued(Uuid),
    /// An agent's message. It is a draft that never reaches Graph until an owner or admin
    /// approves it.
    Draft(Uuid),
    /// The same `requestId` was already queued: nothing new was created.
    Duplicate,
}

/// Validate a send request and queue it durably. The worker sends it.
pub async fn enqueue_send(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    access: Access,
    sender: &[u8],
    command: &SendCommand,
) -> Result<Enqueued, String> {
    let community = tenant.community();
    let now = Utc::now();
    if command.text.is_some() == command.template.is_some() {
        return Err("send exactly one of text or template".into());
    }
    if command.to.is_some() == command.thread_root.is_some() {
        return Err("name exactly one of to or threadRoot".into());
    }
    let connections = state
        .db
        .whatsapp_list_connections(community)
        .await
        .map_err(|error| error.to_string())?;
    if connections.is_empty() {
        return Err("no WhatsApp number is connected".into());
    }
    let wa_id = match (&command.to, &command.thread_root) {
        (Some(to), _) => {
            normalize_wa_id(to).ok_or_else(|| "that is not a phone number".to_string())?
        }
        (None, Some(root)) => {
            let root_bytes =
                hex::decode(root).map_err(|_| "threadRoot must be a hex event id".to_string())?;
            state
                .db
                .whatsapp_get_contact_by_thread(community, &root_bytes)
                .await
                .map_err(|error| error.to_string())?
                .map(|contact| contact.wa_id)
                .ok_or_else(|| "that thread is not a WhatsApp contact".to_string())?
        }
        (None, None) => return Err("name exactly one of to or threadRoot".into()),
    };
    let settings = state
        .db
        .whatsapp_ensure_settings(community)
        .await
        .map_err(|error| error.to_string())?;
    let contact = state
        .db
        .whatsapp_ensure_contact(community, &wa_id, None)
        .await
        .map_err(|error| error.to_string())?;
    let mut lead_lookup = None;
    let contact = link_contact_for_sender(state, tenant, contact, &mut lead_lookup).await?;
    let pending = state
        .db
        .whatsapp_count_pending_outbound(community, &wa_id)
        .await
        .map_err(|error| error.to_string())?;
    let safety = state
        .db
        .whatsapp_send_safety(community, &wa_id, contact.lead_id.as_deref())
        .await
        .map_err(|error| error.to_string())?;
    // The company only counts as paused when the owner paused everything or no number can send.
    // A paused number alone never refuses a send: the row waits for it.
    let pause = company_pause_reason(&settings, &connections);
    let plan = check_send(&SendContext {
        contact: Some(&contact),
        send_paused: pause.is_some(),
        pause_reason: pause.as_deref(),
        pending_outbound: pending,
        now,
        is_owner_admin: access.is_owner_admin(),
        is_template: command.template.is_some(),
        safety: safety.as_ref(),
    })?;

    let (kind, body, template_name, template_language, params) =
        match (&command.text, &command.template) {
            (Some(text), None) => {
                let text = text.trim();
                if text.is_empty() || text.chars().count() > MAX_TEXT_CHARS {
                    return Err(format!(
                        "text must be 1 through {MAX_TEXT_CHARS} characters"
                    ));
                }
                ("text", text.to_string(), None, None, serde_json::json!([]))
            }
            (None, Some(template)) => {
                let stored = state
                    .db
                    .whatsapp_find_template(community, &template.name, &template.language)
                    .await
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| {
                        format!(
                            "template {} ({}) is not approved",
                            template.name, template.language
                        )
                    })?;
                let body = render_template(&stored.body, &template.params)?;
                (
                    "template",
                    body,
                    Some(stored.name.clone()),
                    Some(stored.language.clone()),
                    serde_json::json!(template.params),
                )
            }
            _ => return Err("send exactly one of text or template".into()),
        };

    state
        .db
        .whatsapp_set_owner_if_unowned(community, &wa_id, sender)
        .await
        .map_err(|error| error.to_string())?;
    let message = NewOutboundMessage {
        id: Uuid::new_v4(),
        wa_id,
        kind: kind.to_string(),
        body,
        template_name,
        template_language,
        params,
        state: initial_state(access).to_string(),
        idempotency_key: format!("{SEND_REQUEST_IDEMPOTENCY_PREFIX}{}", command.request_id),
        batch_id: None,
        batch_idx: None,
        new_chat: plan.new_chat,
        sender_pubkey: sender.to_vec(),
    };
    match state
        .db
        .whatsapp_insert_outbound(community, &message)
        .await
        .map_err(|error| error.to_string())?
    {
        Some(id) if message.state == "draft" => {
            // Show the draft in the contact's thread so the owner can decide it there. A
            // failed post is retried by `repair_unposted`; the draft itself is already durable.
            if let (Some(channel_id), Ok(Some(stored)), Ok(Some(contact))) = (
                settings.outreach_channel_id,
                state.db.whatsapp_get_message(community, id).await,
                state
                    .db
                    .whatsapp_get_contact(community, &message.wa_id)
                    .await,
            ) {
                if let Err(error) =
                    channel::post_for_message(state, tenant, channel_id, &contact, &stored).await
                {
                    tracing::warn!(%community, "whatsapp draft post failed, will retry: {error}");
                }
            }
            Ok(Enqueued::Draft(id))
        }
        Some(id) => Ok(Enqueued::Queued(id)),
        None => Ok(Enqueued::Duplicate),
    }
}

/// Initial state of a send request. An owner or admin typing in Colony is the approval, so
/// their message is queued at once. Every agent message is a draft: the sender only reads
/// `queued` and `ready` rows, so a draft never reaches Graph before an owner decides it.
pub fn initial_state(access: Access) -> &'static str {
    if access.is_owner_admin() {
        "queued"
    } else {
        "draft"
    }
}

/// Graph request for one stored outbound message.
pub fn build_request(message: &WhatsappMessage) -> Result<SendRequest, String> {
    if message.kind == "template" {
        let name = message
            .template_name
            .clone()
            .ok_or_else(|| "template message has no template name".to_string())?;
        let language = message
            .template_language
            .clone()
            .ok_or_else(|| "template message has no language".to_string())?;
        let params = stored_template_params(&message.params);
        Ok(SendRequest::Template {
            to: message.wa_id.clone(),
            name,
            language,
            params,
        })
    } else {
        Ok(SendRequest::Text {
            to: message.wa_id.clone(),
            body: message.body.clone(),
        })
    }
}

/// Link an unlinked contact from one already-loaded authoritative phone snapshot.
///
/// The conditional write and reload make a concurrent first writer authoritative. The helper
/// never changes the WhatsApp profile name or an existing business link.
async fn link_contact_from_lookup(
    state: &Arc<AppState>,
    community: CommunityId,
    contact: WhatsappContact,
    lookup: &LeadPhoneLookup,
) -> Result<WhatsappContact, String> {
    let LeadPhoneMatch::Unique(lead_id) = lookup.find_lead_by_phone(&contact.wa_id) else {
        return Ok(contact);
    };
    if contact.lead_id.is_some() {
        return Ok(contact);
    }
    state
        .db
        .whatsapp_set_lead(community, &contact.wa_id, &lead_id)
        .await
        .map_err(|error| format!("contact lead link failed: {error}"))?;
    state
        .db
        .whatsapp_get_contact(community, &contact.wa_id)
        .await
        .map_err(|error| format!("linked contact reload failed: {error}"))?
        .ok_or_else(|| "linked WhatsApp contact vanished".to_string())
}

/// Resolve an unlinked contact while lazily sharing one bounded snapshot through a sender pass.
async fn link_contact_for_sender(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    contact: WhatsappContact,
    lookup: &mut Option<LeadPhoneLookup>,
) -> Result<WhatsappContact, String> {
    if contact.lead_id.is_some() {
        return Ok(contact);
    }
    if lookup.is_none() {
        *lookup = Some(load_lead_phone_lookup(state, tenant).await?);
    }
    let Some(lookup) = lookup.as_ref() else {
        return Err("contact lead lookup was not initialized".into());
    };
    link_contact_from_lookup(state, tenant.community(), contact, lookup).await
}

/// Advance one bounded durable page of legacy contacts that were created without a lead id.
///
/// No-match and ambiguous rows receive a retry timestamp. A resolver or database failure
/// propagates before the current row is acknowledged, so it stays due after a restart.
async fn backfill_contact_leads(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    now: DateTime<Utc>,
) -> Result<Option<LeadPhoneLookup>, String> {
    let community = tenant.community();
    let wa_ids = state
        .db
        .whatsapp_list_contacts_needing_lead_link(
            community,
            now - CONTACT_LEAD_LINK_RETRY,
            CONTACT_LEAD_LINKS_PER_TICK,
        )
        .await
        .map_err(|error| format!("contact lead backfill lookup failed: {error}"))?;
    if wa_ids.is_empty() {
        return Ok(None);
    }

    let lookup = load_lead_phone_lookup(state, tenant).await?;
    let mut linked = 0usize;
    let mut unmatched = 0usize;
    let mut ambiguous = 0usize;
    for wa_id in &wa_ids {
        match lookup.find_lead_by_phone(wa_id) {
            LeadPhoneMatch::Unique(lead_id) => {
                if state
                    .db
                    .whatsapp_set_lead(community, wa_id, &lead_id)
                    .await
                    .map_err(|error| format!("contact lead backfill write failed: {error}"))?
                {
                    linked += 1;
                }
            }
            LeadPhoneMatch::None => {
                if state
                    .db
                    .whatsapp_mark_lead_link_checked(community, wa_id, now)
                    .await
                    .map_err(|error| {
                        format!("contact lead backfill acknowledgement failed: {error}")
                    })?
                {
                    unmatched += 1;
                }
            }
            LeadPhoneMatch::Ambiguous => {
                if state
                    .db
                    .whatsapp_mark_lead_link_checked(community, wa_id, now)
                    .await
                    .map_err(|error| {
                        format!("contact lead backfill acknowledgement failed: {error}")
                    })?
                {
                    ambiguous += 1;
                }
            }
        }
    }
    tracing::info!(
        %community,
        checked = wa_ids.len(),
        linked,
        unmatched,
        ambiguous,
        "whatsapp contact lead backfill completed"
    );
    Ok(Some(lookup))
}

/// Run the sender forever.
pub async fn run(state: Arc<AppState>) {
    let mut last_phone_refresh: HashMap<CommunityId, DateTime<Utc>> = HashMap::new();
    let mut last_template_sync: HashMap<CommunityId, DateTime<Utc>> = HashMap::new();
    tracing::info!("WhatsApp sender started");
    loop {
        if let Err(error) = tick(
            &state,
            Utc::now(),
            &mut last_phone_refresh,
            &mut last_template_sync,
        )
        .await
        {
            tracing::error!("whatsapp sender tick failed: {error}");
        }
        tokio::time::sleep(TICK).await;
    }
}

/// One pass over every connected company.
pub async fn tick(
    state: &Arc<AppState>,
    now: DateTime<Utc>,
    last_phone_refresh: &mut HashMap<CommunityId, DateTime<Utc>>,
    last_template_sync: &mut HashMap<CommunityId, DateTime<Utc>>,
) -> Result<(), String> {
    let expired = state
        .db
        .whatsapp_expire_leases(now)
        .await
        .map_err(|error| format!("lease expiry failed: {error}"))?;
    for (community, message) in expired {
        if let Ok(Some(host)) = state.db.lookup_community_host(community).await {
            let tenant = TenantContext::resolved(community, host);
            channel::post_notice(
                state,
                &tenant,
                "unconfirmed",
                &format!(
                    "The send to {} was not confirmed and will NOT be sent again. Check the phone before retrying.",
                    e164(&message.wa_id)
                ),
            )
            .await;
        }
    }
    let communities = state
        .db
        .whatsapp_list_connected_communities()
        .await
        .map_err(|error| format!("connection list failed: {error}"))?;
    for community in communities {
        if let Err(error) = process_community(state, community, now).await {
            tracing::warn!(%community, "whatsapp company pass failed: {error}");
        }
        let Ok(Some(host)) = state.db.lookup_community_host(community).await else {
            continue;
        };
        let tenant = TenantContext::resolved(community, host);
        if last_phone_refresh
            .get(&community)
            .is_none_or(|last| now - *last >= PHONE_REFRESH_EVERY)
        {
            last_phone_refresh.insert(community, now);
            if let Err(error) = refresh_phone_info(state, &tenant).await {
                tracing::warn!(%community, "whatsapp phone refresh failed: {error}");
            }
        }
        if last_template_sync
            .get(&community)
            .is_none_or(|last| now - *last >= TEMPLATE_RESYNC_EVERY)
        {
            last_template_sync.insert(community, now);
            if let Err(error) = sync_templates(state, &tenant).await {
                tracing::warn!(%community, "whatsapp template resync failed: {error}");
            }
        }
    }
    Ok(())
}

/// What to do with one due row, given the company's numbers.
#[derive(Debug)]
pub enum NumberDecision<'a> {
    /// These numbers may carry it, the best first. The sender sends from the first one whose
    /// own pacing allows it right now.
    Use(Vec<&'a WhatsappConnection>),
    /// No number can send it right now. It stays queued and nothing else waits for it.
    Wait,
    /// It can never go out as it is. The plain reason is shown on the row.
    Skip(String),
}

impl PartialEq for NumberDecision<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Use(a), Self::Use(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.id == b.id)
            }
            (Self::Wait, Self::Wait) => true,
            (Self::Skip(a), Self::Skip(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for NumberDecision<'_> {}

/// New chats a number may still start today.
pub fn chats_left(connection: &WhatsappConnection, new_chats_today: &HashMap<Uuid, i64>) -> i64 {
    i64::from(connection.daily_new_chat_cap)
        - new_chats_today.get(&connection.id).copied().unwrap_or(0)
}

/// Rank the numbers a due row may leave from.
///
/// * A contact that talks to a number (and that number still exists) is served only by that
///   number. While it is paused or failed in this pass the row waits.
/// * A contact without a number may go from any sending number whose WhatsApp account has the
///   row's template approved. A number that used its own daily cap takes no new chat, and the
///   number with the MOST chats left today comes first; a tie goes to the oldest number.
/// * A template only leaves from a number whose account has it. A template no connected account
///   has (or that the contact's own number lacks) is skipped with a reason instead of waiting
///   for ever.
///
/// `template_wabas` holds `(waba_id, name, language)` of every stored template, `blocked` the
/// numbers that were refused during this pass.
pub fn choose_number<'a>(
    connections: &'a [WhatsappConnection],
    pinned: Option<Uuid>,
    template: Option<(&str, &str)>,
    template_wabas: &HashSet<(String, String, String)>,
    new_chats_today: &HashMap<Uuid, i64>,
    blocked: &HashSet<Uuid>,
    new_chat: bool,
) -> NumberDecision<'a> {
    let has_template = |connection: &WhatsappConnection| {
        template.is_none_or(|(name, language)| {
            template_wabas.contains(&(
                connection.waba_id.clone(),
                name.to_string(),
                language.to_string(),
            ))
        })
    };
    let template_name = template.map_or("", |(name, _)| name);
    if let Some(own) = pinned.and_then(|id| connections.iter().find(|c| c.id == id)) {
        if !has_template(own) {
            return NumberDecision::Skip(format!(
                "template {template_name} is not approved on the WhatsApp account of this contact's number"
            ));
        }
        return if own.can_send() && !blocked.contains(&own.id) {
            NumberDecision::Use(vec![own])
        } else {
            NumberDecision::Wait
        };
    }
    if !connections.iter().any(&has_template) {
        return NumberDecision::Skip(format!(
            "template {template_name} is not approved on any connected WhatsApp account"
        ));
    }
    let mut candidates: Vec<&WhatsappConnection> = connections
        .iter()
        .filter(|c| {
            has_template(c)
                && c.can_send()
                && !blocked.contains(&c.id)
                && (!new_chat || chats_left(c, new_chats_today) > 0)
        })
        .collect();
    candidates.sort_by_key(|c| {
        (
            std::cmp::Reverse(chats_left(c, new_chats_today)),
            c.created_at,
        )
    });
    if candidates.is_empty() {
        NumberDecision::Wait
    } else {
        NumberDecision::Use(candidates)
    }
}

/// Send what is due for one company.
pub async fn process_community(
    state: &Arc<AppState>,
    community: CommunityId,
    now: DateTime<Utc>,
) -> Result<(), String> {
    let host = state
        .db
        .lookup_community_host(community)
        .await
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "community is gone".to_string())?;
    let tenant = TenantContext::resolved(community, host);
    let settings = state
        .db
        .whatsapp_ensure_settings(community)
        .await
        .map_err(|error| error.to_string())?;
    let connections = state
        .db
        .whatsapp_list_connections(community)
        .await
        .map_err(|error| error.to_string())?;
    if connections.is_empty() {
        return Ok(());
    }

    repair_unposted(state, &tenant, settings.outreach_channel_id, now).await;
    // Inbound pictures, stickers and voice notes whose first download did not finish, and the
    // link for messages that were posted before their file arrived. Receiving never waits on
    // the send pause, so this runs before the pause check below.
    super::media::repair(
        state,
        &tenant,
        &connections,
        settings.outreach_channel_id,
        now,
    )
    .await;

    for batch_id in state
        .db
        .whatsapp_complete_finished_batches(community)
        .await
        .map_err(|error| error.to_string())?
    {
        channel::post_notice(
            state,
            &tenant,
            "batch_completed",
            &format!("Batch {batch_id} is finished."),
        )
        .await;
    }
    if let Err(error) = state
        .db
        .whatsapp_release_due_contact_retries(community, "131049", now)
        .await
    {
        tracing::warn!(%community, "whatsapp delayed-contact retry release failed: {error}");
    }
    let mut lead_lookup = backfill_contact_leads(state, &tenant, now).await?;
    if settings.send_paused || !connections.iter().any(WhatsappConnection::can_send) {
        return Ok(());
    }
    let Some(kek) = state.config.accounts.account_kek() else {
        return Ok(());
    };
    let template_wabas: HashSet<(String, String, String)> = state
        .db
        .whatsapp_list_template_wabas(community)
        .await
        .map_err(|error| error.to_string())?
        .into_iter()
        .collect();
    let mut new_chats_today = state
        .db
        .whatsapp_count_new_chats_by_number_since(community, sast_day_start(now))
        .await
        .map_err(|error| error.to_string())?;
    // Each number paces itself: its own cap, its own count for the day, its own last new chat.
    let mut last_new_chat = state
        .db
        .whatsapp_last_new_chat_by_number(community)
        .await
        .map_err(|error| error.to_string())?;
    // Numbers Meta refused during this pass. Their rows wait for the next pass; every other
    // number keeps sending.
    let mut blocked: HashSet<Uuid> = HashSet::new();
    let mut tokens: HashMap<Uuid, zeroize::Zeroizing<String>> = HashMap::new();

    let sendable = state
        .db
        .whatsapp_list_sendable(community, SENDABLE_PER_TICK)
        .await
        .map_err(|error| error.to_string())?;
    for message in sendable {
        let Some(contact) = state
            .db
            .whatsapp_get_contact(community, &message.wa_id)
            .await
            .map_err(|error| error.to_string())?
        else {
            continue;
        };
        let contact = link_contact_for_sender(state, &tenant, contact, &mut lead_lookup).await?;
        if let Some(at) = contact.opted_out_at {
            skip(
                state,
                community,
                &message,
                &format!("contact opted out on {}", at.format("%Y-%m-%d")),
            )
            .await;
            continue;
        }
        if contact.paused_at.is_some() {
            skip(state, community, &message, "contact is paused").await;
            continue;
        }
        let safety = state
            .db
            .whatsapp_send_safety(community, &message.wa_id, contact.lead_id.as_deref())
            .await
            .map_err(|error| error.to_string())?;
        if let Some(safety) = safety.as_ref() {
            skip(state, community, &message, &safety_refusal(safety)).await;
            continue;
        }
        let template = message
            .template_name
            .as_deref()
            .zip(message.template_language.as_deref())
            .filter(|_| message.kind == "template");
        let candidates = match choose_number(
            &connections,
            contact.connection_id,
            template,
            &template_wabas,
            &new_chats_today,
            &blocked,
            message.new_chat,
        ) {
            NumberDecision::Use(candidates) => candidates,
            NumberDecision::Wait => continue,
            NumberDecision::Skip(reason) => {
                skip(state, community, &message, &reason).await;
                continue;
            }
        };
        let number = if message.new_chat {
            // A row the owner released with `send_now` skips the window and the gap. Every
            // number is paced by its own cap and its own gap, so the row goes from the first
            // candidate whose own pacing allows it now.
            let released = message.send_after.is_some();
            let mut found = None;
            for candidate in candidates {
                let sent_today = new_chats_today.get(&candidate.id).copied().unwrap_or(0);
                let decision = if released {
                    decide_owner_send_now(now, sent_today, candidate.daily_new_chat_cap)
                } else {
                    paced_new_chat_decision(
                        now,
                        last_new_chat.get(&candidate.id).copied(),
                        sent_today,
                        candidate.daily_new_chat_cap,
                        &message.id,
                    )
                };
                if decision == NewChatDecision::SendNow {
                    found = Some(candidate);
                    break;
                }
            }
            match found {
                Some(number) => number,
                None => continue,
            }
        } else {
            if message.kind == "text" && !window_open(contact.last_inbound_at, now) {
                skip(
                    state,
                    community,
                    &message,
                    "the 24 hour window closed before the message was sent",
                )
                .await;
                continue;
            }
            match candidates.first() {
                Some(number) => *number,
                None => continue,
            }
        };

        let request = match build_request(&message) {
            Ok(request) => request,
            Err(reason) => {
                skip(state, community, &message, &reason).await;
                continue;
            }
        };
        let token: &str = match tokens.entry(number.id) {
            Entry::Occupied(entry) => entry.into_mut().as_str(),
            Entry::Vacant(entry) => match open_access_token(kek, *community.as_uuid(), number) {
                Ok(token) => entry.insert(token).as_str(),
                Err(error) => {
                    tracing::warn!(%community, connection = %number.id, "whatsapp number token unavailable: {error}");
                    blocked.insert(number.id);
                    continue;
                }
            },
        };
        let lease = Uuid::new_v4();
        let claimed = state
            .db
            .whatsapp_claim_message(
                community,
                message.id,
                number.id,
                lease,
                now + Duration::seconds(LEASE_SECS),
                now,
            )
            .await
            .map_err(|error| error.to_string())?;
        if !claimed {
            continue;
        }
        if message.new_chat {
            // Even a refused attempt paces the number, as it always did.
            last_new_chat.insert(number.id, now);
        }
        match state
            .whatsapp_graph
            .send(token, &number.phone_number_id, &request)
            .await
        {
            Ok(wamid) => {
                match state
                    .db
                    .whatsapp_complete_send(community, &message, lease, &wamid, now)
                    .await
                {
                    Ok(true) => {}
                    Ok(false) => {
                        tracing::error!(%community, message = %message.id, "whatsapp send record lost its lease")
                    }
                    // The lease stays; it expires into `unconfirmed` and is never resent.
                    Err(error) => {
                        tracing::error!(%community, message = %message.id, "whatsapp send record failed: {error}")
                    }
                }
                if message.new_chat {
                    *new_chats_today.entry(number.id).or_insert(0) += 1;
                }
            }
            Err(GraphError::Rejected {
                code,
                message: text,
                ..
            }) => {
                let code_text = code.map(|c| c.to_string()).unwrap_or_default();
                let kind = code
                    .map(classify_failure_code)
                    .unwrap_or(FailureKind::Other);
                if let FailureKind::Account(failure) = kind {
                    match state
                        .db
                        .whatsapp_fail_send_and_pause_account(
                            community,
                            &WhatsappAccountFailure {
                                message_id: message.id,
                                lease_token: lease,
                                error_code: &code_text,
                                error_text: &text,
                                pause_reason: failure.health_title(),
                                at: now,
                            },
                        )
                        .await
                    {
                        Ok(outcome) if outcome.became_unhealthy => {
                            let account_codes = account_retry_error_codes();
                            let waiting = state
                                .db
                                .whatsapp_count_account_health_waiting(community, &account_codes)
                                .await
                                .unwrap_or(0);
                            channel::post_owner_notice(
                                state,
                                &tenant,
                                "account_sending_paused",
                                &failure.health_banner(waiting),
                            )
                            .await;
                        }
                        Ok(_) => {}
                        Err(error) => {
                            tracing::error!(%community, "whatsapp account failure record failed: {error}");
                        }
                    }
                    // Meta says this number cannot make business sends. Stop using it for the
                    // rest of this pass even if recording the fence failed, rather than
                    // intentionally burning its queue. The other numbers keep sending.
                    blocked.insert(number.id);
                    continue;
                }
                if let Err(error) = state
                    .db
                    .whatsapp_fail_send(community, message.id, lease, &code_text, &text)
                    .await
                {
                    tracing::error!(%community, "whatsapp failure record failed: {error}");
                }
                handle_failure(state, &tenant, &message, Some(number), code, &text).await;
                if matches!(kind, FailureKind::TokenExpired) {
                    blocked.insert(number.id);
                    continue;
                }
            }
            Err(GraphError::Unavailable(reason)) => {
                // Outcome unknown: the lease expires into `unconfirmed`. Stop this pass.
                tracing::warn!(%community, message = %message.id, "whatsapp send outcome unknown: {reason}");
                break;
            }
        }
    }
    Ok(())
}

async fn skip(
    state: &Arc<AppState>,
    community: CommunityId,
    message: &WhatsappMessage,
    reason: &str,
) {
    if let Err(error) = state
        .db
        .whatsapp_skip_message(community, message.id, reason)
        .await
    {
        tracing::warn!(%community, "whatsapp skip record failed: {error}");
    }
}

/// React to a Meta refusal of a send.
pub async fn handle_failure(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    message: &WhatsappMessage,
    connection: Option<&WhatsappConnection>,
    code: Option<i64>,
    text: &str,
) {
    let community = tenant.community();
    let kind = code
        .map(classify_failure_code)
        .unwrap_or(FailureKind::Other);
    match kind {
        FailureKind::Account(_) => {
            // The sender and webhook paths persist the account fence atomically with the failed
            // message. Keeping this arm explicit prevents a future caller from treating it as a
            // contact pause or generic notice.
        }
        FailureKind::TokenExpired => {
            // The refusal belongs to the number that carried the message.
            if let Some(connection) = connection {
                note_token_expired(state, tenant, connection).await;
            }
        }
        FailureKind::ContactBlocked => {
            let newly = state
                .db
                .whatsapp_pause_contact(
                    community,
                    &message.wa_id,
                    &format!("Meta error {}", code.unwrap_or_default()),
                    Utc::now(),
                )
                .await
                .unwrap_or(false);
            if newly {
                channel::post_notice(
                    state,
                    tenant,
                    "contact_paused",
                    &format!(
                        "Meta blocked a send to {} (error {}). The contact is paused and nothing more will be sent to them.",
                        e164(&message.wa_id),
                        code.unwrap_or_default()
                    ),
                )
                .await;
            }
        }
        FailureKind::TemplateUnavailable => {
            let name = message.template_name.clone().unwrap_or_default();
            let _ = state
                .db
                .whatsapp_set_issue(
                    community,
                    "template_paused",
                    &format!("Template {name} is paused or disabled."),
                    Utc::now(),
                )
                .await;
            channel::post_notice(
                state,
                tenant,
                "template_paused",
                &format!("Template {name} is paused or disabled by Meta."),
            )
            .await;
        }
        FailureKind::Other => {
            channel::post_notice(
                state,
                tenant,
                "send_failed",
                &format!(
                    "A send to {} failed: {}",
                    e164(&message.wa_id),
                    text.chars().take(200).collect::<String>()
                ),
            )
            .await;
        }
    }
}

/// Retry the Colony posts that failed after the message was stored or sent. A row that fails
/// again backs off (5 s doubling to 1 h) and is dropped from the loop after
/// `POST_MAX_ATTEMPTS` (24) failures, so one permanent refusal cannot starve the rows behind it
/// or retry for ever. The message stays in the database and in the thread API either way.
pub async fn repair_unposted(
    state: &Arc<AppState>,
    tenant: &TenantContext,
    channel_id: Option<Uuid>,
    now: DateTime<Utc>,
) {
    let Some(channel_id) = channel_id else {
        return;
    };
    let community = tenant.community();
    let drafts = match state
        .db
        .whatsapp_list_unposted_drafts(community, UNPOSTED_PER_TICK, now)
        .await
    {
        Ok(drafts) => drafts,
        Err(error) => {
            tracing::warn!(%community, "whatsapp unposted draft lookup failed: {error}");
            Vec::new()
        }
    };
    for message in drafts {
        let Ok(Some(contact)) = state
            .db
            .whatsapp_get_contact(community, &message.wa_id)
            .await
        else {
            continue;
        };
        if let Err(error) =
            channel::post_for_message(state, tenant, channel_id, &contact, &message).await
        {
            tracing::warn!(%community, message = %message.id, "whatsapp draft post retry failed: {error}");
            note_post_failure(state, community, &message, now).await;
        }
    }
    let pending = match state
        .db
        .whatsapp_list_unposted(community, UNPOSTED_PER_TICK, now)
        .await
    {
        Ok(pending) => pending,
        Err(error) => {
            tracing::warn!(%community, "whatsapp unposted lookup failed: {error}");
            return;
        }
    };
    for message in pending {
        let Ok(Some(contact)) = state
            .db
            .whatsapp_get_contact(community, &message.wa_id)
            .await
        else {
            continue;
        };
        if let Err(error) =
            channel::post_for_message(state, tenant, channel_id, &contact, &message).await
        {
            tracing::warn!(%community, message = %message.id, "whatsapp post retry failed: {error}");
            note_post_failure(state, community, &message, now).await;
        }
    }
}

/// Schedule the next retry of a failed Colony post, or give up after the last attempt. A
/// failure to record is logged and the row is simply tried again on the next pass.
async fn note_post_failure(
    state: &Arc<AppState>,
    community: CommunityId,
    message: &WhatsappMessage,
    now: DateTime<Utc>,
) {
    match state
        .db
        .whatsapp_note_post_failure(community, message.id, now)
        .await
    {
        Ok((attempts, true)) => {
            tracing::error!(%community, message = %message.id, attempts, "whatsapp post gave up: the message stays in the thread API but has no Colony message");
        }
        Ok(_) => {}
        Err(error) => {
            tracing::warn!(%community, message = %message.id, "whatsapp post failure record failed: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 10, 29, 10, 0, 0)
            .single()
            .expect("time")
    }

    fn contact() -> WhatsappContact {
        WhatsappContact {
            wa_id: "27821234567".into(),
            display_name: "Thabo".into(),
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
            created_at: now() - Duration::days(3),
            connection_id: None,
        }
    }

    fn ctx<'a>(
        contact: Option<&'a WhatsappContact>,
        is_template: bool,
        is_owner_admin: bool,
    ) -> SendContext<'a> {
        SendContext {
            contact,
            send_paused: false,
            pause_reason: None,
            pending_outbound: 0,
            now: now(),
            is_owner_admin,
            is_template,
            safety: None,
        }
    }

    #[test]
    fn free_text_needs_an_open_window() {
        let mut c = contact();
        assert!(check_send(&ctx(Some(&c), false, true))
            .unwrap_err()
            .contains("24 hour window"));
        assert!(check_send(&ctx(None, false, true)).is_err());
        c.last_inbound_at = Some(now() - Duration::hours(23));
        assert_eq!(
            check_send(&ctx(Some(&c), false, false)),
            Ok(SendPlan {
                kind: "text",
                new_chat: false
            })
        );
        c.last_inbound_at = Some(now() - Duration::hours(25));
        assert!(check_send(&ctx(Some(&c), false, true)).is_err());
    }

    #[test]
    fn templates_to_new_chats_need_a_batch_unless_owner_or_admin() {
        let c = contact();
        assert_eq!(
            check_send(&ctx(Some(&c), true, false)).unwrap_err(),
            "new chats need an approved batch"
        );
        assert_eq!(
            check_send(&ctx(Some(&c), true, true)),
            Ok(SendPlan {
                kind: "template",
                new_chat: true
            })
        );
        let mut open = contact();
        open.last_inbound_at = Some(now() - Duration::hours(1));
        assert_eq!(
            check_send(&ctx(Some(&open), true, false)),
            Ok(SendPlan {
                kind: "template",
                new_chat: false
            })
        );
    }

    #[test]
    fn opted_out_and_paused_contacts_are_refused_with_the_reason() {
        let mut c = contact();
        c.opted_out_at = Some(now() - Duration::days(1));
        let refusal = check_send(&ctx(Some(&c), true, true)).unwrap_err();
        assert!(
            refusal.starts_with("contact opted out on 2026-10-28"),
            "{refusal}"
        );
        let mut paused = contact();
        paused.paused_at = Some(now());
        paused.pause_reason = Some("Meta error 131049".into());
        assert!(check_send(&ctx(Some(&paused), true, true))
            .unwrap_err()
            .contains("131049"));
    }

    #[test]
    fn a_business_or_never_contact_safety_hold_refuses_every_send_shape() {
        let c = contact();
        for safety in [
            WhatsappSendSafety {
                scope: "never_contact".into(),
                reason: "owner requested no contact".into(),
                matched_rule: None,
                business_id: None,
            },
            WhatsappSendSafety {
                scope: "business_stop".into(),
                reason: "contact opted out".into(),
                matched_rule: Some("en_stop".into()),
                business_id: Some("business-1".into()),
            },
        ] {
            let mut context = ctx(Some(&c), true, true);
            context.safety = Some(&safety);
            assert!(
                check_send(&context).is_err(),
                "{} must prevent this send",
                safety.scope
            );
        }
    }

    #[test]
    fn a_business_stop_has_no_owner_reply_exception() {
        // GUARD: legacy reply rows are filtered by `whatsapp_send_safety`, but if a business
        // safety fence reaches this production send-rule seam it must refuse every owner send.
        // Reintroducing the removed inbound-reply exception makes this open-window owner text
        // assertion pass instead of refusing it.
        let mut open = contact();
        open.last_inbound_at = Some(now() - Duration::hours(1));
        let inbound_reply_stop = WhatsappSendSafety {
            scope: "business_stop".into(),
            reason: "inbound reply received".into(),
            matched_rule: None,
            business_id: Some("business-1".into()),
        };

        let mut owner_text = ctx(Some(&open), false, true);
        owner_text.safety = Some(&inbound_reply_stop);
        assert_eq!(
            check_send(&owner_text),
            Err("outreach stopped for the whole business: inbound reply received".into())
        );
    }

    #[test]
    fn never_two_messages_in_a_row_without_a_reply() {
        let mut c = contact();
        c.last_inbound_at = Some(now() - Duration::hours(1));
        c.outbound_since_inbound = 1;
        assert!(check_send(&ctx(Some(&c), false, true))
            .unwrap_err()
            .contains("one message at a time"));
        c.outbound_since_inbound = 0;
        let mut queued = ctx(Some(&c), false, true);
        queued.pending_outbound = 1;
        assert!(check_send(&queued)
            .unwrap_err()
            .contains("one message at a time"));
    }

    #[test]
    fn only_an_owner_or_admin_message_is_queued_at_once() {
        // GUARD: every agent message starts as a draft the sender never reads.
        assert_eq!(initial_state(Access::OwnerAdmin), "queued");
        assert_eq!(initial_state(Access::Outreach), "draft");
        assert_eq!(initial_state(Access::Member), "draft");
    }

    #[test]
    fn sender_uses_the_cap_aware_new_chat_decision() {
        // GUARD: this invokes the same `decide_new_chat` call the sender loop uses. Restoring
        // the old fixed row gap would wait well past this cap-aware due time.
        let start = Utc
            .with_ymd_and_hms(2026, 10, 29, 6, 0, 0)
            .single()
            .expect("test time");
        let row_id = Uuid::from_bytes([0, 0, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        let due = start + Duration::seconds(72);
        assert_eq!(
            paced_new_chat_decision(start, None, 0, 500, &row_id),
            NewChatDecision::SendNow
        );
        assert_eq!(
            paced_new_chat_decision(due - Duration::seconds(1), Some(start), 1, 500, &row_id),
            NewChatDecision::WaitUntil(due)
        );
    }

    #[test]
    fn a_paused_company_sends_nothing() {
        let c = contact();
        let mut paused = ctx(Some(&c), true, true);
        paused.send_paused = true;
        paused.pause_reason = Some("Quality rating is RED. Sending stopped.");
        assert!(check_send(&paused)
            .unwrap_err()
            .contains("Quality rating is RED"));
    }

    #[test]
    fn graph_requests_are_built_from_stored_messages() {
        let mut message = WhatsappMessage {
            id: Uuid::nil(),
            wa_id: "27821234567".into(),
            direction: "out".into(),
            kind: "template".into(),
            body: "Hi Thabo".into(),
            template_name: Some("intro".into()),
            template_language: Some("en".into()),
            params: serde_json::json!(["Thabo"]),
            state: "ready".into(),
            skip_reason: None,
            wamid: None,
            error_code: None,
            error_text: None,
            event_id: None,
            batch_id: None,
            batch_idx: None,
            new_chat: true,
            send_after: None,
            sender_pubkey: None,
            sent_at: None,
            created_at: now(),
        };
        assert_eq!(
            build_request(&message),
            Ok(SendRequest::Template {
                to: "27821234567".into(),
                name: "intro".into(),
                language: "en".into(),
                params: vec!["Thabo".into()],
            })
        );
        message.kind = "text".into();
        assert_eq!(
            build_request(&message),
            Ok(SendRequest::Text {
                to: "27821234567".into(),
                body: "Hi Thabo".into()
            })
        );
        message.kind = "template".into();
        message.template_name = None;
        assert!(build_request(&message).is_err());
    }

    fn number(waba: &str, created_offset_secs: i64) -> WhatsappConnection {
        WhatsappConnection {
            id: Uuid::new_v4(),
            phone_number_id: Uuid::new_v4().simple().to_string(),
            waba_id: waba.into(),
            display_phone_number: None,
            verified_name: None,
            quality_rating: "GREEN".into(),
            phone_status: Some("CONNECTED".into()),
            kek_id: "kek".into(),
            sealed_token: vec![],
            token_nonce: vec![0; 12],
            sealed_app_secret: vec![],
            app_secret_nonce: vec![0; 12],
            verify_token_hash: vec![0; 32],
            created_by: vec![0; 32],
            created_at: now() + Duration::seconds(created_offset_secs),
            owner_paused: false,
            owner_paused_by: None,
            owner_paused_at: None,
            quality_paused: false,
            meta_paused: false,
            meta_pause_reason: None,
            meta_paused_at: None,
            token_paused: false,
            account_health_code: None,
            account_health_text: None,
            account_health_at: None,
            account_health_resume_requested_at: None,
            health_payment: false,
            health_meta: false,
            health_detail: None,
            daily_new_chat_cap: 30,
        }
    }

    fn wabas(entries: &[(&str, &str, &str)]) -> HashSet<(String, String, String)> {
        entries
            .iter()
            .map(|(waba, name, language)| {
                (waba.to_string(), name.to_string(), language.to_string())
            })
            .collect()
    }

    fn chosen(decision: &NumberDecision<'_>) -> Option<Uuid> {
        match decision {
            NumberDecision::Use(candidates) => candidates.first().map(|number| number.id),
            _ => None,
        }
    }

    fn ranked(decision: &NumberDecision<'_>) -> Vec<Uuid> {
        match decision {
            NumberDecision::Use(candidates) => candidates.iter().map(|number| number.id).collect(),
            _ => Vec::new(),
        }
    }

    #[test]
    fn a_row_without_a_number_goes_to_the_sending_number_with_the_most_chats_left() {
        let numbers = [number("w1", 0), number("w1", 1), number("w1", 2)];
        let none = HashSet::new();
        let blocked = HashSet::new();
        let mut used = HashMap::new();
        used.insert(numbers[0].id, 3);
        used.insert(numbers[1].id, 1);
        let decision = choose_number(&numbers, None, None, &none, &used, &blocked, true);
        assert_eq!(
            ranked(&decision),
            vec![numbers[2].id, numbers[1].id, numbers[0].id],
            "no chats today is the most left, the most used comes last"
        );
        used.insert(numbers[2].id, 1);
        let tie = choose_number(&numbers, None, None, &none, &used, &blocked, true);
        assert_eq!(
            chosen(&tie),
            Some(numbers[1].id),
            "a tie goes to the oldest number"
        );
    }

    #[test]
    fn the_number_with_the_most_left_wins_even_when_it_has_sent_more() {
        // GUARD: ranking is by cap minus sent today, not by sent today alone.
        let mut numbers = [number("w1", 0), number("w1", 1)];
        numbers[0].daily_new_chat_cap = 10;
        numbers[1].daily_new_chat_cap = 100;
        let none = HashSet::new();
        let blocked = HashSet::new();
        let mut used = HashMap::new();
        used.insert(numbers[0].id, 2);
        used.insert(numbers[1].id, 20);
        let decision = choose_number(&numbers, None, None, &none, &used, &blocked, true);
        assert_eq!(
            chosen(&decision),
            Some(numbers[1].id),
            "80 left beats 8 left"
        );
    }

    #[test]
    fn a_number_at_its_cap_takes_no_new_chat_but_still_replies() {
        let mut numbers = [number("w1", 0), number("w1", 1)];
        numbers[0].daily_new_chat_cap = 2;
        let none = HashSet::new();
        let blocked = HashSet::new();
        let mut used = HashMap::new();
        used.insert(numbers[0].id, 2);
        let new_chat = choose_number(&numbers, None, None, &none, &used, &blocked, true);
        assert_eq!(
            ranked(&new_chat),
            vec![numbers[1].id],
            "number 1 is at its cap"
        );
        used.insert(numbers[1].id, 30);
        assert_eq!(
            choose_number(&numbers, None, None, &none, &used, &blocked, true),
            NumberDecision::Wait,
            "every number used its cap: the row waits for tomorrow"
        );
        let reply = choose_number(&numbers, None, None, &none, &used, &blocked, false);
        assert_eq!(
            ranked(&reply).len(),
            2,
            "a reply is not a new chat and never counts to the cap"
        );
    }

    #[test]
    fn a_paused_or_refused_number_is_never_chosen_for_a_new_row() {
        let mut numbers = [number("w1", 0), number("w1", 1)];
        numbers[0].quality_paused = true;
        let none = HashSet::new();
        let used = HashMap::new();
        let mut blocked = HashSet::new();
        let decision = choose_number(&numbers, None, None, &none, &used, &blocked, true);
        assert_eq!(chosen(&decision), Some(numbers[1].id));
        blocked.insert(numbers[1].id);
        assert_eq!(
            choose_number(&numbers, None, None, &none, &used, &blocked, true),
            NumberDecision::Wait,
            "every number is stopped, so the row waits"
        );
    }

    #[test]
    fn a_contact_with_a_number_is_served_only_by_it() {
        let mut numbers = [number("w1", 0), number("w1", 1)];
        let none = HashSet::new();
        let used = HashMap::new();
        let blocked = HashSet::new();
        let decision = choose_number(
            &numbers,
            Some(numbers[1].id),
            None,
            &none,
            &used,
            &blocked,
            true,
        );
        assert_eq!(
            ranked(&decision),
            vec![numbers[1].id],
            "its own number, not the oldest"
        );
        numbers[1].meta_paused = true;
        assert_eq!(
            choose_number(
                &numbers,
                Some(numbers[1].id),
                None,
                &none,
                &used,
                &blocked,
                true
            ),
            NumberDecision::Wait,
            "GUARD: a paused number's contacts wait; they are never moved to another number"
        );
        // A number that no longer exists leaves the contact free to take a new one.
        let decision = choose_number(
            &numbers,
            Some(Uuid::new_v4()),
            None,
            &none,
            &used,
            &blocked,
            true,
        );
        assert_eq!(chosen(&decision), Some(numbers[0].id));
    }

    fn pick<'a>(
        nums: &'a [WhatsappConnection],
        name: &str,
        pinned: Option<Uuid>,
        held: &HashSet<(String, String, String)>,
    ) -> NumberDecision<'a> {
        choose_number(
            nums,
            pinned,
            Some((name, "en")),
            held,
            &HashMap::new(),
            &HashSet::new(),
            true,
        )
    }

    #[test]
    fn a_template_leaves_only_from_a_number_whose_account_has_it() {
        let numbers = [number("w1", 0), number("w2", 1)];
        let held = wabas(&[("w2", "promo", "en"), ("w1", "intro", "en")]);
        let used = HashMap::new();
        let blocked = HashSet::new();
        assert_eq!(
            chosen(&pick(&numbers, "promo", None, &held)),
            Some(numbers[1].id),
            "promo exists only on account w2"
        );
        assert_eq!(
            chosen(&pick(&numbers, "intro", None, &held)),
            Some(numbers[0].id)
        );
        // The contact's own number lacks the template: the row can never go out as it is.
        let lacking = pick(&numbers, "promo", Some(numbers[0].id), &held);
        assert!(matches!(lacking, NumberDecision::Skip(_)), "{lacking:?}");
        // No connected account has it at all.
        let gone = pick(&numbers, "old", None, &held);
        assert!(matches!(gone, NumberDecision::Skip(_)), "{gone:?}");
        // The only account with the template is paused: the row waits instead of failing.
        let mut paused = [number("w1", 0), number("w2", 1)];
        paused[1].token_paused = true;
        assert_eq!(pick(&paused, "promo", None, &held), NumberDecision::Wait);
        // Free text needs no template.
        let text = choose_number(&paused, None, None, &held, &used, &blocked, false);
        assert_eq!(chosen(&text), Some(paused[0].id));
    }
}
