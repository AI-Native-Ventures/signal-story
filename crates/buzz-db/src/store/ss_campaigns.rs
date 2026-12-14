//! Signal Story discovery campaigns (`ss_campaigns`) and what they found, as the Campaigns screens
//! read them.
//!
//! Every function takes a connection so the caller owns the transaction: starting a campaign, its
//! first job and its activity line commit or roll back together.
//!
//! # Cost shape (launch is a handful of campaigns a week; a campaign holds at most a few thousand
//! prospects; checked at 500,000 businesses, ten times launch, with every one of them in ONE
//! campaign, which is the worst case)
//!
//! * [`list_page`]: a keyset range of `ss_campaigns_recent_idx` that stops at `limit + 1` rows.
//! * [`tab_counts`]: ONE grouped query over the campaign's businesses (`ss_businesses_campaign_idx`
//!   gives the rows, `accepted_at` and `fit_score` are read from each): the work is the campaign's
//!   size, not the table's.
//! * [`prospects_page`]: the same campaign range, filtered by the tab and ordered by fit, one
//!   top-N sort of the campaign's rows (never the table's) and a keyset after the cursor.
//! * [`accept`]: ONE statement. An ordered row lock over `id = ANY($1)` (primary key probes, at
//!   most 500) and ONE update of the rows that locked, which still have no `accepted_at`.
//! * [`cancel_queued_jobs`]: one update over the campaign's queued jobs
//!   (`ss_agent_jobs_campaign_idx`, a handful of rows).
//! * everything else is a primary key lookup or update.

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

/// The columns every campaign read returns.
macro_rules! campaign_columns {
    () => {
        "id, name, business_type_ids, location, target, fit_note, budget_cents, \
         budget_approved_by, budget_approved_at, status, found_count, spent_cents, search_tags, \
         parent_id, started_at, finished_at, created_by, created_at"
    };
}

/// One campaign as stored.
#[derive(Debug, Clone, FromRow)]
pub struct CampaignRow {
    /// The campaign's id.
    pub id: Uuid,
    /// What the admin called it.
    pub name: String,
    /// The business types it looks for.
    pub business_type_ids: Vec<String>,
    /// Where it looks.
    pub location: String,
    /// How many prospects it aims to find.
    pub target: i32,
    /// What a good fit looks like, in the admin's words.
    pub fit_note: Option<String>,
    /// The budget the admin approved, in cents.
    pub budget_cents: i64,
    /// Who approved the budget.
    pub budget_approved_by: Option<Uuid>,
    /// When they approved it.
    pub budget_approved_at: Option<DateTime<Utc>>,
    /// `finding`, `paused`, `complete` or `cancelled`.
    pub status: String,
    /// Prospects found so far.
    pub found_count: i32,
    /// Cents spent so far.
    pub spent_cents: i64,
    /// The search tags Scout works through.
    pub search_tags: Vec<String>,
    /// The campaign this one was started from.
    pub parent_id: Option<Uuid>,
    /// When it started.
    pub started_at: DateTime<Utc>,
    /// When it ended.
    pub finished_at: Option<DateTime<Utc>>,
    /// The admin who started it.
    pub created_by: Uuid,
    /// When it was created.
    pub created_at: DateTime<Utc>,
}

/// A campaign to start.
#[derive(Debug, Clone)]
pub struct NewCampaign<'a> {
    /// The name.
    pub name: &'a str,
    /// The business types.
    pub business_type_ids: &'a [String],
    /// Where to look.
    pub location: &'a str,
    /// How many prospects to aim for.
    pub target: i32,
    /// What a good fit looks like.
    pub fit_note: Option<&'a str>,
    /// The approved budget in cents.
    pub budget_cents: i64,
    /// Who approved the budget.
    pub approved_by: Uuid,
    /// The search tags Scout starts from.
    pub search_tags: &'a [String],
    /// The campaign this one was started from.
    pub parent_id: Option<Uuid>,
    /// When the campaign starts (the relay's clock).
    pub now: DateTime<Utc>,
}

