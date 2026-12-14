//! Invites to apply.
//!
//! `POST /api/ss/entrepreneurs/invites { name, cell, area, skipVoice, skipWaiting }` (needs
//! `ApproveEntrepreneurs`) puts the person on file, sends the invite link to their WhatsApp and
//! answers `201 { id, entrepreneurId, status, sent }`.
//!
//! * An invited person opens the apply page and signs in with a code to their number, like anyone
//!   else; `apply.who_can_apply = invited` lets exactly these numbers through.
//! * `skipVoice` means the person goes straight to the agreement: the invite is the approval. It is
//!   checked against the room like any approval (`409 full`) unless `skipWaiting` is also on, and
//!   nothing is left behind when it is refused.
//! * Without `skipVoice` the person is `applied` and records a voice note, then an admin decides
//!   as usual; `skipWaiting` is kept and lets that approval ignore a full cap.
//! * A number already on file is `409 already_on_file` (no change to the person).
//!
//! The invite link is the team site's own address plus `/join`. The WhatsApp message goes through
//! the notices port after the person is saved; if it cannot be sent the answer says `sent: false`
//! and the admin can nudge or invite again later.
//!
//! Cost shape: one insert of a person and an application, one room count (only for `skipVoice`) and
//! one activity line, all by key.

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use buzz_db::ss_entrepreneurs::applications::{self as store, NewApplicant};
use serde::Deserialize;
use serde_json::json;

use super::apply::{
    bad_body, check_room, clean_area, clean_cell, clean_name, int_setting, refusal, Refusal,
    PERMISSION,
};
use super::auth::Team;
use super::jobs::Job;
use super::EntrepreneurState;
use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::auth_link::{body_refused, unavailable};
use crate::ss::permission::{require, CurrentAdmin};

/// The largest body this route reads.
const MAX_BODY_BYTES: usize = 4 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InviteBody {
    name: String,
    cell: String,
    #[serde(default)]
    area: Option<String>,
    #[serde(default)]
    skip_voice: bool,
    #[serde(default)]
    skip_waiting: bool,
}

fn refuse(r: Refusal) -> Response {
    refusal(r.0, r.1, r.2)
}

async fn invite(
    State(state): State<EntrepreneurState>,
    Team(team): Team,
    admin: CurrentAdmin,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if let Err(e) = require(&admin, PERMISSION) {
        return e.into_response();
    }
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let Ok(request) = serde_json::from_slice::<InviteBody>(&body) else {
        return bad_body();
    };
    let name = match clean_name(&request.name) {
        Ok(name) => name,
        Err(r) => return refuse(r),
    };
    let cell = match clean_cell(&request.cell) {
        Ok(cell) => cell,
        Err(r) => return refuse(r),
    };
    let area = match clean_area(request.area.as_deref()) {
        Ok(area) => area,
        Err(r) => return refuse(r),
    };
    let cap = if request.skip_voice && !request.skip_waiting {
        match int_setting(&state.pool, "entrepreneurs.max_active").await {
            Ok(n) => Some(n),
            Err(response) => return response,
        }
    } else {
        None
    };
    let now = state.clock.now();

    let made: Result<Result<(uuid::Uuid, uuid::Uuid, &'static str), Response>, sqlx::Error> =
        async {
            let mut tx = state.pool.begin().await?;
            let applicant = NewApplicant {
                name: &name,
                cell: &cell,
                area: area.as_deref(),
                speaks: &[],
                hours_per_week: None,
                source: "invite",
                source_entrepreneur_id: None,
                invited_by: Some(admin.id),
                skip_voice: request.skip_voice,
                skip_waiting: request.skip_waiting,
                language: "en",
            };
            let Some(ids) = store::insert_applicant(&mut tx, &applicant, now).await? else {
                return Ok(Err(refusal(
                    StatusCode::CONFLICT,
                    "already_on_file",
                    "That number is already on file.",
                )));
            };
            let mut status = "applied";
            if request.skip_voice {
                store::lock_room(&mut tx).await?;
                if let Some(cap) = cap {
                    if let Err(full) = check_room(&mut tx, cap).await? {
                        // Nothing is kept: the transaction is dropped.
                        return Ok(Err(full));
                    }
                }
                store::approve_invited(
                    &mut tx,
                    ids.application_id,
                    ids.entrepreneur_id,
                    admin.id,
                    now,
                )
                .await?;
                status = "approved";
            }
            let lines: [(&str, serde_json::Value); 2] = [
                (
                    "entrepreneur.invited",
                    json!({"skipVoice": request.skip_voice, "skipWaiting": request.skip_waiting}),
                ),
                (
                    "entrepreneur.approved",
                    json!({"applicationId": ids.application_id, "viaInvite": true}),
                ),
            ];
            let count = if request.skip_voice { 2 } else { 1 };
            for (action, details) in lines.into_iter().take(count) {
                let recorded = activity::record(
                    &mut tx,
                    Entry {
                        actor: Actor::admin(admin.id),
                        action,
                        target: Target::new("entrepreneur", ids.entrepreneur_id),
                        details,
                    },
                )
                .await;
                if let Err(error) = recorded {
                    tracing::error!(error = %error, "invite activity line failed");
                    return Ok(Err(unavailable()));
                }
            }
            tx.commit().await?;
            Ok(Ok((ids.entrepreneur_id, ids.application_id, status)))
        }
        .await;
    let (entrepreneur_id, application_id, status) = match made {
        Ok(Ok(made)) => made,
        Ok(Err(response)) => return response,
        Err(error) => {
            tracing::error!(error = %error, "invite could not be saved");
            return unavailable();
        }
    };

    let link = format!("{}/join", team.site_origin());
    let sent = match state.ports.notices.send_invite(&cell, &link, "en").await {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(error = %error, "the invite was not sent");
            false
        }
    };
    (
        StatusCode::CREATED,
        Json(json!({
            "id": application_id,
            "entrepreneurId": entrepreneur_id,
            "status": status,
            "sent": sent,
            "link": link,
        })),
    )
        .into_response()
}

/// The HTTP routes of this module.
pub fn routes() -> Router<EntrepreneurState> {
    Router::new()
        .route("/api/ss/entrepreneurs/invites", post(invite))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

/// The scheduled jobs of this module (none).
pub fn jobs() -> Vec<Job> {
    Vec::new()
}
