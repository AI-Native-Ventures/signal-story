//! Signal Story daily offer lists: `ss_daily_lists` and `ss_daily_list_items`, the candidate rules
//! that fill them, the sending numbers and template they use, and the Colony rows approval queues.
//!
//! Every function takes a connection so the caller owns the transaction: approving a list, its
//! queued messages and its activity line commit or roll back together.
//!
//! # Cost shape (a list is 30 to 100 items; checked at 500,000 businesses, ten times launch, with
//! 500,000 list items and 100,000 stop list rows)
//!
//! * [`prepare_items`] (the candidate rules): an ordered scan of `ss_businesses_next_to_offer_idx`
//!   (accepted, not contacted, best fit first) that stops as soon as `cap` rows pass the filters.
//!   Each row it looks at costs three index probes (the active stop list by number, by business,
//!   and the business's list items); a row that fails a probe is skipped, so the scan reads
//!   `cap` plus the few rows it skipped. With a minimum fit score the scan starts at that score.
//! * [`kept_items`], [`items_page`], [`counts`]: the list's own rows, a primary key range
//!   (at most 1,000 items), sorted in memory.
//! * [`insert_offer_messages`]: three statements over the queued rows, each by unnest: contacts,
//!   messages (one unique probe each on the idempotency key), and the contact pin.
//! * [`mark_missed`]: a range of the unique `(send_date, connection)` key.
//! * everything else is a primary key lookup or update.

use chrono::{DateTime, NaiveDate, Utc};
use serde_json::Value;
use sqlx::{FromRow, PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

use buzz_core::tenant::SS_COMMUNITY_ID;

/// The statuses of a list that still have work in them: a business on one of these lists is not
/// offered on another.
pub const OPEN_STATUSES: [&str; 5] = ["drafting", "needs_ok", "approved", "held", "sending"];

/// The statuses of a list nobody has approved yet: a list in one of them is `missed` when its send
/// window ends.
pub const UNAPPROVED_STATUSES: [&str; 3] = ["drafting", "needs_ok", "held"];

/// The columns every list read returns.
macro_rules! list_columns {
    () => {
        "id, send_date, whatsapp_connection_id, template_name, status, item_count, cost_cents, \
         prepared_job_id, approved_by, approved_at, created_at"
    };
}

/// One list as stored.
#[derive(Debug, Clone, FromRow)]
pub struct ListRow {
    /// The list's id.
    pub id: Uuid,
    /// The day it is for (a Johannesburg date).
    pub send_date: NaiveDate,
    /// The sending number it goes from.
    pub whatsapp_connection_id: Uuid,
    /// The template every offer on it uses.
    pub template_name: String,
    /// `drafting`, `needs_ok`, `approved`, `held`, `sending`, `done`, `missed` or `cancelled`.
    pub status: String,
    /// How many offers are on it (the kept items, or the queued ones once approved).
    pub item_count: i32,
    /// What it costs, in cents.
    pub cost_cents: i64,
    /// The job that drew it up.
    pub prepared_job_id: Option<Uuid>,
    /// Who approved it.
    pub approved_by: Option<Uuid>,
    /// When it was approved.
    pub approved_at: Option<DateTime<Utc>>,
    /// When it was created.
    pub created_at: DateTime<Utc>,
}

/// One list by its day and number (the unique key).
pub async fn find(
    conn: &mut PgConnection,
    send_date: NaiveDate,
    connection: Uuid,
) -> Result<Option<ListRow>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT ",
        list_columns!(),
        " FROM ss_daily_lists WHERE send_date = $1 AND whatsapp_connection_id = $2"
    ))
    .bind(send_date)
    .bind(connection)
    .fetch_optional(&mut *conn)
    .await
}

/// Make the list for a day and number. `None` when one already exists (a second run finds the
/// first).
pub async fn insert(
    conn: &mut PgConnection,
    send_date: NaiveDate,
    connection: Uuid,
    template_name: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "INSERT INTO ss_daily_lists (send_date, whatsapp_connection_id, template_name, status) \
         VALUES ($1, $2, $3, 'drafting') \
         ON CONFLICT (send_date, whatsapp_connection_id) DO NOTHING RETURNING id",
    )
    .bind(send_date)
    .bind(connection)
    .bind(template_name)
    .fetch_optional(&mut *conn)
    .await
}

