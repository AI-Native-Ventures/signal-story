//! Phase 5 queries for clients: who earns from a client, who looks after it, and what the portal
//! shows about it. Every function takes a connection so the caller owns the transaction, and
//! every one answers a whole set of businesses in one statement (no query per row).
//!
//! Cost shapes (expected 500 clients and 50 entrepreneurs; checked at 10x: 5,000 businesses, 200
//! entrepreneurs, 15,000 live credits, 1,000 open primary assignments):
//!
//! * credits of one person: `ss_step_credits_person_idx` (the partial index of live holders), a
//!   range of at most their own credits (a few hundred rows), each checked for a reversal by the
//!   unique `reverses_id` index;
//! * credits on a set of businesses: `ss_step_credits_live_idx` probed once per business id of the
//!   set (at most a few hundred ids at the portal, 5,000 for a whole month run);
//! * assignments of one person: `ss_support_assignments_person_idx`; of a set of businesses: the
//!   `ss_support_assignments_history_idx` probed once per id;
//! * everything else (names, add-ons, websites, thread state) is a primary or unique key probe per
//!   id of the set, in one statement.

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgConnection};
use uuid::Uuid;

use super::rows::{
    AbsenceEventRow, CoverDayRow, PayoutLineRow, PayoutRunRow, ABSENCE_EVENT_COLUMNS,
    COVER_DAY_COLUMNS, PAYOUT_LINE_COLUMNS, PAYOUT_RUN_COLUMNS,
};

/// One live step credit held by a person.
#[derive(Debug, Clone, FromRow)]
pub struct HeldCredit {
    /// The client.
    pub business_id: Uuid,
    /// `brought_in`, `got_yes` or `got_payment`.
    pub step: String,
    /// Who holds it.
    pub entrepreneur_id: Uuid,
}

/// One live step credit of a client with the evidence it rests on, whoever holds it.
#[derive(Debug, Clone, FromRow)]
pub struct StepWithEvidence {
    /// The step.
    pub step: String,
    /// Who holds it; `None` means Signal Story.
    pub entrepreneur_id: Option<Uuid>,
    /// What proves it.
    pub evidence: Value,
    /// When it was recorded.
    pub created_at: DateTime<Utc>,
}

/// One support assignment row.
#[derive(Debug, Clone, FromRow)]
pub struct AssignmentRow {
    /// The client.
    pub business_id: Uuid,
    /// The person; `None` means Success.
    pub entrepreneur_id: Option<Uuid>,
    /// `primary` or `cover`.
    pub kind: String,
    /// For a cover row, who is covered.
    pub covers_for: Option<Uuid>,
    /// From when.
    pub from_at: DateTime<Utc>,
    /// Until when; `None` while open.
    pub to_at: Option<DateTime<Utc>>,
}

/// How a person is tied to one client right now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Access {
    /// They hold a live step credit on it.
    pub credit: bool,
    /// They are its open primary supporter.
    pub primary: bool,
    /// They are its open cover.
    pub cover: bool,
}

impl Access {
    /// Whether they may read the client at all.
    pub fn may_read(&self) -> bool {
        self.credit || self.primary || self.cover
    }

    /// Whether they look after it (primary or cover).
    pub fn looks_after(&self) -> bool {
        self.primary || self.cover
    }
}

/// The statement of [`live_credits_of_person`], named so the speed checks EXPLAIN the
/// production statement itself, never a copy of it.
pub const LIVE_CREDITS_OF_PERSON_SQL: &str =
    "SELECT c.business_id, c.step, c.entrepreneur_id FROM ss_step_credits c \
     WHERE c.entrepreneur_id = $1 AND c.reverses_id IS NULL \
       AND NOT EXISTS (SELECT 1 FROM ss_step_credits r WHERE r.reverses_id = c.id)";

/// Live credits held by `person` (any step, any client).
pub async fn live_credits_of_person(
    conn: &mut PgConnection,
    person: Uuid,
) -> Result<Vec<HeldCredit>, sqlx::Error> {
    sqlx::query_as(LIVE_CREDITS_OF_PERSON_SQL)
        .bind(person)
        .fetch_all(&mut *conn)
        .await
}

