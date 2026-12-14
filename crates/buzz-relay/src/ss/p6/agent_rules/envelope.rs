//! What the Mac is handed with each claimed job: the agent's instructions and its levels.
//!
//! Task 34 adds [`envelope`] to the claim. Both parts are data for the agent. The instructions are
//! prompt text the agent reads; the relay never parses or runs one. The levels are a fixed
//! vocabulary (alone, ask_first, never) for every thing the registry lists, so the Mac never has
//! to guess a level for a thing nobody has set.
//!
//! Cost shape: two statements, each an index range scan of at most 40 rows.

use std::collections::BTreeMap;

use serde::Serialize;
use sqlx::PgConnection;

use super::{effective_levels, items_of, registry, Level, RulesError};

/// The rules that travel with a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Envelope {
    /// The version of the instructions. `0` when nothing was ever saved.
    pub version: i32,
    /// The instructions, in order, as plain text.
    pub items: Vec<String>,
    /// The level of every thing the agent may do, by key. Every registry key is present.
    pub levels: BTreeMap<String, Level>,
}

/// The envelope of `slug` as it stands now.
pub async fn envelope(conn: &mut PgConnection, slug: &str) -> Result<Envelope, RulesError> {
    registry::agent(slug).ok_or(RulesError::UnknownAgent)?;
    let (version, items) = buzz_db::ss_p6::agent_rules::latest(conn, slug)
        .await?
        .map(|(v, items)| (v, items_of(&items)))
        .unwrap_or((0, Vec::new()));
    let stored = buzz_db::ss_p6::agent_rules::levels(conn, slug).await?;
    let levels = effective_levels(slug, &stored)
        .into_iter()
        .map(|(action, level)| (action.key.to_owned(), level))
        .collect();
    Ok(Envelope {
        version,
        items,
        levels,
    })
}