/// One list by id.
pub async fn get(conn: &mut PgConnection, id: Uuid) -> Result<Option<ListRow>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT ",
        list_columns!(),
        " FROM ss_daily_lists WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// One list with its row locked until the transaction ends: approve, remove, hold and submit
/// take turns on it.
pub async fn get_for_update(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<ListRow>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT ",
        list_columns!(),
        " FROM ss_daily_lists WHERE id = $1 FOR UPDATE"
    ))
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// Every list of one day (one per sending number), oldest first.
pub async fn lists_on(
    conn: &mut PgConnection,
    send_date: NaiveDate,
) -> Result<Vec<ListRow>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT ",
        list_columns!(),
        " FROM ss_daily_lists WHERE send_date = $1 ORDER BY created_at, id"
    ))
    .bind(send_date)
    .fetch_all(&mut *conn)
    .await
}

/// Set a list's status.
pub async fn set_status(
    conn: &mut PgConnection,
    id: Uuid,
    status: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE ss_daily_lists SET status = $2 WHERE id = $1")
        .bind(id)
        .bind(status)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// The agent finished its review: the list needs an admin's ok. Records the job and the count of
/// offers it kept.
pub async fn set_needs_ok(
    conn: &mut PgConnection,
    id: Uuid,
    job: Uuid,
    count: i32,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_daily_lists SET status = 'needs_ok', prepared_job_id = $2, item_count = $3 \
         WHERE id = $1",
    )
    .bind(id)
    .bind(job)
    .bind(count)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Set the count of offers on a list.
pub async fn set_count(conn: &mut PgConnection, id: Uuid, count: i32) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE ss_daily_lists SET item_count = $2 WHERE id = $1")
        .bind(id)
        .bind(count)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Record the approval: status, who, when, how many offers and what they cost.
pub async fn set_approved(
    conn: &mut PgConnection,
    id: Uuid,
    by: Uuid,
    at: DateTime<Utc>,
    count: i32,
    cost_cents: i64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE ss_daily_lists SET status = 'approved', approved_by = $2, approved_at = $3, \
             item_count = $4, cost_cents = $5 WHERE id = $1",
    )
    .bind(id)
    .bind(by)
    .bind(at)
    .bind(count)
    .bind(cost_cents)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Lists nobody approved by the end of their send window become `missed`: every unapproved list
/// dated before `before`. Returns the lists that changed, with their day.
pub async fn mark_missed(
    conn: &mut PgConnection,
    before: NaiveDate,
) -> Result<Vec<(Uuid, NaiveDate)>, sqlx::Error> {
    sqlx::query_as(
        "UPDATE ss_daily_lists SET status = 'missed' \
         WHERE send_date < $1 AND status = ANY($2) RETURNING id, send_date",
    )
    .bind(before)
    .bind(&UNAPPROVED_STATUSES[..])
    .fetch_all(&mut *conn)
    .await
}

// ---- the candidate rules -------------------------------------------------------------------

/// Put the best candidates on a list, as `candidate` items in order: accepted leads not contacted,
/// with a WhatsApp number, not on the stop list, not on another open list, fit at or above
/// `min_fit` (0 is off), best fit first, at most `cap`. Returns how many went on.
pub async fn prepare_items(
    conn: &mut PgConnection,
    list_id: Uuid,
    cap: i64,
    min_fit: i16,
) -> Result<u64, sqlx::Error> {
    let mut query = QueryBuilder::<Postgres>::new(
        "INSERT INTO ss_daily_list_items (list_id, business_id, position, fit_at_prep, display_name) \
         SELECT ",
    );
    query.push_bind(list_id);
    query.push(
        ", c.id, (row_number() OVER (ORDER BY c.fit_score DESC NULLS LAST, c.id DESC))::int, \
         c.fit_score, c.display_name FROM (",
    );
    push_candidates(&mut query, cap, min_fit);
    query.push(") c");
    let done = query.build().execute(&mut *conn).await?;
    Ok(done.rows_affected())
}

/// The candidate rules as a select: who may be offered, best fit first. Pushed into a builder so
/// its binds join that builder's.
fn push_candidates(query: &mut QueryBuilder<Postgres>, cap: i64, min_fit: i16) {
    query.push(
        "SELECT b.id, b.fit_score, left(b.name, 60) AS display_name FROM ss_businesses b \
         WHERE b.stage = 'not_contacted' AND b.accepted_at IS NOT NULL AND b.wa_id IS NOT NULL",
    );
    if min_fit > 0 {
        query.push(" AND b.fit_score >= ").push_bind(min_fit);
    }
    query.push(CANDIDATE_FILTERS);
    query.push_bind(cap);
}

const CANDIDATE_FILTERS: &str = " AND NOT EXISTS (SELECT 1 FROM ss_stop_list s \
                          WHERE s.wa_id = b.wa_id AND s.removed_at IS NULL) \
          AND NOT EXISTS (SELECT 1 FROM ss_stop_list s \
                          WHERE s.business_id = b.id AND s.removed_at IS NULL) \
          AND NOT EXISTS (SELECT 1 FROM ss_daily_list_items i \
                          JOIN ss_daily_lists l ON l.id = i.list_id \
                          WHERE i.business_id = b.id \
                            AND i.state IN ('candidate', 'kept', 'queued') \
                            AND l.status IN ('drafting', 'needs_ok', 'approved', 'held', 'sending')) \
          ORDER BY b.fit_score DESC NULLS LAST, b.id DESC LIMIT ";

/// The plan of the candidate rules, for the speed proofs.
pub async fn explain_candidates(
    conn: &mut PgConnection,
    cap: i64,
    min_fit: i16,
) -> Result<String, sqlx::Error> {
    let mut query = QueryBuilder::<Postgres>::new("EXPLAIN (ANALYZE, BUFFERS) ");
    push_candidates(&mut query, cap, min_fit);
    let lines: Vec<String> = query.build_query_scalar().fetch_all(&mut *conn).await?;
    Ok(lines.join("\n"))
}

// ---- items ---------------------------------------------------------------------------------

/// What the agent is shown about one candidate. The business name and contact name are text a web
/// page or a person wrote: the agent gets them as quoted data. The number is never included.
#[derive(Debug, Clone, FromRow)]
pub struct AgentCandidate {
    /// The business's id.
    pub business_id: Uuid,
    /// Its place on the list.
    pub position: i32,
    /// The business's name, as stored.
    pub name: String,
    /// The contact name, as stored.
    pub contact_name: Option<String>,
    /// Where it is.
    pub location: Option<String>,
    /// The fit score when the list was drawn up.
    pub fit_at_prep: Option<i16>,
    /// Where the item stands: `candidate`, `kept` or `removed`.
    pub state: String,
}

/// The candidates of a list: the items the rules put on it (any of them an agent may keep or
/// drop), in order.
pub async fn agent_candidates(
    conn: &mut PgConnection,
    list_id: Uuid,
) -> Result<Vec<AgentCandidate>, sqlx::Error> {
    sqlx::query_as(
        "SELECT i.business_id, i.position, b.name, b.contact_name, b.location, i.fit_at_prep, i.state \
         FROM ss_daily_list_items i JOIN ss_businesses b ON b.id = i.business_id \
         WHERE i.list_id = $1 AND i.state IN ('candidate', 'kept', 'removed') \
         ORDER BY i.position",
    )
    .bind(list_id)
    .fetch_all(&mut *conn)
    .await
}

/// The ids of the list's candidates (the set an agent may choose from).
pub async fn candidate_ids(
    conn: &mut PgConnection,
    list_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT business_id FROM ss_daily_list_items \
         WHERE list_id = $1 AND state IN ('candidate', 'kept', 'removed')",
    )
    .bind(list_id)
    .fetch_all(&mut *conn)
    .await
}

