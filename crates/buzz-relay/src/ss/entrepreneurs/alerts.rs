//! Alerts, notices and needs items.
//!
//! An alert is one line the portal shows an entrepreneur ("Corner Bakery paid"). Every module that
//! has news for a person calls [`raise`] inside its own transaction, so the alert commits or rolls
//! back with the change it tells about, and then calls [`notify`] once the transaction has
//! committed, so nobody is messaged about something that was rolled back.
//!
//! Cost shape of [`raise`]: one insert and one primary key lookup of the person, whatever the size
//! of the table. [`notify`] is one call to the notices port.
//!
//! The portal reads its alerts with `GET /api/ss/team/alerts` (keyset paged, newest first, one index
//! read of `ss_entrepreneur_alerts_person_idx` stopping at the page size) and marks them read with
//! `POST /api/ss/team/alerts/read`. [`needs`] keeps the "Needs a person" list in step with the state
//! of applications, trials, commission queries and payout runs.

use axum::body::Bytes;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, TimeZone, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use buzz_core::ss::clock::Clock;

use super::auth::CurrentEntrepreneur;
use super::jobs::Job;
use super::ports::PortResult;
use super::EntrepreneurState;
use crate::ss::session::error_response;

/// The notice kind the port is given for an alert that tells a person a client wrote to them. It
/// names the WhatsApp template "You have a new message from {name} at Signal Story about
/// {business}." (notices crate, `NoticeKind::EntrepreneurMessage`).
pub const NOTICE_MESSAGE: &str = "entrepreneur_message";

/// The words of every alert the portal shows, one builder per kind. Titles and details come from
/// the Alerts, Break and Paused boards. Every string reaches the screen through its own `t(key)`
/// later; these are the English words the API sends today.
pub mod copy {
    use chrono::{Datelike, NaiveDate};
    use serde_json::{json, Value};

    /// What a builder makes: the kind, the title line and the detail under it.
    #[derive(Debug, Clone, PartialEq)]
    pub struct AlertCopy {
        /// The stable kind (`client_paid`, `paused`, ...).
        pub kind: &'static str,
        /// The first line.
        pub title: String,
        /// The second line, as `{"text": ...}` plus the facts it was made from.
        pub detail: Value,
    }

    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];

    /// The English name of a month (1 to 12).
    pub fn month_name(month: u32) -> &'static str {
        usize::try_from(month)
            .ok()
            .and_then(|m| m.checked_sub(1))
            .and_then(|m| MONTHS.get(m))
            .copied()
            .unwrap_or("")
    }

    /// "22 December".
    pub fn day_month(date: NaiveDate) -> String {
        format!("{} {}", date.day(), month_name(date.month()))
    }

    /// Whole cents as the boards write money: `R50`, `R1,500`, `R50.50`.
    pub fn rand(cents: i64) -> String {
        let sign = if cents < 0 { "-" } else { "" };
        let abs = cents.unsigned_abs();
        let (whole, rest) = (abs / 100, abs % 100);
        let digits = whole.to_string().into_bytes();
        let mut groups: Vec<&str> = digits
            .rchunks(3)
            .map(|chunk| std::str::from_utf8(chunk).unwrap_or_default())
            .collect();
        groups.reverse();
        let grouped = groups.join(",");
        if rest == 0 {
            format!("{sign}R{grouped}")
        } else {
            format!("{sign}R{grouped}.{rest:02}")
        }
    }

    fn made(kind: &'static str, title: String, text: String, facts: Value) -> AlertCopy {
        let mut detail = json!({ "text": text });
        if let (Some(map), Some(extra)) = (detail.as_object_mut(), facts.as_object()) {
            for (key, value) in extra {
                map.insert(key.clone(), value.clone());
            }
        }
        AlertCopy {
            kind,
            title,
            detail,
        }
    }

    /// A client paid: "Corner Bakery paid" over "You now earn R50 a month".
    pub fn client_paid(business: &str, monthly_cents: i64) -> AlertCopy {
        made(
            "client_paid",
            format!("{business} paid"),
            format!("You now earn {} a month", rand(monthly_cents)),
            json!({ "business": business, "monthlyCents": monthly_cents }),
        )
    }

    /// A client asked something: "Nomsa Beauty asked a question" over what they said. `from` is
    /// who wrote (the business owner), the first variable of the WhatsApp message template.
    pub fn client_asked(from: &str, business: &str, said: &str) -> AlertCopy {
        made(
            "client_asked",
            format!("{business} asked a question"),
            said.to_owned(),
            json!({ "business": business, "from": from }),
        )
    }

    /// A call back came due: "Call back due at 14:00" over the business.
    pub fn call_back_due(business: &str, at_local: &str) -> AlertCopy {
        made(
            "call_back_due",
            format!("Call back due at {at_local}"),
            business.to_owned(),
            json!({ "business": business, "at": at_local }),
        )
    }

    /// New calls on the list: "2 new calls on your list" over the business names.
    pub fn new_calls(businesses: &[&str]) -> AlertCopy {
        let n = businesses.len();
        let title = if n == 1 {
            "1 new call on your list".to_owned()
        } else {
            format!("{n} new calls on your list")
        };
        made(
            "new_calls",
            title,
            businesses.join(", "),
            json!({ "count": n }),
        )
    }

    /// A month was paid: "November paid: R800" over "To Capitec, ending 4410".
    pub fn month_paid(month: u32, cents: i64, bank: &str, last4: &str) -> AlertCopy {
        made(
            "month_paid",
            format!("{} paid: {}", month_name(month), rand(cents)),
            format!("To {bank}, ending {last4}"),
            json!({ "month": month, "cents": cents }),
        )
    }

    /// Paused after no calls for `days` days.
    pub fn paused_for_no_activity(days: i64) -> AlertCopy {
        made(
            "paused",
            "Your calls are paused".to_owned(),
            format!("You made no calls for {days} days, so we gave them to someone else."),
            json!({ "by": "sweep", "days": days }),
        )
    }

    /// Paused by an admin.
    pub fn paused_by_admin() -> AlertCopy {
        made(
            "paused",
            "Your calls are paused".to_owned(),
            "We paused your calls. Ask us if you have a question.".to_owned(),
            json!({ "by": "admin" }),
        )
    }

    /// Back at work after an admin resumed the person.
    pub fn resumed_by_admin() -> AlertCopy {
        made(
            "resumed",
            "Your calls are back".to_owned(),
            "You can take calls again.".to_owned(),
            json!({ "by": "admin" }),
        )
    }

    /// A break ran to its day.
    pub fn break_over() -> AlertCopy {
        made(
            "break_over",
            "Your break is over".to_owned(),
            "Your calls and clients are back with you.".to_owned(),
            json!({}),
        )
    }

    /// Someone else's clients came to this person while that person is away.
    pub fn covering(name: &str, until: Option<NaiveDate>) -> AlertCopy {
        let text = match until {
            Some(date) => format!("Until {}", day_month(date)),
            None => "Until they are back".to_owned(),
        };
        made(
            "covering",
            format!("You are covering for {name}"),
            text,
            json!({ "for": name }),
        )
    }
}

