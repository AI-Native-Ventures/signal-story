//! The move core: who moves a card, the rules, the hooks and [`move_in_tx`].
//!
//! [`move_in_tx`] is the one place a card changes stage (the routes, the reply handler and
//! billing all call it), and [`on_enter`] registers what must happen in the same transaction when
//! a card enters a stage (Phase 3 registers the Designer job for Said Build it).
//!
//! What a move does, in the caller's transaction and all or nothing: lock the card, refuse when
//! it is no longer in the stage the caller saw (`stage_changed`), apply the rules of
//! `buzz_core::ss::stage` (a hand move into Paying or out of it is refused: only a payment sets
//! Paying and only billing leaves it), write the stage, append one `ss_stage_events` row, run the
//! stage's hooks, write the activity line `pipeline.card_moved { from, to }`. If a hook fails the
//! move is undone (a savepoint), even when the caller then commits.
//!
//! A hand move never writes an `ss_notice_consents` row: only the owner's own reply or the tick
//! on the pay screen can.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, OnceLock, RwLock};

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::{PgConnection, Postgres, Transaction};
use uuid::Uuid;

use buzz_core::ss::stage::{self, Stage};
use buzz_db::ss_stage_events::{self, NewEvent, StageEventRow};

use crate::ss::activity::{self, ActivityError, Actor, Entry, Target};

// ---- moving a card ---------------------------------------------------------------------------

/// Who moved a card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveActor {
    /// A signed-in admin, by hand.
    Admin(Uuid),
    /// One of the agents, and the admin who owns it.
    Agent {
        /// The agent's slug.
        slug: String,
        /// The admin who owns the agent.
        owner_admin_id: Uuid,
    },
    /// The business owner, by what they replied.
    Owner,
    /// An entrepreneur.
    Entrepreneur(Uuid),
    /// The system (billing, a webhook).
    System,
}

impl MoveActor {
    fn kind(&self) -> &'static str {
        match self {
            MoveActor::Admin(_) => "admin",
            MoveActor::Agent { .. } => "agent",
            MoveActor::Owner => "owner",
            MoveActor::Entrepreneur(_) => "entrepreneur",
            MoveActor::System => "system",
        }
    }

    fn id(&self) -> Option<String> {
        match self {
            MoveActor::Admin(id) | MoveActor::Entrepreneur(id) => Some(id.to_string()),
            MoveActor::Agent { slug, .. } => Some(slug.clone()),
            MoveActor::Owner | MoveActor::System => None,
        }
    }

    /// The activity log knows people, agents and the system. The owner's reply is recorded by the
    /// system (the stage event keeps the `owner` kind).
    fn activity_actor(&self) -> Actor {
        match self {
            MoveActor::Admin(id) => Actor::admin(*id),
            MoveActor::Agent {
                slug,
                owner_admin_id,
            } => Actor::agent(slug.clone(), *owner_admin_id),
            MoveActor::Entrepreneur(id) => Actor::Entrepreneur(*id),
            MoveActor::Owner | MoveActor::System => Actor::system(),
        }
    }
}

/// What proves a move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvidenceKind {
    /// A message (the owner's reply, an offer going out).
    Message,
    /// An admin did it by hand.
    Manual,
    /// A payment.
    Payment,
    /// The system decided.
    System,
}

impl EvidenceKind {
    fn as_str(self) -> &'static str {
        match self {
            EvidenceKind::Message => "message",
            EvidenceKind::Manual => "manual",
            EvidenceKind::Payment => "payment",
            EvidenceKind::System => "system",
        }
    }
}

/// The proof of a move: its kind and, when there is one, what to look up (a message id, ...).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Evidence {
    /// What kind of proof.
    pub kind: EvidenceKind,
    /// The thing to look up.
    pub reference: Option<String>,
}

impl Evidence {
    /// An admin moved it by hand.
    pub fn manual() -> Self {
        Self {
            kind: EvidenceKind::Manual,
            reference: None,
        }
    }
}