/// One reviewed item from the agent.
#[derive(Debug, Clone)]
pub struct Reviewed {
    /// The business.
    pub business_id: Uuid,
    /// The owner's first name for the template.
    pub owner_first_name: Option<String>,
    /// The cleaned name for the template.
    pub display_name: Option<String>,
    /// Keep it on the list, or drop it.
    pub keep: bool,
    /// A short note.
    pub note: Option<String>,
}

/// Store the agent's review in one statement: kept items get their cleaned names, dropped ones
/// their note. A candidate the agent did not mention is dropped with the note `not_reviewed`: an
/// offer nobody cleaned a name for is never sent. Returns how many items are kept.
pub async fn apply_review(
    conn: &mut PgConnection,
    list_id: Uuid,
    items: &[Reviewed],
) -> Result<i64, sqlx::Error> {
    let ids: Vec<Uuid> = items.iter().map(|i| i.business_id).collect();
    let first: Vec<Option<&str>> = items
        .iter()
        .map(|i| i.owner_first_name.as_deref())
        .collect();
    let display: Vec<Option<&str>> = items.iter().map(|i| i.display_name.as_deref()).collect();
    let keep: Vec<bool> = items.iter().map(|i| i.keep).collect();
    let note: Vec<Option<&str>> = items.iter().map(|i| i.note.as_deref()).collect();
    sqlx::query(
        "UPDATE ss_daily_list_items i \
            SET state = CASE WHEN u.keep THEN 'kept' ELSE 'removed' END, \
                owner_first_name = CASE WHEN u.keep THEN u.first ELSE i.owner_first_name END, \
                display_name = CASE WHEN u.keep THEN coalesce(u.display, i.display_name) \
                                    ELSE i.display_name END, \
                note = u.note \
           FROM unnest($2::uuid[], $3::text[], $4::text[], $5::bool[], $6::text[]) \
                AS u(business_id, first, display, keep, note) \
          WHERE i.list_id = $1 AND i.business_id = u.business_id \
            AND i.state IN ('candidate', 'kept', 'removed')",
    )
    .bind(list_id)
    .bind(&ids)
    .bind(&first)
    .bind(&display)
    .bind(&keep)
    .bind(&note)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE ss_daily_list_items SET state = 'removed', note = 'not_reviewed' \
         WHERE list_id = $1 AND state = 'candidate'",
    )
    .bind(list_id)
    .execute(&mut *conn)
    .await?;
    count_state(conn, list_id, "kept").await
}

