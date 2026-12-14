//! The activity log: who did what to what, and when.
//!
//! Lines live in `audit_log` (migration 1003) on Colony's per-community hash chain, are
//! append-only for everyone, and are read newest first in keyset pages.
//!
//! Cost shape, writing: [`record`] is one advisory lock, one primary key lookup and one insert,
//! inside the caller's transaction.
//!
//! Cost shape, reading: [`page`] reads `limit + 1` entries from one of three partial indexes
//! (time, who, what; each ends in `created_at DESC, id DESC`) and stops. It never counts, never
//! uses OFFSET and does one query per page, whatever the log's size.

use std::fmt;
use std::str::FromStr;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get as get_route;
use axum::{Json, Router};
use chrono::{DateTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder, Row as _};
use uuid::Uuid;

use buzz_audit::{ActivityFields, AuditError, NewActivityEntry};
use buzz_core::tenant::SS_COMMUNITY_ID;
use buzz_core::CommunityId;

use super::auth::{MaybeSession, Permission};

/// Rows in a page when the caller does not say.
pub const DEFAULT_LIMIT: u16 = 50;
/// The most rows one page may hold.
pub const MAX_LIMIT: u16 = 200;

/// What reading the log needs. The Roles board has no row for the log (it sits in Settings next
/// to People and access), so it asks for the permission that guards that group: Everything only.
pub const VIEW_ACTIVITY: Permission = Permission::ConnectAccountsInviteAdmins;

/// Every action a Phase 1 line may carry. [`record`] refuses any other name, so a typo in a
/// caller cannot create a line nobody can filter for. A later phase adds its actions here.
pub const ACTIONS: [&str; 31] = [
    "admin.link_requested",
    "admin.signed_in",
    "admin.signed_out",
    "admin.signed_out_everywhere",
    "admin.invited",
    "admin.invite_accepted",
    "admin.role_changed",
    "admin.removed",
    "admin.profile_changed",
    "computer.linked",
    "computer.renamed",
    "agents.home_set",
    "agents.took_over",
    "agents.gave_back",
    "connection.connected",
    "connection.healthy",
    "connection.needs_attention",
    "setting.changed",
    // Phase 5: an admin unlocked an entrepreneur's sign-in after too many tries (P5-T27).
    "entrepreneur.sign_in_unlocked",
    "standin.auto_approved",
    "standin.failing",
    "standin.handed_off",
    "trust.mode_changed",
    "trust.withdrawn",
    "template.fell_back_to_english",
    "agent.instructions_changed",
    "lead.added",
    "pipeline.card_moved",
    "stop_list.added",
    "stop_list.exported",
    "stop_list.removed",
];

/// Who did it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Actor {
    /// A signed-in admin.
    Person(Uuid),
    /// One of the agents, and the admin who owns it.
    Agent {
        /// The agent's slug, for example `scout`.
        slug: String,
        /// The admin who owns the agent.
        owner_admin_id: Uuid,
    },
    /// The system itself (a scheduled check, a migration).
    System,
    /// An entrepreneur acting in the portal. Stored as actor kind `person` with the entrepreneur's
    /// id, so `who=person:<id>` finds their lines. They are not an admin, so no admin is
    /// responsible for the line ([`Actor::admin_id`] is `None`).
    Entrepreneur(Uuid),
}

impl Actor {
    /// A signed-in admin.
    pub fn admin(id: Uuid) -> Self {
        Actor::Person(id)
    }

    /// An agent, owned by `owner_admin_id`.
    pub fn agent(slug: impl Into<String>, owner_admin_id: Uuid) -> Self {
        Actor::Agent {
            slug: slug.into(),
            owner_admin_id,
        }
    }

    /// The system itself.
    pub fn system() -> Self {
        Actor::System
    }

