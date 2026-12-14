//! Inviting an admin and accepting the invite.
//!
//! * `POST /api/ss/admins/invites { email, role, name, days? }` (signed in, Everything only: the
//!   `connect_accounts_invite_admins` permission): mails `{origin}/auth/invite?t=<token>` and
//!   answers `201 { id, email, name, role, expiresAt }`. `name` is required (the name the person joins
//!   with unless they correct it); `days` is how long the invite works, a whole number from 1 to 30
//!   (default 7), anything else is `400 invalid_days`. An address that is an admin already gets
//!   `409 already_admin`; a second invite to one address within 30 seconds gets `429 too_soon`
//!   (a later invite replaces the first one's token and expiry).
//! * `GET /auth/invite?t=`: a page with an "Open Signal Story" button to `signalstory://auth?invite=`.
//!   Like the sign-in link page it never reads the database and never uses the token, so a mail
//!   scanner that opens the link (Outlook Safe Links, Gmail) cannot spend it.
//! * `POST /api/ss/auth/invite/preview { inviteToken }`: what the accept screen shows (who
//!   invited you, the role). It changes nothing. `401 link_used_or_expired` for a used, expired or
//!   unknown token.
//! * `POST /api/ss/auth/exchange { inviteToken, devicePubkey, deviceName, platform, signature,
//!   name?, cell? }`: the app spends the invite. It is the sign-in exchange route
//!   ([`super::auth_link`]) taking an `inviteToken` instead of a `token`. The admin is created, the
//!   invite marked accepted and the device registered in one transaction. `200 { adminId, role }`.
//!
//! The token follows the sign-in token rules: 32 random bytes as 43 base64url characters; the
//! database keeps only a keyed hash of it; opening the page never uses it; the device signs it
//! (BIP-340 over `sha256("signalstory-invite:" + token)`, a different prefix from sign-in, so a
//! signature for one is never good for the other). It lives the days the admin chose (7 by
//! default) and works once.
//!
//! Cost shape: every statement is one probe on a unique index of `ss_admin_invites` (token hash
//! or email), `ss_admins` (id or email) or `ss_admin_devices` (key). A handful of rows are
//! touched per call whatever the table sizes (measured in `invites_postgres_tests`).
//!
//! An invite is only good while the admin who sent it is still active and still allowed to
//! invite: removing or demoting them voids what they sent.

use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use buzz_core::ss::roles::{Permission, Role};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use buzz_db::ss_admin_invites as store;
use buzz_db::ss_admins;

use super::activity::{self, Actor, Entry, Target};
use super::admins::{normalize_email, valid_cell, valid_name};
use super::auth_link::{
    body_refused, check_exchange_ip, is_hex64, link_used_or_expired, new_token, render_link_page,
    signature_over_ok, token_shape_ok, unavailable, ClientIp, MAX_PUBLIC_BODY_BYTES,
};
use super::email::invite_mail;
use super::permission::{require, ApiError, CurrentAdmin};
use super::session::{city_from, error_response, keyed_hash, SsAuth};

const LABEL_INVITE: &[u8] = b"signalstory-invite-token-v1\0";

/// What the device signs: `sha256` of this prefix plus the invite token.
pub const INVITE_SIGNATURE_PREFIX: &str = "signalstory-invite:";

/// Where "now" comes from. The routes read the time only here, so a test can put the clock on
/// day 8 and watch an invite expire.
pub trait Clock: Send + Sync {
    /// The current time.
    fn now(&self) -> DateTime<Utc>;
}

/// The real clock.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

/// The keyed hash the database keeps instead of the token.
fn token_hash(hash_key: &[u8; 32], token: &str) -> [u8; 32] {
    keyed_hash(hash_key, LABEL_INVITE, &[token.as_bytes()])
}

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

// ---- routes ----------------------------------------------------------------------------------

/// The invite route that needs a signed-in admin (it sits behind the sign-in layer).
pub fn admin_router(auth: Arc<SsAuth>) -> Router {
    Router::new()
        .route("/api/ss/admins/invites", post(send_invite))
        .layer(DefaultBodyLimit::max(MAX_PUBLIC_BODY_BYTES))
        .with_state(auth)
}

