//! The ports Phase 3 reaches the other phases through.
//!
//! Phase 3 (preview to payment) is built before the Phase 2 adapters, Phase 4 (going live) and
//! Phase 5 (entrepreneurs) exist as code it may call, and it never reads a Phase 2 table directly.
//! Everything it needs from them is one of the traits below. Phase 3 code is written and tested
//! against the in-memory fakes in [`super::fakes`]; the adapters task (P3-T59) binds the real code
//! behind the same traits, and Phases 4 and 5 bind theirs (`GoLivePort`, `CommissionPort`,
//! `CallbackPort`).
//!
//! A method that writes and must commit together with the caller's own rows takes the caller's
//! connection (`tx`, a `&mut PgConnection` inside a transaction) and commits or rolls back with
//! it. A method that only reads, or that talks to another system, takes none.
//!
//! Names and the ids they carry:
//!
//! * a business is a `Uuid` (Phase 2 `ss_businesses.id`);
//! * a cell number is the digits only, with the country code and no plus sign, exactly as Phase 2
//!   stores `wa_id` (`27821234567`);
//! * time comes from [`ClockPort`] only. Phase 3 never calls `Utc::now()`, so the canary test
//!   clock can prove the calendar gates (the 25th, 72 hours, 08:00) in hours.

use std::fmt;
use std::sync::Arc;

use async_trait::async_trait;
use buzz_core::ss::jobs::AgentSlug;
use buzz_core::ss::stage::Cause;
use buzz_core::ss::testmode::{Decision, Effect};
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::ss::activity::Actor;

/// A business (Phase 2 `ss_businesses.id`).
pub type BusinessId = Uuid;
/// A preview (`ss_previews.id`).
pub type PreviewId = Uuid;
/// A queued job (`ss_agent_jobs.id`).
pub type JobId = Uuid;
/// A business's chat thread.
pub type ThreadId = Uuid;
/// One message in a thread.
pub type MessageId = Uuid;

/// Why a port call failed.
#[derive(Debug, thiserror::Error)]
pub enum PortError {
    /// The other phase (or the fake) refused or was down.
    #[error("{0}")]
    Failed(String),
    /// The thing asked about does not exist.
    #[error("not found")]
    NotFound,
    /// The job's claim is from an older generation: another computer owns the agent now.
    #[error("the claim is stale")]
    StaleGeneration,
    /// The job exists but is not for the thing the call is about.
    #[error("the job is not for this")]
    WrongScope,
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// What a port call returns.
pub type PortResult<T> = Result<T, PortError>;

// ---- BusinessPort ---------------------------------------------------------------------------

/// What the Designer and the site check may know about a business. Never the owner's cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessFacts {
    /// The business.
    pub id: BusinessId,
    /// Its name as the owner trades.
    pub name: String,
    /// The industry id (Phase 2 catalogue), when known.
    pub industry_id: Option<String>,
    /// The business type id, when known.
    pub business_type_id: Option<String>,
    /// Where it is, as a line of text.
    pub location: Option<String>,
    /// The area key (Phase 2), when known.
    pub area_key: Option<String>,
    /// The phone number the business shows the public (not the owner's own cell), digits only.
    pub public_phone: Option<String>,
    /// The public e-mail address, when known.
    pub email: Option<String>,
    /// The website it had before, when it had one.
    pub website: Option<String>,
    /// The language of the owner (`en`).
    pub language: String,
    /// Google rating in hundredths (450 is 4.5), when known.
    pub rating_hundredths: Option<i32>,
    /// How many Google reviews, when known.
    pub review_count: Option<i32>,
}

/// How to reach the owner. The cell never goes to an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerContact {
    /// The owner's first name, for greetings.
    pub first_name: String,
    /// The owner's cell, digits only.
    pub cell: String,
    /// Their language (`en`).
    pub language: String,
}

/// Where a notice consent came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConsentSource {
    /// The owner ticked the WhatsApp box on the pay screen.
    PayScreenTick,
}

