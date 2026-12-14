//! The upload routes' production ports, over the real tables (P3-T15 fix round, ruling R204).
//!
//! The upload endpoints need three ports: business facts and the owner's contact
//! ([`DbBusiness`]), the job queue's scope and generation fence ([`DbJobs`]) and the clock
//! (the Phase 2 clock, wrapped by [`Phase2Clock`](crate::ss::p3::ports::Phase2Clock) in
//! `upload_api::UploadState::from_state`). The remaining ports on [`Ports`](super::super::ports::Ports)
//! belong to the adapters task (P3-T59) and nothing here calls them.
//!
//! Cost shape: every method is one primary-key probe, except `said_build_it_since` (one indexed
//! range over `ss_stage_events` capped at 100 rows) and the consent write (one probe for the
//! business number plus one insert). No scan, no loop over rows in the database.
//!
//! Two honest limits, parked for P3-T59: a business has one known number (`ss_businesses.wa_id`),
//! so it answers as both the public phone and the owner's cell; when a separate public number
//! exists, `facts` splits it here in one place. And `enqueue` writes no activity row: the Phase 2
//! queue insert takes none, and the activity line belongs with the caller that knows the actor.

use std::sync::Arc;

use async_trait::async_trait;
use buzz_db::ss_agent_jobs::{self as jobs_db, NewJob};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::super::ports::{
    BuildItBatch, BusinessFacts, BusinessId, BusinessPort, ClockPort, ConsentSource, Generation,
    JobQueuePort, JobScope, NewWebsiteBusiness, OwnerContact, P3Job, PortError, PortResult,
    StageCursor,
};
use super::super::takeover::placement;
use crate::ss::activity::Actor;

/// Business facts, the owner and consents, from `ss_businesses` and `ss_notice_consents`.
#[derive(Clone)]
pub struct DbBusiness {
    pool: PgPool,
    clock: Arc<dyn ClockPort>,
}

impl std::fmt::Debug for DbBusiness {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DbBusiness")
    }
}

impl DbBusiness {
    /// A business port over `pool`, stamping consent grants with `clock`.
    pub fn new(pool: PgPool, clock: Arc<dyn ClockPort>) -> Self {
        Self { pool, clock }
    }
}

#[derive(sqlx::FromRow)]
struct BusinessRow {
    name: String,
    industry_id: Option<String>,
    business_type_id: Option<String>,
    location: Option<String>,
    area_key: Option<String>,
    wa_id: Option<String>,
    email: Option<String>,
    website: Option<String>,
    language: String,
    rating_hundredths: Option<i32>,
    review_count: Option<i32>,
    contact_name: Option<String>,
}

const BUSINESS_COLUMNS: &str = "name, industry_id, business_type_id, location, area_key, wa_id, \
     email, website, language, rating_hundredths, review_count, contact_name";

