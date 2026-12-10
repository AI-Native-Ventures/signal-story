//! Signal Story pipeline: stage changes (`ss_stage_events`, append only) and the board's reads.
//!
//! Every function takes a connection so the caller owns the transaction: a card move, its stage
//! history line, its activity line and whatever a stage hook does commit or roll back together.
//!
//! A business's stage lives on its `ss_businesses` row; every change of it is also one row here.
//! The board only ever reads accepted businesses (leads).
//!
//! # Cost shape (measured at 500,000 businesses and 2,000,000 stage events, see the PR)
//!
//! * [`column_counts`]: one `GROUP BY stage` over the accepted businesses (a parallel scan of the
//!   table, about 50 ms at 500,000).
//! * [`stuck_counts`]: one range count over `(stage, stage_changed_at DESC, id DESC) WHERE
//!   accepted_at IS NOT NULL` (migration 1115), index only.
//! * [`top_cards`]: seven branches, each an ordered index scan on the same index that stops at
//!   five rows: 35 index entries.
//! * [`column_page`]: the same scan, `limit + 1` rows, keyset.
//! * the funnel (`ss_stage_rollup`): see that module.
//! * [`lock_card`], [`set_stage`], [`insert_event`]: one row lock (primary key), one update, one
//!   insert (and the trigger's upserts, migration 1116).

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

use super::ss_stage_rollup::{funnel_query, RollupWindow};

/// One row of `ss_stage_events`.
#[derive(Debug, Clone, FromRow)]
pub struct StageEventRow {
    /// The event's id.
    pub id: i64,
    /// The business that moved.
    pub business_id: Uuid,
    /// Where it was (`None` when it entered the pipeline).
    pub from_stage: Option<String>,
    /// Where it went.
    pub to_stage: String,
    /// When.
    pub at: DateTime<Utc>,
    /// `admin`, `agent`, `owner`, `entrepreneur` or `system`.
    pub actor_kind: String,
    /// Who, as text (an admin id, an agent slug, a thread, ...).
    pub actor_id: Option<String>,
    /// `message`, `manual`, `payment` or `system`.
    pub evidence_kind: String,
    /// What proves it (a message id, a payment id, ...).
    pub evidence_ref: Option<String>,
}

/// A stage change to record.
#[derive(Debug, Clone)]
pub struct NewEvent<'a> {
    /// The business.
    pub business_id: Uuid,
    /// Where it was; `None` for a business entering the pipeline.
    pub from_stage: Option<&'a str>,
    /// Where it goes.
    pub to_stage: &'a str,
    /// `admin`, `agent`, `owner`, `entrepreneur` or `system`.
    pub actor_kind: &'a str,
    /// Who, as text.
    pub actor_id: Option<String>,
    /// `message`, `manual`, `payment` or `system`.
    pub evidence_kind: &'a str,
    /// What proves it.
    pub evidence_ref: Option<String>,
}

/// Append one stage event stamped with the transaction's time.
pub async fn insert_event(
    conn: &mut PgConnection,
    event: &NewEvent<'_>,
) -> Result<StageEventRow, sqlx::Error> {
    sqlx::query_as(
        "INSERT INTO ss_stage_events \
             (business_id, from_stage, to_stage, actor_kind, actor_id, evidence_kind, evidence_ref) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         RETURNING id, business_id, from_stage, to_stage, at, actor_kind, actor_id, \
                   evidence_kind, evidence_ref",
    )
    .bind(event.business_id)
    .bind(event.from_stage)
    .bind(event.to_stage)
    .bind(event.actor_kind)
    .bind(&event.actor_id)
    .bind(event.evidence_kind)
    .bind(&event.evidence_ref)
    .fetch_one(&mut *conn)
    .await
}