/// One card move to make.
#[derive(Debug, Clone)]
pub struct Move {
    /// The business.
    pub business: Uuid,
    /// The stage it goes to.
    pub to: Stage,
    /// The stage the caller saw it in. When the card has moved since, nothing is done.
    pub expected_from: Stage,
    /// Who moves it.
    pub actor: MoveActor,
    /// What proves it.
    pub evidence: Evidence,
}

/// The stage event a move wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageEvent {
    /// The event's id.
    pub id: i64,
    /// The business that moved.
    pub business: Uuid,
    /// Where it was.
    pub from: Option<Stage>,
    /// Where it went.
    pub to: Stage,
    /// When (the transaction's time).
    pub at: DateTime<Utc>,
    /// The actor kind as stored.
    pub actor_kind: String,
    /// The actor id as stored.
    pub actor_id: Option<String>,
    /// The evidence kind as stored.
    pub evidence_kind: String,
    /// The evidence reference as stored.
    pub evidence_ref: Option<String>,
}

impl StageEvent {
    fn from_row(row: StageEventRow) -> Result<Self, MoveError> {
        let parse = |s: &str| Stage::parse(s).ok_or(MoveError::BadStoredStage);
        Ok(Self {
            id: row.id,
            business: row.business_id,
            from: row.from_stage.as_deref().map(parse).transpose()?,
            to: parse(&row.to_stage)?,
            at: row.at,
            actor_kind: row.actor_kind,
            actor_id: row.actor_id,
            evidence_kind: row.evidence_kind,
            evidence_ref: row.evidence_ref,
        })
    }
}

/// A hook refused or failed. Plain text for the log; the person sees only "something went wrong".
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct HookError(pub String);

/// Why a move was not made. Nothing was written.
#[derive(Debug, thiserror::Error)]
pub enum MoveError {
    /// The rules of the board refuse it (Paying, the same stage).
    #[error("move refused: {0:?}")]
    Rule(stage::MoveError),
    /// The card is not in the stage the caller saw.
    #[error("the card is now in {current:?}")]
    Stale {
        /// Where it is now.
        current: Stage,
    },
    /// There is no such lead (a prospect is not a card).
    #[error("no such lead")]
    NotFound,
    /// A stage hook failed, so the move was undone.
    #[error("a stage hook failed: {0}")]
    Hook(#[from] HookError),
    /// The stored stage is not one of the seven (the table's check makes this impossible).
    #[error("the stored stage is not a known stage")]
    BadStoredStage,
    /// The database failed.
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    /// The activity line could not be written.
    #[error("activity log error: {0}")]
    Activity(#[from] ActivityError),
}

type HookFuture<'a> = Pin<Box<dyn Future<Output = Result<(), HookError>> + Send + 'a>>;

/// What runs in the move's transaction when a card enters a stage. It gets the move's connection
/// and the event just written. A hook that returns an error undoes the move.
pub type Hook =
    Arc<dyn for<'a> Fn(&'a mut PgConnection, &'a StageEvent) -> HookFuture<'a> + Send + Sync>;

/// The hooks to run, by the stage a card enters.
#[derive(Clone, Default)]
pub struct Hooks {
    by_stage: Arc<RwLock<HashMap<Stage, Vec<Hook>>>>,
}

impl Hooks {
    /// An empty set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Run `hook` whenever a card enters `stage`.
    pub fn on_enter(&self, stage: Stage, hook: Hook) {
        self.by_stage
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .entry(stage)
            .or_default()
            .push(hook);
    }

    fn for_stage(&self, stage: Stage) -> Vec<Hook> {
        self.by_stage
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&stage)
            .cloned()
            .unwrap_or_default()
    }
}

static GLOBAL_HOOKS: OnceLock<Hooks> = OnceLock::new();

/// The hooks every [`move_in_tx`] runs.
pub fn global_hooks() -> &'static Hooks {
    GLOBAL_HOOKS.get_or_init(Hooks::new)
}

