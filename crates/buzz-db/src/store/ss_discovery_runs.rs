//! Signal Story discovery pages (`ss_campaign_runs`): one row per page a campaign bought, the
//! prospects a page stored, and the monthly usage counter the proxy checks before it spends.
//!
//! Every function takes a connection so the caller owns the transaction: claiming a page, storing
//! its prospects, charging the campaign and counting the month commit or roll back together.
//!
//! # Cost shape (one page is 20 provider results; checked at 500,000 businesses, ten times launch)
//!
//! * [`claim_page`]: one insert probed on the unique `(campaign_id, page_no)` index (the caller
//!   holds the campaign row lock, so the page number it computed cannot be taken by another page).
//! * [`insert_prospects`]: ONE statement over at most 20 rows: an `unnest` insert probed on the
//!   three unique indexes (`wa_id`, `google_place_id`, `dedupe_key`); a place already known is
//!   skipped, never duplicated.
//! * [`run_for_job`], [`usage_this_month`]: primary key or unique index probes.
//! * [`charge_campaign`], [`add_usage`], [`set_fit`]: one primary key update (or upsert) each.

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

/// One bought page of a campaign.
#[derive(Debug, Clone, FromRow)]
pub struct RunRow {
    /// The run's id.
    pub id: Uuid,
    /// The campaign it belongs to.
    pub campaign_id: Uuid,
    /// The page number within the campaign (1-based).
    pub page_no: i32,
    /// Where the next page starts (kept for the agent's paging).
    pub cursor: Option<String>,
    /// Provider results the page returned.
    pub results: i32,
    /// What the page cost, in cents.
    pub cost_cents: i64,
    /// `ok`, `failed` or `capped`.
    pub status: String,
    /// The find job that bought (or is buying) the page.
    pub job_id: Option<Uuid>,
    /// Why a failed page failed (a code, never provider detail).
    pub error_code: Option<String>,
    /// When the page was claimed.
    pub created_at: DateTime<Utc>,
}

const RUN_COLUMNS: &str =
    "id, campaign_id, page_no, cursor, results, cost_cents, status, job_id, error_code, created_at";

/// The run a job bought (or claimed): a retry of the same job finds its page here, so a repeated
/// page is free. The latest when a job somehow claimed twice.
pub async fn run_for_job(
    conn: &mut PgConnection,
    campaign_id: Uuid,
    job_id: Uuid,
) -> Result<Option<RunRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {RUN_COLUMNS} FROM ss_campaign_runs \
         WHERE campaign_id = $1 AND job_id = $2 ORDER BY page_no DESC LIMIT 1"
    )))
    .bind(campaign_id)
    .bind(job_id)
    .fetch_optional(&mut *conn)
    .await
}

/// The next free page number of a campaign. Callers hold the campaign row lock.
pub async fn next_page_no(conn: &mut PgConnection, campaign_id: Uuid) -> Result<i32, sqlx::Error> {
    let next: i64 = sqlx::query_scalar(
        "SELECT (coalesce(max(page_no), 0) + 1)::BIGINT FROM ss_campaign_runs WHERE campaign_id = $1",
    )
    .bind(campaign_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(i32::try_from(next).unwrap_or(i32::MAX))
}

/// Claim the next page for a job: one insert, status `failed` with `error_code = 'claimed'`
/// until the buyer records the outcome with [`finish_run`]. `None` when the page number was
/// already taken (a concurrent claim under a different lock order).
pub async fn claim_page(
    conn: &mut PgConnection,
    campaign_id: Uuid,
    page_no: i32,
    job_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<RunRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "INSERT INTO ss_campaign_runs \
             (campaign_id, page_no, status, job_id, error_code, created_at) \
         VALUES ($1, $2, 'failed', $3, 'claimed', $4) \
         ON CONFLICT (campaign_id, page_no) DO NOTHING RETURNING {RUN_COLUMNS}"
    )))
    .bind(campaign_id)
    .bind(page_no)
    .bind(job_id)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await
}

