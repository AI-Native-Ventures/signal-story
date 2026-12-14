//! The ports Phase 5 reaches other phases through, each with a recording fake.
//!
//! Phase 5 merges before Phases 2, 3 and 4 do, so nothing here calls their code. Each thing this
//! phase needs from them is a trait; every Phase 5 task is tested against the fake of that trait,
//! and a small adapter that implements the trait over the real code lands with the phase that owns
//! it (Task 36 for the read facts, the WIRE tasks for the rest).
//!
//! Methods that write take the caller's connection (`&mut PgConnection`) so a port call joins the
//! caller's transaction and commits or rolls back with it. Methods that only read take nothing.
//!
//! A fake records every call, in order, in a [`Recorder`], and can be told to fail
//! ([`Recorder::fail_with`]) so a test can prove what a task does when another phase is down.
//! The fakes are ordinary code, not test-only, so the end to end tests and the canary harness can
//! build the whole phase over them with [`Ports::fakes`].

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use sqlx::PgConnection;
use uuid::Uuid;

use buzz_core::ss_entrepreneurs::call_rules;
use buzz_core::ss_entrepreneurs::commission::BillingItem;

/// Why a port call failed.
#[derive(Debug, thiserror::Error)]
pub enum PortError {
    /// The other phase (or the fake) refused or was down.
    #[error("{0}")]
    Failed(String),
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// What a port call returns.
pub type PortResult<T> = Result<T, PortError>;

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
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(call);
        match self
            .fault
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            Some(message) => Err(PortError::Failed(message)),
            None => Ok(()),
        }
    }

    /// Every call so far, oldest first.
    pub fn calls(&self) -> Vec<T> {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// How many calls so far.
    pub fn len(&self) -> usize {
        self.calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }

    /// Whether nothing has been called yet.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Make every later call fail with `message`.
    pub fn fail_with(&self, message: &str) {
        *self.fault.lock().unwrap_or_else(PoisonError::into_inner) = Some(message.to_owned());
    }

    /// Let calls succeed again.
    pub fn recover(&self) {
        *self.fault.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

// ---- threads -------------------------------------------------------------------------------

/// One message in a business's chat thread, as an entrepreneur sees it. Phone numbers are
/// already stripped by Phase 2 (and again by Task 32 on the way in and out).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadMessage {
    /// The message id.
    pub id: Uuid,
    /// True when the owner wrote it, false when a person or agent on our side did.
    pub from_owner: bool,
    /// The text.
    pub text: String,
    /// When it was sent.
    pub at: DateTime<Utc>,
}

/// A business's chat thread as one entrepreneur may see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadView {
    /// The business.
    pub business_id: Uuid,
    /// The messages, oldest first.
    pub messages: Vec<ThreadMessage>,
}

/// Chat with a business's owner, as an entrepreneur (Phase 2 threads).
#[async_trait]
pub trait ThreadsPort: Send + Sync {
    /// Make an entrepreneur a participant of a business's thread (Phase 2
    /// `threads::add_participant`, kind `entrepreneur`).
    async fn add_participant(
        &self,
        conn: &mut PgConnection,
        business_id: Uuid,
        entrepreneur_id: Uuid,
        added_by: Option<Uuid>,
    ) -> PortResult<()>;

    /// Remove an entrepreneur from a business's thread.
    async fn remove_participant(
        &self,
        conn: &mut PgConnection,
        business_id: Uuid,
        entrepreneur_id: Uuid,
    ) -> PortResult<()>;

    /// The thread as this entrepreneur may see it. `None` when they are not a participant (the
    /// route answers 404, never 403, so a stranger learns nothing).
    async fn view(
        &self,
        business_id: Uuid,
        entrepreneur_id: Uuid,
    ) -> PortResult<Option<ThreadView>>;

    /// Post a message as this entrepreneur (custodial signing happens inside Phase 2).
    async fn post(
        &self,
        business_id: Uuid,
        entrepreneur_id: Uuid,
        text: &str,
    ) -> PortResult<ThreadMessage>;
}

/// A call a [`FakeThreads`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadsCall {
    /// `add_participant`.
    AddParticipant {
        /// The business.
        business_id: Uuid,
        /// The entrepreneur.
        entrepreneur_id: Uuid,
        /// Who added them.
        added_by: Option<Uuid>,
    },
    /// `remove_participant`.
    RemoveParticipant {
        /// The business.
        business_id: Uuid,
        /// The entrepreneur.
        entrepreneur_id: Uuid,
    },
    /// `view`.
    View {
        /// The business.
        business_id: Uuid,
        /// The entrepreneur.
        entrepreneur_id: Uuid,
    },
    /// `post`.
    Post {
        /// The business.
        business_id: Uuid,
        /// The entrepreneur.
        entrepreneur_id: Uuid,
        /// What they said.
        text: String,
    },
}

