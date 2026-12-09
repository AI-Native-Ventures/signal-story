//! The signed-in admin and the permissions a route can ask for.
//!
//! THIN STUB. Task 8 owns admin sign-in, roles and the real permission list. It replaces
//! [`Permission`] with the full set and adds middleware that puts an [`AdminSession`] into the
//! request extensions. Until that middleware exists nothing inserts a session, so every
//! Signal Story admin route answers 401: the routes fail closed.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;

use super::activity::Actor;

/// What a signed-in admin may be allowed to do. Task 8 extends this list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Permission {
    /// Change how the agents behave and what the computers do (the `computers.*` settings).
    ChangeAgentInstructions,
    /// Connect accounts and invite admins (the `connections.*` settings).
    ConnectAccountsInviteAdmins,
    /// Read the activity log. Task 8 decides which roles hold it.
    ViewActivity,
}

/// A signed-in admin as the routes see them. Task 8's middleware builds it from the sign-in.
#[derive(Debug, Clone)]
pub struct AdminSession {
    actor: Actor,
    permissions: Vec<Permission>,
}

impl AdminSession {
    /// A session for `actor` holding exactly `permissions`.
    pub fn new(actor: Actor, permissions: Vec<Permission>) -> Self {
        Self { actor, permissions }
    }

    /// Who is acting.
    pub fn actor(&self) -> Actor {
        self.actor.clone()
    }

    /// Whether this admin holds `permission`.
    pub fn allows(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }
}

/// The signed-in admin, if the sign-in middleware (Task 8) put one in the request. A route turns
/// `None` into 401, so a request nobody signed in for gets nothing.
pub(super) struct MaybeSession(pub(super) Option<AdminSession>);

impl<S: Send + Sync> FromRequestParts<S> for MaybeSession {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        Ok(Self(parts.extensions.get::<AdminSession>().cloned()))
    }
}