/// The routes the invited person uses before they have a device (no sign-in layer).
pub fn public_router(auth: Arc<SsAuth>) -> Router {
    Router::new()
        .route("/auth/invite", get(invite_page))
        .route("/api/ss/auth/invite/preview", post(preview))
        .layer(DefaultBodyLimit::max(MAX_PUBLIC_BODY_BYTES))
        .with_state(auth)
}

// ---- POST /api/ss/admins/invites -------------------------------------------------------------

#[derive(Deserialize)]
struct InviteBody {
    email: String,
    role: String,
    /// The name of the person invited: required, and the name they join with unless they correct it.
    name: String,
    /// How many days the invite works: a whole number from 1 to 30, 7 when left out.
    days: Option<serde_json::Value>,
}

/// The days an invite works for: 7 when none is given, else a whole number from 1 to 30.
fn invite_days(raw: Option<&serde_json::Value>) -> Result<i64, ApiError> {
    match raw {
        None | Some(serde_json::Value::Null) => Ok(store::INVITE_DAYS),
        Some(value) => value
            .as_i64()
            .filter(|d| (store::MIN_INVITE_DAYS..=store::MAX_INVITE_DAYS).contains(d))
            .ok_or_else(|| {
                ApiError::bad_request("invalid_days", "Use a whole number of days from 1 to 30.")
            }),
    }
}

/// Whether an admin with this stored role may send invites (the permission, not a role name).
fn inviter_may_invite(role: &str) -> bool {
    Role::parse(role).is_some_and(|r| r.allows(Permission::ConnectAccountsInviteAdmins))
}

fn too_soon() -> Response {
    super::auth_link::too_many(
        "too_soon",
        "An invite was just sent to that address. Try again in 30 seconds.",
        store::RESEND_GAP_SECS as u64,
    )
}

async fn send_invite(
    State(auth): State<Arc<SsAuth>>,
    me: CurrentAdmin,
    body: Result<Bytes, BytesRejection>,
) -> Result<Response, ApiError> {
    // Who you are, then what your role allows, only then what you sent.
    require(&me, Permission::ConnectAccountsInviteAdmins)?;
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return Ok(body_refused(&rejection)),
    };
    let body: InviteBody = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request(
            "bad_body",
            "Send {\"email\": ..., \"role\": ..., \"name\": ...}.",
        )
    })?;
    let email = normalize_email(&body.email).ok_or_else(|| {
        ApiError::bad_request("invalid_email", "That does not look like an email address.")
    })?;
    let role = Role::parse(&body.role)
        .ok_or_else(|| ApiError::bad_request("unknown_role", "That is not a role."))?;
    let name = valid_name(&body.name).ok_or_else(|| {
        ApiError::bad_request("invalid_field", "Use a name of 1 to 100 characters.")
    })?;
    let days = invite_days(body.days.as_ref())?;
    let Some((origin, hash_key)) = auth.ready() else {
        tracing::error!("signal story invite asked for, but sign-in is not configured");
        return Ok(unavailable());
    };

    let now = auth.clock.now();
    let token = new_token();
    let hash = token_hash(hash_key, &token);

    let mut tx = auth.pool.begin().await?;
    // The role in the request may be a few milliseconds old: believe the stored row.
    let acting = ss_admins::get(&mut tx, me.id)
        .await?
        .filter(|row| row.status == "active")
        .ok_or_else(ApiError::not_allowed)?;
    if !inviter_may_invite(&acting.role) {
        return Err(ApiError::not_allowed());
    }
    if ss_admins::status_by_email(&mut tx, &email)
        .await?
        .as_deref()
        == Some("active")
    {
        return Ok(error_response(
            StatusCode::CONFLICT,
            "already_admin",
            "That person is already an admin.",
        ));
    }
    let Some((invite_id, expires_at)) = store::upsert(
        &mut tx,
        &email,
        role.as_str(),
        &name,
        &hash,
        me.id,
        now,
        days,
    )
    .await?
    else {
        return Ok(too_soon());
    };

    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(me.id),
            action: "admin.invited",
            target: Target::new("admin_invite", invite_id),
            details: json!({"email": email, "name": name, "role": role.as_str(), "days": days}),
        },
    )
    .await?;
    // Save first, then send: a link in someone's inbox always points at a saved invite, and the
    // row lock is not held while the mail provider answers.
    tx.commit().await?;

    let link = format!("{origin}/auth/invite?t={token}");
    let (subject, html, text) = invite_mail(&acting.name, &link, days);
    if let Err(error) = auth.mailer.send(&email, &subject, &html, &text).await {
        metrics::counter!("buzz_ss_invite_mail_total", "outcome" => "failed").increment(1);
        tracing::warn!(error = %error, "signal story invite mail was not sent");
        // The invite stays saved. Open the resend gap again so a second POST can retry at once
        // (it makes a new token and mails that). If this write fails too, the retry waits out the
        // 30 seconds, which is still a retry.
        let reopened = async {
            let mut conn = auth.pool.acquire().await?;
            store::reopen_resend(&mut conn, invite_id, &hash, now).await
        }
        .await;
        if let Err(error) = reopened {
            tracing::warn!(error = %error, "signal story invite resend gap was not reopened");
        }
        return Ok(error_response(
            StatusCode::BAD_GATEWAY,
            "mail_not_sent",
            "The invite is saved, but we could not send the email. Send it again.",
        ));
    }
    metrics::counter!("buzz_ss_invite_mail_total", "outcome" => "sent").increment(1);

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": invite_id,
            "email": email,
            "name": name,
            "role": role.as_str(),
            "expiresAt": rfc3339(expires_at),
        })),
    )
        .into_response())
}

