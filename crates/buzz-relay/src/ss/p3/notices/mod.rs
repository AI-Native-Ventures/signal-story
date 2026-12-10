//! The notices ledger: every WhatsApp notice Signal Story means to send, one row each in
//! `ss_notices`, and the scheduler that sends them.
//!
//! - [`enqueue::enqueue`] writes a notice. It is idempotent on `(person, kind, supersede_key)`, and
//!   a notice enqueued in quiet hours is stored as deferred until the quiet hours end.
//! - [`scheduler::Scheduler`] runs every 60 seconds under an advisory lock. It claims the due rows,
//!   reads the last two days of history for all of those people in one query, asks
//!   `ss_notices::decide` what to do with each, hands the `SendNow` ones to the [`NoticeSender`]
//!   and writes every outcome with one statement. A skip or a wait is a row with a reason, never
//!   silent.
//! - [`open`] serves the link a notice carries (`https://{portal}/n/{token}`): the GET only serves
//!   the app page, and the app's own POST marks the notice opened, so a link preview or a scanner
//!   never counts as an open.
//! - [`line_text`] words the Messages screen's notice line from a row's own columns.
//!
//! Phase 3 never reads Phase 2 tables directly, and the task that adapts Phase 2 is a later one, so
//! what the scheduler needs from outside is three small traits: [`NoticeFacts`] (consent, the stop
//! list, test mode, "already seen", template approval, answered for a whole batch at once),
//! [`NoticeSender`] (the WhatsApp sender, which the next task implements) and [`NoticeIndex`] (tell
//! the Messages thread a notice went out). The adapters task implements the first and last over
//! Phase 2; tests use fakes. Until [`install`] hands the worker its parts, the worker does nothing.
//!
//! Time is read through the Clock port only (`buzz_core::ss::clock::Clock`), never `Utc::now()`, so
//! the canary test clock can prove the 08:00 gate in hours.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use buzz_core::ss::clock::{Clock, SystemClock};
use chrono::{DateTime, NaiveTime, Utc};
use serde_json::Value;
use sqlx::PgPool;
use ss_notices::hours::{local, local_date};
use ss_notices::{template_for, NoticeKind, NoticeRules, SkipReason};
use uuid::Uuid;

use super::Worker;
use buzz_core::ss::settings as registry;

/// Writing a notice, idempotently.
pub mod enqueue;
/// The notice link: the app page and the open mark.
pub mod open;
/// The scheduler that sends what is due.
pub mod scheduler;

pub use enqueue::{enqueue, EnqueueError, NewNotice};

#[cfg(test)]
mod notices_postgres_tests;

/// The id of a notice.
pub type NoticeId = Uuid;

/// Why an outside part (the facts, the Messages index) could not answer. Plain text for the log.
pub type PortError = String;

// ---- kinds and reasons ------------------------------------------------------------------------

/// The stored name of a kind: its template name without the `ss_` prefix (`preview_ready`).
/// `None` for a kind with no template, which cannot be sent.
pub fn kind_key(kind: NoticeKind) -> Option<&'static str> {
    template_for(kind).map(|t| t.name.strip_prefix("ss_").unwrap_or(t.name))
}

/// The kind a stored name stands for. `None` for a name this build does not know (a row a newer
/// build wrote), which the scheduler fails visibly instead of guessing.
pub fn parse_kind(key: &str) -> Option<NoticeKind> {
    NoticeKind::ALL
        .iter()
        .copied()
        .find(|kind| kind_key(*kind) == Some(key))
}

/// The stored reason for a skip. A new [`SkipReason`] fails to compile here until it is named.
pub fn skip_reason_key(reason: SkipReason) -> &'static str {
    match reason {
        SkipReason::NoConsent => "no_consent",
        SkipReason::StopList => "stop_list",
        SkipReason::TestMode => "test_mode",
        SkipReason::TemplateNotApproved => "template_not_approved",
        SkipReason::AlreadySeen => "already_seen",
        SkipReason::DailyCap => "daily_cap",
    }
}