/// An alert that was just written, with what [`notify`] needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raised {
    /// The alert's id.
    pub id: Uuid,
    /// Who it is for.
    pub entrepreneur_id: Uuid,
    /// The stable kind.
    pub kind: String,
    /// The first line.
    pub title: String,
    /// The detail the row carries, with the facts [`notify`] renders a template from.
    pub detail: Value,
    /// Where tapping it goes, when anywhere.
    pub link: Option<String>,
    /// Whether the person wants WhatsApp copies (`ss_entrepreneurs.notify_whatsapp`).
    pub notify_whatsapp: bool,
}

/// Write one alert in the caller's transaction, stamped with the injected clock's time. The
/// clock is required, never the database time, so the test clock orders alerts like everything
/// else and a moved clock cannot make an alert jump the list.
pub async fn raise(
    conn: &mut PgConnection,
    clock: &dyn Clock,
    entrepreneur_id: Uuid,
    kind: &str,
    title: &str,
    detail: Value,
    link: Option<&str>,
) -> Result<Raised, sqlx::Error> {
    insert(
        conn,
        entrepreneur_id,
        kind,
        title,
        detail,
        link,
        clock.now(),
    )
    .await
}

/// [`raise`] at an explicit time the caller has already read from its clock (a transaction that
/// stamps several rows reads the clock once, in `absence.rs`).
pub async fn raise_at(
    conn: &mut PgConnection,
    entrepreneur_id: Uuid,
    kind: &str,
    title: &str,
    detail: Value,
    link: Option<&str>,
    at: DateTime<Utc>,
) -> Result<Raised, sqlx::Error> {
    insert(conn, entrepreneur_id, kind, title, detail, link, at).await
}

async fn insert(
    conn: &mut PgConnection,
    entrepreneur_id: Uuid,
    kind: &str,
    title: &str,
    detail: Value,
    link: Option<&str>,
    at: DateTime<Utc>,
) -> Result<Raised, sqlx::Error> {
    let detail_for_row = detail.clone();
    let (id, notify_whatsapp): (Uuid, bool) = sqlx::query_as(
        "WITH made AS ( \
             INSERT INTO ss_entrepreneur_alerts \
                 (entrepreneur_id, kind, title, detail, link, created_at) \
             VALUES ($1, $2, $3, $4, $5, $6) \
             RETURNING id) \
         SELECT made.id, e.notify_whatsapp \
           FROM made JOIN ss_entrepreneurs e ON e.id = $1",
    )
    .bind(entrepreneur_id)
    .bind(kind)
    .bind(title)
    .bind(detail)
    .bind(link)
    .bind(at)
    .fetch_one(&mut *conn)
    .await?;
    Ok(Raised {
        id,
        entrepreneur_id,
        kind: kind.to_owned(),
        title: title.to_owned(),
        detail: detail_for_row,
        link: link.map(str::to_owned),
        notify_whatsapp,
    })
}