/// Recording fake of [`ThreadsPort`]. Participants added through it can read the thread set with
/// [`FakeThreads::set_messages`]; anyone else gets `None`.
#[derive(Debug, Clone, Default)]
pub struct FakeThreads {
    /// The calls received.
    pub calls: Recorder<ThreadsCall>,
    participants: Arc<Mutex<HashSet<(Uuid, Uuid)>>>,
    messages: Arc<Mutex<HashMap<Uuid, Vec<ThreadMessage>>>>,
}

impl FakeThreads {
    /// The messages a business's thread holds.
    pub fn set_messages(&self, business_id: Uuid, messages: Vec<ThreadMessage>) {
        self.messages
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(business_id, messages);
    }
}

#[async_trait]
impl ThreadsPort for FakeThreads {
    async fn add_participant(
        &self,
        _conn: &mut PgConnection,
        business_id: Uuid,
        entrepreneur_id: Uuid,
        added_by: Option<Uuid>,
    ) -> PortResult<()> {
        self.calls.record(ThreadsCall::AddParticipant {
            business_id,
            entrepreneur_id,
            added_by,
        })?;
        self.participants
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((business_id, entrepreneur_id));
        Ok(())
    }

    async fn remove_participant(
        &self,
        _conn: &mut PgConnection,
        business_id: Uuid,
        entrepreneur_id: Uuid,
    ) -> PortResult<()> {
        self.calls.record(ThreadsCall::RemoveParticipant {
            business_id,
            entrepreneur_id,
        })?;
        self.participants
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&(business_id, entrepreneur_id));
        Ok(())
    }

    async fn view(
        &self,
        business_id: Uuid,
        entrepreneur_id: Uuid,
    ) -> PortResult<Option<ThreadView>> {
        self.calls.record(ThreadsCall::View {
            business_id,
            entrepreneur_id,
        })?;
        if !self
            .participants
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&(business_id, entrepreneur_id))
        {
            return Ok(None);
        }
        let messages = self
            .messages
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&business_id)
            .cloned()
            .unwrap_or_default();
        Ok(Some(ThreadView {
            business_id,
            messages,
        }))
    }

    async fn post(
        &self,
        business_id: Uuid,
        entrepreneur_id: Uuid,
        text: &str,
    ) -> PortResult<ThreadMessage> {
        self.calls.record(ThreadsCall::Post {
            business_id,
            entrepreneur_id,
            text: text.to_owned(),
        })?;
        Ok(ThreadMessage {
            id: Uuid::new_v4(),
            from_owner: false,
            text: text.to_owned(),
            at: DateTime::<Utc>::UNIX_EPOCH,
        })
    }
}

// ---- pipeline ------------------------------------------------------------------------------

/// A business an entrepreneur brings in, to become a lead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewLead {
    /// Who brings it in.
    pub entrepreneur_id: Uuid,
    /// The business's name.
    pub business_name: String,
    /// The owner's name, when known.
    pub owner_name: Option<String>,
    /// The owner's WhatsApp number (E.164).
    pub cell: String,
    /// Where the business is.
    pub area: Option<String>,
}

/// Write to the pipeline (Phase 2 `ss_businesses`, `pipeline::move_in_tx`).
#[async_trait]
pub trait PipelinePort: Send + Sync {
    /// Create a lead from an entrepreneur and return the new business's id.
    async fn create_lead(&self, conn: &mut PgConnection, lead: NewLead) -> PortResult<Uuid>;

    /// Move a business to `lost`.
    async fn mark_lost(
        &self,
        conn: &mut PgConnection,
        business_id: Uuid,
        reason: &str,
    ) -> PortResult<()>;
}

/// A call a [`FakePipeline`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineCall {
    /// `create_lead`, with the id it returned.
    CreateLead {
        /// The lead.
        lead: NewLead,
        /// The business id the fake made up.
        created: Uuid,
    },
    /// `mark_lost`.
    MarkLost {
        /// The business.
        business_id: Uuid,
        /// Why.
        reason: String,
    },
}

/// Recording fake of [`PipelinePort`].
#[derive(Debug, Clone, Default)]
pub struct FakePipeline {
    /// The calls received.
    pub calls: Recorder<PipelineCall>,
}