/// Why a notice is held back: the stored `defer_reason`.
pub mod defer_reason {
    /// It was enqueued, or came due, inside quiet hours.
    pub const QUIET_HOURS: &str = "quiet_hours";
    /// An earlier notice to this person is unopened and still young.
    pub const WAITING_FOR_EARLIER: &str = "waiting_for_earlier_notice";
    /// The person has had the most notices allowed today and this one is critical.
    pub const DAILY_CAP: &str = "daily_cap";
}

/// The link a notice carries.
pub fn link_for(portal_host: &str, token: &str) -> String {
    format!("https://{portal_host}/n/{token}")
}

// ---- what the scheduler needs from outside ----------------------------------------------------

/// What the scheduler asks about one due notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FactsProbe {
    /// The notice.
    pub notice: NoticeId,
    /// Who it goes to (WhatsApp id digits).
    pub person_key: String,
    /// The business it is about, if any.
    pub business_id: Option<Uuid>,
    /// What it is about.
    pub kind: NoticeKind,
    /// The subject it was enqueued with (a message id, a payment id), so "already seen" can be
    /// answered for that subject.
    pub supersede_key: String,
}

/// What is true right now about one due notice. The inputs `ss_notices::decide` needs that live
/// outside this ledger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    /// The person agreed to notices.
    pub consent: bool,
    /// The number is on the stop list.
    pub on_stop_list: bool,
    /// Test mode is on, so nothing real goes out.
    pub test_mode: bool,
    /// Meta approved the template for this kind.
    pub template_approved: bool,
    /// The person already saw the subject in the app.
    pub already_seen: bool,
}

/// Consent, the stop list, test mode, "already seen" and template approval, for a whole batch.
///
/// One call per tick, however many notices are due: an implementation answers the batch with
/// set-based queries (one `ANY($1)` probe per source), never one query per notice. It must answer
/// every probe; a missing answer fails the tick before anything is sent.
#[async_trait]
pub trait NoticeFacts: Send + Sync {
    /// The facts for each probed notice, keyed by notice id.
    async fn facts(&self, probes: &[FactsProbe]) -> Result<HashMap<NoticeId, Facts>, PortError>;
}

/// One notice handed to the sender.
///
/// `Debug` is written by hand: the token is a bearer secret (whoever has the link can mark the
/// notice opened), so it and the link are printed as `[redacted]`.
#[derive(Clone, PartialEq, Eq)]
pub struct SendRequest {
    /// The notice.
    pub notice: NoticeId,
    /// Who it goes to (WhatsApp id digits).
    pub person_key: String,
    /// The business it is about, if any.
    pub business_id: Option<Uuid>,
    /// What it is about.
    pub kind: NoticeKind,
    /// The Meta template name.
    pub template: &'static str,
    /// The body values, in the order of the template's variables.
    pub vars: Vec<String>,
    /// The link token: the last part of the link, and the template's button parameter.
    pub token: String,
    /// The whole link, `https://{portal}/n/{token}`.
    pub link: String,
    /// Which real send attempt this is, starting at 1. Waiting for quiet hours, the daily cap or an
    /// earlier notice does not count: only a claim that reaches the sender does.
    pub attempt: i32,
}

impl std::fmt::Debug for SendRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SendRequest")
            .field("notice", &self.notice)
            .field("person_key", &self.person_key)
            .field("business_id", &self.business_id)
            .field("kind", &self.kind)
            .field("template", &self.template)
            .field("vars", &self.vars)
            .field("token", &"[redacted]")
            .field("link", &"[redacted]")
            .field("attempt", &self.attempt)
            .finish()
    }
}