/// The WhatsApp template variables for an alert, when its kind has a template whose variables
/// the alert's detail carries. Only `client_asked` has one today: the notices crate's
/// `EntrepreneurMessage` template ("You have a new message from {name} at Signal Story about
/// {business}.", variables `sender_name` and `business_name`, from the detail's `from` and
/// `business`). Every other kind has no template, so no WhatsApp copy is sent for it and the
/// alert row on the person's screen is the only copy. A kind whose detail lacks a variable is
/// not sent either: a template rendered with a missing variable must never leave.
fn template_vars(raised: &Raised) -> Option<Vec<String>> {
    if raised.kind != "client_asked" {
        return None;
    }
    let template = ss_notices::template_for(ss_notices::NoticeKind::EntrepreneurMessage)?;
    let from = raised.detail.get("from")?.as_str()?;
    let business = raised.detail.get("business")?.as_str()?;
    let vars = vec![from.to_owned(), business.to_owned()];
    if vars.len() != template.variables.len() {
        return None;
    }
    Some(vars)
}

/// Tell the person on WhatsApp, after the transaction that wrote the alert has committed. Does
/// nothing when they turned WhatsApp copies off, and nothing for a kind with no template (see
/// [`template_vars`]). The quiet hours, the daily cap and the template rendering belong to the
/// notices port. A failure here has already committed with the alert row, so callers record and
/// retry it instead of reporting the committed change as failed (see `send_notices`).
pub async fn notify(state: &EntrepreneurState, raised: &Raised) -> PortResult<()> {
    if !raised.notify_whatsapp {
        return Ok(());
    }
    let Some(vars) = template_vars(raised) else {
        tracing::debug!(kind = %raised.kind, alert = %raised.id, "no WhatsApp template for this alert kind, not sending");
        return Ok(());
    };
    state
        .ports
        .notices
        .notify_entrepreneur(raised.entrepreneur_id, NOTICE_MESSAGE, &vars)
        .await
}

// ---- the portal's alert list ----------------------------------------------------------------

/// Alerts in a page when the caller does not say.
pub const DEFAULT_LIMIT: u16 = 30;
/// The most alerts one page may hold.
pub const MAX_LIMIT: u16 = 100;
/// The most ids one read request may name.
const MAX_READ_IDS: usize = 200;

/// Where the next page starts: the last alert of the page before, as (time, id).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    /// The last alert's time, to the microsecond.
    pub created_at: DateTime<Utc>,
    /// The last alert's id, which breaks ties between alerts made at the same instant.
    pub id: Uuid,
}

impl std::fmt::Display for Cursor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.created_at.timestamp_micros(), self.id)
    }
}

impl std::str::FromStr for Cursor {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let (micros, id) = text.split_once('.').ok_or(())?;
        let micros: i64 = micros.parse().map_err(|_| ())?;
        Ok(Cursor {
            created_at: Utc.timestamp_micros(micros).single().ok_or(())?,
            id: Uuid::parse_str(id).map_err(|_| ())?,
        })
    }
}

#[derive(Deserialize)]
struct ListQuery {
    cursor: Option<String>,
    limit: Option<u16>,
}

/// The first page of a person's alerts ($1 person, $2 page size plus one), newest first.
pub(crate) const LIST_FIRST_SQL: &str =
    "SELECT id, kind, title, detail, link, read_at, created_at \
       FROM ss_entrepreneur_alerts WHERE entrepreneur_id = $1 \
      ORDER BY created_at DESC, id DESC LIMIT $2";

/// A later page ($1 person, $2 and $3 the last alert's time and id, $4 page size plus one).
pub(crate) const LIST_AFTER_SQL: &str =
    "SELECT id, kind, title, detail, link, read_at, created_at \
       FROM ss_entrepreneur_alerts \
      WHERE entrepreneur_id = $1 AND (created_at, id) < ($2, $3) \
      ORDER BY created_at DESC, id DESC LIMIT $4";

/// How many alerts of a person ($1) are unread.
pub(crate) const UNREAD_SQL: &str =
    "SELECT count(*) FROM ss_entrepreneur_alerts WHERE entrepreneur_id = $1 AND read_at IS NULL";

/// Mark every unread alert of a person ($1) read at $2.
pub(crate) const MARK_ALL_SQL: &str = "UPDATE ss_entrepreneur_alerts SET read_at = $2 \
      WHERE entrepreneur_id = $1 AND read_at IS NULL";