#[async_trait]
impl PipelinePort for FakePipeline {
    async fn create_lead(&self, _conn: &mut PgConnection, lead: NewLead) -> PortResult<Uuid> {
        let created = Uuid::new_v4();
        self.calls
            .record(PipelineCall::CreateLead { lead, created })?;
        Ok(created)
    }

    async fn mark_lost(
        &self,
        _conn: &mut PgConnection,
        business_id: Uuid,
        reason: &str,
    ) -> PortResult<()> {
        self.calls.record(PipelineCall::MarkLost {
            business_id,
            reason: reason.to_owned(),
        })
    }
}

/// A business that has gone quiet, with why and what we know of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuietBusiness {
    /// The business.
    pub business_id: Uuid,
    /// Why it is due a call.
    pub reason: call_rules::Reason,
    /// The times the rule used.
    pub timeline: call_rules::Business,
}

/// Read the pipeline (Phase 2 `ss_stage_events`, Phase 3 previews).
#[async_trait]
pub trait PipelineFacts: Send + Sync {
    /// Businesses due a call as of `now`: offers unanswered for `ignored_hours`, previews not
    /// opened or not paid, owners who asked for a person. At most `limit`, oldest first.
    async fn quiet(
        &self,
        now: DateTime<Utc>,
        ignored_hours: i64,
        limit: i64,
    ) -> PortResult<Vec<QuietBusiness>>;

    /// What we know of one business: offer, preview, open and paid times.
    async fn timeline(&self, business_id: Uuid) -> PortResult<Option<call_rules::Business>>;
}

/// A call a [`FakePipelineFacts`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipelineFactsCall {
    /// `quiet`.
    Quiet {
        /// The time asked about.
        now: DateTime<Utc>,
        /// The ignored-hours setting passed in.
        ignored_hours: i64,
        /// The page size.
        limit: i64,
    },
    /// `timeline`.
    Timeline {
        /// The business.
        business_id: Uuid,
    },
}

/// Recording fake of [`PipelineFacts`]: answers with what the test set.
#[derive(Debug, Clone, Default)]
pub struct FakePipelineFacts {
    /// The calls received.
    pub calls: Recorder<PipelineFactsCall>,
    quiet: Arc<Mutex<Vec<QuietBusiness>>>,
    timelines: Arc<Mutex<HashMap<Uuid, call_rules::Business>>>,
}

impl FakePipelineFacts {
    /// The businesses `quiet` answers with.
    pub fn set_quiet(&self, quiet: Vec<QuietBusiness>) {
        *self.quiet.lock().unwrap_or_else(PoisonError::into_inner) = quiet;
    }

    /// What `timeline` answers for one business.
    pub fn set_timeline(&self, business_id: Uuid, timeline: call_rules::Business) {
        self.timelines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(business_id, timeline);
    }
}

#[async_trait]
impl PipelineFacts for FakePipelineFacts {
    async fn quiet(
        &self,
        now: DateTime<Utc>,
        ignored_hours: i64,
        limit: i64,
    ) -> PortResult<Vec<QuietBusiness>> {
        self.calls.record(PipelineFactsCall::Quiet {
            now,
            ignored_hours,
            limit,
        })?;
        let all = self
            .quiet
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        Ok(all
            .into_iter()
            .take(usize::try_from(limit).unwrap_or(0))
            .collect())
    }

    async fn timeline(&self, business_id: Uuid) -> PortResult<Option<call_rules::Business>> {
        self.calls
            .record(PipelineFactsCall::Timeline { business_id })?;
        Ok(self
            .timelines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&business_id)
            .copied())
    }
}

// ---- stop list -----------------------------------------------------------------------------

/// The stop list: numbers we never message (Phase 2).
#[async_trait]
pub trait StopListPort: Send + Sync {
    /// Put a number on the stop list.
    async fn add(&self, conn: &mut PgConnection, cell: &str, reason: &str) -> PortResult<()>;

    /// Whether a number is on the stop list.
    async fn is_stopped(&self, cell: &str) -> PortResult<bool>;
}

/// A call a [`FakeStopList`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopListCall {
    /// `add`.
    Add {
        /// The number.
        cell: String,
        /// Why.
        reason: String,
    },
    /// `is_stopped`.
    IsStopped {
        /// The number.
        cell: String,
    },
}

/// Recording fake of [`StopListPort`]: a number added through it is stopped.
#[derive(Debug, Clone, Default)]
pub struct FakeStopList {
    /// The calls received.
    pub calls: Recorder<StopListCall>,
    stopped: Arc<Mutex<HashSet<String>>>,
}