/// What the sender says happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendOutcome {
    /// WhatsApp took it.
    Sent {
        /// The message id WhatsApp gave back, if it did.
        provider_ref: Option<String>,
    },
    /// It did not go and may go later (a rate limit, a server error): try again after this long.
    Retry {
        /// How long to wait.
        after: Duration,
        /// What went wrong, short and with no secret in it.
        error: String,
    },
    /// It will never go, and that is not a failure of ours (an undeliverable number): the row is
    /// skipped with this reason.
    Skip {
        /// A short reason, stored as the skip reason (for example `undeliverable`).
        reason: String,
    },
    /// It failed for good (the attempts ran out).
    Fail {
        /// A short reason, stored as the skip reason of the failed row.
        reason: String,
        /// What went wrong, short and with no secret in it.
        error: String,
    },
}

/// The WhatsApp sender. The next task implements it over the Graph API; tests use a fake.
#[async_trait]
pub trait NoticeSender: Send + Sync {
    /// Send one notice. It decides its own retries within one call and reports the outcome; the
    /// scheduler never calls it twice for one claim.
    async fn send(&self, request: &SendRequest) -> SendOutcome;
}

/// A sent notice, for the Messages thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedNotice {
    /// The notice.
    pub notice: NoticeId,
    /// The business it is about, if any.
    pub business_id: Option<Uuid>,
    /// Who it went to.
    pub person_key: String,
    /// What it was about.
    pub kind: NoticeKind,
    /// The template name.
    pub template: &'static str,
    /// The words it carried, the template body with its values filled in.
    pub body: String,
    /// When it was sent.
    pub sent_at: DateTime<Utc>,
}

/// Tell the Messages thread a notice went out (Phase 2 `ThreadPort::index_notice`, channel
/// `notice`).
///
/// Called after a send, and again on a later tick for any sent notice whose call failed, so it
/// must be idempotent on the notice id.
#[async_trait]
pub trait NoticeIndex: Send + Sync {
    /// Index one sent notice.
    async fn index_notice(&self, notice: &IndexedNotice) -> Result<(), PortError>;
}

/// Everything a scheduler needs besides the database.
#[derive(Clone)]
pub struct NoticeDeps {
    /// The clock every calendar rule reads.
    pub clock: Arc<dyn Clock>,
    /// Consent, the stop list and the rest.
    pub facts: Arc<dyn NoticeFacts>,
    /// The WhatsApp sender.
    pub sender: Arc<dyn NoticeSender>,
    /// The Messages thread.
    pub index: Arc<dyn NoticeIndex>,
    /// The portal host the links point at (`my.example`), without a scheme.
    pub portal_host: String,
}

static INSTALLED: OnceLock<Arc<NoticeDeps>> = OnceLock::new();
static HEALTH: OnceLock<Arc<scheduler::FactsHealth>> = OnceLock::new();

/// Hand the worker its parts. Called once at startup by the task that adapts Phase 2 and the
/// WhatsApp sender. A second call is refused and returns the parts it was given.
pub fn install(deps: Arc<NoticeDeps>) -> Result<(), Arc<NoticeDeps>> {
    INSTALLED.set(deps)
}

/// The clock the scheduler was installed with, read at call time, so the open routes (mounted at
/// startup, before [`install`]) stamp `opened_at` from the same clock that stamped `sent_at`.
/// Before anything is installed it is the real time.
#[derive(Debug, Clone, Copy, Default)]
pub struct InstalledClock;

impl Clock for InstalledClock {
    fn now(&self) -> DateTime<Utc> {
        match INSTALLED.get() {
            Some(deps) => deps.clock.now(),
            None => SystemClock.now(),
        }
    }

    fn now_for(&self, business_id: Uuid) -> DateTime<Utc> {
        match INSTALLED.get() {
            Some(deps) => deps.clock.now_for(business_id),
            None => SystemClock.now(),
        }
    }
}

/// The notice link routes (`GET /n/{token}`, `POST /api/ss/portal/notices/{token}/opened`), when
/// the portal host and the portal app folder are both configured. The one place the relay mounts
/// them (`p3::routes` calls it), so the clock wiring tested here is the one that runs.
pub fn open_routes(ss: &crate::config::SsConfig, pool: PgPool) -> Option<axum::Router> {
    let (host, dir) = (ss.portal_host.clone()?, ss.portal_dir.clone()?);
    Some(open::router(open::OpenState::new(
        pool,
        Arc::new(InstalledClock),
        dir,
        host,
    )))
}