/// Run `hook` in the transaction of every move into `stage`. Registered once at startup.
pub fn on_enter(stage: Stage, hook: Hook) {
    global_hooks().on_enter(stage, hook);
}

/// Options of one move beyond the card, the stage and who.
#[derive(Debug, Default, Clone)]
pub struct MoveOptions {
    /// Why a lead is lost (stored while it is Lost).
    pub lost_reason: Option<String>,
}

/// Move a card, in the caller's transaction, running the hooks registered with [`on_enter`].
///
/// It takes the transaction itself, not a connection: the card's row lock and the stale check
/// only mean something while the caller's transaction is open, so a plain connection does not
/// compile.
///
/// LOCK ORDER. A move takes its locks in this order, and anything that joins its transaction
/// (a hook, a caller that does more work before or after) must keep to it, or two transactions
/// can deadlock:
///
/// 1. the card's row (`lock_card`, `FOR UPDATE`);
/// 2. the stage rollup's advisory lock, taken by the trigger when the stage event is inserted
///    (`pg_advisory_xact_lock(hashtext('ss_stage_rollup'))`, held until the commit);
/// 3. whatever the hooks lock (a Phase 3 hook may lock other rows);
/// 4. the activity log's chain lock (`activity::record`, last, right before the commit).
///
/// So a transaction that already holds the activity chain lock, or the row of another card,
/// must not write a stage event afterwards: it would take 2 after 4 (or after another card's
/// row) while a move takes them the other way round.
pub async fn move_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    mv: Move,
) -> Result<StageEvent, MoveError> {
    move_with(tx, mv, MoveOptions::default(), global_hooks()).await
}

/// [`move_in_tx`] with the options and the hooks given.
pub async fn move_with(
    tx: &mut Transaction<'_, Postgres>,
    mv: Move,
    options: MoveOptions,
    hooks: &Hooks,
) -> Result<StageEvent, MoveError> {
    let stored = ss_stage_events::lock_card(tx, mv.business)
        .await?
        .ok_or(MoveError::NotFound)?;
    let current = Stage::parse(&stored).ok_or(MoveError::BadStoredStage)?;
    if current != mv.expected_from {
        return Err(MoveError::Stale { current });
    }
    check_rules(current, &mv).map_err(MoveError::Rule)?;

    // A savepoint, so a failing hook undoes the move even if the caller goes on and commits.
    let mut inner = sqlx::Acquire::begin(&mut *tx).await?;
    ss_stage_events::set_stage(
        &mut inner,
        mv.business,
        mv.to.as_str(),
        options.lost_reason.as_deref(),
    )
    .await?;
    let row = ss_stage_events::insert_event(
        &mut inner,
        &NewEvent {
            business_id: mv.business,
            from_stage: Some(current.as_str()),
            to_stage: mv.to.as_str(),
            actor_kind: mv.actor.kind(),
            actor_id: mv.actor.id(),
            evidence_kind: mv.evidence.kind.as_str(),
            evidence_ref: mv.evidence.reference.clone(),
        },
    )
    .await?;
    let event = StageEvent::from_row(row)?;
    for hook in hooks.for_stage(mv.to) {
        hook(&mut inner, &event).await?;
    }
    // Last, right before the commit: the activity line takes the log's chain lock.
    activity::record(
        &mut inner,
        Entry {
            actor: mv.actor.activity_actor(),
            action: "pipeline.card_moved",
            target: Target::new("business", mv.business),
            details: json!({"from": current.as_str(), "to": mv.to.as_str()}),
        },
    )
    .await?;
    inner.commit().await?;
    Ok(event)
}