#[async_trait]
impl StopListPort for FakeStopList {
    async fn add(&self, _conn: &mut PgConnection, cell: &str, reason: &str) -> PortResult<()> {
        self.calls.record(StopListCall::Add {
            cell: cell.to_owned(),
            reason: reason.to_owned(),
        })?;
        self.stopped
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(cell.to_owned());
        Ok(())
    }

    async fn is_stopped(&self, cell: &str) -> PortResult<bool> {
        self.calls.record(StopListCall::IsStopped {
            cell: cell.to_owned(),
        })?;
        Ok(self
            .stopped
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(cell))
    }
}

// ---- pay link ------------------------------------------------------------------------------

/// What sending the pay link did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PayLinkSent {
    /// When the link went to the owner.
    pub sent_at: DateTime<Utc>,
}

/// Send a business the link to start paying (Phase 3 client portal start and billing).
#[async_trait]
pub trait PayLinkPort: Send + Sync {
    /// Send the pay link to a business's owner on behalf of an entrepreneur.
    async fn send(
        &self,
        conn: &mut PgConnection,
        business_id: Uuid,
        by_entrepreneur: Uuid,
    ) -> PortResult<PayLinkSent>;
}

/// A call a [`FakePayLink`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PayLinkCall {
    /// The business.
    pub business_id: Uuid,
    /// Who sent it.
    pub by_entrepreneur: Uuid,
}

/// Recording fake of [`PayLinkPort`]. It answers with the time set by [`FakePayLink::set_sent_at`]
/// (the Unix epoch until then): fakes never read the system clock.
#[derive(Debug, Clone, Default)]
pub struct FakePayLink {
    /// The calls received.
    pub calls: Recorder<PayLinkCall>,
    sent_at: Arc<Mutex<Option<DateTime<Utc>>>>,
}

impl FakePayLink {
    /// The time `send` reports.
    pub fn set_sent_at(&self, at: DateTime<Utc>) {
        *self.sent_at.lock().unwrap_or_else(PoisonError::into_inner) = Some(at);
    }
}

#[async_trait]
impl PayLinkPort for FakePayLink {
    async fn send(
        &self,
        _conn: &mut PgConnection,
        business_id: Uuid,
        by_entrepreneur: Uuid,
    ) -> PortResult<PayLinkSent> {
        self.calls.record(PayLinkCall {
            business_id,
            by_entrepreneur,
        })?;
        let sent_at = self
            .sent_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .unwrap_or(DateTime::<Utc>::UNIX_EPOCH);
        Ok(PayLinkSent { sent_at })
    }
}

// ---- change requests -----------------------------------------------------------------------

/// A client or lead asks for a change (Phase 4 change requests; until then a Phase 3 hand-off note).
#[async_trait]
pub trait ChangeRequestPort: Send + Sync {
    /// Record that a business wants a change, with the note from the call. Returns the request id.
    async fn request(
        &self,
        conn: &mut PgConnection,
        business_id: Uuid,
        note: &str,
        via_entrepreneur: Option<Uuid>,
    ) -> PortResult<Uuid>;
}

/// A call a [`FakeChangeRequests`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeRequestCall {
    /// The business.
    pub business_id: Uuid,
    /// The note.
    pub note: String,
    /// The entrepreneur it came through.
    pub via_entrepreneur: Option<Uuid>,
    /// The request id the fake made up.
    pub created: Uuid,
}

/// Recording fake of [`ChangeRequestPort`].
#[derive(Debug, Clone, Default)]
pub struct FakeChangeRequests {
    /// The calls received.
    pub calls: Recorder<ChangeRequestCall>,
}

#[async_trait]
impl ChangeRequestPort for FakeChangeRequests {
    async fn request(
        &self,
        _conn: &mut PgConnection,
        business_id: Uuid,
        note: &str,
        via_entrepreneur: Option<Uuid>,
    ) -> PortResult<Uuid> {
        let created = Uuid::new_v4();
        self.calls.record(ChangeRequestCall {
            business_id,
            note: note.to_owned(),
            via_entrepreneur,
            created,
        })?;
        Ok(created)
    }
}

// ---- notices -------------------------------------------------------------------------------

/// WhatsApp messages to entrepreneurs (Phase 3 notices; limits and quiet hours live there).
#[async_trait]
pub trait NoticesPort: Send + Sync {
    /// Send a sign-in code to a cell number. `language` is `en` or `fr`.
    async fn send_code(&self, cell: &str, code: &str, language: &str) -> PortResult<()>;