/// How many items of a list are in one state.
pub async fn count_state(
    conn: &mut PgConnection,
    list_id: Uuid,
    state: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM ss_daily_list_items WHERE list_id = $1 AND state = $2")
        .bind(list_id)
        .bind(state)
        .fetch_one(&mut *conn)
        .await
}

/// Take one item off the list. `Some(true)` when it changed, `Some(false)` when it was already off,
/// `None` when the business is not on the list or its state does not allow removing.
pub async fn remove_item(
    conn: &mut PgConnection,
    list_id: Uuid,
    business_id: Uuid,
) -> Result<Option<bool>, sqlx::Error> {
    let state: Option<String> = sqlx::query_scalar(
        "UPDATE ss_daily_list_items i SET state = 'removed' \
           FROM (SELECT state FROM ss_daily_list_items WHERE list_id = $1 AND business_id = $2 FOR UPDATE) old \
          WHERE i.list_id = $1 AND i.business_id = $2 AND i.state IN ('candidate', 'kept') \
      RETURNING old.state",
    )
    .bind(list_id)
    .bind(business_id)
    .fetch_optional(&mut *conn)
    .await?;
    if state.is_some() {
        return Ok(Some(true));
    }
    let current: Option<String> = sqlx::query_scalar(
        "SELECT state FROM ss_daily_list_items WHERE list_id = $1 AND business_id = $2",
    )
    .bind(list_id)
    .bind(business_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(match current.as_deref() {
        Some("removed") => Some(false),
        _ => None,
    })
}

/// One kept item, with what approval needs of its business.
#[derive(Debug, Clone, FromRow)]
pub struct KeptItem {
    /// The business.
    pub business_id: Uuid,
    /// The owner's first name for the template.
    pub owner_first_name: Option<String>,
    /// The cleaned name for the template.
    pub display_name: String,
    /// The business's WhatsApp number, when it still has one.
    pub wa_id: Option<String>,
    /// Whether the business is still accepted and not contacted.
    pub still_a_candidate: bool,
}

/// The kept items of a list, in order, with the business facts approval re-checks.
pub async fn kept_items(
    conn: &mut PgConnection,
    list_id: Uuid,
) -> Result<Vec<KeptItem>, sqlx::Error> {
    sqlx::query_as(
        "SELECT i.business_id, i.owner_first_name, i.display_name, b.wa_id, \
                (b.stage = 'not_contacted' AND b.accepted_at IS NOT NULL) AS still_a_candidate \
         FROM ss_daily_list_items i JOIN ss_businesses b ON b.id = i.business_id \
         WHERE i.list_id = $1 AND i.state = 'kept' \
         ORDER BY i.position",
    )
    .bind(list_id)
    .fetch_all(&mut *conn)
    .await
}

/// The businesses (of `ids`) a stop list entry names by business id rather than by number.
pub async fn stopped_by_business(
    conn: &mut PgConnection,
    ids: &[Uuid],
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT business_id FROM ss_stop_list \
         WHERE business_id = ANY($1) AND removed_at IS NULL",
    )
    .bind(ids)
    .fetch_all(&mut *conn)
    .await
}