// ---- GET /auth/invite ------------------------------------------------------------------------

#[derive(Deserialize)]
struct InvitePageQuery {
    t: Option<String>,
}

/// The page the invite mail points at. It only builds the app link from the token in the URL: it
/// does not read the database, does not look the token up and does not spend it.
async fn invite_page(Query(query): Query<InvitePageQuery>) -> Response {
    render_link_page(
        query.t,
        "Your invite is ready.",
        "signalstory://auth?invite=",
        "This invite link is not complete. Ask for a new invite.",
    )
}

// ---- POST /api/ss/auth/invite/preview ---------------------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreviewRequest {
    invite_token: String,
}

async fn preview(
    State(auth): State<Arc<SsAuth>>,
    ClientIp(ip): ClientIp,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let body = match body {
        Ok(body) => body,
        Err(rejection) => return body_refused(&rejection),
    };
    let Some((_, hash_key)) = auth.ready() else {
        return link_used_or_expired();
    };
    let Ok(request) = serde_json::from_slice::<PreviewRequest>(&body) else {
        return super::auth_link::bad_request("bad_request", "That request was not understood.");
    };
    if let Err(refusal) = check_exchange_ip(&auth, hash_key, ip).await {
        return refusal;
    }
    if !token_shape_ok(&request.invite_token) {
        return link_used_or_expired();
    }
    let hash = token_hash(hash_key, &request.invite_token);
    let found = async {
        let mut conn = auth.pool.acquire().await?;
        store::preview(&mut conn, &hash, auth.clock.now()).await
    }
    .await;
    match found {
        // The same rule as at accept time: an invite from an admin who may no longer invite is
        // shown as gone, not as good and then refused at the exchange.
        Ok(Some(invite)) if inviter_may_invite(&invite.inviter_role) => (
            StatusCode::OK,
            Json(json!({
                "email": invite.email,
                "role": invite.role,
                "inviterName": invite.inviter_name,
                "name": invite.name,
                "expiresAt": rfc3339(invite.expires_at),
            })),
        )
            .into_response(),
        Ok(_) => link_used_or_expired(),
        Err(error) => {
            tracing::error!(error = %error, "signal story invite preview failed");
            unavailable()
        }
    }
}

