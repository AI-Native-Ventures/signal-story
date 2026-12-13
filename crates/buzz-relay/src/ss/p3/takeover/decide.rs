//! The pure takeover and give-back rules (ruling R14). No database, no clock: the caller hands in
//! the facts it read and the time it read them at, and gets back at most one [`Change`].
//!
//! The seven agents move together. A change moves every agent whose status is not `off`; an agent
//! that is `off` never moves, and when it is switched back on it catches up with the others
//! (see the last rule below).
//!
//! * Takeover: the computer the agents are placed on has sent no heartbeat for MORE than
//!   `computers.takeover_minutes`, and a standing-by computer (neither the placed one nor the
//!   home one) is online with an AI test that passed in the last 60 minutes. The change moves the
//!   agents there with reason `takeover`. When nobody is ready the answer is
//!   [`Change::Blocked`] and nothing moves.
//!   One exception: when the placed computer is not the home one and the home computer is back
//!   online (only waiting for give-back readiness), no alert is raised and nothing moves: the
//!   alert would raise and clear itself a minute later.
//! * Give-back: the agents are not on their home computer, the home computer is online, and it
//!   has been online for `computers.giveback_minutes` with no job running, or for 10 minutes
//!   whatever it is doing (whichever comes first), and the current placement is at least
//!   `computers.min_dwell_minutes` old (the flap guard). The change moves them home with reason
//!   `giveback`. Give-back is looked at first: a placement that can go home does not hop to
//!   another standby.
//! * Catch-up: an agent that was `off` during a move and is on again joins the others, as long as
//!   the computer they are on is not silent.

use chrono::{DateTime, Duration, Utc};
use uuid::Uuid;

use crate::ss::connections::ai_account::CLOCK_AHEAD_SECONDS;

/// How long a computer stays "ready" after an AI test passed (not a setting: the brief fixes it).
pub const AI_FRESH_MINUTES: i64 = 60;

/// Give-back happens at the latest this long after the home computer came back, whatever job it
/// is running (not a setting: the brief fixes it).
pub const GIVEBACK_CAP_MINUTES: i64 = 10;

/// A computer is online while its last heartbeat is newer than this many beats (migration 1006).
pub const ONLINE_BEATS: i64 = 3;

/// The numbers the rules use, in time units. Built from the settings by [`Rules::from_settings`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rules {
    /// Silence longer than this makes the placed computer take-over-able.
    pub takeover_after: Duration,
    /// The home computer must have been online this long, idle, before it gets the agents back.
    pub giveback_after: Duration,
    /// ... or this long whatever it is doing.
    pub giveback_cap: Duration,
    /// A placement must be at least this old before it may change again.
    pub min_dwell: Duration,
    /// A heartbeat newer than this makes a computer online.
    pub online_window: Duration,
    /// An AI test that passed within this is fresh.
    pub ai_fresh: Duration,
}

impl Rules {
    /// The rules for the four settings that change them. `heartbeat_seconds` sets the online window.
    pub fn from_settings(
        takeover_minutes: i64,
        giveback_minutes: i64,
        min_dwell_minutes: i64,
        heartbeat_seconds: i64,
    ) -> Self {
        Self {
            takeover_after: Duration::minutes(takeover_minutes),
            giveback_after: Duration::minutes(giveback_minutes),
            giveback_cap: Duration::minutes(GIVEBACK_CAP_MINUTES),
            min_dwell: Duration::minutes(min_dwell_minutes),
            online_window: Duration::seconds(heartbeat_seconds.saturating_mul(ONLINE_BEATS)),
            ai_fresh: Duration::minutes(AI_FRESH_MINUTES),
        }
    }
}

/// What the tick knows about one computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputerFacts {
    /// The computer.
    pub id: Uuid,
    /// Its last heartbeat.
    pub last_heartbeat_at: DateTime<Utc>,
    /// When it has been online since, without a gap longer than three beats. `None` when it has
    /// not reported since presence began: treated as "came back at its last heartbeat".
    pub online_since: Option<DateTime<Utc>>,
    /// When its last PASSED AI test ran. `None` when it never passed or its last test failed.
    pub ai_ok_at: Option<DateTime<Utc>>,
    /// Whether it holds a claimed or running job.
    pub running_job: bool,
}

/// One agent and where it is placed now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentFacts {
    /// The agent's slug.
    pub agent: String,
    /// Whether its status is `off`: it never moves.
    pub off: bool,
    /// The computer it is placed on.
    pub computer: Uuid,
    /// Its current generation.
    pub generation: i64,
    /// When it was placed there.
    pub placed_at: DateTime<Utc>,
}

/// Everything one decision reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// The agents' home computer. `None`: no agent has a home, so nothing can move.
    pub home: Option<Uuid>,
    /// The agents that have a home, with their placements.
    pub agents: Vec<AgentFacts>,
    /// The computers that matter: the placed ones, the home one and the ready candidates.
    pub computers: Vec<ComputerFacts>,
}

