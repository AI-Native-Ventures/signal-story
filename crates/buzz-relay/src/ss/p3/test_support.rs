//! Test support for Phase 3.
//!
//! Two parts. The first is always compiled: the test-only route `POST /api/ss/test/seed-business`,
//! mounted only when `SS_TEST_ENDPOINTS=1` (which the config allows only with `SS_ENV=dev`), so the
//! wire checks (Playwright against a local relay) can make a business to preview and pay for
//! without Phase 2's whole lead flow. The second is `cfg(test)`: seeders that fill the Phase 3
//! tables at the size a test needs, in one set-based statement each.
//!
//! The route writes one `ss_businesses` row straight into the table, as a test helper may; Phase 3
//! product code never reads or writes Phase 2 tables (it uses the ports).

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use buzz_core::ss::stage::Stage;
use serde::Deserialize;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// The path of the seed route.
pub const SEED_BUSINESS_PATH: &str = "/api/ss/test/seed-business";

/// What the seed route reads. Every field is optional; the defaults make a plausible business that
/// said "Build it".
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SeedBusiness {
    /// The business name. Default `Test Business` and a number.
    pub name: Option<String>,
    /// The owner's first name. Default `Thabo`.
    pub owner_first_name: Option<String>,
    /// The owner's cell, digits only (6 to 15). Default a unique `27` number.
    pub cell: Option<String>,
    /// The pipeline stage, for example `said_build_it` (the default) or `preview_sent`.
    pub stage: Option<String>,
}

/// A business that was made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seeded {
    /// Its id.
    pub business_id: Uuid,
    /// Its name.
    pub name: String,
    /// The owner's cell.
    pub cell: String,
}

/// Why a seed was refused.
#[derive(Debug, thiserror::Error)]
pub enum SeedError {
    /// The cell is not 6 to 15 digits.
    #[error("cell must be 6 to 15 digits")]
    BadCell,
    /// The stage is not a pipeline stage.
    #[error("unknown stage")]
    BadStage,
    /// The name is empty or longer than 200 characters.
    #[error("name must be 1 to 200 characters")]
    BadName,
    /// The database refused (for example a cell that is already taken).
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
}

/// Insert one business. Cost: one insert.
pub async fn seed_business(pool: &PgPool, seed: SeedBusiness) -> Result<Seeded, SeedError> {
    let key = Uuid::new_v4().simple().to_string();
    let name = seed
        .name
        .unwrap_or_else(|| format!("Test Business {}", &key[..6]));
    if name.trim().is_empty() || name.chars().count() > 200 {
        return Err(SeedError::BadName);
    }
    // 27 and nine digits taken from the key: unique enough for a test database.
    let cell = seed.cell.unwrap_or_else(|| {
        let digits: String = key
            .bytes()
            .map(|b| char::from(b'0' + (b % 10)))
            .take(9)
            .collect();
        format!("27{digits}")
    });
    if !(6..=15).contains(&cell.len()) || !cell.bytes().all(|b| b.is_ascii_digit()) {
        return Err(SeedError::BadCell);
    }
    let stage = seed.stage.unwrap_or_else(|| "said_build_it".to_owned());
    let stage = Stage::parse(&stage).ok_or(SeedError::BadStage)?;
    let owner = seed.owner_first_name.unwrap_or_else(|| "Thabo".to_owned());
    let business_id: Uuid = sqlx::query_scalar(
        "INSERT INTO ss_businesses (name, contact_name, wa_id, source, dedupe_key, stage) \
         VALUES ($1, $2, $3, 'manual', $4, $5) RETURNING id",
    )
    .bind(&name)
    .bind(&owner)
    .bind(&cell)
    .bind(format!("test-seed-{key}"))
    .bind(stage.as_str())
    .fetch_one(pool)
    .await?;
    Ok(Seeded {
        business_id,
        name,
        cell,
    })
}

async fn seed_route(State(pool): State<PgPool>, body: Option<Json<SeedBusiness>>) -> Response {
    let seed = body.map(|Json(seed)| seed).unwrap_or_default();
    match seed_business(&pool, seed).await {
        Ok(made) => (
            StatusCode::CREATED,
            Json(json!({
                "businessId": made.business_id,
                "name": made.name,
                "cell": made.cell,
            })),
        )
            .into_response(),
        // A unique violation (the cell is taken) is the caller's conflict: 409. Any other
        // database error (pool timeout, closed pool, a failed check) is ours: 500.
        Err(SeedError::Db(error)) => {
            let conflict = matches!(
                &error,
                sqlx::Error::Database(db_error) if db_error.is_unique_violation()
            );
            tracing::warn!(%error, conflict, "test seed-business failed");
            if conflict {
                (StatusCode::CONFLICT, Json(json!({"error": "conflict"}))).into_response()
            } else {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error": "seed_failed"})),
                )
                    .into_response()
            }
        }
        Err(refused) => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "bad_request", "message": refused.to_string()})),
        )
            .into_response(),
    }
}

/// The test routes of Phase 3 over `pool`. [`super::routes`] mounts them only when
/// `SS_TEST_ENDPOINTS=1` (which the config allows only with `SS_ENV=dev`); a test holds that
/// guard in place (`the_seed_route_is_mounted_only_when_test_endpoints_is_on`).
pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route(SEED_BUSINESS_PATH, post(seed_route))
        .with_state(pool)
}

/// Seeders that fill the Phase 3 tables at a test's size (methods on `TestDb`).
#[cfg(test)]
mod seeders {
    use std::time::{Duration, Instant};

    use crate::ss::test_support::TestDb;