#[async_trait]
impl BusinessPort for DbBusiness {
    async fn facts(&self, id: BusinessId) -> PortResult<BusinessFacts> {
        let row: BusinessRow = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {BUSINESS_COLUMNS} FROM ss_businesses WHERE id = $1"
        )))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?
        .ok_or(PortError::NotFound)?;
        Ok(BusinessFacts {
            id,
            name: row.name,
            industry_id: row.industry_id,
            business_type_id: row.business_type_id,
            location: row.location,
            area_key: row.area_key,
            // The one number the business has: its WhatsApp number, which is also the public
            // number its site shows. The job-input scrub still drops it from the facts text
            // when it is the owner's cell (fail closed, P3-T15).
            public_phone: row.wa_id,
            email: row.email,
            website: row.website,
            language: row.language,
            rating_hundredths: row.rating_hundredths,
            review_count: row.review_count,
        })
    }

    async fn owner(&self, id: BusinessId) -> PortResult<OwnerContact> {
        let row: Option<BusinessRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT {BUSINESS_COLUMNS} FROM ss_businesses WHERE id = $1"
        )))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        let row = row.ok_or(PortError::NotFound)?;
        Ok(OwnerContact {
            first_name: row
                .contact_name
                .as_deref()
                .and_then(|name| name.split_whitespace().next())
                .unwrap_or_default()
                .to_owned(),
            cell: row.wa_id.unwrap_or_default(),
            language: row.language,
        })
    }

    async fn has_notice_consent(&self, id: BusinessId) -> PortResult<bool> {
        let yes: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM ss_notice_consents \
             WHERE business_id = $1 AND revoked_at IS NULL)",
        )
        .bind(id)
        .fetch_one(&self.pool)
        .await?;
        Ok(yes)
    }

    async fn record_notice_consent(&self, id: BusinessId, source: ConsentSource) -> PortResult<()> {
        let wa_id: Option<String> =
            sqlx::query_scalar("SELECT wa_id FROM ss_businesses WHERE id = $1")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?
                .ok_or(PortError::NotFound)?;
        let wa_id = wa_id.ok_or_else(|| {
            PortError::Failed("the business has no number to record consent for".to_owned())
        })?;
        let source = match source {
            ConsentSource::PayScreenTick => "pay_screen_tick",
        };
        sqlx::query(
            "INSERT INTO ss_notice_consents (business_id, wa_id, source, granted_at) \
             VALUES ($1, $2, $3, $4) \
             ON CONFLICT (business_id, source) WHERE revoked_at IS NULL DO NOTHING",
        )
        .bind(id)
        .bind(wa_id)
        .bind(source)
        .bind(self.clock.now_utc())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    async fn create_from_website(&self, new: NewWebsiteBusiness) -> PortResult<BusinessId> {
        let entrepreneur_id: Option<Uuid> = match &new.entrepreneur_slug {
            Some(slug) => {
                sqlx::query_scalar("SELECT id FROM ss_entrepreneurs WHERE link_slug = $1")
                    .bind(slug)
                    .fetch_optional(&self.pool)
                    .await?
            }
            None => None,
        };
        let dedupe = buzz_db::ss_businesses::dedupe_key(&new.business_name, "");
        let wa_id = (!new.cell.is_empty()).then_some(new.cell.as_str());
        let created: Option<Uuid> = sqlx::query_scalar(
            "INSERT INTO ss_businesses (name, contact_name, wa_id, email, language, source, \
                                        dedupe_key, entrepreneur_id) \
             VALUES ($1, $2, $3, $4, $5, 'website', $6, $7) \
             ON CONFLICT (dedupe_key) DO NOTHING RETURNING id",
        )
        .bind(&new.business_name)
        .bind(&new.owner_first_name)
        .bind(wa_id)
        .bind(&new.email)
        .bind(&new.language)
        .bind(&dedupe)
        .bind(entrepreneur_id)
        .fetch_optional(&self.pool)
        .await?;
        if let Some(id) = created {
            return Ok(id);
        }
        // The same business again: by its dedupe key, or by its number when the key differed.
        let existing: Option<Uuid> =
            sqlx::query_scalar("SELECT id FROM ss_businesses WHERE dedupe_key = $1")
                .bind(&dedupe)
                .fetch_optional(&self.pool)
                .await?;
        if let Some(id) = existing {
            return Ok(id);
        }
        match wa_id {
            Some(cell) => {
                let existing: Option<Uuid> =
                    sqlx::query_scalar("SELECT id FROM ss_businesses WHERE wa_id = $1")
                        .bind(cell)
                        .fetch_optional(&self.pool)
                        .await?;
                existing.ok_or_else(|| {
                    PortError::Failed("the business could not be created".to_owned())
                })
            }
            None => Err(PortError::Failed(
                "the business could not be created".to_owned(),
            )),
        }
    }

    async fn said_build_it_since(&self, cursor: StageCursor) -> PortResult<BuildItBatch> {
        let rows: Vec<(i64, BusinessId)> = sqlx::query_as(
            "SELECT id, business_id FROM ss_stage_events \
             WHERE to_stage = 'said_build_it' AND id > $1 ORDER BY id LIMIT 100",
        )
        .bind(cursor.0)
        .fetch_all(&self.pool)
        .await?;
        let mut businesses: Vec<BusinessId> = Vec::new();
        for (_, business) in &rows {
            if !businesses.contains(business) {
                businesses.push(*business);
            }
        }
        let next = rows.last().map_or(cursor, |(id, _)| StageCursor(*id));
        Ok(BuildItBatch { businesses, next })
    }
}