/// The background job: the scheduler tick, every 60 seconds. It does nothing until [`install`]
/// has been called, so a relay with no sender wired sends nothing and loses nothing.
pub fn worker() -> Worker {
    Worker {
        name: "notices.scheduler",
        every: scheduler::TICK,
        tick: Arc::new(|pool: PgPool| {
            Box::pin(async move {
                let Some(deps) = INSTALLED.get() else {
                    return Ok(());
                };
                // One record of how the facts source is doing, for every tick of this process. A
                // fresh process may find an alert an earlier one left open.
                let health =
                    Arc::clone(HEALTH.get_or_init(|| Arc::new(scheduler::FactsHealth::new(true))));
                scheduler::Scheduler::new(pool, Arc::clone(deps))
                    .with_health(health)
                    .tick()
                    .await
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            })
        }),
    }
}

// ---- the rules ----------------------------------------------------------------------------------

/// Why the notice rules could not be read.
#[derive(Debug, thiserror::Error)]
pub enum RulesError {
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    /// A stored value is not the shape the rule needs.
    #[error("setting {key} holds {value}, which is not a {expected}")]
    BadValue {
        /// The setting.
        key: &'static str,
        /// What it holds.
        value: String,
        /// What was expected.
        expected: &'static str,
    },
}

fn int_rule(key: &'static str, value: &Value) -> Result<u32, RulesError> {
    value
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| RulesError::BadValue {
            key,
            value: value.to_string(),
            expected: "whole number",
        })
}

fn time_rule(key: &'static str, value: &Value) -> Result<NaiveTime, RulesError> {
    value
        .as_str()
        .and_then(|s| {
            NaiveTime::parse_from_str(s, "%H:%M")
                .or_else(|_| NaiveTime::parse_from_str(s, "%H:%M:%S"))
                .ok()
        })
        .ok_or_else(|| RulesError::BadValue {
            key,
            value: value.to_string(),
            expected: "time like 18:00",
        })
}

/// One rule's value: what is stored, else the registry default, else `fallback`.
///
/// `notices.max_per_day`, `notices.quiet_from` and `notices.quiet_to` are Phase 2's keys. Until
/// Phase 2's settings are in the registry the key is unknown here and the rule is the one
/// `ss_notices` ships (two a day, quiet from 18:00 to 08:00), which Phase 2 states as its default.
/// Any other failure is an error, never a silent default.
async fn rule_value(
    conn: &mut sqlx::PgConnection,
    key: &'static str,
) -> Result<Option<Value>, RulesError> {
    // The same read as `settings::get`, on the concrete connection: that helper is generic over
    // `sqlx::Acquire`, and a generic acquire future held across an await is not provably `Send`
    // inside the worker's boxed future.
    let Some(def) = registry::def(key) else {
        return Ok(None);
    };
    let stored = buzz_db::ss_settings::latest(conn, key).await?;
    Ok(Some(
        stored.map_or_else(|| def.default.clone(), |(_, value)| value),
    ))
}

/// The four notice rules in force: how many a day, when the quiet hours start and end, and how
/// long to wait after an unopened notice.
pub async fn load_rules(conn: &mut sqlx::PgConnection) -> Result<NoticeRules, RulesError> {
    let mut rules = NoticeRules::default();
    if let Some(v) = rule_value(&mut *conn, "notices.max_per_day").await? {
        rules.max_per_day = int_rule("notices.max_per_day", &v)?;
    }
    if let Some(v) = rule_value(&mut *conn, "notices.quiet_from").await? {
        rules.quiet_from = time_rule("notices.quiet_from", &v)?;
    }
    if let Some(v) = rule_value(&mut *conn, "notices.quiet_to").await? {
        rules.quiet_to = time_rule("notices.quiet_to", &v)?;
    }
    if let Some(v) = rule_value(&mut *conn, "notices.second_after_minutes").await? {
        rules.second_after_minutes = int_rule("notices.second_after_minutes", &v)?;
    }
    Ok(rules)
}