    /// What one seeder did.
    #[derive(Debug, Clone, Copy)]
    pub(crate) struct SeedStats {
        /// Rows inserted into the main table.
        pub rows: u64,
        /// How long it took, including the final VACUUM (ANALYZE).
        pub elapsed: Duration,
    }

    impl TestDb {
        /// Insert `n` websites with one version each (one row per business) and return how many.
        /// The business ids are random: Phase 3 has no foreign key to Phase 2 yet.
        pub async fn seed_websites(&self, n: i64) -> SeedStats {
            let started = Instant::now();
            let rows = sqlx::query(
                "WITH sites AS ( \
                     INSERT INTO ss_websites (business_id) \
                     SELECT gen_random_uuid() FROM generate_series(1, $1::bigint) RETURNING id) \
                 INSERT INTO ss_website_versions (website_id, n, zip_sha256) \
                 SELECT id, 1, sha256(convert_to(id::text, 'UTF8')) FROM sites",
            )
            .bind(n)
            .execute(&self.owner)
            .await
            .expect("seed websites")
            .rows_affected();
            vacuum(self, &["ss_websites", "ss_website_versions"]).await;
            SeedStats {
                rows,
                elapsed: started.elapsed(),
            }
        }

        /// Insert `n` previews, one per website seeded by [`Self::seed_websites`] (so call that
        /// first with at least `n`). States are spread like a working pipeline, and every preview
        /// that was sent has a token and a few events.
        pub async fn seed_previews(&self, n: i64) -> SeedStats {
            let started = Instant::now();
            let rows = sqlx::query(
                "INSERT INTO ss_previews (business_id, website_id, state, held_reason, open_count, \
                                          first_opened_at, sent_at) \
                 SELECT w.business_id, w.id, s.state, \
                        CASE WHEN s.state = 'held_back' THEN 'spot_check' END, \
                        CASE WHEN s.state IN ('opened', 'changes_asked', 'paid') THEN 2 ELSE 0 END, \
                        CASE WHEN s.state IN ('opened', 'changes_asked', 'paid') THEN now() END, \
                        CASE WHEN s.state IN ('sent', 'opened', 'changes_asked', 'paid') THEN now() END \
                 FROM (SELECT id, business_id, row_number() OVER (ORDER BY id) AS rn \
                       FROM ss_websites ORDER BY id LIMIT $1) w \
                 CROSS JOIN LATERAL (SELECT (ARRAY['building', 'held_back', 'ready', 'sent', 'sent', \
                                                   'opened', 'opened', 'changes_asked', 'paid', \
                                                   'closed'])[1 + (w.rn % 10)::int] AS state) s",
            )
            .bind(n)
            .execute(&self.owner)
            .await
            .expect("seed previews")
            .rows_affected();
            sqlx::query(
                "INSERT INTO ss_preview_tokens (token_hash, preview_id) \
                 SELECT sha256(convert_to(id::text, 'UTF8')), id FROM ss_previews \
                 WHERE state IN ('sent', 'opened', 'changes_asked', 'paid')",
            )
            .execute(&self.owner)
            .await
            .expect("seed preview tokens");
            sqlx::query(
                "INSERT INTO ss_preview_events (preview_id, kind) \
                 SELECT p.id, k.kind FROM ss_previews p \
                 CROSS JOIN (VALUES ('created'), ('sent'), ('opened'), ('opened'), ('sent'), \
                                    ('opened'), ('opened'), ('opened'), ('opened'), ('opened')) \
                       AS k(kind)",
            )
            .execute(&self.owner)
            .await
            .expect("seed preview events");
            vacuum(
                self,
                &["ss_previews", "ss_preview_tokens", "ss_preview_events"],
            )
            .await;
            SeedStats {
                rows,
                elapsed: started.elapsed(),
            }
        }

        /// Insert `n` outbox rows: about 1 in 100 queued or running and due, the rest done. Each
        /// row belongs to one of the seeded websites (cycled) with a version made for it.
        pub async fn seed_outbox(&self, n: i64) -> SeedStats {
            let started = Instant::now();
            let rows = sqlx::query(
                "WITH pairs AS ( \
                     SELECT w.id AS website_id, v.id AS version_id, \
                            row_number() OVER (ORDER BY w.id) AS rn \
                     FROM ss_websites w JOIN ss_website_versions v ON v.website_id = w.id), \
                 total AS (SELECT count(*) AS c FROM pairs), \
                 kinds AS (SELECT * FROM (VALUES (0, 'commit_version'), (1, 'publish_live'), \
                                                 (2, 'live_check'), (3, 'payment_paid')) AS k(i, kind)) \
                 INSERT INTO ss_website_outbox (website_id, kind, version_id, state, attempts, next_at) \
                 SELECT p.website_id, k.kind, p.version_id, \
                        CASE WHEN g % 100 = 0 THEN 'queued' ELSE 'done' END, 0, \
                        CASE WHEN g % 100 = 0 THEN now() - interval '1 minute' ELSE now() END \
                 FROM generate_series(0, $1::bigint - 1) g CROSS JOIN total t \
                 JOIN pairs p ON p.rn = 1 + (g / 4) % t.c \
                 JOIN kinds k ON k.i = g % 4",
            )
            .bind(n)
            .execute(&self.owner)
            .await
            .expect("seed outbox")
            .rows_affected();
            vacuum(self, &["ss_website_outbox"]).await;
            SeedStats {
                rows,
                elapsed: started.elapsed(),
            }
        }
    }

    async fn vacuum(db: &TestDb, tables: &[&str]) {
        for table in tables {
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!("VACUUM (ANALYZE) {table}")))
                .execute(&db.owner)
                .await
                .expect("vacuum");
        }
    }
}
