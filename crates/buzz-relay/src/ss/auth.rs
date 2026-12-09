//! The signed-in admin as the settings routes see them.
//!
//! The permission list is `buzz_core::ss::roles::Permission` (nine permissions, three roles);
//! [`super::permission::CurrentAdmin`] is what a route asks for. [`AdminSession`] stays as the
//! small value the settings routes check; a `CurrentAdmin` converts into one. Until the sign-in
//! layer (Task 9) puts a session or a `CurrentAdmin` into the request, every Signal Story admin
//! route answers 401: the routes fail closed.

use super::activity::Actor;

pub use buzz_core::ss::roles::Permission;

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
        self.actor
    }

    /// Whether this admin holds `permission`.
    pub fn allows(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }
}