/// Set the state of some items of a list.
pub async fn set_item_state(
    conn: &mut PgConnection,
    list_id: Uuid,
    ids: &[Uuid],
    state: &str,
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_daily_list_items SET state = $3 \
         WHERE list_id = $1 AND business_id = ANY($2) AND state = 'kept'",
    )
    .bind(list_id)
    .bind(ids)
    .bind(state)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected())
}

/// Mark items queued and tie each to its message.
pub async fn mark_queued(
    conn: &mut PgConnection,
    list_id: Uuid,
    business_ids: &[Uuid],
    message_ids: &[Uuid],
) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE ss_daily_list_items i SET state = 'queued', whatsapp_message_id = u.message_id \
           FROM unnest($2::uuid[], $3::uuid[]) AS u(business_id, message_id) \
          WHERE i.list_id = $1 AND i.business_id = u.business_id AND i.state = 'kept'",
    )
    .bind(list_id)
    .bind(business_ids)
    .bind(message_ids)
    .execute(&mut *conn)
    .await?;
    Ok(done.rows_affected())
}

/// One item as the review screen shows it.
#[derive(Debug, Clone, FromRow)]
pub struct ItemRow {
    /// The business.
    pub business_id: Uuid,
    /// Its place on the list.
    pub position: i32,
    /// The fit score when the list was drawn up.
    pub fit_at_prep: Option<i16>,
    /// The cleaned name.
    pub display_name: String,
    /// The owner's first name.
    pub owner_first_name: Option<String>,
    /// The agent's or admin's note.
    pub note: Option<String>,
    /// Why it is on the list.
    pub why: String,
    /// Where the item stands.
    pub state: String,
}

/// A keyset position in a list's items: the last row of the page before, as its fit (an unscored
/// item is -1) and business id.
pub type ItemAfter = (i16, Uuid);

/// One page of a list's items, best fit first, without the ones taken off. Asks for `limit` rows.
pub async fn items_page(
    conn: &mut PgConnection,
    list_id: Uuid,
    after: Option<ItemAfter>,
    limit: i64,
) -> Result<Vec<ItemRow>, sqlx::Error> {
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT business_id, position, fit_at_prep, display_name, owner_first_name, note, why, state \
         FROM ss_daily_list_items WHERE state <> 'removed' AND list_id = ",
    );
    query.push_bind(list_id);
    if let Some((fit, id)) = after {
        query
            .push(" AND (coalesce(fit_at_prep, -1)::int, business_id) < (")
            .push_bind(i32::from(fit))
            .push(", ")
            .push_bind(id)
            .push(")");
    }
    query
        .push(" ORDER BY coalesce(fit_at_prep, -1)::int DESC, business_id DESC LIMIT ")
        .push_bind(limit);
    query.build_query_as().fetch_all(&mut *conn).await
}