/// Lock one lead's row and return its stored stage. `None` when there is no such lead (a prospect
/// is not a card). Two callers moving the same card run one after the other from here.
pub async fn lock_card(conn: &mut PgConnection, id: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT stage FROM ss_businesses WHERE id = $1 AND accepted_at IS NOT NULL FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// Set a locked card's stage. `lost_reason` is stored while the card is Lost and cleared when it
/// leaves Lost. Stamps the stage time and the activity time with the transaction's time.
pub async fn set_stage(
    conn: &mut PgConnection,
    id: Uuid,
    to: &str,
    lost_reason: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_businesses \
         SET stage = $2, stage_changed_at = now(), last_activity_at = now(), \
             lost_reason = CASE WHEN $2 = 'lost' THEN $3 END \
         WHERE id = $1",
    )
    .bind(id)
    .bind(to)
    .bind(lost_reason)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// The board's optional filters.
#[derive(Debug, Clone, Copy, Default)]
pub struct BoardFilter {
    /// Only businesses a campaign found.
    pub campaign: Option<Uuid>,
    /// Only businesses an entrepreneur has.
    pub entrepreneur: Option<Uuid>,
}

/// The filters as extra `AND` terms on a business aliased `b`.
fn push_filter(q: &mut QueryBuilder<Postgres>, filter: BoardFilter) {
    if let Some(campaign) = filter.campaign {
        q.push(" AND b.campaign_id = ").push_bind(campaign);
    }
    if let Some(entrepreneur) = filter.entrepreneur {
        q.push(" AND b.entrepreneur_id = ").push_bind(entrepreneur);
    }
}

/// How many leads sit in each stage now. Stages with no lead are absent.
pub async fn column_counts(
    conn: &mut PgConnection,
    filter: BoardFilter,
) -> Result<Vec<(String, i64)>, sqlx::Error> {
    column_counts_query("", filter)
        .build_query_as()
        .fetch_all(&mut *conn)
        .await
}

fn column_counts_query(prefix: &str, filter: BoardFilter) -> QueryBuilder<Postgres> {
    let mut q: QueryBuilder<Postgres> = QueryBuilder::new(prefix);
    q.push("SELECT b.stage, count(*) FROM ss_businesses b WHERE b.accepted_at IS NOT NULL");
    push_filter(&mut q, filter);
    q.push(" GROUP BY b.stage");
    q
}

/// How many leads in each waiting stage (Offer sent, Preview sent, Opened, not paying) entered it
/// before `entered_before`. A card is stuck when it waited more than the allowed hours, so the
/// caller passes `now - hours` and the comparison is strict: exactly the hours is not yet stuck.
pub async fn stuck_counts(
    conn: &mut PgConnection,
    filter: BoardFilter,
    entered_before: DateTime<Utc>,
) -> Result<Vec<(String, i64)>, sqlx::Error> {
    stuck_query("", filter, entered_before)
        .build_query_as()
        .fetch_all(&mut *conn)
        .await
}

fn stuck_query(
    prefix: &str,
    filter: BoardFilter,
    entered_before: DateTime<Utc>,
) -> QueryBuilder<Postgres> {
    let mut q: QueryBuilder<Postgres> = QueryBuilder::new(prefix);
    q.push(
        "SELECT b.stage, count(*) FROM ss_businesses b \
         WHERE b.accepted_at IS NOT NULL \
           AND b.stage IN ('offer_sent', 'preview_sent', 'opened_not_paying') \
           AND b.stage_changed_at < ",
    );
    q.push_bind(entered_before);
    push_filter(&mut q, filter);
    q.push(" GROUP BY b.stage");
    q
}

/// One card on the board.
#[derive(Debug, Clone, FromRow)]
pub struct CardRow {
    /// The business.
    pub id: Uuid,
    /// The stage it is in.
    pub stage: String,
    /// Business name.
    pub name: String,
    /// The industry id.
    pub industry_id: Option<String>,
    /// Where it is.
    pub location: Option<String>,
    /// When it entered the stage.
    pub stage_changed_at: DateTime<Utc>,
    /// When anything last happened to it.
    pub last_activity_at: DateTime<Utc>,
    /// The entrepreneur who has it.
    pub entrepreneur_id: Option<Uuid>,
}

const CARD_COLUMNS: &str = "b.id, b.stage, b.name, b.industry_id, b.location, b.stage_changed_at, \
     b.last_activity_at, b.entrepreneur_id";

const STAGES: [&str; 7] = [
    "not_contacted",
    "offer_sent",
    "said_build_it",
    "preview_sent",
    "opened_not_paying",
    "paying",
    "lost",
];

/// The newest `per_stage` cards of every stage: seven ordered index scans that stop early.
pub async fn top_cards(
    conn: &mut PgConnection,
    filter: BoardFilter,
    per_stage: i64,
) -> Result<Vec<CardRow>, sqlx::Error> {
    top_cards_query("", filter, per_stage)
        .build_query_as()
        .fetch_all(&mut *conn)
        .await
}

fn top_cards_query(prefix: &str, filter: BoardFilter, per_stage: i64) -> QueryBuilder<Postgres> {
    let mut q: QueryBuilder<Postgres> = QueryBuilder::new(prefix);
    for (n, stage) in STAGES.iter().enumerate() {
        if n > 0 {
            q.push(" UNION ALL ");
        }
        q.push("(SELECT ")
            .push(CARD_COLUMNS)
            .push(" FROM ss_businesses b WHERE b.accepted_at IS NOT NULL AND b.stage = '")
            .push(stage)
            .push("'");
        push_filter(&mut q, filter);
        q.push(" ORDER BY b.stage_changed_at DESC, b.id DESC LIMIT ")
            .push_bind(per_stage)
            .push(")");
    }
    q
}

/// A keyset position in a column: the last card of the previous page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardAfter {
    /// Its `stage_changed_at`.
    pub stage_changed_at: DateTime<Utc>,
    /// Its id.
    pub id: Uuid,
}

