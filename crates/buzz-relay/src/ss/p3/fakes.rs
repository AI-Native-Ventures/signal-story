//! In-memory fakes of the Phase 3 ports, for tests and for the canary harness.
//!
//! Each fake keeps what a test needs to look at: every call it received, in order, in a
//! [`Recorder`], and the state a real implementation would hold (who is stopped, which jobs are
//! queued, what the clock says). Any fake can be told to fail ([`Recorder::fail_with`]) so a test
//! can prove what Phase 3 does when another phase is down. They are compiled only for tests
//! and with the `test-fakes` feature (the end to end checks build the whole phase over them with
//! [`Fakes::ports`]); the relay binary does not contain them.
//!
//! The fakes never talk to a database or the network. `FakeJobQueue::enqueue` ignores the
//! transaction it is handed.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_trait::async_trait;
use buzz_core::ss::jobs::AgentSlug;
use buzz_core::ss::stage::Cause;
use buzz_core::ss::testmode::{decide, Decision, Effect};
use chrono::{DateTime, Duration, TimeZone, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use super::ports::{
    AddressMode, Author, BuildItBatch, BusinessFacts, BusinessId, BusinessPort, CallbackPort,
    CallbackReason, ClockPort, CommissionPort, CommissionSplit, ConsentSource, Generation,
    GoLivePort, JobId, JobQueuePort, JobScope, MessageId, Msg, NewWebsiteBusiness, NoticeIndex,
    OwnerContact, P3Job, Page, PipelinePort, PipelineStage, PortError, PortResult, Ports,
    StageCursor, StopListPort, StopReason, StopSource, TestModePort, ThreadId, ThreadPort, Viewer,
};
use crate::ss::activity::Actor;

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Records the calls a fake received, and can be told to fail.
#[derive(Debug)]
pub struct Recorder<T> {
    calls: Arc<Mutex<Vec<T>>>,
    fault: Arc<Mutex<Option<String>>>,
}

impl<T> Clone for Recorder<T> {
    fn clone(&self) -> Self {
        Self {
            calls: Arc::clone(&self.calls),
            fault: Arc::clone(&self.fault),
        }
    }
}

impl<T> Default for Recorder<T> {
    fn default() -> Self {
        Self {
            calls: Arc::new(Mutex::new(Vec::new())),
            fault: Arc::new(Mutex::new(None)),
        }
    }
}

impl<T: Clone> Recorder<T> {
    /// Record a call. A failing fake still records the call it refused, then returns the failure.
    pub fn record(&self, call: T) -> PortResult<()> {
        locked(&self.calls).push(call);
        match locked(&self.fault).clone() {
            Some(message) => Err(PortError::Failed(message)),
            None => Ok(()),
        }
    }

    /// Every call so far, oldest first.
    pub fn calls(&self) -> Vec<T> {
        locked(&self.calls).clone()
    }

    /// How many calls so far.
    pub fn len(&self) -> usize {
        locked(&self.calls).len()
    }

    /// Whether nothing has been called yet.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Make every later call fail with `message`.
    pub fn fail_with(&self, message: &str) {
        *locked(&self.fault) = Some(message.to_owned());
    }

    /// Let calls succeed again.
    pub fn recover(&self) {
        *locked(&self.fault) = None;
    }
}

// ---- business -------------------------------------------------------------------------------

/// A call a [`FakeBusiness`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BusinessCall {
    /// `facts`.
    Facts(BusinessId),
    /// `owner`.
    Owner(BusinessId),
    /// `has_notice_consent`.
    HasNoticeConsent(BusinessId),
    /// `record_notice_consent`.
    RecordNoticeConsent(BusinessId, ConsentSource),
    /// `create_from_website`.
    CreateFromWebsite(NewWebsiteBusiness),
    /// `said_build_it_since`.
    SaidBuildItSince(StageCursor),
}

#[derive(Debug, Clone)]
struct BusinessRecord {
    facts: BusinessFacts,
    owner: OwnerContact,
    consent: bool,
}

