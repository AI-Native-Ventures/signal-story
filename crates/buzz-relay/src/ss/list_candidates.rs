//! The Messenger's tools for preparing a daily list (P2-T26), and the rules for the names it
//! cleans.
//!
//! Both routes take the job's claim token (`Authorization: Bearer`) and work only on the list the
//! job was given, for a `messenger_prepare_list` job:
//!
//! * `GET /api/ss/agent/lists/{id}/candidates`: the businesses the rules put on the list, as
//!   quoted data (the business name and contact name are text from the web and from people). Never
//!   a phone number.
//! * `POST /api/ss/agent/lists/{id}/submit { items: [{ businessId, ownerFirstName, displayName,
//!   keep, note }] }`: the review. Every id must be one of the list's candidates (`422
//!   not_a_candidate` and nothing changes otherwise: the agent cannot add a business). A kept item
//!   needs `ownerFirstName` (1 to 40 letters) and `displayName` (1 to 60 characters, no URL, no
//!   "@", no line break, no long run of digits). A candidate the agent leaves out is dropped. The
//!   list becomes `needs_ok`. The same job may submit again until an admin acts.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgConnection;
use uuid::Uuid;

use buzz_core::ss::jobs::JobType;
use buzz_core::ss::number_filter::strip_numbers;
use buzz_db::ss_daily_lists::{self as store, Reviewed};

use super::activity::{self, Actor, Entry, Target};
use super::daily_lists::{DailyListsState, MAX_ITEMS};
use super::job_token::{self, JobAuth};
use super::permission::ApiError;

/// The most characters of an owner's first name.
pub const MAX_FIRST_NAME_CHARS: usize = 40;
/// The most characters of a display name.
pub const MAX_DISPLAY_NAME_CHARS: usize = 60;
/// The most characters of a note.
pub const MAX_NOTE_CHARS: usize = 200;

fn refuse(status: axum::http::StatusCode, code: &'static str, message: &'static str) -> Response {
    ApiError {
        status,
        code,
        message,
    }
    .into_response()
}

fn unprocessable(code: &'static str, message: &'static str) -> Response {
    refuse(axum::http::StatusCode::UNPROCESSABLE_ENTITY, code, message)
}

/// An owner's first name for the template: 1 to 40 letters. A hyphen or an apostrophe inside a name
/// ("Mary-Anne", "O'Neil") is allowed; digits, spaces and everything else are not. Returns the name
/// trimmed, or `None`.
pub fn clean_owner_first_name(raw: &str) -> Option<String> {
    let name = raw.trim();
    let count = name.chars().count();
    if count == 0 || count > MAX_FIRST_NAME_CHARS {
        return None;
    }
    let inside = |c: char| c == '-' || c == '\'' || c == '\u{2019}';
    let ok = name.chars().all(|c| c.is_alphabetic() || inside(c))
        && name.chars().next().is_some_and(char::is_alphabetic)
        && name.chars().last().is_some_and(char::is_alphabetic);
    ok.then(|| name.to_owned())
}

/// Whether one word looks like a web address: `www.`, a scheme, or `name.tld` with a tld of two
/// letters or more ("sunrise.co", "x.com").
fn looks_like_a_link(word: &str) -> bool {
    let lower = word.to_lowercase();
    if lower.contains("://") || lower.starts_with("www.") {
        return true;
    }
    let mut parts = lower.split('.');
    let Some(mut previous) = parts.next() else {
        return false;
    };
    for part in parts {
        let tld_letters = part.chars().take_while(|c| c.is_alphabetic()).count();
        if !previous.is_empty() && previous.chars().any(char::is_alphanumeric) && tld_letters >= 2 {
            return true;
        }
        previous = part;
    }
    false
}

/// A name for the template's business slot: 1 to 60 characters, no line break or control
/// character, no "@", no link, and nothing that could be a phone number (nine or more digits in a
/// run). Returns the name trimmed, or `None`.
pub fn clean_display_name(raw: &str) -> Option<String> {
    let name = raw.trim();
    let count = name.chars().count();
    if count == 0 || count > MAX_DISPLAY_NAME_CHARS {
        return None;
    }
    if name
        .chars()
        .any(|c| c.is_control() || c == '\u{2028}' || c == '\u{2029}')
        || name.contains('@')
    {
        return None;
    }
    if name.split_whitespace().any(looks_like_a_link) {
        return None;
    }
    if strip_numbers(name) != name {
        return None;
    }
    Some(name.to_owned())
}

/// A note: up to 200 characters, no control characters. Empty is no note.
pub fn clean_note(raw: &str) -> Option<Option<String>> {
    let note = raw.trim();
    if note.chars().count() > MAX_NOTE_CHARS || note.chars().any(char::is_control) {
        return None;
    }
    Some((!note.is_empty()).then(|| note.to_owned()))
}

