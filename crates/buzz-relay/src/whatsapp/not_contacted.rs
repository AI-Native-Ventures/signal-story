//! Read model for active Outreach-list leads that are ready for their first WhatsApp contact.
//!
//! List membership and prospect details come from the relay-authored business records. The
//! WhatsApp contact, queue, stage, and suppression tables remain the source of truth for history
//! and messageability.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use buzz_core::kind::KIND_OUTREACH_LIST_HEAD;
use buzz_core::outreach_lists::{outreach_list_d_tag, ListStatus};
use buzz_core::tenant::CommunityId;
use buzz_core::whatsapp_stage::{derive_stage, WhatsappStage};
use buzz_core::StoredEvent;
use buzz_db::whatsapp::WhatsappContact;
use buzz_db::EventQuery;

use super::desk;
use super::policy::normalize_wa_id;
use crate::state::AppState;

/// Cards returned by one Not Contacted request. Matching the current Pipeline reveal step keeps
/// this query and its response bounded while the client loads later pages on demand.
pub const PAGE_SIZE: i64 = 50;

const EVENT_PAGE_SIZE: usize = 500;
const MAX_LIST_HEAD_EVENTS: usize = 20_000;
const MAX_LIST_MEMBERSHIPS: usize = 100_000;
const MAX_CANDIDATE_LEADS: usize = 50_000;
const LOOKUP_CHUNK_SIZE: usize = 250;
const FACTS_CHUNK_SIZE: usize = 200;
const MAX_MATCHED_CONTACTS: i64 = 5_000;
const MAX_LIST_NAMES_PER_CARD: usize = 5;

/// An invalid cursor or search is a caller error; every other read failure is retryable.
#[derive(Debug)]
pub enum QueryError {
    /// The request uses an invalid value.
    BadRequest(String),
    /// A backing store failed, so a partial answer must not be returned.
    Internal(String),
}

impl From<String> for QueryError {
    fn from(reason: String) -> Self {
        Self::Internal(reason)
    }
}

/// A single messageable lead represented once by normalized WhatsApp phone.
#[derive(Clone, Debug)]
struct LeadCandidate {
    lead_id: String,
    business_name: String,
    website: Option<String>,
    logo_url: Option<String>,
    place_photo_url: Option<String>,
    phone: Option<String>,
    whatsapp_phone: Option<String>,
    list_names: BTreeSet<String>,
}