/// The statement of [`live_credits_on`], named for the speed checks (see
/// [`LIVE_CREDITS_OF_PERSON_SQL`]).
pub const LIVE_CREDITS_ON_SQL: &str =
    "SELECT c.business_id, c.step, c.entrepreneur_id FROM ss_step_credits c \
     WHERE c.business_id = ANY($1) AND c.reverses_id IS NULL AND c.entrepreneur_id IS NOT NULL \
       AND NOT EXISTS (SELECT 1 FROM ss_step_credits r WHERE r.reverses_id = c.id)";

/// Live credits held by anybody (not Signal Story) on the given clients.
pub async fn live_credits_on(
    conn: &mut PgConnection,
    businesses: &[Uuid],
) -> Result<Vec<HeldCredit>, sqlx::Error> {
    sqlx::query_as(LIVE_CREDITS_ON_SQL)
        .bind(businesses)
        .fetch_all(&mut *conn)
        .await
}

/// The three steps of one client as they stand, with their evidence (a holder of `None` is
/// Signal Story).
pub async fn steps_of(
    conn: &mut PgConnection,
    business: Uuid,
) -> Result<Vec<StepWithEvidence>, sqlx::Error> {
    sqlx::query_as(
        "SELECT c.step, c.entrepreneur_id, c.evidence, c.created_at FROM ss_step_credits c \
         WHERE c.business_id = $1 AND c.reverses_id IS NULL \
           AND NOT EXISTS (SELECT 1 FROM ss_step_credits r WHERE r.reverses_id = c.id)",
    )
    .bind(business)
    .fetch_all(&mut *conn)
    .await
}

/// The statement of [`open_assignments_of_person`], named for the speed checks.
pub const OPEN_ASSIGNMENTS_OF_PERSON_SQL: &str =
    "SELECT business_id, entrepreneur_id, kind, covers_for, from_at, to_at \
     FROM ss_support_assignments WHERE entrepreneur_id = $1 AND to_at IS NULL";

/// The open assignments (primary or cover) of one person.
pub async fn open_assignments_of_person(
    conn: &mut PgConnection,
    person: Uuid,
) -> Result<Vec<AssignmentRow>, sqlx::Error> {
    sqlx::query_as(OPEN_ASSIGNMENTS_OF_PERSON_SQL)
        .bind(person)
        .fetch_all(&mut *conn)
        .await
}

/// The statement of [`primary_assignments_of_person_between`], named for the speed checks.
pub const PRIMARY_ASSIGNMENTS_OF_PERSON_BETWEEN_SQL: &str =
    "SELECT business_id, entrepreneur_id, kind, covers_for, from_at, to_at \
     FROM ss_support_assignments \
     WHERE entrepreneur_id = $1 AND kind = 'primary' AND from_at < $3 \
       AND (to_at IS NULL OR to_at > $2)";

/// Primary assignments of one person that overlap `[from, to)` (a month), open or closed.
pub async fn primary_assignments_of_person_between(
    conn: &mut PgConnection,
    person: Uuid,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<AssignmentRow>, sqlx::Error> {
    sqlx::query_as(PRIMARY_ASSIGNMENTS_OF_PERSON_BETWEEN_SQL)
        .bind(person)
        .bind(from)
        .bind(to)
        .fetch_all(&mut *conn)
        .await
}

/// The statement of [`primary_history_on`], named for the speed checks.
pub const PRIMARY_HISTORY_ON_SQL: &str =
    "SELECT business_id, entrepreneur_id, kind, covers_for, from_at, to_at \
     FROM ss_support_assignments \
     WHERE business_id = ANY($1) AND kind = 'primary' AND entrepreneur_id IS NOT NULL";

/// Every primary assignment (a person's, not Success) the given clients ever had.
pub async fn primary_history_on(
    conn: &mut PgConnection,
    businesses: &[Uuid],
) -> Result<Vec<AssignmentRow>, sqlx::Error> {
    sqlx::query_as(PRIMARY_HISTORY_ON_SQL)
        .bind(businesses)
        .fetch_all(&mut *conn)
        .await
}

/// The open assignments (primary and cover, a person's or Success) of the given clients.
pub async fn open_assignments_on(
    conn: &mut PgConnection,
    businesses: &[Uuid],
) -> Result<Vec<AssignmentRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT business_id, entrepreneur_id, kind, covers_for, from_at, to_at \
         FROM ss_support_assignments WHERE business_id = ANY($1) AND to_at IS NULL",
    )
    .bind(businesses)
    .fetch_all(&mut *conn)
    .await
}