    /// Send an entrepreneur a notice. `kind` names the template and `vars` are its variables in
    /// order (the template's own variable list decides how many there are).
    async fn notify_entrepreneur(
        &self,
        entrepreneur_id: Uuid,
        kind: &str,
        vars: &[String],
    ) -> PortResult<()>;

    /// Send an invite link to a cell number.
    async fn send_invite(&self, cell: &str, link: &str, language: &str) -> PortResult<()>;
}

/// A call a [`FakeNotices`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticesCall {
    /// `send_code`.
    Code {
        /// The cell.
        cell: String,
        /// The code.
        code: String,
        /// The language.
        language: String,
    },
    /// `notify_entrepreneur`.
    Notice {
        /// The person.
        entrepreneur_id: Uuid,
        /// The template.
        kind: String,
        /// The template variables, in order.
        vars: Vec<String>,
    },
    /// `send_invite`.
    Invite {
        /// The cell.
        cell: String,
        /// The link.
        link: String,
        /// The language.
        language: String,
    },
}

/// Recording fake of [`NoticesPort`].
#[derive(Debug, Clone, Default)]
pub struct FakeNotices {
    /// The calls received.
    pub calls: Recorder<NoticesCall>,
}

#[async_trait]
impl NoticesPort for FakeNotices {
    async fn send_code(&self, cell: &str, code: &str, language: &str) -> PortResult<()> {
        self.calls.record(NoticesCall::Code {
            cell: cell.to_owned(),
            code: code.to_owned(),
            language: language.to_owned(),
        })
    }

    async fn notify_entrepreneur(
        &self,
        entrepreneur_id: Uuid,
        kind: &str,
        vars: &[String],
    ) -> PortResult<()> {
        self.calls.record(NoticesCall::Notice {
            entrepreneur_id,
            kind: kind.to_owned(),
            vars: vars.to_vec(),
        })
    }

    async fn send_invite(&self, cell: &str, link: &str, language: &str) -> PortResult<()> {
        self.calls.record(NoticesCall::Invite {
            cell: cell.to_owned(),
            link: link.to_owned(),
            language: language.to_owned(),
        })
    }
}

// ---- needs a person ------------------------------------------------------------------------

/// The "Needs a person" list (Phase 3 Needs registry).
#[async_trait]
pub trait NeedsPort: Send + Sync {
    /// Raise an item about `subject_id` (one open item per kind and subject).
    async fn raise(
        &self,
        conn: &mut PgConnection,
        kind: &str,
        subject_id: Uuid,
        text: &str,
    ) -> PortResult<()>;

    /// Clear the open item of this kind about `subject_id`, if there is one. Returns true when an
    /// open item was actually closed, false when there was none to close.
    async fn clear(
        &self,
        conn: &mut PgConnection,
        kind: &str,
        subject_id: Uuid,
    ) -> PortResult<bool>;

    /// The subject ids that still have an open item of `kind`, oldest first by subject id. The
    /// needs sync reads this so a clear pass can select only terminal rows that still have an
    /// open item: a row whose item was cleared leaves the result set, so one pass always makes
    /// progress and a second pass is a no-op.
    async fn open_items(&self, conn: &mut PgConnection, kind: &str) -> PortResult<Vec<Uuid>>;
}

/// A call a [`FakeNeeds`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NeedsCall {
    /// `raise`.
    Raise {
        /// The kind.
        kind: String,
        /// What it is about.
        subject_id: Uuid,
        /// The text.
        text: String,
    },
    /// `clear`.
    Clear {
        /// The kind.
        kind: String,
        /// What it was about.
        subject_id: Uuid,
    },
}

/// Recording fake of [`NeedsPort`]. It also tracks which items are open: a raise opens one, a
/// clear closes it and reports whether one was open, mirroring the one open item per kind and
/// subject the real registry keeps.
#[derive(Debug, Clone, Default)]
pub struct FakeNeeds {
    /// The calls received.
    pub calls: Recorder<NeedsCall>,
    /// The (kind, subject) pairs with an item still open.
    open: Arc<Mutex<BTreeSet<(String, Uuid)>>>,
}

#[async_trait]
impl NeedsPort for FakeNeeds {
    async fn raise(
        &self,
        _conn: &mut PgConnection,
        kind: &str,
        subject_id: Uuid,
        text: &str,
    ) -> PortResult<()> {
        self.calls.record(NeedsCall::Raise {
            kind: kind.to_owned(),
            subject_id,
            text: text.to_owned(),
        })?;
        self.open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((kind.to_owned(), subject_id));
        Ok(())
    }