    /// The admin responsible: the person, or the agent's owner. `None` for the system.
    pub fn admin_id(&self) -> Option<Uuid> {
        match self {
            Actor::Person(id) => Some(*id),
            Actor::Agent { owner_admin_id, .. } => Some(*owner_admin_id),
            Actor::System | Actor::Entrepreneur(_) => None,
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Actor::Person(_) | Actor::Entrepreneur(_) => "person",
            Actor::Agent { .. } => "agent",
            Actor::System => "system",
        }
    }

    fn id_text(&self) -> Option<String> {
        match self {
            Actor::Person(id) | Actor::Entrepreneur(id) => Some(id.to_string()),
            Actor::Agent { slug, .. } => Some(slug.clone()),
            Actor::System => None,
        }
    }

    fn owner(&self) -> Option<Uuid> {
        match self {
            Actor::Agent { owner_admin_id, .. } => Some(*owner_admin_id),
            _ => None,
        }
    }
}

/// What was acted on, for example `Target::new("setting", "computers.takeover_minutes")`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Target {
    /// The kind of thing: `setting`, `admin`, `computer`, `agent`, `connection`.
    pub kind: String,
    /// Which one.
    pub id: String,
}

impl Target {
    /// A target of `kind` named `id`.
    pub fn new(kind: impl Into<String>, id: impl ToString) -> Self {
        Self {
            kind: kind.into(),
            id: id.to_string(),
        }
    }
}

/// One line to record.
#[derive(Debug, Clone)]
pub struct Entry<'a> {
    /// Who did it.
    pub actor: Actor,
    /// What they did: one of [`ACTIONS`].
    pub action: &'a str,
    /// What they did it to.
    pub target: Target,
    /// What the action carried. Never a secret: it is shown to admins.
    pub details: Value,
}

/// Why a line could not be recorded or read.
#[derive(Debug, thiserror::Error)]
pub enum ActivityError {
    /// The action is not in [`ACTIONS`].
    #[error("unknown activity action {0}")]
    UnknownAction(String),
    /// The hash chain could not be extended.
    #[error("audit chain error: {0}")]
    Audit(#[from] AuditError),
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// The action lists that are chained after [`ACTIONS`]: each later phase's module lists its own
/// actions beside its code and is named here.
fn later_action_lists() -> [&'static [&'static str]; 6] {
    [
        &super::jobs::ACTIONS,
        &super::campaigns::ACTIONS,
        &super::daily_lists::ACTIONS,
        &super::testmode::ACTIONS,
        // Phase 6 areas own their actions: one term each (a later area adds its own line).
        &super::p6::budgets::ACTIONS,
        &super::p6::browser::ACTIONS,
    ]
}

/// Whether `action` is one the activity log accepts: Phase 1's [`ACTIONS`] or a chained list.
pub fn is_known_action(action: &str) -> bool {
    ACTIONS.contains(&action)
        || later_action_lists()
            .iter()
            .any(|list| list.contains(&action))
}

/// Write one activity line inside the caller's transaction and return its `id`.
///
/// The change and its line commit or roll back together, so call it in the transaction of the
/// change it describes. It takes the community's chain lock until that transaction ends, so
/// call it last, right before the commit.
pub async fn record(conn: &mut PgConnection, entry: Entry<'_>) -> Result<i64, ActivityError> {
    if !is_known_action(entry.action) {
        return Err(ActivityError::UnknownAction(entry.action.to_owned()));
    }
    let id = buzz_audit::append_activity(
        conn,
        NewActivityEntry {
            community_id: CommunityId::from_uuid(SS_COMMUNITY_ID),
            action: entry.action.to_owned(),
            fields: ActivityFields {
                actor_kind: entry.actor.kind().to_owned(),
                actor_id: entry.actor.id_text(),
                owner_admin_id: entry.actor.owner(),
                target_kind: entry.target.kind,
                target_id: entry.target.id,
            },
            detail: entry.details,
        },
    )
    .await?;
    Ok(id)
}

/// Write many activity lines in one step (one chain lock, one head read, one insert; see
/// `buzz_audit::append_activity_many`). Every action is validated first, so an unknown name
/// writes nothing. Lines are chained in the order given; callers pass them in id order.
pub async fn record_many(
    conn: &mut PgConnection,
    entries: Vec<Entry<'_>>,
) -> Result<Vec<i64>, ActivityError> {
    for entry in &entries {
        if !is_known_action(entry.action) {
            return Err(ActivityError::UnknownAction(entry.action.to_owned()));
        }
    }
    let rows = entries
        .into_iter()
        .map(|entry| NewActivityEntry {
            community_id: CommunityId::from_uuid(SS_COMMUNITY_ID),
            action: entry.action.to_owned(),
            fields: ActivityFields {
                actor_kind: entry.actor.kind().to_owned(),
                actor_id: entry.actor.id_text(),
                owner_admin_id: entry.actor.owner(),
                target_kind: entry.target.kind,
                target_id: entry.target.id,
            },
            detail: entry.details,
        })
        .collect();
    Ok(buzz_audit::append_activity_many(conn, rows).await?)
}

/// Who to look for. Parsed from `person:<admin id>`, `agent:<slug>` or `system`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActorRef {
    /// One admin.
    Person(Uuid),
    /// One agent, by slug.
    Agent(String),
    /// The system.
    System,
}