/// How `person` is tied to `business` right now: three index probes in one statement.
pub async fn access(
    conn: &mut PgConnection,
    person: Uuid,
    business: Uuid,
) -> Result<Access, sqlx::Error> {
    let (credit, primary, cover): (bool, bool, bool) = sqlx::query_as(
        "SELECT \
           EXISTS (SELECT 1 FROM ss_step_credits c \
                    WHERE c.business_id = $2 AND c.entrepreneur_id = $1 AND c.reverses_id IS NULL \
                      AND NOT EXISTS (SELECT 1 FROM ss_step_credits r WHERE r.reverses_id = c.id)), \
           EXISTS (SELECT 1 FROM ss_support_assignments a \
                    WHERE a.business_id = $2 AND a.entrepreneur_id = $1 AND a.kind = 'primary' \
                      AND a.to_at IS NULL), \
           EXISTS (SELECT 1 FROM ss_support_assignments a \
                    WHERE a.business_id = $2 AND a.entrepreneur_id = $1 AND a.kind = 'cover' \
                      AND a.to_at IS NULL)",
    )
    .bind(person)
    .bind(business)
    .fetch_one(&mut *conn)
    .await?;
    Ok(Access {
        credit,
        primary,
        cover,
    })
}

/// How many open primary assignments `person` has (the care cap counts these only).
pub async fn primary_count(conn: &mut PgConnection, person: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM ss_support_assignments \
         WHERE entrepreneur_id = $1 AND kind = 'primary' AND to_at IS NULL",
    )
    .bind(person)
    .fetch_one(&mut *conn)
    .await
}

/// A client as the portal names it.
#[derive(Debug, Clone, FromRow)]
pub struct BusinessCard {
    /// The id.
    pub id: Uuid,
    /// The business name.
    pub name: String,
    /// The owner's name, when known.
    pub contact_name: Option<String>,
    /// The owner's number (digits only). Never leaves the server except through a dial.
    pub wa_id: Option<String>,
    /// Pipeline stage.
    pub stage: String,
    /// Where the business is.
    pub location: Option<String>,
    /// Industry code.
    pub industry_id: Option<String>,
    /// When the business was created.
    pub created_at: DateTime<Utc>,
}

/// The statement of [`cards`], named for the speed checks.
pub const CARDS_SQL: &str =
    "SELECT id, name, contact_name, wa_id, stage, location, industry_id, created_at \
     FROM ss_businesses WHERE id = ANY($1)";

/// The cards of the given clients (primary key probes).
pub async fn cards(
    conn: &mut PgConnection,
    businesses: &[Uuid],
) -> Result<Vec<BusinessCard>, sqlx::Error> {
    sqlx::query_as(CARDS_SQL)
        .bind(businesses)
        .fetch_all(&mut *conn)
        .await
}

/// Whether a business exists.
pub async fn business_exists(conn: &mut PgConnection, business: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM ss_businesses WHERE id = $1)")
        .bind(business)
        .fetch_one(&mut *conn)
        .await
}

/// The statement of [`names_of`], named for the speed checks.
pub const NAMES_OF_SQL: &str = "SELECT id, name FROM ss_entrepreneurs WHERE id = ANY($1)";

/// Names of entrepreneurs (primary key probes).
pub async fn names_of(
    conn: &mut PgConnection,
    people: &[Uuid],
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as(NAMES_OF_SQL)
        .bind(people)
        .fetch_all(&mut *conn)
        .await
}