/// Start a campaign: one insert, status `finding`.
pub async fn insert(
    conn: &mut PgConnection,
    new: &NewCampaign<'_>,
) -> Result<CampaignRow, sqlx::Error> {
    sqlx::query_as(concat!(
        "INSERT INTO ss_campaigns \
             (name, business_type_ids, location, target, fit_note, budget_cents, \
              budget_approved_by, budget_approved_at, status, search_tags, parent_id, \
              started_at, created_by, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'finding', $9, $10, $8, $7, $8) \
         RETURNING ",
        campaign_columns!()
    ))
    .bind(new.name)
    .bind(new.business_type_ids)
    .bind(new.location)
    .bind(new.target)
    .bind(new.fit_note)
    .bind(new.budget_cents)
    .bind(new.approved_by)
    .bind(new.now)
    .bind(new.search_tags)
    .bind(new.parent_id)
    .fetch_one(&mut *conn)
    .await
}

/// One campaign, or `None`.
pub async fn get(conn: &mut PgConnection, id: Uuid) -> Result<Option<CampaignRow>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT ",
        campaign_columns!(),
        " FROM ss_campaigns WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// One campaign with its row locked until the transaction ends, so a pause, a resume, a cancel and
/// the next-page rule take turns.
pub async fn get_for_update(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<CampaignRow>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT ",
        campaign_columns!(),
        " FROM ss_campaigns WHERE id = $1 FOR UPDATE"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// Whether a campaign exists (a primary key probe).
pub async fn exists(conn: &mut PgConnection, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ss_campaigns WHERE id = $1)")
        .bind(id)
        .fetch_one(&mut *conn)
        .await
}

/// A keyset position in the list: the last campaign of the page before.
pub type After = (DateTime<Utc>, Uuid);

/// One page of campaigns, newest first, optionally in one status. Asks for `limit` rows (the
/// caller passes one more than it shows, to know whether there is a next page).
pub async fn list_page(
    conn: &mut PgConnection,
    status: Option<&str>,
    after: Option<After>,
    limit: i64,
) -> Result<Vec<CampaignRow>, sqlx::Error> {
    let mut query = QueryBuilder::<Postgres>::new(concat!(
        "SELECT ",
        campaign_columns!(),
        " FROM ss_campaigns WHERE true"
    ));
    if let Some(status) = status {
        query.push(" AND status = ").push_bind(status.to_owned());
    }
    if let Some((at, id)) = after {
        query
            .push(" AND (created_at, id) < (")
            .push_bind(at)
            .push(", ")
            .push_bind(id)
            .push(")");
    }
    query
        .push(" ORDER BY created_at DESC, id DESC LIMIT ")
        .push_bind(limit);
    query.build_query_as().fetch_all(&mut *conn).await
}

/// Move a campaign to a status. `finished` is set for `complete` and `cancelled` (and cleared when
/// a campaign finds again).
pub async fn set_status(
    conn: &mut PgConnection,
    id: Uuid,
    status: &str,
    finished_at: Option<DateTime<Utc>>,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE ss_campaigns SET status = $2, finished_at = $3 WHERE id = $1")
        .bind(id)
        .bind(status)
        .bind(finished_at)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Cancel every job of the campaign that no computer holds yet. A job a computer already claimed
/// is left to finish (its next page is refused). Returns how many were cancelled.
pub async fn cancel_queued_jobs(
    conn: &mut PgConnection,
    campaign_id: Uuid,
    now: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_agent_jobs SET status = 'cancelled', finished_at = $2, \
             error_code = 'campaign_stopped' \
         WHERE campaign_id = $1 AND status = 'queued'",
    )
    .bind(campaign_id)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected())
}

/// How many of the campaign's find jobs are queued, claimed or running.
pub async fn open_find_jobs(
    conn: &mut PgConnection,
    campaign_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM ss_agent_jobs \
         WHERE campaign_id = $1 AND job_type = 'scout_find_prospects' \
           AND status IN ('queued', 'claimed', 'running')",
    )
    .bind(campaign_id)
    .fetch_one(&mut *conn)
    .await
}

/// How many find jobs the campaign has ever had (any status): the number its next job's key
/// carries, so a job that was cancelled never blocks the one that replaces it.
pub async fn find_jobs_ever(
    conn: &mut PgConnection,
    campaign_id: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM ss_agent_jobs \
         WHERE campaign_id = $1 AND job_type = 'scout_find_prospects'",
    )
    .bind(campaign_id)
    .fetch_one(&mut *conn)
    .await
}