/// Recording fake of [`BusinessPort`].
#[derive(Debug, Clone, Default)]
pub struct FakeBusiness {
    /// The calls received.
    pub calls: Recorder<BusinessCall>,
    businesses: Arc<Mutex<HashMap<BusinessId, BusinessRecord>>>,
    build_it: Arc<Mutex<Vec<BusinessId>>>,
}

impl FakeBusiness {
    /// Add a business with a name and an owner. Returns its id.
    pub fn add(&self, name: &str, owner_first_name: &str, cell: &str) -> BusinessId {
        let id = Uuid::new_v4();
        let facts = BusinessFacts {
            id,
            name: name.to_owned(),
            industry_id: None,
            business_type_id: None,
            location: None,
            area_key: None,
            public_phone: None,
            email: None,
            website: None,
            language: "en".to_owned(),
            rating_hundredths: None,
            review_count: None,
        };
        let owner = OwnerContact {
            first_name: owner_first_name.to_owned(),
            cell: cell.to_owned(),
            language: "en".to_owned(),
        };
        locked(&self.businesses).insert(
            id,
            BusinessRecord {
                facts,
                owner,
                consent: false,
            },
        );
        id
    }

    /// Say that a business replied "Build it" (the next `said_build_it_since` returns it).
    pub fn say_build_it(&self, id: BusinessId) {
        locked(&self.build_it).push(id);
    }

    /// Give a business a public phone and an address (what the website must show).
    pub fn set_public_details(&self, id: BusinessId, phone: Option<&str>, address: Option<&str>) {
        if let Some(record) = locked(&self.businesses).get_mut(&id) {
            record.facts.public_phone = phone.map(str::to_owned);
            record.facts.location = address.map(str::to_owned);
        }
    }

    /// Whether the business has a notice consent.
    pub fn consent_of(&self, id: BusinessId) -> bool {
        locked(&self.businesses).get(&id).is_some_and(|b| b.consent)
    }
}

#[async_trait]
impl BusinessPort for FakeBusiness {
    async fn facts(&self, id: BusinessId) -> PortResult<BusinessFacts> {
        self.calls.record(BusinessCall::Facts(id))?;
        locked(&self.businesses)
            .get(&id)
            .map(|b| b.facts.clone())
            .ok_or(PortError::NotFound)
    }

    async fn owner(&self, id: BusinessId) -> PortResult<OwnerContact> {
        self.calls.record(BusinessCall::Owner(id))?;
        locked(&self.businesses)
            .get(&id)
            .map(|b| b.owner.clone())
            .ok_or(PortError::NotFound)
    }

    async fn has_notice_consent(&self, id: BusinessId) -> PortResult<bool> {
        self.calls.record(BusinessCall::HasNoticeConsent(id))?;
        locked(&self.businesses)
            .get(&id)
            .map(|b| b.consent)
            .ok_or(PortError::NotFound)
    }

    async fn record_notice_consent(&self, id: BusinessId, source: ConsentSource) -> PortResult<()> {
        self.calls
            .record(BusinessCall::RecordNoticeConsent(id, source))?;
        match locked(&self.businesses).get_mut(&id) {
            Some(b) => {
                b.consent = true;
                Ok(())
            }
            None => Err(PortError::NotFound),
        }
    }

    async fn create_from_website(&self, new: NewWebsiteBusiness) -> PortResult<BusinessId> {
        self.calls
            .record(BusinessCall::CreateFromWebsite(new.clone()))?;
        let id = self.add(&new.business_name, &new.owner_first_name, &new.cell);
        if let Some(b) = locked(&self.businesses).get_mut(&id) {
            b.facts.email = new.email;
            b.facts.language = new.language.clone();
            b.owner.language = new.language;
        }
        Ok(id)
    }

    async fn said_build_it_since(&self, cursor: StageCursor) -> PortResult<BuildItBatch> {
        self.calls.record(BusinessCall::SaidBuildItSince(cursor))?;
        let all = locked(&self.build_it).clone();
        let from = usize::try_from(cursor.0).unwrap_or(0).min(all.len());
        Ok(BuildItBatch {
            businesses: all[from..].to_vec(),
            next: StageCursor(i64::try_from(all.len()).unwrap_or(i64::MAX)),
        })
    }
}

