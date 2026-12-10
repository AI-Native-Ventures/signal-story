//! The row shapes of the Phase 5 tables that more than one task reads, one struct per table, with
//! the column list each is read with.
//!
//! Enums are kept as the text the table stores (the tables check them); the pure engines in
//! `buzz_core::ss_entrepreneurs` parse them. A test in `buzz-relay` inserts one row into each of
//! these tables and reads it back through its struct and column list, so a column added to a
//! migration without a change here fails that test.

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

/// One entrepreneur (`ss_entrepreneurs`).
#[derive(Debug, Clone, FromRow)]
pub struct EntrepreneurRow {
    /// The id.
    pub id: Uuid,
    /// Full name as they gave it.
    pub name: String,
    /// E.164 cell number, the portal sign-in.
    pub cell: String,
    /// When they confirmed the cell with a code.
    pub cell_confirmed_at: Option<DateTime<Utc>>,
    /// Where they work.
    pub area: Option<String>,
    /// Languages they speak.
    pub speaks: Vec<String>,
    /// `under_10`, `10_to_20` or `over_20`.
    pub hours_per_week: Option<String>,
    /// Days they work, 1 (Monday) to 7 (Sunday).
    pub work_days: Vec<i16>,
    /// Parts of the day they work.
    pub day_parts: Vec<String>,
    /// `en` or `fr`.
    pub language: String,
    /// Their photo, when they gave one.
    pub photo_media_id: Option<Uuid>,
    /// The slug of their start link.
    pub link_slug: Option<String>,
    /// Where they are in their life with us.
    pub status: String,
    /// `apply_page`, `invite` or `entrepreneur`.
    pub source: String,
    /// The entrepreneur who brought them in, when one did.
    pub source_entrepreneur_id: Option<Uuid>,
    /// The admin who invited them.
    pub invited_by: Option<Uuid>,
    /// An invite that skips the voice note.
    pub skip_voice: bool,
    /// An invite that skips the waiting list.
    pub skip_waiting: bool,
    /// The admin who approved them.
    pub approved_by: Option<Uuid>,
    /// When they were approved.
    pub approved_at: Option<DateTime<Utc>>,
    /// When they became active.
    pub active_from: Option<DateTime<Utc>>,
    /// When they left.
    pub left_at: Option<DateTime<Utc>>,
    /// Why they left.
    pub leave_reason: Option<String>,
    /// A declined person may apply again from this day.
    pub apply_again_from: Option<NaiveDate>,
    /// Whether notices also go to their WhatsApp.
    pub notify_whatsapp: bool,
    /// Tips they have already seen.
    pub tips_seen: Vec<String>,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
}

/// The columns of [`EntrepreneurRow`], in the table's order.
pub const ENTREPRENEUR_COLUMNS: &str = "id, name, cell, cell_confirmed_at, area, speaks, \
    hours_per_week, work_days, day_parts, language, photo_media_id, link_slug, status, source, \
    source_entrepreneur_id, invited_by, skip_voice, skip_waiting, approved_by, approved_at, \
    active_from, left_at, leave_reason, apply_again_from, notify_whatsapp, tips_seen, created_at";

/// One call on the list (`ss_calls`).
#[derive(Debug, Clone, FromRow)]
pub struct CallRow {
    /// The id.
    pub id: Uuid,
    /// The business to call.
    pub business_id: Uuid,
    /// Why it is on the list.
    pub reason: String,
    /// Who holds it, when somebody does.
    pub entrepreneur_id: Option<Uuid>,
    /// `waiting_unassigned`, `to_call`, `call_back`, `done` or `left_list`.
    pub state: String,
    /// Tries already used.
    pub tries_used: i32,
    /// When to call back.
    pub call_back_at: Option<DateTime<Utc>>,
    /// Whether it is one of a new person's trial calls.
    pub is_trial: bool,
    /// Which trial call it is.
    pub trial_no: Option<i32>,
    /// When it was given to the person.
    pub assigned_at: Option<DateTime<Utc>>,
    /// When it closed.
    pub closed_at: Option<DateTime<Utc>>,
    /// Why it closed.
    pub close_reason: Option<String>,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
}