    async fn clear(
        &self,
        _conn: &mut PgConnection,
        kind: &str,
        subject_id: Uuid,
    ) -> PortResult<bool> {
        self.calls.record(NeedsCall::Clear {
            kind: kind.to_owned(),
            subject_id,
        })?;
        Ok(self
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&(kind.to_owned(), subject_id)))
    }

    async fn open_items(&self, _conn: &mut PgConnection, kind: &str) -> PortResult<Vec<Uuid>> {
        let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(open
            .iter()
            .filter(|(open_kind, _)| open_kind == kind)
            .map(|(_, subject_id)| *subject_id)
            .collect())
    }
}

// ---- billing facts -------------------------------------------------------------------------

/// What billing says about one business in one month: the input of the commission engine that
/// comes from Phases 3 and 4 (the rest, credits and support periods, is this phase's own data).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusinessBilling {
    /// The business.
    pub business_id: Uuid,
    /// The Johannesburg dates of payments of state paid in the month.
    pub payments_in_month: Vec<NaiveDate>,
    /// The plan and add-ons, including ended ones.
    pub items: Vec<BillingItem>,
    /// The day the business joined.
    pub joined_on: NaiveDate,
}

/// A refund that came after a payout run was approved, to become one negative adjustment line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefundFact {
    /// The business refunded.
    pub business_id: Uuid,
    /// The month the refunded payment was in (its first day).
    pub payment_month: NaiveDate,
    /// The amount refunded, in cents (positive).
    pub cents: i64,
    /// When the refund was made.
    pub refunded_at: DateTime<Utc>,
}

/// Read billing facts (Phase 3 `ss_payments`, `ss_subscription_items`, `ss_refunds`, Phase 4 add-ons).
#[async_trait]
pub trait FactsSource: Send + Sync {
    /// Businesses with at least one paid payment in the month, keyset paged by business id: the
    /// page after `after` (or the first page), at most `limit`, ordered by id.
    async fn month_billing(
        &self,
        month_start: NaiveDate,
        after: Option<Uuid>,
        limit: i64,
    ) -> PortResult<Vec<BusinessBilling>>;

    /// Refunds made at or after `since` for payments in the month.
    async fn refunds_since(
        &self,
        month_start: NaiveDate,
        since: DateTime<Utc>,
    ) -> PortResult<Vec<RefundFact>>;
}

/// A call a [`FakeFacts`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FactsCall {
    /// `month_billing`.
    MonthBilling {
        /// The month.
        month_start: NaiveDate,
        /// The cursor.
        after: Option<Uuid>,
        /// The page size.
        limit: i64,
    },
    /// `refunds_since`.
    RefundsSince {
        /// The month.
        month_start: NaiveDate,
        /// The time.
        since: DateTime<Utc>,
    },
}

/// Recording fake of [`FactsSource`]: answers with what the test set, paged by business id the way
/// the real one is.
#[derive(Debug, Clone, Default)]
pub struct FakeFacts {
    /// The calls received.
    pub calls: Recorder<FactsCall>,
    billing: Arc<Mutex<Vec<BusinessBilling>>>,
    refunds: Arc<Mutex<Vec<RefundFact>>>,
}

impl FakeFacts {
    /// The billing facts `month_billing` answers from (any month: the fake does not filter by it).
    pub fn set_billing(&self, mut billing: Vec<BusinessBilling>) {
        billing.sort_by_key(|b| b.business_id);
        *self.billing.lock().unwrap_or_else(PoisonError::into_inner) = billing;
    }

    /// The refunds `refunds_since` answers from.
    pub fn set_refunds(&self, refunds: Vec<RefundFact>) {
        *self.refunds.lock().unwrap_or_else(PoisonError::into_inner) = refunds;
    }
}

#[async_trait]
impl FactsSource for FakeFacts {
    async fn month_billing(
        &self,
        month_start: NaiveDate,
        after: Option<Uuid>,
        limit: i64,
    ) -> PortResult<Vec<BusinessBilling>> {
        self.calls.record(FactsCall::MonthBilling {
            month_start,
            after,
            limit,
        })?;
        let all = self
            .billing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        Ok(all
            .into_iter()
            .filter(|b| after.is_none_or(|a| b.business_id > a))
            .take(usize::try_from(limit).unwrap_or(0))
            .collect())
    }