/// Record a claimed page's outcome. Only the claiming job's row changes.
pub async fn finish_run(
    conn: &mut PgConnection,
    run_id: Uuid,
    results: i32,
    cost_cents: i64,
    status: &str,
    error_code: Option<&str>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_campaign_runs SET results = $2, cost_cents = $3, status = $4, error_code = $5 \
         WHERE id = $1",
    )
    .bind(run_id)
    .bind(results)
    .bind(cost_cents)
    .bind(status)
    .bind(error_code)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// One prospect a page stores. The number is digits only (or `None` when the provider's number
/// could not be read as one); the text fields are already clipped to the table's limits.
#[derive(Debug, Clone)]
pub struct ProspectToStore {
    /// Business name.
    pub name: String,
    /// WhatsApp number as digits, when the provider gave a usable one.
    pub wa_id: Option<String>,
    /// Email address, when given.
    pub email: Option<String>,
    /// Website address, when given.
    pub website: Option<String>,
    /// Industry id (the campaign's first type, when known).
    pub industry_id: Option<String>,
    /// Business type id.
    pub business_type_id: Option<String>,
    /// Where it is, as written.
    pub location: Option<String>,
    /// Normalised place for the dedupe key.
    pub area_key: String,
    /// Google place id, unique when set.
    pub google_place_id: Option<String>,
    /// Name-and-place dedupe key.
    pub dedupe_key: String,
    /// Rating times 100.
    pub rating_hundredths: Option<i32>,
    /// Review count.
    pub review_count: Option<i32>,
}

fn prospects_query(
    campaign_id: Uuid,
    prospects: &[ProspectToStore],
    explain: bool,
) -> QueryBuilder<Postgres> {
    fn opt(value: &Option<String>) -> Option<&str> {
        value.as_deref()
    }
    let mut query = QueryBuilder::<Postgres>::new(if explain {
        "EXPLAIN (ANALYZE, BUFFERS) "
    } else {
        ""
    });
    query.push(
        "INSERT INTO ss_businesses \
             (name, wa_id, email, website, industry_id, business_type_id, location, area_key, \
              google_place_id, dedupe_key, rating_hundredths, review_count, source, campaign_id) \
         SELECT u.name, u.wa, u.email, u.website, u.industry, u.btype, u.location, u.area, \
                u.place, u.dedupe, u.rating, u.reviews, 'scout', ",
    );
    query.push_bind(campaign_id);
    query.push(" FROM unnest(");
    query.push_bind(
        prospects
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
    );
    query.push(", ");
    query.push_bind(prospects.iter().map(|p| opt(&p.wa_id)).collect::<Vec<_>>());
    query.push(", ");
    query.push_bind(prospects.iter().map(|p| opt(&p.email)).collect::<Vec<_>>());
    query.push(", ");
    query.push_bind(
        prospects
            .iter()
            .map(|p| opt(&p.website))
            .collect::<Vec<_>>(),
    );
    query.push(", ");
    query.push_bind(
        prospects
            .iter()
            .map(|p| opt(&p.industry_id))
            .collect::<Vec<_>>(),
    );
    query.push(", ");
    query.push_bind(
        prospects
            .iter()
            .map(|p| opt(&p.business_type_id))
            .collect::<Vec<_>>(),
    );
    query.push(", ");
    query.push_bind(
        prospects
            .iter()
            .map(|p| opt(&p.location))
            .collect::<Vec<_>>(),
    );
    query.push(", ");
    query.push_bind(
        prospects
            .iter()
            .map(|p| p.area_key.as_str())
            .collect::<Vec<_>>(),
    );
    query.push(", ");
    query.push_bind(
        prospects
            .iter()
            .map(|p| opt(&p.google_place_id))
            .collect::<Vec<_>>(),
    );
    query.push(", ");
    query.push_bind(
        prospects
            .iter()
            .map(|p| p.dedupe_key.as_str())
            .collect::<Vec<_>>(),
    );
    query.push(", ");
    query.push_bind(
        prospects
            .iter()
            .map(|p| p.rating_hundredths)
            .collect::<Vec<_>>(),
    );
    query.push(", ");
    query.push_bind(prospects.iter().map(|p| p.review_count).collect::<Vec<_>>());
    query.push(
        ") AS u(name, wa, email, website, industry, btype, location, area, place, dedupe, rating, reviews) \
         ON CONFLICT DO NOTHING",
    );
    if !explain {
        query.push(" RETURNING id");
    }
    query
}