// ---- pipeline -------------------------------------------------------------------------------

/// A call a [`FakePipeline`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineCall {
    /// `move_system`.
    MoveSystem(BusinessId, PipelineStage, Cause),
    /// `close_lost`.
    CloseLost(BusinessId, String),
}

/// Recording fake of [`PipelinePort`].
#[derive(Debug, Clone, Default)]
pub struct FakePipeline {
    /// The calls received.
    pub calls: Recorder<PipelineCall>,
}

#[async_trait]
impl PipelinePort for FakePipeline {
    async fn move_system(
        &self,
        id: BusinessId,
        stage: PipelineStage,
        cause: Cause,
    ) -> PortResult<()> {
        self.calls
            .record(PipelineCall::MoveSystem(id, stage, cause))
    }

    async fn close_lost(&self, id: BusinessId, reason: &str) -> PortResult<()> {
        self.calls
            .record(PipelineCall::CloseLost(id, reason.to_owned()))
    }
}

// ---- stop list ------------------------------------------------------------------------------

/// A call a [`FakeStopList`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopListCall {
    /// `is_stopped`.
    IsStopped(String),
    /// `add`.
    Add(String, StopReason, StopSource),
    /// `clear`.
    Clear(String, StopReason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Entry {
    /// An entry a Phase 3 port call made.
    Port(StopReason),
    /// A stop word or any other entry the port never clears.
    Other,
}

/// Recording fake of [`StopListPort`]. Entries made through `add` are cleared only by `clear`
/// with the same reason; [`FakeStopList::stop_word`] makes one `clear` can never remove.
#[derive(Debug, Clone, Default)]
pub struct FakeStopList {
    /// The calls received.
    pub calls: Recorder<StopListCall>,
    entries: Arc<Mutex<HashMap<String, HashSet<Entry>>>>,
}

impl FakeStopList {
    /// The owner replied Stop: an entry the port never clears.
    pub fn stop_word(&self, cell: &str) {
        locked(&self.entries)
            .entry(cell.to_owned())
            .or_default()
            .insert(Entry::Other);
    }
}

#[async_trait]
impl StopListPort for FakeStopList {
    async fn is_stopped(&self, cell: &str) -> PortResult<bool> {
        self.calls
            .record(StopListCall::IsStopped(cell.to_owned()))?;
        Ok(locked(&self.entries)
            .get(cell)
            .is_some_and(|set| !set.is_empty()))
    }

    async fn add(&self, cell: &str, reason: StopReason, source: StopSource) -> PortResult<()> {
        self.calls
            .record(StopListCall::Add(cell.to_owned(), reason, source))?;
        locked(&self.entries)
            .entry(cell.to_owned())
            .or_default()
            .insert(Entry::Port(reason));
        Ok(())
    }

    async fn clear(&self, cell: &str, reason: StopReason) -> PortResult<()> {
        self.calls
            .record(StopListCall::Clear(cell.to_owned(), reason))?;
        if let Some(set) = locked(&self.entries).get_mut(cell) {
            set.remove(&Entry::Port(reason));
        }
        Ok(())
    }
}

// ---- job queue ------------------------------------------------------------------------------

/// A call a [`FakeJobQueue`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobQueueCall {
    /// `enqueue`.
    Enqueue(P3Job),
    /// `fence`.
    Fence(Uuid, AgentSlug),
    /// `validate_job`.
    ValidateJob(JobId, JobScope),
}

/// A job in a [`FakeJobQueue`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FakeJob {
    /// Its id.
    pub id: JobId,
    /// What it is.
    pub job: P3Job,
    /// Who queued it.
    pub actor: Actor,
    /// True once the test called [`FakeJobQueue::finish`].
    pub finished: bool,
    /// The generation it was claimed under, once claimed.
    pub claimed_generation: Option<Generation>,
}

#[derive(Debug, Default)]
struct QueueState {
    jobs: Vec<FakeJob>,
    fences: HashMap<(Uuid, AgentSlug), Generation>,
    current: HashMap<AgentSlug, Generation>,
}