/// What a person who starts from a website (the start link or the public start page) gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewWebsiteBusiness {
    /// The business name.
    pub business_name: String,
    /// The owner's first name.
    pub owner_first_name: String,
    /// The owner's cell, digits only.
    pub cell: String,
    /// The owner's e-mail, when given.
    pub email: Option<String>,
    /// The owner's language.
    pub language: String,
    /// The slug of the entrepreneur link they came from, when they came from one.
    pub entrepreneur_slug: Option<String>,
}

/// A place in Phase 2's stage history (the id of the last stage event read).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StageCursor(pub i64);

/// Businesses that said "Build it" since a cursor, and the cursor to ask from next time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildItBatch {
    /// The businesses, oldest first, each once.
    pub businesses: Vec<BusinessId>,
    /// Where to continue.
    pub next: StageCursor,
}

/// Business facts and consents (Phase 2).
#[async_trait]
pub trait BusinessPort: Send + Sync {
    /// What may be shown to the Designer and checked against a site.
    async fn facts(&self, id: BusinessId) -> PortResult<BusinessFacts>;
    /// How to reach the owner.
    async fn owner(&self, id: BusinessId) -> PortResult<OwnerContact>;
    /// Whether the owner agreed to be sent notices.
    async fn has_notice_consent(&self, id: BusinessId) -> PortResult<bool>;
    /// Record that the owner agreed to notices.
    async fn record_notice_consent(&self, id: BusinessId, source: ConsentSource) -> PortResult<()>;
    /// Make a business for someone who started from a website.
    async fn create_from_website(&self, new: NewWebsiteBusiness) -> PortResult<BusinessId>;
    /// Businesses that entered `said_build_it` after `cursor`, for the preview poller.
    async fn said_build_it_since(&self, cursor: StageCursor) -> PortResult<BuildItBatch>;
}

// ---- PipelinePort ---------------------------------------------------------------------------

/// The only stages Phase 3 moves a business into (ruling R20). Website live is a website state,
/// not a pipeline stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PipelineStage {
    /// The preview was sent.
    PreviewSent,
    /// The owner opened the preview and has not paid.
    OpenedNotPaying,
    /// A payment was confirmed.
    Paying,
}

/// The Phase 2 stage machine.
#[async_trait]
pub trait PipelinePort: Send + Sync {
    /// Move a business to a stage as the system, for `cause`.
    async fn move_system(
        &self,
        id: BusinessId,
        stage: PipelineStage,
        cause: Cause,
    ) -> PortResult<()>;
    /// Close a business as lost.
    async fn close_lost(&self, id: BusinessId, reason: &str) -> PortResult<()>;
}

// ---- StopListPort ---------------------------------------------------------------------------

/// Why a number is on the stop list, for the entries Phase 3 writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopReason {
    /// The owner pressed "not for me" on the preview.
    NotForMePreview,
}

/// Who put the number there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopSource {
    /// The preview's "not for me" button.
    PreviewButton,
}

/// The Phase 2 stop list.
#[async_trait]
pub trait StopListPort: Send + Sync {
    /// Whether notices to this cell must not be sent.
    async fn is_stopped(&self, cell: &str) -> PortResult<bool>;
    /// Put a cell on the list.
    async fn add(&self, cell: &str, reason: StopReason, source: StopSource) -> PortResult<()>;
    /// Take off only the entry made for `reason` (a stop word entry is never cleared this way).
    async fn clear(&self, cell: &str, reason: StopReason) -> PortResult<()>;
}

// ---- JobQueuePort ---------------------------------------------------------------------------

/// A job Phase 3 puts on the Mac queue. A closed list, and ids only (Phase 2's rule): the owner's
/// words and listing text are read by the agent through job-scoped tool endpoints, inside a fenced
/// untrusted block, never carried here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum P3Job {
    /// The Designer builds a preview.
    BuildPreview {
        /// The preview.
        preview_id: PreviewId,
    },
    /// The Designer changes a preview after the owner asked.
    ChangePreview {
        /// The preview.
        preview_id: PreviewId,
        /// The change ask.
        ask_id: Uuid,
    },
    /// Support answers the owner in the chat.
    AnswerOwner {
        /// The thread.
        thread_id: ThreadId,
        /// The message to answer.
        message_id: MessageId,
    },
    /// The Bookkeeper checks a payment.
    ReviewPayment {
        /// The payment.
        payment_id: Uuid,
    },
}

