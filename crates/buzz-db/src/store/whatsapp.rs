//! Per-company WhatsApp outreach state: connection (sealed secrets), settings, templates,
//! contacts, messages and batches. Contract: `docs/whatsapp-outreach.md`.
//!
//! Every statement is scoped by `community_id`. Secrets are stored exactly as the relay
//! sealed them; nothing in this module can open them, and nothing here logs a value.

use buzz_core::CommunityId;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};
use uuid::Uuid;

use crate::error::{DbError, Result};
use crate::Db;

/// Highest daily cap an owner can set.
pub const MAX_DAILY_NEW_CHAT_CAP: i32 = 1000;
/// Default daily cap on NEW chats.
pub const DEFAULT_DAILY_NEW_CHAT_CAP: i32 = 30;
/// Durable reason shown when an owner deliberately stops all sending.
pub const OWNER_PAUSE_REASON: &str = "owner paused";
/// Durable reason shown when Meta reports RED quality.
pub const QUALITY_PAUSE_REASON: &str = "Quality rating is RED. Sending stopped.";
/// Failed Colony posts of one message before the repair loop gives up on it.
pub const POST_MAX_ATTEMPTS: i32 = 24;
/// Failed downloads of one inbound media file before the owner has to press Retry.
pub const MEDIA_MAX_ATTEMPTS: i32 = 8;
/// Failed follow-up posts (the link added to an already posted message) before the repair
/// loop stops trying. Counted together with the download attempts of the same row.
pub const MEDIA_LINK_MAX_ATTEMPTS: i32 = 40;
/// Idempotency-key prefix assigned only by the interactive WhatsApp send command.
///
/// Batch and relay-owned follow-up rows use their own prefixes.
pub const SEND_REQUEST_IDEMPOTENCY_PREFIX: &str = "req:";

/// The shared predicate for every read of the durable business-stop ledger.
///
/// Legacy rows written for an ordinary inbound reply are inert only while no linked contact has
/// an active opt-out. The contact projection is updated atomically with an inbound opt-out and
/// cleared by its undo path, so it is the current source of truth for this fallback. Every other
/// reason, including an unknown future reason, remains an active stop so the relay fails closed.
/// This expands to a SQL literal so sqlx continues to validate each query as static SQL.
macro_rules! active_whatsapp_business_stop_predicate {
    () => {
        "(b.reason IS DISTINCT FROM 'inbound reply received' \
          OR EXISTS ( \
              SELECT 1 FROM whatsapp_contacts opted_out_contact \
              WHERE opted_out_contact.community_id = b.community_id \
                AND opted_out_contact.lead_id = b.business_id \
                AND opted_out_contact.opted_out_at IS NOT NULL \
          ))"
    };
}

/// `SELECT` of the deduplicated templates of the accounts that still have a connected number.
/// One row per (name, language): the owner's custom title wins, then the newest sync. `$extra`
/// adds conditions on `t`, `$tail` goes after the order (a `LIMIT`).
macro_rules! connected_template_select {
    ($extra:literal, $tail:literal) => {
        concat!(
            "SELECT DISTINCT ON (t.name, t.language) t.name, t.language, t.category, t.status, \
                    t.body, t.slots, t.buttons, t.title, t.title_custom, t.proposed_title, \
                    ARRAY(SELECT x.waba_id FROM whatsapp_templates x \
                          WHERE x.community_id = t.community_id AND x.name = t.name \
                            AND x.language = t.language \
                            AND EXISTS (SELECT 1 FROM whatsapp_connections n \
                                        WHERE n.community_id = x.community_id \
                                          AND n.waba_id = x.waba_id) \
                          ORDER BY x.waba_id) AS waba_ids \
             FROM whatsapp_templates t \
             WHERE t.community_id = $1 \
               AND EXISTS (SELECT 1 FROM whatsapp_connections n \
                           WHERE n.community_id = t.community_id AND n.waba_id = t.waba_id) ",
            $extra,
            " ORDER BY t.name, t.language, t.title_custom DESC, t.synced_at DESC, t.waba_id",
            $tail
        )
    };
}

/// The column list of a connection row, as one string literal (sqlx takes only static SQL).
macro_rules! connection_columns {
    () => {
        "id, phone_number_id, waba_id, display_phone_number, verified_name, quality_rating, \
         phone_status, kek_id, sealed_token, token_nonce, sealed_app_secret, app_secret_nonce, \
         verify_token_hash, created_by, created_at, owner_paused, owner_paused_by, \
         owner_paused_at, quality_paused, meta_paused, meta_pause_reason, meta_paused_at, \
         token_paused, account_health_code, account_health_text, account_health_at, \
         account_health_resume_requested_at, health_payment, health_meta, health_detail, \
         daily_new_chat_cap"
    };
}

async fn begin(pool: &PgPool) -> Result<sqlx::Transaction<'static, sqlx::Postgres>> {
    let connection = crate::observability::acquire_writer(
        pool,
        crate::observability::WriterOperation::EventWrite,
    )
    .await?;
    Ok(sqlx::Transaction::begin(connection, None).await?)
}

/// Persist one number's account-health fence in the same transaction as the refusal that
/// caused it. Only that number stops: the company's other numbers keep sending. Returns whether
/// this is a newly unhealthy state, which callers use to avoid duplicate owner notifications
/// while Meta keeps returning the same refusal. A number removed in the meantime is not an
/// error and is not newly unhealthy.
async fn mark_account_unhealthy_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    community: CommunityId,
    connection_id: Uuid,
    error_code: &str,
    error_text: &str,
    pause_reason: &str,
    now: DateTime<Utc>,
) -> Result<bool> {
    let previous: Option<(Option<String>, bool)> = sqlx::query_as(
        "SELECT account_health_code, meta_paused FROM whatsapp_connections \
         WHERE community_id = $1 AND id = $2 FOR UPDATE",
    )
    .bind(community.as_uuid())
    .bind(connection_id)
    .fetch_optional(&mut **tx)
    .await?;
    let Some(previous) = previous else {
        return Ok(false);
    };
    // A resumed incident stays visible until the next accepted Graph send. If the same code
    // fails again during that resume attempt, the connection has become unhealthy again and
    // the owner needs another notification even though the stored code did not change.
    let became_unhealthy = !previous.1 || previous.0.as_deref() != Some(error_code);

    sqlx::query(
        "UPDATE whatsapp_connections SET meta_paused = TRUE, meta_pause_reason = $3, \
             meta_paused_at = $6, \
             account_health_code = $4, account_health_text = $5, account_health_at = $6, \
             account_health_resume_requested_at = NULL, updated_at = now() \
         WHERE community_id = $1 AND id = $2",
    )
    .bind(community.as_uuid())
    .bind(connection_id)
    .bind(pause_reason.chars().take(500).collect::<String>())
    .bind(error_code.chars().take(64).collect::<String>())
    .bind(error_text.chars().take(500).collect::<String>())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(became_unhealthy)
}

/// The oldest number of the company, used when a message row predates number tracking.
async fn oldest_connection_id_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    community: CommunityId,
) -> Result<Option<Uuid>> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM whatsapp_connections WHERE community_id = $1 \
         ORDER BY created_at, id LIMIT 1",
    )
    .bind(community.as_uuid())
    .fetch_optional(&mut **tx)
    .await?)
}

/// Company level outreach settings.
#[derive(Clone, Debug)]
pub struct WhatsappSettings {
    /// Daily cap on NEW chats. One cap for the whole company, spread over its numbers.
    pub daily_new_chat_cap: i32,
    /// Private Outreach channel, once created.
    pub outreach_channel_id: Option<Uuid>,
    /// The owner has paused all sending. Per number pauses live on the connection rows, and the
    /// company only counts as paused when this is set or no number can send.
    pub send_paused: bool,
    /// Plain reason for the company wide pause.
    pub pause_reason: Option<String>,
    /// Whether an owner or admin has manually paused sending.
    pub owner_paused: bool,
    /// Public key of the owner or admin who made the active manual pause.
    pub owner_paused_by: Option<Vec<u8>>,
    /// When the active manual pause was made.
    pub owner_paused_at: Option<DateTime<Utc>>,
    /// Visible issues: `[{code, message, at, connectionId?}]`.
    pub issues: Value,
    /// Last template sync.
    pub templates_synced_at: Option<DateTime<Utc>>,
}

/// A stored connection (one WhatsApp number). Secrets are still sealed.
#[derive(Clone)]
pub struct WhatsappConnection {
    /// Connection id used in the webhook URL.
    pub id: Uuid,
    /// Meta phone number id.
    pub phone_number_id: String,
    /// WhatsApp business account id.
    pub waba_id: String,
    /// Display number.
    pub display_phone_number: Option<String>,
    /// Verified business name.
    pub verified_name: Option<String>,
    /// Meta quality rating.
    pub quality_rating: String,
    /// Meta phone status.
    pub phone_status: Option<String>,
    /// Identifier of the KEK that sealed the secrets.
    pub kek_id: String,
    /// Sealed access token.
    pub sealed_token: Vec<u8>,
    /// Nonce of the sealed access token.
    pub token_nonce: Vec<u8>,
    /// Sealed app secret.
    pub sealed_app_secret: Vec<u8>,
    /// Nonce of the sealed app secret.
    pub app_secret_nonce: Vec<u8>,
    /// SHA-256 of the webhook verify token.
    pub verify_token_hash: Vec<u8>,
    /// Who connected the number.
    pub created_by: Vec<u8>,
    /// When the number was connected.
    pub created_at: DateTime<Utc>,
    /// An owner or admin paused this number.
    pub owner_paused: bool,
    /// Who paused this number.
    pub owner_paused_by: Option<Vec<u8>>,
    /// When this number was paused by an owner or admin.
    pub owner_paused_at: Option<DateTime<Utc>>,
    /// Meta's RED quality rating stopped this number.
    pub quality_paused: bool,
    /// An account level Meta refusal stopped this number.
    pub meta_paused: bool,
    /// Plain reason for the Meta pause.
    pub meta_pause_reason: Option<String>,
    /// When the Meta pause was recorded.
    pub meta_paused_at: Option<DateTime<Utc>>,
    /// The number's access token was refused, which stopped this number.
    pub token_paused: bool,
    /// Meta account failure that caused the automatic pause of this number, if any.
    pub account_health_code: Option<String>,
    /// Meta's stored error text for the automatic account pause.
    pub account_health_text: Option<String>,
    /// When the automatic account pause was recorded.
    pub account_health_at: Option<DateTime<Utc>>,
    /// When an owner or admin last asked the relay to retry this number's account queue.
    pub account_health_resume_requested_at: Option<DateTime<Utc>>,
    /// Meta's account health says sending is blocked by a payment problem. Set and cleared only
    /// by the health check, and clears by itself when Meta reports the account available.
    pub health_payment: bool,
    /// Meta's account health says sending is blocked for another reason.
    pub health_meta: bool,
    /// Meta's description of the health block.
    pub health_detail: Option<String>,
    /// This number's own cap on NEW chats per day (0 to 1000).
    pub daily_new_chat_cap: i32,
}

/// Meta error codes that mean the account has a payment problem.
pub const PAYMENT_ERROR_CODES: [&str; 2] = ["141006", "131042"];

/// Fixed text shown while a number waits for a payment method.
pub const PAYMENT_PAUSE_REASON: &str =
    "Meta needs a payment method on this WhatsApp account. Add a card in Meta, then sending resumes.";

/// Fixed text shown while a number waits for a new access token.
pub const TOKEN_PAUSE_REASON: &str =
    "The WhatsApp access token expired or was revoked. Reconnect the number.";

impl WhatsappConnection {
    /// Whether any source stops this number. The company wide owner pause is separate.
    pub fn is_paused(&self) -> bool {
        self.owner_paused
            || self.quality_paused
            || self.meta_paused
            || self.token_paused
            || self.health_payment
            || self.health_meta
    }

    /// Whether this number can send, ignoring the company wide owner pause.
    pub fn can_send(&self) -> bool {
        !self.is_paused()
    }

    /// A refused send for a payment problem (131042) holds the number.
    fn send_payment_pause(&self) -> bool {
        self.meta_paused && self.account_health_code.as_deref() == Some("131042")
    }

    /// The single source shown for this number: `owner`, `token`, `payment`, `meta` or
    /// `quality`, in that order. `None` while the number is sending.
    pub fn pause_kind(&self) -> Option<&'static str> {
        if self.owner_paused {
            Some("owner")
        } else if self.token_paused {
            Some("token")
        } else if self.health_payment || self.send_payment_pause() {
            Some("payment")
        } else if self.meta_paused || self.health_meta {
            Some("meta")
        } else if self.quality_paused {
            Some("quality")
        } else {
            None
        }
    }

    /// Plain text for [`Self::pause_kind`].
    pub fn pause_detail(&self) -> Option<String> {
        match self.pause_kind()? {
            "owner" => Some(OWNER_PAUSE_REASON.to_string()),
            "token" => Some(TOKEN_PAUSE_REASON.to_string()),
            "payment" => Some(
                if self.health_payment {
                    self.health_detail.clone()
                } else {
                    self.meta_pause_reason.clone()
                }
                .unwrap_or_else(|| PAYMENT_PAUSE_REASON.to_string()),
            ),
            "meta" => Some(
                if self.meta_paused {
                    self.meta_pause_reason.clone()
                } else {
                    self.health_detail.clone()
                }
                .unwrap_or_else(|| "Meta stopped sending from this number.".to_string()),
            ),
            _ => Some(QUALITY_PAUSE_REASON.to_string()),
        }
    }
}

impl std::fmt::Debug for WhatsappConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WhatsappConnection")
            .field("id", &self.id)
            .field("phone_number_id", &self.phone_number_id)
            .field("secrets", &"[REDACTED]")
            .finish()
    }
}

/// Input for a new connection.
pub struct NewWhatsappConnection {
    /// Connection id used in the webhook URL.
    pub id: Uuid,
    /// Meta phone number id.
    pub phone_number_id: String,
    /// WhatsApp business account id.
    pub waba_id: String,
    /// Display number.
    pub display_phone_number: Option<String>,
    /// Verified business name.
    pub verified_name: Option<String>,
    /// Meta quality rating.
    pub quality_rating: String,
    /// Meta phone status.
    pub phone_status: Option<String>,
    /// Identifier of the sealing KEK.
    pub kek_id: String,
    /// Sealed access token.
    pub sealed_token: Vec<u8>,
    /// Nonce of the sealed access token.
    pub token_nonce: Vec<u8>,
    /// Sealed app secret.
    pub sealed_app_secret: Vec<u8>,
    /// Nonce of the sealed app secret.
    pub app_secret_nonce: Vec<u8>,
    /// SHA-256 of the verify token.
    pub verify_token_hash: Vec<u8>,
    /// Who connected the number.
    pub created_by: Vec<u8>,
}

/// One template message that has not reached Meta yet.
#[derive(Clone, Debug)]
pub struct WhatsappUnsentTemplateMessage {
    /// Message id.
    pub id: Uuid,
    /// Template name.
    pub template_name: String,
    /// Template language.
    pub template_language: String,
    /// Template parameters.
    pub params: Value,
    /// Text as stored when the message was prepared.
    pub body: String,
}

/// An approved template.
#[derive(Clone, Debug)]
pub struct WhatsappTemplate {
    /// Template name.
    pub name: String,
    /// Language code.
    pub language: String,
    /// Meta category.
    pub category: String,
    /// Meta status.
    pub status: String,
    /// Body text with `{{n}}` slots.
    pub body: String,
    /// Highest slot number.
    pub slots: i32,
    /// Buttons: `[{type, text}]`.
    pub buttons: Value,
    /// Colony display title. Agents and the UI use it; `name` stays the send key.
    pub title: String,
    /// The title was set by an owner or admin and sync no longer rewrites it.
    pub title_custom: bool,
    /// A better title proposed by an agent, waiting for an owner or admin.
    pub proposed_title: Option<String>,
    /// WhatsApp accounts that list this template. Filled when templates are read, and ignored
    /// when they are written (a sync names its one account).
    pub waba_ids: Vec<String>,
}

/// What a contact's outbound rows say about the conversation, for the contact status.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutreachFlags {
    /// A row is `held`: its batch still waits for an owner or admin.
    pub awaiting_approval: bool,
    /// A row is approved but not sent yet (`ready`, `queued` or `sending`).
    pub queued: bool,
    /// A row reached Meta: `sent`, `delivered` or `read`.
    pub sent: bool,
}

/// What the Outreach desk reads about one contact beyond the contact row: the owner's label,
/// a stage set by hand, and facts folded from its messages.
#[derive(Clone, Debug, Default)]
pub struct DeskFacts {
    /// Owner's name for the contact, if set.
    pub label: Option<String>,
    /// Stage a person set by hand.
    pub manual_stage: Option<String>,
    /// Who set it.
    pub manual_stage_by: Option<Vec<u8>>,
    /// When they set it.
    pub manual_stage_at: Option<DateTime<Utc>>,
    /// When the latest outbound message reached Meta (`sent`, `delivered` or `read`).
    pub last_contacted_at: Option<DateTime<Utc>>,
    /// When an approved outbound row last entered the send queue.
    pub queued_at: Option<DateTime<Utc>>,
    /// The batch note or queue where the approved unsent row came from.
    pub queued_from: Option<String>,
    /// When the customer last tapped the template's first quick-reply button.
    pub wants_call_at: Option<DateTime<Utc>>,
    /// When the latest outbound send outcome happened.
    pub last_outcome_at: Option<DateTime<Utc>>,
    /// State of the latest outbound send outcome (`sent`, `delivered`, `read` or `failed`).
    pub last_outcome_state: Option<String>,
    /// Meta error code of that outcome when it failed.
    pub last_outcome_code: Option<String>,
    /// Where the work prepared for the call is, if a person attached it.
    pub call_brief_link: Option<String>,
    /// What the person who calls needs to know, if written.
    pub call_brief_note: Option<String>,
    /// The person who will phone the business, if assigned.
    pub call_assignee: Option<Vec<u8>>,
    /// Who last changed the call brief.
    pub call_brief_by: Option<Vec<u8>>,
    /// When they changed it.
    pub call_brief_at: Option<DateTime<Utc>>,
    /// Where the contact stands in the design pipeline.
    pub design: super::whatsapp_design::DesignRun,
}

/// A change to a contact's call brief. Each of `link`, `note` and `assignee` is
/// `Some(Some(value))` to set it, `Some(None)` to clear it and `None` to leave it alone.
#[derive(Clone, Copy, Debug)]
pub struct CallBriefChange<'a> {
    /// Where the prepared work is.
    pub link: Option<Option<&'a str>>,
    /// What the person who calls needs to know.
    pub note: Option<Option<&'a str>>,
    /// The person who will make the call.
    pub assignee: Option<Option<&'a [u8]>>,
    /// Who makes this change.
    pub by: &'a [u8],
    /// When they make it.
    pub at: DateTime<Utc>,
}

/// A person who can be given a call to close.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallCloser {
    /// Hex pubkey.
    pub pubkey: String,
    /// `owner`, `admin` or `member`.
    pub role: String,
    /// Profile name, when one is set.
    pub display_name: Option<String>,
}

/// A WhatsApp contact (one per wa_id and company).
#[derive(Clone, Debug)]
pub struct WhatsappContact {
    /// Digits only, E.164 without the plus.
    pub wa_id: String,
    /// Name from the WhatsApp profile.
    pub display_name: String,
    /// Matching lead id.
    pub lead_id: Option<String>,
    /// Agent that owns the contact.
    pub owner_pubkey: Option<Vec<u8>>,
    /// Root event of the contact's single thread.
    pub thread_root_event_id: Option<Vec<u8>>,
    /// Last inbound message time.
    pub last_inbound_at: Option<DateTime<Utc>>,
    /// Last outbound message time.
    pub last_outbound_at: Option<DateTime<Utc>>,
    /// Outbound messages sent since the last inbound one.
    pub outbound_since_inbound: i32,
    /// When the contact opted out.
    pub opted_out_at: Option<DateTime<Utc>>,
    /// Why the contact opted out.
    pub opt_out_reason: Option<String>,
    /// When the contact was paused.
    pub paused_at: Option<DateTime<Utc>>,
    /// Why the contact was paused.
    pub pause_reason: Option<String>,
    /// When a documented recipient-level failure may return to the ordinary queue.
    pub retry_after: Option<DateTime<Utc>>,
    /// When the contact was first seen.
    pub created_at: DateTime<Utc>,
    /// The number this contact talks to: set when its first message is claimed and moved to the
    /// receiving number on every inbound message.
    pub connection_id: Option<Uuid>,
}

impl WhatsappContact {
    /// The time the contact list sorts by: the latest of the last inbound message, the last
    /// outbound message and the creation time. It mirrors the `GREATEST(...)` the list query
    /// orders by, which ignores missing times.
    pub fn activity_at(&self) -> DateTime<Utc> {
        [self.last_inbound_at, self.last_outbound_at]
            .into_iter()
            .flatten()
            .fold(self.created_at, |latest, at| latest.max(at))
    }

    /// The paging position of this contact in the contact list.
    pub fn cursor(&self) -> WhatsappContactCursor {
        WhatsappContactCursor {
            at: self.activity_at(),
            wa_id: self.wa_id.clone(),
        }
    }
}

/// A position in the contact list ordered by `(activity time, wa_id)` descending. A page
/// starting at a cursor holds the contacts strictly after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhatsappContactCursor {
    /// Activity time of the last contact of the previous page.
    pub at: DateTime<Utc>,
    /// Number of the last contact of the previous page; breaks ties between equal times.
    pub wa_id: String,
}

/// One active or historical contact-safety decision. `identity_kind` is deliberately broader
/// than WhatsApp numbers so email and domain safety can join the same ledger later.
#[derive(Clone, Debug)]
pub struct WhatsappSuppression {
    /// Stable row id.
    pub id: Uuid,
    /// `phone`, `email` or `domain`.
    pub identity_kind: String,
    /// Canonical identity value.
    pub identity_value: String,
    /// `opt_out` or `never_contact`.
    pub scope: String,
    /// Human-readable decision reason.
    pub reason: String,
    /// Deterministic phrase rule when an inbound phrase created the row.
    pub matched_rule: Option<String>,
    /// Inbound detection or owner action.
    pub source: String,
    /// When the decision was recorded.
    pub created_at: DateTime<Utc>,
    /// When an owner or admin undid it, if ever.
    pub undone_at: Option<DateTime<Utc>>,
}

/// A durable hold on every current and future contact attached to one business. The source
/// reply stays visible so an owner can understand why the business was stopped.
#[derive(Clone, Debug)]
pub struct WhatsappBusinessStop {
    /// Business or prospect identity shared by its WhatsApp contacts.
    pub business_id: String,
    /// Number that sent the inbound reply which created the hold.
    pub source_wa_id: String,
    /// Plain reason for the stop.
    pub reason: String,
    /// Deterministic phrase rule when the source reply was an opt-out.
    pub matched_rule: Option<String>,
    /// When the hold was recorded.
    pub created_at: DateTime<Utc>,
}

