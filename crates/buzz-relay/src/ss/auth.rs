//! The signed-in admin as the settings routes see them.
//!
//! The permission list is `buzz_core::ss::roles::Permission` (nine permissions, three roles);
//! [`super::permission::CurrentAdmin`] is what a route asks for. [`AdminSession`] stays as the
//! small value the settings routes check; a `CurrentAdmin` converts into one. Until the sign-in
//! layer (Task 9) puts a session or a `CurrentAdmin` into the request, every Signal Story admin
//! route answers 401: the routes fail closed.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;

use super::activity::Actor;
use super::permission::CurrentAdmin;

pub use buzz_core::ss::roles::Permission;

/// A signed-in admin as the routes see them. Task 9's sign-in layer puts a [`CurrentAdmin`] in
/// the request and [`MaybeSession`] turns it into this.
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

/// The signed-in admin, if the sign-in layer (Task 9) put one in the request: an `AdminSession`
/// directly, or a `CurrentAdmin` (turned into a session from its role). A route turns `None`
/// into 401, so a request nobody signed in for gets nothing.
pub(super) struct MaybeSession(pub(super) Option<AdminSession>);

impl<S: Send + Sync> FromRequestParts<S> for MaybeSession {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        let session = parts.extensions.get::<AdminSession>().cloned().or_else(|| {
            parts
                .extensions
                .get::<CurrentAdmin>()
                .map(AdminSession::from)
        });
        Ok(Self(session))
    }
}