impl P3Job {
    /// The agent that runs this job.
    pub fn agent(self) -> AgentSlug {
        match self {
            P3Job::BuildPreview { .. } | P3Job::ChangePreview { .. } => AgentSlug::Designer,
            P3Job::AnswerOwner { .. } => AgentSlug::Support,
            P3Job::ReviewPayment { .. } => AgentSlug::Bookkeeper,
        }
    }

    /// The job type name stored in `ss_agent_jobs.job_type`.
    pub fn job_type(self) -> &'static str {
        match self {
            P3Job::BuildPreview { .. } => "designer_build_preview",
            P3Job::ChangePreview { .. } => "designer_change_preview",
            P3Job::AnswerOwner { .. } => "support_answer_owner",
            P3Job::ReviewPayment { .. } => "bookkeeper_review_payment",
        }
    }

    /// The same work is queued once: while a job with this key is still queued or running, queuing
    /// it again returns the job that is already there.
    pub fn dedupe_key(self) -> String {
        match self {
            P3Job::BuildPreview { preview_id } => format!("p3:build_preview:{preview_id}"),
            P3Job::ChangePreview { preview_id, ask_id } => {
                format!("p3:change_preview:{preview_id}:{ask_id}")
            }
            P3Job::AnswerOwner {
                thread_id,
                message_id,
            } => format!("p3:answer_owner:{thread_id}:{message_id}"),
            P3Job::ReviewPayment { payment_id } => format!("p3:review_payment:{payment_id}"),
        }
    }

    /// What the job may touch: the agent's tools check it.
    pub fn scope(self) -> JobScope {
        match self {
            P3Job::BuildPreview { preview_id } | P3Job::ChangePreview { preview_id, .. } => {
                JobScope::Preview(preview_id)
            }
            P3Job::AnswerOwner { thread_id, .. } => JobScope::Thread(thread_id),
            P3Job::ReviewPayment { payment_id } => JobScope::Payment(payment_id),
        }
    }
}

/// The one thing a job may touch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobScope {
    /// One preview.
    Preview(PreviewId),
    /// One chat thread.
    Thread(ThreadId),
    /// One payment.
    Payment(Uuid),
}

/// The fence number of an agent's placement. A claim made under an older generation is stale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Generation(pub i64);

/// The Mac job queue (Phase 2) and the takeover fence (P3-T32).
#[async_trait]
pub trait JobQueuePort: Send + Sync {
    /// Queue a job in the caller's transaction. Queuing work that is already queued or running
    /// returns the existing job's id.
    async fn enqueue(&self, tx: &mut PgConnection, job: P3Job, actor: &Actor) -> PortResult<JobId>;
    /// The generation `computer` holds for `agent` now, or `None` when the agent is placed
    /// elsewhere.
    async fn fence(&self, computer: Uuid, agent: AgentSlug) -> PortResult<Option<Generation>>;
    /// Check a job's claim for an agent tool call: the job exists, is for this scope and the
    /// generation it was claimed under is still current. Returns that generation.
    async fn validate_job(&self, job_id: JobId, scope: JobScope) -> PortResult<Generation>;
}

// ---- ThreadPort -----------------------------------------------------------------------------

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Author {
    /// The business owner.
    Owner,
    /// An admin.
    Admin(Uuid),
    /// An agent.
    Agent(AgentSlug),
    /// The system (a notice).
    System,
}

/// Who is reading a thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Viewer {
    /// The owner: sees owner, admin and agent messages, never internal ones.
    Owner,
    /// An admin: sees everything.
    Admin,
}

/// One message as a viewer sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Msg {
    /// The message id.
    pub id: MessageId,
    /// Who wrote it.
    pub author: Author,
    /// What they wrote: text, never run.
    pub text: String,
    /// When.
    pub at: DateTime<Utc>,
}

/// A page of a list, oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page<T> {
    /// The items.
    pub items: Vec<T>,
    /// True when more follow the last item.
    pub more: bool,
}

/// A notice that went to the owner, to be shown in their thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoticeIndex {
    /// The template that was sent.
    pub template_name: String,
    /// The text the owner got.
    pub text: String,
    /// When it was sent.
    pub at: DateTime<Utc>,
}