/// An add-on a client has bought and not cancelled.
#[derive(Debug, Clone, FromRow)]
pub struct AddonRow {
    /// The client.
    pub business_id: Uuid,
    /// The kind code.
    pub kind: String,
    /// Monthly price in cents.
    pub price_cents: i64,
    /// The day it started, when it has.
    pub started_on: Option<NaiveDate>,
}

/// The add-ons of the given clients that are not cancelled (`ss_addons_one_active_idx`).
pub async fn active_addons_on(
    conn: &mut PgConnection,
    businesses: &[Uuid],
) -> Result<Vec<AddonRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT business_id, kind, price_cents, started_on FROM ss_addons \
         WHERE business_id = ANY($1) AND status <> 'cancelled'",
    )
    .bind(businesses)
    .fetch_all(&mut *conn)
    .await
}

/// Whether a client has the person for support add-on (not cancelled).
pub async fn has_support_addon(
    conn: &mut PgConnection,
    business: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ss_addons \
         WHERE business_id = $1 AND kind = 'person_support' AND status <> 'cancelled')",
    )
    .bind(business)
    .fetch_one(&mut *conn)
    .await
}

/// A client's website, as far as the portal says.
#[derive(Debug, Clone, FromRow)]
pub struct WebsiteRow {
    /// `draft`, `publishing`, `live` or `taken_down`.
    pub state: String,
    /// Where it is served, when live.
    pub live_host: Option<String>,
}

/// The newest website of a client.
pub async fn website_of(
    conn: &mut PgConnection,
    business: Uuid,
) -> Result<Option<WebsiteRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT state, live_host FROM ss_websites WHERE business_id = $1 \
         ORDER BY created_at DESC LIMIT 1",
    )
    .bind(business)
    .fetch_optional(&mut *conn)
    .await
}

/// What a client's thread says about a waiting question.
#[derive(Debug, Clone, FromRow)]
pub struct QuestionRow {
    /// The client.
    pub business_id: Uuid,
    /// The owner wrote and nobody has answered.
    pub unanswered: bool,
    /// When the owner last wrote.
    pub last_heard_at: DateTime<Utc>,
    /// The owner's last message, whole (the caller strips and shortens it).
    pub last_question: Option<String>,
}

/// The statement of [`questions_on`], named for the speed checks.
pub const QUESTIONS_ON_SQL: &str =
    "SELECT t.business_id, t.unanswered, t.last_heard_at, m.body AS last_question \
     FROM ss_threads t \
     LEFT JOIN LATERAL ( \
         SELECT body FROM ss_messages \
         WHERE thread_id = t.id AND direction = 'in' \
         ORDER BY created_at DESC, id DESC LIMIT 1) m ON t.unanswered \
     WHERE t.business_id = ANY($1)";

/// The thread state of the given clients: one probe of `ss_threads_business_unique` per id and,
/// for the ones waiting, one backward step of `ss_messages_thread_idx` to the newest inbound
/// message.
pub async fn questions_on(
    conn: &mut PgConnection,
    businesses: &[Uuid],
) -> Result<Vec<QuestionRow>, sqlx::Error> {
    sqlx::query_as(QUESTIONS_ON_SQL)
        .bind(businesses)
        .fetch_all(&mut *conn)
        .await
}

/// One of a person's notes on a client.
#[derive(Debug, Clone, FromRow)]
pub struct NoteRow {
    /// The id.
    pub id: Uuid,
    /// What they wrote.
    pub body: String,
    /// When.
    pub created_at: DateTime<Utc>,
}

/// A person's newest notes on one client (`ss_client_notes_business_idx`).
pub async fn notes_of(
    conn: &mut PgConnection,
    business: Uuid,
    person: Uuid,
    limit: i64,
) -> Result<Vec<NoteRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, body, created_at FROM ss_client_notes \
         WHERE business_id = $1 AND entrepreneur_id = $2 \
         ORDER BY created_at DESC, id DESC LIMIT $3",
    )
    .bind(business)
    .bind(person)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await
}