/// Recording fake of [`JobQueuePort`]. A job is "queued" until the test finishes it; queuing the
/// same work again while it is unfinished returns the same id, as the real queue's dedupe key does.
#[derive(Debug, Clone, Default)]
pub struct FakeJobQueue {
    /// The calls received.
    pub calls: Recorder<JobQueueCall>,
    state: Arc<Mutex<QueueState>>,
}

impl FakeJobQueue {
    /// The unfinished jobs, oldest first.
    pub fn queued(&self) -> Vec<FakeJob> {
        locked(&self.state)
            .jobs
            .iter()
            .filter(|j| !j.finished)
            .cloned()
            .collect()
    }

    /// Every job ever queued, oldest first.
    pub fn all(&self) -> Vec<FakeJob> {
        locked(&self.state).jobs.clone()
    }

    /// Mark a job finished (done or failed: either way it no longer blocks the same work).
    pub fn finish(&self, id: JobId) {
        if let Some(job) = locked(&self.state).jobs.iter_mut().find(|j| j.id == id) {
            job.finished = true;
        }
    }

    /// Say that `computer` holds `agent` at `generation` (and that this is the current one).
    pub fn place(&self, computer: Uuid, agent: AgentSlug, generation: Generation) {
        let mut state = locked(&self.state);
        state.fences.insert((computer, agent), generation);
        state.current.insert(agent, generation);
    }

    /// Say that `agent` moved on to `generation`: every older claim is stale.
    pub fn move_agent(&self, agent: AgentSlug, generation: Generation) {
        let mut state = locked(&self.state);
        state.fences.retain(|(_, a), _| *a != agent);
        state.current.insert(agent, generation);
    }

    /// Queue a job without a transaction (what `enqueue` does, for tests that have no connection).
    /// Work that is already queued and unfinished returns the existing job's id.
    pub fn insert(&self, job: P3Job, actor: &Actor) -> JobId {
        let mut state = locked(&self.state);
        let key = job.dedupe_key();
        if let Some(existing) = state
            .jobs
            .iter()
            .find(|j| !j.finished && j.job.dedupe_key() == key)
        {
            return existing.id;
        }
        let id = Uuid::new_v4();
        state.jobs.push(FakeJob {
            id,
            job,
            actor: actor.clone(),
            finished: false,
            claimed_generation: None,
        });
        id
    }

    /// Record that a computer claimed the job under `generation`.
    pub fn claim(&self, id: JobId, generation: Generation) {
        if let Some(job) = locked(&self.state).jobs.iter_mut().find(|j| j.id == id) {
            job.claimed_generation = Some(generation);
        }
    }
}

#[async_trait]
impl JobQueuePort for FakeJobQueue {
    async fn enqueue(
        &self,
        _tx: &mut PgConnection,
        job: P3Job,
        actor: &Actor,
    ) -> PortResult<JobId> {
        self.calls.record(JobQueueCall::Enqueue(job))?;
        Ok(self.insert(job, actor))
    }

    async fn fence(&self, computer: Uuid, agent: AgentSlug) -> PortResult<Option<Generation>> {
        self.calls.record(JobQueueCall::Fence(computer, agent))?;
        Ok(locked(&self.state).fences.get(&(computer, agent)).copied())
    }

    async fn validate_job(&self, job_id: JobId, scope: JobScope) -> PortResult<Generation> {
        self.calls
            .record(JobQueueCall::ValidateJob(job_id, scope))?;
        let state = locked(&self.state);
        let job = state
            .jobs
            .iter()
            .find(|j| j.id == job_id)
            .ok_or(PortError::NotFound)?;
        if job.job.scope() != scope {
            return Err(PortError::WrongScope);
        }
        let claimed = job.claimed_generation.ok_or(PortError::StaleGeneration)?;
        match state.current.get(&job.job.agent()) {
            Some(current) if *current == claimed => Ok(claimed),
            _ => Err(PortError::StaleGeneration),
        }
    }
}

// ---- threads --------------------------------------------------------------------------------