/// One page of one column, newest entry first: up to `limit + 1` cards (the extra one tells the
/// caller there is a next page).
pub async fn column_page(
    conn: &mut PgConnection,
    stage: &str,
    filter: BoardFilter,
    after: Option<CardAfter>,
    limit: i64,
) -> Result<Vec<CardRow>, sqlx::Error> {
    let mut q: QueryBuilder<Postgres> = QueryBuilder::new("SELECT ");
    q.push(CARD_COLUMNS)
        .push(" FROM ss_businesses b WHERE b.accepted_at IS NOT NULL AND b.stage = ")
        .push_bind(stage.to_owned());
    push_filter(&mut q, filter);
    if let Some(after) = after {
        q.push(" AND (b.stage_changed_at, b.id) < (")
            .push_bind(after.stage_changed_at)
            .push(", ")
            .push_bind(after.id)
            .push(")");
    }
    q.push(" ORDER BY b.stage_changed_at DESC, b.id DESC LIMIT ")
        .push_bind(limit + 1);
    q.build_query_as().fetch_all(&mut *conn).await
}

/// The plans of the board's four reads (`EXPLAIN (ANALYZE, BUFFERS)`), each as its own list of
/// lines, named. For the speed checks: they run the very statements the board runs.
pub async fn explain_board(
    conn: &mut PgConnection,
    filter: BoardFilter,
    entered_before: DateTime<Utc>,
    window: &RollupWindow,
) -> Result<Vec<(&'static str, Vec<String>)>, sqlx::Error> {
    const EXPLAIN: &str = "EXPLAIN (ANALYZE, BUFFERS) ";
    let mut plans = Vec::new();
    for (name, mut q) in [
        ("counts", column_counts_query(EXPLAIN, filter)),
        ("stuck", stuck_query(EXPLAIN, filter, entered_before)),
        ("cards", top_cards_query(EXPLAIN, filter, 5)),
        ("funnel", funnel_query(EXPLAIN, filter, window)),
    ] {
        let lines: Vec<String> = q.build_query_scalar().fetch_all(&mut *conn).await?;
        plans.push((name, lines));
    }
    Ok(plans)
}

/// Name and place of each campaign in `ids` (a primary key probe per id, set based).
pub async fn campaign_names(
    conn: &mut PgConnection,
    ids: &[Uuid],
) -> Result<Vec<(Uuid, String, String)>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    sqlx::query_as("SELECT id, name, location FROM ss_campaigns WHERE id = ANY($1)")
        .bind(ids)
        .fetch_all(&mut *conn)
        .await
}

/// A lead's stage history, newest first (an index range scan on `(business_id, at)`).
pub async fn history(
    conn: &mut PgConnection,
    business_id: Uuid,
    limit: i64,
) -> Result<Vec<StageEventRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, business_id, from_stage, to_stage, at, actor_kind, actor_id, evidence_kind, \
                evidence_ref \
         FROM ss_stage_events WHERE business_id = $1 ORDER BY at DESC, id DESC LIMIT $2",
    )
    .bind(business_id)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await
}
