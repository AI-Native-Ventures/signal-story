//! The design pipeline of the Outreach desk: a lead is approved for a website design, an agent
//! (the designer) claims it, makes it, the owner approves it and the agent puts it online.
//!
//! Every state of the pipeline is stored on the contact row itself, so a move of the stage and
//! the brief or result that goes with it is ONE statement: stored together or not at all.
//! Every timer is a stored timestamp, never an in-memory one, so a relay restart loses
//! nothing. The relay's reconciler drives the time limits below by passing `now`.
//!
//! Rules (see `docs/whatsapp-outreach.md`):
//! * A claim is atomic: two concurrent callers never get the same contact.
//! * Only the assigned designer may claim, finish or fail a run.
//! * A failed run is not claimable again until the owner asks again.
//! * Nothing is retried for ever: after [`DESIGN_MAX_TRIES`] tries the run fails visibly.

use buzz_core::CommunityId;
use chrono::{DateTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::Row;
use uuid::Uuid;

use crate::error::Result;
use crate::Db;

/// Times the designer is told about one request (and one hosting request) before the relay
/// gives up. Claims are bounded by the same number.
pub const DESIGN_MAX_TRIES: i32 = 3;
/// Seconds a request may wait for a claim before the designer is told again.
pub const DESIGN_UNCLAIMED_AFTER_SECS: i64 = 10 * 60;
/// Seconds a claim may stay open before it counts as stale: it can be claimed again and the
/// reconciler releases it.
pub const DESIGN_CLAIM_STALE_AFTER_SECS: i64 = 30 * 60;
/// Seconds between two attempts to post one notice that could not be posted.
pub const DESIGN_NOTICE_RETRY_SECS: i64 = 60;
/// Attempts to post one notice before the relay stops trying (the desk still shows the state).
pub const DESIGN_NOTICE_MAX_TRIES: i32 = 10;
/// The failure shown when the designer never finished a design.
pub const DESIGN_EXHAUSTED_REASON: &str = "Designer did not finish after 3 tries";
/// The failure shown when the designer never put an approved design online.
pub const DESIGN_HOST_EXHAUSTED_REASON: &str = "Designer did not finish hosting after 3 tries";

/// The columns [`DesignRun::from_row`] reads, for a query over `whatsapp_contacts c`.
pub const DESIGN_COLUMNS: &str = "c.design_note, c.design_links, c.design_designer, \
     c.design_requested_at, c.design_started_at, c.design_attempts, c.design_failed_reason, \
     c.design_notified_at, c.design_mentions, c.design_canvas_url, c.design_ready_at, \
     c.design_approved_at, c.design_approved_by, c.design_host_started_at, \
     c.design_host_attempts, c.design_host_failed_reason, c.design_host_notified_at, \
     c.design_host_mentions, c.design_site_url, c.design_hosted_at, c.design_notice, \
     c.design_notice_tries, c.design_notice_at";

/// Where a contact stands in the design pipeline. `requested_at` is `None` for a contact that
/// never entered it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DesignRun {
    /// What the owner found on Google, if written.
    pub note: Option<String>,
    /// Facebook, Instagram, TikTok or other addresses, at most eight.
    pub links: Vec<String>,
    /// The agent that makes the design and puts it online.
    pub designer: Option<Vec<u8>>,
    /// When the design was asked for.
    pub requested_at: Option<DateTime<Utc>>,
    /// When the designer claimed it (open claim), if it is claimed.
    pub started_at: Option<DateTime<Utc>>,
    /// Claims so far.
    pub attempts: i32,
    /// Why the run failed, until the owner asks again.
    pub failed_reason: Option<String>,
    /// When the designer was last told about the request.
    pub notified_at: Option<DateTime<Utc>>,
    /// Times the designer was told about the request.
    pub mentions: i32,
    /// The finished design.
    pub canvas_url: Option<String>,
    /// When it was finished.
    pub ready_at: Option<DateTime<Utc>>,
    /// When an owner or admin approved it.
    pub approved_at: Option<DateTime<Utc>>,
    /// Who approved it.
    pub approved_by: Option<Vec<u8>>,
    /// When the designer claimed the hosting (open claim), if it is claimed.
    pub host_started_at: Option<DateTime<Utc>>,
    /// Hosting claims so far.
    pub host_attempts: i32,
    /// Why hosting failed, until the owner approves again.
    pub host_failed_reason: Option<String>,
    /// When the designer was last told to host it.
    pub host_notified_at: Option<DateTime<Utc>>,
    /// Times the designer was told to host it.
    pub host_mentions: i32,
    /// The address of the site that is online.
    pub site_url: Option<String>,
    /// When it went online.
    pub hosted_at: Option<DateTime<Utc>>,
    /// A notice that still has to reach Outreach (`design_ready`, `design_failed`, `site_live`
    /// or `design_host_failed`).
    pub notice: Option<String>,
    /// Attempts to post that notice so far.
    pub notice_tries: i32,
    /// When the last attempt was made.
    pub notice_at: Option<DateTime<Utc>>,
}