/// A call a [`FakeThreads`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadsCall {
    /// `thread_for`.
    ThreadFor(BusinessId),
    /// `post`.
    Post(ThreadId, Author, String),
    /// `index_notice`.
    IndexNotice(ThreadId, NoticeIndex),
    /// `list`.
    List(ThreadId, Viewer, Option<MessageId>),
}

/// How many messages `list` returns at most.
const FAKE_PAGE: usize = 50;

#[derive(Debug, Default)]
struct ThreadsState {
    threads: HashMap<BusinessId, ThreadId>,
    messages: HashMap<ThreadId, Vec<Msg>>,
}

/// Recording fake of [`ThreadPort`]. A viewer who is the owner sees every message (the fake has
/// no internal ones); the real adapter filters.
#[derive(Debug, Clone, Default)]
pub struct FakeThreads {
    /// The calls received.
    pub calls: Recorder<ThreadsCall>,
    state: Arc<Mutex<ThreadsState>>,
    clock: Arc<FakeClock>,
}

impl FakeThreads {
    /// A fake that stamps messages with `clock`.
    pub fn with_clock(clock: Arc<FakeClock>) -> Self {
        Self {
            clock,
            ..Self::default()
        }
    }

    /// The messages of a thread, oldest first.
    pub fn messages(&self, thread: ThreadId) -> Vec<Msg> {
        locked(&self.state)
            .messages
            .get(&thread)
            .cloned()
            .unwrap_or_default()
    }

    fn push(&self, thread: ThreadId, author: Author, text: &str, at: DateTime<Utc>) -> MessageId {
        let id = Uuid::new_v4();
        locked(&self.state)
            .messages
            .entry(thread)
            .or_default()
            .push(Msg {
                id,
                author,
                text: text.to_owned(),
                at,
            });
        id
    }
}

#[async_trait]
impl ThreadPort for FakeThreads {
    async fn thread_for(&self, business: BusinessId) -> PortResult<ThreadId> {
        self.calls.record(ThreadsCall::ThreadFor(business))?;
        Ok(*locked(&self.state)
            .threads
            .entry(business)
            .or_insert_with(Uuid::new_v4))
    }

    async fn post(&self, thread: ThreadId, author: Author, text: &str) -> PortResult<MessageId> {
        self.calls
            .record(ThreadsCall::Post(thread, author, text.to_owned()))?;
        Ok(self.push(thread, author, text, self.clock.now_utc()))
    }

    async fn index_notice(&self, thread: ThreadId, notice: NoticeIndex) -> PortResult<MessageId> {
        self.calls
            .record(ThreadsCall::IndexNotice(thread, notice.clone()))?;
        Ok(self.push(thread, Author::System, &notice.text, notice.at))
    }

    async fn list(
        &self,
        thread: ThreadId,
        viewer: Viewer,
        after: Option<MessageId>,
    ) -> PortResult<Page<Msg>> {
        self.calls
            .record(ThreadsCall::List(thread, viewer, after))?;
        let all = self.messages(thread);
        let start = match after {
            Some(id) => all
                .iter()
                .position(|m| m.id == id)
                .map_or(0, |at| at.saturating_add(1)),
            None => 0,
        };
        let rest = &all[start.min(all.len())..];
        Ok(Page {
            items: rest.iter().take(FAKE_PAGE).cloned().collect(),
            more: rest.len() > FAKE_PAGE,
        })
    }
}

// ---- test mode ------------------------------------------------------------------------------

/// A call a [`FakeTestMode`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestModeCall {
    /// The agent that asked.
    pub agent: AgentSlug,
    /// What it wanted to do.
    pub effect: Effect,
}

/// Recording fake of [`TestModePort`]: the real rule (`buzz_core::ss::testmode::decide`) over
/// switches the test sets.
#[derive(Debug, Clone, Default)]
pub struct FakeTestMode {
    /// The calls received.
    pub calls: Recorder<TestModeCall>,
    global: Arc<Mutex<bool>>,
    agents: Arc<Mutex<HashSet<AgentSlug>>>,
}

impl FakeTestMode {
    /// Turn the global switch on or off.
    pub fn set_global(&self, on: bool) {
        *locked(&self.global) = on;
    }

