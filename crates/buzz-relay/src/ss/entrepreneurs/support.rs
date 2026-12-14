//! Support assignments: who looks after a client that has the "A person for support" add-on.
//!
//! Admin routes (permission `ApproveEntrepreneurs`):
//!
//! * `PUT /api/ss/entrepreneurs/support/{businessId}` with `{ "entrepreneurId": <id> | null }`:
//!   make that person the client's primary supporter, or hand the client to Success (`null`).
//!   The old primary row is closed and a new one opened (history is never edited); an open cover
//!   row of the client is closed too, because it covered for the old primary.
//! * `GET /api/ss/entrepreneurs/support/{businessId}`: who looks after the client now.
//!
//! The rules:
//!
//! * a person needs the add-on on the client (`409 needs_support_add_on` without it);
//! * `support.max_clients` counts primary assignments only (a cover assignment is not counted):
//!   a person at the cap is refused `409 full`; the check and the write share one transaction under
//!   an advisory lock of that person, so two admins cannot both give them the last place;
//! * only an active person can be given support clients (`409 not_active`);
//! * putting the same person again changes nothing (`200`, no new row, no new line).
//!
//! Every change writes one `support.assigned` activity line in the same transaction, and adds the
//! new supporter to the client's thread through the threads port (the thread is theirs to read from
//! then on; taking someone off is left to the chat access rules of Task 32, which check the
//! assignment on every read).
//!
//! Cost shape: a handful of indexed statements on one client: the client's open rows
//! (`ss_support_assignments_one_open_primary` and `_one_open_cover`), the person's primary count
//! (`ss_support_assignments_person_idx`), one add-on probe (`ss_addons_one_active_idx`).

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::put;
use axum::{Json, Router};
use buzz_core::ss::roles::Permission;
use buzz_db::ss_entrepreneurs::clients as store;
use serde_json::{json, Value};
use uuid::Uuid;

use super::earnings::Cfg;
use super::jobs::Job;
use super::EntrepreneurState;
use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::permission::{require, CurrentAdmin};
use crate::ss::session::error_response;

/// The permission both routes need.
pub const PERMISSION: Permission = Permission::ApproveEntrepreneurs;

/// The HTTP routes of this module.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new().route(
        "/api/ss/entrepreneurs/support/{business_id}",
        put(assign).get(read),
    )
}

/// The scheduled jobs of this module (none).
pub fn jobs() -> Vec<Job> {
    Vec::new()
}

fn unavailable(error: &dyn std::fmt::Display, what: &str) -> Response {
    tracing::error!(error = %error, "{what}");
    error_response(
        StatusCode::SERVICE_UNAVAILABLE,
        "unavailable",
        "Try again in a moment.",
    )
}

/// Who looks after a client, as the admin routes show it.
async fn current(conn: &mut sqlx::PgConnection, business: Uuid) -> Result<Value, sqlx::Error> {
    let open = store::open_assignments_on(conn, &[business]).await?;
    let people: Vec<Uuid> = open
        .iter()
        .flat_map(|a| a.entrepreneur_id.into_iter().chain(a.covers_for))
        .collect();
    let names: std::collections::HashMap<Uuid, String> =
        store::names_of(conn, &people).await?.into_iter().collect();
    let shape = |kind: &str| -> Value {
        open.iter()
            .find(|a| a.kind == kind)
            .map_or(Value::Null, |a| {
                json!({
                    "entrepreneurId": a.entrepreneur_id,
                    "name": a.entrepreneur_id.and_then(|id| names.get(&id)),
                    "coversFor": a.covers_for,
                    "since": a.from_at,
                })
            })
    };
    Ok(json!({
        "businessId": business,
        "hasSupportAddOn": store::has_support_addon(conn, business).await?,
        "primary": shape("primary"),
        "cover": shape("cover"),
    }))
}

async fn read(
    State(state): State<EntrepreneurState>,
    admin: CurrentAdmin,
    Path(business): Path<Uuid>,
) -> Response {
    if let Err(refused) = require(&admin, PERMISSION) {
        return refused.into_response();
    }
    let mut conn = match state.pool.acquire().await {
        Ok(conn) => conn,
        Err(e) => return unavailable(&e, "support read: no connection"),
    };
    match store::business_exists(&mut conn, business).await {
        Ok(true) => {}
        Ok(false) => return no_such_client(),
        Err(e) => return unavailable(&e, "support read: client"),
    }
    match current(&mut conn, business).await {
        Ok(body) => Json(body).into_response(),
        Err(e) => unavailable(&e, "support read"),
    }
}

fn no_such_client() -> Response {
    error_response(StatusCode::NOT_FOUND, "not_found", "No such client.")
}