type AlertRow = (
    Uuid,
    String,
    String,
    Value,
    Option<String>,
    Option<DateTime<Utc>>,
    DateTime<Utc>,
);

fn row_json((id, kind, title, detail, link, read_at, created_at): AlertRow) -> Value {
    json!({
        "id": id,
        "kind": kind,
        "title": title,
        "detail": detail,
        "link": link,
        "unread": read_at.is_none(),
        "at": created_at,
    })
}

fn refused(status: StatusCode, code: &'static str, message: &'static str) -> Response {
    error_response(status, code, message)
}

fn unavailable(what: &str, error: &dyn std::fmt::Display) -> Response {
    tracing::error!(error = %error, "entrepreneur alerts: {what} failed");
    error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        "unavailable",
        "Try again in a moment.",
    )
}

/// `GET /api/ss/team/alerts?cursor=&limit=`: the signed-in person's alerts, newest first, with the
/// number still unread. One page is one read of `ss_entrepreneur_alerts_person_idx` that stops at
/// `limit + 1` rows, and the unread count is one index only read of `ss_entrepreneur_alerts_unread_idx`.
async fn list_alerts(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    Query(query): Query<ListQuery>,
) -> Response {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let cursor = match query.cursor.as_deref() {
        None | Some("") => None,
        Some(text) => match text.parse::<Cursor>() {
            Ok(cursor) => Some(cursor),
            Err(()) => {
                return refused(
                    StatusCode::BAD_REQUEST,
                    "bad_cursor",
                    "That page is not valid.",
                )
            }
        },
    };
    let fetch = i64::from(limit) + 1;
    let rows: Result<Vec<AlertRow>, sqlx::Error> = match cursor {
        None => {
            sqlx::query_as(LIST_FIRST_SQL)
                .bind(me.id)
                .bind(fetch)
                .fetch_all(&state.pool)
                .await
        }
        Some(after) => {
            sqlx::query_as(LIST_AFTER_SQL)
                .bind(me.id)
                .bind(after.created_at)
                .bind(after.id)
                .bind(fetch)
                .fetch_all(&state.pool)
                .await
        }
    };
    let mut rows = match rows {
        Ok(rows) => rows,
        Err(e) => return unavailable("list", &e),
    };
    let more = rows.len() > usize::from(limit);
    rows.truncate(usize::from(limit));
    let next = if more {
        rows.last().map(|(id, _, _, _, _, _, created_at)| Cursor {
            created_at: *created_at,
            id: *id,
        })
    } else {
        None
    };
    let unread = match unread_count(&state.pool, me.id).await {
        Ok(n) => n,
        Err(e) => return unavailable("unread count", &e),
    };
    Json(json!({
        "alerts": rows.into_iter().map(row_json).collect::<Vec<_>>(),
        "unread": unread,
        "nextCursor": next.map(|c| c.to_string()),
    }))
    .into_response()
}

async fn unread_count(pool: &sqlx::PgPool, who: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(UNREAD_SQL)
        .bind(who)
        .fetch_one(pool)
        .await
}

#[derive(Deserialize)]
struct ReadBody {
    ids: Option<Vec<Uuid>>,
}

/// `POST /api/ss/team/alerts/read { ids? }`: mark the named alerts read, or every unread one when
/// no ids are named. Every id must be the signed-in person's own: one that is not (another
/// person's, or none at all) answers `404 not_found` for the whole request and changes nothing, so
/// a stranger learns nothing about other people's alerts.
async fn read_alerts(
    State(state): State<EntrepreneurState>,
    me: CurrentEntrepreneur,
    body: Bytes,
) -> Response {
    let ids = if body.iter().all(u8::is_ascii_whitespace) {
        None
    } else {
        match serde_json::from_slice::<ReadBody>(&body) {
            Ok(parsed) => parsed.ids,
            Err(_) => {
                return refused(
                    StatusCode::BAD_REQUEST,
                    "bad_body",
                    "That request is not valid.",
                )
            }
        }
    };
    let now = state.clock.now();
    let marked: Result<u64, Response> = async {
        let mut tx = state
            .pool
            .begin()
            .await
            .map_err(|e| unavailable("begin", &e))?;
        let marked = match ids {
            None => sqlx::query(MARK_ALL_SQL)
                .bind(me.id)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(|e| unavailable("mark all", &e))?
                .rows_affected(),
            Some(mut ids) => {
                ids.sort_unstable();
                ids.dedup();
                if ids.len() > MAX_READ_IDS {
                    return Err(refused(
                        StatusCode::UNPROCESSABLE_ENTITY,
                        "too_many",
                        "Name at most 200 alerts at a time.",
                    ));
                }
                let mine: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM ss_entrepreneur_alerts \
                      WHERE entrepreneur_id = $1 AND id = ANY($2)",
                )
                .bind(me.id)
                .bind(&ids)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| unavailable("check ids", &e))?;
                if usize::try_from(mine).ok() != Some(ids.len()) {
                    return Err(refused(
                        StatusCode::NOT_FOUND,
                        "not_found",
                        "No such alert.",
                    ));
                }
                sqlx::query(
                    "UPDATE ss_entrepreneur_alerts SET read_at = $3 \
                      WHERE entrepreneur_id = $1 AND id = ANY($2) AND read_at IS NULL",
                )
                .bind(me.id)
                .bind(&ids)
                .bind(now)
                .execute(&mut *tx)
                .await
                .map_err(|e| unavailable("mark", &e))?
                .rows_affected()
            }
        };
        tx.commit().await.map_err(|e| unavailable("commit", &e))?;
        Ok(marked)
    }
    .await;
    let marked = match marked {
        Ok(n) => n,
        Err(response) => return response,
    };
    let unread = match unread_count(&state.pool, me.id).await {
        Ok(n) => n,
        Err(e) => return unavailable("unread count", &e),
    };
    Json(json!({ "read": marked, "unread": unread })).into_response()
}