    /// Turn one agent's switch on or off.
    pub fn set_agent(&self, agent: AgentSlug, on: bool) {
        let mut agents = locked(&self.agents);
        if on {
            agents.insert(agent);
        } else {
            agents.remove(&agent);
        }
    }
}

#[async_trait]
impl TestModePort for FakeTestMode {
    async fn decide(&self, agent: AgentSlug, effect: Effect) -> PortResult<Decision> {
        self.calls.record(TestModeCall { agent, effect })?;
        let global = *locked(&self.global);
        let agent_on = locked(&self.agents).contains(&agent);
        Ok(decide(global, agent_on, effect))
    }
}

// ---- clock ----------------------------------------------------------------------------------

/// A [`ClockPort`] a test sets and moves. It starts at 2026-12-10 10:00 UTC. A business can be
/// given its own offset ([`FakeClock::set_business_offset`]), like the Phase 2 test clock.
#[derive(Debug)]
pub struct FakeClock {
    now: Mutex<DateTime<Utc>>,
    offsets: Mutex<HashMap<BusinessId, Duration>>,
}

impl Default for FakeClock {
    fn default() -> Self {
        Self::at(
            Utc.with_ymd_and_hms(2026, 12, 10, 10, 0, 0)
                .single()
                .unwrap_or_default(),
        )
    }
}

impl FakeClock {
    /// A clock showing `now`.
    pub fn at(now: DateTime<Utc>) -> Self {
        Self {
            now: Mutex::new(now),
            offsets: Mutex::new(HashMap::new()),
        }
    }

    /// Run one business `offset` ahead of (or, negative, behind) everyone else.
    pub fn set_business_offset(&self, business: BusinessId, offset: Duration) {
        locked(&self.offsets).insert(business, offset);
    }

    /// Show `now` from here on.
    pub fn set(&self, now: DateTime<Utc>) {
        *locked(&self.now) = now;
    }

    /// Move the clock forward (or back, for a negative duration).
    pub fn advance(&self, by: Duration) {
        let mut now = locked(&self.now);
        *now += by;
    }
}

impl ClockPort for FakeClock {
    fn now_utc(&self) -> DateTime<Utc> {
        *locked(&self.now)
    }

    fn now_for(&self, business_id: BusinessId) -> DateTime<Utc> {
        let offset = locked(&self.offsets)
            .get(&business_id)
            .copied()
            .unwrap_or_else(Duration::zero);
        self.now_utc() + offset
    }
}

// ---- callbacks, go live, commission ---------------------------------------------------------

/// A call a [`FakeCallbacks`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallbackCall {
    /// The business to call.
    pub business: BusinessId,
    /// Why.
    pub why: CallbackReason,
}

/// Recording fake of [`CallbackPort`].
#[derive(Debug, Clone, Default)]
pub struct FakeCallbacks {
    /// The calls received.
    pub calls: Recorder<CallbackCall>,
}

#[async_trait]
impl CallbackPort for FakeCallbacks {
    async fn request(&self, business: BusinessId, why: CallbackReason) -> PortResult<()> {
        self.calls.record(CallbackCall { business, why })
    }
}

/// A call a [`FakeGoLive`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoLiveCall {
    /// The business.
    pub business: BusinessId,
    /// Its website.
    pub website: Uuid,
    /// What the owner chose for their address.
    pub address_mode: AddressMode,
}

/// Recording fake of [`GoLivePort`] (Phase 4 binds the real one in P4-T29).
#[derive(Debug, Clone, Default)]
pub struct FakeGoLive {
    /// The calls received.
    pub calls: Recorder<GoLiveCall>,
}

#[async_trait]
impl GoLivePort for FakeGoLive {
    async fn on_paid(
        &self,
        _tx: &mut PgConnection,
        business: BusinessId,
        website: Uuid,
        address_mode: AddressMode,
    ) -> PortResult<()> {
        self.calls.record(GoLiveCall {
            business,
            website,
            address_mode,
        })
    }
}