/// The four tabs of a campaign's prospects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// Every prospect.
    All,
    /// Fit at or above the strong fit setting.
    Strong,
    /// An admin accepted it.
    Accepted,
    /// Nobody accepted it.
    NotAccepted,
}

impl Tab {
    /// Read the query word.
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "all" => Tab::All,
            "strong" => Tab::Strong,
            "accepted" => Tab::Accepted,
            "not_accepted" => Tab::NotAccepted,
            _ => return None,
        })
    }
}

/// How many prospects each tab holds. `accepted + not_accepted == all`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TabCounts {
    /// Every prospect.
    pub all: i64,
    /// Fit at or above the strong fit setting.
    pub strong: i64,
    /// Accepted.
    pub accepted: i64,
    /// Not accepted.
    pub not_accepted: i64,
}

const TAB_COUNTS_SQL: &str = "SELECT count(*), \
        count(*) FILTER (WHERE fit_score >= $2), \
        count(*) FILTER (WHERE accepted_at IS NOT NULL), \
        count(*) FILTER (WHERE accepted_at IS NULL) \
    FROM ss_businesses WHERE campaign_id = $1";

/// The four tab counts in one grouped query over the campaign's businesses.
pub async fn tab_counts(
    conn: &mut PgConnection,
    campaign_id: Uuid,
    strong_min: i16,
) -> Result<TabCounts, sqlx::Error> {
    let (all, strong, accepted, not_accepted): (i64, i64, i64, i64) =
        sqlx::query_as(TAB_COUNTS_SQL)
            .bind(campaign_id)
            .bind(strong_min)
            .fetch_one(&mut *conn)
            .await?;
    Ok(TabCounts {
        all,
        strong,
        accepted,
        not_accepted,
    })
}

/// The plan of [`tab_counts`] (`EXPLAIN (ANALYZE, BUFFERS)`), for the speed proofs.
pub async fn explain_tab_counts(
    conn: &mut PgConnection,
    campaign_id: Uuid,
    strong_min: i16,
) -> Result<String, sqlx::Error> {
    let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "EXPLAIN (ANALYZE, BUFFERS) {TAB_COUNTS_SQL}"
    )))
    .bind(campaign_id)
    .bind(strong_min)
    .fetch_all(&mut *conn)
    .await?;
    Ok(lines.join("\n"))
}

/// One prospect as the campaign's list shows it. The number is never read: the list says only
/// whether there is one.
#[derive(Debug, Clone, FromRow)]
pub struct ProspectRow {
    /// The business's id.
    pub id: Uuid,
    /// Its name.
    pub name: String,
    /// Where it is.
    pub location: Option<String>,
    /// Its website.
    pub website: Option<String>,
    /// The industry id.
    pub industry_id: Option<String>,
    /// The business type id.
    pub business_type_id: Option<String>,
    /// Rating in hundredths of a star.
    pub rating_hundredths: Option<i32>,
    /// How many reviews it has.
    pub review_count: Option<i32>,
    /// The fit score, when scored.
    pub fit_score: Option<i16>,
    /// What the score was made of.
    pub fit_signals: Value,
    /// When an admin accepted it.
    pub accepted_at: Option<DateTime<Utc>>,
    /// Whether it has a WhatsApp number.
    pub has_whatsapp: bool,
}

/// A keyset position in the prospect list: the last row of the page before, as the fit it was
/// ordered by (an unscored prospect is -1) and its id.
pub type ProspectAfter = (i16, Uuid);

fn prospects_query(
    campaign_id: Uuid,
    tab: Tab,
    strong_min: i16,
    after: Option<ProspectAfter>,
    limit: i64,
    explain: bool,
) -> QueryBuilder<Postgres> {
    let mut query = QueryBuilder::<Postgres>::new(if explain {
        "EXPLAIN (ANALYZE, BUFFERS) "
    } else {
        ""
    });
    query.push(
        "SELECT id, name, location, website, industry_id, business_type_id, rating_hundredths, \
                review_count, fit_score, fit_signals, accepted_at, (wa_id IS NOT NULL) AS has_whatsapp \
         FROM ss_businesses WHERE campaign_id = ",
    );
    query.push_bind(campaign_id);
    match tab {
        Tab::All => {}
        Tab::Strong => {
            query.push(" AND fit_score >= ").push_bind(strong_min);
        }
        Tab::Accepted => {
            query.push(" AND accepted_at IS NOT NULL");
        }
        Tab::NotAccepted => {
            query.push(" AND accepted_at IS NULL");
        }
    }
    if let Some((fit, id)) = after {
        query
            .push(" AND (coalesce(fit_score, -1), id) < (")
            .push_bind(fit)
            .push(", ")
            .push_bind(id)
            .push(")");
    }
    query
        .push(" ORDER BY coalesce(fit_score, -1) DESC, id DESC LIMIT ")
        .push_bind(limit);
    query
}

