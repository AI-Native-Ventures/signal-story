//! An admin's own devices: list them, sign one out, sign them all out.
//!
//! * `GET /api/ss/devices`: the signed-in admin's devices that are still signed in, with the
//!   last city the edge reported (`cf-ipcity`) and which one is making this request.
//! * `POST /api/ss/devices/{pubkey}/sign-out`: sign out one of their own devices.
//! * `POST /api/ss/devices/sign-out-everywhere`: sign out all of them, this one included.
//!
//! Signing out sets `revoked_at` and writes `admin.signed_out` in one transaction. After the
//! commit every relay machine closes the sockets that device authenticated (the same Redis
//! connection-control channel live bans use). The database is the authority: whether or not that
//! message reaches every machine, the device's next request (`401 device_signed_out`) and its next
//! NIP-42 or NIP-98 attempt are refused, because both read `ss_admin_devices`.
//!
//! An admin can only sign out their own devices. Another admin's key, or a key that is already
//! signed out, answers `404 not_found`, so the route tells nobody which keys exist.

use std::sync::Arc;

use async_trait::async_trait;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use buzz_core::tenant::{CommunityId, TenantContext, SS_COMMUNITY_ID};
use buzz_pubsub::conn_control::ConnControl;
use serde_json::{json, Value};

use super::admins::log_admin_event;
use super::permission::{ApiError, CurrentAdmin};
use super::session::{CloseOutcome, SocketCloser, SsAuth};
use crate::state::AppState;

/// The reason frame a closed socket is sent.
const CLOSE_REASON: &str = "restricted: device_signed_out";

/// The routes of this module. Put them behind [`super::session::sign_in_layer`].
pub fn router(auth: Arc<SsAuth>) -> Router {
    Router::new()
        .route("/api/ss/devices", get(list_devices))
        .route("/api/ss/devices/{pubkey}/sign-out", post(sign_out))
        .route(
            "/api/ss/devices/sign-out-everywhere",
            post(sign_out_everywhere),
        )
        .with_state(auth)
}

fn rfc3339(at: chrono::DateTime<chrono::Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

async fn list_devices(
    State(auth): State<Arc<SsAuth>>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    let mut conn = auth.pool.acquire().await?;
    let rows = buzz_db::ss_admins::live_devices(&mut conn, me.id).await?;
    let devices: Vec<Value> = rows
        .iter()
        .map(|d| {
            json!({
                "pubkey": d.pubkey,
                "name": d.name,
                "platform": d.platform,
                "lastSeenAt": rfc3339(d.last_seen_at),
                "lastCity": d.last_city,
                "current": d.pubkey == me.device_pubkey,
            })
        })
        .collect();
    Ok(Json(json!({ "devices": devices })))
}

/// Close the sockets of every key in `pubkeys`. Returns how many this machine closed and whether
/// the other machines were told.
async fn close_sockets(auth: &SsAuth, pubkeys: &[String]) -> (usize, bool) {
    let mut closed = 0;
    let mut everywhere = true;
    for pubkey in pubkeys {
        let outcome = auth.closer.close_device(pubkey).await;
        closed += outcome.closed;
        if !outcome.others_told {
            everywhere = false;
            metrics::counter!("buzz_ss_signout_close_failed_total").increment(1);
            tracing::warn!(
                "signal story sign-out: other relay machines could not be told to close \
                 this device's sockets; the device is refused at its next request"
            );
        }
    }
    (closed, everywhere)
}

async fn sign_out(
    State(auth): State<Arc<SsAuth>>,
    me: CurrentAdmin,
    Path(pubkey): Path<String>,
) -> Result<Response, ApiError> {
    let well_formed = pubkey.len() == 64
        && pubkey
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if !well_formed {
        return Err(ApiError::not_found());
    }
    let mut tx = auth.pool.begin().await?;
    if !buzz_db::ss_admins::revoke_device(&mut tx, me.id, &pubkey).await? {
        return Err(ApiError::not_found());
    }
    log_admin_event(
        &mut tx,
        me.id,
        me.id,
        "admin.signed_out",
        json!({"scope": "device", "devicePubkey": pubkey}),
    )
    .await?;
    tx.commit().await?;
    let (closed, everywhere) = close_sockets(&auth, std::slice::from_ref(&pubkey)).await;
    Ok((
        StatusCode::OK,
        Json(json!({"signedOut": 1, "socketsClosed": closed, "otherMachinesTold": everywhere})),
    )
        .into_response())
}

async fn sign_out_everywhere(
    State(auth): State<Arc<SsAuth>>,
    me: CurrentAdmin,
) -> Result<Response, ApiError> {
    let mut tx = auth.pool.begin().await?;
    let pubkeys = buzz_db::ss_admins::revoke_all_devices(&mut tx, me.id).await?;
    log_admin_event(
        &mut tx,
        me.id,
        me.id,
        "admin.signed_out_everywhere",
        json!({"scope": "everywhere", "devices": pubkeys.len()}),
    )
    .await?;
    tx.commit().await?;
    let (closed, everywhere) = close_sockets(&auth, &pubkeys).await;
    Ok((
        StatusCode::OK,
        Json(json!({
            "signedOut": pubkeys.len(),
            "socketsClosed": closed,
            "otherMachinesTold": everywhere,
        })),
    )
        .into_response())
}

/// The production [`SocketCloser`]: close this machine's sockets now and tell every other relay
/// machine over the connection-control channel. The publish is awaited so a failure is known and
/// counted, not dropped.
pub struct RelaySocketCloser {
    state: Arc<AppState>,
    tenant: TenantContext,
}

impl RelaySocketCloser {
    /// A closer for Signal Story's one community. `host` is the relay's public host.
    pub fn new(state: Arc<AppState>, host: &str) -> Self {
        Self {
            state,
            tenant: TenantContext::resolved(CommunityId::from_uuid(SS_COMMUNITY_ID), host),
        }
    }
}

#[async_trait]
impl SocketCloser for RelaySocketCloser {
    async fn close_device(&self, pubkey_hex: &str) -> CloseOutcome {
        let Ok(pubkey) = hex::decode(pubkey_hex) else {
            return CloseOutcome {
                closed: 0,
                others_told: false,
            };
        };
        let closed = self.state.conn_manager.disconnect_pubkey(
            self.tenant.community(),
            &pubkey,
            &"0".repeat(64),
            CLOSE_REASON,
        );
        let published = self
            .state
            .pubsub
            .publish_conn_control(
                &self.tenant,
                &ConnControl::DisconnectPubkey {
                    pubkey,
                    event_id: "0".repeat(64),
                    reason: CLOSE_REASON.to_owned(),
                },
            )
            .await;
        CloseOutcome {
            closed,
            others_told: published.is_ok(),
        }
    }
}