/// Save a note.
pub async fn insert_note(
    conn: &mut PgConnection,
    business: Uuid,
    person: Uuid,
    body: &str,
) -> Result<NoteRow, sqlx::Error> {
    sqlx::query_as(
        "INSERT INTO ss_client_notes (business_id, entrepreneur_id, body) VALUES ($1, $2, $3) \
         RETURNING id, body, created_at",
    )
    .bind(business)
    .bind(person)
    .bind(body)
    .fetch_one(&mut *conn)
    .await
}

/// The statement of [`absence_events_of`], built in one place so the speed checks EXPLAIN
/// the production statement itself, never a copy of it.
pub fn absence_events_sql() -> String {
    format!(
        "SELECT {ABSENCE_EVENT_COLUMNS} FROM ss_absence_events \
         WHERE entrepreneur_id = ANY($1) ORDER BY entrepreneur_id, at, id"
    )
}

/// Absence events of the given people, oldest first (`ss_absence_events_person_idx`).
pub async fn absence_events_of(
    conn: &mut PgConnection,
    people: &[Uuid],
) -> Result<Vec<AbsenceEventRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(absence_events_sql()))
        .bind(people)
        .fetch_all(&mut *conn)
        .await
}

/// The statement of [`live_cover_days_of_cover`], built in one place for the speed checks.
pub fn live_cover_days_of_cover_sql() -> String {
    format!(
        "SELECT {COVER_DAY_COLUMNS} FROM ss_cover_days c \
         WHERE c.cover_entrepreneur_id = $1 AND c.day >= $2 AND c.day < $3 AND c.reverses_id IS NULL \
           AND NOT EXISTS (SELECT 1 FROM ss_cover_days r WHERE r.reverses_id = c.id)"
    )
}

/// Live cover days of one cover person between two days (inclusive start, exclusive end).
pub async fn live_cover_days_of_cover(
    conn: &mut PgConnection,
    cover: Uuid,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<CoverDayRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(live_cover_days_of_cover_sql()))
        .bind(cover)
        .bind(from)
        .bind(to)
        .fetch_all(&mut *conn)
        .await
}

/// Live cover days of every cover person between two days.
pub async fn live_cover_days_between(
    conn: &mut PgConnection,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<CoverDayRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {COVER_DAY_COLUMNS} FROM ss_cover_days c \
         WHERE c.day >= $1 AND c.day < $2 AND c.reverses_id IS NULL \
           AND NOT EXISTS (SELECT 1 FROM ss_cover_days r WHERE r.reverses_id = c.id)"
    )))
    .bind(from)
    .bind(to)
    .fetch_all(&mut *conn)
    .await
}

/// The statement of [`live_cover_days_on`], built in one place for the speed checks.
pub fn live_cover_days_on_sql() -> String {
    format!(
        "SELECT {COVER_DAY_COLUMNS} FROM ss_cover_days c \
         WHERE c.business_id = ANY($1) AND c.day >= $2 AND c.day < $3 AND c.reverses_id IS NULL \
           AND NOT EXISTS (SELECT 1 FROM ss_cover_days r WHERE r.reverses_id = c.id)"
    )
}

/// Live cover days of the given clients between two days, whoever covered.
pub async fn live_cover_days_on(
    conn: &mut PgConnection,
    businesses: &[Uuid],
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<CoverDayRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(live_cover_days_on_sql()))
        .bind(businesses)
        .bind(from)
        .bind(to)
        .fetch_all(&mut *conn)
        .await
}

/// The statement of [`work_days_of`], named for the speed checks.
pub const WORK_DAYS_SQL: &str = "SELECT id, work_days FROM ss_entrepreneurs WHERE id = ANY($1)";

/// The days of the week (1 Monday to 7 Sunday) each of the given people works.
pub async fn work_days_of(
    conn: &mut PgConnection,
    people: &[Uuid],
) -> Result<Vec<(Uuid, Vec<i16>)>, sqlx::Error> {
    sqlx::query_as(WORK_DAYS_SQL)
        .bind(people)
        .fetch_all(&mut *conn)
        .await
}

/// The status of one person.
pub async fn status_of(
    conn: &mut PgConnection,
    person: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT status FROM ss_entrepreneurs WHERE id = $1")
        .bind(person)
        .fetch_optional(&mut *conn)
        .await
}