impl FromStr for ActorRef {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        if text == "system" {
            return Ok(ActorRef::System);
        }
        match text.split_once(':') {
            Some(("person", id)) => Uuid::parse_str(id).map(ActorRef::Person).map_err(|_| ()),
            Some(("agent", slug)) if !slug.is_empty() => Ok(ActorRef::Agent(slug.to_owned())),
            _ => Err(()),
        }
    }
}

/// What to show. Every part is optional; all that are given must match.
#[derive(Debug, Clone, Default)]
pub struct Filter {
    /// Only lines by this actor.
    pub who: Option<ActorRef>,
    /// Only lines with exactly this action.
    pub what: Option<String>,
    /// Only lines at or after this instant.
    pub from: Option<DateTime<Utc>>,
    /// Only lines before this instant.
    pub to: Option<DateTime<Utc>>,
}

/// Where the next page starts: the last line of the page before, as (time, id).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    /// The last line's time, to the microsecond.
    pub created_at: DateTime<Utc>,
    /// The last line's id (breaks ties between lines at the same instant).
    pub id: i64,
}

impl fmt::Display for Cursor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.created_at.timestamp_micros(), self.id)
    }
}

impl FromStr for Cursor {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let (micros, id) = text.split_once('.').ok_or(())?;
        let micros: i64 = micros.parse().map_err(|_| ())?;
        let id: i64 = id.parse().map_err(|_| ())?;
        let created_at = Utc.timestamp_micros(micros).single().ok_or(())?;
        Ok(Cursor { created_at, id })
    }
}

/// Who acted, as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ActorOut {
    /// `person`, `agent` or `system`.
    pub kind: String,
    /// The admin id or agent slug; `None` for the system.
    pub id: Option<String>,
    /// The admin who owns the acting agent.
    pub owner_admin_id: Option<Uuid>,
}

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ActivityRow {
    /// The line's id, increasing with time.
    pub id: i64,
    /// When it happened (UTC; screens show Africa/Johannesburg).
    pub at: DateTime<Utc>,
    /// Who did it.
    pub actor: ActorOut,
    /// What they did.
    pub action: String,
    /// What they did it to.
    pub target: Target,
    /// What the action carried.
    pub details: Value,
}

/// One page, newest first.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// The lines.
    pub rows: Vec<ActivityRow>,
    /// Pass this back for the next page; `None` when there is no more.
    pub next: Option<Cursor>,
}

