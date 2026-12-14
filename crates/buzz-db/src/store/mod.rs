//! Domain-owned persistence implementations.

/// Deployment-global email and Google account persistence.
pub mod accounts;
/// Operator admin metrics: rollups and live collectors (counts only).
pub mod admin_metrics;
/// Operator admin metrics: board reads (counts only).
pub mod admin_metrics_read;
/// Explicit deployment-global admin report reads.
pub mod admin_moderation;
/// Community-scoped authentication allowlist persistence.
pub mod allowlist;
/// API token storage and lookup.
pub mod api_token;
/// Relay-scoped archived identity persistence (NIP-IA).
pub mod archived_identities;
/// Client-scoped business-record conversion claims.
pub mod business_records;
/// Channel lifecycle and metadata persistence.
pub mod channel;
/// Channel membership and roster persistence.
pub mod channel_members;
/// Cloud agent registry, boot tokens and the durable Fly operation journal.
pub mod cloud_agents;
/// Tasks of cloud agents that wait for the owner's Mac to come back.
/// Community lifecycle and host-map persistence.
/// Durable queue of wakes for Scout in co-founder mode.
pub mod cofounder_wakes;
pub mod community;
/// Durable company work watchdog schedule and delivery journal.
pub mod company_work_watchdog;
/// Private Colony managed-session credit reservations and settlement.
pub mod credits_gateway;
/// Durable whole-community deletion lifecycle and PostgreSQL adapter.
pub mod deletion;
/// Per-company monthly Discovery result counter.
pub mod discovery_usage;
/// Direct message channel persistence.
pub mod dm;
/// Event storage and retrieval.
pub mod event;
/// Home feed queries.
pub mod feed;
/// Git repository name registry (NIP-34 kind:30617).
pub mod git_repo;
/// Community moderation: reports, bans/timeouts, audit actions.
pub mod moderation;
/// Money rails: provider connections, recipients, jobs and payment notices.
pub mod money_rails;
/// Monthly table partition management.
pub mod partition;
/// Deployment-global payment intents, credit ledger, and subscriptions.
pub mod payments;
/// Buzz product-feedback sidecar persistence.
pub mod product_feedback;
/// Community-scoped push lease and durable wake-outbox persistence.
pub mod push;
/// Reaction persistence.
pub mod reaction;
/// HTTP report-resolution enforcement state machine persistence.
pub mod relay_admin_actions;
/// Use-limited relay invite persistence (v2 opaque tokens).
pub mod relay_invite;
/// Relay-level membership persistence (NIP-43).
pub mod relay_members;
/// Deployment-global relay operator/moderator roster persistence.
pub mod relay_operators;
/// Event-reminder delivery query, claim, and release persistence.
pub mod reminder;
/// Replaceable-event persistence and coordinate locking.
pub mod replaceable;
/// Signal Story admin invites: the `ss_admin_invites` table.
pub mod ss_admin_invites;
/// Signal Story admins, their devices and the seven agents.
pub mod ss_admins;
/// Signal Story's Mac job queue: the `ss_agent_jobs` and `ss_job_steps` tables.
pub mod ss_agent_jobs;
/// Signal Story businesses: prospects and leads, the Leads list, counts and adding one.
pub mod ss_businesses;
/// Signal Story discovery campaigns and what they found: the Campaigns screens' reads and accepts.
pub mod ss_campaigns;
/// Signal Story daily offer lists: candidates, items, approval and the sending numbers they use.
pub mod ss_daily_lists;
/// Signal Story discovery pages: claimed runs, stored prospects and the monthly usage counter.
pub mod ss_discovery_runs;
/// Signal Story Phase 5: the entrepreneur tables (migrations 1400 to 1406).
pub mod ss_entrepreneurs;
/// Signal Story Phase 6 (running lean) data access: one file per later server task.
pub mod ss_p6;
/// Signal Story Phase 3: websites, previews, preview links and the website outbox (migration 1200).
pub mod ss_previews;
/// Signal Story typed settings: the versioned `ss_settings` table.
pub mod ss_settings;
/// Signal Story pipeline: stage history, card moves and the board's reads.
pub mod ss_stage_events;
/// The pipeline board funnel: the per-day, per-week and all-time rollup of stage events.
pub mod ss_stage_rollup;
/// Durable completed snapshots from the isolated media-storage worker.
pub mod storage_accounting;
/// Thread metadata persistence.
pub mod thread;
/// Per-community usage rollup queries for Prometheus gauges.
pub mod usage;
/// User profile persistence.
pub mod user;
/// Per-company WhatsApp outreach connection, contacts, messages and batches.
pub mod whatsapp;
/// The design pipeline of the Outreach desk: approve, design, approve again, put online.
pub mod whatsapp_design;
/// Approved WhatsApp batch messages waiting to be sent, and their removal from the queue.
pub mod whatsapp_queue;
/// Workflow, run, and approval persistence.
pub mod workflow;
