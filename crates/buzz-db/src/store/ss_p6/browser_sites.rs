//! Browser sites and per-site trust (P6-T25): the tables `ss_browser_sites` and
//! `ss_browser_site_trust` (migration 1506).
//!
//! No function here reads or writes a secret: the tables have no such column, and the Mac's
//! health report carries only who it is signed in as and one health word.
//!
//! Cost shape: the site list is one statement over tens of rows ordered by the `position` index,
//! the site-level trust list one statement over at most one row per site. Every write is a
//! primary key or unique index probe. Nothing here runs per client row.

use chrono::{DateTime, Utc};
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

/// One site as stored.
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct SiteRow {
    /// Stable id, for example `meta`.
    pub id: String,
    /// The name on the board.
    pub label: String,
    /// Host name for a site an admin added; `None` for the seeded sites.
    pub address: Option<String>,
    /// The site needs a sign-in.
    pub needs_sign_in: bool,
    /// Who the Mac is signed in as.
    pub signed_in_as: Option<String>,
    /// Sign-in health: `good`, `needs_attention` or `not_signed_in`.
    pub sign_in: Option<String>,
    /// When the Mac last reported.
    pub health_at: Option<DateTime<Utc>>,
    /// Agent slugs that use the site.
    pub used_by: Vec<String>,
    /// `read_only`, `prepare_you_approve` or `buy_from_balance`.
    pub agents_may: String,
    /// Agents may buy on this site.
    pub may_buy: bool,
    /// Actions an hour; `None` is no limit.
    pub hourly_limit: Option<i32>,
    /// Board order.
    pub position: i32,
}

const SITE_COLUMNS: &str = "id, label, address, needs_sign_in, signed_in_as, sign_in, health_at, \
                            used_by, agents_may, may_buy, hourly_limit, position";

/// Every site in board order.
pub async fn list_sites(conn: &mut PgConnection) -> Result<Vec<SiteRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SITE_COLUMNS} FROM ss_browser_sites ORDER BY position, id"
    )))
    .fetch_all(&mut *conn)
    .await
}

/// One site, locked for this transaction.
pub async fn site_for_update(
    conn: &mut PgConnection,
    id: &str,
) -> Result<Option<SiteRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {SITE_COLUMNS} FROM ss_browser_sites WHERE id = $1 FOR UPDATE"
    )))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// A site to add. It can never buy: `may_buy` is false.
#[derive(Debug, Clone)]
pub struct NewSite<'a> {
    /// Stable id.
    pub id: &'a str,
    /// Name on the board.
    pub label: &'a str,
    /// Host name.
    pub address: &'a str,
    /// Needs a sign-in.
    pub needs_sign_in: bool,
    /// Agent slugs that use it.
    pub used_by: &'a [String],
    /// `read_only` or `prepare_you_approve`.
    pub agents_may: &'a str,
    /// Actions an hour, or no limit.
    pub hourly_limit: Option<i32>,
}

/// Add a site at the end of the list. `false` when the id is taken (nothing is written).
pub async fn insert_site(conn: &mut PgConnection, site: &NewSite<'_>) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "INSERT INTO ss_browser_sites \
             (id, label, address, needs_sign_in, used_by, agents_may, hourly_limit, position) \
         SELECT $1, $2, $3, $4, $5, $6, $7, coalesce(max(position) + 1, 0) FROM ss_browser_sites \
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(site.id)
    .bind(site.label)
    .bind(site.address)
    .bind(site.needs_sign_in)
    .bind(site.used_by)
    .bind(site.agents_may)
    .bind(site.hourly_limit)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected() == 1)
}

/// Replace what agents may do on a site and its hourly limit.
pub async fn update_site(
    conn: &mut PgConnection,
    id: &str,
    agents_may: &str,
    hourly_limit: Option<i32>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_browser_sites SET agents_may = $2, hourly_limit = $3, updated_at = now() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(agents_may)
    .bind(hourly_limit)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Store what the Mac reported about a site's sign-in.
pub async fn record_health(
    conn: &mut PgConnection,
    id: &str,
    signed_in_as: Option<&str>,
    sign_in: &str,
    at: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_browser_sites SET signed_in_as = $2, sign_in = $3, health_at = $4, \
                updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(signed_in_as)
    .bind(sign_in)
    .bind(at)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Trust on one site (for every client or for one).
#[derive(Debug, Clone, PartialEq, Eq, FromRow)]
pub struct TrustRow {
    /// The site.
    pub site_id: String,
    /// `scheduling` or `anything`.
    pub scope: String,
    /// Approvals in a row with no change.
    pub clean_approvals: i32,
    /// When trust was earned, if it has been.
    pub trusted_at: Option<DateTime<Utc>>,
}

/// The site-level trust rows (those for every client), at most one per site.
pub async fn site_trust(conn: &mut PgConnection) -> Result<Vec<TrustRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT site_id, scope, clean_approvals, trusted_at FROM ss_browser_site_trust \
         WHERE business_id IS NULL",
    )
    .fetch_all(&mut *conn)
    .await
}

/// Set what trust covers. `site_id` and `business_id` narrow it: neither is every site, a site is
/// every client of that site, both is one client on one site. Rows that already hold this scope
/// are left alone. Returns the site ids that changed, sorted.
pub async fn set_trust_scope(
    conn: &mut PgConnection,
    scope: &str,
    site_id: Option<&str>,
    business_id: Option<Uuid>,
) -> Result<Vec<String>, sqlx::Error> {
    let mut changed: Vec<String> = match (site_id, business_id) {
        (None, _) => {
            sqlx::query_scalar(
                "INSERT INTO ss_browser_site_trust AS t (site_id, scope) \
                 SELECT id, $1 FROM ss_browser_sites \
                 ON CONFLICT (site_id) WHERE business_id IS NULL \
                 DO UPDATE SET scope = excluded.scope, updated_at = now() WHERE t.scope <> excluded.scope \
                 RETURNING site_id",
            )
            .bind(scope)
            .fetch_all(&mut *conn)
            .await?
        }
        (Some(site), None) => {
            sqlx::query_scalar(
                "INSERT INTO ss_browser_site_trust AS t (site_id, scope) VALUES ($2, $1) \
                 ON CONFLICT (site_id) WHERE business_id IS NULL \
                 DO UPDATE SET scope = excluded.scope, updated_at = now() WHERE t.scope <> excluded.scope \
                 RETURNING site_id",
            )
            .bind(scope)
            .bind(site)
            .fetch_all(&mut *conn)
            .await?
        }
        (Some(site), Some(business)) => {
            sqlx::query_scalar(
                "INSERT INTO ss_browser_site_trust AS t (site_id, business_id, scope) VALUES ($2, $3, $1) \
                 ON CONFLICT (site_id, business_id) WHERE business_id IS NOT NULL \
                 DO UPDATE SET scope = excluded.scope, updated_at = now() WHERE t.scope <> excluded.scope \
                 RETURNING site_id",
            )
            .bind(scope)
            .bind(site)
            .bind(business)
            .fetch_all(&mut *conn)
            .await?
        }
    };
    changed.sort();
    Ok(changed)
}