/// Check that the token belongs to a `messenger_prepare_list` job for this list.
fn scoped(auth: &JobAuth, list_id: Uuid) -> Result<(), Box<Response>> {
    if auth.job_type != JobType::MessengerPrepareList || !auth.scope.allows_list(list_id) {
        return Err(Box::new(refuse(
            axum::http::StatusCode::FORBIDDEN,
            "out_of_scope",
            "This job may not use that list.",
        )));
    }
    Ok(())
}

fn not_drafting(status: &str) -> Response {
    (
        axum::http::StatusCode::CONFLICT,
        Json(json!({
            "error": "list_not_drafting",
            "message": "This list is not waiting for a review.",
            "status": status,
        })),
    )
        .into_response()
}

/// Whether the job may still review the list: it is drafting, or this very job already submitted
/// and no admin has acted.
fn may_review(status: &str, prepared_by: Option<Uuid>, job: Uuid) -> bool {
    status == "drafting" || (status == "needs_ok" && prepared_by == Some(job))
}

async fn candidates(
    State(st): State<DailyListsState>,
    auth: JobAuth,
    Path(list_id): Path<Uuid>,
) -> Result<Response, Response> {
    scoped(&auth, list_id).map_err(|e| *e)?;
    let db = |e: sqlx::Error| ApiError::from(e).into_response();
    let mut conn = st.pool.acquire().await.map_err(db)?;
    let list = store::get(&mut conn, list_id)
        .await
        .map_err(db)?
        .ok_or_else(|| ApiError::not_found().into_response())?;
    if !may_review(&list.status, list.prepared_job_id, auth.job_id) {
        return Err(not_drafting(&list.status));
    }
    let rows = store::agent_candidates(&mut conn, list_id)
        .await
        .map_err(db)?;
    Ok(Json(json!({
        "listId": list_id,
        "candidates": rows.iter().map(|c| json!({
            "businessId": c.business_id,
            "position": c.position,
            "name": c.name,
            "contactName": c.contact_name,
            "location": c.location,
            "fit": c.fit_at_prep,
        })).collect::<Vec<Value>>(),
    }))
    .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SubmitBody {
    items: Vec<SubmitItem>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct SubmitItem {
    business_id: Uuid,
    #[serde(default)]
    owner_first_name: Option<String>,
    #[serde(default)]
    display_name: Option<String>,
    keep: bool,
    #[serde(default)]
    note: Option<String>,
}

async fn owner_of(conn: &mut PgConnection, slug: &str) -> Result<Uuid, sqlx::Error> {
    sqlx::query_scalar("SELECT owner_admin_id FROM ss_agents WHERE slug = $1")
        .bind(slug)
        .fetch_one(&mut *conn)
        .await
}

async fn submit(
    State(st): State<DailyListsState>,
    headers: HeaderMap,
    Path(list_id): Path<Uuid>,
    body: Bytes,
) -> Result<Response, Response> {
    let db = |e: sqlx::Error| ApiError::from(e).into_response();
    let body: SubmitBody = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request("bad_body", "Send { items: [{ businessId, keep, ... }] }.")
            .into_response()
    })?;
    if body.items.is_empty() || body.items.len() as i64 > MAX_ITEMS {
        return Err(unprocessable("invalid_items", "Send 1 to 1000 items."));
    }

    let mut tx = st.pool.begin().await.map_err(db)?;
    // The token is checked under the job's row lock, so a lease sweep or a second call cannot
    // interleave with the submit.
    let job = job_token::verify(&mut tx, job_token::bearer(&headers), true)
        .await
        .map_err(|e| ApiError::from(e).into_response())?;
    let auth = JobAuth::from_job(&job).map_err(IntoResponse::into_response)?;
    scoped(&auth, list_id).map_err(|e| *e)?;

    let list = store::get_for_update(&mut tx, list_id)
        .await
        .map_err(db)?
        .ok_or_else(|| ApiError::not_found().into_response())?;
    if !may_review(&list.status, list.prepared_job_id, auth.job_id) {
        return Err(not_drafting(&list.status));
    }

    // Every id must be one of the list's candidates, and each at most once.
    let candidates: std::collections::HashSet<Uuid> = store::candidate_ids(&mut tx, list_id)
        .await
        .map_err(db)?
        .into_iter()
        .collect();
    let mut seen = std::collections::HashSet::new();
    for item in &body.items {
        if !candidates.contains(&item.business_id) {
            return Err(unprocessable(
                "not_a_candidate",
                "That business is not one of the list's candidates.",
            ));
        }
        if !seen.insert(item.business_id) {
            return Err(unprocessable(
                "duplicate_item",
                "Each business may be reviewed once.",
            ));
        }
    }

    let mut reviewed = Vec::with_capacity(body.items.len());
    for item in &body.items {
        let note = match item.note.as_deref() {
            None => None,
            Some(raw) => clean_note(raw).ok_or_else(|| {
                unprocessable(
                    "invalid_note",
                    "A note is at most 200 characters on one line.",
                )
            })?,
        };
        let (owner_first_name, display_name) = if item.keep {
            let owner = item
                .owner_first_name
                .as_deref()
                .and_then(clean_owner_first_name)
                .ok_or_else(|| {
                    unprocessable(
                        "invalid_owner_first_name",
                        "The owner's first name is 1 to 40 letters.",
                    )
                })?;
            let display = item
                .display_name
                .as_deref()
                .and_then(clean_display_name)
                .ok_or_else(|| {
                    unprocessable(
                        "invalid_display_name",
                        "The name is 1 to 60 characters with no link, no @ and no line break.",
                    )
                })?;
            (Some(owner), Some(display))
        } else {
            (None, None)
        };
        reviewed.push(Reviewed {
            business_id: item.business_id,
            owner_first_name,
            display_name,
            keep: item.keep,
            note,
        });
    }

    let kept = store::apply_review(&mut tx, list_id, &reviewed)
        .await
        .map_err(db)?;
    store::set_needs_ok(
        &mut tx,
        list_id,
        auth.job_id,
        i32::try_from(kept).unwrap_or(i32::MAX),
    )
    .await
    .map_err(db)?;
    let owner = owner_of(&mut tx, auth.agent.as_str()).await.map_err(db)?;
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::agent(auth.agent.as_str(), owner),
            action: "list.ready",
            target: Target::new("list", list_id),
            details: json!({"kept": kept, "reviewed": reviewed.len()}),
        },
    )
    .await
    .map_err(|e| ApiError::from(e).into_response())?;
    tx.commit().await.map_err(db)?;
    Ok(Json(json!({"listId": list_id, "status": "needs_ok", "kept": kept})).into_response())
}