/// The durable reason that created a whole-business stop.
///
/// The database schema intentionally retains the plain reason for existing installations and
/// owner-visible history. `InboundReply` classifies historical rows only; new writes use
/// `ContactOptOut`. Reads fail closed for an unrecognized persisted reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WhatsappBusinessStopCause {
    /// A customer replied without opting out. Retained to classify legacy rows, which are inert
    /// unless a linked contact has an active opt-out.
    InboundReply,
    /// The inbound message was an opt-out. Nothing may bypass this stop.
    ContactOptOut,
}

impl WhatsappBusinessStopCause {
    /// Stable stored representation retained for legacy rows and owner-visible records.
    pub const fn reason(self) -> &'static str {
        match self {
            Self::InboundReply => "inbound reply received",
            Self::ContactOptOut => "contact opted out",
        }
    }

    /// Classify a persisted legacy reason. Unknown values remain a strict business stop.
    pub fn from_reason(reason: &str) -> Option<Self> {
        match reason {
            "inbound reply received" => Some(Self::InboundReply),
            "contact opted out" => Some(Self::ContactOptOut),
            _ => None,
        }
    }
}

/// The first active safety fence that prevents a WhatsApp recipient from receiving outreach.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WhatsappSendSafety {
    /// `opt_out`, `never_contact` or `business_stop`.
    pub scope: String,
    /// Plain reason shown to the caller and stored on skipped rows.
    pub reason: String,
    /// Matching phrase rule when the fence came from a deterministic opt-out rule.
    pub matched_rule: Option<String>,
    /// Business id for a whole-business stop.
    pub business_id: Option<String>,
}

/// Result of durably applying an inbound reply's safety effect.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InboundSafetyOutcome {
    /// The inbound event made this phone's opt-out record active for the first time.
    pub opted_out_now: bool,
    /// An inbound opt-out inserted or upgraded this linked business's durable stop row.
    pub business_stopped_now: bool,
}

/// The result of an owner-confirmed replacement for an unknown provider outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnknownSendReplacement {
    /// This action created the only permitted replacement row.
    Created(Uuid),
    /// A previous owner action already created a replacement row.
    Existing(Uuid),
}

/// Result of recording a definitive account-level Graph refusal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AccountFailureOutcome {
    /// The leased message was changed from `sending` to `failed`.
    pub failed: bool,
    /// This refusal changed the connection from healthy to unhealthy, or changed its code.
    pub became_unhealthy: bool,
}

/// The leased outbound row and Meta details that caused an account-wide sender pause.
#[derive(Clone, Debug)]
pub struct WhatsappAccountFailure<'a> {
    /// Leased message that Graph definitely refused.
    pub message_id: Uuid,
    /// Lease token held by the sender that called Graph.
    pub lease_token: Uuid,
    /// Meta error code.
    pub error_code: &'a str,
    /// Meta error message.
    pub error_text: &'a str,
    /// Plain account-level pause reason stored with the queue fence.
    pub pause_reason: &'a str,
    /// Time the account health incident was observed.
    pub at: DateTime<Utc>,
}

/// Result of applying one Meta delivery callback.
#[derive(Clone, Debug)]
pub struct WhatsappStatusUpdate {
    /// The outbound message Meta named, after its durable state transition.
    pub message: Option<WhatsappMessage>,
    /// The callback made the connection newly unhealthy.
    pub became_unhealthy: bool,
}

/// A delivery callback and, when applicable, the account-health pause it causes.
#[derive(Clone, Debug)]
pub struct WhatsappStatusHealthUpdate<'a> {
    /// Meta WhatsApp message identifier from the callback.
    pub wamid: &'a str,
    /// Delivery state supplied by Meta.
    pub state: &'a str,
    /// Meta error code, when supplied.
    pub error_code: Option<&'a str>,
    /// Meta error text, when supplied.
    pub error_text: Option<&'a str>,
    /// Plain account-level pause reason for an account-wide failed callback.
    pub account_pause_reason: Option<&'a str>,
    /// Time the callback was handled.
    pub at: DateTime<Utc>,
}

/// One inbound or outbound message.
#[derive(Clone, Debug)]
pub struct WhatsappMessage {
    /// Message id.
    pub id: Uuid,
    /// Contact.
    pub wa_id: String,
    /// `in` or `out`.
    pub direction: String,
    /// `text`, `template`, `media`, `button` or `other`.
    pub kind: String,
    /// Text (rendered text for templates).
    pub body: String,
    /// Template name.
    pub template_name: Option<String>,
    /// Template language.
    pub template_language: Option<String>,
    /// Template parameters.
    pub params: Value,
    /// Delivery state.
    pub state: String,
    /// Why a row was skipped.
    pub skip_reason: Option<String>,
    /// WhatsApp message id.
    pub wamid: Option<String>,
    /// Meta error code.
    pub error_code: Option<String>,
    /// Meta error text.
    pub error_text: Option<String>,
    /// Colony message event.
    pub event_id: Option<Vec<u8>>,
    /// Batch id.
    pub batch_id: Option<Uuid>,
    /// Row index within the batch.
    pub batch_idx: Option<i32>,
    /// Counts to the daily cap.
    pub new_chat: bool,
    /// The owner's `send_now` marker or a delayed per-contact retry deadline. A `ready` row
    /// with this marker was released by Send now and skips the send window and pacing gap; a
    /// delayed retry remains `failed` until its deadline releases it and clears this field.
    pub send_after: Option<DateTime<Utc>>,
    /// Who asked for the send.
    pub sender_pubkey: Option<Vec<u8>>,
    /// Attempt time.
    pub sent_at: Option<DateTime<Utc>>,
    /// Creation time.
    pub created_at: DateTime<Utc>,
}

/// Input for an outbound message (a single send or one batch row).
#[derive(Clone, Debug)]
pub struct NewOutboundMessage {
    /// Message id.
    pub id: Uuid,
    /// Contact.
    pub wa_id: String,
    /// `text` or `template`.
    pub kind: String,
    /// Text or rendered template text.
    pub body: String,
    /// Template name.
    pub template_name: Option<String>,
    /// Template language.
    pub template_language: Option<String>,
    /// Template parameters.
    pub params: Value,
    /// Initial state: `held`, `queued`.
    pub state: String,
    /// `req:<requestId>` or `batch:<batchId>:<idx>`.
    pub idempotency_key: String,
    /// Batch id.
    pub batch_id: Option<Uuid>,
    /// Row index within the batch.
    pub batch_idx: Option<i32>,
    /// Counts to the daily cap.
    pub new_chat: bool,
    /// Who asked for the send.
    pub sender_pubkey: Vec<u8>,
}

/// A batch header.
#[derive(Clone, Debug)]
pub struct WhatsappBatch {
    /// Batch id.
    pub id: Uuid,
    /// Author.
    pub created_by: Vec<u8>,
    /// Template name.
    pub template_name: String,
    /// Template language.
    pub language: String,
    /// `pending`, `approved`, `rejected` or `completed`.
    pub status: String,
    /// Note for the approver.
    pub note: String,
    /// Material links.
    pub material_links: Value,
    /// Who decided.
    pub decided_by: Option<Vec<u8>>,
    /// When it was decided.
    pub decided_at: Option<DateTime<Utc>>,
    /// Creation time.
    pub created_at: DateTime<Utc>,
}

/// Result of an owner decision on a batch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BatchDecisionOutcome {
    /// No such batch in this company.
    NotFound,
    /// The batch was already decided.
    NotPending,
    /// An edit or drop named a row that does not exist.
    UnknownRow(i32),
    /// Approved with this many rows ready.
    Approved(i64),
    /// Rejected.
    Rejected,
}

/// Result of an owner `send_now` decision on an approved batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendNowOutcome {
    /// No such batch in this company.
    NotFound,
    /// The batch is not approved (pending, rejected or completed).
    NotApproved,
    /// The batch has more rows than a test may have; carries its row count.
    TooManyRows(i64),
    /// No row is waiting to be sent (all sent, dropped or failed already).
    NothingWaiting,
    /// This many waiting rows now skip the send window and the pacing gap.
    Flagged(i64),
}

/// Result of an owner decision on one agent draft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftDecisionOutcome {
    /// No such outbound message in this company.
    NotFound,
    /// The message is not a pending draft (already decided or never one).
    NotDraft,
    /// Approved: queued for the sender.
    Approved,
    /// Rejected: it will never be sent.
    Rejected,
}

/// One edit to a held row, with the relay-rendered body.
#[derive(Clone, Debug)]
pub struct RowEdit {
    /// Row index.
    pub idx: i32,
    /// New parameters.
    pub params: Value,
    /// Re-rendered text.
    pub body: String,
}

/// An inbound media message: what the webhook said and where the download stands.
#[derive(Clone, Debug, PartialEq)]
pub struct WhatsappMedia {
    /// Message row id.
    pub message_id: Uuid,
    /// Contact.
    pub wa_id: String,
    /// What the webhook said (`type`, `mediaId`, `mime`, `caption`, ...).
    pub media: Value,
    /// `pending`, `stored`, `failed`, `gone`, or `None` when there is nothing to download.
    pub state: Option<String>,
    /// The stored blob: `{sha256, ext, mime, size, opaque}`.
    pub stored: Option<Value>,
    /// Failed download attempts.
    pub attempts: i32,
    /// Next download attempt.
    pub retry_at: Option<DateTime<Utc>>,
    /// Why the download stopped, in a short code.
    pub error: Option<String>,
    /// The Colony message event already carries the media link.
    pub linked: bool,
    /// Colony message event, once posted.
    pub event_id: Option<Vec<u8>>,
    /// When the customer sent it.
    pub created_at: DateTime<Utc>,
}

/// `SELECT` of the media columns plus a fixed tail, as one string literal (sqlx takes only
/// static SQL; there is no dynamic text here).
macro_rules! media_select {
    ($tail:literal) => {
        concat!(
            "SELECT id, wa_id, media, media_state, media_stored, media_attempts, \
             media_retry_at, media_error, media_linked, event_id, created_at \
             FROM whatsapp_messages ",
            $tail
        )
    };
}

fn row_to_media(row: &PgRow) -> Result<WhatsappMedia> {
    Ok(WhatsappMedia {
        message_id: row.try_get("id")?,
        wa_id: row.try_get("wa_id")?,
        media: row
            .try_get::<Option<Value>, _>("media")?
            .unwrap_or(Value::Null),
        state: row.try_get("media_state")?,
        stored: row.try_get("media_stored")?,
        attempts: row.try_get("media_attempts")?,
        retry_at: row.try_get("media_retry_at")?,
        error: row.try_get("media_error")?,
        linked: row.try_get("media_linked")?,
        event_id: row.try_get("event_id")?,
        created_at: row.try_get("created_at")?,
    })
}

fn row_to_message(row: &PgRow) -> Result<WhatsappMessage> {
    Ok(WhatsappMessage {
        id: row.try_get("id")?,
        wa_id: row.try_get("wa_id")?,
        direction: row.try_get("direction")?,
        kind: row.try_get("kind")?,
        body: row.try_get("body")?,
        template_name: row.try_get("template_name")?,
        template_language: row.try_get("template_language")?,
        params: row.try_get("params")?,
        state: row.try_get("state")?,
        skip_reason: row.try_get("skip_reason")?,
        wamid: row.try_get("wamid")?,
        error_code: row.try_get("error_code")?,
        error_text: row.try_get("error_text")?,
        event_id: row.try_get("event_id")?,
        batch_id: row.try_get("batch_id")?,
        batch_idx: row.try_get("batch_idx")?,
        new_chat: row.try_get("new_chat")?,
        send_after: row.try_get("send_after")?,
        sender_pubkey: row.try_get("sender_pubkey")?,
        sent_at: row.try_get("sent_at")?,
        created_at: row.try_get("created_at")?,
    })
}

fn row_to_contact(row: &PgRow) -> Result<WhatsappContact> {
    Ok(WhatsappContact {
        wa_id: row.try_get("wa_id")?,
        display_name: row.try_get("display_name")?,
        lead_id: row.try_get("lead_id")?,
        owner_pubkey: row.try_get("owner_pubkey")?,
        thread_root_event_id: row.try_get("thread_root_event_id")?,
        last_inbound_at: row.try_get("last_inbound_at")?,
        last_outbound_at: row.try_get("last_outbound_at")?,
        outbound_since_inbound: row.try_get("outbound_since_inbound")?,
        opted_out_at: row.try_get("opted_out_at")?,
        opt_out_reason: row.try_get("opt_out_reason")?,
        paused_at: row.try_get("paused_at")?,
        pause_reason: row.try_get("pause_reason")?,
        retry_after: row.try_get("retry_after")?,
        created_at: row.try_get("created_at")?,
        connection_id: row.try_get("connection_id")?,
    })
}

fn row_to_suppression(row: &PgRow) -> Result<WhatsappSuppression> {
    Ok(WhatsappSuppression {
        id: row.try_get("id")?,
        identity_kind: row.try_get("identity_kind")?,
        identity_value: row.try_get("identity_value")?,
        scope: row.try_get("scope")?,
        reason: row.try_get("reason")?,
        matched_rule: row.try_get("matched_rule")?,
        source: row.try_get("source")?,
        created_at: row.try_get("created_at")?,
        undone_at: row.try_get("undone_at")?,
    })
}

fn row_to_business_stop(row: &PgRow) -> Result<WhatsappBusinessStop> {
    Ok(WhatsappBusinessStop {
        business_id: row.try_get("business_id")?,
        source_wa_id: row.try_get("source_wa_id")?,
        reason: row.try_get("reason")?,
        matched_rule: row.try_get("matched_rule")?,
        created_at: row.try_get("created_at")?,
    })
}

fn row_to_batch(row: &PgRow) -> Result<WhatsappBatch> {
    Ok(WhatsappBatch {
        id: row.try_get("id")?,
        created_by: row.try_get("created_by")?,
        template_name: row.try_get("template_name")?,
        language: row.try_get("language")?,
        status: row.try_get("status")?,
        note: row.try_get("note")?,
        material_links: row.try_get("material_links")?,
        decided_by: row.try_get("decided_by")?,
        decided_at: row.try_get("decided_at")?,
        created_at: row.try_get("created_at")?,
    })
}

fn row_to_template(row: &PgRow) -> Result<WhatsappTemplate> {
    Ok(WhatsappTemplate {
        name: row.try_get("name")?,
        language: row.try_get("language")?,
        category: row.try_get("category")?,
        status: row.try_get("status")?,
        body: row.try_get("body")?,
        slots: row.try_get("slots")?,
        buttons: row.try_get("buttons")?,
        title: row.try_get("title")?,
        title_custom: row.try_get("title_custom")?,
        proposed_title: row.try_get("proposed_title")?,
        waba_ids: row.try_get("waba_ids")?,
    })
}

fn row_to_connection(row: &PgRow) -> Result<WhatsappConnection> {
    Ok(WhatsappConnection {
        id: row.try_get("id")?,
        phone_number_id: row.try_get("phone_number_id")?,
        waba_id: row.try_get("waba_id")?,
        display_phone_number: row.try_get("display_phone_number")?,
        verified_name: row.try_get("verified_name")?,
        quality_rating: row.try_get("quality_rating")?,
        phone_status: row.try_get("phone_status")?,
        kek_id: row.try_get("kek_id")?,
        sealed_token: row.try_get("sealed_token")?,
        token_nonce: row.try_get("token_nonce")?,
        sealed_app_secret: row.try_get("sealed_app_secret")?,
        app_secret_nonce: row.try_get("app_secret_nonce")?,
        verify_token_hash: row.try_get("verify_token_hash")?,
        created_by: row.try_get("created_by")?,
        created_at: row.try_get("created_at")?,
        owner_paused: row.try_get("owner_paused")?,
        owner_paused_by: row.try_get("owner_paused_by")?,
        owner_paused_at: row.try_get("owner_paused_at")?,
        quality_paused: row.try_get("quality_paused")?,
        meta_paused: row.try_get("meta_paused")?,
        meta_pause_reason: row.try_get("meta_pause_reason")?,
        meta_paused_at: row.try_get("meta_paused_at")?,
        token_paused: row.try_get("token_paused")?,
        account_health_code: row.try_get("account_health_code")?,
        account_health_text: row.try_get("account_health_text")?,
        account_health_at: row.try_get("account_health_at")?,
        account_health_resume_requested_at: row.try_get("account_health_resume_requested_at")?,
        health_payment: row.try_get("health_payment")?,
        health_meta: row.try_get("health_meta")?,
        health_detail: row.try_get("health_detail")?,
        daily_new_chat_cap: row.try_get("daily_new_chat_cap")?,
    })
}

impl Db {
    // ── agent ownership ────────────────────────────────────────────────────────