/// Close the open assignments of one business of these kinds at `at`, returning how many closed.
pub async fn close_open(
    conn: &mut PgConnection,
    business: Uuid,
    kind: &str,
    at: DateTime<Utc>,
) -> Result<u64, sqlx::Error> {
    // to_at may not be before from_at: a row opened "now" and closed by a clock that is behind
    // closes at its own start.
    let done = sqlx::query(
        "UPDATE ss_support_assignments SET to_at = GREATEST($3, from_at) \
         WHERE business_id = $1 AND kind = $2 AND to_at IS NULL",
    )
    .bind(business)
    .bind(kind)
    .bind(at)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected())
}

/// Open a primary assignment (`entrepreneur` of `None` is Success).
pub async fn open_primary(
    conn: &mut PgConnection,
    business: Uuid,
    entrepreneur: Option<Uuid>,
    at: DateTime<Utc>,
    reason: Option<&str>,
    created_by: Option<Uuid>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO ss_support_assignments \
             (business_id, entrepreneur_id, kind, from_at, reason, created_by) \
         VALUES ($1, $2, 'primary', $3, $4, $5)",
    )
    .bind(business)
    .bind(entrepreneur)
    .bind(at)
    .bind(reason)
    .bind(created_by)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Serialize every change of one client's support until the transaction ends.
pub async fn lock_support(conn: &mut PgConnection, business: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('ss_support:' || $1::text, 0))")
        .bind(business)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Serialize every change of one person's care load until the transaction ends (two admins
/// giving the same person their fifth and sixth client at the same moment).
pub async fn lock_care_load(conn: &mut PgConnection, person: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('ss_care_load:' || $1::text, 0))")
        .bind(person)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

// ---- frozen months (read only; the payout run itself is Task 37's) ----------------------------

/// The payout run of a month, whatever its state (the unique `month` index, one row).
pub async fn run_of_month(
    conn: &mut PgConnection,
    month: NaiveDate,
) -> Result<Option<PayoutRunRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {PAYOUT_RUN_COLUMNS} FROM ss_payout_runs WHERE month = $1"
    )))
    .bind(month)
    .fetch_optional(&mut *conn)
    .await
}

/// One person's stored lines of one run, in statement order (`ss_payout_lines_run_idx`).
pub async fn run_lines_of_person(
    conn: &mut PgConnection,
    run: Uuid,
    person: Uuid,
) -> Result<Vec<PayoutLineRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {PAYOUT_LINE_COLUMNS} FROM ss_payout_lines \
         WHERE run_id = $1 AND entrepreneur_id = $2 \
         ORDER BY CASE kind WHEN 'commission' THEN 0 WHEN 'support' THEN 1 \
                            WHEN 'cover' THEN 2 ELSE 3 END, business_id, id"
    )))
    .bind(run)
    .bind(person)
    .fetch_all(&mut *conn)
    .await
}

/// One month of a person's statements: an approved or paid run that holds lines of theirs.
#[derive(Debug, Clone, FromRow)]
pub struct StatementMonth {
    /// The first day of the month.
    pub month: NaiveDate,
    /// The day it is paid.
    pub pay_date: NaiveDate,
    /// `approved` or `paid`.
    pub state: String,
    /// Everything stored for them in the run, held lines included.
    pub total_cents: i64,
}

/// The newest `limit` frozen months of one person (`ss_payout_lines_person_idx`, then the run's
/// primary key; one grouped statement).
pub async fn statement_months_of(
    conn: &mut PgConnection,
    person: Uuid,
    limit: i64,
) -> Result<Vec<StatementMonth>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.month, r.pay_date, r.state, sum(l.cents)::bigint AS total_cents \
         FROM ss_payout_lines l JOIN ss_payout_runs r ON r.id = l.run_id \
         WHERE l.entrepreneur_id = $1 AND r.state IN ('approved', 'paid') \
         GROUP BY r.month, r.pay_date, r.state ORDER BY r.month DESC LIMIT $2",
    )
    .bind(person)
    .bind(limit)
    .fetch_all(&mut *conn)
    .await
}