/// Read one page of the log, newest first.
///
/// `cursor` is the `next` of the page before (or `None` for the first page). Pages never repeat
/// or skip a line, even when many lines share an instant: the order is (time, id) and the cursor
/// is the last pair seen. A line recorded while someone is paging appears on a fresh first page,
/// not in the middle of the pages being read. `limit` is clamped to 1 to [`MAX_LIMIT`].
pub async fn page(
    pool: &PgPool,
    filter: Filter,
    cursor: Option<Cursor>,
    limit: u16,
) -> Result<Page, ActivityError> {
    let limit = limit.clamp(1, MAX_LIMIT);

    let mut query: QueryBuilder<Postgres> = QueryBuilder::new(
        "SELECT id, created_at, actor_kind, actor_id, owner_admin_id, action, \
                target_kind, target_id, detail \
         FROM audit_log \
         WHERE community_id = ",
    );
    query.push_bind(SS_COMMUNITY_ID);
    // Repeats the partial indexes' predicate, so they can be used.
    query.push(" AND actor_kind IS NOT NULL");
    match &filter.who {
        Some(ActorRef::Person(id)) => {
            query.push(" AND actor_kind = 'person' AND actor_id = ");
            query.push_bind(id.to_string());
        }
        Some(ActorRef::Agent(slug)) => {
            query.push(" AND actor_kind = 'agent' AND actor_id = ");
            query.push_bind(slug.clone());
        }
        Some(ActorRef::System) => {
            query.push(" AND actor_kind = 'system' AND actor_id IS NULL");
        }
        None => {}
    }
    if let Some(what) = &filter.what {
        query.push(" AND action = ");
        query.push_bind(what.clone());
    }
    if let Some(from) = filter.from {
        query.push(" AND created_at >= ");
        query.push_bind(from);
    }
    if let Some(to) = filter.to {
        query.push(" AND created_at < ");
        query.push_bind(to);
    }
    if let Some(cursor) = cursor {
        query.push(" AND (created_at, id) < (");
        query.push_bind(cursor.created_at);
        query.push(", ");
        query.push_bind(cursor.id);
        query.push(")");
    }
    query.push(" ORDER BY created_at DESC, id DESC LIMIT ");
    query.push_bind(i64::from(limit) + 1);

    let fetched = query.build().fetch_all(pool).await?;
    let mut rows: Vec<ActivityRow> = fetched
        .iter()
        .map(|row| ActivityRow {
            id: row.get("id"),
            at: row.get("created_at"),
            actor: ActorOut {
                kind: row.get("actor_kind"),
                id: row.get("actor_id"),
                owner_admin_id: row.get("owner_admin_id"),
            },
            action: row.get("action"),
            target: Target {
                kind: row.get("target_kind"),
                id: row.get("target_id"),
            },
            details: row.get::<Option<Value>, _>("detail").unwrap_or(Value::Null),
        })
        .collect();
    // One extra row was asked for: if it came back there is another page.
    let next = if rows.len() > usize::from(limit) {
        rows.truncate(usize::from(limit));
        rows.last().map(|last| Cursor {
            created_at: last.at,
            id: last.id,
        })
    } else {
        None
    };
    Ok(Page { rows, next })
}

// ---- HTTP ---------------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
struct PageParams {
    who: Option<String>,
    what: Option<String>,
    from: Option<String>,
    to: Option<String>,
    cursor: Option<String>,
}

fn error(status: StatusCode, code: &str, message: &str) -> Response {
    (status, Json(json!({"error": message, "code": code}))).into_response()
}

/// An empty value (`?who=`) is the same as leaving it out: a filter form sends all of them.
fn present(value: Option<String>) -> Option<String> {
    value.filter(|v| !v.is_empty())
}

fn instant(value: Option<String>) -> Result<Option<DateTime<Utc>>, ()> {
    present(value)
        .map(|text| {
            DateTime::parse_from_rfc3339(&text)
                .map(|t| t.with_timezone(&Utc))
                .map_err(|_| ())
        })
        .transpose()
}