/// One chat thread per business (Phase 2 threads).
#[async_trait]
pub trait ThreadPort: Send + Sync {
    /// The thread of a business, made on first use.
    async fn thread_for(&self, business: BusinessId) -> PortResult<ThreadId>;
    /// Add a message.
    async fn post(&self, thread: ThreadId, author: Author, text: &str) -> PortResult<MessageId>;
    /// Show a sent notice in the thread.
    async fn index_notice(&self, thread: ThreadId, notice: NoticeIndex) -> PortResult<MessageId>;
    /// Messages after `after` (or from the start), at most one page.
    async fn list(
        &self,
        thread: ThreadId,
        viewer: Viewer,
        after: Option<MessageId>,
    ) -> PortResult<Page<Msg>>;
}

// ---- TestModePort, ClockPort ----------------------------------------------------------------

/// Test mode (Phase 2 `testmode::decide`): do the work for real, or pretend.
#[async_trait]
pub trait TestModePort: Send + Sync {
    /// Whether `agent` may really do `effect` now.
    async fn decide(&self, agent: AgentSlug, effect: Effect) -> PortResult<Decision>;
}

/// The calendar date in Johannesburg at `now`: the one Johannesburg date rule of the codebase
/// (`ss_billing`, chrono-tz Africa/Johannesburg), re-exported so Phase 3 has no copy of it.
pub use ss_billing::johannesburg_date;

/// The time (Phase 2 `Clock`): the only place Phase 3 reads it. The fake is settable.
///
/// Anything that belongs to one business (a preview's events, a link's creation time, an outbox
/// row's retry time, a row's `created_at`) reads [`ClockPort::now_for`], so a canary test offset
/// set for one business moves only that business. [`ClockPort::now_utc`] is for work that belongs
/// to no business.
pub trait ClockPort: Send + Sync {
    /// The time now, UTC, with no business in mind.
    fn now_utc(&self) -> DateTime<Utc>;
    /// The time now for one business: the Phase 2 clock's `now_for`, which adds that business's
    /// test offset (if any) to the global one.
    fn now_for(&self, business_id: BusinessId) -> DateTime<Utc>;
    /// Today's date in Johannesburg.
    fn today_johannesburg(&self) -> NaiveDate {
        johannesburg_date(self.now_utc())
    }
}

/// The real [`ClockPort`]: the Phase 2 [`buzz_core::ss::clock::Clock`] (the system clock in
/// production, the test clock with its per-business offsets on dev and canary), passed straight
/// through.
#[derive(Clone)]
pub struct Phase2Clock(pub Arc<dyn buzz_core::ss::clock::Clock>);

impl fmt::Debug for Phase2Clock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Phase2Clock")
    }
}

impl ClockPort for Phase2Clock {
    fn now_utc(&self) -> DateTime<Utc> {
        self.0.now()
    }

    fn now_for(&self, business_id: BusinessId) -> DateTime<Utc> {
        self.0.now_for(business_id)
    }
}

// ---- CallbackPort, GoLivePort, CommissionPort -----------------------------------------------

/// Why a person should call the owner back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallbackReason {
    /// The owner asked to be called.
    OwnerRequested,
    /// Support handed the chat to a person.
    SupportHandoff,
}

/// The Phase 5 call list (maps to `calls::request_person`).
#[async_trait]
pub trait CallbackPort: Send + Sync {
    /// Ask for a person to call this business.
    async fn request(&self, business: BusinessId, why: CallbackReason) -> PortResult<()>;
}

/// What the owner chose for their web address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddressMode {
    /// A Signal Story address (`{slug}.signalstory.co.za`).
    SignalStoryAddress,
    /// An address the owner already has.
    OwnAddress,
    /// The owner wants help with an address.
    NeedsHelp,
}

/// Going live after the first payment (Phase 4 `golive::on_paid`).
#[async_trait]
pub trait GoLivePort: Send + Sync {
    /// The business paid: start going live, in the payment's transaction.
    async fn on_paid(
        &self,
        tx: &mut PgConnection,
        business: BusinessId,
        website: Uuid,
        address_mode: AddressMode,
    ) -> PortResult<()>;
}

