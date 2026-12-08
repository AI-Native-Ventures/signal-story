/// NIP-42 authentication handler.
pub mod admin_action_worker;
pub mod admin_outbox_worker;
/// Broker for agent placement commands (This Mac or Cloud), kind 47071.
pub(crate) mod agent_placement;
pub mod auth;
/// Nostr-first broker for business-record contracts.
pub mod business_records;
/// Pure NIP-29 channel membership-authority decisions (kinds 9000/9001/9022).
pub mod channel_authz;
/// Subscription close (CLOSE) handler.
pub mod close;
/// Command executor — transactional processing for command kinds.
pub mod command_executor;
/// Relay-operator community provisioning HTTP support.
pub mod community_provisioning;
/// Nostr-first broker for the company access list, capability gaps and slot hires.
pub mod company_access;
/// Nostr-first broker for channel-scoped company asks.
pub mod company_asks;
/// Nostr-first broker for the business brief record.
pub mod company_brief;
/// Nostr-first broker for the per-company co-founder settings record.
pub mod company_cofounder;
/// Who leads co-founder work, and whether the relay can reach them.
pub(crate) mod company_cofounder_lead;
/// Broker for the customer record (kind 47069, head kind 30679).
pub mod company_customers;
pub mod company_duties;
/// Nostr-first broker for community-wide employee configuration history.
pub mod company_employee_history;
/// Nostr-first broker for Software Factory run metadata.
pub mod company_factory;
/// Nostr-first broker for company function slot records.
pub mod company_functions;
pub mod company_hires;
/// Shared helpers for the business brief and onboarding brokers.
pub(crate) mod company_initiative;
/// Nostr-first broker for per-job specialist assignments.
pub mod company_jobs;
pub mod company_lessons;
/// Nostr-first broker for community-wide company member positions.
pub mod company_member_records;
/// Nostr-first broker for co-founder numbers: scorecard, goals and weekly review.
pub mod company_numbers;
/// Nostr-first broker for co-founder onboarding progress.
pub mod company_onboarding;
/// Nostr-first broker for community-wide standing tool permissions.
pub mod company_permissions;
/// Nostr-first broker for co-founder plan records.
pub mod company_plans;
/// Nostr-first broker for co-founder playbooks and their running copies.
pub mod company_playbooks;
/// Nostr-first broker for company records (goals and asks).
pub mod company_records;
/// Nostr-first broker for device-backed secret binding records.
pub mod company_secrets;
pub mod company_spend;
/// Nostr-first broker for company work suggestions and watchdog settings.
pub mod company_work_tracking;
/// Durable company work watchdog check-in scheduler and delivery worker.
pub mod company_work_watchdog_worker;
/// Nostr-first broker for budgeted employee worker run records.
pub mod company_workers;
/// NIP-45 COUNT handler.
pub mod count;
/// EVENT handler — WS dispatcher → ingest pipeline → fan-out.
pub mod event;
/// NIP-IA identity archive request handler (kinds 9035–9036).
pub mod identity_archive;
/// imeta tag validation helpers.
pub mod imeta;
/// Transport-neutral event ingestion pipeline.
pub mod ingest;
/// Archives a removed member's agents and restores them when the member returns.
mod member_agents;
/// Community moderation authorization seam (capability helper).
pub mod moderation_authz;
/// Community moderation command handler (kinds 9040–9044).
pub mod moderation_commands;
/// Relay-signed moderation notice DMs.
pub mod moderation_notices;
/// Money rails connections (provider recipes, notice map, default), kind 47078.
pub mod money_connections;
/// Money rails payment link cards (draft, approve, record, report), kind 47077.
pub mod money_pay_links;

/// Outreach list and Discovery campaign planners for the business broker.
pub mod outreach_lists;
/// Product-feedback validation + deployment sidecar persistence.
pub mod product_feedback;
#[allow(dead_code, missing_docs)]
pub mod push_lease;
/// Website qualification observation planner for the business broker.
pub mod qualify;
/// NIP-43 relay membership admin command handler (kinds 9030–9032).
pub mod relay_admin;
/// NIP-56 report (kind:1984) validation + moderation queue persistence.
pub mod report;
/// HTTP report-resolution orchestrations for the deployment admin API (Phase 2).
pub mod report_resolution;
/// REQ handler — subscribe, deliver historical events, then EOSE.
pub mod req;
/// NIP-29 and NIP-25 side-effect handlers.
pub mod side_effects;
/// WhatsApp outreach commands (batches, decisions, sends, settings).
pub mod whatsapp_commands;

/// Extract an optional TTL (in seconds) from a Nostr event's `ttl` tag,
/// applying the server-side override when configured.
///
/// Returns `None` when the event carries no `ttl` tag — the channel is permanent.
pub fn resolve_ttl(event: &nostr::Event, ephemeral_ttl_override: Option<i32>) -> Option<i32> {
    let from_tag: Option<i32> = event.tags.iter().find_map(|t| {
        if t.kind().to_string() == "ttl" {
            t.content().and_then(|s| s.parse::<i32>().ok())
        } else {
            None
        }
    });

    match (from_tag, ephemeral_ttl_override) {
        (Some(original), Some(ovr)) => {
            tracing::debug!(
                original,
                override_val = ovr,
                "Applying BUZZ_EPHEMERAL_TTL_OVERRIDE"
            );
            Some(ovr)
        }
        (ttl, _) => ttl,
    }
}