/// The columns of [`CallRow`].
pub const CALL_COLUMNS: &str = "id, business_id, reason, entrepreneur_id, state, tries_used, \
    call_back_at, is_trial, trial_no, assigned_at, closed_at, close_reason, created_at";

/// One attempt at a call (`ss_call_attempts`, append-only).
#[derive(Debug, Clone, FromRow)]
pub struct CallAttemptRow {
    /// The id.
    pub id: Uuid,
    /// The call.
    pub call_id: Uuid,
    /// The business called.
    pub business_id: Uuid,
    /// Who called.
    pub entrepreneur_id: Uuid,
    /// Which try of the call it was, from 1.
    pub try_no: i32,
    /// `will_pay`, `wants_change`, `call_back`, `no_answer` or `not_interested`.
    pub result: String,
    /// Their note.
    pub note: Option<String>,
    /// When they pressed dial.
    pub call_started_at: Option<DateTime<Utc>>,
    /// When they recorded the result.
    pub recorded_at: DateTime<Utc>,
    /// When to call back.
    pub call_back_at: Option<DateTime<Utc>>,
    /// When the pay link was sent.
    pub link_sent_at: Option<DateTime<Utc>>,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
}

/// The columns of [`CallAttemptRow`].
pub const CALL_ATTEMPT_COLUMNS: &str = "id, call_id, business_id, entrepreneur_id, try_no, \
    result, note, call_started_at, recorded_at, call_back_at, link_sent_at, created_at";

/// Which entrepreneur owns a business, with history (`ss_business_entrepreneur`).
#[derive(Debug, Clone, FromRow)]
pub struct BusinessEntrepreneurRow {
    /// The id.
    pub id: Uuid,
    /// The business.
    pub business_id: Uuid,
    /// The owner.
    pub entrepreneur_id: Uuid,
    /// From when.
    pub from_at: DateTime<Utc>,
    /// Until when; `None` while it is current.
    pub to_at: Option<DateTime<Utc>>,
    /// `link`, `added`, `call` or `admin`.
    pub via: String,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
}

/// The columns of [`BusinessEntrepreneurRow`].
pub const BUSINESS_ENTREPRENEUR_COLUMNS: &str =
    "id, business_id, entrepreneur_id, from_at, to_at, via, created_at";

/// One step credit (`ss_step_credits`, append-only).
#[derive(Debug, Clone, FromRow)]
pub struct StepCreditRow {
    /// The id.
    pub id: Uuid,
    /// The business.
    pub business_id: Uuid,
    /// `brought_in`, `got_yes` or `got_payment`.
    pub step: String,
    /// Who holds the step; `None` means Signal Story.
    pub entrepreneur_id: Option<Uuid>,
    /// What proves it.
    pub evidence: Value,
    /// The credit this row reverses, when it is a reversal.
    pub reverses_id: Option<Uuid>,
    /// Why (always set on a reversal).
    pub reason: Option<String>,
    /// Who recorded it.
    pub created_by: Option<Uuid>,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
}

/// The columns of [`StepCreditRow`].
pub const STEP_CREDIT_COLUMNS: &str =
    "id, business_id, step, entrepreneur_id, evidence, reverses_id, reason, created_by, created_at";

/// Who looks after a client (`ss_support_assignments`).
#[derive(Debug, Clone, FromRow)]
pub struct SupportAssignmentRow {
    /// The id.
    pub id: Uuid,
    /// The client.
    pub business_id: Uuid,
    /// The person; `None` means Success.
    pub entrepreneur_id: Option<Uuid>,
    /// `primary` or `cover`.
    pub kind: String,
    /// For a cover row, who is being covered.
    pub covers_for: Option<Uuid>,
    /// From when.
    pub from_at: DateTime<Utc>,
    /// Until when; `None` while it is current.
    pub to_at: Option<DateTime<Utc>>,
    /// Why it was set.
    pub reason: Option<String>,
    /// Who set it.
    pub created_by: Option<Uuid>,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
}

/// The columns of [`SupportAssignmentRow`].
pub const SUPPORT_ASSIGNMENT_COLUMNS: &str =
    "id, business_id, entrepreneur_id, kind, covers_for, from_at, to_at, reason, created_by, created_at";