async fn assign(
    State(state): State<EntrepreneurState>,
    admin: CurrentAdmin,
    Path(business): Path<Uuid>,
    Json(body): Json<Value>,
) -> Response {
    if let Err(refused) = require(&admin, PERMISSION) {
        return refused.into_response();
    }
    // The field must be there: a missing one is not the same as handing the client to Success.
    let Some(field) = body.as_object().and_then(|o| o.get("entrepreneurId")) else {
        return error_response(
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
            "Say who: an entrepreneurId, or null for Success.",
        );
    };
    let target: Option<Uuid> = match field {
        Value::Null => None,
        Value::String(text) => match Uuid::parse_str(text) {
            Ok(id) => Some(id),
            Err(_) => {
                return error_response(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "invalid_request",
                    "That is not a valid person id.",
                )
            }
        },
        _ => {
            return error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "invalid_request",
                "That is not a valid person id.",
            )
        }
    };

    let mut tx = match state.pool.begin().await {
        Ok(tx) => tx,
        Err(e) => return unavailable(&e, "support: no transaction"),
    };
    match apply(&state, &mut tx, &admin, business, target).await {
        Ok(Done::Changed) => {}
        Ok(Done::Same) => {
            let shown = current(&mut tx, business).await;
            let _ = tx.rollback().await;
            return match shown {
                Ok(body) => Json(body).into_response(),
                Err(e) => unavailable(&e, "support: read back"),
            };
        }
        Err(refused) => {
            let _ = tx.rollback().await;
            return refused;
        }
    }
    let shown = match current(&mut tx, business).await {
        Ok(body) => body,
        Err(e) => return unavailable(&e, "support: read back"),
    };
    if let Err(e) = tx.commit().await {
        return unavailable(&e, "support: commit");
    }
    Json(shown).into_response()
}

/// Whether the call changed anything.
enum Done {
    /// Rows were written.
    Changed,
    /// The client already had this supporter: nothing was written.
    Same,
}

/// The whole change inside the caller's transaction. An `Err` is the answer to send; the caller
/// rolls back.
async fn apply(
    state: &EntrepreneurState,
    tx: &mut sqlx::PgConnection,
    admin: &CurrentAdmin,
    business: Uuid,
    target: Option<Uuid>,
) -> Result<Done, Response> {
    let db = |e: sqlx::Error| unavailable(&e, "support: statement");
    store::lock_support(tx, business).await.map_err(db)?;
    if !store::business_exists(tx, business).await.map_err(db)? {
        return Err(no_such_client());
    }
    let open = store::open_assignments_on(tx, &[business])
        .await
        .map_err(db)?;
    let primary = open.iter().find(|a| a.kind == "primary");
    // Idempotent: the same person (or Success again) changes nothing.
    let same = match (primary, target) {
        (Some(row), Some(person)) => row.entrepreneur_id == Some(person),
        (Some(row), None) => row.entrepreneur_id.is_none(),
        (None, _) => false,
    };
    if same {
        return Ok(Done::Same);
    }
    let previous = primary.and_then(|row| row.entrepreneur_id);

    if let Some(person) = target {
        store::lock_care_load(tx, person).await.map_err(db)?;
        // Active only (ruling R206, fix round 1): a person who is not active never takes
        // a client, whatever the brief text says.
        match store::status_of(tx, person).await.map_err(db)?.as_deref() {
            None => {
                return Err(error_response(
                    StatusCode::NOT_FOUND,
                    "no_such_person",
                    "No such person.",
                ))
            }
            Some("active") => {}
            Some(_) => {
                return Err(error_response(
                    StatusCode::CONFLICT,
                    "not_active",
                    "Only an active person can look after clients.",
                ))
            }
        }
        if !store::has_support_addon(tx, business).await.map_err(db)? {
            return Err(error_response(
                StatusCode::CONFLICT,
                "needs_support_add_on",
                "This client has not bought A person for support.",
            ));
        }
        let cfg = Cfg::load(tx).await.map_err(db)?;
        if store::primary_count(tx, person).await.map_err(db)? >= cfg.max_clients {
            return Err(error_response(
                StatusCode::CONFLICT,
                "full",
                "This person already looks after as many clients as they can.",
            ));
        }
    }

    let now = state.clock.now();
    store::close_open(tx, business, "primary", now)
        .await
        .map_err(db)?;
    // A cover row covered for the old primary: it ends with it.
    store::close_open(tx, business, "cover", now)
        .await
        .map_err(db)?;
    store::open_primary(tx, business, target, now, None, Some(admin.id))
        .await
        .map_err(db)?;
    if let Some(person) = target {
        state
            .ports
            .threads
            .add_participant(tx, business, person, Some(admin.id))
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "support: could not add the supporter to the thread");
                error_response(
                    StatusCode::BAD_GATEWAY,
                    "threads_unavailable",
                    "The chat could not be opened for them. Nothing was changed.",
                )
            })?;
    }
    activity::record(
        tx,
        Entry {
            actor: Actor::admin(admin.id),
            action: "support.assigned",
            target: Target::new("business", business),
            details: json!({ "entrepreneurId": target, "previousEntrepreneurId": previous }),
        },
    )
    .await
    .map_err(|e| unavailable(&e, "support: activity line"))?;
    Ok(Done::Changed)
}