/// Why agents move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// The placed computer went silent.
    Takeover,
    /// The home computer is back.
    Giveback,
}

impl Reason {
    /// The value stored in `ss_agent_placements.reason`.
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::Takeover => "takeover",
            Reason::Giveback => "giveback",
        }
    }

    /// The activity action written for this reason.
    pub fn action(self) -> &'static str {
        match self {
            Reason::Takeover => "agents.took_over",
            Reason::Giveback => "agents.gave_back",
        }
    }
}

/// Agents move to a computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    /// Why.
    pub reason: Reason,
    /// Where the lead placement was.
    pub from: Uuid,
    /// Where the agents go.
    pub to: Uuid,
    /// Each agent that moves and the generation it gets (its current one plus one).
    pub agents: Vec<(String, i64)>,
}

/// What the rules decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Move agents.
    Move(Move),
    /// A takeover is due and no standing-by computer is ready: raise `takeover_blocked`.
    Blocked {
        /// The silent computer the agents are stuck on.
        placed: Uuid,
    },
}

fn computer(state: &State, id: Uuid) -> Option<&ComputerFacts> {
    state.computers.iter().find(|c| c.id == id)
}

/// When the computer's last passed AI test ran, never later than `now`. A test dated in the
/// future (a wrong clock on the computer) counts as run now only within the tolerance the AI
/// account judge allows (`CLOCK_AHEAD_SECONDS`): a report dated more than that ahead of `now`
/// is refused (`None`), so a wrong clock cannot keep a broken AI fresh for a day.
fn ai_time(c: &ComputerFacts, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let at = c.ai_ok_at?;
    let ahead = Duration::milliseconds((CLOCK_AHEAD_SECONDS * 1000.0) as i64);
    if at > now + ahead {
        return None;
    }
    Some(at.min(now))
}

fn online(c: &ComputerFacts, now: DateTime<Utc>, rules: &Rules) -> bool {
    now - c.last_heartbeat_at <= rules.online_window
}

/// The agents that move, to `to`: every one that is not off and not there already.
fn movers(state: &State, to: Uuid) -> Vec<(String, i64)> {
    let mut list: Vec<(String, i64)> = state
        .agents
        .iter()
        .filter(|a| !a.off && a.computer != to)
        .map(|a| (a.agent.clone(), a.generation + 1))
        .collect();
    list.sort();
    list
}

/// Decide what, if anything, changes. See the module docs for the rules.
pub fn decide_takeover(state: &State, now: DateTime<Utc>, rules: &Rules) -> Option<Change> {
    let home = state.home?;
    // The lead placement is the newest one among the agents that can move.
    let lead = state
        .agents
        .iter()
        .filter(|a| !a.off)
        .max_by_key(|a| (a.generation, a.placed_at, a.computer))?;
    let placed = lead.computer;
    let silent =
        computer(state, placed).is_none_or(|c| now - c.last_heartbeat_at > rules.takeover_after);

    // Give-back first.
    if placed != home {
        if let Some(h) = computer(state, home).filter(|h| online(h, now, rules)) {
            let came_back = h.online_since.unwrap_or(h.last_heartbeat_at);
            let online_for = now - came_back;
            let ready = (online_for >= rules.giveback_after && !h.running_job)
                || online_for >= rules.giveback_cap;
            if ready && now - lead.placed_at >= rules.min_dwell {
                return Some(Change::Move(Move {
                    reason: Reason::Giveback,
                    from: placed,
                    to: home,
                    agents: movers(state, home),
                }));
            }
        }
    }

    if silent {
        // A standing-by computer: not the silent one and not the home one (the home one comes
        // back through give-back), online, with an AI test that passed recently.
        let mut ready: Vec<&ComputerFacts> = state
            .computers
            .iter()
            .filter(|c| c.id != placed && c.id != home)
            .filter(|c| online(c, now, rules))
            .filter(|c| ai_time(c, now).is_some_and(|at| now - at <= rules.ai_fresh))
            .collect();
        // The most recently tested first, then by id, so the choice is the same on every machine.
        ready.sort_by_key(|c| (std::cmp::Reverse(ai_time(c, now)), c.id));
        return Some(match ready.first() {
            Some(to) => Change::Move(Move {
                reason: Reason::Takeover,
                from: placed,
                to: to.id,
                agents: movers(state, to.id),
            }),
            None => {
                // The agents wait on a silent standby while the home computer is back online and
                // only waiting for give-back readiness: it will take them in a minute or two, so
                // no alert is raised (it would raise and clear itself, a flap).
                let home_back =
                    placed != home && computer(state, home).is_some_and(|h| online(h, now, rules));
                if home_back {
                    return None;
                }
                Change::Blocked { placed }
            }
        });
    }

    // Catch-up: an agent that was off during a move and is on now joins the others.
    let agents = movers(state, placed);
    if agents.is_empty() {
        return None;
    }
    Some(Change::Move(Move {
        reason: if placed == home {
            Reason::Giveback
        } else {
            Reason::Takeover
        },
        from: placed,
        to: placed,
        agents,
    }))
}