impl DesignRun {
    /// Read the [`DESIGN_COLUMNS`] of a row.
    pub fn from_row(row: &PgRow) -> Result<Self> {
        Ok(Self {
            note: row.try_get("design_note")?,
            links: row.try_get("design_links")?,
            designer: row.try_get("design_designer")?,
            requested_at: row.try_get("design_requested_at")?,
            started_at: row.try_get("design_started_at")?,
            attempts: row.try_get("design_attempts")?,
            failed_reason: row.try_get("design_failed_reason")?,
            notified_at: row.try_get("design_notified_at")?,
            mentions: row.try_get("design_mentions")?,
            canvas_url: row.try_get("design_canvas_url")?,
            ready_at: row.try_get("design_ready_at")?,
            approved_at: row.try_get("design_approved_at")?,
            approved_by: row.try_get("design_approved_by")?,
            host_started_at: row.try_get("design_host_started_at")?,
            host_attempts: row.try_get("design_host_attempts")?,
            host_failed_reason: row.try_get("design_host_failed_reason")?,
            host_notified_at: row.try_get("design_host_notified_at")?,
            host_mentions: row.try_get("design_host_mentions")?,
            site_url: row.try_get("design_site_url")?,
            hosted_at: row.try_get("design_hosted_at")?,
            notice: row.try_get("design_notice")?,
            notice_tries: row.try_get("design_notice_tries")?,
            notice_at: row.try_get("design_notice_at")?,
        })
    }
}

/// A request for a design: the brief that is stored together with the stage
/// `approved_for_design`. Storing it resets the whole run.
#[derive(Clone, Copy, Debug)]
pub struct DesignRequest<'a> {
    /// What the owner found on Google.
    pub note: Option<&'a str>,
    /// Addresses of the business elsewhere on the web.
    pub links: &'a [String],
    /// The agent that makes the design.
    pub designer: &'a [u8],
}

/// An agent that can be given a design to make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Designer {
    /// Hex pubkey.
    pub pubkey: String,
    /// Profile name, when one is set.
    pub display_name: Option<String>,
}

/// Which of the two requests to the designer a mention belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DesignMentionKind {
    /// "Make the design" (`design_requested`).
    Design,
    /// "Put the approved design online" (`design_host_requested`).
    Host,
}

/// A contact whose designer has to be told (again), claimed atomically by
/// [`Db::whatsapp_design_take_mentions`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesignMention {
    /// The company.
    pub community: CommunityId,
    /// The contact.
    pub wa_id: String,
    /// Which request.
    pub kind: DesignMentionKind,
}

/// A notice that has to be posted, claimed atomically by [`Db::whatsapp_design_take_notices`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DesignNoticeDue {
    /// The company.
    pub community: CommunityId,
    /// The contact.
    pub wa_id: String,
    /// `design_ready`, `design_failed`, `site_live` or `design_host_failed`.
    pub kind: String,
}

/// What one reconciler pass stopped: runs that used all their tries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DesignExhausted {
    /// Design runs that failed because the designer never finished.
    pub designs: usize,
    /// Hosting runs that failed because the designer never put the design online.
    pub hostings: usize,
}

