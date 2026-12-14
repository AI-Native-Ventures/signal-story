//! Signal Story records and rules that need the database or the relay.
//!
//! Pure rules live in `buzz_core::ss`. This module holds what touches Postgres: typed settings,
//! the activity log and (later tasks) admins, computers and connections.

/// The activity log: who did what to what. Append-only, on the audit hash chain, read in keyset pages.
pub mod activity;
/// Admins, roles and profiles: the routes and the first-admin bootstrap.
pub mod admins;
/// The seven agents: list them and set their home computer.
pub mod agents;
/// The session shape the settings routes check, built from a `CurrentAdmin`.
pub mod auth;
/// Sign-in by e-mailed link: ask for a link, the link page, exchange the token for a device.
pub mod auth_link;
/// Discovery campaigns: start, watch, pause, resume, cancel, and accept what they found.
pub mod campaigns;
/// Computers: link this device, heartbeats, the list, rename and the offline alert.
pub mod computers;
/// The 15 outside accounts: sealed keys, health checks and the scheduler that runs them.
pub mod connections;
/// The daily offer list: prepare it, review it, approve it, and the step that makes tomorrow's.
pub mod daily_lists;
/// An admin's devices: list, sign one out, sign them all out.
pub mod devices;
/// Discovery search through the relay: buy a page, store prospects, score observations (P2-T22).
pub mod discovery;
/// Sending Signal Story mail (sign-in links) through Resend, behind a trait tests can fake.
pub mod email;
/// Phase 5: entrepreneurs, their portal, calls, commission and payouts.
pub mod entrepreneurs;
/// Home: the figures on the admin's first screen, and the providers later phases fill them with.
pub mod home;
/// Inviting an admin by email and accepting the invite.
pub mod invites;
/// The claim token a Mac holds for one claimed job, and the extractor that checks it.
pub mod job_token;
/// The Mac job queue: queue, claim, run, finish, requeue.
pub mod jobs;
/// Who may queue a job (`ENQUEUE_ALLOWED`) and the scan that keeps it true.
pub mod jobs_allowlist;
/// Leads: the list, one lead and adding one by hand.
pub mod leads;
/// The Messenger's tools for a daily list, and the rules for the names it cleans.
pub mod list_candidates;
/// The logo proxy: `GET /api/ss/logo?domain=`, the only way a screen gets a logo.
pub mod logo;
/// The messages index: every message the sender sends and the inbound adapter receives, once.
pub mod messages_index;
/// The contract name of [`messages_index`]: the sender and the inbound adapter call
/// `messages::index_in_tx` (tasks T27 and T28).
pub use messages_index as messages;
/// Phase 2 settings read from the environment (the Outscraper and Logo.dev base addresses).
pub mod p2_config;
/// Phase 3, preview to payment: the registry of its routes and background workers.
pub mod p3;
/// Phase 6 (running lean): the empty module tree later server tasks fill, and its routes.
pub mod p6;
/// The signed-in admin and the permission check every admin route runs.
pub mod permission;
/// The Pipeline board: its data and every move of a card.
pub mod pipeline;
/// Ruling R91: the relay roster of the Signal Story community is written only by Signal Story
/// code. The refusal every inherited Colony roster writer returns, and the startup check.
pub mod roster;
/// The shared sign-in state and the layer that turns a signed request into a `CurrentAdmin`.
pub mod session;
/// Typed, versioned settings: read, change (with an activity line) and the HTTP routes.
pub mod settings;
/// The Sending numbers and Messages settings screens: window, gap, numbers, stop words.
pub mod settings_messaging;
/// Rechecks an open socket's device row so a signed-out device loses its socket within 30 seconds.
pub mod socket_guard;
/// The stop list: the numbers we never message, one list for every path (ruling R8).
pub mod stop_list;
/// The one canonical spelling of a stop list number (ruling R160).
pub mod stop_number;
/// Test-only endpoints (`SS_TEST_ENDPOINTS=1`, only with `SS_ENV=dev`): the mail the relay would have sent.
pub mod test_endpoints;
/// Test mode (agents work, nothing leaves) and the test clock (dev and canary only).
pub mod testmode;
/// Threads and the Messages API: one conversation per business, who may see it, and the four tabs.
pub mod threads;

#[cfg(test)]
mod activity_postgres_tests;
#[cfg(test)]
mod admins_postgres_tests;
#[cfg(test)]
mod auth_postgres_tests;
#[cfg(test)]
mod campaigns_postgres_tests;
#[cfg(test)]
mod computers_postgres_tests;
#[cfg(test)]
mod daily_lists_postgres_tests;
#[cfg(test)]
mod discovery_postgres_tests;
#[cfg(test)]
mod explain_postgres_tests;
#[cfg(test)]
mod home_postgres_tests;
#[cfg(test)]
mod invites_postgres_tests;
#[cfg(test)]
mod jobs_postgres_tests;
#[cfg(test)]
mod leads_postgres_tests;
#[cfg(test)]
mod logo_tests;
#[cfg(test)]
mod p2_checks_tests;
#[cfg(test)]
mod p2_schema_postgres_tests;
#[cfg(test)]
mod p2_seed;
#[cfg(test)]
mod p4_schema_postgres_tests;
#[cfg(test)]
pub(crate) mod perf_bar;
#[cfg(test)]
mod pipeline_postgres_tests;
#[cfg(test)]
mod settings_messaging_colony_postgres_tests;
#[cfg(test)]
mod settings_messaging_postgres_tests;
#[cfg(test)]
mod settings_messaging_scale_postgres_tests;
#[cfg(test)]
mod settings_postgres_tests;
#[cfg(test)]
mod stop_list_number_postgres_tests;
#[cfg(test)]
mod stop_list_postgres_tests;
#[cfg(test)]
mod stop_list_scale_postgres_tests;
#[cfg(test)]
pub(crate) mod test_support;
#[cfg(test)]
mod testmode_postgres_tests;
#[cfg(test)]
mod threads_participants_postgres_tests;
#[cfg(test)]
mod threads_postgres_tests;
#[cfg(test)]
mod threads_scale_postgres_tests;