// ---- the Messages line ------------------------------------------------------------------------

/// The columns of a notice the Messages line is worded from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineFacts {
    /// The notice.
    pub notice: NoticeId,
    /// The stored state.
    pub state: String,
    /// When it goes out, for a notice not sent yet.
    pub send_after: DateTime<Utc>,
    /// When it was sent.
    pub sent_at: Option<DateTime<Utc>>,
    /// When it was opened.
    pub opened_at: Option<DateTime<Utc>>,
    /// Why it was skipped or failed.
    pub skip_reason: Option<String>,
    /// Why it is held back.
    pub defer_reason: Option<String>,
}

fn plural(n: i64, unit: &str) -> String {
    if n == 1 {
        format!("{n} {unit}")
    } else {
        format!("{n} {unit}s")
    }
}

/// A span in whole minutes as the board words it: minutes up to an hour, hours up to a day, then
/// days. The board draws "4 minutes", "1 minute", "3 days" and "1 day".
fn span(minutes: i64) -> String {
    if minutes < 60 {
        plural(minutes, "minute")
    } else if minutes < 24 * 60 {
        plural(minutes / 60, "hour")
    } else {
        plural(minutes / (24 * 60), "day")
    }
}

fn why_not_sent(reason: &str) -> &'static str {
    match reason {
        "stop_list" => "This number is on the stop list.",
        "no_consent" => "The owner has not said yes to notices.",
        "test_mode" => "Test mode is on.",
        "template_not_approved" => "The message is not approved by WhatsApp yet.",
        "already_seen" => "The owner already saw it in the app.",
        "daily_cap" => "The owner has had the most notices allowed today.",
        "undeliverable" => "WhatsApp could not deliver it.",
        "interrupted" => "Signal Story stopped while it was being sent.",
        "facts_unavailable" => "Signal Story could not check it in time.",
        _ => "It could not be sent.",
    }
}

fn why_waiting(reason: Option<&str>) -> &'static str {
    match reason {
        Some(defer_reason::QUIET_HOURS) => "It waits for the quiet hours to end.",
        Some(defer_reason::WAITING_FOR_EARLIER) => "It waits after the last notice.",
        Some(defer_reason::DAILY_CAP) => "It waits for tomorrow.",
        _ => "It is waiting.",
    }
}

/// The words of the Messages screen's notice line, from the notice's own columns.
///
/// A sent notice reads "WhatsApp notice sent. Opened after 4 minutes." or "WhatsApp notice sent.
/// Not opened for 3 days." (the board's words). The other states are not drawn on the board, so
/// their wording is new: see the invented copy in the task report. `now` is the Clock's time.
pub fn line_text(facts: &LineFacts, now: DateTime<Utc>) -> String {
    match facts.state.as_str() {
        "sent" => {
            let sent_at = facts.sent_at.unwrap_or(facts.send_after);
            match facts.opened_at {
                Some(opened) => {
                    let minutes = ((opened - sent_at).num_minutes()).max(1);
                    format!("WhatsApp notice sent. Opened after {}.", span(minutes))
                }
                None => {
                    let minutes = (now - sent_at).num_minutes().max(0);
                    if minutes < 60 {
                        "WhatsApp notice sent. Not opened yet.".to_owned()
                    } else {
                        format!("WhatsApp notice sent. Not opened for {}.", span(minutes))
                    }
                }
            }
        }
        "skipped" | "failed" => format!(
            "WhatsApp notice not sent. {}",
            why_not_sent(facts.skip_reason.as_deref().unwrap_or_default())
        ),
        "sending" => "WhatsApp notice is being sent.".to_owned(),
        // pending and deferred
        _ => {
            let at = local(facts.send_after);
            let when = if local_date(facts.send_after) == local_date(now) {
                format!("today at {}", at.format("%H:%M"))
            } else if local_date(facts.send_after) == local_date(now).succ_opt().unwrap_or_default()
            {
                format!("tomorrow at {}", at.format("%H:%M"))
            } else {
                format!("on {} at {}", at.format("%-d %B"), at.format("%H:%M"))
            };
            format!(
                "WhatsApp notice waits. It goes out {when}. {}",
                why_waiting(facts.defer_reason.as_deref())
            )
        }
    }
}