/// How a list's items stand.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemCounts {
    /// Offers on the list (not taken off).
    pub on_list: i64,
    /// Held back by the stop list.
    pub held_by_stop: i64,
    /// Left out at approval because the business was no longer a candidate.
    pub blocked: i64,
    /// Queued to send.
    pub queued: i64,
}

/// The counts of one list in one pass over its items.
pub async fn counts(conn: &mut PgConnection, list_id: Uuid) -> Result<ItemCounts, sqlx::Error> {
    let (on_list, held_by_stop, blocked, queued): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE state NOT IN ('removed', 'held_by_stop', 'blocked')), \
                count(*) FILTER (WHERE state = 'held_by_stop'), \
                count(*) FILTER (WHERE state = 'blocked'), \
                count(*) FILTER (WHERE state IN ('queued', 'sent', 'test_sent')) \
         FROM ss_daily_list_items WHERE list_id = $1",
    )
    .bind(list_id)
    .fetch_one(&mut *conn)
    .await?;
    Ok(ItemCounts {
        on_list,
        held_by_stop,
        blocked,
        queued,
    })
}

// ---- the sending number, the template and the Colony queue ---------------------------------

/// One sending number (Colony's WhatsApp connection) as lists need it.
#[derive(Debug, Clone, FromRow)]
pub struct NumberRow {
    /// The connection's id.
    pub id: Uuid,
    /// The WhatsApp account its templates belong to.
    pub waba_id: String,
    /// The brand name Meta shows.
    pub verified_name: Option<String>,
    /// How many new chats it may start in a day.
    pub daily_new_chat_cap: i32,
    /// Whether anything but the company-wide pause holds it.
    pub paused: bool,
    /// Its place among the numbers, oldest first, from 1 ("Number 1").
    pub ordinal: i64,
}

const NUMBER_SELECT: &str = "SELECT id, waba_id, verified_name, daily_new_chat_cap, \
        (owner_paused OR quality_paused OR meta_paused OR token_paused OR health_payment \
         OR health_meta) AS paused, \
        row_number() OVER (ORDER BY created_at, id) AS ordinal \
     FROM whatsapp_connections WHERE community_id = $1";

/// Every sending number, oldest first.
pub async fn numbers(conn: &mut PgConnection) -> Result<Vec<NumberRow>, sqlx::Error> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{NUMBER_SELECT} ORDER BY created_at, id"
    )))
    .bind(SS_COMMUNITY_ID)
    .fetch_all(&mut *conn)
    .await
}

/// One sending number, or `None`.
pub async fn number(conn: &mut PgConnection, id: Uuid) -> Result<Option<NumberRow>, sqlx::Error> {
    // The ordinal counts every number, so the row is picked out after it is numbered.
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT * FROM ({NUMBER_SELECT}) n WHERE n.id = $2"
    )))
    .bind(SS_COMMUNITY_ID)
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
}

/// A WhatsApp template as the list needs it.
#[derive(Debug, Clone, FromRow)]
pub struct TemplateRow {
    /// Meta's status, as Colony's sync stored it (`APPROVED`, `PENDING`, ...).
    pub status: String,
    /// The text with its `{{n}}` slots.
    pub body: String,
}

/// A template of one WhatsApp account by name and language.
pub async fn template(
    conn: &mut PgConnection,
    waba_id: &str,
    name: &str,
    language: &str,
) -> Result<Option<TemplateRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT status, body FROM whatsapp_templates \
         WHERE community_id = $1 AND waba_id = $2 AND name = $3 AND language = $4",
    )
    .bind(SS_COMMUNITY_ID)
    .bind(waba_id)
    .bind(name)
    .bind(language)
    .fetch_optional(&mut *conn)
    .await
}