/// Store a page's prospects in one statement. Returns how many rows were actually inserted
/// (a place already known by number, Google id or name-and-place is skipped).
pub async fn insert_prospects(
    conn: &mut PgConnection,
    campaign_id: Uuid,
    prospects: &[ProspectToStore],
) -> Result<Vec<Uuid>, sqlx::Error> {
    if prospects.is_empty() {
        return Ok(Vec::new());
    }
    prospects_query(campaign_id, prospects, false)
        .build_query_scalar()
        .fetch_all(&mut *conn)
        .await
}

/// The plan of [`insert_prospects`] (it runs the insert, so call it inside a transaction you
/// roll back), for the speed proof.
pub async fn explain_insert_prospects(
    conn: &mut PgConnection,
    campaign_id: Uuid,
    prospects: &[ProspectToStore],
) -> Result<String, sqlx::Error> {
    let lines: Vec<String> = prospects_query(campaign_id, prospects, true)
        .build_query_scalar()
        .fetch_all(&mut *conn)
        .await?;
    Ok(lines.join("\n"))
}

/// Add a page's haul to a campaign's counters. The caller holds the campaign row lock.
pub async fn charge_campaign(
    conn: &mut PgConnection,
    campaign_id: Uuid,
    found_delta: i32,
    cost_delta: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_campaigns \
         SET found_count = found_count + $2, spent_cents = spent_cents + $3 \
         WHERE id = $1",
    )
    .bind(campaign_id)
    .bind(found_delta)
    .bind(cost_delta)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Results bought this month (zero when none yet): one unique-index probe.
pub async fn usage_this_month(
    conn: &mut PgConnection,
    community_id: Uuid,
    month: NaiveDate,
) -> Result<i32, sqlx::Error> {
    let used: Option<i32> = sqlx::query_scalar(
        "SELECT results FROM discovery_usage WHERE community_id = $1 AND month = $2",
    )
    .bind(community_id)
    .bind(month)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(used.unwrap_or(0))
}

/// Add a page's results to the month's counter. `now` is the relay clock's.
pub async fn add_usage(
    conn: &mut PgConnection,
    community_id: Uuid,
    month: NaiveDate,
    results: i32,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO discovery_usage (community_id, month, results, updated_at) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (community_id, month) DO UPDATE \
         SET results = discovery_usage.results + EXCLUDED.results, updated_at = EXCLUDED.updated_at",
    )
    .bind(community_id)
    .bind(month)
    .bind(results)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// What the agent is shown about one prospect: the facts scoring reads. Never the number.
#[derive(Debug, Clone, FromRow)]
pub struct FactsRow {
    /// The business's id.
    pub id: Uuid,
    /// Its name.
    pub name: String,
    /// Its website.
    pub website: Option<String>,
    /// The industry id.
    pub industry_id: Option<String>,
    /// The business type id.
    pub business_type_id: Option<String>,
    /// Where it is.
    pub location: Option<String>,
    /// Rating times 100.
    pub rating_hundredths: Option<i32>,
    /// Review count.
    pub review_count: Option<i32>,
    /// Whether it has a WhatsApp number (the number itself never leaves).
    pub has_whatsapp: bool,
    /// The campaign that found it.
    pub campaign_id: Option<Uuid>,
    /// Its fit score, when scored.
    pub fit_score: Option<i16>,
    /// What the score was made of.
    pub fit_signals: Value,
}

/// One prospect's facts, or `None`.
pub async fn prospect_facts(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<FactsRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, website, industry_id, business_type_id, location, rating_hundredths, \
                review_count, (wa_id IS NOT NULL) AS has_whatsapp, campaign_id, fit_score, fit_signals \
         FROM ss_businesses WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// Store the server-computed fit score and its workings on a prospect. `score` is `None` when
/// an observation was not checked (no score may be given then).
pub async fn set_fit(
    conn: &mut PgConnection,
    id: Uuid,
    score: Option<i16>,
    signals: Value,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_businesses SET fit_score = $2, fit_signals = $3, last_activity_at = $4 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(score)
    .bind(signals)
    .bind(now)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() > 0)
}