    async fn refunds_since(
        &self,
        month_start: NaiveDate,
        since: DateTime<Utc>,
    ) -> PortResult<Vec<RefundFact>> {
        self.calls
            .record(FactsCall::RefundsSince { month_start, since })?;
        Ok(self
            .refunds
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|r| r.refunded_at >= since && r.payment_month == month_start)
            .cloned()
            .collect())
    }
}

// ---- jobs ----------------------------------------------------------------------------------

/// A job this phase asks the Mac to run. Inputs are ids only: no free text ever travels in a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobRequest {
    /// The Support agent answers one turn of a practice call.
    PracticeTurn {
        /// The practice call.
        practice_id: Uuid,
        /// The turn.
        turn_no: u32,
    },
    /// The Support agent scores an application's voice note transcript.
    ScoreApplication {
        /// The application.
        application_id: Uuid,
    },
    /// The Support agent drafts a trial note.
    TrialNote {
        /// The person on trial.
        entrepreneur_id: Uuid,
    },
    /// The Messenger agent writes a call brief.
    WriteCallBrief {
        /// The call.
        call_id: Uuid,
    },
}

/// Enqueue a typed job (Phase 2 `jobs::enqueue(tx, spec, Origin::Rule(..))`).
#[async_trait]
pub trait JobsPort: Send + Sync {
    /// Queue a job in the caller's transaction and return its id.
    async fn enqueue(&self, conn: &mut PgConnection, job: JobRequest) -> PortResult<Uuid>;
}

/// A call a [`FakeJobs`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobsCall {
    /// The job.
    pub job: JobRequest,
    /// The id the fake made up.
    pub created: Uuid,
}

/// Recording fake of [`JobsPort`].
#[derive(Debug, Clone, Default)]
pub struct FakeJobs {
    /// The calls received.
    pub calls: Recorder<JobsCall>,
}

#[async_trait]
impl JobsPort for FakeJobs {
    async fn enqueue(&self, _conn: &mut PgConnection, job: JobRequest) -> PortResult<Uuid> {
        let created = Uuid::new_v4();
        self.calls.record(JobsCall { job, created })?;
        Ok(created)
    }
}

// ---- part month ----------------------------------------------------------------------------

/// The part month price (Phase 3 billing: the 30 day rule).
pub trait PartMonthPort: Send + Sync {
    /// What a monthly `price_cents` costs when it starts on `on`.
    fn part_month_cents(&self, price_cents: i64, on: NaiveDate) -> i64;
}

/// A call a [`FakePartMonth`] received.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PartMonthCall {
    /// The monthly price.
    pub price_cents: i64,
    /// The start day.
    pub on: NaiveDate,
}

/// Recording fake of [`PartMonthPort`]: answers with the full price unless [`FakePartMonth::set`]
/// gave an answer for that price and day.
#[derive(Debug, Clone, Default)]
pub struct FakePartMonth {
    /// The calls received.
    pub calls: Recorder<PartMonthCall>,
    answers: Arc<Mutex<HashMap<(i64, NaiveDate), i64>>>,
}

impl FakePartMonth {
    /// What `part_month_cents(price_cents, on)` answers.
    pub fn set(&self, price_cents: i64, on: NaiveDate, answer: i64) {
        self.answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((price_cents, on), answer);
    }
}

impl PartMonthPort for FakePartMonth {
    fn part_month_cents(&self, price_cents: i64, on: NaiveDate) -> i64 {
        // A failing recorder does not apply here: the call cannot fail.
        let _ = self.calls.record(PartMonthCall { price_cents, on });
        self.answers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(price_cents, on))
            .copied()
            .unwrap_or(price_cents)
    }
}

// ---- all of them ---------------------------------------------------------------------------

/// Every port, as the routes and jobs of this phase hold them.
#[derive(Clone)]
pub struct Ports {
    /// Chat with owners.
    pub threads: Arc<dyn ThreadsPort>,
    /// Write to the pipeline.
    pub pipeline: Arc<dyn PipelinePort>,
    /// Read the pipeline.
    pub pipeline_facts: Arc<dyn PipelineFacts>,
    /// The stop list.
    pub stop_list: Arc<dyn StopListPort>,
    /// The pay link.
    pub pay_link: Arc<dyn PayLinkPort>,
    /// Change requests.
    pub change_requests: Arc<dyn ChangeRequestPort>,
    /// WhatsApp notices.
    pub notices: Arc<dyn NoticesPort>,
    /// Needs a person.
    pub needs: Arc<dyn NeedsPort>,
    /// Billing facts.
    pub facts: Arc<dyn FactsSource>,
    /// The job queue.
    pub jobs: Arc<dyn JobsPort>,
    /// The part month price.
    pub part_month: Arc<dyn PartMonthPort>,
}