/// One page of a campaign's prospects, best fit first. Asks for `limit` rows (the caller passes
/// one more than it shows).
pub async fn prospects_page(
    conn: &mut PgConnection,
    campaign_id: Uuid,
    tab: Tab,
    strong_min: i16,
    after: Option<ProspectAfter>,
    limit: i64,
) -> Result<Vec<ProspectRow>, sqlx::Error> {
    prospects_query(campaign_id, tab, strong_min, after, limit, false)
        .build_query_as()
        .fetch_all(&mut *conn)
        .await
}

/// The plan of [`prospects_page`], for the speed proofs.
pub async fn explain_prospects_page(
    conn: &mut PgConnection,
    campaign_id: Uuid,
    tab: Tab,
    strong_min: i16,
    after: Option<ProspectAfter>,
    limit: i64,
) -> Result<String, sqlx::Error> {
    let lines: Vec<String> = prospects_query(campaign_id, tab, strong_min, after, limit, true)
        .build_query_scalar()
        .fetch_all(&mut *conn)
        .await?;
    Ok(lines.join("\n"))
}

const ACCEPT_SQL: &str = "WITH locked AS ( \
         SELECT id FROM ss_businesses \
         WHERE id = ANY($1) AND campaign_id = $2 AND accepted_at IS NULL \
         ORDER BY id FOR UPDATE) \
     UPDATE ss_businesses b \
        SET accepted_at = $4, accepted_by = $3, last_activity_at = $4 \
       FROM locked l \
      WHERE b.id = l.id \
  RETURNING b.id";

/// Accept the prospects of one campaign, in one statement. Only a prospect of THIS campaign that
/// nobody accepted yet changes: the rows are locked in id order and re-checked after any wait, so
/// two admins accepting the same ids at once change each row once. Returns the ids that changed.
/// `now` is the relay clock's (the test clock on dev and canary): the stamp never reads SQL time.
pub async fn accept(
    conn: &mut PgConnection,
    campaign_id: Uuid,
    ids: &[Uuid],
    by: Uuid,
    now: DateTime<Utc>,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(ACCEPT_SQL)
        .bind(ids)
        .bind(campaign_id)
        .bind(by)
        .bind(now)
        .fetch_all(&mut *conn)
        .await
}

/// The plan of [`accept`] (it runs the update, so call it inside a transaction you roll back).
pub async fn explain_accept(
    conn: &mut PgConnection,
    campaign_id: Uuid,
    ids: &[Uuid],
    by: Uuid,
    now: DateTime<Utc>,
) -> Result<String, sqlx::Error> {
    let lines: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "EXPLAIN (ANALYZE, BUFFERS) {ACCEPT_SQL}"
    )))
    .bind(ids)
    .bind(campaign_id)
    .bind(by)
    .bind(now)
    .fetch_all(&mut *conn)
    .await?;
    Ok(lines.join("\n"))
}

/// How many of `ids` belong to the campaign (primary key probes).
pub async fn count_in_campaign(
    conn: &mut PgConnection,
    campaign_id: Uuid,
    ids: &[Uuid],
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM ss_businesses WHERE id = ANY($1) AND campaign_id = $2")
        .bind(ids)
        .bind(campaign_id)
        .fetch_one(&mut *conn)
        .await
}

/// Write one stage history line (null to not contacted) for each business in `ids`: the moment a
/// prospect became a lead.
pub async fn insert_accept_events(
    conn: &mut PgConnection,
    ids: &[Uuid],
    admin: Uuid,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO ss_stage_events (business_id, from_stage, to_stage, actor_kind, actor_id, \
                                      evidence_kind) \
         SELECT id, NULL, 'not_contacted', 'admin', $2, 'manual' FROM unnest($1::uuid[]) AS id",
    )
    .bind(ids)
    .bind(admin.to_string())
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected())
}