/// A call a [`FakeCommission`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommissionCall {
    /// `split_for`.
    SplitFor(Uuid),
    /// `take_back`.
    TakeBack(Uuid),
    /// `on_first_payment`.
    OnFirstPayment(BusinessId, DateTime<Utc>),
    /// `record_link_signup`.
    RecordLinkSignup(BusinessId, String),
}

/// Recording fake of [`CommissionPort`] (Phase 5 implements the real one).
#[derive(Debug, Clone, Default)]
pub struct FakeCommission {
    /// The calls received.
    pub calls: Recorder<CommissionCall>,
    splits: Arc<Mutex<HashMap<Uuid, CommissionSplit>>>,
}

impl FakeCommission {
    /// Make `split_for(payment)` return `split`.
    pub fn set_split(&self, payment: Uuid, split: CommissionSplit) {
        locked(&self.splits).insert(payment, split);
    }
}

#[async_trait]
impl CommissionPort for FakeCommission {
    async fn split_for(&self, payment: Uuid) -> PortResult<Option<CommissionSplit>> {
        self.calls.record(CommissionCall::SplitFor(payment))?;
        Ok(locked(&self.splits).get(&payment).copied())
    }

    async fn take_back(&self, payment: Uuid) -> PortResult<()> {
        self.calls.record(CommissionCall::TakeBack(payment))
    }

    async fn on_first_payment(
        &self,
        _tx: &mut PgConnection,
        business: BusinessId,
        at: DateTime<Utc>,
    ) -> PortResult<()> {
        self.calls
            .record(CommissionCall::OnFirstPayment(business, at))
    }

    async fn record_link_signup(
        &self,
        _tx: &mut PgConnection,
        business: BusinessId,
        slug: &str,
    ) -> PortResult<()> {
        self.calls
            .record(CommissionCall::RecordLinkSignup(business, slug.to_owned()))
    }
}

// ---- all of them ----------------------------------------------------------------------------

/// Every fake, kept so a test can reach each one after handing [`Fakes::ports`] to the code under
/// test.
#[derive(Debug, Clone, Default)]
pub struct Fakes {
    /// Business facts and consents.
    pub business: FakeBusiness,
    /// The pipeline.
    pub pipeline: FakePipeline,
    /// The stop list.
    pub stop_list: FakeStopList,
    /// The job queue.
    pub jobs: FakeJobQueue,
    /// Chat threads.
    pub threads: FakeThreads,
    /// Test mode.
    pub test_mode: FakeTestMode,
    /// The clock.
    pub clock: Arc<FakeClock>,
    /// The call list.
    pub callbacks: FakeCallbacks,
    /// Going live.
    pub go_live: FakeGoLive,
    /// Commission.
    pub commission: FakeCommission,
}

impl Fakes {
    /// A fresh set of fakes. Threads are stamped by the same clock the set holds.
    pub fn new() -> Self {
        let clock = Arc::new(FakeClock::default());
        Self {
            threads: FakeThreads::with_clock(Arc::clone(&clock)),
            clock,
            ..Self::default()
        }
    }

    /// The ports over these fakes.
    pub fn ports(&self) -> Ports {
        Ports {
            business: Arc::new(self.business.clone()),
            pipeline: Arc::new(self.pipeline.clone()),
            stop_list: Arc::new(self.stop_list.clone()),
            jobs: Arc::new(self.jobs.clone()),
            threads: Arc::new(self.threads.clone()),
            test_mode: Arc::new(self.test_mode.clone()),
            clock: Arc::clone(&self.clock) as Arc<dyn ClockPort>,
            callbacks: Arc::new(self.callbacks.clone()),
            go_live: Arc::new(self.go_live.clone()),
            commission: Arc::new(self.commission.clone()),
        }
    }
}