/// The fakes behind [`Ports::fakes`], kept so a test can read what they recorded.
#[derive(Debug, Clone, Default)]
pub struct Fakes {
    /// Chat with owners.
    pub threads: FakeThreads,
    /// Write to the pipeline.
    pub pipeline: FakePipeline,
    /// Read the pipeline.
    pub pipeline_facts: FakePipelineFacts,
    /// The stop list.
    pub stop_list: FakeStopList,
    /// The pay link.
    pub pay_link: FakePayLink,
    /// Change requests.
    pub change_requests: FakeChangeRequests,
    /// WhatsApp notices.
    pub notices: FakeNotices,
    /// Needs a person.
    pub needs: FakeNeeds,
    /// Billing facts.
    pub facts: FakeFacts,
    /// The job queue.
    pub jobs: FakeJobs,
    /// The part month price.
    pub part_month: FakePartMonth,
}

impl Ports {
    /// Every port over a fresh set of fakes, and the fakes themselves.
    pub fn fakes() -> (Ports, Fakes) {
        let fakes = Fakes::default();
        (Ports::from_fakes(&fakes), fakes)
    }

    /// Every port over the given fakes (clones share what they record).
    pub fn from_fakes(fakes: &Fakes) -> Ports {
        Ports {
            threads: Arc::new(fakes.threads.clone()),
            pipeline: Arc::new(fakes.pipeline.clone()),
            pipeline_facts: Arc::new(fakes.pipeline_facts.clone()),
            stop_list: Arc::new(fakes.stop_list.clone()),
            pay_link: Arc::new(fakes.pay_link.clone()),
            change_requests: Arc::new(fakes.change_requests.clone()),
            notices: Arc::new(fakes.notices.clone()),
            needs: Arc::new(fakes.needs.clone()),
            facts: Arc::new(fakes.facts.clone()),
            jobs: Arc::new(fakes.jobs.clone()),
            part_month: Arc::new(fakes.part_month.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_fake_records_in_order_and_a_failing_fake_still_records() {
        let notices = FakeNotices::default();
        notices
            .send_code("+27820000001", "123456", "en")
            .await
            .unwrap();
        notices.fail_next_calls();
        let refused = notices
            .notify_entrepreneur(Uuid::nil(), "welcome", &["Hello".to_owned()])
            .await;
        assert!(matches!(refused, Err(PortError::Failed(m)) if m == "down"));
        let calls = notices.calls.calls();
        assert_eq!(calls.len(), 2);
        assert!(matches!(calls[0], NoticesCall::Code { .. }));
        assert!(matches!(calls[1], NoticesCall::Notice { .. }));
        notices.calls.recover();
        notices
            .send_invite("+27820000002", "https://example.test/i/1", "en")
            .await
            .unwrap();
        assert_eq!(notices.calls.len(), 3);
    }

    #[tokio::test]
    async fn ports_built_from_the_same_fakes_share_what_they_record() {
        let (ports, fakes) = Ports::fakes();
        ports
            .notices
            .send_code("+27820000003", "654321", "fr")
            .await
            .unwrap();
        assert_eq!(fakes.notices.calls.len(), 1);
        assert_eq!(
            ports.part_month.part_month_cents(50_000, NaiveDate::MIN),
            50_000
        );
        assert_eq!(fakes.part_month.calls.len(), 1);
    }

    #[tokio::test]
    async fn the_fake_facts_page_by_business_id_without_skipping_or_repeating() {
        let facts = FakeFacts::default();
        let day = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let rows: Vec<BusinessBilling> = (1..=5u128)
            .map(|n| BusinessBilling {
                business_id: Uuid::from_u128(n),
                payments_in_month: vec![day],
                items: Vec::new(),
                joined_on: day,
            })
            .collect();
        facts.set_billing(rows);
        let first = facts.month_billing(day, None, 2).await.unwrap();
        let second = facts
            .month_billing(day, first.last().map(|b| b.business_id), 2)
            .await
            .unwrap();
        let third = facts
            .month_billing(day, second.last().map(|b| b.business_id), 2)
            .await
            .unwrap();
        let ids: Vec<u128> = first
            .iter()
            .chain(&second)
            .chain(&third)
            .map(|b| b.business_id.as_u128())
            .collect();
        assert_eq!(ids, [1, 2, 3, 4, 5]);
    }

    impl FakeNotices {
        fn fail_next_calls(&self) {
            self.calls.fail_with("down");
        }
    }
}
