//! Write what happened to an approval, and take trust back when it should be taken back.
//!
//! [`record`] is one unit: the mode is lowered (when an edit, an undo or a complaint says so), the
//! ledger row is appended and the `trust.withdrawn` activity line is written. They commit together or
//! not at all, so trust is never withdrawn without its row and a row never says "withdrawn" when the
//! mode did not move. The caller may hand in a pool (the unit is its own transaction) or its own
//! transaction (the unit joins it and the caller commits).
//!
//! Cost: one locked primary key read of the mode, one setting read, one read of the opened time, one
//! read of the resolving row, one insert, and (only when trust is taken back) one update and one
//! activity line.

use buzz_core::ss::clock::Clock;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::{Acquire, PgConnection, Postgres};
use ss_p6_rules::trust::{self as rule, Event, Mode, WithdrawTo};
use uuid::Uuid;

use crate::ss::activity::{self, ActivityError, Actor, Entry, Target};

use super::ACTION_WITHDRAWN;

/// Why a trust call failed.
#[derive(Debug, thiserror::Error)]
pub enum TrustError {
    /// No kind of ask has this key.
    #[error("no kind of ask is called {0}")]
    UnknownType(String),
    /// The approval already has its resolving row: an approval is resolved once.
    #[error("that approval was already resolved")]
    AlreadyResolved,
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// The activity line could not be written, so nothing was changed.
    #[error("activity log error: {0}")]
    Activity(#[from] ActivityError),
}

/// What happened to an approval.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutcomeKind {
    /// An admin approved it as it was drafted.
    Approved,
    /// An admin changed it, then approved it (or changed it after it went ahead). Takes trust back.
    Edited,
    /// An admin turned it down.
    Rejected,
    /// An admin undid what it did. Takes trust back.
    Undone,
    /// A client or owner complained about it. Takes trust back.
    Complaint,
}

impl OutcomeKind {
    fn event(self) -> Option<Event> {
        match self {
            OutcomeKind::Edited => Some(Event::Edited),
            OutcomeKind::Undone => Some(Event::Undone),
            OutcomeKind::Complaint => Some(Event::Complaint),
            OutcomeKind::Approved | OutcomeKind::Rejected => None,
        }
    }

    fn ledger_outcome(self) -> &'static str {
        match self {
            OutcomeKind::Approved => "approved_unchanged",
            OutcomeKind::Edited => "approved_edited",
            OutcomeKind::Rejected => "rejected",
            OutcomeKind::Undone => "undone",
            OutcomeKind::Complaint => "complaint",
        }
    }

    /// An approval is resolved by these; the others are things that happen to it afterwards.
    fn resolves(self) -> bool {
        matches!(
            self,
            OutcomeKind::Approved | OutcomeKind::Edited | OutcomeKind::Rejected
        )
    }

    fn event_name(self) -> &'static str {
        match self {
            OutcomeKind::Edited => "edited",
            OutcomeKind::Undone => "undone",
            OutcomeKind::Complaint => "complaint",
            OutcomeKind::Approved => "approved",
            OutcomeKind::Rejected => "rejected",
        }
    }
}

/// One thing that happened to one approval of one kind of ask.
#[derive(Debug, Clone)]
pub struct Outcome<'a> {
    /// The kind of ask, for example `posts_schedule`.
    pub approval_type: &'a str,
    /// The approval, when the owning phase has one.
    pub approval: Option<Uuid>,
    /// What happened.
    pub kind: OutcomeKind,
    /// Who did it.
    pub actor: Actor,
    /// When it happened.
    pub at: DateTime<Utc>,
}

impl<'a> Outcome<'a> {
    /// An outcome that happened now, as the clock says (the canary test clock moves it).
    pub fn new(
        approval_type: &'a str,
        approval: Option<Uuid>,
        kind: OutcomeKind,
        actor: Actor,
        clock: &dyn Clock,
    ) -> Self {
        Self {
            approval_type,
            approval,
            kind,
            actor,
            at: clock.now(),
        }
    }

    /// The same outcome at another time (a test clock, a replay).
    pub fn at(mut self, at: DateTime<Utc>) -> Self {
        self.at = at;
        self
    }
}

/// Trust that was taken back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Withdrawn {
    /// The mode before.
    pub from: Mode,
    /// The mode after.
    pub to: Mode,
}

/// What [`record`] wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recorded {
    /// The ledger row's id.
    pub ledger_id: i64,
    /// Set when this outcome took trust back.
    pub withdrawn: Option<Withdrawn>,
}

/// The value in force for a setting, read on the caller's connection: the newest stored version, or
/// the registry default when the key has no row yet. The Phase 6 code reads settings through this
/// instead of `settings::get`, whose error type carries more than a plain database failure.
pub(crate) async fn setting_value(
    conn: &mut PgConnection,
    key: &str,
) -> Result<Value, sqlx::Error> {
    let def = buzz_core::ss::settings::def(key)
        .ok_or_else(|| sqlx::Error::Protocol(format!("no setting named {key}")))?;
    Ok(buzz_db::ss_settings::latest(conn, key)
        .await?
        .map_or_else(|| def.default.clone(), |(_, value)| value))
}