/// Narrows a reconciler step to one company, or to one contact of it (the handler that just
/// stored a request, or a test that must not touch another company's runs).
#[derive(Clone, Copy, Debug)]
pub struct DesignScope<'a> {
    /// The company.
    pub community: CommunityId,
    /// One contact of it, or every contact when `None`.
    pub wa_id: Option<&'a str>,
}

impl<'a> DesignScope<'a> {
    /// The two optional filters a statement binds.
    fn filters(scope: Option<Self>) -> (Option<Uuid>, Option<&'a str>) {
        (
            scope.map(|scope| uuid_of(scope.community)),
            scope.and_then(|scope| scope.wa_id),
        )
    }
}

fn uuid_of(community: CommunityId) -> Uuid {
    *community.as_uuid()
}

fn from_uuid(id: Uuid) -> CommunityId {
    CommunityId::from_uuid(id)
}

impl Db {
    /// Agents that can be given a design: members of the Outreach channel that are agents
    /// (a recorded agent owner or an agent type), never a person and never a deactivated
    /// profile. By name, at most `limit` rows.
    pub async fn whatsapp_list_designers(
        &self,
        community: CommunityId,
        outreach_channel: Option<Uuid>,
        limit: i64,
    ) -> Result<Vec<Designer>> {
        let rows = sqlx::query(
            "SELECT encode(cm.pubkey, 'hex') AS pubkey, u.display_name \
             FROM channel_members cm \
             JOIN channels c \
               ON c.community_id = cm.community_id AND c.id = cm.channel_id \
              AND c.deleted_at IS NULL \
             JOIN users u ON u.community_id = cm.community_id AND u.pubkey = cm.pubkey \
             WHERE cm.community_id = $1 AND cm.channel_id = $2 AND cm.removed_at IS NULL \
               AND (u.agent_owner_pubkey IS NOT NULL OR u.agent_type IS NOT NULL) \
               AND u.deactivated_at IS NULL \
             ORDER BY lower(COALESCE(u.display_name, '')), cm.pubkey \
             LIMIT $3",
        )
        .bind(uuid_of(community))
        .bind(outreach_channel)
        .bind(limit.clamp(1, 500))
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(Designer {
                    pubkey: row.try_get("pubkey")?,
                    display_name: row.try_get("display_name")?,
                })
            })
            .collect()
    }

    /// Hex pubkeys of the owners and admins that are people, owners first: who a design notice
    /// mentions. An agent is never one of them, whatever role row it holds.
    pub async fn whatsapp_list_owner_admins(
        &self,
        community: CommunityId,
        limit: i64,
    ) -> Result<Vec<String>> {
        let rows = sqlx::query(
            "SELECT rm.pubkey \
             FROM relay_members rm \
             LEFT JOIN users u \
                    ON u.community_id = rm.community_id AND encode(u.pubkey, 'hex') = rm.pubkey \
             WHERE rm.community_id = $1 AND rm.role IN ('owner', 'admin') \
               AND rm.pubkey ~ '^[0-9a-f]{64}$' \
               AND (u.pubkey IS NULL \
                    OR (u.agent_owner_pubkey IS NULL AND u.agent_type IS NULL \
                        AND u.deactivated_at IS NULL)) \
             ORDER BY CASE rm.role WHEN 'owner' THEN 0 ELSE 1 END, rm.pubkey \
             LIMIT $2",
        )
        .bind(uuid_of(community))
        .bind(limit.clamp(1, 100))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(|row| Ok(row.try_get("pubkey")?)).collect()
    }

    /// Claim the OLDEST contact waiting for `designer` to design it, atomically: two
    /// concurrent callers never get the same contact. Returns its number, or `None` when
    /// nothing waits. A contact qualifies when it is `approved_for_design`, assigned to
    /// `designer`, has not failed, did not opt out, has tries left, and is unclaimed or its
    /// claim is older than [`DESIGN_CLAIM_STALE_AFTER_SECS`].
    pub async fn whatsapp_design_claim_next(
        &self,
        community: CommunityId,
        designer: &[u8],
        now: DateTime<Utc>,
    ) -> Result<Option<String>> {
        let wa_id: Option<String> = sqlx::query_scalar(
            "WITH pick AS ( \
                 SELECT community_id, wa_id FROM whatsapp_contacts \
                 WHERE community_id = $1 AND manual_stage = 'approved_for_design' \
                   AND design_designer = $2 AND design_failed_reason IS NULL \
                   AND opted_out_at IS NULL AND design_attempts < $3 \
                   AND (design_started_at IS NULL \
                        OR design_started_at <= $4 - make_interval(secs => $5)) \
                 ORDER BY design_requested_at NULLS LAST, wa_id \
                 LIMIT 1 FOR UPDATE SKIP LOCKED) \
             UPDATE whatsapp_contacts c SET \
                 design_started_at = $4, design_attempts = c.design_attempts + 1, \
                 updated_at = now() \
             FROM pick \
             WHERE c.community_id = pick.community_id AND c.wa_id = pick.wa_id \
             RETURNING c.wa_id",
        )
        .bind(uuid_of(community))
        .bind(designer)
        .bind(DESIGN_MAX_TRIES)
        .bind(now)
        .bind(DESIGN_CLAIM_STALE_AFTER_SECS as f64)
        .fetch_optional(&self.pool)
        .await?;
        Ok(wa_id)
    }

    /// The designer finished: `approved_for_design` becomes `design_ready` with the canvas
    /// address, the claim is cleared and the "design ready" notice is queued, in ONE statement.
    /// `false` when the contact is not `approved_for_design`, not assigned to `designer`, or
    /// not claimed.
    pub async fn whatsapp_design_finish_ready(
        &self,
        community: CommunityId,
        wa_id: &str,
        designer: &[u8],
        canvas_url: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_contacts SET \
                 manual_stage = 'design_ready', manual_stage_by = $3, manual_stage_at = $4, \
                 design_canvas_url = $5, design_ready_at = $4, design_started_at = NULL, \
                 design_notice = 'design_ready', design_notice_tries = 0, \
                 design_notice_at = NULL, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND manual_stage = 'approved_for_design' \
               AND design_designer = $3 AND design_started_at IS NOT NULL \
               AND design_failed_reason IS NULL AND opted_out_at IS NULL",
        )
        .bind(uuid_of(community))
        .bind(wa_id)
        .bind(designer)
        .bind(now)
        .bind(canvas_url)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// The designer could not finish: the contact stays `approved_for_design`, the claim is
    /// cleared, the reason is stored and the "design failed" notice is queued. The contact is
    /// not claimable again until the owner asks again. `false` under the same conditions as
    /// [`Db::whatsapp_design_finish_ready`].
    pub async fn whatsapp_design_finish_failed(
        &self,
        community: CommunityId,
        wa_id: &str,
        designer: &[u8],
        reason: &str,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_contacts SET \
                 design_started_at = NULL, design_failed_reason = $4, \
                 design_notice = 'design_failed', design_notice_tries = 0, \
                 design_notice_at = NULL, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND manual_stage = 'approved_for_design' \
               AND design_designer = $3 AND design_started_at IS NOT NULL \
               AND design_failed_reason IS NULL AND opted_out_at IS NULL",
        )
        .bind(uuid_of(community))
        .bind(wa_id)
        .bind(designer)
        .bind(reason)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// An owner or admin approves a finished design for hosting: stores who and when, and
    /// starts a fresh hosting run (claim, tries and failure cleared). Allowed on a
    /// `design_ready` contact that has a designer and a canvas, and that is not already
    /// approved unless the last hosting failed (the owner's "try again"). `false` otherwise.
    pub async fn whatsapp_design_approve(
        &self,
        community: CommunityId,
        wa_id: &str,
        by: &[u8],
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_contacts SET \
                 design_approved_at = $4, design_approved_by = $3, \
                 design_host_started_at = NULL, design_host_attempts = 0, \
                 design_host_failed_reason = NULL, design_host_notified_at = NULL, \
                 design_host_mentions = 0, design_notice = NULL, design_notice_tries = 0, \
                 design_notice_at = NULL, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND manual_stage = 'design_ready' \
               AND design_designer IS NOT NULL AND design_canvas_url IS NOT NULL \
               AND opted_out_at IS NULL \
               AND (design_approved_at IS NULL OR design_host_failed_reason IS NOT NULL)",
        )
        .bind(uuid_of(community))
        .bind(wa_id)
        .bind(by)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Claim the OLDEST approved design waiting to be put online by `designer`, atomically.
    /// A contact qualifies when it is `design_ready`, approved, assigned to `designer`, has not
    /// failed hosting, did not opt out, has tries left, and its hosting is unclaimed or the
    /// claim is stale.
    pub async fn whatsapp_design_host_claim_next(
        &self,
        community: CommunityId,
        designer: &[u8],
        now: DateTime<Utc>,
    ) -> Result<Option<String>> {
        let wa_id: Option<String> = sqlx::query_scalar(
            "WITH pick AS ( \
                 SELECT community_id, wa_id FROM whatsapp_contacts \
                 WHERE community_id = $1 AND manual_stage = 'design_ready' \
                   AND design_approved_at IS NOT NULL AND design_designer = $2 \
                   AND design_host_failed_reason IS NULL AND opted_out_at IS NULL \
                   AND design_host_attempts < $3 \
                   AND (design_host_started_at IS NULL \
                        OR design_host_started_at <= $4 - make_interval(secs => $5)) \
                 ORDER BY design_approved_at, wa_id \
                 LIMIT 1 FOR UPDATE SKIP LOCKED) \
             UPDATE whatsapp_contacts c SET \
                 design_host_started_at = $4, \
                 design_host_attempts = c.design_host_attempts + 1, updated_at = now() \
             FROM pick \
             WHERE c.community_id = pick.community_id AND c.wa_id = pick.wa_id \
             RETURNING c.wa_id",
        )
        .bind(uuid_of(community))
        .bind(designer)
        .bind(DESIGN_MAX_TRIES)
        .bind(now)
        .bind(DESIGN_CLAIM_STALE_AFTER_SECS as f64)
        .fetch_optional(&self.pool)
        .await?;
        Ok(wa_id)
    }

    /// The designer put the approved design online: `design_ready` becomes `ready_to_show`
    /// with the site address, the claim is cleared and the "site live" notice is queued, in ONE
    /// statement. `false` when the contact is not approved, not assigned to `designer`, or its
    /// hosting is not claimed.
    pub async fn whatsapp_design_finish_hosted(
        &self,
        community: CommunityId,
        wa_id: &str,
        designer: &[u8],
        site_url: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_contacts SET \
                 manual_stage = 'ready_to_show', manual_stage_by = $3, manual_stage_at = $4, \
                 design_site_url = $5, design_hosted_at = $4, design_host_started_at = NULL, \
                 design_notice = 'site_live', design_notice_tries = 0, \
                 design_notice_at = NULL, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND manual_stage = 'design_ready' \
               AND design_approved_at IS NOT NULL AND design_designer = $3 \
               AND design_host_started_at IS NOT NULL AND design_host_failed_reason IS NULL \
               AND opted_out_at IS NULL",
        )
        .bind(uuid_of(community))
        .bind(wa_id)
        .bind(designer)
        .bind(now)
        .bind(site_url)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// The designer could not put the design online: the contact stays `design_ready`, the
    /// hosting claim is cleared, the reason is stored and the "hosting failed" notice is queued.
    /// Not claimable again until the owner approves again. `false` under the same conditions as
    /// [`Db::whatsapp_design_finish_hosted`].
    pub async fn whatsapp_design_finish_host_failed(
        &self,
        community: CommunityId,
        wa_id: &str,
        designer: &[u8],
        reason: &str,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_contacts SET \
                 design_host_started_at = NULL, design_host_failed_reason = $4, \
                 design_notice = 'design_host_failed', design_notice_tries = 0, \
                 design_notice_at = NULL, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND manual_stage = 'design_ready' \
               AND design_approved_at IS NOT NULL AND design_designer = $3 \
               AND design_host_started_at IS NOT NULL AND design_host_failed_reason IS NULL \
               AND opted_out_at IS NULL",
        )
        .bind(uuid_of(community))
        .bind(wa_id)
        .bind(designer)
        .bind(reason)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Fail the runs that used all their tries and whose last try ran out of time: a request
    /// nobody claimed for [`DESIGN_UNCLAIMED_AFTER_SECS`], or a claim open for
    /// [`DESIGN_CLAIM_STALE_AFTER_SECS`], after [`DESIGN_MAX_TRIES`] mentions or claims.
    /// Stores the failure and queues its notice.
    pub async fn whatsapp_design_exhaust(
        &self,
        now: DateTime<Utc>,
        scope: Option<DesignScope<'_>>,
        limit: i64,
    ) -> Result<DesignExhausted> {
        let (community, wa_id) = DesignScope::filters(scope);
        let designs: Vec<String> = sqlx::query_scalar(
            "WITH due AS ( \
                 SELECT community_id, wa_id FROM whatsapp_contacts \
                 WHERE manual_stage = 'approved_for_design' AND design_designer IS NOT NULL \
                   AND design_failed_reason IS NULL AND opted_out_at IS NULL \
                   AND (design_mentions >= $1 OR design_attempts >= $1) \
                   AND ((design_started_at IS NULL \
                         AND (design_notified_at IS NULL \
                              OR design_notified_at <= $2 - make_interval(secs => $3))) \
                        OR (design_started_at IS NOT NULL \
                            AND design_started_at <= $2 - make_interval(secs => $4))) \
                   AND ($7::uuid IS NULL OR community_id = $7) \
                   AND ($8::text IS NULL OR wa_id = $8) \
                 ORDER BY design_requested_at NULLS LAST, wa_id \
                 LIMIT $5 FOR UPDATE SKIP LOCKED) \
             UPDATE whatsapp_contacts c SET \
                 design_started_at = NULL, design_failed_reason = $6, \
                 design_notice = 'design_failed', design_notice_tries = 0, \
                 design_notice_at = NULL, updated_at = now() \
             FROM due \
             WHERE c.community_id = due.community_id AND c.wa_id = due.wa_id \
             RETURNING c.wa_id",
        )
        .bind(DESIGN_MAX_TRIES)
        .bind(now)
        .bind(DESIGN_UNCLAIMED_AFTER_SECS as f64)
        .bind(DESIGN_CLAIM_STALE_AFTER_SECS as f64)
        .bind(limit.clamp(1, 500))
        .bind(DESIGN_EXHAUSTED_REASON)
        .bind(community)
        .bind(wa_id)
        .fetch_all(&self.pool)
        .await?;
        let hostings: Vec<String> = sqlx::query_scalar(
            "WITH due AS ( \
                 SELECT community_id, wa_id FROM whatsapp_contacts \
                 WHERE manual_stage = 'design_ready' AND design_approved_at IS NOT NULL \
                   AND design_designer IS NOT NULL AND design_host_failed_reason IS NULL \
                   AND opted_out_at IS NULL \
                   AND (design_host_mentions >= $1 OR design_host_attempts >= $1) \
                   AND ((design_host_started_at IS NULL \
                         AND (design_host_notified_at IS NULL \
                              OR design_host_notified_at <= $2 - make_interval(secs => $3))) \
                        OR (design_host_started_at IS NOT NULL \
                            AND design_host_started_at <= $2 - make_interval(secs => $4))) \
                   AND ($7::uuid IS NULL OR community_id = $7) \
                   AND ($8::text IS NULL OR wa_id = $8) \
                 ORDER BY design_approved_at, wa_id \
                 LIMIT $5 FOR UPDATE SKIP LOCKED) \
             UPDATE whatsapp_contacts c SET \
                 design_host_started_at = NULL, design_host_failed_reason = $6, \
                 design_notice = 'design_host_failed', design_notice_tries = 0, \
                 design_notice_at = NULL, updated_at = now() \
             FROM due \
             WHERE c.community_id = due.community_id AND c.wa_id = due.wa_id \
             RETURNING c.wa_id",
        )
        .bind(DESIGN_MAX_TRIES)
        .bind(now)
        .bind(DESIGN_UNCLAIMED_AFTER_SECS as f64)
        .bind(DESIGN_CLAIM_STALE_AFTER_SECS as f64)
        .bind(limit.clamp(1, 500))
        .bind(DESIGN_HOST_EXHAUSTED_REASON)
        .bind(community)
        .bind(wa_id)
        .fetch_all(&self.pool)
        .await?;
        Ok(DesignExhausted {
            designs: designs.len(),
            hostings: hostings.len(),
        })
    }

    /// Take the requests whose designer has to be told now, atomically, so only one caller
    /// posts each notice: a request never mentioned, or mentioned more than
    /// [`DESIGN_UNCLAIMED_AFTER_SECS`] ago and still unclaimed, or whose claim went stale
    /// (the claim is released). Each take counts as one of [`DESIGN_MAX_TRIES`]. `scope`
    /// narrows the pass to one company or one contact.
    pub async fn whatsapp_design_take_mentions(
        &self,
        now: DateTime<Utc>,
        scope: Option<DesignScope<'_>>,
        limit: i64,
    ) -> Result<Vec<DesignMention>> {
        let (community, wa_id) = DesignScope::filters(scope);
        let mut taken = Vec::new();
        let designs = sqlx::query(
            "WITH due AS ( \
                 SELECT community_id, wa_id FROM whatsapp_contacts \
                 WHERE manual_stage = 'approved_for_design' AND design_designer IS NOT NULL \
                   AND design_failed_reason IS NULL AND opted_out_at IS NULL \
                   AND design_mentions < $1 AND design_attempts < $1 \
                   AND ((design_started_at IS NULL \
                         AND (design_notified_at IS NULL \
                              OR design_notified_at <= $2 - make_interval(secs => $3))) \
                        OR (design_started_at IS NOT NULL \
                            AND design_started_at <= $2 - make_interval(secs => $4))) \
                   AND ($5::uuid IS NULL OR community_id = $5) \
                   AND ($6::text IS NULL OR wa_id = $6) \
                 ORDER BY design_requested_at NULLS LAST, wa_id \
                 LIMIT $7 FOR UPDATE SKIP LOCKED) \
             UPDATE whatsapp_contacts c SET \
                 design_started_at = NULL, design_notified_at = $2, \
                 design_mentions = c.design_mentions + 1, updated_at = now() \
             FROM due \
             WHERE c.community_id = due.community_id AND c.wa_id = due.wa_id \
             RETURNING c.community_id, c.wa_id",
        )
        .bind(DESIGN_MAX_TRIES)
        .bind(now)
        .bind(DESIGN_UNCLAIMED_AFTER_SECS as f64)
        .bind(DESIGN_CLAIM_STALE_AFTER_SECS as f64)
        .bind(community)
        .bind(wa_id)
        .bind(limit.clamp(1, 500))
        .fetch_all(&self.pool)
        .await?;
        for row in &designs {
            taken.push(DesignMention {
                community: from_uuid(row.try_get("community_id")?),
                wa_id: row.try_get("wa_id")?,
                kind: DesignMentionKind::Design,
            });
        }
        let hostings = sqlx::query(
            "WITH due AS ( \
                 SELECT community_id, wa_id FROM whatsapp_contacts \
                 WHERE manual_stage = 'design_ready' AND design_approved_at IS NOT NULL \
                   AND design_designer IS NOT NULL AND design_host_failed_reason IS NULL \
                   AND opted_out_at IS NULL \
                   AND design_host_mentions < $1 AND design_host_attempts < $1 \
                   AND ((design_host_started_at IS NULL \
                         AND (design_host_notified_at IS NULL \
                              OR design_host_notified_at <= $2 - make_interval(secs => $3))) \
                        OR (design_host_started_at IS NOT NULL \
                            AND design_host_started_at <= $2 - make_interval(secs => $4))) \
                   AND ($5::uuid IS NULL OR community_id = $5) \
                   AND ($6::text IS NULL OR wa_id = $6) \
                 ORDER BY design_approved_at, wa_id \
                 LIMIT $7 FOR UPDATE SKIP LOCKED) \
             UPDATE whatsapp_contacts c SET \
                 design_host_started_at = NULL, design_host_notified_at = $2, \
                 design_host_mentions = c.design_host_mentions + 1, updated_at = now() \
             FROM due \
             WHERE c.community_id = due.community_id AND c.wa_id = due.wa_id \
             RETURNING c.community_id, c.wa_id",
        )
        .bind(DESIGN_MAX_TRIES)
        .bind(now)
        .bind(DESIGN_UNCLAIMED_AFTER_SECS as f64)
        .bind(DESIGN_CLAIM_STALE_AFTER_SECS as f64)
        .bind(community)
        .bind(wa_id)
        .bind(limit.clamp(1, 500))
        .fetch_all(&self.pool)
        .await?;
        for row in &hostings {
            taken.push(DesignMention {
                community: from_uuid(row.try_get("community_id")?),
                wa_id: row.try_get("wa_id")?,
                kind: DesignMentionKind::Host,
            });
        }
        Ok(taken)
    }

    /// Take the queued notices that are due, atomically, so only one caller posts each: a
    /// notice never tried, or last tried more than [`DESIGN_NOTICE_RETRY_SECS`] ago, with
    /// fewer than [`DESIGN_NOTICE_MAX_TRIES`] tries. Each take counts as one try. `scope`
    /// narrows the pass to one contact.
    pub async fn whatsapp_design_take_notices(
        &self,
        now: DateTime<Utc>,
        scope: Option<DesignScope<'_>>,
        limit: i64,
    ) -> Result<Vec<DesignNoticeDue>> {
        let (community, wa_id) = DesignScope::filters(scope);
        let rows = sqlx::query(
            "WITH due AS ( \
                 SELECT community_id, wa_id FROM whatsapp_contacts \
                 WHERE design_notice IS NOT NULL AND design_notice_tries < $1 \
                   AND (design_notice_at IS NULL \
                        OR design_notice_at <= $2 - make_interval(secs => $3)) \
                   AND ($4::uuid IS NULL OR community_id = $4) \
                   AND ($5::text IS NULL OR wa_id = $5) \
                 ORDER BY design_notice_at NULLS FIRST, wa_id \
                 LIMIT $6 FOR UPDATE SKIP LOCKED) \
             UPDATE whatsapp_contacts c SET \
                 design_notice_tries = c.design_notice_tries + 1, design_notice_at = $2 \
             FROM due \
             WHERE c.community_id = due.community_id AND c.wa_id = due.wa_id \
             RETURNING c.community_id, c.wa_id, c.design_notice",
        )
        .bind(DESIGN_NOTICE_MAX_TRIES)
        .bind(now)
        .bind(DESIGN_NOTICE_RETRY_SECS as f64)
        .bind(community)
        .bind(wa_id)
        .bind(limit.clamp(1, 500))
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(DesignNoticeDue {
                    community: from_uuid(row.try_get("community_id")?),
                    wa_id: row.try_get("wa_id")?,
                    kind: row.try_get("design_notice")?,
                })
            })
            .collect()
    }

    /// The notice `kind` of a contact reached Outreach: stop retrying it. Does nothing when a
    /// newer notice replaced it meanwhile.
    pub async fn whatsapp_design_clear_notice(
        &self,
        community: CommunityId,
        wa_id: &str,
        kind: &str,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_contacts SET design_notice = NULL, design_notice_tries = 0, \
                 design_notice_at = NULL, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND design_notice = $3",
        )
        .bind(uuid_of(community))
        .bind(wa_id)
        .bind(kind)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }
}