/// The job queue and the takeover fence, from `ss_agent_jobs` and the placements.
#[derive(Clone)]
pub struct DbJobs {
    pool: PgPool,
    clock: Arc<dyn ClockPort>,
}

impl std::fmt::Debug for DbJobs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DbJobs")
    }
}

impl DbJobs {
    /// A job port over `pool`, queueing new work for `clock`'s now.
    pub fn new(pool: PgPool, clock: Arc<dyn ClockPort>) -> Self {
        Self { pool, clock }
    }
}

fn input_uuid(inputs: &serde_json::Value, key: &str) -> Option<Uuid> {
    inputs
        .get(key)
        .and_then(serde_json::Value::as_str)
        .and_then(|text| Uuid::parse_str(text).ok())
}

#[async_trait]
impl JobQueuePort for DbJobs {
    async fn enqueue(&self, tx: &mut PgConnection, job: P3Job, _actor: &Actor) -> PortResult<Uuid> {
        let inputs = match job {
            P3Job::BuildPreview { preview_id } => json!({ "preview_id": preview_id }),
            P3Job::ChangePreview { preview_id, ask_id } => {
                json!({ "preview_id": preview_id, "ask_id": ask_id })
            }
            P3Job::AnswerOwner {
                thread_id,
                message_id,
            } => json!({ "thread_id": thread_id, "message_id": message_id }),
            P3Job::ReviewPayment { payment_id } => json!({ "payment_id": payment_id }),
        };
        let preview_id = match job {
            P3Job::BuildPreview { preview_id } | P3Job::ChangePreview { preview_id, .. } => {
                Some(preview_id)
            }
            _ => None,
        };
        let business_id: Option<Uuid> = match preview_id {
            Some(id) => {
                sqlx::query_scalar("SELECT business_id FROM ss_previews WHERE id = $1")
                    .bind(id)
                    .fetch_optional(&mut *tx)
                    .await?
            }
            None => None,
        };
        let dedupe = job.dedupe_key();
        let new = NewJob {
            agent_slug: job.agent().as_str(),
            job_type: job.job_type(),
            inputs: &inputs,
            origin_kind: "rule",
            origin_ref: &dedupe,
            dedupe_key: &dedupe,
            run_after: self.clock.now_utc(),
            business_id,
            campaign_id: None,
        };
        let (id, _created) = jobs_db::insert(&mut *tx, &new).await?;
        Ok(id)
    }

    async fn fence(
        &self,
        computer: Uuid,
        agent: buzz_core::ss::jobs::AgentSlug,
    ) -> PortResult<Option<Generation>> {
        let home = placement::home_for(&self.pool, agent.as_str()).await?;
        Ok(match home {
            Some((placed, generation)) if placed == computer => Some(Generation(generation)),
            _ => None,
        })
    }

    async fn validate_job(&self, job_id: Uuid, scope: JobScope) -> PortResult<Generation> {
        let mut conn = self.pool.acquire().await?;
        let row = jobs_db::get(&mut conn, job_id)
            .await?
            .ok_or(PortError::NotFound)?;
        let in_scope = match (row.job_type.as_str(), &scope) {
            ("designer_build_preview" | "designer_change_preview", JobScope::Preview(id)) => {
                input_uuid(&row.inputs, "preview_id") == Some(*id)
            }
            ("support_answer_owner", JobScope::Thread(id)) => {
                input_uuid(&row.inputs, "thread_id") == Some(*id)
            }
            ("bookkeeper_review_payment", JobScope::Payment(id)) => {
                input_uuid(&row.inputs, "payment_id") == Some(*id)
            }
            _ => false,
        };
        if !in_scope {
            return Err(PortError::WrongScope);
        }
        // The fence: the computer that claimed the job must still be the agent's home. A
        // takeover moves the home, and every older claim goes stale with it.
        let claimed_by = row
            .claimed_by_computer_id
            .ok_or(PortError::StaleGeneration)?;
        let home = placement::home_for(&self.pool, &row.agent_slug).await?;
        match home {
            Some((placed, _)) if placed == claimed_by => {}
            _ => return Err(PortError::StaleGeneration),
        }
        Ok(Generation(row.claim_generation))
    }
}