/// The Messenger's tool routes, merged into the daily list router.
pub fn routes() -> Router<DailyListsState> {
    Router::new()
        .route("/api/ss/agent/lists/{id}/candidates", get(candidates))
        .route("/api/ss/agent/lists/{id}/submit", post(submit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_names_are_letters() {
        for ok in ["Vusi", "  Thandi ", "Mary-Anne", "O'Neil", "Zoë", "Ángel"] {
            assert!(clean_owner_first_name(ok).is_some(), "{ok}");
        }
        assert_eq!(
            clean_owner_first_name("  Thandi ").as_deref(),
            Some("Thandi")
        );
        for bad in [
            "R2D2",
            "",
            "   ",
            "Vusi Dlamini",
            "-Vusi",
            "Vusi-",
            "'",
            "Vusi\nDlamini",
            "<b>Vusi</b>",
            &"a".repeat(41),
        ] {
            assert!(clean_owner_first_name(bad).is_none(), "{bad:?}");
        }
        assert!(clean_owner_first_name(&"a".repeat(40)).is_some());
    }

    #[test]
    fn display_names_have_no_links_ats_or_line_breaks() {
        for ok in [
            "Studio 54",
            "Sunrise Upholstery",
            "St. Mary's Bakery",
            "Mama Joy Catering",
            "Café 1884",
        ] {
            assert!(clean_display_name(ok).is_some(), "{ok}");
        }
        for bad in [
            "SUNRISE UPHOLSTERY\nhttp://x.co",
            "Sunrise\nUpholstery",
            "http://x.co",
            "www.sunrise.co.za",
            "sunrise.co.za",
            "Sunrise Upholstery x.com",
            "info@sunrise",
            "",
            "   ",
            "Call 0825550144 now",
            "Sunrise\tUpholstery",
            &"a".repeat(61),
        ] {
            assert!(clean_display_name(bad).is_none(), "{bad:?}");
        }
        assert!(clean_display_name(&"a".repeat(60)).is_some());
    }

    #[test]
    fn notes_are_short_and_on_one_line() {
        assert_eq!(clean_note("  ").unwrap(), None);
        assert_eq!(
            clean_note("closed down").unwrap().as_deref(),
            Some("closed down")
        );
        assert!(clean_note("two\nlines").is_none());
        assert!(clean_note(&"n".repeat(201)).is_none());
    }

    #[test]
    fn the_same_job_may_submit_again_until_an_admin_acts() {
        let job = Uuid::new_v4();
        assert!(may_review("drafting", None, job));
        assert!(may_review("needs_ok", Some(job), job));
        assert!(!may_review("needs_ok", Some(Uuid::new_v4()), job));
        assert!(!may_review("held", Some(job), job));
        assert!(!may_review("approved", Some(job), job));
    }
}