// ---- needs a person -------------------------------------------------------------------------

/// The items entrepreneurs put on the "Needs a person" list, and who may act on each.
///
/// Phase 3 owns the Needs registry and the screen; until its sources are registered these four
/// kinds are raised through the [`NeedsPort`](super::ports::NeedsPort) by [`sync`], and
/// [`permissions_for`] says which permissions the registration must attach to each kind.
pub mod needs {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use buzz_core::ss::roles::Permission;
    use buzz_core::ss_entrepreneurs::lifecycle;
    use chrono::{FixedOffset, NaiveDate, Offset, Utc};
    use sqlx::PgConnection;
    use uuid::Uuid;

    use super::{EntrepreneurState, Job};
    use crate::ss::entrepreneurs::jobs::JobError;
    use crate::ss::entrepreneurs::ports::NeedsPort;
    use crate::ss::settings;

    /// A new application waits for a decision. The subject is the person.
    pub const APPLICATION: &str = "entrepreneur_application";
    /// A person on trial has made their trial calls and waits for a review. The subject is the person.
    pub const TRIAL_READY: &str = "entrepreneur_trial_ready";
    /// A person asks about a step credit. The subject is the query.
    pub const COMMISSION_QUERY: &str = "commission_query";
    /// A payout run is drafted and its pay date has come. The subject is the run.
    pub const PAYOUT_RUN_READY: &str = "payout_run_ready";

    /// Every kind with the permissions that may see and act on it.
    pub const KINDS: [(&str, &[Permission]); 4] = [
        (APPLICATION, &[Permission::ApproveEntrepreneurs]),
        (TRIAL_READY, &[Permission::ApproveEntrepreneurs]),
        (
            COMMISSION_QUERY,
            &[
                Permission::ApproveEntrepreneurs,
                Permission::ChangePricesCommission,
            ],
        ),
        (PAYOUT_RUN_READY, &[Permission::ApprovePayoutsRefunds]),
    ];

