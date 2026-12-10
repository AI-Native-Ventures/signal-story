//! The owner portal on the server: its host, its static app and its live events.
//!
//! Later tasks add their own files here (accounts, sessions, previews, chat, invoices); this task
//! adds the host that serves them and the events they publish.

/// The portal's security headers (content security policy and friends).
pub mod csp;
/// The portal host: which paths it answers, and the guard in front of the whole relay.
pub mod host;
/// Live events: Redis fan-out to open portal pages, and the helper that publishes them.
pub mod sse;
/// The built portal app: the app shell and the hashed assets.
pub mod static_files;

pub use sse::portal_events;

#[cfg(test)]
mod host_tests;
