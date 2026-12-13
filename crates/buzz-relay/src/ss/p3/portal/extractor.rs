//! The two ways a portal request proves who it is, as axum extractors.
//!
//! - [`PortalSession`] `{ account_id, business_id }`: the owner's session cookie
//!   (`__Host-ss_portal` on canary and prod, `ss_portal` locally). A missing, unknown, signed-out,
//!   idle or expired session is `401 { "error": "signed_out" }`. Using the extractor moves the
//!   session's idle clock.
//! - [`PreviewAccess`] `{ business_id }`: the preview link's token in the `X-Preview-Token` header,
//!   checked against the previews store through [`PreviewLinks`]. An unknown token is
//!   `401 preview_link_unknown`; a revoked one (after the owner signed in) is
//!   `410 preview_revoked`.
//!
//! Both read the shared [`PortalState`] from the request's extensions, which `p3::routes` adds to
//! every Phase 3 route, so a later task's route needs nothing but the extractor in its signature.
//! A route mounted without that state answers 503 and never lets a request through.
//!
//! Client actions are logged as `Actor::Person(account_id)` with `details.kind = "client"` (see
//! [`super::client_details`]); `audit_log` has no foreign key on the actor id.
//!
//! # The previews store
//!
//! The previews store (P3-T10) is not part of this task, so what the sign-in needs from it is the
//! small trait [`PreviewLinks`]: resolve a token, and revoke every link of a business. The previews
//! task installs the real one with [`install_preview_links`]. Until then the store resolves nothing
//! and refuses to revoke, so an owner's first sign-in leaves `previews_revoked_at` empty and the
//! next sign-in tries again.

use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use uuid::Uuid;

use super::session;
use super::PortalState;
use crate::ss::p3::notices::PortError;

/// What the previews store says about a link token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewLookup {
    /// A live link for this business.
    Valid {
        /// The business the preview is for.
        business_id: Uuid,
    },
    /// A link that was revoked.
    Revoked,
    /// Not a token the store knows.
    Unknown,
}

/// What the portal needs from the previews store.
#[async_trait]
pub trait PreviewLinks: Send + Sync {
    /// What a token is.
    async fn resolve(&self, token: &str) -> Result<PreviewLookup, PortError>;

    /// Revoke every live link of a business, with a reason (`signed_in`). Idempotent. How many
    /// links it revoked.
    async fn revoke_all(&self, business_id: Uuid, reason: &str) -> Result<u64, PortError>;
}

static INSTALLED: OnceLock<Arc<dyn PreviewLinks>> = OnceLock::new();

/// Install the previews store. Called once at startup by the previews task; a second call is
/// refused and returns the store it was given.
pub fn install_preview_links(links: Arc<dyn PreviewLinks>) -> Result<(), Arc<dyn PreviewLinks>> {
    INSTALLED.set(links)
}

/// The installed previews store, read at call time. Before one is installed no token resolves and
/// nothing can be revoked.
#[derive(Debug, Clone, Copy, Default)]
pub struct InstalledPreviewLinks;

#[async_trait]
impl PreviewLinks for InstalledPreviewLinks {
    async fn resolve(&self, token: &str) -> Result<PreviewLookup, PortError> {
        match INSTALLED.get() {
            Some(links) => links.resolve(token).await,
            None => Ok(PreviewLookup::Unknown),
        }
    }

    async fn revoke_all(&self, business_id: Uuid, reason: &str) -> Result<u64, PortError> {
        match INSTALLED.get() {
            Some(links) => links.revoke_all(business_id, reason).await,
            None => Err("the previews store is not installed".to_owned()),
        }
    }
}

fn signed_out() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({"error": "signed_out", "message": "Sign in to continue."})),
    )
        .into_response()
}

fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"error": "unavailable", "message": "The portal is not available right now."})),
    )
        .into_response()
}

/// A signed-in owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortalSession {
    /// The client account.
    pub account_id: Uuid,
    /// The business it belongs to.
    pub business_id: Uuid,
}

impl<S: Send + Sync> FromRequestParts<S> for PortalSession {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let portal = parts
            .extensions
            .get::<Arc<PortalState>>()
            .cloned()
            .ok_or_else(unavailable)?;
        let Some(token) = portal.session_cookie(&parts.headers) else {
            return Err(signed_out());
        };
        match session::resolve(&portal.pool, &token, portal.clock.now()).await {
            Ok(Some(caller)) => Ok(PortalSession {
                account_id: caller.account_id,
                business_id: caller.business_id,
            }),
            Ok(None) => Err(signed_out()),
            Err(error) => {
                tracing::error!(%error, "could not check the portal session");
                Err(unavailable())
            }
        }
    }
}

/// A visitor with a live preview link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewAccess {
    /// The business the preview is for.
    pub business_id: Uuid,
}

/// The header the preview token travels in.
pub const PREVIEW_TOKEN_HEADER: &str = "x-preview-token";

impl<S: Send + Sync> FromRequestParts<S> for PreviewAccess {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let portal = parts
            .extensions
            .get::<Arc<PortalState>>()
            .cloned()
            .ok_or_else(unavailable)?;
        let unknown = || {
            (
                StatusCode::UNAUTHORIZED,
                Json(
                    json!({"error": "preview_link_unknown", "message": "This link does not work."}),
                ),
            )
                .into_response()
        };
        let Some(token) = parts
            .headers
            .get(PREVIEW_TOKEN_HEADER)
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|t| !t.is_empty() && t.len() <= 256)
        else {
            return Err(unknown());
        };
        match portal.previews.resolve(token).await {
            Ok(PreviewLookup::Valid { business_id }) => Ok(PreviewAccess { business_id }),
            Ok(PreviewLookup::Revoked) => Err((
                StatusCode::GONE,
                Json(json!({"error": "preview_revoked", "message": "This link has been replaced. Sign in to see your website."})),
            )
                .into_response()),
            Ok(PreviewLookup::Unknown) => Err(unknown()),
            Err(error) => {
                tracing::error!(%error, "could not check the preview link");
                Err(unavailable())
            }
        }
    }
}
