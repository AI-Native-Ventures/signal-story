#![deny(unsafe_code)]
#![warn(missing_docs)]
//! NIP-01 WebSocket relay for Buzz private team communication.

mod admission;
mod build_info;
mod rejection;

/// REST API route handlers.
pub mod api;
/// Cloud agents: placement fence, configuration and (later slices) the machine lifecycle.
pub mod cloud_agents;
/// Wakes for Scout in co-founder mode: daily start and event wakes.
pub mod cofounder_wake;
/// Relay configuration from environment variables.
pub mod config;
/// WebSocket connection lifecycle and state.
pub mod connection;
/// Server-priced Colony credit packs.
pub mod credit_packs;
/// Reads the records a customer record is built from.
pub mod customer_inputs;
/// Relay error types.
pub mod error;
/// WebSocket message handlers for NIP-01 client commands.
pub mod handlers;
/// Stateless HMAC-signed relay invite tokens (mint/verify).
pub mod invite_token;
/// Fixed-schema evidence for the relay's earliest startup steps.
pub mod lifecycle;
/// Prometheus metrics: recorder, upkeep, HTTP middleware.
pub mod metrics;
/// Operator admin metrics: live collectors and the rollup job (counts only).
pub mod metrics_collect;
/// Money rails: payment links from any provider (connections, recipes, notices, jobs).
pub mod money_rails;
/// NIP-11 relay information document.
pub mod nip11;
/// Facts the co-founder scorecard counts, read from the company's own records.
pub mod numbers_inputs;
/// PayFast hosted checkout and ITN verification.
pub mod payfast;
/// Hosted payment provider contract shared by checkout handlers.
pub mod payments_provider;
/// NIP-01 client/relay message parsing.
pub mod protocol;
mod readiness;
/// Axum router construction.
pub mod router;
/// Signal Story records and rules that need the database or the relay.
pub mod ss;
/// Shared application state.
pub mod state;
pub mod storage_sweep;
pub mod stripe;
/// Subscription registry with (channel, kind) fan-out index.
pub mod subscription;
/// OpenTelemetry tracing initialisation (tracer provider + OTLP exporter).
pub mod telemetry;
/// Row-zero host binding: resolve the request community from the connection host.
pub mod tenant;
#[cfg(test)]
mod test_support;
/// Webhook secret generation and constant-time comparison.
pub mod webhook_secret;
/// WhatsApp outreach on the official Cloud API.
pub mod whatsapp;
/// Workflow action sink — relay-side implementation of [`buzz_workflow::ActionSink`].
pub mod workflow_sink;

pub use config::Config;
pub use error::{RelayError, Result};
pub use state::AppState;