/// One offer to queue in Colony's WhatsApp queue.
#[derive(Debug, Clone)]
pub struct OfferMessage {
    /// The message's id.
    pub id: Uuid,
    /// The business it is for (used to tie the message back to its list item).
    pub business_id: Uuid,
    /// The owner's number.
    pub wa_id: String,
    /// The business's cleaned name (the contact's display name).
    pub display_name: String,
    /// The rendered text.
    pub body: String,
    /// The template parameters, in slot order.
    pub params: Vec<String>,
    /// Makes the insert safe to run twice.
    pub idempotency_key: String,
}

/// Queue offers as Colony `whatsapp_messages` rows in state `queued`, from the list's number, and
/// return `(business, message)` for every offer queued (a row that already exists under its key
/// is returned too). The contact rows are made first and pinned to the list's number (a contact
/// pinned to another number is re-pinned: the offer goes from the list's number or not at all),
/// and each message row carries that connection too. `now` is the relay clock's.
pub async fn insert_offer_messages(
    conn: &mut PgConnection,
    connection: Uuid,
    template_name: &str,
    language: &str,
    offers: &[OfferMessage],
    now: DateTime<Utc>,
) -> Result<Vec<(Uuid, Uuid)>, sqlx::Error> {
    if offers.is_empty() {
        return Ok(Vec::new());
    }
    let wa: Vec<&str> = offers.iter().map(|o| o.wa_id.as_str()).collect();
    let names: Vec<&str> = offers.iter().map(|o| o.display_name.as_str()).collect();
    sqlx::query(
        "INSERT INTO whatsapp_contacts (community_id, wa_id, display_name) \
         SELECT $1, w, left(n, 200) FROM unnest($2::text[], $3::text[]) AS u(w, n) \
         ON CONFLICT (community_id, wa_id) DO NOTHING",
    )
    .bind(SS_COMMUNITY_ID)
    .bind(&wa)
    .bind(&names)
    .execute(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE whatsapp_contacts SET connection_id = $3, updated_at = $4 \
         WHERE community_id = $1 AND wa_id = ANY($2)",
    )
    .bind(SS_COMMUNITY_ID)
    .bind(&wa)
    .bind(connection)
    .bind(now)
    .execute(&mut *conn)
    .await?;

    let ids: Vec<Uuid> = offers.iter().map(|o| o.id).collect();
    let bodies: Vec<&str> = offers.iter().map(|o| o.body.as_str()).collect();
    let params: Vec<Value> = offers
        .iter()
        .map(|o| Value::Array(o.params.iter().cloned().map(Value::String).collect()))
        .collect();
    let keys: Vec<&str> = offers.iter().map(|o| o.idempotency_key.as_str()).collect();
    sqlx::query(
        "INSERT INTO whatsapp_messages \
             (community_id, id, wa_id, direction, kind, body, template_name, template_language, \
              params, state, idempotency_key, new_chat, connection_id) \
         SELECT $1, u.id, u.wa, 'out', 'template', u.body, $2, $3, u.params, 'queued', u.key, true, $9 \
           FROM unnest($4::uuid[], $5::text[], $6::text[], $7::jsonb[], $8::text[]) \
                AS u(id, wa, body, params, key) \
         ON CONFLICT (community_id, idempotency_key) DO NOTHING",
    )
    .bind(SS_COMMUNITY_ID)
    .bind(template_name)
    .bind(language)
    .bind(&ids)
    .bind(&wa)
    .bind(&bodies)
    .bind(&params)
    .bind(&keys)
    .bind(connection)
    .execute(&mut *conn)
    .await?;
    // The message each offer ended up with (an earlier run's row when the key was used).
    let business: Vec<Uuid> = offers.iter().map(|o| o.business_id).collect();
    sqlx::query_as(
        "SELECT u.business_id, m.id \
           FROM unnest($2::uuid[], $3::text[]) AS u(business_id, key) \
           JOIN whatsapp_messages m ON m.community_id = $1 AND m.idempotency_key = u.key",
    )
    .bind(SS_COMMUNITY_ID)
    .bind(&business)
    .bind(&keys)
    .fetch_all(&mut *conn)
    .await
}