// ---- the exchange (called by auth_link::exchange) ---------------------------------------------

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AcceptRequest {
    invite_token: String,
    device_pubkey: String,
    device_name: String,
    platform: String,
    signature: String,
    /// The name to join with. Left out, the name the inviting admin typed is used.
    name: Option<String>,
    cell: Option<String>,
}

enum Accepted {
    Joined { admin_id: Uuid, role: String },
    Gone,
    AlreadyAdmin,
    DeviceBelongsToAnother,
    NoName,
}

/// Spend an invite: create the admin, mark the invite accepted, register the device and write
/// `admin.invite_accepted`, all in one transaction.
pub(super) async fn exchange_invite(
    auth: &SsAuth,
    ip: std::net::IpAddr,
    headers: &HeaderMap,
    body: &[u8],
) -> Response {
    let Some((_, hash_key)) = auth.ready() else {
        return link_used_or_expired();
    };
    let Ok(request) = serde_json::from_slice::<AcceptRequest>(body) else {
        return super::auth_link::bad_request("bad_request", "That request was not understood.");
    };
    let device_name = request.device_name.trim();
    if !is_hex64(&request.device_pubkey)
        || !matches!(request.platform.as_str(), "macos" | "windows")
        || device_name.is_empty()
        || device_name.chars().count() > 100
        || device_name.chars().any(char::is_control)
        || request.signature.len() != 128
    {
        return super::auth_link::bad_request("bad_request", "That request was not understood.");
    }
    let name = match request.name.as_deref().map(valid_name) {
        None => None,
        Some(Some(name)) => Some(name),
        Some(None) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "invalid_field",
                "Use a name of 1 to 100 characters.",
            )
        }
    };
    let cell = match request.cell.as_deref().map(valid_cell) {
        None => None,
        Some(Some(cell)) => cell,
        Some(None) => {
            return error_response(
                StatusCode::BAD_REQUEST,
                "invalid_field",
                "Use digits, spaces, + - and brackets only.",
            )
        }
    };

    if let Err(refusal) = check_exchange_ip(auth, hash_key, ip).await {
        return refusal;
    }
    if !token_shape_ok(&request.invite_token) {
        return link_used_or_expired();
    }
    // A wrong signature does not spend a good invite.
    if !signature_over_ok(
        INVITE_SIGNATURE_PREFIX,
        &request.invite_token,
        &request.device_pubkey,
        &request.signature,
    ) {
        return error_response(
            StatusCode::UNAUTHORIZED,
            "bad_signature",
            "The device did not sign the invite.",
        );
    }

    let hash = token_hash(hash_key, &request.invite_token);
    let city = city_from(headers);
    let result = accept(
        auth,
        &hash,
        name.as_deref(),
        cell.as_deref(),
        &request.device_pubkey,
        device_name,
        &request.platform,
        city.as_deref(),
    )
    .await;
    match result {
        Ok(Accepted::Joined { admin_id, role }) => (
            StatusCode::OK,
            Json(json!({"adminId": admin_id, "role": role})),
        )
            .into_response(),
        Ok(Accepted::Gone) => error_response(
            StatusCode::UNAUTHORIZED,
            "link_used_or_expired",
            "This invite was already used or has expired. Ask for a new one.",
        ),
        Ok(Accepted::NoName) => error_response(
            StatusCode::BAD_REQUEST,
            "invalid_field",
            "Use a name of 1 to 100 characters.",
        ),
        Ok(Accepted::AlreadyAdmin) => error_response(
            StatusCode::CONFLICT,
            "already_admin",
            "You are already an admin. Sign in with your email.",
        ),
        Ok(Accepted::DeviceBelongsToAnother) => error_response(
            StatusCode::CONFLICT,
            "device_in_use",
            "This computer is already signed in as someone else. Sign them out there first.",
        ),
        Err(error) => {
            tracing::error!(error = %error, "signal story invite exchange: database error");
            error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "Something went wrong. Try the invite again.",
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn accept(
    auth: &SsAuth,
    hash: &[u8],
    name: Option<&str>,
    cell: Option<&str>,
    pubkey: &str,
    device_name: &str,
    platform: &str,
    city: Option<&str>,
) -> Result<Accepted, activity::ActivityError> {
    let mut tx = auth.pool.begin().await?;
    let Some(invite) = store::spend(&mut tx, hash, auth.clock.now()).await? else {
        return Ok(Accepted::Gone);
    };
    // The invite is only good while whoever sent it may still invite.
    let inviter_ok = ss_admins::get(&mut tx, invite.invited_by)
        .await?
        .is_some_and(|row| row.status == "active" && inviter_may_invite(&row.role));
    if !inviter_ok {
        return Ok(Accepted::Gone);
    }
    // The person's own name wins; else the one the inviting admin typed.
    let Some(name) = name.or(invite.name.as_deref()) else {
        return Ok(Accepted::NoName);
    };
    let Some(admin_id) = ss_admins::insert_invited(
        &mut tx,
        &invite.email,
        name,
        cell,
        &invite.role,
        invite.invited_by,
    )
    .await?
    else {
        return Ok(Accepted::AlreadyAdmin);
    };
    if !ss_admins::register_device(&mut tx, pubkey, admin_id, device_name, platform, city).await? {
        return Ok(Accepted::DeviceBelongsToAnother);
    }
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(admin_id),
            action: "admin.invite_accepted",
            target: Target::new("admin", admin_id),
            details: json!({
                "inviteId": invite.id,
                "invitedBy": invite.invited_by,
                "role": invite.role,
                "devicePubkey": pubkey,
                "deviceName": device_name,
                "platform": platform,
            }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Accepted::Joined {
        admin_id,
        role: invite.role,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_invite_hash_is_keyed_and_not_the_sign_in_hash() {
        let key = [5u8; 32];
        let token = new_token();
        let hash = token_hash(&key, &token);
        assert_ne!(hash, token_hash(&[6u8; 32], &token), "the key matters");
        assert_ne!(hash, token_hash(&key, &new_token()), "the token matters");
        // The same token under the sign-in label would hash differently.
        assert_ne!(
            hash,
            keyed_hash(&key, b"signalstory-auth-token-v1\0", &[token.as_bytes()])
        );
        assert_eq!(hash.len(), 32);
    }

    #[test]
    fn a_sign_in_signature_is_not_an_invite_signature() {
        use nostr::secp256k1::Message;
        use sha2::{Digest, Sha256};
        let keys = nostr::Keys::generate();
        let token = new_token();
        let sign = |prefix: &str| {
            let digest: [u8; 32] = Sha256::digest(format!("{prefix}{token}").as_bytes()).into();
            keys.sign_schnorr(&Message::from_digest(digest)).to_string()
        };
        let pubkey = keys.public_key().to_hex();
        let invite = sign(INVITE_SIGNATURE_PREFIX);
        let sign_in = sign("signalstory-auth:");
        assert!(signature_over_ok(
            INVITE_SIGNATURE_PREFIX,
            &token,
            &pubkey,
            &invite
        ));
        assert!(!signature_over_ok(
            INVITE_SIGNATURE_PREFIX,
            &token,
            &pubkey,
            &sign_in
        ));
    }

    #[tokio::test]
    async fn the_invite_page_builds_the_app_link_and_refuses_odd_tokens() {
        let token = new_token();
        let response = invite_page(Query(InvitePageQuery {
            t: Some(token.clone()),
        }))
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
            .await
            .expect("body");
        let page = String::from_utf8(bytes.to_vec()).expect("utf8");
        assert!(page.contains(&format!("href=\"signalstory://auth?invite={token}\"")));
        assert!(page.contains(">Open Signal Story</a>"));
        assert!(page.contains("Your invite is ready."));
        // The token is random base64url and can hold "__" by chance, so look for placeholders outside it.
        assert!(!page.replace(&token, "").contains("__"));

        for t in [
            None,
            Some("x".to_owned()),
            Some(format!("{}\"><script>", "a".repeat(30))),
        ] {
            let response = invite_page(Query(InvitePageQuery { t })).await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        }
    }
}
