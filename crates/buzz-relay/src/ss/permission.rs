//! Who is asking, and whether their role allows it.
//!
//! The acting admin comes from the signed-in device, never from the request body, query or path.
//! The sign-in layer (Task 9: NIP-98 on the device key) resolves the device with
//! [`load_current_admin`] on every request and puts the result into the request extensions;
//! the [`CurrentAdmin`] extractor reads it from there. Nothing else can create one, so a route
//! that asks for a `CurrentAdmin` answers 401 until that layer is in front of it: routes fail
//! closed.
//!
//! The role is read from the database on each request (one indexed lookup, see
//! `buzz_db::ss_admins::device_admin`), so a demotion or a removal takes effect on the next
//! request and is never cached in the session.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use buzz_core::ss::roles::{Permission, Role};

use super::activity::Actor;
use super::auth::AdminSession;

/// An error the Signal Story admin routes answer with: `{"error": "<code>", "message": "..."}`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    /// The HTTP status.
    pub status: StatusCode,
    /// Short machine code, for example `not_allowed`.
    pub code: &'static str,
    /// Plain words for the person.
    pub message: &'static str,
}

impl ApiError {
    /// No signed-in admin on the request.
    pub fn not_signed_in() -> Self {
        Self {
            status: StatusCode::UNAUTHORIZED,
            code: "not_signed_in",
            message: "Sign in to continue.",
        }
    }

    /// The admin's role does not allow this.
    pub fn not_allowed() -> Self {
        Self {
            status: StatusCode::FORBIDDEN,
            code: "not_allowed",
            message: "Your role does not allow this.",
        }
    }

    /// Nothing there with that id.
    pub fn not_found() -> Self {
        Self {
            status: StatusCode::NOT_FOUND,
            code: "not_found",
            message: "There is nothing there.",
        }
    }

    /// The request was not understood.
    pub fn bad_request(code: &'static str, message: &'static str) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code,
            message,
        }
    }

    /// The change would leave nobody with the Everything role.
    pub fn last_everything_admin() -> Self {
        Self {
            status: StatusCode::CONFLICT,
            code: "last_everything_admin",
            message: "There must always be one admin with the Everything role.",
        }
    }

    /// The database failed. Log it where it happened; the person only sees this.
    pub fn internal() -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            code: "internal",
            message: "Something went wrong. Try again.",
        }
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!(error = %e, "signal story admin database error");
        Self::internal()
    }
}

impl From<super::activity::ActivityError> for ApiError {
    fn from(e: super::activity::ActivityError) -> Self {
        tracing::error!(error = %e, "signal story admin activity error");
        Self::internal()
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (
            self.status,
            Json(json!({"error": self.code, "message": self.message})),
        )
            .into_response()
    }
}

/// The signed-in admin: who they are, their role right now and the device they signed with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurrentAdmin {
    /// The admin's id.
    pub id: Uuid,
    /// Their role as stored when this request arrived.
    pub role: Role,
    /// The device key (64 hex characters) that signed the request.
    pub device_pubkey: String,
}

impl<S: Send + Sync> FromRequestParts<S> for CurrentAdmin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .extensions
            .get::<CurrentAdmin>()
            .cloned()
            .ok_or_else(ApiError::not_signed_in)
    }
}

impl From<&CurrentAdmin> for AdminSession {
    fn from(admin: &CurrentAdmin) -> Self {
        AdminSession::new(Actor::admin(admin.id), admin.role.permissions())
    }
}

/// Refuse with 403 `not_allowed` unless the admin's role holds `permission`.
pub fn require(admin: &CurrentAdmin, permission: Permission) -> Result<(), ApiError> {
    if admin.role.allows(permission) {
        Ok(())
    } else {
        Err(ApiError::not_allowed())
    }
}

/// Resolve a device key to its admin. One indexed lookup (see `buzz_db::ss_admins::device_admin`).
/// `None` when the device is unknown or signed out, or its admin is removed, or the stored role
/// text is not one of the three roles (fail closed).
pub async fn load_current_admin(
    pool: &PgPool,
    device_pubkey: &str,
) -> Result<Option<CurrentAdmin>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    let found = buzz_db::ss_admins::device_admin(&mut conn, device_pubkey).await?;
    Ok(found.and_then(|row| {
        Role::parse(&row.role).map(|role| CurrentAdmin {
            id: row.admin_id,
            role,
            device_pubkey: device_pubkey.to_owned(),
        })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn admin(role: Role) -> CurrentAdmin {
        CurrentAdmin {
            id: Uuid::nil(),
            role,
            device_pubkey: "0".repeat(64),
        }
    }

    #[test]
    fn require_follows_the_role_matrix() {
        for role in Role::ALL {
            for p in Permission::ALL {
                let result = require(&admin(role), p);
                assert_eq!(result.is_ok(), role.allows(p), "{role:?} {p:?}");
                if let Err(e) = result {
                    assert_eq!(e.status, StatusCode::FORBIDDEN);
                    assert_eq!(e.code, "not_allowed");
                }
            }
        }
    }

    #[tokio::test]
    async fn not_allowed_body_is_the_agreed_shape() {
        let response = ApiError::not_allowed().into_response();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let bytes = axum::body::to_bytes(response.into_body(), 4096)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"], "not_allowed");
    }
}