/// Several active list leads may share one phone. Keep one card and retain every linked lead id
/// for the history check and every list name for search and the card summary.
#[derive(Clone, Debug)]
struct PhoneCandidate {
    wa_id: String,
    phone: String,
    lead_id: String,
    business_name: String,
    website: Option<String>,
    logo_url: Option<String>,
    place_photo_url: Option<String>,
    business_names: BTreeSet<String>,
    lead_ids: BTreeSet<String>,
    list_names: BTreeSet<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListHeadForOutreach {
    schema_version: u8,
    list_id: Uuid,
    name: String,
    status: ListStatus,
    members: Vec<ListMemberForOutreach>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListMemberForOutreach {
    lead_id: Uuid,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProspectHeadForOutreach {
    schema_version: u8,
    prospect_id: Uuid,
    status: String,
    prospect: ProspectForOutreach,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProspectForOutreach {
    prospect_id: Uuid,
    party: PartyForOutreach,
    website: Option<String>,
    logo_url: Option<String>,
    place_photo_url: Option<String>,
    phone: Option<String>,
    whatsapp_phone: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PartyForOutreach {
    display_name: String,
}

/// Return an exact, keyset-paged read of the current active Outreach-list leads with no WhatsApp
/// history. A failure to read a complete bounded source fails the whole answer; partial counts
/// are never presented as the total.
pub async fn page(
    state: &Arc<AppState>,
    community: CommunityId,
    limit: i64,
    before: Option<&str>,
    search: Option<&str>,
) -> Result<Value, QueryError> {
    let limit = limit.clamp(1, PAGE_SIZE);
    let cursor = parse_cursor(before).map_err(QueryError::BadRequest)?;
    let search = search.unwrap_or_default().trim().to_lowercase();
    if search.chars().count() > 200 {
        return Err(QueryError::BadRequest(
            "search must be at most 200 characters".to_owned(),
        ));
    }

    let settings = state
        .db
        .whatsapp_ensure_settings(community)
        .await
        .map_err(|error| format!("whatsapp settings query: {error}"))?;
    let Some(channel_id) = settings.outreach_channel_id else {
        return Ok(json!({
            "notContacted": 0,
            "leads": [],
            "nextCursor": null,
        }));
    };

    let list_events = list_head_events(state, community, channel_id).await?;
    let lists = active_lists(community, list_events)?;
    let memberships = active_memberships(lists)?;
    let lead_ids: Vec<Uuid> = memberships.keys().copied().collect();
    if lead_ids.len() > MAX_CANDIDATE_LEADS {
        return Err(format!(
            "Outreach lists contain more than {MAX_CANDIDATE_LEADS} distinct leads"
        )
        .into());
    }

    let prospects = active_prospects(state, community, &lead_ids).await?;
    let candidates = lead_candidates(memberships, prospects);
    let contacts_by_lead = contacts_for_leads(state, community, &candidates).await?;
    let phones = phone_candidates(candidates, &contacts_by_lead);
    let blocked = blocked_phone_and_lead_ids(state, community, &phones, &contacts_by_lead).await?;

    let matching: Vec<&PhoneCandidate> = phones
        .values()
        .filter(|candidate| !is_blocked(candidate, &blocked))
        .filter(|candidate| search.is_empty() || matches_search(candidate, &search))
        .collect();
    let not_contacted = matching.len();
    let page_start = matching
        .iter()
        .position(|candidate| {
            cursor
                .as_ref()
                .is_none_or(|cursor| candidate.wa_id.as_str() > cursor.as_str())
        })
        .unwrap_or(matching.len());
    let end = (page_start + limit as usize).min(matching.len());
    let has_more = end < matching.len();
    let leads: Vec<Value> = matching[page_start..end]
        .iter()
        .map(|candidate| lead_view(candidate))
        .collect();
    let next_cursor = has_more.then(|| matching[end - 1].wa_id.clone());

    Ok(json!({
        "notContacted": not_contacted,
        "leads": leads,
        "nextCursor": next_cursor,
    }))
}

fn parse_cursor(before: Option<&str>) -> Result<Option<String>, String> {
    let Some(before) = before.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if !(8..=15).contains(&before.len())
        || !before.bytes().all(|byte| byte.is_ascii_digit())
        || before.starts_with('0')
        || normalize_wa_id(before).as_deref() != Some(before)
    {
        return Err("before must be a normalized WhatsApp phone cursor".to_owned());
    }
    Ok(Some(before.to_owned()))
}

async fn list_head_events(
    state: &Arc<AppState>,
    community: CommunityId,
    channel_id: Uuid,
) -> Result<Vec<StoredEvent>, String> {
    let relay_pubkey = state.relay_keypair.public_key().to_bytes().to_vec();
    let mut events = Vec::new();
    let mut cursor: Option<(DateTime<Utc>, Vec<u8>)> = None;

    loop {
        let remaining = MAX_LIST_HEAD_EVENTS.saturating_sub(events.len());
        let want = remaining.min(EVENT_PAGE_SIZE);
        let mut query = EventQuery::for_community(community);
        query.channel_id = Some(channel_id);
        query.kinds = Some(vec![KIND_OUTREACH_LIST_HEAD as i32]);
        query.pubkey = Some(relay_pubkey.clone());
        query.limit = Some((want + 1) as i64);
        query.max_limit = Some((EVENT_PAGE_SIZE + 1) as i64);
        if let Some((at, id)) = cursor.as_ref() {
            query.until = Some(*at);
            query.before_id = Some(id.clone());
        }
        let mut page = state
            .db
            .query_events_for_event_write(&query)
            .await
            .map_err(|error| format!("could not read Outreach lists: {error}"))?;
        let more = page.len() > want;
        page.truncate(want);
        if page.is_empty() {
            return Ok(events);
        }
        let Some(last) = page.last() else {
            return Ok(events);
        };
        let at = DateTime::from_timestamp(last.event.created_at.as_secs() as i64, 0)
            .ok_or_else(|| "an Outreach list has an invalid creation time".to_owned())?;
        cursor = Some((at, last.event.id.as_bytes().to_vec()));
        events.extend(page);

        if events.len() == MAX_LIST_HEAD_EVENTS && more {
            return Err(format!(
                "Outreach lists have more than {MAX_LIST_HEAD_EVENTS} head events"
            ));
        }
        if !more {
            return Ok(events);
        }
    }
}

fn active_lists(
    community: CommunityId,
    events: Vec<StoredEvent>,
) -> Result<Vec<ListHeadForOutreach>, String> {
    let mut latest: HashMap<String, (StoredEvent, ListHeadForOutreach)> = HashMap::new();
    for stored in events {
        let Some(d_tag) = desk::d_tag_of(&stored) else {
            return Err("an Outreach list head is missing its d tag".to_owned());
        };
        let head = serde_json::from_str::<ListHeadForOutreach>(&stored.event.content)
            .map_err(|error| format!("could not read an Outreach list head: {error}"))?;
        if head.schema_version != 1
            || head.name.trim().is_empty()
            || head.name.chars().count() > 80
            || head.members.len() > buzz_core::outreach_lists::MAX_LIST_MEMBERS
            || outreach_list_d_tag(*community.as_uuid(), head.list_id) != d_tag
        {
            return Err("an Outreach list head does not match its stored identity".to_owned());
        }
        let member_ids: HashSet<Uuid> = head.members.iter().map(|member| member.lead_id).collect();
        if member_ids.len() != head.members.len() {
            return Err("an Outreach list head repeats a lead".to_owned());
        }
        let replace = latest.get(&d_tag).is_none_or(|(prior, _)| {
            stored.event.created_at > prior.event.created_at
                || (stored.event.created_at == prior.event.created_at
                    && stored.event.id.as_bytes() > prior.event.id.as_bytes())
        });
        if replace {
            latest.insert(d_tag, (stored, head));
        }
    }
    let mut heads: Vec<ListHeadForOutreach> = latest
        .into_values()
        .map(|(_, head)| head)
        .filter(|head| head.status == ListStatus::Active)
        .collect();
    heads.sort_by_key(|head| head.list_id);
    Ok(heads)
}

fn active_memberships(
    lists: Vec<ListHeadForOutreach>,
) -> Result<BTreeMap<Uuid, BTreeSet<String>>, String> {
    let mut memberships = BTreeMap::<Uuid, BTreeSet<String>>::new();
    let mut count = 0usize;
    for list in lists {
        for member in list.members {
            count = count.saturating_add(1);
            if count > MAX_LIST_MEMBERSHIPS {
                return Err(format!(
                    "Outreach lists contain more than {MAX_LIST_MEMBERSHIPS} lead memberships"
                ));
            }
            memberships
                .entry(member.lead_id)
                .or_default()
                .insert(list.name.clone());
        }
    }
    Ok(memberships)
}

async fn active_prospects(
    state: &Arc<AppState>,
    community: CommunityId,
    lead_ids: &[Uuid],
) -> Result<HashMap<Uuid, ProspectHeadForOutreach>, String> {
    let mut by_d_tag = HashMap::with_capacity(lead_ids.len());
    let mut d_tags = Vec::with_capacity(lead_ids.len());
    for lead_id in lead_ids {
        let d_tag = buzz_core::business_records::prospect_d_tag(*community.as_uuid(), *lead_id);
        by_d_tag.insert(d_tag.clone(), *lead_id);
        d_tags.push(d_tag);
    }

    let mut latest = HashMap::<Uuid, StoredEvent>::new();
    for chunk in d_tags.chunks(LOOKUP_CHUNK_SIZE) {
        for stored in desk::lead_heads(state, community, chunk.to_vec()).await? {
            let Some(d_tag) = desk::d_tag_of(&stored) else {
                continue;
            };
            let Some(expected_id) = by_d_tag.get(&d_tag).copied() else {
                continue;
            };
            let head = serde_json::from_str::<ProspectHeadForOutreach>(&stored.event.content)
                .map_err(|error| format!("could not read an active Outreach lead: {error}"))?;
            if head.schema_version != 1
                || head.prospect_id != expected_id
                || head.prospect.prospect_id != expected_id
            {
                return Err("an Outreach lead head does not match its stored identity".to_owned());
            }
            if head.status != "active" && head.status != "archived" {
                return Err("an Outreach lead has an unknown status".to_owned());
            }
            let replace = latest.get(&expected_id).is_none_or(|prior| {
                stored.event.created_at > prior.event.created_at
                    || (stored.event.created_at == prior.event.created_at
                        && stored.event.id.as_bytes() > prior.event.id.as_bytes())
            });
            if replace {
                latest.insert(expected_id, stored);
            }
        }
    }

    let mut active = HashMap::new();
    for (lead_id, stored) in latest {
        let head = serde_json::from_str::<ProspectHeadForOutreach>(&stored.event.content)
            .map_err(|error| format!("could not read an active Outreach lead: {error}"))?;
        if head.status == "active" && !head.prospect.party.display_name.trim().is_empty() {
            active.insert(lead_id, head);
        }
    }
    Ok(active)
}

fn lead_candidates(
    memberships: BTreeMap<Uuid, BTreeSet<String>>,
    prospects: HashMap<Uuid, ProspectHeadForOutreach>,
) -> Vec<LeadCandidate> {
    memberships
        .into_iter()
        .filter_map(|(lead_id, list_names)| {
            let head = prospects.get(&lead_id)?;
            Some(LeadCandidate {
                lead_id: lead_id.hyphenated().to_string(),
                business_name: head.prospect.party.display_name.trim().to_owned(),
                website: head.prospect.website.clone(),
                logo_url: head.prospect.logo_url.clone(),
                place_photo_url: head.prospect.place_photo_url.clone(),
                phone: head.prospect.phone.clone(),
                whatsapp_phone: head.prospect.whatsapp_phone.clone(),
                list_names,
            })
        })
        .collect()
}

async fn contacts_for_leads(
    state: &Arc<AppState>,
    community: CommunityId,
    candidates: &[LeadCandidate],
) -> Result<HashMap<String, Vec<WhatsappContact>>, String> {
    let mut by_lead = HashMap::<String, Vec<WhatsappContact>>::new();
    let lead_ids: Vec<String> = candidates.iter().map(|lead| lead.lead_id.clone()).collect();
    for chunk in lead_ids.chunks(LOOKUP_CHUNK_SIZE) {
        let contacts = state
            .db
            .whatsapp_list_outreach_contacts(community, &[], chunk, MAX_MATCHED_CONTACTS + 1)
            .await
            .map_err(|error| format!("whatsapp contacts query: {error}"))?;
        if contacts.len() as i64 > MAX_MATCHED_CONTACTS {
            return Err(format!(
                "more than {MAX_MATCHED_CONTACTS} WhatsApp contacts match one lead page"
            ));
        }
        for contact in contacts {
            if let Some(lead_id) = contact.lead_id.clone() {
                by_lead.entry(lead_id).or_default().push(contact);
            }
        }
    }
    Ok(by_lead)
}

/// This mirrors `buildOutreachBatchPlan`: explicit WhatsApp number, then business phone, then
/// an existing contact's E.164. It also applies the relay sender's canonical phone validation.
fn queue_phone(
    lead: &LeadCandidate,
    contact: Option<&WhatsappContact>,
) -> Option<(String, String)> {
    let fallback = contact.map(|contact| format!("+{}", contact.wa_id));
    let raw = lead
        .whatsapp_phone
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            lead.phone
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
        })
        .or(fallback.as_deref())?;
    let digits = raw.chars().filter(char::is_ascii_digit).collect::<String>();
    if !(8..=15).contains(&digits.len()) {
        return None;
    }
    let e164 = if raw.starts_with('+') {
        format!("+{digits}")
    } else if let Some(rest) = digits.strip_prefix("00") {
        format!("+{rest}")
    } else if digits.starts_with("27") {
        format!("+{digits}")
    } else if digits.starts_with('0') && digits.len() == 10 {
        format!("+27{}", &digits[1..])
    } else {
        return None;
    };
    let wa_id = normalize_wa_id(&e164)?;
    let phone = format!("+{wa_id}");
    Some((wa_id, phone))
}

fn phone_candidates(
    candidates: Vec<LeadCandidate>,
    contacts_by_lead: &HashMap<String, Vec<WhatsappContact>>,
) -> BTreeMap<String, PhoneCandidate> {
    let mut phones = BTreeMap::new();
    for lead in candidates {
        let contact = contacts_by_lead
            .get(&lead.lead_id)
            .and_then(|contacts| contacts.first());
        let Some((wa_id, phone)) = queue_phone(&lead, contact) else {
            continue;
        };
        let candidate = phones
            .entry(wa_id.clone())
            .or_insert_with(|| PhoneCandidate {
                wa_id,
                phone,
                lead_id: lead.lead_id.clone(),
                business_name: lead.business_name.clone(),
                website: lead.website.clone(),
                logo_url: lead.logo_url.clone(),
                place_photo_url: lead.place_photo_url.clone(),
                business_names: BTreeSet::new(),
                lead_ids: BTreeSet::new(),
                list_names: BTreeSet::new(),
            });
        candidate.business_names.insert(lead.business_name);
        candidate.lead_ids.insert(lead.lead_id);
        candidate.list_names.extend(lead.list_names);
    }
    phones
}

#[derive(Default)]
struct BlockedIdentities {
    phones: HashSet<String>,
    leads: HashSet<String>,
}

async fn blocked_phone_and_lead_ids(
    state: &Arc<AppState>,
    community: CommunityId,
    phones: &BTreeMap<String, PhoneCandidate>,
    contacts_by_lead: &HashMap<String, Vec<WhatsappContact>>,
) -> Result<BlockedIdentities, String> {
    let mut blocked = BlockedIdentities::default();
    let mut lead_ids: Vec<String> = phones
        .values()
        .flat_map(|candidate| candidate.lead_ids.iter().cloned())
        .collect();
    lead_ids.sort();
    lead_ids.dedup();
    for chunk in lead_ids.chunks(LOOKUP_CHUNK_SIZE) {
        blocked.leads.extend(
            state
                .db
                .whatsapp_active_business_stop_ids(community, chunk)
                .await
                .map_err(|error| format!("whatsapp business-stop query: {error}"))?,
        );
    }

    let phone_keys: Vec<String> = phones.keys().cloned().collect();
    let mut seen_contacts = HashMap::<String, WhatsappContact>::new();
    for chunk in phone_keys.chunks(LOOKUP_CHUNK_SIZE) {
        for wa_id in chunk {
            if let Some(candidate) = phones.get(wa_id) {
                for lead_id in &candidate.lead_ids {
                    if let Some(contacts) = contacts_by_lead.get(lead_id) {
                        for contact in contacts {
                            seen_contacts
                                .entry(contact.wa_id.clone())
                                .or_insert_with(|| contact.clone());
                        }
                    }
                }
            }
        }
        let contacts = state
            .db
            .whatsapp_list_outreach_contacts(community, chunk, &[], MAX_MATCHED_CONTACTS + 1)
            .await
            .map_err(|error| format!("whatsapp contacts query: {error}"))?;
        if contacts.len() as i64 > MAX_MATCHED_CONTACTS {
            return Err(format!(
                "more than {MAX_MATCHED_CONTACTS} WhatsApp contacts match one phone page"
            ));
        }
        for contact in contacts {
            seen_contacts
                .entry(contact.wa_id.clone())
                .or_insert(contact);
        }
        let active_suppressions = state
            .db
            .whatsapp_match_active_suppressions(
                community,
                &chunk
                    .iter()
                    .map(|wa_id| ("phone".to_owned(), wa_id.clone()))
                    .collect::<Vec<_>>(),
            )
            .await
            .map_err(|error| format!("whatsapp suppression query: {error}"))?;
        blocked.phones.extend(
            active_suppressions
                .into_iter()
                .map(|row| row.identity_value),
        );
    }

    let all_contacts: Vec<WhatsappContact> = seen_contacts.into_values().collect();
    for chunk in all_contacts.chunks(FACTS_CHUNK_SIZE) {
        let ids: Vec<String> = chunk.iter().map(|contact| contact.wa_id.clone()).collect();
        let flags = state
            .db
            .whatsapp_outreach_flags(community, &ids)
            .await
            .map_err(|error| format!("whatsapp queue query: {error}"))?;
        let business_stops = state
            .db
            .whatsapp_business_stops_for_contacts(community, &ids)
            .await
            .map_err(|error| format!("whatsapp business-stop query: {error}"))?;
        let data = desk::load(state, community, chunk).await?;
        for contact in chunk {
            let contact_facts = data.facts.get(&contact.wa_id).cloned().unwrap_or_default();
            let lead_id = contact.lead_id.as_deref();
            let lead = lead_id.and_then(|lead_id| data.leads.get(lead_id));
            let record = lead_id.and_then(|lead_id| data.records.get(lead_id));
            let stage =
                derive_stage(&desk::stage_inputs(contact, &contact_facts, lead, record)).stage;
            let outreach = flags.get(&contact.wa_id).copied().unwrap_or_default();
            let has_history = contact.last_inbound_at.is_some()
                || contact.last_outbound_at.is_some()
                || contact.opted_out_at.is_some()
                || contact.paused_at.is_some()
                || contact_facts.last_outcome_state.is_some()
                || outreach.sent
                || outreach.queued
                || outreach.awaiting_approval
                || stage != WhatsappStage::None
                || business_stops.contains_key(&contact.wa_id)
                || blocked.phones.contains(&contact.wa_id);
            if has_history {
                blocked.phones.insert(contact.wa_id.clone());
                if let Some(lead_id) = lead_id {
                    blocked.leads.insert(lead_id.to_owned());
                }
            }
        }
    }
    Ok(blocked)
}

fn is_blocked(candidate: &PhoneCandidate, blocked: &BlockedIdentities) -> bool {
    blocked.phones.contains(&candidate.wa_id)
        || candidate
            .lead_ids
            .iter()
            .any(|lead_id| blocked.leads.contains(lead_id))
}

fn matches_search(candidate: &PhoneCandidate, search: &str) -> bool {
    candidate.phone.to_lowercase().contains(search)
        || candidate
            .business_names
            .iter()
            .any(|name| name.to_lowercase().contains(search))
        || candidate
            .list_names
            .iter()
            .any(|name| name.to_lowercase().contains(search))
}

fn lead_view(candidate: &PhoneCandidate) -> Value {
    let list_names: Vec<&String> = candidate
        .list_names
        .iter()
        .take(MAX_LIST_NAMES_PER_CARD)
        .collect();
    let other_list_count = candidate.list_names.len().saturating_sub(list_names.len());
    json!({
        "leadId": candidate.lead_id,
        "businessName": candidate.business_name,
        "website": candidate.website,
        "logoUrl": candidate.logo_url,
        "placePhotoUrl": candidate.place_photo_url,
        "phone": candidate.phone,
        "listNames": list_names,
        "otherListCount": other_list_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_phone_matches_the_batch_phone_choice_and_normalization() {
        let lead = LeadCandidate {
            lead_id: Uuid::nil().to_string(),
            business_name: "Example".into(),
            website: None,
            logo_url: None,
            place_photo_url: None,
            phone: Some("082 123 4567".into()),
            whatsapp_phone: Some("+27 (82) 555-1234".into()),
            list_names: BTreeSet::new(),
        };
        assert_eq!(
            queue_phone(&lead, None),
            Some(("27825551234".into(), "+27825551234".into()))
        );

        let invalid_override = LeadCandidate {
            whatsapp_phone: Some("12345678".into()),
            ..lead
        };
        assert_eq!(queue_phone(&invalid_override, None), None);

        assert_eq!(
            parse_cursor(Some("27821234567")),
            Ok(Some("27821234567".into()))
        );
        assert!(parse_cursor(Some("+27821234567")).is_err());
    }
}