/// One absence event (`ss_absence_events`, append-only).
#[derive(Debug, Clone, FromRow)]
pub struct AbsenceEventRow {
    /// The id.
    pub id: Uuid,
    /// Who it is about.
    pub entrepreneur_id: Uuid,
    /// `break_start`, `pause_start`, `resume` or `left`.
    pub kind: String,
    /// The Johannesburg day it counts from.
    pub at: NaiveDate,
    /// For a break, the first day back.
    pub until: Option<NaiveDate>,
    /// What proves it.
    pub evidence: Value,
    /// Who recorded it.
    pub created_by: Option<Uuid>,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
}

/// The columns of [`AbsenceEventRow`].
pub const ABSENCE_EVENT_COLUMNS: &str =
    "id, entrepreneur_id, kind, at, until, evidence, created_by, created_at";

/// One cover day (`ss_cover_days`, append-only).
#[derive(Debug, Clone, FromRow)]
pub struct CoverDayRow {
    /// The id.
    pub id: Uuid,
    /// The Johannesburg day.
    pub day: NaiveDate,
    /// The client.
    pub business_id: Uuid,
    /// Who covered.
    pub cover_entrepreneur_id: Uuid,
    /// Who they covered for.
    pub covers_for_entrepreneur_id: Uuid,
    /// `call`, `change` or `question`.
    pub kind: String,
    /// The call attempt, change or message that is the evidence.
    pub evidence_ref: Uuid,
    /// The row this one reverses.
    pub reverses_id: Option<Uuid>,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
}

/// The columns of [`CoverDayRow`].
pub const COVER_DAY_COLUMNS: &str = "id, day, business_id, cover_entrepreneur_id, \
    covers_for_entrepreneur_id, kind, evidence_ref, reverses_id, created_at";

/// One month's payout run (`ss_payout_runs`).
#[derive(Debug, Clone, FromRow)]
pub struct PayoutRunRow {
    /// The id.
    pub id: Uuid,
    /// The first day of the month it pays for.
    pub month: NaiveDate,
    /// The day it is paid.
    pub pay_date: NaiveDate,
    /// `draft`, `approved` or `paid`.
    pub state: String,
    /// The total in cents.
    pub total_cents: i64,
    /// How many people have no bank details yet.
    pub bank_missing: i32,
    /// When it was drafted.
    pub drafted_at: DateTime<Utc>,
    /// The admin who approved it.
    pub approved_by: Option<Uuid>,
    /// When it was approved.
    pub approved_at: Option<DateTime<Utc>>,
    /// When it was marked paid.
    pub paid_at: Option<DateTime<Utc>>,
    /// SHA-256 of the lines as approved.
    pub lines_hash: Option<Vec<u8>>,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
}

/// The columns of [`PayoutRunRow`].
pub const PAYOUT_RUN_COLUMNS: &str = "id, month, pay_date, state, total_cents, bank_missing, \
    drafted_at, approved_by, approved_at, paid_at, lines_hash, created_at";

/// One line of a payout run (`ss_payout_lines`).
#[derive(Debug, Clone, FromRow)]
pub struct PayoutLineRow {
    /// The id.
    pub id: Uuid,
    /// The run.
    pub run_id: Uuid,
    /// Who is paid.
    pub entrepreneur_id: Uuid,
    /// `commission`, `support`, `cover` or `adjustment`.
    pub kind: String,
    /// The client the line is for, when it is for one.
    pub business_id: Option<Uuid>,
    /// The amount in cents (negative only for an adjustment).
    pub cents: i64,
    /// `ready` or `held`.
    pub state: String,
    /// For a late line, the month it should have been paid in.
    pub late_for: Option<NaiveDate>,
    /// The working behind the amount.
    pub basis: Value,
    /// When the row was made.
    pub created_at: DateTime<Utc>,
}

/// The columns of [`PayoutLineRow`].
pub const PAYOUT_LINE_COLUMNS: &str =
    "id, run_id, entrepreneur_id, kind, business_id, cents, state, late_for, basis, created_at";