// A setting always holds the kind it was registered with; anything else reads as "nothing", which
// every caller treats as the strictest answer (a spot check of 0 asks every time).
pub(super) async fn int_setting(conn: &mut PgConnection, key: &str) -> Result<i64, TrustError> {
    Ok(setting_value(conn, key).await?.as_i64().unwrap_or(0))
}

async fn bool_setting(conn: &mut PgConnection, key: &str) -> Result<bool, TrustError> {
    Ok(setting_value(conn, key).await?.as_bool().unwrap_or(false))
}

fn actor_columns(actor: &Actor) -> (&'static str, Option<String>) {
    match actor {
        Actor::Person(id) | Actor::Entrepreneur(id) => ("person", Some(id.to_string())),
        Actor::Agent { slug, .. } => ("agent", Some(slug.clone())),
        Actor::System => ("system", None),
    }
}

fn is_unique_violation(error: &sqlx::Error) -> bool {
    matches!(error, sqlx::Error::Database(db) if db.code().as_deref() == Some("23505"))
}

/// Write what happened to an approval. See the module notes for what commits together.
///
/// Lock order, for every caller (T35 included): the kind's `ss_trust` row first, then the ledger
/// insert (the resolved-once index), then the kind's summary row for the hour (`ss_trust_hourly`,
/// taken by the ledger trigger), then the audit lock (a withdrawal only). A caller that touches two
/// approval kinds in one transaction must do them in a fixed order, `approval_type` ascending, or two
/// such transactions can deadlock on the two summary rows. Keep the transaction short: the summary
/// row of the kind and hour stays locked until it commits.
pub async fn record<'c, A>(db: A, outcome: Outcome<'_>) -> Result<Recorded, TrustError>
where
    A: Acquire<'c, Database = Postgres>,
{
    let mut tx = db.begin().await?;
    let kind_row = buzz_db::ss_p6::trust::type_by_key(&mut tx, outcome.approval_type)
        .await?
        .ok_or_else(|| TrustError::UnknownType(outcome.approval_type.to_owned()))?;

    // 1. Take trust back first: if the ledger row below cannot be written the whole unit rolls back
    //    and the mode is where it was.
    let mut withdrawn = None;
    if let Some(event) = outcome.kind.event() {
        if !kind_row.always_admin {
            if let Some(stored) =
                buzz_db::ss_p6::trust::mode_for_update(&mut tx, outcome.approval_type).await?
            {
                let from = Mode::from_stored(&stored);
                let to_spot = bool_setting(&mut tx, "trust.withdraw_to_spot_check").await?;
                let target = if to_spot {
                    WithdrawTo::SpotCheck
                } else {
                    WithdrawTo::Ask
                };
                let to = rule::after_event(from, event, target);
                if to != from {
                    buzz_db::ss_p6::trust::set_mode(
                        &mut tx,
                        outcome.approval_type,
                        to.key(),
                        outcome.at,
                        None,
                    )
                    .await?;
                    withdrawn = Some(Withdrawn { from, to });
                }
            }
        }
    }

    // 2. The ledger row. An approval is resolved once; what happens to it afterwards is a new row
    //    that points at the resolving row.
    let existing = match outcome.approval {
        Some(id) => buzz_db::ss_p6::trust::resolving_row(&mut tx, id).await?,
        None => None,
    };
    let reverses_id = if outcome.kind.resolves() && outcome.kind != OutcomeKind::Edited {
        None
    } else {
        existing
    };
    let seen_at = match outcome.approval {
        Some(id) if outcome.kind.resolves() && reverses_id.is_none() => {
            buzz_db::ss_p6::trust::seen_at(&mut tx, id).await?
        }
        _ => None,
    };
    let (actor_kind, actor_id) = actor_columns(&outcome.actor);
    let ledger_id = buzz_db::ss_p6::trust::insert_ledger(
        &mut tx,
        &buzz_db::ss_p6::trust::NewLedgerRow {
            approval_type: outcome.approval_type,
            approval_id: outcome.approval,
            outcome: outcome.kind.ledger_outcome(),
            actor_kind,
            actor_id: actor_id.as_deref(),
            seen_at,
            decided_at: outcome.at,
            reverses_id,
        },
    )
    .await
    .map_err(|e| {
        if is_unique_violation(&e) {
            TrustError::AlreadyResolved
        } else {
            TrustError::Database(e)
        }
    })?;

    // 3. The line the owner reads, last: it holds the audit chain lock until the unit ends.
    if let Some(Withdrawn { from, to }) = withdrawn {
        let details: Value = json!({
            "approvalType": outcome.approval_type,
            "from": from.key(),
            "to": to.key(),
            "because": outcome.kind.event_name(),
            "ledgerId": ledger_id,
            "approvalId": outcome.approval,
        });
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::system(),
                action: ACTION_WITHDRAWN,
                target: Target::new("approval_type", outcome.approval_type),
                details,
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Recorded {
        ledger_id,
        withdrawn,
    })
}