/// The commission split of a payment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommissionSplit {
    /// The entrepreneur who earns it.
    pub entrepreneur_id: Uuid,
    /// Their share, whole cents.
    pub cents: i64,
}

/// Commission (Phase 5).
#[async_trait]
pub trait CommissionPort: Send + Sync {
    /// The split for a payment, or `None` when no entrepreneur earns on it.
    async fn split_for(&self, payment: Uuid) -> PortResult<Option<CommissionSplit>>;
    /// Take back the commission of a refunded payment.
    async fn take_back(&self, payment: Uuid) -> PortResult<()>;
    /// The business made its first payment, in the payment's transaction.
    async fn on_first_payment(
        &self,
        tx: &mut PgConnection,
        business: BusinessId,
        at: DateTime<Utc>,
    ) -> PortResult<()>;
    /// The business signed up through an entrepreneur's link, in the signup's transaction.
    async fn record_link_signup(
        &self,
        tx: &mut PgConnection,
        business: BusinessId,
        slug: &str,
    ) -> PortResult<()>;
}

// NoticeKindsPort: none. Phases 4 and 5 add NoticeKind variants and TEMPLATES rows in
// crates/ss-notices (ruling M12), so Phase 3 has no port for them.

// ---- all of them ----------------------------------------------------------------------------

/// Every port, shared. Built once at startup: [`Ports::fakes`] over the fakes, and the adapters
/// task builds the real one.
#[derive(Clone)]
pub struct Ports {
    /// Business facts and consents.
    pub business: Arc<dyn BusinessPort>,
    /// The pipeline.
    pub pipeline: Arc<dyn PipelinePort>,
    /// The stop list.
    pub stop_list: Arc<dyn StopListPort>,
    /// The job queue and fence.
    pub jobs: Arc<dyn JobQueuePort>,
    /// Chat threads.
    pub threads: Arc<dyn ThreadPort>,
    /// Test mode.
    pub test_mode: Arc<dyn TestModePort>,
    /// The clock.
    pub clock: Arc<dyn ClockPort>,
    /// The call list.
    pub callbacks: Arc<dyn CallbackPort>,
    /// Going live.
    pub go_live: Arc<dyn GoLivePort>,
    /// Commission.
    pub commission: Arc<dyn CommissionPort>,
}

impl fmt::Debug for Ports {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ports").finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use buzz_core::ss::clock::{SystemClock, TestClock, TestClockAllowed};
    use chrono::Duration;

    use super::*;

    fn close(a: DateTime<Utc>, b: DateTime<Utc>) -> bool {
        (a - b).num_milliseconds().abs() < 1000
    }

    /// R140: the port is the Phase 2 clock: a business offset on the test clock reaches
    /// `now_for`, other businesses and `now_utc` keep the global time, and the system clock
    /// ignores every offset.
    #[test]
    fn the_phase_2_clock_passes_business_offsets_through() {
        let allowed = TestClockAllowed::check(Some("dev"), Some("1"))
            .expect("dev allows the test clock")
            .expect("requested");
        let (ahead, plain) = (Uuid::new_v4(), Uuid::new_v4());
        let test_clock = TestClock::new(allowed)
            .with_global(60)
            .with_business(ahead, 72 * 3600);
        let port = Phase2Clock(Arc::new(test_clock));
        let real = Utc::now();
        assert!(close(port.now_utc(), real + Duration::seconds(60)));
        assert!(close(port.now_for(plain), real + Duration::seconds(60)));
        assert!(close(
            port.now_for(ahead),
            real + Duration::seconds(60 + 72 * 3600)
        ));

        let system = Phase2Clock(Arc::new(SystemClock));
        assert!(close(system.now_for(ahead), Utc::now()));
    }

    #[test]
    fn the_johannesburg_date_is_the_shared_rule() {
        // 22:30 UTC is 00:30 the next day in Johannesburg.
        let at = chrono::TimeZone::with_ymd_and_hms(&Utc, 2026, 12, 24, 22, 30, 0)
            .single()
            .expect("a valid time");
        assert_eq!(
            johannesburg_date(at),
            NaiveDate::from_ymd_opt(2026, 12, 25).expect("a valid date")
        );
        assert_eq!(johannesburg_date(at), ss_billing::johannesburg_date(at));
    }
}