/// One line of a business's notices, newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeLine {
    /// The notice.
    pub notice: NoticeId,
    /// What it is about (`preview_ready`, ...).
    pub kind: String,
    /// The stored state.
    pub state: String,
    /// When the line belongs in the conversation: when it was sent, else when it was made.
    pub at: DateTime<Utc>,
    /// The line, in the board's words.
    pub text: String,
}

/// A business's notice lines, newest first, one page.
///
/// Keyset on `(created_at, id)` over `ss_notices_business_idx`: it reads `limit` rows and stops,
/// whatever the table holds. Pass the last row's `(created_at, id)` as `before` for the next page.
pub async fn lines_for_business(
    pool: &PgPool,
    business_id: Uuid,
    now: DateTime<Utc>,
    before: Option<(DateTime<Utc>, Uuid)>,
    limit: i64,
) -> Result<Vec<NoticeLine>, sqlx::Error> {
    let rows: Vec<LineRow> = sqlx::query_as(
        "SELECT id, kind, state, send_after, sent_at, opened_at, skip_reason, defer_reason, created_at \
         FROM ss_notices \
         WHERE business_id = $1 \
           AND ($2::timestamptz IS NULL OR (created_at, id) < ($2, $3)) \
         ORDER BY created_at DESC, id DESC \
         LIMIT $4",
    )
    .bind(business_id)
    .bind(before.map(|b| b.0))
    .bind(before.map(|b| b.1))
    .bind(limit.clamp(1, 200))
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let facts = LineFacts {
                notice: row.id,
                state: row.state.clone(),
                send_after: row.send_after,
                sent_at: row.sent_at,
                opened_at: row.opened_at,
                skip_reason: row.skip_reason,
                defer_reason: row.defer_reason,
            };
            NoticeLine {
                notice: row.id,
                kind: row.kind,
                state: row.state,
                at: row.sent_at.unwrap_or(row.created_at),
                text: line_text(&facts, now),
            }
        })
        .collect())
}