    /// The permissions that may act on an item of `kind` (none for a kind that is not ours).
    pub fn permissions_for(kind: &str) -> &'static [Permission] {
        KINDS
            .iter()
            .find(|(name, _)| *name == kind)
            .map_or(&[], |(_, permissions)| *permissions)
    }

    /// The registry entry for `kind`, checked against the permission registry
    /// (`Permission::ALL`): the kind must be one of [`KINDS`] and every permission it names
    /// must be a registered permission. [`sync`] raises only through this check, so a kind
    /// dropped from the table, or one naming a permission nobody holds, fails the run instead
    /// of putting an item on the list that nobody may act on.
    pub fn registry_entry(kind: &str) -> Result<&'static [Permission], JobError> {
        let permissions = permissions_for(kind);
        if permissions.is_empty() {
            return Err(JobError::Other(format!(
                "needs kind {kind} is not in the registry"
            )));
        }
        check_permissions_registered(kind, permissions, &Permission::ALL)?;
        Ok(permissions)
    }

    /// The subset check [`registry_entry`] runs against `Permission::ALL`: every permission the
    /// kind names must be one the registry holds. Kept apart so the failing branch is testable
    /// with a registry that does not hold a permission.
    fn check_permissions_registered(
        kind: &str,
        permissions: &[Permission],
        registry: &[Permission],
    ) -> Result<(), JobError> {
        if permissions
            .iter()
            .any(|permission| !registry.contains(permission))
        {
            return Err(JobError::Other(format!(
                "needs kind {kind} names a permission outside the registry"
            )));
        }
        Ok(())
    }

    /// Raise one item through the registry check above.
    async fn raise_item(
        needs: &dyn NeedsPort,
        conn: &mut PgConnection,
        kind: &str,
        subject_id: Uuid,
        text: &str,
    ) -> Result<(), JobError> {
        registry_entry(kind)?;
        needs
            .raise(conn, kind, subject_id, text)
            .await
            .map_err(|e| JobError::Other(e.to_string()))
    }

    /// The subjects that still have an open item of `kind`. A clear read joins its terminal
    /// source rows against this set (set-based, by the source row's primary key), so a row
    /// whose item was cleared leaves the read and the next run does not re-return it.
    async fn open_subjects(
        needs: &dyn NeedsPort,
        conn: &mut PgConnection,
        kind: &str,
    ) -> Result<Vec<Uuid>, JobError> {
        needs
            .open_items(conn, kind)
            .await
            .map_err(|e| JobError::Other(e.to_string()))
    }

    /// Clear one item, counting it only when an open item actually closed.
    async fn clear_item(
        needs: &dyn NeedsPort,
        conn: &mut PgConnection,
        kind: &str,
        subject_id: Uuid,
        out: &mut Synced,
    ) -> Result<(), JobError> {
        if needs
            .clear(conn, kind, subject_id)
            .await
            .map_err(|e| JobError::Other(e.to_string()))?
        {
            out.cleared += 1;
        }
        Ok(())
    }

    /// How often the sync job runs.
    const SYNC_EVERY: Duration = Duration::from_secs(300);

    /// The most items of one kind raised, or cleared, in one run.
    const MAX_OPEN: i64 = 500;

    /// What one [`sync`] did.
    #[derive(Debug, Default, PartialEq, Eq)]
    pub struct Synced {
        /// Items raised (the port keeps one open item per kind and subject, so this includes the
        /// ones that were already open).
        pub raised: usize,
        /// Items cleared: only ones an open item actually closed.
        pub cleared: usize,
    }

    /// Raise every item that is needed now and clear every item that stopped being needed,
    /// however long ago it stopped: a relay that was down for weeks must not leave decided
    /// applications, answered queries and approved runs on the list forever. Each clear read
    /// selects only terminal source rows that still have an open item (the port's open items
    /// for the kind, joined set-based on the subject id), oldest first and bounded per run, so
    /// a cleared item leaves the read: a backlog always progresses past items already cleared,
    /// and `cleared` counts only items a run actually closed. Safe to run again at any time and
    /// from two machines: the port keeps one open item per kind and subject, and clearing an
    /// item that is not open does nothing and is not counted.
    pub async fn sync(state: &EntrepreneurState) -> Result<Synced, JobError> {
        let now = state.clock.now();
        let today = now
            .with_timezone(&FixedOffset::east_opt(2 * 3600).unwrap_or_else(|| Utc.fix()))
            .date_naive();
        let mut tx = state.pool.begin().await?;
        let mut out = Synced::default();
        raise_and_clear(state, &mut tx, today, &mut out).await?;
        tx.commit().await?;
        Ok(out)
    }

    async fn trial_calls_needed(conn: &mut PgConnection) -> Result<u32, JobError> {
        settings::get_conn(conn, "entrepreneurs.trial_calls")
            .await
            .map_err(|e| JobError::Other(e.to_string()))?
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| {
                JobError::Other("setting entrepreneurs.trial_calls is not a number".into())
            })
    }

    /// People on trial with their recorded trial call count ($1 the page size), set-based: one
    /// grouped read over the trial people (at most [`MAX_OPEN`]) instead of a correlated count
    /// per person.
    pub(crate) const TRIAL_READY_SQL: &str = "SELECT e.id, e.name, count(DISTINCT c.id) \
           FROM ss_entrepreneurs e \
           LEFT JOIN ss_call_attempts a ON a.entrepreneur_id = e.id \
           LEFT JOIN ss_calls c ON c.id = a.call_id AND c.is_trial \
          WHERE e.status = 'trial' \
          GROUP BY e.id, e.name ORDER BY e.id LIMIT $1";

    /// Decided applications whose person still has an open item ($1 the open subjects, $2 the
    /// page size), oldest first. The open-subject filter is what lets a run progress: a cleared
    /// application is no longer in `$1`, so it never occupies the page again.
    pub(crate) const APPLICATION_CLEARS_SQL: &str = "SELECT a.entrepreneur_id \
           FROM ss_applications a \
           JOIN ss_entrepreneurs e ON e.id = a.entrepreneur_id \
          WHERE a.decided_at IS NOT NULL AND e.status <> 'applied' \
            AND a.entrepreneur_id = ANY($1) \
          ORDER BY a.decided_at, a.entrepreneur_id LIMIT $2";

    /// People who moved on from trial and still have an open item ($1, $2 as above), oldest
    /// first. The trial-call existence probe runs only for the open subjects.
    pub(crate) const TRIAL_CLEARS_SQL: &str = "SELECT e.id FROM ss_entrepreneurs e \
          WHERE e.id = ANY($1) AND e.status <> 'trial' \
            AND (e.active_from IS NOT NULL OR e.left_at IS NOT NULL) \
            AND EXISTS (SELECT 1 FROM ss_call_attempts a \
                          JOIN ss_calls c ON c.id = a.call_id AND c.is_trial \
                         WHERE a.entrepreneur_id = e.id) \
          ORDER BY coalesce(e.active_from, e.left_at), e.id LIMIT $2";

    /// Answered commission queries that still have an open item ($1, $2 as above), oldest first.
    pub(crate) const COMMISSION_CLEARS_SQL: &str = "SELECT id FROM ss_commission_queries \
          WHERE id = ANY($1) AND state IN ('granted', 'kept') \
          ORDER BY decided_at NULLS LAST, id LIMIT $2";

    async fn raise_and_clear(
        state: &EntrepreneurState,
        conn: &mut PgConnection,
        today: NaiveDate,
        out: &mut Synced,
    ) -> Result<(), JobError> {
        let needs = &state.ports.needs;

        // New applications: waiting for a decision (ss_entrepreneurs_status_idx).
        let waiting: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id, name FROM ss_entrepreneurs WHERE status = 'applied' \
              ORDER BY created_at, id LIMIT $1",
        )
        .bind(MAX_OPEN)
        .fetch_all(&mut *conn)
        .await?;
        for (id, name) in &waiting {
            raise_item(
                needs.as_ref(),
                conn,
                APPLICATION,
                *id,
                &format!("{name} applied"),
            )
            .await?;
            out.raised += 1;
        }
        // Every decided application whose person is no longer waiting and who still has an
        // open item, oldest first, however long ago it was decided: an item left by a long
        // downtime still clears, and a cleared one leaves the read, so the page always
        // progresses past items already cleared.
        let open_applications = open_subjects(needs.as_ref(), conn, APPLICATION).await?;
        let decided: Vec<(Uuid,)> = sqlx::query_as(APPLICATION_CLEARS_SQL)
            .bind(&open_applications)
            .bind(MAX_OPEN)
            .fetch_all(&mut *conn)
            .await?;
        for (id,) in decided {
            clear_item(needs.as_ref(), conn, APPLICATION, id, out).await?;
        }

        // Trial ready: enough recorded trial calls, still on trial.
        let needed = trial_calls_needed(conn).await?;
        let ready: Vec<(Uuid, String, i64)> = sqlx::query_as(TRIAL_READY_SQL)
            .bind(MAX_OPEN)
            .fetch_all(&mut *conn)
            .await?;
        for (id, name, recorded) in ready {
            if lifecycle::trial_done(u32::try_from(recorded).unwrap_or(u32::MAX), needed) {
                raise_item(
                    needs.as_ref(),
                    conn,
                    TRIAL_READY,
                    id,
                    &format!("{name} finished the trial calls"),
                )
                .await?;
                out.raised += 1;
            }
        }
        // Moved on from trial: no longer on trial, became active or left, and has trial calls
        // recorded (only someone who finished the trial calls can have an open trial item).
        // However long ago they moved on, so a long downtime still clears; only people who
        // still have an open item are read, so cleared ones leave the page for good.
        let open_trials = open_subjects(needs.as_ref(), conn, TRIAL_READY).await?;
        let moved_on: Vec<(Uuid,)> = sqlx::query_as(TRIAL_CLEARS_SQL)
            .bind(&open_trials)
            .bind(MAX_OPEN)
            .fetch_all(&mut *conn)
            .await?;
        for (id,) in moved_on {
            clear_item(needs.as_ref(), conn, TRIAL_READY, id, out).await?;
        }

        // Commission queries nobody has decided (ss_commission_queries_undecided_idx).
        let open: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
            "SELECT q.id, e.name, b.name \
               FROM ss_commission_queries q \
               JOIN ss_entrepreneurs e ON e.id = q.entrepreneur_id \
               LEFT JOIN ss_businesses b ON b.id = q.business_id \
              WHERE q.state IN ('open', 'asked') ORDER BY q.created_at, q.id LIMIT $1",
        )
        .bind(MAX_OPEN)
        .fetch_all(&mut *conn)
        .await?;
        for (id, who, business) in &open {
            let text = match business {
                Some(business) => format!("{who} asks about {business}"),
                None => format!("{who} asks about a client"),
            };
            raise_item(needs.as_ref(), conn, COMMISSION_QUERY, *id, &text).await?;
            out.raised += 1;
        }
        // Answered, and still has an open item: cleared ones leave this read, so their rows
        // cannot occupy the page and hide a later answered query.
        let open_queries = open_subjects(needs.as_ref(), conn, COMMISSION_QUERY).await?;
        let answered: Vec<(Uuid,)> = sqlx::query_as(COMMISSION_CLEARS_SQL)
            .bind(&open_queries)
            .bind(MAX_OPEN)
            .fetch_all(&mut *conn)
            .await?;
        for (id,) in answered {
            clear_item(needs.as_ref(), conn, COMMISSION_QUERY, id, out).await?;
        }

        // Payout runs: drafted, and the pay date has come. A draft whose date is still ahead (or
        // is ahead again, the test clock having moved back) has no item. Every run is read (a
        // handful a year), so a run approved during a long downtime still clears.
        let runs: Vec<(Uuid, String, String, bool)> = sqlx::query_as(
            "SELECT id, to_char(month, 'FMMonth'), state, pay_date <= $1 \
               FROM ss_payout_runs ORDER BY month, id",
        )
        .bind(today)
        .fetch_all(&mut *conn)
        .await?;
        let open_runs = open_subjects(needs.as_ref(), conn, PAYOUT_RUN_READY).await?;
        let open_runs: BTreeSet<Uuid> = open_runs.into_iter().collect();
        for (id, month, state_now, due) in runs {
            if state_now == "draft" && due {
                raise_item(
                    needs.as_ref(),
                    conn,
                    PAYOUT_RUN_READY,
                    id,
                    &format!("The {month} payout is ready to approve"),
                )
                .await?;
                out.raised += 1;
            } else if open_runs.contains(&id) {
                clear_item(needs.as_ref(), conn, PAYOUT_RUN_READY, id, out).await?;
            }
        }
        Ok(())
    }

    /// The sync job.
    pub fn job() -> Job {
        Job::new("entrepreneur_needs_sync", SYNC_EVERY, |state| async move {
            sync(&state).await.map(|_| ())
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Guard: every kind `sync` can raise is in the registry with exactly the brief's
        /// permissions, and every one of those permissions is a registered permission
        /// (`Permission::ALL`, the registry). An unregistered kind is refused, which is what
        /// `raise_item` enforces on every raise.
        #[test]
        fn every_kind_is_registered_with_registered_permissions() {
            let want: [(&str, &[Permission]); 4] = [
                (APPLICATION, &[Permission::ApproveEntrepreneurs]),
                (TRIAL_READY, &[Permission::ApproveEntrepreneurs]),
                (
                    COMMISSION_QUERY,
                    &[
                        Permission::ApproveEntrepreneurs,
                        Permission::ChangePricesCommission,
                    ],
                ),
                (PAYOUT_RUN_READY, &[Permission::ApprovePayoutsRefunds]),
            ];
            assert_eq!(KINDS.len(), want.len());
            for (kind, permissions) in want {
                assert_eq!(
                    registry_entry(kind).expect("registered"),
                    permissions,
                    "{kind}"
                );
                assert_eq!(permissions_for(kind), permissions, "{kind}");
                for permission in permissions {
                    assert!(
                        Permission::ALL.contains(permission),
                        "{permission:?} is not a registered permission"
                    );
                }
            }
            assert!(registry_entry("no_such_kind").is_err());
            assert!(permissions_for("no_such_kind").is_empty());
        }

        /// Guard (NEW-2): the `Permission::ALL` subset branch refuses a permission the registry
        /// does not hold. Deleting the check in `check_permissions_registered` makes the
        /// refusal case pass silently, so this test fails.
        #[test]
        fn a_permission_outside_the_registry_is_refused() {
            let registry = [Permission::ApprovePayoutsRefunds];
            assert!(
                check_permissions_registered(
                    APPLICATION,
                    &[Permission::ApproveEntrepreneurs],
                    &registry,
                )
                .is_err(),
                "a permission outside the registry was accepted"
            );
            assert!(
                check_permissions_registered(
                    PAYOUT_RUN_READY,
                    &[Permission::ApprovePayoutsRefunds],
                    &registry,
                )
                .is_ok(),
                "a registered permission was refused"
            );
            assert!(
                check_permissions_registered(APPLICATION, &[], &[]).is_ok(),
                "no permissions names nothing outside the registry"
            );
        }
    }
}

/// The HTTP routes of this module: the portal's alert list and the read marks.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new()
        .route("/api/ss/team/alerts", get(list_alerts))
        .route("/api/ss/team/alerts/read", post(read_alerts))
}

/// The scheduled jobs of this module: the needs sync.
pub fn jobs() -> Vec<Job> {
    vec![needs::job()]
}

#[cfg(test)]
mod tests {
    use super::copy;

    #[test]
    fn money_is_written_the_way_the_boards_write_it() {
        assert_eq!(copy::rand(5000), "R50");
        assert_eq!(copy::rand(80000), "R800");
        assert_eq!(copy::rand(150000), "R1,500");
        assert_eq!(copy::rand(5050), "R50.50");
        assert_eq!(copy::rand(0), "R0");
    }
}