    /// True when `agent` is an active agent whose recorded owner (`users.agent_owner_pubkey`,
    /// written from the verified NIP-OA auth tag) is currently an owner or admin of the
    /// company. Display names play no part; a demoted owner takes the agent's access with them.
    pub async fn whatsapp_agent_is_owned_by_admin(
        &self,
        community: CommunityId,
        agent: &[u8],
    ) -> Result<bool> {
        let owned = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS ( \
                 SELECT 1 FROM users u \
                 JOIN relay_members rm ON rm.community_id = u.community_id \
                  AND rm.pubkey = encode(u.agent_owner_pubkey, 'hex') \
                 WHERE u.community_id = $1 AND u.pubkey = $2 \
                   AND u.deactivated_at IS NULL \
                   AND rm.role IN ('owner', 'admin'))",
        )
        .bind(community.as_uuid())
        .bind(agent)
        .fetch_one(&self.pool)
        .await?;
        Ok(owned)
    }

    // ── settings ───────────────────────────────────────────────────────────────

    /// Read the company's settings, creating the default row on first use.
    pub async fn whatsapp_ensure_settings(
        &self,
        community: CommunityId,
    ) -> Result<WhatsappSettings> {
        sqlx::query(
            "INSERT INTO whatsapp_settings (community_id) VALUES ($1) \
             ON CONFLICT (community_id) DO NOTHING",
        )
        .bind(community.as_uuid())
        .execute(&self.pool)
        .await?;
        let row = sqlx::query(
            "SELECT daily_new_chat_cap, outreach_channel_id, send_paused, pause_reason, \
                    owner_paused, owner_paused_by, owner_paused_at, issues, templates_synced_at \
             FROM whatsapp_settings WHERE community_id = $1",
        )
        .bind(community.as_uuid())
        .fetch_one(&self.pool)
        .await?;
        Ok(WhatsappSettings {
            daily_new_chat_cap: row.try_get("daily_new_chat_cap")?,
            outreach_channel_id: row.try_get("outreach_channel_id")?,
            send_paused: row.try_get("send_paused")?,
            pause_reason: row.try_get("pause_reason")?,
            owner_paused: row.try_get("owner_paused")?,
            owner_paused_by: row.try_get("owner_paused_by")?,
            owner_paused_at: row.try_get("owner_paused_at")?,
            issues: row.try_get("issues")?,
            templates_synced_at: row.try_get("templates_synced_at")?,
        })
    }

    /// Change the daily cap on NEW chats of EVERY number of the company (the legacy company
    /// cap of older desktops and the CLI). The company's own setting follows. Takes effect on the
    /// next send decision.
    pub async fn whatsapp_set_daily_cap(&self, community: CommunityId, cap: i32) -> Result<()> {
        if !(0..=MAX_DAILY_NEW_CHAT_CAP).contains(&cap) {
            return Err(DbError::InvalidData(format!(
                "daily cap must be 0 through {MAX_DAILY_NEW_CHAT_CAP}"
            )));
        }
        self.whatsapp_ensure_settings(community).await?;
        let mut tx = begin(&self.pool).await?;
        sqlx::query(
            "UPDATE whatsapp_settings SET daily_new_chat_cap = $2, updated_at = now() \
             WHERE community_id = $1",
        )
        .bind(community.as_uuid())
        .bind(cap)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE whatsapp_connections SET daily_new_chat_cap = $2, updated_at = now() \
             WHERE community_id = $1",
        )
        .bind(community.as_uuid())
        .bind(cap)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Change the daily cap on NEW chats of ONE number. `false` when the company has no such
    /// number. The other numbers keep their own caps.
    pub async fn whatsapp_set_number_daily_cap(
        &self,
        community: CommunityId,
        connection_id: Uuid,
        cap: i32,
    ) -> Result<bool> {
        if !(0..=MAX_DAILY_NEW_CHAT_CAP).contains(&cap) {
            return Err(DbError::InvalidData(format!(
                "daily cap must be 0 through {MAX_DAILY_NEW_CHAT_CAP}"
            )));
        }
        let result = sqlx::query(
            "UPDATE whatsapp_connections SET daily_new_chat_cap = $3, updated_at = now() \
             WHERE community_id = $1 AND id = $2",
        )
        .bind(community.as_uuid())
        .bind(connection_id)
        .bind(cap)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Remember the Outreach channel.
    pub async fn whatsapp_set_outreach_channel(
        &self,
        community: CommunityId,
        channel_id: Uuid,
    ) -> Result<()> {
        self.whatsapp_ensure_settings(community).await?;
        sqlx::query(
            "UPDATE whatsapp_settings SET outreach_channel_id = $2, updated_at = now() \
             WHERE community_id = $1",
        )
        .bind(community.as_uuid())
        .bind(channel_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Set or clear the owner's company wide "pause all sending". Per number stops live on the
    /// connection rows and are not touched here.
    pub async fn whatsapp_set_owner_send_paused(
        &self,
        community: CommunityId,
        paused: bool,
        actor: &[u8],
        at: DateTime<Utc>,
    ) -> Result<()> {
        if actor.len() != 32 {
            return Err(DbError::InvalidData(
                "owner pause actor must be a 32-byte public key".to_string(),
            ));
        }
        self.whatsapp_ensure_settings(community).await?;
        sqlx::query(
            "UPDATE whatsapp_settings SET \
                 owner_paused = $2, \
                 owner_paused_by = CASE WHEN $2 THEN $3 ELSE NULL END, \
                 owner_paused_at = CASE WHEN $2 THEN $4 ELSE NULL END, \
                 send_paused = $2, \
                 pause_reason = CASE WHEN $2 THEN $5 ELSE NULL END, \
                 updated_at = now() \
             WHERE community_id = $1",
        )
        .bind(community.as_uuid())
        .bind(paused)
        .bind(actor)
        .bind(at)
        .bind(OWNER_PAUSE_REASON)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Set or clear the owner's pause of ONE number. The other numbers keep sending. `false`
    /// when the company has no such number.
    pub async fn whatsapp_set_number_owner_paused(
        &self,
        community: CommunityId,
        connection_id: Uuid,
        paused: bool,
        actor: &[u8],
        at: DateTime<Utc>,
    ) -> Result<bool> {
        if actor.len() != 32 {
            return Err(DbError::InvalidData(
                "owner pause actor must be a 32-byte public key".to_string(),
            ));
        }
        let result = sqlx::query(
            "UPDATE whatsapp_connections SET \
                 owner_paused = $3, \
                 owner_paused_by = CASE WHEN $3 THEN $4 ELSE NULL END, \
                 owner_paused_at = CASE WHEN $3 THEN $5 ELSE NULL END, \
                 updated_at = now() \
             WHERE community_id = $1 AND id = $2",
        )
        .bind(community.as_uuid())
        .bind(connection_id)
        .bind(paused)
        .bind(actor)
        .bind(at)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Set or clear the RED-quality pause of ONE number. It never touches another number's
    /// pause, so a GREEN reading of number B cannot lift number A's RED stop.
    pub async fn whatsapp_set_number_quality_paused(
        &self,
        community: CommunityId,
        connection_id: Uuid,
        paused: bool,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_connections SET quality_paused = $3, updated_at = now() \
             WHERE community_id = $1 AND id = $2",
        )
        .bind(community.as_uuid())
        .bind(connection_id)
        .bind(paused)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Set or clear the expired-token pause of ONE number.
    pub async fn whatsapp_set_number_token_paused(
        &self,
        community: CommunityId,
        connection_id: Uuid,
        paused: bool,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_connections SET token_paused = $3, updated_at = now() \
             WHERE community_id = $1 AND id = $2",
        )
        .bind(community.as_uuid())
        .bind(connection_id)
        .bind(paused)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Record what Meta's account health says about ONE number: a payment block, another
    /// block, or neither. Only the health columns change; a send refusal or an owner pause is
    /// never cleared here.
    pub async fn whatsapp_set_number_health(
        &self,
        community: CommunityId,
        connection_id: Uuid,
        payment: bool,
        other: bool,
        detail: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_connections SET health_payment = $3, health_meta = $4, \
                 health_detail = CASE WHEN $3 OR $4 THEN $5 ELSE NULL END, updated_at = now() \
             WHERE community_id = $1 AND id = $2",
        )
        .bind(community.as_uuid())
        .bind(connection_id)
        .bind(payment)
        .bind(other)
        .bind(detail.map(|text| text.chars().take(500).collect::<String>()))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Show a company issue to the owner. One entry per code; a repeat replaces the old entry.
    /// Issues of a number use [`Self::whatsapp_set_number_issue`].
    pub async fn whatsapp_set_issue(
        &self,
        community: CommunityId,
        code: &str,
        message: &str,
        at: DateTime<Utc>,
    ) -> Result<()> {
        self.set_issue_entry(community, None, code, message, at)
            .await
    }

    /// Show an issue of ONE number. One entry per (code, number): another number's entry with
    /// the same code is left alone.
    pub async fn whatsapp_set_number_issue(
        &self,
        community: CommunityId,
        connection_id: Uuid,
        code: &str,
        message: &str,
        at: DateTime<Utc>,
    ) -> Result<()> {
        self.set_issue_entry(community, Some(connection_id), code, message, at)
            .await
    }

    async fn set_issue_entry(
        &self,
        community: CommunityId,
        connection_id: Option<Uuid>,
        code: &str,
        message: &str,
        at: DateTime<Utc>,
    ) -> Result<()> {
        self.whatsapp_ensure_settings(community).await?;
        let mut entry = serde_json::json!({
            "code": code,
            "message": message.chars().take(500).collect::<String>(),
            "at": at.to_rfc3339(),
        });
        if let (Some(id), Some(object)) = (connection_id, entry.as_object_mut()) {
            object.insert("connectionId".to_string(), Value::from(id.to_string()));
        }
        sqlx::query(
            "UPDATE whatsapp_settings SET issues = \
                 COALESCE((SELECT jsonb_agg(i) FROM jsonb_array_elements(issues) AS i \
                           WHERE NOT (i->>'code' = $2 \
                                      AND (i->>'connectionId') IS NOT DISTINCT FROM $4)), \
                          '[]'::jsonb) || jsonb_build_array($3::jsonb), \
                 updated_at = now() \
             WHERE community_id = $1",
        )
        .bind(community.as_uuid())
        .bind(code)
        .bind(entry)
        .bind(connection_id.map(|id| id.to_string()))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Remove a resolved company issue.
    pub async fn whatsapp_clear_issue(&self, community: CommunityId, code: &str) -> Result<()> {
        self.clear_issue_entry(community, None, code).await
    }

    /// Remove a resolved issue of ONE number. Another number's entry with the same code stays.
    pub async fn whatsapp_clear_number_issue(
        &self,
        community: CommunityId,
        connection_id: Uuid,
        code: &str,
    ) -> Result<()> {
        self.clear_issue_entry(community, Some(connection_id), code)
            .await
    }

    async fn clear_issue_entry(
        &self,
        community: CommunityId,
        connection_id: Option<Uuid>,
        code: &str,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_settings SET issues = \
                 COALESCE((SELECT jsonb_agg(i) FROM jsonb_array_elements(issues) AS i \
                           WHERE NOT (i->>'code' = $2 \
                                      AND (i->>'connectionId') IS NOT DISTINCT FROM $3)), \
                          '[]'::jsonb), \
                 updated_at = now() \
             WHERE community_id = $1",
        )
        .bind(community.as_uuid())
        .bind(code)
        .bind(connection_id.map(|id| id.to_string()))
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    // ── connection ─────────────────────────────────────────────────────────────

    /// Store a new number. Returns `false` when the company already has this phone number.
    pub async fn whatsapp_insert_connection(
        &self,
        community: CommunityId,
        connection: &NewWhatsappConnection,
    ) -> Result<bool> {
        let result = sqlx::query(
            "INSERT INTO whatsapp_connections \
             (community_id, id, phone_number_id, waba_id, display_phone_number, verified_name, \
              quality_rating, phone_status, kek_id, sealed_token, token_nonce, \
              sealed_app_secret, app_secret_nonce, verify_token_hash, created_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15) \
             ON CONFLICT DO NOTHING",
        )
        .bind(community.as_uuid())
        .bind(connection.id)
        .bind(&connection.phone_number_id)
        .bind(&connection.waba_id)
        .bind(&connection.display_phone_number)
        .bind(&connection.verified_name)
        .bind(&connection.quality_rating)
        .bind(&connection.phone_status)
        .bind(&connection.kek_id)
        .bind(&connection.sealed_token)
        .bind(&connection.token_nonce)
        .bind(&connection.sealed_app_secret)
        .bind(&connection.app_secret_nonce)
        .bind(&connection.verify_token_hash)
        .bind(&connection.created_by)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// The company's oldest number, if any. Use it only where any number will do (an existence
    /// check); sending, status and webhooks name their number explicitly.
    pub async fn whatsapp_get_connection(
        &self,
        community: CommunityId,
    ) -> Result<Option<WhatsappConnection>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            connection_columns!(),
            " FROM whatsapp_connections WHERE community_id = $1 \
              ORDER BY created_at, id LIMIT 1"
        ))
        .bind(community.as_uuid())
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_connection).transpose()
    }

    /// Every number of the company, oldest first.
    pub async fn whatsapp_list_connections(
        &self,
        community: CommunityId,
    ) -> Result<Vec<WhatsappConnection>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            connection_columns!(),
            " FROM whatsapp_connections WHERE community_id = $1 ORDER BY created_at, id"
        ))
        .bind(community.as_uuid())
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_connection).collect()
    }

    /// The company's number when `connection_id` is its connection id.
    pub async fn whatsapp_get_connection_by_id(
        &self,
        community: CommunityId,
        connection_id: Uuid,
    ) -> Result<Option<WhatsappConnection>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            connection_columns!(),
            " FROM whatsapp_connections WHERE community_id = $1 AND id = $2"
        ))
        .bind(community.as_uuid())
        .bind(connection_id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_connection).transpose()
    }

    /// The company's number with this Meta phone number id, if it has been added.
    pub async fn whatsapp_get_connection_by_phone(
        &self,
        community: CommunityId,
        phone_number_id: &str,
    ) -> Result<Option<WhatsappConnection>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            connection_columns!(),
            " FROM whatsapp_connections WHERE community_id = $1 AND phone_number_id = $2"
        ))
        .bind(community.as_uuid())
        .bind(phone_number_id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_connection).transpose()
    }

    /// Delete ONE number and with it its sealed secrets. Contacts that talked to it lose their
    /// number (the next message picks one again); message history stays as it was. The number's
    /// own issues go with it. `false` when the company has no such number.
    pub async fn whatsapp_remove_connection(
        &self,
        community: CommunityId,
        connection_id: Uuid,
    ) -> Result<bool> {
        let mut tx = begin(&self.pool).await?;
        let deleted =
            sqlx::query("DELETE FROM whatsapp_connections WHERE community_id = $1 AND id = $2")
                .bind(community.as_uuid())
                .bind(connection_id)
                .execute(&mut *tx)
                .await?;
        if deleted.rows_affected() != 1 {
            return Ok(false);
        }
        sqlx::query(
            "UPDATE whatsapp_contacts SET connection_id = NULL, updated_at = now() \
             WHERE community_id = $1 AND connection_id = $2",
        )
        .bind(community.as_uuid())
        .bind(connection_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE whatsapp_settings SET issues = \
                 COALESCE((SELECT jsonb_agg(i) FROM jsonb_array_elements(issues) AS i \
                           WHERE (i->>'connectionId') IS DISTINCT FROM $2), '[]'::jsonb), \
                 updated_at = now() \
             WHERE community_id = $1",
        )
        .bind(community.as_uuid())
        .bind(connection_id.to_string())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Delete every number of the company (disconnect) and the numbers its contacts point at.
    /// Returns how many numbers were removed.
    pub async fn whatsapp_delete_connection(&self, community: CommunityId) -> Result<u64> {
        let mut tx = begin(&self.pool).await?;
        let deleted = sqlx::query("DELETE FROM whatsapp_connections WHERE community_id = $1")
            .bind(community.as_uuid())
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "UPDATE whatsapp_contacts SET connection_id = NULL, updated_at = now() \
             WHERE community_id = $1 AND connection_id IS NOT NULL",
        )
        .bind(community.as_uuid())
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE whatsapp_settings SET issues = \
                 COALESCE((SELECT jsonb_agg(i) FROM jsonb_array_elements(issues) AS i \
                           WHERE (i->>'connectionId') IS NULL), '[]'::jsonb), \
                 updated_at = now() \
             WHERE community_id = $1",
        )
        .bind(community.as_uuid())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(deleted.rows_affected())
    }

    /// Every connected company, for the sender loop.
    pub async fn whatsapp_list_connected_communities(&self) -> Result<Vec<CommunityId>> {
        let rows = sqlx::query(
            "SELECT DISTINCT community_id FROM whatsapp_connections ORDER BY community_id",
        )
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| Ok(CommunityId::from_uuid(row.try_get("community_id")?)))
            .collect()
    }

    /// Record what Meta says about ONE number.
    pub async fn whatsapp_update_phone_info(
        &self,
        community: CommunityId,
        connection_id: Uuid,
        display_phone_number: Option<&str>,
        verified_name: Option<&str>,
        quality_rating: &str,
        phone_status: Option<&str>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_connections SET display_phone_number = COALESCE($3, display_phone_number), \
                 verified_name = COALESCE($4, verified_name), quality_rating = $5, \
                 phone_status = COALESCE($6, phone_status), updated_at = now() \
             WHERE community_id = $1 AND id = $2",
        )
        .bind(community.as_uuid())
        .bind(connection_id)
        .bind(display_phone_number)
        .bind(verified_name)
        .bind(quality_rating)
        .bind(phone_status)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    // ── templates ──────────────────────────────────────────────────────────────

    /// Replace ONE WhatsApp account's synced template list in one transaction. Another
    /// account's templates are never touched, so numbers of different accounts do not wipe each
    /// other's templates.
    pub async fn whatsapp_replace_templates(
        &self,
        community: CommunityId,
        waba_id: &str,
        templates: &[WhatsappTemplate],
        synced_at: DateTime<Utc>,
    ) -> Result<()> {
        self.whatsapp_ensure_settings(community).await?;
        let mut tx = begin(&self.pool).await?;
        // Upsert so an owner's title survives every sync; only default titles follow the body.
        for template in templates {
            sqlx::query(
                "INSERT INTO whatsapp_templates \
                 (community_id, waba_id, name, language, category, status, body, slots, buttons, \
                  synced_at, title, title_custom) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, \
                         COALESCE((SELECT o.title FROM whatsapp_templates o \
                                   WHERE o.community_id = $1 AND o.name = $3 \
                                     AND o.language = $4 AND o.title_custom \
                                   ORDER BY o.synced_at DESC LIMIT 1), $11), \
                         EXISTS (SELECT 1 FROM whatsapp_templates o \
                                 WHERE o.community_id = $1 AND o.name = $3 \
                                   AND o.language = $4 AND o.title_custom)) \
                 ON CONFLICT (community_id, waba_id, name, language) DO UPDATE SET \
                     category = EXCLUDED.category, status = EXCLUDED.status, \
                     body = EXCLUDED.body, slots = EXCLUDED.slots, buttons = EXCLUDED.buttons, \
                     synced_at = EXCLUDED.synced_at, \
                     title = CASE WHEN whatsapp_templates.title_custom \
                                  THEN whatsapp_templates.title ELSE EXCLUDED.title END",
            )
            .bind(community.as_uuid())
            .bind(waba_id)
            .bind(&template.name)
            .bind(&template.language)
            .bind(&template.category)
            .bind(&template.status)
            .bind(&template.body)
            .bind(template.slots)
            .bind(&template.buttons)
            .bind(synced_at)
            .bind(&template.title)
            .execute(&mut *tx)
            .await?;
        }
        // Templates Meta no longer lists as approved are gone from this account's sync.
        sqlx::query(
            "DELETE FROM whatsapp_templates \
             WHERE community_id = $1 AND waba_id = $2 AND synced_at <> $3",
        )
        .bind(community.as_uuid())
        .bind(waba_id)
        .bind(synced_at)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE whatsapp_settings SET templates_synced_at = $2, updated_at = now() \
             WHERE community_id = $1",
        )
        .bind(community.as_uuid())
        .bind(synced_at)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }

    /// A page of template messages that have not reached Meta yet, in id order.
    ///
    /// Not reached Meta yet means held for approval, approved and waiting, a draft, or queued.
    pub async fn whatsapp_unsent_template_messages(
        &self,
        community: CommunityId,
        after: Option<Uuid>,
        limit: i64,
    ) -> Result<Vec<WhatsappUnsentTemplateMessage>> {
        let rows = sqlx::query(
            "SELECT id, template_name, template_language, params, body \
             FROM whatsapp_messages \
             WHERE community_id = $1 AND direction = 'out' AND kind = 'template' \
               AND state IN ('held', 'ready', 'draft', 'queued') \
               AND template_name IS NOT NULL AND template_language IS NOT NULL \
               AND ($2::uuid IS NULL OR id > $2) \
             ORDER BY id LIMIT $3",
        )
        .bind(community.as_uuid())
        .bind(after)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(WhatsappUnsentTemplateMessage {
                    id: row.try_get("id")?,
                    template_name: row.try_get("template_name")?,
                    template_language: row.try_get("template_language")?,
                    params: row.try_get("params")?,
                    body: row.try_get("body")?,
                })
            })
            .collect()
    }

    /// Store the current wording for template messages that have not reached Meta yet.
    ///
    /// A message that was claimed or sent meanwhile keeps its text. `updated_at` is left alone:
    /// it is when the message was queued. Returns how many messages changed.
    pub async fn whatsapp_set_unsent_template_text(
        &self,
        community: CommunityId,
        texts: &[(Uuid, String)],
    ) -> Result<u64> {
        if texts.is_empty() {
            return Ok(0);
        }
        let ids: Vec<Uuid> = texts.iter().map(|(id, _)| *id).collect();
        let bodies: Vec<String> = texts.iter().map(|(_, body)| body.clone()).collect();
        let result = sqlx::query(
            "UPDATE whatsapp_messages AS m SET body = fresh.body \
             FROM unnest($2::uuid[], $3::text[]) AS fresh(id, body) \
             WHERE m.community_id = $1 AND m.id = fresh.id AND m.direction = 'out' \
               AND m.kind = 'template' AND m.state IN ('held', 'ready', 'draft', 'queued')",
        )
        .bind(community.as_uuid())
        .bind(&ids)
        .bind(&bodies)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected())
    }

    /// Synced templates, one entry per (name, language) however many WhatsApp accounts list
    /// it, each with the accounts that do (`waba_ids`). Only accounts that still have a
    /// connected number count.
    pub async fn whatsapp_list_templates(
        &self,
        community: CommunityId,
    ) -> Result<Vec<WhatsappTemplate>> {
        let rows = sqlx::query(connected_template_select!("", ""))
            .bind(community.as_uuid())
            .fetch_all(&self.pool)
            .await?;
        rows.iter().map(row_to_template).collect()
    }

    /// One template.
    pub async fn whatsapp_get_template(
        &self,
        community: CommunityId,
        name: &str,
        language: &str,
    ) -> Result<Option<WhatsappTemplate>> {
        let row = sqlx::query(connected_template_select!(
            "AND t.name = $2 AND t.language = $3",
            ""
        ))
        .bind(community.as_uuid())
        .bind(name)
        .bind(language)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_template).transpose()
    }

    /// Find a template by its Meta name or, failing that, by its Colony title (case
    /// insensitive). Agents may use either; the Meta name stays the send key.
    pub async fn whatsapp_find_template(
        &self,
        community: CommunityId,
        key: &str,
        language: &str,
    ) -> Result<Option<WhatsappTemplate>> {
        if let Some(found) = self.whatsapp_get_template(community, key, language).await? {
            return Ok(Some(found));
        }
        let rows = sqlx::query(connected_template_select!(
            "AND t.language = $2 AND lower(t.title) = lower($3)",
            " LIMIT 2"
        ))
        .bind(community.as_uuid())
        .bind(language)
        .bind(key.trim())
        .fetch_all(&self.pool)
        .await?;
        // Two templates with the same title are ambiguous: the caller must use the Meta name.
        if rows.len() == 1 {
            rows.first().map(row_to_template).transpose()
        } else {
            Ok(None)
        }
    }

    /// The templates of ONE WhatsApp account with their own status, category, language and
    /// title. Owner titles are kept per (name, language) across accounts, so a rename shows the
    /// same on every number.
    pub async fn whatsapp_list_templates_for_waba(
        &self,
        community: CommunityId,
        waba_id: &str,
    ) -> Result<Vec<WhatsappTemplate>> {
        let rows = sqlx::query(
            "SELECT name, language, category, status, body, slots, buttons, title, title_custom, \
                    proposed_title, ARRAY[waba_id] AS waba_ids \
             FROM whatsapp_templates WHERE community_id = $1 AND waba_id = $2 \
             ORDER BY name, language",
        )
        .bind(community.as_uuid())
        .bind(waba_id)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_template).collect()
    }

    /// Every stored template row as `(waba_id, name, language, status)`, so a merged list can
    /// say per account what Meta says.
    pub async fn whatsapp_list_template_statuses(
        &self,
        community: CommunityId,
    ) -> Result<Vec<(String, String, String, String)>> {
        let rows = sqlx::query(
            "SELECT waba_id, name, language, status FROM whatsapp_templates \
             WHERE community_id = $1",
        )
        .bind(community.as_uuid())
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok((
                    row.try_get("waba_id")?,
                    row.try_get("name")?,
                    row.try_get("language")?,
                    row.try_get("status")?,
                ))
            })
            .collect()
    }

    /// Which WhatsApp accounts hold which template, as `(waba_id, name, language)`. The sender
    /// uses it to send a template only from a number whose account has it.
    pub async fn whatsapp_list_template_wabas(
        &self,
        community: CommunityId,
    ) -> Result<Vec<(String, String, String)>> {
        let rows = sqlx::query(
            "SELECT waba_id, name, language FROM whatsapp_templates WHERE community_id = $1",
        )
        .bind(community.as_uuid())
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok((
                    row.try_get("waba_id")?,
                    row.try_get("name")?,
                    row.try_get("language")?,
                ))
            })
            .collect()
    }

    /// Owner or admin renames a template. The new title survives later syncs.
    /// Returns `false` when the template does not exist.
    pub async fn whatsapp_set_template_title(
        &self,
        community: CommunityId,
        name: &str,
        language: &str,
        title: &str,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_templates SET title = $4, title_custom = true, \
                 proposed_title = NULL, proposed_by = NULL \
             WHERE community_id = $1 AND name = $2 AND language = $3",
        )
        .bind(community.as_uuid())
        .bind(name)
        .bind(language)
        .bind(title)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// An agent proposes a better title. It changes nothing until an owner or admin accepts.
    pub async fn whatsapp_propose_template_title(
        &self,
        community: CommunityId,
        name: &str,
        language: &str,
        title: &str,
        proposed_by: &[u8],
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_templates SET proposed_title = $4, proposed_by = $5 \
             WHERE community_id = $1 AND name = $2 AND language = $3",
        )
        .bind(community.as_uuid())
        .bind(name)
        .bind(language)
        .bind(title)
        .bind(proposed_by)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    // ── contacts ───────────────────────────────────────────────────────────────

    /// Create the contact if missing and return it.
    pub async fn whatsapp_ensure_contact(
        &self,
        community: CommunityId,
        wa_id: &str,
        display_name: Option<&str>,
    ) -> Result<WhatsappContact> {
        sqlx::query(
            "INSERT INTO whatsapp_contacts (community_id, wa_id, display_name) \
             VALUES ($1, $2, COALESCE($3, '')) \
             ON CONFLICT (community_id, wa_id) DO UPDATE SET \
                 display_name = CASE WHEN $3 IS NOT NULL AND $3 <> '' \
                                THEN $3 ELSE whatsapp_contacts.display_name END, \
                 updated_at = now()",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .bind(display_name.map(|n| n.chars().take(200).collect::<String>()))
        .execute(&self.pool)
        .await?;
        self.whatsapp_get_contact(community, wa_id)
            .await?
            .ok_or_else(|| DbError::NotFound("whatsapp contact".into()))
    }

    /// Outbound row flags for a set of contacts. Contacts with no outbound rows are absent.
    pub async fn whatsapp_outreach_flags(
        &self,
        community: CommunityId,
        wa_ids: &[String],
    ) -> Result<std::collections::HashMap<String, OutreachFlags>> {
        if wa_ids.is_empty() {
            return Ok(std::collections::HashMap::new());
        }
        let rows = sqlx::query(
            "SELECT wa_id, \
                    bool_or(state = 'held') AS awaiting_approval, \
                    bool_or(state IN ('ready', 'queued', 'sending')) AS queued, \
                    bool_or(state IN ('sent', 'delivered', 'read')) AS sent \
             FROM whatsapp_messages \
             WHERE community_id = $1 AND direction = 'out' AND wa_id = ANY($2) \
             GROUP BY wa_id",
        )
        .bind(community.as_uuid())
        .bind(wa_ids)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok((
                    row.try_get("wa_id")?,
                    OutreachFlags {
                        awaiting_approval: row.try_get("awaiting_approval")?,
                        queued: row.try_get("queued")?,
                        sent: row.try_get("sent")?,
                    },
                ))
            })
            .collect()
    }

    /// Desk facts for a set of contacts in ONE query, whatever their number. Contacts that do
    /// not exist are absent.
    pub async fn whatsapp_desk_facts(
        &self,
        community: CommunityId,
        wa_ids: &[String],
    ) -> Result<std::collections::HashMap<String, DeskFacts>> {
        if wa_ids.is_empty() {
            return Ok(std::collections::HashMap::new());
        }
        let sql = format!(
            "SELECT c.wa_id, c.label, c.manual_stage, c.manual_stage_by, c.manual_stage_at, \
                    c.call_brief_link, c.call_brief_note, c.call_assignee, \
                    c.call_brief_by, c.call_brief_at, {design_columns}, \
                    max(COALESCE(m.sent_at, m.created_at)) FILTER ( \
                        WHERE m.direction = 'out' AND m.state IN ('sent', 'delivered', 'read') \
                    ) AS last_contacted_at, \
                    max(m.updated_at) FILTER ( \
                        WHERE m.direction = 'out' AND m.state IN ('ready', 'queued', 'sending') \
                    ) AS queued_at, \
                    (array_agg( \
                        CASE \
                            WHEN b.id IS NULL THEN 'Outreach queue' \
                            WHEN NULLIF(btrim(b.note), '') IS NOT NULL THEN 'Batch: ' || btrim(b.note) \
                            WHEN NULLIF(btrim(b.template_name), '') IS NOT NULL THEN 'Batch: ' || btrim(b.template_name) \
                            ELSE 'Outreach batch' \
                        END \
                        ORDER BY m.updated_at DESC, m.created_at DESC, m.id DESC \
                    ) FILTER ( \
                        WHERE m.direction = 'out' AND m.state IN ('ready', 'queued', 'sending') \
                    ))[1] AS queued_from, \
                    max(m.created_at) FILTER ( \
                        WHERE m.direction = 'in' AND m.intent = 'wants_call' \
                    ) AS wants_call_at, \
                    max(COALESCE(m.sent_at, m.created_at)) FILTER ( \
                        WHERE m.direction = 'out' \
                          AND m.state IN ('sent', 'delivered', 'read', 'failed') \
                    ) AS last_outcome_at, \
                    (array_agg(m.state ORDER BY COALESCE(m.sent_at, m.created_at) DESC, m.created_at DESC) \
                        FILTER (WHERE m.direction = 'out' \
                                AND m.state IN ('sent', 'delivered', 'read', 'failed')))[1] \
                        AS last_outcome_state, \
                    (array_agg(m.error_code ORDER BY COALESCE(m.sent_at, m.created_at) DESC, m.created_at DESC) \
                        FILTER (WHERE m.direction = 'out' \
                                AND m.state IN ('sent', 'delivered', 'read', 'failed')))[1] \
                        AS last_outcome_code \
             FROM whatsapp_contacts c \
             LEFT JOIN whatsapp_messages m \
                    ON m.community_id = c.community_id AND m.wa_id = c.wa_id \
             LEFT JOIN whatsapp_batches b \
                    ON b.community_id = m.community_id AND b.id = m.batch_id \
             WHERE c.community_id = $1 AND c.wa_id = ANY($2) \
             GROUP BY c.community_id, c.wa_id",
            design_columns = super::whatsapp_design::DESIGN_COLUMNS,
        );
        // The only interpolated part is a compile-time constant column list.
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(community.as_uuid())
            .bind(wa_ids)
            .fetch_all(&self.pool)
            .await?;
        rows.iter()
            .map(|row| {
                Ok((
                    row.try_get("wa_id")?,
                    DeskFacts {
                        label: row.try_get("label")?,
                        manual_stage: row.try_get("manual_stage")?,
                        manual_stage_by: row.try_get("manual_stage_by")?,
                        manual_stage_at: row.try_get("manual_stage_at")?,
                        last_contacted_at: row.try_get("last_contacted_at")?,
                        queued_at: row.try_get("queued_at")?,
                        queued_from: row.try_get("queued_from")?,
                        wants_call_at: row.try_get("wants_call_at")?,
                        last_outcome_at: row.try_get("last_outcome_at")?,
                        last_outcome_state: row.try_get("last_outcome_state")?,
                        last_outcome_code: row.try_get("last_outcome_code")?,
                        call_brief_link: row.try_get("call_brief_link")?,
                        call_brief_note: row.try_get("call_brief_note")?,
                        call_assignee: row.try_get("call_assignee")?,
                        call_brief_by: row.try_get("call_brief_by")?,
                        call_brief_at: row.try_get("call_brief_at")?,
                        design: super::whatsapp_design::DesignRun::from_row(row)?,
                    },
                ))
            })
            .collect()
    }

    /// Set a contact's stage, label, call brief and/or design request in ONE statement, so a
    /// move to `ready_to_call` or `approved_for_design` and the brief that goes with it are
    /// stored together or not at all. `stage` is `Some((stage, by, at))` to set it; `label` is
    /// `Some(Some(text))` to set, `Some(None)` to clear, `None` to leave alone; `brief` is
    /// `None` to leave the call brief alone; `design` is `None` to leave the design run alone
    /// and `Some` to store the brief of a new request and RESET the run (claim, tries, failure,
    /// result, approval and hosting), stamped with the time of `stage`. Returns `false` when the
    /// contact does not exist.
    pub async fn whatsapp_set_contact_desk(
        &self,
        community: CommunityId,
        wa_id: &str,
        stage: Option<(&str, &[u8], DateTime<Utc>)>,
        label: Option<Option<&str>>,
        brief: Option<CallBriefChange<'_>>,
        design: Option<super::whatsapp_design::DesignRequest<'_>>,
    ) -> Result<bool> {
        if design.is_some() && stage.is_none() {
            return Err(DbError::InvalidData(
                "a design request is stored together with its stage".to_owned(),
            ));
        }
        let link = brief.and_then(|brief| brief.link);
        let note = brief.and_then(|brief| brief.note);
        let assignee = brief.and_then(|brief| brief.assignee);
        let result = sqlx::query(
            "UPDATE whatsapp_contacts SET \
                 manual_stage = CASE WHEN $3 THEN $4 ELSE manual_stage END, \
                 manual_stage_by = CASE WHEN $3 THEN $5 ELSE manual_stage_by END, \
                 manual_stage_at = CASE WHEN $3 THEN $6 ELSE manual_stage_at END, \
                 label = CASE WHEN $7 THEN $8 ELSE label END, \
                 call_brief_link = CASE WHEN $9 THEN $10 ELSE call_brief_link END, \
                 call_brief_note = CASE WHEN $11 THEN $12 ELSE call_brief_note END, \
                 call_assignee = CASE WHEN $13 THEN $14 ELSE call_assignee END, \
                 call_brief_by = CASE WHEN $15 THEN $16 ELSE call_brief_by END, \
                 call_brief_at = CASE WHEN $15 THEN $17 ELSE call_brief_at END, \
                 design_note = CASE WHEN $18 THEN $19 ELSE design_note END, \
                 design_links = CASE WHEN $18 THEN $20 ELSE design_links END, \
                 design_designer = CASE WHEN $18 THEN $21 ELSE design_designer END, \
                 design_requested_at = CASE WHEN $18 THEN $6 ELSE design_requested_at END, \
                 design_started_at = CASE WHEN $18 THEN NULL ELSE design_started_at END, \
                 design_attempts = CASE WHEN $18 THEN 0 ELSE design_attempts END, \
                 design_failed_reason = CASE WHEN $18 THEN NULL ELSE design_failed_reason END, \
                 design_notified_at = CASE WHEN $18 THEN NULL ELSE design_notified_at END, \
                 design_mentions = CASE WHEN $18 THEN 0 ELSE design_mentions END, \
                 design_canvas_url = CASE WHEN $18 THEN NULL ELSE design_canvas_url END, \
                 design_ready_at = CASE WHEN $18 THEN NULL ELSE design_ready_at END, \
                 design_approved_at = CASE WHEN $18 THEN NULL ELSE design_approved_at END, \
                 design_approved_by = CASE WHEN $18 THEN NULL ELSE design_approved_by END, \
                 design_host_started_at = CASE WHEN $18 THEN NULL ELSE design_host_started_at END, \
                 design_host_attempts = CASE WHEN $18 THEN 0 ELSE design_host_attempts END, \
                 design_host_failed_reason = \
                     CASE WHEN $18 THEN NULL ELSE design_host_failed_reason END, \
                 design_host_notified_at = \
                     CASE WHEN $18 THEN NULL ELSE design_host_notified_at END, \
                 design_host_mentions = CASE WHEN $18 THEN 0 ELSE design_host_mentions END, \
                 design_site_url = CASE WHEN $18 THEN NULL ELSE design_site_url END, \
                 design_hosted_at = CASE WHEN $18 THEN NULL ELSE design_hosted_at END, \
                 design_notice = CASE WHEN $18 THEN NULL ELSE design_notice END, \
                 design_notice_tries = CASE WHEN $18 THEN 0 ELSE design_notice_tries END, \
                 design_notice_at = CASE WHEN $18 THEN NULL ELSE design_notice_at END, \
                 updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .bind(stage.is_some())
        .bind(stage.map(|(name, _, _)| name))
        .bind(stage.map(|(_, by, _)| by))
        .bind(stage.map(|(_, _, at)| at))
        .bind(label.is_some())
        .bind(label.flatten())
        .bind(link.is_some())
        .bind(link.flatten())
        .bind(note.is_some())
        .bind(note.flatten())
        .bind(assignee.is_some())
        .bind(assignee.flatten())
        .bind(brief.is_some())
        .bind(brief.map(|brief| brief.by))
        .bind(brief.map(|brief| brief.at))
        .bind(design.is_some())
        .bind(design.and_then(|design| design.note))
        .bind(design.map_or_else(Vec::new, |design| design.links.to_vec()))
        .bind(design.map(|design| design.designer))
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// The people who can be given a call to close: owners and admins, and members of the
    /// Outreach channel, which is who can open Outreach. Never an agent: a profile with a
    /// recorded agent owner or an agent type is left out, as is a deactivated one. Owners
    /// first, then admins, then by name. At most `limit` rows.
    pub async fn whatsapp_list_call_closers(
        &self,
        community: CommunityId,
        outreach_channel: Option<Uuid>,
        limit: i64,
    ) -> Result<Vec<CallCloser>> {
        let rows = sqlx::query(
            "SELECT p.pubkey, p.role, u.display_name \
             FROM ( \
                 SELECT rm.pubkey AS pubkey, rm.role AS role \
                 FROM relay_members rm \
                 WHERE rm.community_id = $1 AND rm.role IN ('owner', 'admin') \
                 UNION \
                 SELECT encode(cm.pubkey, 'hex') AS pubkey, 'member' AS role \
                 FROM channel_members cm \
                 JOIN channels c \
                   ON c.community_id = cm.community_id AND c.id = cm.channel_id \
                  AND c.deleted_at IS NULL \
                 WHERE cm.community_id = $1 AND cm.channel_id = $2 \
                   AND cm.removed_at IS NULL \
                   AND NOT EXISTS ( \
                       SELECT 1 FROM relay_members held \
                       WHERE held.community_id = cm.community_id \
                         AND held.pubkey = encode(cm.pubkey, 'hex') \
                         AND held.role IN ('owner', 'admin')) \
             ) p \
             LEFT JOIN users u \
                    ON u.community_id = $1 AND encode(u.pubkey, 'hex') = p.pubkey \
             WHERE p.pubkey ~ '^[0-9a-f]{64}$' \
               AND (u.pubkey IS NULL \
                    OR (u.agent_owner_pubkey IS NULL AND u.agent_type IS NULL \
                        AND u.deactivated_at IS NULL)) \
             ORDER BY CASE p.role WHEN 'owner' THEN 0 WHEN 'admin' THEN 1 ELSE 2 END, \
                      lower(COALESCE(u.display_name, '')), p.pubkey \
             LIMIT $3",
        )
        .bind(community.as_uuid())
        .bind(outreach_channel)
        .bind(limit.clamp(1, 500))
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok(CallCloser {
                    pubkey: row.try_get("pubkey")?,
                    role: row.try_get("role")?,
                    display_name: row.try_get("display_name")?,
                })
            })
            .collect()
    }

    /// Record what an inbound message means (`wants_call`). Safe to repeat.
    pub async fn whatsapp_set_message_intent(
        &self,
        community: CommunityId,
        message_id: Uuid,
        intent: &str,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_messages SET intent = $3 \
             WHERE community_id = $1 AND id = $2 AND direction = 'in'",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(intent)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Give a contact a name only when it has none, so a name from a batch row never
    /// overwrites the profile name WhatsApp reported.
    pub async fn whatsapp_set_name_if_blank(
        &self,
        community: CommunityId,
        wa_id: &str,
        name: &str,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_contacts SET display_name = $3, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND display_name = ''",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .bind(name.chars().take(200).collect::<String>())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// One contact.
    pub async fn whatsapp_get_contact(
        &self,
        community: CommunityId,
        wa_id: &str,
    ) -> Result<Option<WhatsappContact>> {
        let row = sqlx::query(
            "SELECT wa_id, display_name, lead_id, owner_pubkey, thread_root_event_id, \
                    last_inbound_at, last_outbound_at, outbound_since_inbound, opted_out_at, \
                    opt_out_reason, paused_at, pause_reason, retry_after, created_at, connection_id \
             FROM whatsapp_contacts WHERE community_id = $1 AND wa_id = $2",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_contact).transpose()
    }

    /// Every contact of the company, oldest first, for the customer records.
    pub async fn whatsapp_contacts_bulk(
        &self,
        community: CommunityId,
        limit: i64,
    ) -> Result<Vec<WhatsappContact>> {
        let rows = sqlx::query(
            "SELECT wa_id, display_name, lead_id, owner_pubkey, thread_root_event_id, \
                    last_inbound_at, last_outbound_at, outbound_since_inbound, opted_out_at, \
                    opt_out_reason, paused_at, pause_reason, retry_after, created_at, connection_id \
             FROM whatsapp_contacts WHERE community_id = $1 \
             ORDER BY created_at, wa_id LIMIT $2",
        )
        .bind(community.as_uuid())
        .bind(limit.clamp(1, 100_000))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_contact).collect()
    }

    /// Contacts linked to any of the supplied lead ids or WhatsApp numbers, newest activity
    /// first. `limit` is clamped so one broad lookup cannot return an unbounded history.
    pub async fn whatsapp_list_outreach_contacts(
        &self,
        community: CommunityId,
        wa_ids: &[String],
        lead_ids: &[String],
        limit: i64,
    ) -> Result<Vec<WhatsappContact>> {
        if wa_ids.is_empty() && lead_ids.is_empty() {
            return Ok(Vec::new());
        }
        let rows = sqlx::query(
            "SELECT wa_id, display_name, lead_id, owner_pubkey, thread_root_event_id, \
                    last_inbound_at, last_outbound_at, outbound_since_inbound, opted_out_at, \
                    opt_out_reason, paused_at, pause_reason, retry_after, created_at, connection_id \
             FROM whatsapp_contacts WHERE community_id = $1 \
               AND (wa_id = ANY($2) OR lead_id = ANY($3)) \
             ORDER BY GREATEST(last_inbound_at, last_outbound_at, created_at) DESC, wa_id DESC \
             LIMIT $4",
        )
        .bind(community.as_uuid())
        .bind(wa_ids)
        .bind(lead_ids)
        .bind(limit.clamp(1, 5_001))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_contact).collect()
    }

    /// Every message of the company that is part of a chat (not dropped, not a
    /// draft, rejected or skipped), oldest first, for the customer records.
    pub async fn whatsapp_messages_bulk(
        &self,
        community: CommunityId,
        limit: i64,
    ) -> Result<Vec<WhatsappMessage>> {
        let rows = sqlx::query(
            "SELECT id, wa_id, direction, kind, body, template_name, template_language, params, \
                    state, skip_reason, wamid, error_code, error_text, event_id, batch_id, \
                    batch_idx, new_chat, send_after, sender_pubkey, sent_at, created_at \
             FROM whatsapp_messages \
             WHERE community_id = $1 AND state NOT IN ('dropped', 'draft', 'rejected', 'skipped') \
             ORDER BY created_at, id LIMIT $2",
        )
        .bind(community.as_uuid())
        .bind(limit.clamp(1, 500_000))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_message).collect()
    }

    /// Every decided batch header of the company, for the customer records.
    pub async fn whatsapp_batches_bulk(
        &self,
        community: CommunityId,
        limit: i64,
    ) -> Result<Vec<WhatsappBatch>> {
        let rows = sqlx::query(
            "SELECT id, created_by, template_name, language, status, note, material_links, \
                    decided_by, decided_at, created_at \
             FROM whatsapp_batches WHERE community_id = $1 \
             ORDER BY created_at, id LIMIT $2",
        )
        .bind(community.as_uuid())
        .bind(limit.clamp(1, 100_000))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_batch).collect()
    }

    /// Contact whose thread root is `root_event_id`.
    pub async fn whatsapp_get_contact_by_thread(
        &self,
        community: CommunityId,
        root_event_id: &[u8],
    ) -> Result<Option<WhatsappContact>> {
        let row = sqlx::query(
            "SELECT wa_id, display_name, lead_id, owner_pubkey, thread_root_event_id, \
                    last_inbound_at, last_outbound_at, outbound_since_inbound, opted_out_at, \
                    opt_out_reason, paused_at, pause_reason, retry_after, created_at, connection_id \
             FROM whatsapp_contacts WHERE community_id = $1 AND thread_root_event_id = $2",
        )
        .bind(community.as_uuid())
        .bind(root_event_id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_contact).transpose()
    }

    /// Record an inbound message time and reset the one-message-in-a-row counter. Only a
    /// message newer than the last one counts, so a redelivered old message changes nothing.
    pub async fn whatsapp_touch_inbound(
        &self,
        community: CommunityId,
        wa_id: &str,
        at: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_contacts SET last_inbound_at = $3, \
                 outbound_since_inbound = 0, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 \
               AND (last_inbound_at IS NULL OR last_inbound_at < $3)",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .bind(at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Remember the contact's single thread root (first writer wins). `true` when this call
    /// recorded it, `false` when a racing first post had already won.
    pub async fn whatsapp_set_thread_root(
        &self,
        community: CommunityId,
        wa_id: &str,
        root_event_id: &[u8],
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_contacts SET thread_root_event_id = $3, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND thread_root_event_id IS NULL",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .bind(root_event_id)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Assign the owning agent when the contact has none yet.
    pub async fn whatsapp_set_owner_if_unowned(
        &self,
        community: CommunityId,
        wa_id: &str,
        owner: &[u8],
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_contacts SET owner_pubkey = $3, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND owner_pubkey IS NULL",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .bind(owner)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Return a bounded page of unlinked contacts whose durable lookup retry is due.
    pub async fn whatsapp_list_contacts_needing_lead_link(
        &self,
        community: CommunityId,
        retry_before: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<String>> {
        let rows = sqlx::query_scalar(
            "SELECT wa_id FROM whatsapp_contacts \
             WHERE community_id = $1 AND lead_id IS NULL \
               AND (lead_link_checked_at IS NULL OR lead_link_checked_at <= $2) \
             ORDER BY lead_link_checked_at NULLS FIRST, created_at, wa_id LIMIT $3",
        )
        .bind(community.as_uuid())
        .bind(retry_before)
        .bind(limit.clamp(1, 100))
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// Record that an unlinked contact was checked, so no-match and ambiguous rows retry on a
    /// bounded durable schedule rather than starving later contacts after a restart.
    pub async fn whatsapp_mark_lead_link_checked(
        &self,
        community: CommunityId,
        wa_id: &str,
        checked_at: DateTime<Utc>,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_contacts SET lead_link_checked_at = $3, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND lead_id IS NULL",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .bind(checked_at)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Tag a previously unlinked contact with the lead it matches. First writer wins so a
    /// concurrent exact lookup or an existing batch association can never be overwritten.
    pub async fn whatsapp_set_lead(
        &self,
        community: CommunityId,
        wa_id: &str,
        lead_id: &str,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_contacts SET lead_id = $3, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND lead_id IS NULL",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .bind(lead_id.chars().take(128).collect::<String>())
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Mark a contact opted out. Returns `true` when this call changed it.
    pub async fn whatsapp_opt_out(
        &self,
        community: CommunityId,
        wa_id: &str,
        reason: &str,
        at: DateTime<Utc>,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_contacts SET opted_out_at = $3, opt_out_reason = $4, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND opted_out_at IS NULL",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .bind(at)
        .bind(reason.chars().take(200).collect::<String>())
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Persist every safety consequence of one inbound reply in a transaction. Every reply
    /// refreshes the contact's service window and one-message fence. An opt-out also keeps the
    /// legacy contact projection, records the exact rule in the append-only suppression ledger,
    /// and stops every current and future contact of the linked business.
    #[allow(clippy::too_many_arguments)]
    pub async fn whatsapp_record_inbound_safety(
        &self,
        community: CommunityId,
        wa_id: &str,
        lead_id: Option<&str>,
        at: DateTime<Utc>,
        opt_out_reason: Option<&str>,
        matched_rule: Option<&str>,
        connection_id: Option<Uuid>,
    ) -> Result<InboundSafetyOutcome> {
        let mut tx = begin(&self.pool).await?;
        // A lead link is first-writer-wins, matching the previous inbound path. The same
        // transaction then reads the actual link that fences every number of the business.
        if let Some(lead_id) = lead_id {
            sqlx::query(
                "UPDATE whatsapp_contacts SET lead_id = COALESCE(lead_id, $3), updated_at = now() \
                 WHERE community_id = $1 AND wa_id = $2",
            )
            .bind(community.as_uuid())
            .bind(wa_id)
            .bind(lead_id.chars().take(128).collect::<String>())
            .execute(&mut *tx)
            .await?;
        }
        // The latest inbound message wins: the contact moves to the number that received it, so
        // an owner reply leaves from the number the business last wrote to. A redelivered older
        // message changes nothing.
        sqlx::query(
            "UPDATE whatsapp_contacts SET last_inbound_at = $3, outbound_since_inbound = 0, \
                 connection_id = COALESCE($4, connection_id), updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 \
               AND (last_inbound_at IS NULL OR last_inbound_at < $3)",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .bind(at)
        .bind(connection_id)
        .execute(&mut *tx)
        .await?;

        let business_id: Option<String> = if opt_out_reason.is_some() {
            sqlx::query_scalar(
                "SELECT lead_id FROM whatsapp_contacts WHERE community_id = $1 AND wa_id = $2 \
                 FOR UPDATE",
            )
            .bind(community.as_uuid())
            .bind(wa_id)
            .fetch_optional(&mut *tx)
            .await?
            .flatten()
        } else {
            None
        };

        let mut outcome = InboundSafetyOutcome::default();
        if let Some(reason) = opt_out_reason {
            let opted_out = sqlx::query(
                "UPDATE whatsapp_contacts SET opted_out_at = $3, opt_out_reason = $4, \
                     updated_at = now() \
                 WHERE community_id = $1 AND wa_id = $2 AND opted_out_at IS NULL",
            )
            .bind(community.as_uuid())
            .bind(wa_id)
            .bind(at)
            .bind(reason.chars().take(200).collect::<String>())
            .execute(&mut *tx)
            .await?;
            outcome.opted_out_now = opted_out.rows_affected() == 1;
            sqlx::query(
                "INSERT INTO whatsapp_suppressions \
                 (community_id, id, identity_kind, identity_value, scope, reason, matched_rule, source) \
                 VALUES ($1, $2, 'phone', $3, 'opt_out', $4, $5, 'inbound') \
                 ON CONFLICT DO NOTHING",
            )
            .bind(community.as_uuid())
            .bind(Uuid::new_v4())
            .bind(wa_id)
            .bind(reason.chars().take(500).collect::<String>())
            .bind(matched_rule.map(|rule| rule.chars().take(120).collect::<String>()))
            .execute(&mut *tx)
            .await?;
            // Rows already queued for this number are not left waiting for a later sender
            // tick. The claim predicate below is the concurrent-race fence.
            sqlx::query(
                "UPDATE whatsapp_messages SET state = 'skipped', skip_reason = $3, updated_at = now() \
                 WHERE community_id = $1 AND wa_id = $2 AND direction = 'out' \
                   AND state IN ('queued', 'ready')",
            )
            .bind(community.as_uuid())
            .bind(wa_id)
            .bind("contact opted out")
            .execute(&mut *tx)
            .await?;
        }

        if let Some(business_id) = business_id.as_deref() {
            // Preserve created_at from a legacy reply row so the ledger retains its original
            // chronology. A changed row is either a new stop or an upgrade from a legacy reply row.
            let inserted_or_upgraded = sqlx::query(
                "INSERT INTO whatsapp_business_stops \
                 (community_id, business_id, source_wa_id, reason, matched_rule) \
                 VALUES ($1, $2, $3, $4, $5) \
                 ON CONFLICT (community_id, business_id) DO UPDATE \
                 SET reason = EXCLUDED.reason, source_wa_id = EXCLUDED.source_wa_id, \
                     matched_rule = EXCLUDED.matched_rule \
                 WHERE whatsapp_business_stops.reason = $6",
            )
            .bind(community.as_uuid())
            .bind(business_id)
            .bind(wa_id)
            .bind(WhatsappBusinessStopCause::ContactOptOut.reason())
            .bind(matched_rule.map(|rule| rule.chars().take(120).collect::<String>()))
            .bind(WhatsappBusinessStopCause::InboundReply.reason())
            .execute(&mut *tx)
            .await?;
            outcome.business_stopped_now = inserted_or_upgraded.rows_affected() == 1;
            sqlx::query(
                "UPDATE whatsapp_messages m SET state = 'skipped', \
                     skip_reason = 'outreach stopped for the whole business', updated_at = now() \
                 FROM whatsapp_contacts c \
                 WHERE m.community_id = $1 AND c.community_id = m.community_id \
                   AND c.wa_id = m.wa_id AND c.lead_id = $2 AND m.direction = 'out' \
                   AND m.state IN ('queued', 'ready')",
            )
            .bind(community.as_uuid())
            .bind(business_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(outcome)
    }

    /// Add an owner-maintained never-contact phone entry. `false` means the same active entry
    /// already exists, so retries do not create a second decision.
    pub async fn whatsapp_add_never_contact(
        &self,
        community: CommunityId,
        wa_id: &str,
        reason: &str,
        created_by: &[u8],
    ) -> Result<bool> {
        let mut tx = begin(&self.pool).await?;
        let inserted = sqlx::query(
            "INSERT INTO whatsapp_suppressions \
             (community_id, id, identity_kind, identity_value, scope, reason, source, created_by) \
             VALUES ($1, $2, 'phone', $3, 'never_contact', $4, 'owner', $5) \
             ON CONFLICT DO NOTHING",
        )
        .bind(community.as_uuid())
        .bind(Uuid::new_v4())
        .bind(wa_id)
        .bind(reason.chars().take(500).collect::<String>())
        .bind(created_by)
        .execute(&mut *tx)
        .await?;
        if inserted.rows_affected() == 1 {
            sqlx::query(
                "UPDATE whatsapp_messages SET state = 'skipped', skip_reason = $3, updated_at = now() \
                 WHERE community_id = $1 AND wa_id = $2 AND direction = 'out' \
                   AND state IN ('queued', 'ready')",
            )
            .bind(community.as_uuid())
            .bind(wa_id)
            .bind("never-contact entry")
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(inserted.rows_affected() == 1)
    }

    /// Undo one active phone-safety decision while retaining its full history. Undoing an
    /// opt-out clears the legacy contact projection as well; an existing business-wide stop
    /// remains a separate conservative hold.
    pub async fn whatsapp_undo_suppression(
        &self,
        community: CommunityId,
        wa_id: &str,
        scope: &str,
        undone_by: &[u8],
        at: DateTime<Utc>,
    ) -> Result<bool> {
        let mut tx = begin(&self.pool).await?;
        let undone = sqlx::query(
            "UPDATE whatsapp_suppressions SET undone_at = $5, undone_by = $4, \
                 undo_reason = 'owner undo' \
             WHERE community_id = $1 AND identity_kind = 'phone' AND identity_value = $2 \
               AND scope = $3 AND undone_at IS NULL",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .bind(scope)
        .bind(undone_by)
        .bind(at)
        .execute(&mut *tx)
        .await?;
        if undone.rows_affected() == 1 && scope == "opt_out" {
            sqlx::query(
                "UPDATE whatsapp_contacts SET opted_out_at = NULL, opt_out_reason = NULL, \
                     updated_at = now() WHERE community_id = $1 AND wa_id = $2",
            )
            .bind(community.as_uuid())
            .bind(wa_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(undone.rows_affected() == 1)
    }

    /// Return the active direct or business-scoped send fence for a recipient. Direct consent
    /// fences sort before a business hold so a specific opt-out reason stays explainable.
    pub async fn whatsapp_send_safety(
        &self,
        community: CommunityId,
        wa_id: &str,
        lead_id: Option<&str>,
    ) -> Result<Option<WhatsappSendSafety>> {
        let query = concat!(
            "SELECT scope, reason, matched_rule, business_id FROM ( \
                 SELECT s.scope, s.reason, s.matched_rule, NULL::text AS business_id, 0 AS priority \
                 FROM whatsapp_suppressions s \
                 WHERE s.community_id = $1 AND s.identity_kind = 'phone' \
                   AND s.identity_value = $2 AND s.undone_at IS NULL \
                 UNION ALL \
                 SELECT 'business_stop', b.reason, b.matched_rule, b.business_id, 1 AS priority \
                 FROM whatsapp_business_stops b \
                 WHERE b.community_id = $1 AND b.business_id = $3::text \
                   AND ",
            active_whatsapp_business_stop_predicate!(),
            " ) safety ORDER BY priority LIMIT 1",
        );
        let row = sqlx::query(query)
            .bind(community.as_uuid())
            .bind(wa_id)
            .bind(lead_id)
            .fetch_optional(&self.pool)
            .await?;
        row.map(|row| {
            Ok(WhatsappSendSafety {
                scope: row.try_get("scope")?,
                reason: row.try_get("reason")?,
                matched_rule: row.try_get("matched_rule")?,
                business_id: row.try_get("business_id")?,
            })
        })
        .transpose()
    }

    /// Active phone decisions for settings and discovery/list preflight. Historical rows stay
    /// in the ledger but are deliberately absent here.
    pub async fn whatsapp_list_active_suppressions(
        &self,
        community: CommunityId,
        limit: i64,
    ) -> Result<Vec<WhatsappSuppression>> {
        let rows = sqlx::query(
            "SELECT id, identity_kind, identity_value, scope, reason, matched_rule, source, \
                    created_at, undone_at FROM whatsapp_suppressions \
             WHERE community_id = $1 AND undone_at IS NULL \
             ORDER BY created_at DESC, id DESC LIMIT $2",
        )
        .bind(community.as_uuid())
        .bind(limit.clamp(1, 1_000))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_suppression).collect()
    }

    /// Active business stops for the owner safety ledger.
    pub async fn whatsapp_list_business_stops(
        &self,
        community: CommunityId,
        limit: i64,
    ) -> Result<Vec<WhatsappBusinessStop>> {
        let query = concat!(
            "SELECT business_id, source_wa_id, reason, matched_rule, created_at \
             FROM whatsapp_business_stops b WHERE b.community_id = $1 \
               AND ",
            active_whatsapp_business_stop_predicate!(),
            " ORDER BY b.created_at DESC, b.business_id DESC LIMIT $2",
        );
        let rows = sqlx::query(query)
            .bind(community.as_uuid())
            .bind(limit.clamp(1, 1_000))
            .fetch_all(&self.pool)
            .await?;
        rows.iter().map(row_to_business_stop).collect()
    }

    /// Active business stops keyed by the contact number they fence. This bulk projection keeps
    /// contact and thread reads additive while avoiding one query per contact row.
    pub async fn whatsapp_business_stops_for_contacts(
        &self,
        community: CommunityId,
        wa_ids: &[String],
    ) -> Result<std::collections::HashMap<String, WhatsappBusinessStop>> {
        if wa_ids.is_empty() {
            return Ok(std::collections::HashMap::new());
        }
        let query = concat!(
            "SELECT c.wa_id, b.business_id, b.source_wa_id, b.reason, b.matched_rule, \
                    b.created_at \
             FROM whatsapp_contacts c JOIN whatsapp_business_stops b \
               ON b.community_id = c.community_id AND b.business_id = c.lead_id \
             WHERE c.community_id = $1 AND c.wa_id = ANY($2) \
               AND ",
            active_whatsapp_business_stop_predicate!(),
        );
        let rows = sqlx::query(query)
            .bind(community.as_uuid())
            .bind(wa_ids)
            .fetch_all(&self.pool)
            .await?;
        rows.iter()
            .map(|row| Ok((row.try_get("wa_id")?, row_to_business_stop(row)?)))
            .collect()
    }

    /// Active business-stop identities among the supplied lead ids. This also covers a lead
    /// that has not yet produced a WhatsApp contact row.
    pub async fn whatsapp_active_business_stop_ids(
        &self,
        community: CommunityId,
        business_ids: &[String],
    ) -> Result<Vec<String>> {
        if business_ids.is_empty() {
            return Ok(Vec::new());
        }
        let query = concat!(
            "SELECT b.business_id FROM whatsapp_business_stops b \
             WHERE b.community_id = $1 AND b.business_id = ANY($2) AND ",
            active_whatsapp_business_stop_predicate!(),
        );
        Ok(sqlx::query_scalar(query)
            .bind(community.as_uuid())
            .bind(business_ids)
            .fetch_all(&self.pool)
            .await?)
    }

    /// Return active decisions that match the caller-provided identities. This intentionally
    /// returns the durable rows rather than a boolean so owner settings can show the same
    /// reason and audit rule as the send fence. Callers that are not allowed to read those
    /// details should project only their own matched input values.
    pub async fn whatsapp_match_active_suppressions(
        &self,
        community: CommunityId,
        identities: &[(String, String)],
    ) -> Result<Vec<WhatsappSuppression>> {
        if identities.is_empty() {
            return Ok(Vec::new());
        }
        let kinds: Vec<&str> = identities.iter().map(|(kind, _)| kind.as_str()).collect();
        let values: Vec<&str> = identities.iter().map(|(_, value)| value.as_str()).collect();
        let rows = sqlx::query(
            "SELECT DISTINCT ON (s.id) s.id, s.identity_kind, s.identity_value, s.scope, \
                    s.reason, s.matched_rule, s.source, s.created_at, s.undone_at \
             FROM whatsapp_suppressions s \
             JOIN unnest($2::text[], $3::text[]) AS requested(identity_kind, identity_value) \
               ON requested.identity_kind = s.identity_kind \
              AND requested.identity_value = s.identity_value \
             WHERE s.community_id = $1 AND s.undone_at IS NULL \
             ORDER BY s.id, s.created_at DESC",
        )
        .bind(community.as_uuid())
        .bind(kinds)
        .bind(values)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_suppression).collect()
    }

    /// Pause a contact after a Meta block or spam error. Returns `true` when newly paused.
    pub async fn whatsapp_pause_contact(
        &self,
        community: CommunityId,
        wa_id: &str,
        reason: &str,
        at: DateTime<Utc>,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_contacts SET paused_at = $3, pause_reason = $4, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND paused_at IS NULL",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .bind(at)
        .bind(reason.chars().take(200).collect::<String>())
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Most recently active contacts.
    pub async fn whatsapp_list_contacts(
        &self,
        community: CommunityId,
        limit: i64,
    ) -> Result<Vec<WhatsappContact>> {
        self.whatsapp_list_contacts_page(community, limit.clamp(1, 500), None)
            .await
    }

    /// One page of contacts, most recently active first, strictly after `before` when given.
    ///
    /// The order is total (`GREATEST(last_inbound_at, last_outbound_at, created_at) DESC,
    /// wa_id DESC`), so paging with the cursor of the last row returns every contact exactly
    /// once. `limit` is clamped to 1..=1001; callers that need to know whether another page
    /// exists ask for one row more than they show.
    pub async fn whatsapp_list_contacts_page(
        &self,
        community: CommunityId,
        limit: i64,
        before: Option<&WhatsappContactCursor>,
    ) -> Result<Vec<WhatsappContact>> {
        let rows = sqlx::query(
            "SELECT wa_id, display_name, lead_id, owner_pubkey, thread_root_event_id, \
                    last_inbound_at, last_outbound_at, outbound_since_inbound, opted_out_at, \
                    opt_out_reason, paused_at, pause_reason, retry_after, created_at, connection_id \
             FROM whatsapp_contacts WHERE community_id = $1 \
               AND ($2::timestamptz IS NULL \
                    OR (GREATEST(last_inbound_at, last_outbound_at, created_at), wa_id) \
                       < ($2::timestamptz, $3::text)) \
             ORDER BY GREATEST(last_inbound_at, last_outbound_at, created_at) DESC, \
                      wa_id DESC \
             LIMIT $4",
        )
        .bind(community.as_uuid())
        .bind(before.map(|cursor| cursor.at))
        .bind(before.map(|cursor| cursor.wa_id.as_str()))
        .bind(limit.clamp(1, 1001))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_contact).collect()
    }

    /// Contacts whose latest inbound message has no reply yet.
    pub async fn whatsapp_list_inbox(
        &self,
        community: CommunityId,
        limit: i64,
    ) -> Result<Vec<WhatsappContact>> {
        let rows = sqlx::query(
            "SELECT wa_id, display_name, lead_id, owner_pubkey, thread_root_event_id, \
                    last_inbound_at, last_outbound_at, outbound_since_inbound, opted_out_at, \
                    opt_out_reason, paused_at, pause_reason, retry_after, created_at, connection_id \
             FROM whatsapp_contacts \
             WHERE community_id = $1 AND last_inbound_at IS NOT NULL AND opted_out_at IS NULL \
               AND (last_outbound_at IS NULL OR last_outbound_at < last_inbound_at) \
             ORDER BY last_inbound_at DESC LIMIT $2",
        )
        .bind(community.as_uuid())
        .bind(limit.clamp(1, 500))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_contact).collect()
    }

    // ── numbers (co-founder scorecard) ─────────────────────────────────────────

    /// Send times of the first message of every new chat sent at or after `since`.
    /// Only messages the provider accepted count (`sent`, `delivered`, `read`).
    pub async fn whatsapp_numbers_chats_started(
        &self,
        community: CommunityId,
        since: DateTime<Utc>,
    ) -> Result<Vec<DateTime<Utc>>> {
        let rows = sqlx::query_scalar::<_, DateTime<Utc>>(
            "SELECT sent_at FROM whatsapp_messages \
             WHERE community_id = $1 AND direction = 'out' AND new_chat \
               AND sent_at IS NOT NULL AND state IN ('sent', 'delivered', 'read') \
               AND sent_at >= $2 \
             ORDER BY sent_at LIMIT 100000",
        )
        .bind(community.as_uuid())
        .bind(since)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    /// For every contact we opened a new chat with, the time of their first
    /// inbound message after that chat started, when it is at or after `since`.
    pub async fn whatsapp_numbers_first_replies(
        &self,
        community: CommunityId,
        since: DateTime<Utc>,
    ) -> Result<Vec<DateTime<Utc>>> {
        let rows = sqlx::query_scalar::<_, DateTime<Utc>>(
            "SELECT MIN(i.created_at) \
             FROM whatsapp_messages i \
             JOIN ( \
                 SELECT wa_id, MIN(sent_at) AS first_out FROM whatsapp_messages \
                 WHERE community_id = $1 AND direction = 'out' AND new_chat \
                   AND sent_at IS NOT NULL \
                 GROUP BY wa_id \
             ) o ON o.wa_id = i.wa_id \
             WHERE i.community_id = $1 AND i.direction = 'in' AND i.created_at > o.first_out \
             GROUP BY i.wa_id \
             HAVING MIN(i.created_at) >= $2 \
             ORDER BY MIN(i.created_at) LIMIT 100000",
        )
        .bind(community.as_uuid())
        .bind(since)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows)
    }

    // ── messages ───────────────────────────────────────────────────────────────

    /// Store an inbound message. `None` means the WhatsApp message id was already stored.
    pub async fn whatsapp_insert_inbound(
        &self,
        community: CommunityId,
        wa_id: &str,
        kind: &str,
        body: &str,
        wamid: &str,
        at: DateTime<Utc>,
    ) -> Result<Option<Uuid>> {
        let id = Uuid::new_v4();
        let result = sqlx::query(
            "INSERT INTO whatsapp_messages \
             (community_id, id, wa_id, direction, kind, body, state, wamid, created_at) \
             VALUES ($1, $2, $3, 'in', $4, $5, 'received', $6, $7) \
             ON CONFLICT (community_id, wamid) DO NOTHING",
        )
        .bind(community.as_uuid())
        .bind(id)
        .bind(wa_id)
        .bind(kind)
        .bind(body.chars().take(8000).collect::<String>())
        .bind(wamid)
        .bind(at)
        .execute(&self.pool)
        .await?;
        Ok((result.rows_affected() == 1).then_some(id))
    }

    // ── inbound media ──────────────────────────────────────────────────────────

    /// Remember what the webhook said about a message's media. Only the first call per message
    /// writes (a redelivery repeats it harmlessly). `state` is `pending` when there are bytes
    /// to download, `failed` (with `error`) when the payload gave no usable media id, `None`
    /// for a location or contact card.
    pub async fn whatsapp_set_inbound_media(
        &self,
        community: CommunityId,
        message_id: Uuid,
        media: &Value,
        state: Option<&str>,
        error: Option<&str>,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_messages SET media = $3, media_state = $4, media_error = $5, \
                 media_retry_at = CASE WHEN $4 = 'pending' THEN $6::timestamptz END, \
                 updated_at = now() \
             WHERE community_id = $1 AND id = $2 AND media IS NULL",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(media)
        .bind(state)
        .bind(error)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Take the right to download one pending file for `lease_secs`, so two relays (or the
    /// webhook and the sender loop) never fetch the same file at once. A crashed holder is
    /// retried after the lease runs out.
    pub async fn whatsapp_media_claim(
        &self,
        community: CommunityId,
        message_id: Uuid,
        now: DateTime<Utc>,
        lease_secs: f64,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_messages \
             SET media_retry_at = $3::timestamptz + make_interval(secs => $4) \
             WHERE community_id = $1 AND id = $2 AND media_state = 'pending' \
               AND (media_retry_at IS NULL OR media_retry_at <= $3)",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(now)
        .bind(lease_secs)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// The media record of one message, if it has any.
    pub async fn whatsapp_get_media(
        &self,
        community: CommunityId,
        message_id: Uuid,
    ) -> Result<Option<WhatsappMedia>> {
        let row = sqlx::query(media_select!(
            "WHERE community_id = $1 AND id = $2 AND media IS NOT NULL"
        ))
        .bind(community.as_uuid())
        .bind(message_id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_media).transpose()
    }

    /// The media records of several messages (one thread), by message id.
    pub async fn whatsapp_media_for_messages(
        &self,
        community: CommunityId,
        message_ids: &[Uuid],
    ) -> Result<std::collections::HashMap<Uuid, WhatsappMedia>> {
        if message_ids.is_empty() {
            return Ok(std::collections::HashMap::new());
        }
        let rows = sqlx::query(media_select!(
            "WHERE community_id = $1 AND id = ANY($2) AND media IS NOT NULL"
        ))
        .bind(community.as_uuid())
        .bind(message_ids)
        .fetch_all(&self.pool)
        .await?;
        let mut out = std::collections::HashMap::new();
        for row in &rows {
            let media = row_to_media(row)?;
            out.insert(media.message_id, media);
        }
        Ok(out)
    }

    /// Downloads that are due: pending and past their retry time, oldest first.
    pub async fn whatsapp_media_list_due(
        &self,
        community: CommunityId,
        limit: i64,
        now: DateTime<Utc>,
    ) -> Result<Vec<WhatsappMedia>> {
        let rows = sqlx::query(media_select!(
            "WHERE community_id = $1 AND media_state = 'pending' \
               AND (media_retry_at IS NULL OR media_retry_at <= $3) \
             ORDER BY created_at LIMIT $2"
        ))
        .bind(community.as_uuid())
        .bind(limit.clamp(1, 50))
        .bind(now)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_media).collect()
    }

    /// Record a finished download. Only a row still waiting for it changes.
    pub async fn whatsapp_media_set_stored(
        &self,
        community: CommunityId,
        message_id: Uuid,
        stored: &Value,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_messages SET media_state = 'stored', media_stored = $3, \
                 media_error = NULL, media_retry_at = NULL, updated_at = now() \
             WHERE community_id = $1 AND id = $2 AND media_state IN ('pending', 'failed')",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(stored)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Record a download that will not be tried again by itself (`failed`, the owner may retry,
    /// or `gone`, Meta no longer has the file).
    pub async fn whatsapp_media_set_final_failure(
        &self,
        community: CommunityId,
        message_id: Uuid,
        state: &str,
        error: &str,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_messages SET media_state = $3, media_error = $4, \
                 media_attempts = media_attempts + 1, media_retry_at = NULL, updated_at = now() \
             WHERE community_id = $1 AND id = $2 AND media_state = 'pending'",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(state)
        .bind(error.chars().take(200).collect::<String>())
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Record a failed download that may work later: 30 s doubling to a cap of 1 h. After
    /// [`MEDIA_MAX_ATTEMPTS`] failures the row becomes `failed` and waits for the owner's
    /// Retry. Returns the attempt count and whether the row gave up.
    pub async fn whatsapp_media_note_failure(
        &self,
        community: CommunityId,
        message_id: Uuid,
        now: DateTime<Utc>,
        error: &str,
    ) -> Result<(i32, bool)> {
        let row = sqlx::query(
            "UPDATE whatsapp_messages SET media_attempts = media_attempts + 1, \
                 media_error = $4, \
                 media_retry_at = $3::timestamptz + LEAST(interval '1 hour', \
                     interval '30 seconds' * power(2, LEAST(media_attempts, 11))), \
                 media_state = CASE WHEN media_attempts + 1 >= $5 THEN 'failed' ELSE 'pending' END, \
                 updated_at = now() \
             WHERE community_id = $1 AND id = $2 AND media_state = 'pending' \
             RETURNING media_attempts, media_state = 'failed'",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(now)
        .bind(error.chars().take(200).collect::<String>())
        .bind(MEDIA_MAX_ATTEMPTS)
        .fetch_optional(&self.pool)
        .await?;
        Ok(match row {
            Some(row) => (row.try_get(0)?, row.try_get(1)?),
            None => (0, false),
        })
    }

    /// The owner pressed Retry on a download that gave up. Only `failed` rows restart.
    pub async fn whatsapp_media_reset(
        &self,
        community: CommunityId,
        message_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_messages SET media_state = 'pending', media_attempts = 0, \
                 media_error = NULL, media_retry_at = $3, updated_at = now() \
             WHERE community_id = $1 AND id = $2 AND media_state = 'failed' \
               AND media_error IS DISTINCT FROM 'too_large'",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// The Colony message event carries the media link now.
    pub async fn whatsapp_media_mark_linked(
        &self,
        community: CommunityId,
        message_id: Uuid,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_messages SET media_linked = true, updated_at = now() \
             WHERE community_id = $1 AND id = $2",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Stored media whose message was posted before the download finished, so no event
    /// carries the link yet. The repair loop adds one follow-up message for each.
    pub async fn whatsapp_media_list_unlinked(
        &self,
        community: CommunityId,
        limit: i64,
        now: DateTime<Utc>,
    ) -> Result<Vec<WhatsappMedia>> {
        let rows = sqlx::query(media_select!(
            "WHERE community_id = $1 AND media_state = 'stored' AND NOT media_linked \
               AND event_id IS NOT NULL AND media_attempts < $4 \
               AND (media_retry_at IS NULL OR media_retry_at <= $3) \
             ORDER BY created_at LIMIT $2"
        ))
        .bind(community.as_uuid())
        .bind(limit.clamp(1, 50))
        .bind(now)
        .bind(MEDIA_LINK_MAX_ATTEMPTS)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_media).collect()
    }

    /// A follow-up post failed: back off before the next try (30 s doubling to 1 h).
    pub async fn whatsapp_media_note_link_failure(
        &self,
        community: CommunityId,
        message_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_messages SET media_attempts = media_attempts + 1, \
                 media_retry_at = $3::timestamptz + LEAST(interval '1 hour', \
                     interval '30 seconds' * power(2, LEAST(media_attempts, 11))), \
                 updated_at = now() \
             WHERE community_id = $1 AND id = $2 AND media_state = 'stored'",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(now)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Attach the Colony message event to a stored message.
    pub async fn whatsapp_set_message_event(
        &self,
        community: CommunityId,
        message_id: Uuid,
        event_id: &[u8],
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_messages SET event_id = $3, updated_at = now() \
             WHERE community_id = $1 AND id = $2",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(event_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Record a failed Colony post of a stored message and schedule its next try: 5 s doubling
    /// to a cap of 1 h. After [`POST_MAX_ATTEMPTS`] failures the row stops being retried.
    /// Returns the attempt count and whether the row gave up.
    pub async fn whatsapp_note_post_failure(
        &self,
        community: CommunityId,
        message_id: Uuid,
        now: DateTime<Utc>,
    ) -> Result<(i32, bool)> {
        let row = sqlx::query(
            "UPDATE whatsapp_messages SET post_attempts = post_attempts + 1, \
                 post_retry_at = $3::timestamptz + LEAST(interval '1 hour', \
                     interval '5 seconds' * power(2, LEAST(post_attempts, 11))), \
                 post_gave_up_at = CASE WHEN post_attempts + 1 >= $4 THEN $3::timestamptz END \
             WHERE community_id = $1 AND id = $2 AND event_id IS NULL \
             RETURNING post_attempts, post_gave_up_at IS NOT NULL",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(now)
        .bind(POST_MAX_ATTEMPTS)
        .fetch_optional(&self.pool)
        .await?;
        Ok(match row {
            Some(row) => (row.try_get(0)?, row.try_get(1)?),
            None => (0, false),
        })
    }

    /// Store one outbound message. `None` means the idempotency key was already used.
    pub async fn whatsapp_insert_outbound(
        &self,
        community: CommunityId,
        message: &NewOutboundMessage,
    ) -> Result<Option<Uuid>> {
        let result = sqlx::query(
            "INSERT INTO whatsapp_messages \
             (community_id, id, wa_id, direction, kind, body, template_name, template_language, \
              params, state, idempotency_key, batch_id, batch_idx, new_chat, sender_pubkey) \
             VALUES ($1, $2, $3, 'out', $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) \
             ON CONFLICT (community_id, idempotency_key) DO NOTHING",
        )
        .bind(community.as_uuid())
        .bind(message.id)
        .bind(&message.wa_id)
        .bind(&message.kind)
        .bind(&message.body)
        .bind(&message.template_name)
        .bind(&message.template_language)
        .bind(&message.params)
        .bind(&message.state)
        .bind(&message.idempotency_key)
        .bind(message.batch_id)
        .bind(message.batch_idx)
        .bind(message.new_chat)
        .bind(&message.sender_pubkey)
        .execute(&self.pool)
        .await?;
        Ok((result.rows_affected() == 1).then_some(message.id))
    }

    /// One message.
    pub async fn whatsapp_get_message(
        &self,
        community: CommunityId,
        message_id: Uuid,
    ) -> Result<Option<WhatsappMessage>> {
        let row = sqlx::query(
            "SELECT id, wa_id, direction, kind, body, template_name, template_language, params, \
                    state, skip_reason, wamid, error_code, error_text, event_id, batch_id, \
                    batch_idx, new_chat, send_after, sender_pubkey, sent_at, created_at \
             FROM whatsapp_messages WHERE community_id = $1 AND id = $2",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_message).transpose()
    }

    /// Messages of one contact, newest first.
    pub async fn whatsapp_list_thread(
        &self,
        community: CommunityId,
        wa_id: &str,
        limit: i64,
    ) -> Result<Vec<WhatsappMessage>> {
        let rows = sqlx::query(
            "SELECT id, wa_id, direction, kind, body, template_name, template_language, params, \
                    state, skip_reason, wamid, error_code, error_text, event_id, batch_id, \
                    batch_idx, new_chat, send_after, sender_pubkey, sent_at, created_at \
             FROM whatsapp_messages \
             WHERE community_id = $1 AND wa_id = $2 AND state <> 'dropped' \
             ORDER BY created_at DESC, id LIMIT $3",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .bind(limit.clamp(1, 500))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_message).collect()
    }

    /// Outbound messages waiting to be sent, singles first then batch rows in batch order.
    ///
    /// `send_after` is the owner's existing Send now marker, not a generic eligibility clock.
    /// A delayed per-contact retry stays `failed` until its deadline releases it, so filtering
    /// ready work by this field would silently strand an owner-released batch.
    ///
    /// A row whose contact talks to a paused number is left out: it waits for that number, and
    /// listing it would let a stopped number's backlog crowd the other numbers' rows out of the
    /// page. So is a template row for a contact without a number when the template lives only
    /// on accounts whose numbers are all paused. A template no connected account has is still
    /// listed, so the sender can say why it is skipped.
    pub async fn whatsapp_list_sendable(
        &self,
        community: CommunityId,
        limit: i64,
    ) -> Result<Vec<WhatsappMessage>> {
        let rows = sqlx::query(
            "SELECT m.id, m.wa_id, m.direction, m.kind, m.body, m.template_name, \
                    m.template_language, m.params, m.state, m.skip_reason, m.wamid, \
                    m.error_code, m.error_text, m.event_id, m.batch_id, m.batch_idx, \
                    m.new_chat, m.send_after, m.sender_pubkey, m.sent_at, m.created_at \
             FROM whatsapp_messages m \
             LEFT JOIN whatsapp_contacts c \
                    ON c.community_id = m.community_id AND c.wa_id = m.wa_id \
             WHERE m.community_id = $1 AND m.state IN ('queued', 'ready') \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_connections n \
                   WHERE n.community_id = m.community_id AND n.id = c.connection_id \
                     AND (n.owner_paused OR n.quality_paused OR n.meta_paused OR n.token_paused OR n.health_payment OR n.health_meta)) \
               AND (m.kind <> 'template' OR c.connection_id IS NOT NULL \
                    OR EXISTS ( \
                        SELECT 1 FROM whatsapp_templates t \
                        JOIN whatsapp_connections n \
                          ON n.community_id = t.community_id AND n.waba_id = t.waba_id \
                        WHERE t.community_id = m.community_id AND t.name = m.template_name \
                          AND t.language = m.template_language \
                          AND NOT (n.owner_paused OR n.quality_paused OR n.meta_paused \
                                   OR n.token_paused OR n.health_payment OR n.health_meta)) \
                    OR NOT EXISTS ( \
                        SELECT 1 FROM whatsapp_templates t \
                        JOIN whatsapp_connections n \
                          ON n.community_id = t.community_id AND n.waba_id = t.waba_id \
                        WHERE t.community_id = m.community_id AND t.name = m.template_name \
                          AND t.language = m.template_language)) \
             ORDER BY (m.state = 'queued') DESC, (m.send_after IS NOT NULL) DESC, \
                      m.created_at, m.batch_idx NULLS FIRST, m.id \
             LIMIT $2",
        )
        .bind(community.as_uuid())
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_message).collect()
    }

    /// Lease one sendable message for ONE number before the Graph call. `false` means someone
    /// else took it, the number is paused or removed, the company is paused, or the contact
    /// talks to another number.
    ///
    /// The lease records the number on the message and on the contact in one transaction, so a
    /// contact's later rows go from the same number. The contact row is locked first, which
    /// keeps two racing claims from pinning one contact to two numbers.
    pub async fn whatsapp_claim_message(
        &self,
        community: CommunityId,
        message_id: Uuid,
        connection_id: Uuid,
        lease_token: Uuid,
        lease_until: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut tx = begin(&self.pool).await?;
        let pinned: Option<Option<Uuid>> = sqlx::query_scalar(
            "SELECT c.connection_id FROM whatsapp_contacts c \
             JOIN whatsapp_messages m ON m.community_id = c.community_id AND m.wa_id = c.wa_id \
             WHERE m.community_id = $1 AND m.id = $2 FOR UPDATE OF c",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(pinned) = pinned else {
            return Ok(false);
        };
        if pinned.is_some_and(|other| other != connection_id) {
            return Ok(false);
        }
        let query = concat!(
            "UPDATE whatsapp_messages AS m SET state = 'sending', lease_token = $3, lease_until = $4, \
                 sent_at = $5, connection_id = $6, updated_at = now() \
             WHERE m.community_id = $1 AND m.id = $2 AND m.state IN ('queued', 'ready') \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_settings s \
                   WHERE s.community_id = m.community_id \
                     AND s.send_paused \
               ) \
               AND EXISTS ( \
                   SELECT 1 FROM whatsapp_connections n \
                   WHERE n.community_id = m.community_id AND n.id = $6 \
                     AND NOT (n.owner_paused OR n.quality_paused OR n.meta_paused \
                              OR n.token_paused OR n.health_payment OR n.health_meta) \
               ) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_contacts c \
                   WHERE c.community_id = m.community_id AND c.wa_id = m.wa_id \
                     AND (c.opted_out_at IS NOT NULL OR c.paused_at IS NOT NULL) \
               ) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_suppressions s \
                   WHERE s.community_id = m.community_id AND s.identity_kind = 'phone' \
                     AND s.identity_value = m.wa_id AND s.undone_at IS NULL \
               ) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_contacts c \
                   JOIN whatsapp_business_stops b \
                     ON b.community_id = c.community_id AND b.business_id = c.lead_id \
                   WHERE c.community_id = m.community_id AND c.wa_id = m.wa_id \
                     AND ",
            active_whatsapp_business_stop_predicate!(),
            " ) \
             RETURNING m.wa_id",
        );
        let claimed: Option<String> = sqlx::query_scalar(query)
            .bind(community.as_uuid())
            .bind(message_id)
            .bind(lease_token)
            .bind(lease_until)
            .bind(now)
            .bind(connection_id)
            .fetch_optional(&mut *tx)
            .await?;
        let Some(wa_id) = claimed else {
            return Ok(false);
        };
        sqlx::query(
            "UPDATE whatsapp_contacts SET connection_id = $3, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2 AND connection_id IS DISTINCT FROM $3",
        )
        .bind(community.as_uuid())
        .bind(&wa_id)
        .bind(connection_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Record the Graph acceptance and update the contact, in one transaction.
    pub async fn whatsapp_complete_send(
        &self,
        community: CommunityId,
        message: &WhatsappMessage,
        lease_token: Uuid,
        wamid: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut tx = begin(&self.pool).await?;
        let sent = sqlx::query(
            "UPDATE whatsapp_messages SET state = 'sent', wamid = $4, lease_token = NULL, \
                 lease_until = NULL, updated_at = now() \
             WHERE community_id = $1 AND id = $2 AND state = 'sending' AND lease_token = $3 \
             RETURNING connection_id",
        )
        .bind(community.as_uuid())
        .bind(message.id)
        .bind(lease_token)
        .bind(wamid)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(sent) = sent else {
            return Ok(false);
        };
        let connection_id: Option<Uuid> = sent.try_get("connection_id")?;
        sqlx::query(
            "UPDATE whatsapp_contacts SET last_outbound_at = $3, \
                 outbound_since_inbound = outbound_since_inbound + 1, updated_at = now() \
             WHERE community_id = $1 AND wa_id = $2",
        )
        .bind(community.as_uuid())
        .bind(&message.wa_id)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        // A resumed account health incident is cleared only after Meta accepts a new send from
        // the same number. The health record stays visible while a resume request is still
        // waiting in the queue.
        sqlx::query(
            "UPDATE whatsapp_connections SET account_health_code = NULL, \
                 account_health_text = NULL, account_health_at = NULL, \
                 account_health_resume_requested_at = NULL, updated_at = now() \
             WHERE community_id = $1 AND id = $2 AND NOT meta_paused \
               AND account_health_resume_requested_at IS NOT NULL",
        )
        .bind(community.as_uuid())
        .bind(connection_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Record a definite refusal from Graph. Nothing was sent.
    pub async fn whatsapp_fail_send(
        &self,
        community: CommunityId,
        message_id: Uuid,
        lease_token: Uuid,
        error_code: &str,
        error_text: &str,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_messages SET state = 'failed', error_code = $4, error_text = $5, \
                 lease_token = NULL, lease_until = NULL, updated_at = now() \
             WHERE community_id = $1 AND id = $2 AND state = 'sending' AND lease_token = $3",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(lease_token)
        .bind(error_code.chars().take(64).collect::<String>())
        .bind(error_text.chars().take(500).collect::<String>())
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// Record a definite account-wide refusal and close the sender fence atomically. The message
    /// that reached Graph is failed, but all untouched `ready` rows remain ready. The claim
    /// predicate also reads this fence, so concurrent sender workers cannot burn through them.
    pub async fn whatsapp_fail_send_and_pause_account(
        &self,
        community: CommunityId,
        failure: &WhatsappAccountFailure<'_>,
    ) -> Result<AccountFailureOutcome> {
        let mut tx = begin(&self.pool).await?;
        let failed = sqlx::query(
            "UPDATE whatsapp_messages SET state = 'failed', error_code = $4, error_text = $5, \
                 lease_token = NULL, lease_until = NULL, updated_at = now() \
             WHERE community_id = $1 AND id = $2 AND state = 'sending' AND lease_token = $3 \
             RETURNING connection_id",
        )
        .bind(community.as_uuid())
        .bind(failure.message_id)
        .bind(failure.lease_token)
        .bind(failure.error_code.chars().take(64).collect::<String>())
        .bind(failure.error_text.chars().take(500).collect::<String>())
        .fetch_optional(&mut *tx)
        .await?;
        let Some(failed) = failed else {
            tx.commit().await?;
            return Ok(AccountFailureOutcome::default());
        };
        // The refusal belongs to the number that carried the message. A row that predates
        // number tracking falls back to the company's oldest number.
        let recorded: Option<Uuid> = failed.try_get("connection_id")?;
        let connection_id = match recorded {
            Some(id) => Some(id),
            None => oldest_connection_id_in(&mut tx, community).await?,
        };
        let became_unhealthy = match connection_id {
            Some(connection_id) => {
                mark_account_unhealthy_in(
                    &mut tx,
                    community,
                    connection_id,
                    failure.error_code,
                    failure.error_text,
                    failure.pause_reason,
                    failure.at,
                )
                .await?
            }
            None => false,
        };
        tx.commit().await?;
        Ok(AccountFailureOutcome {
            failed: true,
            became_unhealthy,
        })
    }

    /// Count definite account-level failures that an owner can safely put back into the normal
    /// queue. A contact that has opted out or is paused since its failed attempt is deliberately
    /// excluded, even when the old Graph error was account-wide.
    pub async fn whatsapp_count_retryable_account_failures(
        &self,
        community: CommunityId,
        error_codes: &[String],
    ) -> Result<i64> {
        if error_codes.is_empty() {
            return Ok(0);
        }
        let query = concat!(
            "SELECT count(*) FROM whatsapp_messages m \
             WHERE m.community_id = $1 AND m.direction = 'out' AND m.state = 'failed' \
               AND m.error_code = ANY($2) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_contacts c \
                   WHERE c.community_id = m.community_id AND c.wa_id = m.wa_id \
                     AND (c.opted_out_at IS NOT NULL OR c.paused_at IS NOT NULL) \
               ) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_suppressions s \
                   WHERE s.community_id = m.community_id AND s.identity_kind = 'phone' \
                     AND s.identity_value = m.wa_id AND s.undone_at IS NULL \
               ) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_contacts c \
                   JOIN whatsapp_business_stops b \
                     ON b.community_id = c.community_id AND b.business_id = c.lead_id \
                   WHERE c.community_id = m.community_id AND c.wa_id = m.wa_id \
                     AND ",
            active_whatsapp_business_stop_predicate!(),
            " )",
        );
        let count: i64 = sqlx::query_scalar(query)
            .bind(community.as_uuid())
            .bind(error_codes)
            .fetch_one(&self.pool)
            .await?;
        Ok(count)
    }

    /// Messages that are waiting behind an automatic account-health pause. This includes both
    /// the one-or-more account failures that need requeueing and untouched ready rows, while
    /// excluding contacts that have subsequently opted out or were paused for their own reason.
    pub async fn whatsapp_count_account_health_waiting(
        &self,
        community: CommunityId,
        error_codes: &[String],
    ) -> Result<i64> {
        if error_codes.is_empty() {
            return Ok(0);
        }
        let query = concat!(
            "SELECT count(*) FROM whatsapp_messages m \
             WHERE m.community_id = $1 AND m.direction = 'out' \
               AND (m.state IN ('queued', 'ready') \
                    OR (m.state = 'failed' AND m.error_code = ANY($2))) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_contacts c \
                   WHERE c.community_id = m.community_id AND c.wa_id = m.wa_id \
                     AND (c.opted_out_at IS NOT NULL OR c.paused_at IS NOT NULL) \
               ) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_suppressions s \
                   WHERE s.community_id = m.community_id AND s.identity_kind = 'phone' \
                     AND s.identity_value = m.wa_id AND s.undone_at IS NULL \
               ) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_contacts c \
                   JOIN whatsapp_business_stops b \
                     ON b.community_id = c.community_id AND b.business_id = c.lead_id \
                   WHERE c.community_id = m.community_id AND c.wa_id = m.wa_id \
                     AND ",
            active_whatsapp_business_stop_predicate!(),
            " )",
        );
        let count: i64 = sqlx::query_scalar(query)
            .bind(community.as_uuid())
            .bind(error_codes)
            .fetch_one(&self.pool)
            .await?;
        Ok(count)
    }

    /// Put every eligible account-level refusal back into its original queue shape. This updates
    /// the existing rows only: their ids, batch indexes and idempotency keys remain untouched.
    /// Clearing `send_after` makes a retry go through ordinary pacing and the daily cap rather
    /// than replaying an earlier owner-only send-now release.
    pub async fn whatsapp_retry_account_failures(
        &self,
        community: CommunityId,
        error_codes: &[String],
    ) -> Result<i64> {
        if error_codes.is_empty() {
            return Ok(0);
        }
        let mut tx = begin(&self.pool).await?;
        let query = concat!(
            "UPDATE whatsapp_messages m SET \
                 state = CASE WHEN m.batch_id IS NULL THEN 'queued' ELSE 'ready' END, \
                 lease_token = NULL, lease_until = NULL, sent_at = NULL, send_after = NULL, \
                 updated_at = now() \
             WHERE m.community_id = $1 AND m.direction = 'out' AND m.state = 'failed' \
               AND m.error_code = ANY($2) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_contacts c \
                   WHERE c.community_id = m.community_id AND c.wa_id = m.wa_id \
                     AND (c.opted_out_at IS NOT NULL OR c.paused_at IS NOT NULL) \
               ) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_suppressions s \
                   WHERE s.community_id = m.community_id AND s.identity_kind = 'phone' \
                     AND s.identity_value = m.wa_id AND s.undone_at IS NULL \
               ) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_contacts c \
                   JOIN whatsapp_business_stops b \
                     ON b.community_id = c.community_id AND b.business_id = c.lead_id \
                   WHERE c.community_id = m.community_id AND c.wa_id = m.wa_id \
                     AND ",
            active_whatsapp_business_stop_predicate!(),
            " ) \
             RETURNING m.batch_id",
        );
        let rows = sqlx::query(query)
            .bind(community.as_uuid())
            .bind(error_codes)
            .fetch_all(&mut *tx)
            .await?;
        let batch_ids = rows
            .iter()
            .filter_map(|row| row.try_get::<Option<Uuid>, _>("batch_id").ok().flatten())
            .collect::<Vec<_>>();
        if !batch_ids.is_empty() {
            sqlx::query(
                "UPDATE whatsapp_batches SET status = 'approved' \
                 WHERE community_id = $1 AND status = 'completed' AND id = ANY($2)",
            )
            .bind(community.as_uuid())
            .bind(&batch_ids)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(rows.len() as i64)
    }

    /// Resume an automatic account-health pause and requeue the eligible failed rows in the
    /// same transaction. The update only touches `failed` rows, so a repeat action cannot send
    /// a row twice and preserves its idempotency key, batch id and batch ordering.
    pub async fn whatsapp_resume_account_health_and_retry(
        &self,
        community: CommunityId,
        error_codes: &[String],
        now: DateTime<Utc>,
    ) -> Result<i64> {
        if error_codes.is_empty() {
            return Ok(0);
        }
        let mut tx = begin(&self.pool).await?;

        // Clear only the automatic account-health source of every number that has one. An
        // owner, quality or token pause stays active, and the health record remains visible
        // until Meta accepts a subsequent send from that number.
        sqlx::query(
            "UPDATE whatsapp_connections SET \
                 meta_paused = FALSE, meta_pause_reason = NULL, meta_paused_at = NULL, \
                 account_health_resume_requested_at = $2, updated_at = now() \
             WHERE community_id = $1 AND account_health_code IS NOT NULL",
        )
        .bind(community.as_uuid())
        .bind(now)
        .execute(&mut *tx)
        .await?;

        let query = concat!(
            "UPDATE whatsapp_messages m SET \
                 state = CASE WHEN m.batch_id IS NULL THEN 'queued' ELSE 'ready' END, \
                 lease_token = NULL, lease_until = NULL, sent_at = NULL, send_after = NULL, \
                 updated_at = now() \
             WHERE m.community_id = $1 AND m.direction = 'out' AND m.state = 'failed' \
               AND m.error_code = ANY($2) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_contacts c \
                   WHERE c.community_id = m.community_id AND c.wa_id = m.wa_id \
                     AND (c.opted_out_at IS NOT NULL OR c.paused_at IS NOT NULL) \
               ) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_suppressions s \
                   WHERE s.community_id = m.community_id AND s.identity_kind = 'phone' \
                     AND s.identity_value = m.wa_id AND s.undone_at IS NULL \
               ) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_contacts c \
                   JOIN whatsapp_business_stops b \
                     ON b.community_id = c.community_id AND b.business_id = c.lead_id \
                   WHERE c.community_id = m.community_id AND c.wa_id = m.wa_id \
                     AND ",
            active_whatsapp_business_stop_predicate!(),
            " ) \
             RETURNING m.batch_id",
        );
        let rows = sqlx::query(query)
            .bind(community.as_uuid())
            .bind(error_codes)
            .fetch_all(&mut *tx)
            .await?;
        let batch_ids = rows
            .iter()
            .filter_map(|row| row.try_get::<Option<Uuid>, _>("batch_id").ok().flatten())
            .collect::<Vec<_>>();
        if !batch_ids.is_empty() {
            sqlx::query(
                "UPDATE whatsapp_batches SET status = 'approved' \
                 WHERE community_id = $1 AND status = 'completed' AND id = ANY($2)",
            )
            .bind(community.as_uuid())
            .bind(&batch_ids)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(rows.len() as i64)
    }

    /// Count the Meta engagement-limit failures separately so an owner can see a growing
    /// template or number-quality problem without treating it as an account-wide outage.
    pub async fn whatsapp_count_failed_messages_by_code(
        &self,
        community: CommunityId,
        error_code: &str,
    ) -> Result<i64> {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM whatsapp_messages \
             WHERE community_id = $1 AND direction = 'out' AND state = 'failed' \
               AND error_code = $2",
        )
        .bind(community.as_uuid())
        .bind(error_code)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    /// Requeue one definite temporary refusal. The exact failed-state and error-code predicates
    /// make repeated actions a no-op, and the existing row retains its idempotency key.
    pub async fn whatsapp_retry_failed_message(
        &self,
        community: CommunityId,
        wa_id: &str,
        message_id: Uuid,
        expected_error_code: &str,
    ) -> Result<bool> {
        let mut tx = begin(&self.pool).await?;
        let query = concat!(
            "UPDATE whatsapp_messages m SET \
                 state = CASE WHEN m.batch_id IS NULL THEN 'queued' ELSE 'ready' END, \
                 lease_token = NULL, lease_until = NULL, sent_at = NULL, send_after = NULL, \
                 updated_at = now() \
             WHERE m.community_id = $1 AND m.id = $2 AND m.wa_id = $3 \
               AND m.direction = 'out' AND m.state = 'failed' AND m.error_code = $4 \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_contacts c \
                   WHERE c.community_id = m.community_id AND c.wa_id = m.wa_id \
                     AND (c.opted_out_at IS NOT NULL OR c.paused_at IS NOT NULL) \
               ) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_suppressions s \
                   WHERE s.community_id = m.community_id AND s.identity_kind = 'phone' \
                     AND s.identity_value = m.wa_id AND s.undone_at IS NULL \
               ) \
               AND NOT EXISTS ( \
                   SELECT 1 FROM whatsapp_contacts c \
                   JOIN whatsapp_business_stops b \
                     ON b.community_id = c.community_id AND b.business_id = c.lead_id \
                   WHERE c.community_id = m.community_id AND c.wa_id = m.wa_id \
                     AND ",
            active_whatsapp_business_stop_predicate!(),
            " ) \
             RETURNING m.batch_id",
        );
        let row = sqlx::query(query)
            .bind(community.as_uuid())
            .bind(message_id)
            .bind(wa_id)
            .bind(expected_error_code)
            .fetch_optional(&mut *tx)
            .await?;
        let Some(row) = row else {
            tx.commit().await?;
            return Ok(false);
        };
        if let Some(batch_id) = row.try_get::<Option<Uuid>, _>("batch_id")? {
            sqlx::query(
                "UPDATE whatsapp_batches SET status = 'approved' \
                 WHERE community_id = $1 AND id = $2 AND status = 'completed'",
            )
            .bind(community.as_uuid())
            .bind(batch_id)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(true)
    }

    /// Record one owner-selected delayed retry for a Meta engagement-limit refusal. The selected
    /// failed row remains failed until the deadline, so it cannot be sent in the current sender
    /// pass. `retry_after IS NULL` makes duplicate command delivery harmless.
    pub async fn whatsapp_schedule_contact_retry(
        &self,
        community: CommunityId,
        wa_id: &str,
        message_id: Uuid,
        expected_error_code: &str,
        retry_after: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut tx = begin(&self.pool).await?;
        let query = concat!(
            "WITH scheduled_contact AS ( \
                 UPDATE whatsapp_contacts c SET paused_at = COALESCE(c.paused_at, $5), \
                     pause_reason = $6, retry_after = $7, updated_at = now() \
                 WHERE c.community_id = $1 AND c.wa_id = $2 \
                   AND c.opted_out_at IS NULL AND c.retry_after IS NULL \
                   AND (c.paused_at IS NULL OR c.pause_reason = $6) \
                   AND NOT EXISTS ( \
                       SELECT 1 FROM whatsapp_suppressions s \
                       WHERE s.community_id = c.community_id AND s.identity_kind = 'phone' \
                         AND s.identity_value = c.wa_id AND s.undone_at IS NULL \
                   ) \
                   AND NOT EXISTS ( \
                       SELECT 1 FROM whatsapp_business_stops b \
                       WHERE b.community_id = c.community_id AND b.business_id = c.lead_id \
                         AND ",
            active_whatsapp_business_stop_predicate!(),
            " ) \
                   AND EXISTS ( \
                       SELECT 1 FROM whatsapp_messages m \
                       WHERE m.community_id = c.community_id AND m.id = $3 AND m.wa_id = c.wa_id \
                         AND m.direction = 'out' AND m.state = 'failed' AND m.error_code = $4 \
                   ) \
                 RETURNING c.wa_id \
             ) \
             UPDATE whatsapp_messages m SET send_after = $7, updated_at = now() \
             FROM scheduled_contact c \
             WHERE m.community_id = $1 AND m.wa_id = c.wa_id AND m.id = $3 \
               AND m.direction = 'out' AND m.state = 'failed' AND m.error_code = $4",
        );
        let result = sqlx::query(query)
            .bind(community.as_uuid())
            .bind(wa_id)
            .bind(message_id)
            .bind(expected_error_code)
            .bind(now)
            .bind(format!("Meta error {expected_error_code}"))
            .bind(retry_after)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(result.rows_affected() == 1)
    }

    /// Release delayed Meta engagement-limit retries that are due. It is safe to call on every
    /// sender tick: only the selected, still-failed row at the exact code transition is released,
    /// and it retains its idempotency key and original batch position.
    pub async fn whatsapp_release_due_contact_retries(
        &self,
        community: CommunityId,
        expected_error_code: &str,
        now: DateTime<Utc>,
    ) -> Result<i64> {
        let mut tx = begin(&self.pool).await?;
        let query = concat!(
            "WITH due_contacts AS ( \
                 UPDATE whatsapp_contacts c SET paused_at = NULL, pause_reason = NULL, \
                     retry_after = NULL, updated_at = now() \
                 WHERE c.community_id = $1 AND c.retry_after IS NOT NULL \
                   AND c.retry_after <= $3 AND c.opted_out_at IS NULL \
                   AND c.pause_reason = $2 \
                   AND NOT EXISTS ( \
                       SELECT 1 FROM whatsapp_suppressions s \
                       WHERE s.community_id = c.community_id AND s.identity_kind = 'phone' \
                         AND s.identity_value = c.wa_id AND s.undone_at IS NULL \
                   ) \
                   AND NOT EXISTS ( \
                       SELECT 1 FROM whatsapp_business_stops b \
                       WHERE b.community_id = c.community_id AND b.business_id = c.lead_id \
                         AND ",
            active_whatsapp_business_stop_predicate!(),
            " ) \
                   AND EXISTS ( \
                       SELECT 1 FROM whatsapp_messages m \
                       WHERE m.community_id = c.community_id AND m.wa_id = c.wa_id \
                         AND m.direction = 'out' AND m.state = 'failed' AND m.error_code = $4 \
                         AND m.send_after IS NOT NULL AND m.send_after <= $3 \
                   ) \
                 RETURNING c.wa_id \
             ) \
             UPDATE whatsapp_messages m SET \
                 state = CASE WHEN m.batch_id IS NULL THEN 'queued' ELSE 'ready' END, \
                 lease_token = NULL, lease_until = NULL, sent_at = NULL, send_after = NULL, \
                 updated_at = now() \
             FROM due_contacts d \
             WHERE m.community_id = $1 AND m.wa_id = d.wa_id AND m.direction = 'out' \
               AND m.state = 'failed' AND m.error_code = $4 \
               AND m.send_after IS NOT NULL AND m.send_after <= $3 \
             RETURNING m.batch_id",
        );
        let rows = sqlx::query(query)
            .bind(community.as_uuid())
            .bind(format!("Meta error {expected_error_code}"))
            .bind(now)
            .bind(expected_error_code)
            .fetch_all(&mut *tx)
            .await?;
        let batch_ids = rows
            .iter()
            .filter_map(|row| row.try_get::<Option<Uuid>, _>("batch_id").ok().flatten())
            .collect::<Vec<_>>();
        if !batch_ids.is_empty() {
            sqlx::query(
                "UPDATE whatsapp_batches SET status = 'approved' \
                 WHERE community_id = $1 AND status = 'completed' AND id = ANY($2)",
            )
            .bind(community.as_uuid())
            .bind(&batch_ids)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(rows.len() as i64)
    }

    /// Skip a message that must not be sent any more (for example the contact opted out).
    pub async fn whatsapp_skip_message(
        &self,
        community: CommunityId,
        message_id: Uuid,
        reason: &str,
    ) -> Result<bool> {
        let result = sqlx::query(
            "UPDATE whatsapp_messages SET state = 'skipped', skip_reason = $3, updated_at = now() \
             WHERE community_id = $1 AND id = $2 AND state IN ('queued', 'ready')",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(reason.chars().take(300).collect::<String>())
        .execute(&self.pool)
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// A send whose lease ran out never got a recorded answer. It is NEVER sent again:
    /// it becomes `unconfirmed` and the caller tells the owner. Returns the affected rows.
    pub async fn whatsapp_expire_leases(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<(CommunityId, WhatsappMessage)>> {
        let rows = sqlx::query(
            "UPDATE whatsapp_messages SET state = 'unconfirmed', lease_token = NULL, \
                 lease_until = NULL, \
                 error_text = 'The relay stopped before it recorded the answer. Not sent again.', \
                 updated_at = now() \
             WHERE state = 'sending' AND lease_until <= $1 \
             RETURNING community_id, id, wa_id, direction, kind, body, template_name, \
                 template_language, params, state, skip_reason, wamid, error_code, error_text, \
                 event_id, batch_id, batch_idx, new_chat, send_after, sender_pubkey, sent_at, created_at",
        )
        .bind(now)
        .fetch_all(&self.pool)
        .await?;
        rows.iter()
            .map(|row| {
                Ok((
                    CommunityId::from_uuid(row.try_get("community_id")?),
                    row_to_message(row)?,
                ))
            })
            .collect()
    }

    /// List unresolved sends whose Graph outcome was never recorded. They are intentionally not
    /// part of the ordinary send queue and need an owner recovery decision.
    pub async fn whatsapp_list_unknown_sends(
        &self,
        community: CommunityId,
        limit: i64,
    ) -> Result<Vec<WhatsappMessage>> {
        let rows = sqlx::query(
            "SELECT id, wa_id, direction, kind, body, template_name, template_language, params, \
                    state, skip_reason, wamid, error_code, error_text, event_id, batch_id, \
                    batch_idx, new_chat, send_after, sender_pubkey, sent_at, created_at \
             FROM whatsapp_messages WHERE community_id = $1 AND direction = 'out' \
               AND state = 'unconfirmed' ORDER BY updated_at DESC, id DESC LIMIT $2",
        )
        .bind(community.as_uuid())
        .bind(limit.clamp(1, 500))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_message).collect()
    }

    /// Record that an owner checked the relay's last known state for an unknown send. There is
    /// no fabricated provider read here: the durable row remains `unconfirmed` until the owner
    /// explicitly marks it delivered or creates a new replacement.
    pub async fn whatsapp_check_unknown_send(
        &self,
        community: CommunityId,
        message_id: Uuid,
        checked_by: &[u8],
        at: DateTime<Utc>,
    ) -> Result<Option<WhatsappMessage>> {
        let mut tx = begin(&self.pool).await?;
        let row = sqlx::query(
            "SELECT id, wa_id, direction, kind, body, template_name, template_language, params, \
                    state, skip_reason, wamid, error_code, error_text, event_id, batch_id, \
                    batch_idx, new_chat, send_after, sender_pubkey, sent_at, created_at \
             FROM whatsapp_messages WHERE community_id = $1 AND id = $2 AND direction = 'out' \
               AND state = 'unconfirmed' FOR UPDATE",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            tx.commit().await?;
            return Ok(None);
        };
        sqlx::query(
            "INSERT INTO whatsapp_unknown_send_recoveries \
             (community_id, message_id, checked_at, checked_by) VALUES ($1, $2, $3, $4) \
             ON CONFLICT (community_id, message_id) DO UPDATE SET \
                 checked_at = EXCLUDED.checked_at, checked_by = EXCLUDED.checked_by",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(at)
        .bind(checked_by)
        .execute(&mut *tx)
        .await?;
        let message = row_to_message(&row)?;
        tx.commit().await?;
        Ok(Some(message))
    }

    /// Apply an owner's explicit confirmation that an unknown send reached the recipient. The
    /// original id and draft remain intact; only `unconfirmed` can make this transition.
    pub async fn whatsapp_mark_unknown_send_delivered(
        &self,
        community: CommunityId,
        message_id: Uuid,
        marked_by: &[u8],
        at: DateTime<Utc>,
    ) -> Result<bool> {
        let mut tx = begin(&self.pool).await?;
        // Lock the original before reading the recovery record. A concurrent confirmed resend
        // must win or lose as one decision: marking the original delivered after its replacement
        // was queued could otherwise produce two deliberate sends.
        let original = sqlx::query_scalar::<_, Uuid>(
            "SELECT id FROM whatsapp_messages WHERE community_id = $1 AND id = $2 \
             AND direction = 'out' AND state = 'unconfirmed' FOR UPDATE",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(_) = original else {
            tx.commit().await?;
            return Ok(false);
        };
        let replacement: Option<Uuid> = sqlx::query_scalar(
            "SELECT replacement_message_id FROM whatsapp_unknown_send_recoveries \
             WHERE community_id = $1 AND message_id = $2 FOR UPDATE",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .fetch_optional(&mut *tx)
        .await?
        .flatten();
        if replacement.is_some() {
            tx.commit().await?;
            return Ok(false);
        }
        let updated = sqlx::query(
            "UPDATE whatsapp_messages SET state = 'delivered', \
                 error_text = 'Marked delivered by owner after unknown send outcome.', \
                 updated_at = now() \
             WHERE community_id = $1 AND id = $2 AND state = 'unconfirmed'",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .execute(&mut *tx)
        .await?;
        if updated.rows_affected() == 1 {
            sqlx::query(
                "INSERT INTO whatsapp_unknown_send_recoveries \
                 (community_id, message_id, marked_delivered_at, marked_delivered_by) \
                 VALUES ($1, $2, $3, $4) \
                 ON CONFLICT (community_id, message_id) DO UPDATE SET \
                     marked_delivered_at = EXCLUDED.marked_delivered_at, \
                     marked_delivered_by = EXCLUDED.marked_delivered_by",
            )
            .bind(community.as_uuid())
            .bind(message_id)
            .bind(at)
            .bind(marked_by)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(updated.rows_affected() == 1)
    }

    /// Create exactly one new queued message after an owner's explicit resend confirmation. The
    /// original unknown row stays `unconfirmed`, retaining its evidence and at-most-once fence.
    pub async fn whatsapp_create_unknown_send_replacement(
        &self,
        community: CommunityId,
        message_id: Uuid,
        created_by: &[u8],
        at: DateTime<Utc>,
    ) -> Result<Option<UnknownSendReplacement>> {
        let mut tx = begin(&self.pool).await?;
        // Lock the original first. This serializes every recovery path for this send, including
        // two owners choosing Resend at the same time and Mark delivered racing a resend.
        let row = sqlx::query(
            "SELECT id, wa_id, direction, kind, body, template_name, template_language, params, \
                    state, skip_reason, wamid, error_code, error_text, event_id, batch_id, \
                    batch_idx, new_chat, send_after, sender_pubkey, sent_at, created_at \
             FROM whatsapp_messages WHERE community_id = $1 AND id = $2 AND direction = 'out' \
               AND state = 'unconfirmed' FOR UPDATE",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(row) = row else {
            tx.commit().await?;
            return Ok(None);
        };
        let existing: Option<Uuid> = sqlx::query_scalar(
            "SELECT replacement_message_id FROM whatsapp_unknown_send_recoveries \
             WHERE community_id = $1 AND message_id = $2 FOR UPDATE",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .fetch_optional(&mut *tx)
        .await?
        .flatten();
        if let Some(existing) = existing {
            tx.commit().await?;
            return Ok(Some(UnknownSendReplacement::Existing(existing)));
        }
        let original = row_to_message(&row)?;
        let replacement_id = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO whatsapp_messages \
             (community_id, id, wa_id, direction, kind, body, template_name, template_language, \
              params, state, idempotency_key, new_chat, sender_pubkey) \
             VALUES ($1, $2, $3, 'out', $4, $5, $6, $7, $8, 'queued', $9, $10, $11)",
        )
        .bind(community.as_uuid())
        .bind(replacement_id)
        .bind(&original.wa_id)
        .bind(&original.kind)
        .bind(&original.body)
        .bind(&original.template_name)
        .bind(&original.template_language)
        .bind(&original.params)
        .bind(format!("unknown-recovery:{message_id}"))
        .bind(original.new_chat)
        .bind(created_by)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO whatsapp_unknown_send_recoveries \
             (community_id, message_id, replacement_message_id, replacement_created_at, \
              replacement_created_by) VALUES ($1, $2, $3, $4, $5) \
             ON CONFLICT (community_id, message_id) DO UPDATE SET \
                 replacement_message_id = EXCLUDED.replacement_message_id, \
                 replacement_created_at = EXCLUDED.replacement_created_at, \
                 replacement_created_by = EXCLUDED.replacement_created_by",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(replacement_id)
        .bind(at)
        .bind(created_by)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(UnknownSendReplacement::Created(replacement_id)))
    }

    /// Apply a Meta status callback. States only move forward, `failed` always applies.
    /// Returns the updated message when the WhatsApp message id is known.
    pub async fn whatsapp_update_status(
        &self,
        community: CommunityId,
        wamid: &str,
        state: &str,
        error_code: Option<&str>,
        error_text: Option<&str>,
    ) -> Result<Option<WhatsappMessage>> {
        let row = sqlx::query(
            "UPDATE whatsapp_messages SET state = $3, \
                 error_code = COALESCE($4, error_code), error_text = COALESCE($5, error_text), \
                 updated_at = now() \
             WHERE community_id = $1 AND wamid = $2 AND direction = 'out' \
               AND ($3 = 'failed' OR \
                    (CASE state WHEN 'sent' THEN 1 WHEN 'delivered' THEN 2 WHEN 'read' THEN 3 \
                                WHEN 'unconfirmed' THEN 0 ELSE -1 END) < \
                    (CASE $3 WHEN 'sent' THEN 1 WHEN 'delivered' THEN 2 WHEN 'read' THEN 3 \
                             ELSE 99 END)) \
               AND state NOT IN ('failed') \
             RETURNING id, wa_id, direction, kind, body, template_name, template_language, params, \
                 state, skip_reason, wamid, error_code, error_text, event_id, batch_id, batch_idx, \
                 new_chat, send_after, sender_pubkey, sent_at, created_at",
        )
        .bind(community.as_uuid())
        .bind(wamid)
        .bind(state)
        .bind(error_code.map(|c| c.chars().take(64).collect::<String>()))
        .bind(error_text.map(|t| t.chars().take(500).collect::<String>()))
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_message).transpose()
    }

    /// Apply a delivery callback and, when the callback is an account-wide refusal, record the
    /// account-health fence in that same transaction. Older callers can continue using
    /// [`Self::whatsapp_update_status`] when no account pause is required.
    pub async fn whatsapp_update_status_with_account_health(
        &self,
        community: CommunityId,
        update: &WhatsappStatusHealthUpdate<'_>,
    ) -> Result<WhatsappStatusUpdate> {
        let mut tx = begin(&self.pool).await?;
        let row = sqlx::query(
            "UPDATE whatsapp_messages SET state = $3, \
                 error_code = COALESCE($4, error_code), error_text = COALESCE($5, error_text), \
                 updated_at = now() \
             WHERE community_id = $1 AND wamid = $2 AND direction = 'out' \
               AND ($3 = 'failed' OR \
                    (CASE state WHEN 'sent' THEN 1 WHEN 'delivered' THEN 2 WHEN 'read' THEN 3 \
                                WHEN 'unconfirmed' THEN 0 ELSE -1 END) < \
                    (CASE $3 WHEN 'sent' THEN 1 WHEN 'delivered' THEN 2 WHEN 'read' THEN 3 \
                             ELSE 99 END)) \
               AND state NOT IN ('failed') \
             RETURNING id, wa_id, direction, kind, body, template_name, template_language, params, \
                 state, skip_reason, wamid, error_code, error_text, event_id, batch_id, batch_idx, \
                 new_chat, send_after, sender_pubkey, sent_at, created_at, connection_id",
        )
        .bind(community.as_uuid())
        .bind(update.wamid)
        .bind(update.state)
        .bind(
            update
                .error_code
                .map(|c| c.chars().take(64).collect::<String>()),
        )
        .bind(
            update
                .error_text
                .map(|t| t.chars().take(500).collect::<String>()),
        )
        .fetch_optional(&mut *tx)
        .await?;
        let message = row.as_ref().map(row_to_message).transpose()?;
        // The refusal belongs to the number that carried the message (a row that predates
        // number tracking falls back to the company's oldest number).
        let recorded: Option<Uuid> = match row.as_ref() {
            Some(row) => row.try_get("connection_id")?,
            None => None,
        };
        let became_unhealthy = match (
            message.as_ref(),
            update.error_code,
            update.error_text,
            update.account_pause_reason,
        ) {
            (Some(_), Some(code), Some(text), Some(pause_reason)) if update.state == "failed" => {
                let connection_id = match recorded {
                    Some(id) => Some(id),
                    None => oldest_connection_id_in(&mut tx, community).await?,
                };
                match connection_id {
                    Some(connection_id) => {
                        mark_account_unhealthy_in(
                            &mut tx,
                            community,
                            connection_id,
                            code,
                            text,
                            pause_reason,
                            update.at,
                        )
                        .await?
                    }
                    None => false,
                }
            }
            _ => false,
        };
        tx.commit().await?;
        Ok(WhatsappStatusUpdate {
            message,
            became_unhealthy,
        })
    }

    /// The message with this WhatsApp id, any state.
    pub async fn whatsapp_get_message_by_wamid(
        &self,
        community: CommunityId,
        wamid: &str,
    ) -> Result<Option<WhatsappMessage>> {
        let row = sqlx::query(
            "SELECT id, wa_id, direction, kind, body, template_name, template_language, params, \
                    state, skip_reason, wamid, error_code, error_text, event_id, batch_id, \
                    batch_idx, new_chat, send_after, sender_pubkey, sent_at, created_at \
             FROM whatsapp_messages WHERE community_id = $1 AND wamid = $2",
        )
        .bind(community.as_uuid())
        .bind(wamid)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_message).transpose()
    }

    /// NEW chats already attempted since `since` (failed refusals do not count).
    pub async fn whatsapp_count_new_chats_since(
        &self,
        community: CommunityId,
        since: DateTime<Utc>,
    ) -> Result<i64> {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM whatsapp_messages \
             WHERE community_id = $1 AND new_chat AND sent_at >= $2 AND state <> 'failed'",
        )
        .bind(community.as_uuid())
        .bind(since)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    /// Time of the latest NEW chat attempt, for pacing.
    pub async fn whatsapp_last_new_chat_at(
        &self,
        community: CommunityId,
    ) -> Result<Option<DateTime<Utc>>> {
        let at: Option<DateTime<Utc>> = sqlx::query_scalar(
            "SELECT max(sent_at) FROM whatsapp_messages \
             WHERE community_id = $1 AND new_chat AND sent_at IS NOT NULL",
        )
        .bind(community.as_uuid())
        .fetch_one(&self.pool)
        .await?;
        Ok(at)
    }

    /// NEW chats already attempted since `since`, per number (failed refusals do not count).
    /// A row with no number (history from before numbers were tracked) belongs to none.
    pub async fn whatsapp_count_new_chats_by_number_since(
        &self,
        community: CommunityId,
        since: DateTime<Utc>,
    ) -> Result<std::collections::HashMap<Uuid, i64>> {
        let rows = sqlx::query(
            "SELECT connection_id, count(*) AS sent FROM whatsapp_messages \
             WHERE community_id = $1 AND new_chat AND sent_at >= $2 AND state <> 'failed' \
               AND connection_id IS NOT NULL \
             GROUP BY connection_id",
        )
        .bind(community.as_uuid())
        .bind(since)
        .fetch_all(&self.pool)
        .await?;
        let mut out = std::collections::HashMap::new();
        for row in &rows {
            out.insert(row.try_get("connection_id")?, row.try_get("sent")?);
        }
        Ok(out)
    }

    /// Time of the latest NEW chat attempt of each number, for per-number pacing. A row with no
    /// number (history from before numbers were tracked) belongs to none.
    pub async fn whatsapp_last_new_chat_by_number(
        &self,
        community: CommunityId,
    ) -> Result<std::collections::HashMap<Uuid, DateTime<Utc>>> {
        let rows = sqlx::query(
            "SELECT connection_id, max(sent_at) AS last_at FROM whatsapp_messages \
             WHERE community_id = $1 AND new_chat AND sent_at IS NOT NULL \
               AND connection_id IS NOT NULL \
             GROUP BY connection_id",
        )
        .bind(community.as_uuid())
        .fetch_all(&self.pool)
        .await?;
        let mut out = std::collections::HashMap::new();
        for row in &rows {
            out.insert(row.try_get("connection_id")?, row.try_get("last_at")?);
        }
        Ok(out)
    }

    /// Remember which number received an inbound message. Only a message with no number yet
    /// changes, so a redelivery repeats it harmlessly.
    pub async fn whatsapp_set_message_connection(
        &self,
        community: CommunityId,
        message_id: Uuid,
        connection_id: Uuid,
    ) -> Result<()> {
        sqlx::query(
            "UPDATE whatsapp_messages SET connection_id = $3 \
             WHERE community_id = $1 AND id = $2 AND connection_id IS NULL",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(connection_id)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// The number that carried a message, if one is recorded.
    pub async fn whatsapp_message_connection(
        &self,
        community: CommunityId,
        message_id: Uuid,
    ) -> Result<Option<Uuid>> {
        let id: Option<Option<Uuid>> = sqlx::query_scalar(
            "SELECT connection_id FROM whatsapp_messages WHERE community_id = $1 AND id = $2",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(id.flatten())
    }

    /// Outbound messages to this contact that are drafted, approved or queued but not yet
    /// answered by Graph (counts toward the one-message-in-a-row rule).
    pub async fn whatsapp_count_pending_outbound(
        &self,
        community: CommunityId,
        wa_id: &str,
    ) -> Result<i64> {
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM whatsapp_messages \
             WHERE community_id = $1 AND wa_id = $2 AND direction = 'out' \
               AND state IN ('draft', 'queued', 'ready', 'sending')",
        )
        .bind(community.as_uuid())
        .bind(wa_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(count)
    }

    /// Messages that Graph accepted (or that arrived) but whose Colony message event is not
    /// written yet. The sender loop retries these so a failed post is never lost.
    pub async fn whatsapp_list_unposted(
        &self,
        community: CommunityId,
        limit: i64,
        now: DateTime<Utc>,
    ) -> Result<Vec<WhatsappMessage>> {
        let rows = sqlx::query(
            "SELECT id, wa_id, direction, kind, body, template_name, template_language, params, \
                    state, skip_reason, wamid, error_code, error_text, event_id, batch_id, \
                    batch_idx, new_chat, send_after, sender_pubkey, sent_at, created_at \
             FROM whatsapp_messages \
             WHERE community_id = $1 AND event_id IS NULL AND wamid IS NOT NULL \
               AND state IN ('received', 'sent', 'delivered', 'read') \
               AND post_gave_up_at IS NULL AND (post_retry_at IS NULL OR post_retry_at <= $3) \
             ORDER BY created_at LIMIT $2",
        )
        .bind(community.as_uuid())
        .bind(limit.clamp(1, 200))
        .bind(now)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_message).collect()
    }

    /// Pending agent drafts, oldest first.
    pub async fn whatsapp_list_drafts(
        &self,
        community: CommunityId,
        limit: i64,
    ) -> Result<Vec<WhatsappMessage>> {
        let rows = sqlx::query(
            "SELECT id, wa_id, direction, kind, body, template_name, template_language, params, \
                    state, skip_reason, wamid, error_code, error_text, event_id, batch_id, \
                    batch_idx, new_chat, send_after, sender_pubkey, sent_at, created_at \
             FROM whatsapp_messages \
             WHERE community_id = $1 AND direction = 'out' AND state = 'draft' \
             ORDER BY created_at LIMIT $2",
        )
        .bind(community.as_uuid())
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_message).collect()
    }

    /// Drafts whose Colony thread message is not written yet (retried by the sender loop).
    pub async fn whatsapp_list_unposted_drafts(
        &self,
        community: CommunityId,
        limit: i64,
        now: DateTime<Utc>,
    ) -> Result<Vec<WhatsappMessage>> {
        let rows = sqlx::query(
            "SELECT id, wa_id, direction, kind, body, template_name, template_language, params, \
                    state, skip_reason, wamid, error_code, error_text, event_id, batch_id, \
                    batch_idx, new_chat, send_after, sender_pubkey, sent_at, created_at \
             FROM whatsapp_messages \
             WHERE community_id = $1 AND direction = 'out' AND state = 'draft' \
               AND event_id IS NULL \
               AND post_gave_up_at IS NULL AND (post_retry_at IS NULL OR post_retry_at <= $3) \
             ORDER BY created_at LIMIT $2",
        )
        .bind(community.as_uuid())
        .bind(limit.clamp(1, 200))
        .bind(now)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_message).collect()
    }

    /// Owner or admin decides one draft in a single statement: approve moves it to `queued`
    /// (optionally with an edited body and parameters), reject moves it to `rejected`.
    /// Only a `draft` can be decided, so a repeat decision changes nothing.
    pub async fn whatsapp_decide_draft(
        &self,
        community: CommunityId,
        message_id: Uuid,
        approve: bool,
        edit: Option<(&str, &Value)>,
    ) -> Result<DraftDecisionOutcome> {
        let new_state = if approve { "queued" } else { "rejected" };
        let (body, params) = match edit {
            Some((body, params)) if approve => (Some(body), Some(params)),
            _ => (None, None),
        };
        let result = sqlx::query(
            "UPDATE whatsapp_messages SET state = $3, body = COALESCE($4, body), \
                 params = COALESCE($5, params), updated_at = now() \
             WHERE community_id = $1 AND id = $2 AND direction = 'out' AND state = 'draft'",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .bind(new_state)
        .bind(body)
        .bind(params)
        .execute(&self.pool)
        .await?;
        if result.rows_affected() == 1 {
            return Ok(if approve {
                DraftDecisionOutcome::Approved
            } else {
                DraftDecisionOutcome::Rejected
            });
        }
        let exists: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM whatsapp_messages \
             WHERE community_id = $1 AND id = $2 AND direction = 'out'",
        )
        .bind(community.as_uuid())
        .bind(message_id)
        .fetch_one(&self.pool)
        .await?;
        Ok(if exists == 0 {
            DraftDecisionOutcome::NotFound
        } else {
            DraftDecisionOutcome::NotDraft
        })
    }

    // ── batches ────────────────────────────────────────────────────────────────

    /// Store a pending batch with its held rows in one transaction.
    /// Returns `false` when a batch with this id already exists (idempotent re-send).
    pub async fn whatsapp_insert_batch(
        &self,
        community: CommunityId,
        batch: &WhatsappBatch,
        request_event_id: &[u8],
        rows: &[NewOutboundMessage],
    ) -> Result<bool> {
        let mut tx = begin(&self.pool).await?;
        let inserted = sqlx::query(
            "INSERT INTO whatsapp_batches \
             (community_id, id, created_by, template_name, language, status, note, \
              material_links, request_event_id) \
             VALUES ($1, $2, $3, $4, $5, 'pending', $6, $7, $8) \
             ON CONFLICT (community_id, id) DO NOTHING",
        )
        .bind(community.as_uuid())
        .bind(batch.id)
        .bind(&batch.created_by)
        .bind(&batch.template_name)
        .bind(&batch.language)
        .bind(&batch.note)
        .bind(&batch.material_links)
        .bind(request_event_id)
        .execute(&mut *tx)
        .await?;
        if inserted.rows_affected() != 1 {
            return Ok(false);
        }
        for row in rows {
            sqlx::query(
                "INSERT INTO whatsapp_messages \
                 (community_id, id, wa_id, direction, kind, body, template_name, \
                  template_language, params, state, idempotency_key, batch_id, batch_idx, \
                  new_chat, sender_pubkey) \
                 VALUES ($1, $2, $3, 'out', $4, $5, $6, $7, $8, 'held', $9, $10, $11, $12, $13)",
            )
            .bind(community.as_uuid())
            .bind(row.id)
            .bind(&row.wa_id)
            .bind(&row.kind)
            .bind(&row.body)
            .bind(&row.template_name)
            .bind(&row.template_language)
            .bind(&row.params)
            .bind(&row.idempotency_key)
            .bind(row.batch_id)
            .bind(row.batch_idx)
            .bind(row.new_chat)
            .bind(&row.sender_pubkey)
            .execute(&mut *tx)
            .await?;
        }
        tx.commit().await?;
        Ok(true)
    }

    /// One batch header.
    pub async fn whatsapp_get_batch(
        &self,
        community: CommunityId,
        batch_id: Uuid,
    ) -> Result<Option<WhatsappBatch>> {
        let row = sqlx::query(
            "SELECT id, created_by, template_name, language, status, note, material_links, \
                    decided_by, decided_at, created_at \
             FROM whatsapp_batches WHERE community_id = $1 AND id = $2",
        )
        .bind(community.as_uuid())
        .bind(batch_id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(row_to_batch).transpose()
    }

    /// Batches, newest first, optionally in one status.
    pub async fn whatsapp_list_batches(
        &self,
        community: CommunityId,
        status: Option<&str>,
        limit: i64,
    ) -> Result<Vec<WhatsappBatch>> {
        let rows = sqlx::query(
            "SELECT id, created_by, template_name, language, status, note, material_links, \
                    decided_by, decided_at, created_at \
             FROM whatsapp_batches WHERE community_id = $1 AND ($2::text IS NULL OR status = $2) \
             ORDER BY created_at DESC LIMIT $3",
        )
        .bind(community.as_uuid())
        .bind(status)
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_batch).collect()
    }

    /// Rows of one batch in order.
    pub async fn whatsapp_list_batch_rows(
        &self,
        community: CommunityId,
        batch_id: Uuid,
    ) -> Result<Vec<WhatsappMessage>> {
        let rows = sqlx::query(
            "SELECT id, wa_id, direction, kind, body, template_name, template_language, params, \
                    state, skip_reason, wamid, error_code, error_text, event_id, batch_id, \
                    batch_idx, new_chat, send_after, sender_pubkey, sent_at, created_at \
             FROM whatsapp_messages WHERE community_id = $1 AND batch_id = $2 \
             ORDER BY batch_idx",
        )
        .bind(community.as_uuid())
        .bind(batch_id)
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(row_to_message).collect()
    }

    /// Apply an owner decision to a pending batch in one transaction: edits, drops, then
    /// approve (held rows become ready) or reject (all rows dropped).
    #[allow(clippy::too_many_arguments)]
    pub async fn whatsapp_decide_batch(
        &self,
        community: CommunityId,
        batch_id: Uuid,
        decided_by: &[u8],
        approve: bool,
        drop_rows: &[i32],
        edits: &[RowEdit],
        now: DateTime<Utc>,
    ) -> Result<BatchDecisionOutcome> {
        let mut tx = begin(&self.pool).await?;
        let status: Option<String> = sqlx::query_scalar(
            "SELECT status FROM whatsapp_batches WHERE community_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(community.as_uuid())
        .bind(batch_id)
        .fetch_optional(&mut *tx)
        .await?;
        match status.as_deref() {
            None => return Ok(BatchDecisionOutcome::NotFound),
            Some("pending") => {}
            Some(_) => return Ok(BatchDecisionOutcome::NotPending),
        }
        for edit in edits {
            let result = sqlx::query(
                "UPDATE whatsapp_messages SET params = $4, body = $5, updated_at = now() \
                 WHERE community_id = $1 AND batch_id = $2 AND batch_idx = $3 AND state = 'held'",
            )
            .bind(community.as_uuid())
            .bind(batch_id)
            .bind(edit.idx)
            .bind(&edit.params)
            .bind(&edit.body)
            .execute(&mut *tx)
            .await?;
            if result.rows_affected() != 1 {
                return Ok(BatchDecisionOutcome::UnknownRow(edit.idx));
            }
        }
        for idx in drop_rows {
            let result = sqlx::query(
                "UPDATE whatsapp_messages SET state = 'dropped', updated_at = now() \
                 WHERE community_id = $1 AND batch_id = $2 AND batch_idx = $3 AND state = 'held'",
            )
            .bind(community.as_uuid())
            .bind(batch_id)
            .bind(*idx)
            .execute(&mut *tx)
            .await?;
            if result.rows_affected() != 1 {
                return Ok(BatchDecisionOutcome::UnknownRow(*idx));
            }
        }
        let outcome = if approve {
            let ready = sqlx::query(
                "UPDATE whatsapp_messages SET state = 'ready', updated_at = now() \
                 WHERE community_id = $1 AND batch_id = $2 AND state = 'held'",
            )
            .bind(community.as_uuid())
            .bind(batch_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
            BatchDecisionOutcome::Approved(ready as i64)
        } else {
            sqlx::query(
                "UPDATE whatsapp_messages SET state = 'dropped', updated_at = now() \
                 WHERE community_id = $1 AND batch_id = $2 AND state = 'held'",
            )
            .bind(community.as_uuid())
            .bind(batch_id)
            .execute(&mut *tx)
            .await?;
            BatchDecisionOutcome::Rejected
        };
        sqlx::query(
            "UPDATE whatsapp_batches SET status = $3, decided_by = $4, decided_at = $5 \
             WHERE community_id = $1 AND id = $2",
        )
        .bind(community.as_uuid())
        .bind(batch_id)
        .bind(if approve { "approved" } else { "rejected" })
        .bind(decided_by)
        .bind(now)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(outcome)
    }

    /// Let the waiting rows of an approved batch skip the send window and the pacing gap.
    ///
    /// One transaction under the batch row lock: the batch must be `approved` and have at
    /// most `max_rows` rows in total (dropped rows count, so a blast cannot be pruned into a
    /// "test" afterwards). Only `ready` rows are flagged; sending, the daily cap, opt-outs and
    /// the quality stop are untouched. A repeat keeps the first moment.
    pub async fn whatsapp_send_now_batch(
        &self,
        community: CommunityId,
        batch_id: Uuid,
        max_rows: i64,
        now: DateTime<Utc>,
    ) -> Result<SendNowOutcome> {
        let mut tx = begin(&self.pool).await?;
        let status: Option<String> = sqlx::query_scalar(
            "SELECT status FROM whatsapp_batches WHERE community_id = $1 AND id = $2 FOR UPDATE",
        )
        .bind(community.as_uuid())
        .bind(batch_id)
        .fetch_optional(&mut *tx)
        .await?;
        match status.as_deref() {
            None => return Ok(SendNowOutcome::NotFound),
            Some("approved") => {}
            Some(_) => return Ok(SendNowOutcome::NotApproved),
        }
        let total: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM whatsapp_messages WHERE community_id = $1 AND batch_id = $2",
        )
        .bind(community.as_uuid())
        .bind(batch_id)
        .fetch_one(&mut *tx)
        .await?;
        if total > max_rows {
            return Ok(SendNowOutcome::TooManyRows(total));
        }
        let flagged = sqlx::query(
            "UPDATE whatsapp_messages SET send_after = COALESCE(send_after, $3), \
                    updated_at = now() \
             WHERE community_id = $1 AND batch_id = $2 AND state = 'ready'",
        )
        .bind(community.as_uuid())
        .bind(batch_id)
        .bind(now)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
        Ok(if flagged == 0 {
            SendNowOutcome::NothingWaiting
        } else {
            SendNowOutcome::Flagged(flagged as i64)
        })
    }

    /// Mark approved batches with nothing left to send as completed. Returns their ids.
    pub async fn whatsapp_complete_finished_batches(
        &self,
        community: CommunityId,
    ) -> Result<Vec<Uuid>> {
        let rows = sqlx::query(
            "UPDATE whatsapp_batches b SET status = 'completed' \
             WHERE b.community_id = $1 AND b.status = 'approved' AND NOT EXISTS ( \
                 SELECT 1 FROM whatsapp_messages m \
                 WHERE m.community_id = b.community_id AND m.batch_id = b.id \
                   AND m.state IN ('held', 'ready', 'queued', 'sending')) \
             RETURNING b.id",
        )
        .bind(community.as_uuid())
        .fetch_all(&self.pool)
        .await?;
        rows.iter().map(|row| Ok(row.try_get("id")?)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_output_never_contains_sealed_secrets() {
        let connection = WhatsappConnection {
            id: Uuid::nil(),
            phone_number_id: "123".into(),
            waba_id: "456".into(),
            display_phone_number: None,
            verified_name: None,
            quality_rating: "GREEN".into(),
            phone_status: None,
            kek_id: "kek-x".into(),
            sealed_token: b"super-secret-sealed-token".to_vec(),
            token_nonce: vec![0; 12],
            sealed_app_secret: b"super-secret-sealed-app".to_vec(),
            app_secret_nonce: vec![0; 12],
            verify_token_hash: vec![0; 32],
            created_by: vec![0; 32],
            created_at: Utc::now(),
            owner_paused: false,
            owner_paused_by: None,
            owner_paused_at: None,
            quality_paused: false,
            meta_paused: false,
            meta_pause_reason: None,
            meta_paused_at: None,
            token_paused: false,
            account_health_code: None,
            account_health_text: None,
            account_health_at: None,
            account_health_resume_requested_at: None,
            health_payment: false,
            health_meta: false,
            health_detail: None,
            daily_new_chat_cap: 30,
        };
        let shown = format!("{connection:?}");
        assert!(shown.contains("REDACTED"));
        assert!(!shown.contains("super-secret"));
        assert!(
            !shown.contains("115, 117"),
            "no byte dump of the sealed token"
        );
    }
}