#[derive(sqlx::FromRow)]
struct LineRow {
    id: Uuid,
    kind: String,
    state: String,
    send_after: DateTime<Utc>,
    sent_at: Option<DateTime<Utc>>,
    opened_at: Option<DateTime<Utc>>,
    skip_reason: Option<String>,
    defer_reason: Option<String>,
    created_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().expect("test instant")
    }

    fn sent(sent: &str, opened: Option<&str>) -> LineFacts {
        LineFacts {
            notice: Uuid::nil(),
            state: "sent".into(),
            send_after: at(sent),
            sent_at: Some(at(sent)),
            opened_at: opened.map(at),
            skip_reason: None,
            defer_reason: None,
        }
    }

    #[test]
    fn kind_keys_round_trip_for_every_kind() {
        for kind in NoticeKind::ALL {
            let key = kind_key(*kind).expect("every kind has a template");
            assert!(!key.starts_with("ss_"), "{key}");
            assert_eq!(parse_kind(key), Some(*kind));
        }
        assert_eq!(parse_kind("preview_ready"), Some(NoticeKind::PreviewReady));
        assert_eq!(parse_kind("nonsense"), None);
    }

    /// The board's own sentences: "Opened after 4 minutes", "Opened after 1 minute", "Not opened
    /// for 3 days" and "Not opened for 1 day".
    #[test]
    fn sent_line_uses_the_boards_words() {
        let now = at("2026-12-10T10:00:00Z");
        assert_eq!(
            line_text(
                &sent("2026-12-10T09:00:00Z", Some("2026-12-10T09:04:10Z")),
                now
            ),
            "WhatsApp notice sent. Opened after 4 minutes."
        );
        assert_eq!(
            line_text(
                &sent("2026-12-10T09:00:00Z", Some("2026-12-10T09:01:00Z")),
                now
            ),
            "WhatsApp notice sent. Opened after 1 minute."
        );
        assert_eq!(
            line_text(&sent("2026-12-07T10:00:00Z", None), now),
            "WhatsApp notice sent. Not opened for 3 days."
        );
        assert_eq!(
            line_text(&sent("2026-12-09T10:00:00Z", None), now),
            "WhatsApp notice sent. Not opened for 1 day."
        );
    }

    #[test]
    fn an_open_in_the_same_minute_reads_as_one_minute_and_never_negative() {
        let now = at("2026-12-10T10:00:00Z");
        for opened in ["2026-12-10T09:00:20Z", "2026-12-10T08:59:59Z"] {
            assert_eq!(
                line_text(&sent("2026-12-10T09:00:00Z", Some(opened)), now),
                "WhatsApp notice sent. Opened after 1 minute."
            );
        }
    }

    #[test]
    fn longer_spans_use_hours_and_days() {
        let now = at("2026-12-10T10:00:00Z");
        assert_eq!(
            line_text(
                &sent("2026-12-10T08:00:00Z", Some("2026-12-10T10:00:00Z")),
                now
            ),
            "WhatsApp notice sent. Opened after 2 hours."
        );
        assert_eq!(
            line_text(&sent("2026-12-10T08:30:00Z", None), now),
            "WhatsApp notice sent. Not opened for 1 hour."
        );
        assert_eq!(
            line_text(&sent("2026-12-10T09:40:00Z", None), now),
            "WhatsApp notice sent. Not opened yet."
        );
    }

    #[test]
    fn a_skip_says_why() {
        let mut facts = sent("2026-12-10T09:00:00Z", None);
        facts.state = "skipped".into();
        facts.sent_at = None;
        facts.skip_reason = Some("stop_list".into());
        assert_eq!(
            line_text(&facts, at("2026-12-10T10:00:00Z")),
            "WhatsApp notice not sent. This number is on the stop list."
        );
    }

    #[test]
    fn a_waiting_notice_says_when_in_johannesburg_time() {
        let mut facts = sent("2026-12-11T06:00:00Z", None);
        facts.state = "deferred".into();
        facts.sent_at = None;
        facts.defer_reason = Some(defer_reason::QUIET_HOURS.into());
        // 06:00 UTC is 08:00 in Johannesburg, and the next Johannesburg day.
        assert_eq!(
            line_text(&facts, at("2026-12-10T17:00:00Z")),
            "WhatsApp notice waits. It goes out tomorrow at 08:00. It waits for the quiet hours to end."
        );
        assert_eq!(
            line_text(&facts, at("2026-12-11T05:00:00Z")),
            "WhatsApp notice waits. It goes out today at 08:00. It waits for the quiet hours to end."
        );
    }

    #[test]
    fn rules_parse_times_and_numbers_and_refuse_other_shapes() {
        assert_eq!(
            time_rule("notices.quiet_from", &Value::String("18:00".into())).unwrap(),
            NaiveTime::from_hms_opt(18, 0, 0).unwrap()
        );
        assert!(time_rule("notices.quiet_from", &Value::String("six".into())).is_err());
        assert!(time_rule("notices.quiet_from", &serde_json::json!(18)).is_err());
        assert_eq!(
            int_rule("notices.max_per_day", &serde_json::json!(3)).unwrap(),
            3
        );
        assert!(int_rule("notices.max_per_day", &serde_json::json!(-1)).is_err());
        assert!(int_rule("notices.max_per_day", &serde_json::json!("2")).is_err());
    }
}