impl Ports {
    /// The ports over a fresh set of fakes. Use [`Fakes::new`] and [`Fakes::ports`] to keep hold
    /// of the fakes.
    pub fn fakes() -> Self {
        Fakes::new().ports()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ss::p3::ports::johannesburg_date;

    #[tokio::test]
    async fn the_stop_list_fake_clears_only_its_own_reason() {
        let list = FakeStopList::default();
        list.add(
            "27821234567",
            StopReason::NotForMePreview,
            StopSource::PreviewButton,
        )
        .await
        .unwrap();
        assert!(list.is_stopped("27821234567").await.unwrap());
        list.clear("27821234567", StopReason::NotForMePreview)
            .await
            .unwrap();
        assert!(!list.is_stopped("27821234567").await.unwrap());

        // A stop word entry stays when the preview entry is cleared (ruling R10).
        list.stop_word("27821234567");
        list.add(
            "27821234567",
            StopReason::NotForMePreview,
            StopSource::PreviewButton,
        )
        .await
        .unwrap();
        list.clear("27821234567", StopReason::NotForMePreview)
            .await
            .unwrap();
        assert!(list.is_stopped("27821234567").await.unwrap());
    }

    #[tokio::test]
    async fn a_failing_fake_records_the_call_and_fails() {
        let pipeline = FakePipeline::default();
        pipeline.calls.fail_with("phase 2 is down");
        let id = Uuid::new_v4();
        let result = pipeline
            .move_system(id, PipelineStage::PreviewSent, Cause::PreviewSent)
            .await;
        assert!(matches!(result, Err(PortError::Failed(m)) if m == "phase 2 is down"));
        assert_eq!(pipeline.calls.len(), 1);
        pipeline.calls.recover();
        assert!(pipeline
            .move_system(id, PipelineStage::PreviewSent, Cause::PreviewSent)
            .await
            .is_ok());
    }

    #[test]
    fn the_clock_is_settable_and_reads_the_johannesburg_date() {
        let clock = FakeClock::at(Utc.with_ymd_and_hms(2026, 12, 24, 21, 30, 0).unwrap());
        // 21:30 UTC is 23:30 in Johannesburg: still the 24th.
        assert_eq!(
            clock.today_johannesburg(),
            chrono::NaiveDate::from_ymd_opt(2026, 12, 24).unwrap()
        );
        clock.advance(Duration::hours(1));
        // 22:30 UTC is 00:30 on the 25th.
        assert_eq!(
            clock.today_johannesburg(),
            chrono::NaiveDate::from_ymd_opt(2026, 12, 25).unwrap()
        );
        assert_eq!(
            johannesburg_date(clock.now_utc()),
            clock.today_johannesburg()
        );
    }

    #[test]
    fn a_business_can_run_ahead_of_the_rest() {
        let clock = FakeClock::at(Utc.with_ymd_and_hms(2026, 12, 10, 10, 0, 0).unwrap());
        let (ahead, plain) = (Uuid::new_v4(), Uuid::new_v4());
        clock.set_business_offset(ahead, Duration::hours(72));
        assert_eq!(clock.now_for(plain), clock.now_utc());
        assert_eq!(clock.now_for(ahead), clock.now_utc() + Duration::hours(72));
        clock.advance(Duration::hours(1));
        assert_eq!(clock.now_for(ahead), clock.now_utc() + Duration::hours(72));
    }

    #[tokio::test]
    async fn the_job_fence_fake_refuses_a_stale_claim() {
        let queue = FakeJobQueue::default();
        let computer = Uuid::new_v4();
        let preview = Uuid::new_v4();
        queue.place(computer, AgentSlug::Designer, Generation(1));
        let job = P3Job::BuildPreview {
            preview_id: preview,
        };
        let id = queue.insert(job, &Actor::system());
        // The same work again is the same job; once finished it is new work.
        assert_eq!(queue.insert(job, &Actor::system()), id);
        let scope = JobScope::Preview(preview);
        queue.claim(id, Generation(1));
        assert_eq!(queue.validate_job(id, scope).await.unwrap(), Generation(1));
        assert!(matches!(
            queue
                .validate_job(id, JobScope::Preview(Uuid::new_v4()))
                .await,
            Err(PortError::WrongScope)
        ));
        queue.move_agent(AgentSlug::Designer, Generation(2));
        assert!(matches!(
            queue.validate_job(id, scope).await,
            Err(PortError::StaleGeneration)
        ));
        queue.finish(id);
        assert_ne!(queue.insert(job, &Actor::system()), id);
    }
}