/// The rules of the board for a move from `current`. A hand move (an admin, or manual evidence)
/// follows `can_hand_move`. Any other move needs a different stage; Paying is entered only with a
/// payment as the evidence, by the system (billing), and left only by the system.
fn check_rules(current: Stage, mv: &Move) -> Result<(), stage::MoveError> {
    let by_hand =
        matches!(mv.actor, MoveActor::Admin(_)) || mv.evidence.kind == EvidenceKind::Manual;
    if by_hand {
        return stage::can_hand_move(current, mv.to);
    }
    if current == mv.to {
        return Err(stage::MoveError::SameStage);
    }
    // Paying is entered by billing alone, with a payment as the proof: an agent, the owner or an
    // entrepreneur cannot enter it, whatever evidence they bring.
    if mv.to == Stage::Paying
        && (mv.actor != MoveActor::System || mv.evidence.kind != EvidenceKind::Payment)
    {
        return Err(stage::MoveError::PayingNeedsPayment);
    }
    if current == Stage::Paying && mv.actor != MoveActor::System {
        return Err(stage::MoveError::PayingIsOwnedByBilling);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_for_hand_and_system_moves() {
        let admin = |to| Move {
            business: Uuid::nil(),
            to,
            expected_from: Stage::OfferSent,
            actor: MoveActor::Admin(Uuid::nil()),
            evidence: Evidence::manual(),
        };
        assert_eq!(check_rules(Stage::OfferSent, &admin(Stage::Lost)), Ok(()));
        assert_eq!(
            check_rules(Stage::OfferSent, &admin(Stage::Paying)),
            Err(stage::MoveError::PayingNeedsPayment)
        );
        assert_eq!(
            check_rules(Stage::Paying, &admin(Stage::Lost)),
            Err(stage::MoveError::PayingIsOwnedByBilling)
        );
        assert_eq!(
            check_rules(Stage::OfferSent, &admin(Stage::OfferSent)),
            Err(stage::MoveError::SameStage)
        );
        let system = |to, kind, actor| Move {
            business: Uuid::nil(),
            to,
            expected_from: Stage::OpenedNotPaying,
            actor,
            evidence: Evidence {
                kind,
                reference: None,
            },
        };
        assert_eq!(
            check_rules(
                Stage::OpenedNotPaying,
                &system(Stage::Paying, EvidenceKind::Payment, MoveActor::System)
            ),
            Ok(())
        );
        // Only a payment sets Paying, whoever asks.
        assert_eq!(
            check_rules(
                Stage::OpenedNotPaying,
                &system(Stage::Paying, EvidenceKind::Message, MoveActor::Owner)
            ),
            Err(stage::MoveError::PayingNeedsPayment)
        );
        // Only the system (billing) leaves Paying.
        assert_eq!(
            check_rules(
                Stage::Paying,
                &system(Stage::Lost, EvidenceKind::Message, MoveActor::Owner)
            ),
            Err(stage::MoveError::PayingIsOwnedByBilling)
        );
        assert_eq!(
            check_rules(
                Stage::Paying,
                &system(Stage::Lost, EvidenceKind::System, MoveActor::System)
            ),
            Ok(())
        );
    }

    /// Paying is entered by billing alone: an agent with payment evidence is not billing.
    #[test]
    fn an_agent_cannot_enter_paying_even_with_payment_evidence() {
        let by = |actor, kind| Move {
            business: Uuid::nil(),
            to: Stage::Paying,
            expected_from: Stage::OpenedNotPaying,
            actor,
            evidence: Evidence {
                kind,
                reference: Some("pay_1".into()),
            },
        };
        let agent = MoveActor::Agent {
            slug: "closer".into(),
            owner_admin_id: Uuid::nil(),
        };
        for actor in [
            agent,
            MoveActor::Owner,
            MoveActor::Entrepreneur(Uuid::nil()),
        ] {
            assert_eq!(
                check_rules(
                    Stage::OpenedNotPaying,
                    &by(actor.clone(), EvidenceKind::Payment)
                ),
                Err(stage::MoveError::PayingNeedsPayment),
                "{actor:?}"
            );
        }
        assert_eq!(
            check_rules(
                Stage::OpenedNotPaying,
                &by(MoveActor::System, EvidenceKind::Payment)
            ),
            Ok(())
        );
    }
}
