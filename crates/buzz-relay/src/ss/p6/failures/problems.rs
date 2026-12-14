//! Agent problems: the connection or browser site an agent needs is not working, so the agent
//! stops. [`sync`] keeps `ss_agent_problems` equal to the causes that exist now.
//!
//! Which agents use which connection (the rest of the 15 connections stop no agent):
//!
//! | connection | agents |
//! |---|---|
//! | `address_registrar` | designer |
//! | `google_business_profile` | success |
//! | `facebook_instagram` | publisher |
//! | `whatsapp_business` | messenger, support, success, bookkeeper |
//!
//! A browser site gives a problem to each agent in its own `used_by`. A problem raised or cleared
//! writes one activity line each. Cost shape: see `buzz_db::ss_p6::problems` (one statement over
//! under 40 cause rows and under 20 open problems).

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgConnection;

use buzz_db::ss_p6::problems as store;

use super::FailureError;
use crate::ss::activity::{self, Actor, Entry, Target};

/// (connection kind, agent that uses it), one entry for each pair.
pub const CONNECTION_AGENTS: [(&str, &str); 7] = [
    ("address_registrar", "designer"),
    ("google_business_profile", "success"),
    ("facebook_instagram", "publisher"),
    ("whatsapp_business", "messenger"),
    ("whatsapp_business", "support"),
    ("whatsapp_business", "success"),
    ("whatsapp_business", "bookkeeper"),
];

/// What a sync changed: the problems it raised and cleared, as (agent, reason, source).
pub use store::Synced;

/// Make the open problems equal the causes that exist at `now`, in the caller's transaction, and
/// write a line for each change. Safe to run on every relay machine every minute.
pub async fn sync(conn: &mut PgConnection, now: DateTime<Utc>) -> Result<Synced, FailureError> {
    let kinds: Vec<&str> = CONNECTION_AGENTS.iter().map(|(k, _)| *k).collect();
    let agents: Vec<&str> = CONNECTION_AGENTS.iter().map(|(_, a)| *a).collect();
    let synced = store::sync(&mut *conn, now, &kinds, &agents).await?;
    for (action, rows) in [
        ("agent.problem_raised", &synced.raised),
        ("agent.problem_cleared", &synced.cleared),
    ] {
        for (agent, reason, source) in rows {
            activity::record(
                &mut *conn,
                Entry {
                    actor: Actor::system(),
                    action,
                    target: Target::new("agent", agent),
                    details: json!({"reason": reason, "source": source}),
                },
            )
            .await?;
        }
    }
    Ok(synced)
}

/// The agents that are stopped by a problem right now. A snoozed problem still stops its agent: a
/// snooze only hides the notice. The job claim (Task 34) asks this before it hands out work.
pub async fn stopped_agents(conn: &mut PgConnection) -> Result<Vec<String>, sqlx::Error> {
    store::stopped_agents(conn).await
}
