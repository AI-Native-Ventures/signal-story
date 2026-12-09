#![deny(unsafe_code)]
#![warn(missing_docs)]
//! `buzz-core` — zero-I/O foundation types for the Buzz relay.
//!
//! Provides [`StoredEvent`], filter matching, kind constants, and event
//! verification. All other Buzz crates depend on this one.

/// Agent placement: where a managed agent works (This Mac or Cloud), commands, heads and the cloud config snapshot.
pub mod agent_placement;
/// NIP-AM: Agent Turn Metric — payload type and encrypt/decrypt helpers.
pub mod agent_turn_metric;
/// Colony business-record schemas, scoped identifiers, and version checks.
pub mod business_records;
/// Channel and membership enums shared across crates.
pub mod channel;
/// How long an agent's chat message may be, for the CLI guard and the harness net.
pub mod chat_limits;
/// Company access list, capability gaps and slot hires.
pub mod company_access;
/// The business brief Scout plays back and the owner confirms.
pub mod company_brief;
/// Per-company co-founder mode settings.
pub mod company_cofounder;
/// Co-founder customer record: one record per business from lead to client, project and money.
pub mod company_customers;
/// Typed employee duties and schedule validation.
pub mod company_duties;
/// Typed content and validation for employee configuration history.
pub mod company_employee_history;
/// Company function slots (Sales, Operations, Customer Success, Finance, Brand).
pub mod company_functions;
/// Signed per-job specialist assignments and hire intents.
pub mod company_jobs;
/// Typed employee lessons and evidence validation.
pub mod company_lessons;
/// Typed content and validation for company member positions.
pub mod company_members;
/// Co-founder numbers: scorecard per function, goals and the Friday weekly review.
pub mod company_numbers;
/// Co-founder onboarding progress (questions, answers, company map proposal).
pub mod company_onboarding;
/// Co-founder plans: typed proposals, step state and approval records.
pub mod company_plans;
/// Co-founder playbooks: versioned routines and running copies per client job.
pub mod company_playbooks;
/// Typed content and validation for company records (goals and asks).
pub mod company_records;
/// Typed content and validation for employee allowances and AI spend.
pub mod company_spend;
/// Typed content and validation for company work tracking records.
pub mod company_work_tracking;
/// Typed content and validation for budgeted employee worker runs.
pub mod company_workers;
/// NIP-AE Agent Engrams — slug grammar, conversation key, d-tag derivation,
/// body parse/serialize, envelope build/validate, head selection.
pub mod engram;
/// Relay-side error types.
pub mod error;
/// Relay-side event wrapper with verification tracking.
pub mod event;
pub mod factory_run_records;
/// NIP-01 subscription filter matching.
pub mod filter;
/// Git permission types — ref patterns, protection rules, policy evaluation.
pub mod git_perms;
/// Shared invite-link contract constants.
pub mod invite;
/// Buzz kind number registry — custom event type constants.
pub mod kind;
/// Money rails: payment links from any provider (cards, connections, recipes, notices).
pub mod money_rails;
/// Network utilities — SSRF-safe IP classification.
pub mod network;
/// NIP-10 thread-marker parsing — shared `root`/`reply` marker resolver.
pub mod nip10;
/// Agent observer frame helpers.
pub mod observer;
pub mod outreach_lists;
/// NIP-AB device pairing — crypto primitives, message types, and errors.
pub mod pairing;
/// Presence status types shared across crates.
pub mod presence;
/// NIP-PMA owner-encrypted private managed-agent wire codec.
pub mod private_managed_agent;
/// Additive, evidence-backed website qualification observation records.
pub mod qualify;
/// Canonical relay runtime identities.
pub mod relay;
/// Signal Story: pure rules (no I/O, no clock reads, no database).
pub mod ss;
/// Signal Story entrepreneur rules: pure money, call list and lifecycle functions.
pub mod ss_entrepreneurs;
/// Tenant identity — the server-resolved community key carried on scoped paths.
pub mod tenant;
/// Schnorr signature and event ID verification.
pub mod verification;
/// Pipeline stage of one WhatsApp contact (the Outreach desk).
pub mod whatsapp_stage;

pub use error::VerificationError;
pub use event::StoredEvent;
pub use nostr::{Event, EventId, Filter, Keys, Kind, PublicKey};
pub use presence::PresenceStatus;
pub use tenant::{normalize_host, CommunityId, TenantContext};
pub use verification::verify_event;

#[cfg(any(test, feature = "test-utils"))]
/// Test helper utilities for creating events and stored events.
pub mod test_helpers {
    use crate::StoredEvent;
    use chrono::Utc;
    use nostr::{EventBuilder, Keys, Kind};

    /// Create a signed test event with the given kind and random keys.
    pub fn make_event(kind: Kind) -> nostr::Event {
        let keys = Keys::generate();
        EventBuilder::new(kind, "test")
            .tags([])
            .sign_with_keys(&keys)
            .expect("sign")
    }

    /// Create a signed test event with the given keys and kind.
    pub fn make_event_with_keys(keys: &Keys, kind: Kind) -> nostr::Event {
        EventBuilder::new(kind, "test")
            .tags([])
            .sign_with_keys(keys)
            .expect("sign")
    }

    /// Create a [`StoredEvent`] wrapper around a test event.
    pub fn make_stored_event(kind: Kind, channel_id: Option<uuid::Uuid>) -> StoredEvent {
        StoredEvent::with_received_at(make_event(kind), Utc::now(), channel_id, true)
    }
}