async fn get_activity(
    State(pool): State<PgPool>,
    MaybeSession(session): MaybeSession,
    Query(params): Query<PageParams>,
) -> Response {
    let Some(session) = session else {
        return error(
            StatusCode::UNAUTHORIZED,
            "not_signed_in",
            "Sign in to continue.",
        );
    };
    if !session.allows(VIEW_ACTIVITY) {
        return error(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have permission to see the activity log.",
        );
    }
    let who = match present(params.who)
        .map(|w| w.parse::<ActorRef>())
        .transpose()
    {
        Ok(who) => who,
        Err(()) => {
            return error(
                StatusCode::BAD_REQUEST,
                "bad_who",
                "Use who=person:<id>, who=agent:<name> or who=system.",
            )
        }
    };
    let (Ok(from), Ok(to)) = (instant(params.from), instant(params.to)) else {
        return error(
            StatusCode::BAD_REQUEST,
            "bad_time",
            "Use dates like 2026-12-01T00:00:00Z.",
        );
    };
    let cursor = match present(params.cursor)
        .map(|c| c.parse::<Cursor>())
        .transpose()
    {
        Ok(cursor) => cursor,
        Err(()) => {
            return error(
                StatusCode::BAD_REQUEST,
                "bad_cursor",
                "That page marker is not valid. Start again from the first page.",
            )
        }
    };
    let filter = Filter {
        who,
        what: present(params.what),
        from,
        to,
    };
    match page(&pool, filter, cursor, DEFAULT_LIMIT).await {
        Ok(page) => Json(json!({
            "rows": page.rows,
            "next": page.next.map(|c| c.to_string()),
        }))
        .into_response(),
        Err(e) => {
            tracing::error!(error = %e, "activity page failed");
            error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "Something went wrong. Try again.",
            )
        }
    }
}

/// `GET /api/ss/activity?who=&what=&from=&to=&cursor=`. Needs an `AdminSession` holding
/// [`VIEW_ACTIVITY`]; until Task 9's sign-in layer exists every request is 401.
pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/api/ss/activity", get_route(get_activity))
        .with_state(pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_round_trips() {
        let cursor = Cursor {
            created_at: Utc.timestamp_micros(1_765_000_000_123_456).unwrap(),
            id: 42,
        };
        assert_eq!(cursor.to_string().parse::<Cursor>(), Ok(cursor));
    }

    #[test]
    fn bad_cursors_are_refused() {
        for text in [
            "",
            "1",
            "a.b",
            "1.",
            ".1",
            "1.2.3",
            "99999999999999999999.1",
        ] {
            assert!(text.parse::<Cursor>().is_err(), "{text:?}");
        }
    }

    #[test]
    fn who_parses_the_three_kinds() {
        let id = Uuid::from_u128(7);
        assert_eq!(
            format!("person:{id}").parse::<ActorRef>(),
            Ok(ActorRef::Person(id))
        );
        assert_eq!(
            "agent:scout".parse::<ActorRef>(),
            Ok(ActorRef::Agent("scout".into()))
        );
        assert_eq!("system".parse::<ActorRef>(), Ok(ActorRef::System));
        for text in ["", "person:", "person:nope", "agent:", "robot:x", "System"] {
            assert!(text.parse::<ActorRef>().is_err(), "{text:?}");
        }
    }

    #[test]
    fn every_phase_one_action_is_listed_once() {
        let mut names = ACTIONS.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 31);
        // The column is VARCHAR(64).
        assert!(ACTIONS.iter().all(|a| a.len() <= 64));
    }

    /// Phase 1's list and the chained lists together: no name twice (a name listed in two places
    /// would be owned by two modules), every name fits the column, and the names the job queue
    /// and test mode write are all accepted.
    #[test]
    fn every_chained_action_is_listed_once_and_fits() {
        let mut all: Vec<&str> = ACTIONS.to_vec();
        for list in later_action_lists() {
            all.extend(list.iter().copied());
        }
        let total = all.len();
        all.sort_unstable();
        all.dedup();
        assert_eq!(all.len(), total, "an action is listed twice");
        assert!(all.iter().all(|a| !a.is_empty() && a.len() <= 64));
        for name in [
            "agent.paused_at_cap",
            "job.failed",
            "clock.changed",
            "test.simulated",
            "testclock.advanced",
            "testmode.changed",
        ] {
            assert!(is_known_action(name), "{name} is not accepted");
        }
        assert!(!is_known_action("job.nonsense"));
    }
}
