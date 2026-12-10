//! Admins, roles and profiles: the HTTP routes and the first-admin bootstrap.
//!
//! * `GET /api/ss/admins`: every active admin with when they were last in (Everything only).
//! * `PATCH /api/ss/admins/{id}` `{ "role": ... }` or `{ "status": "removed" }`: change a role or
//!   remove an admin (Everything only).
//! * `GET /api/ss/roles`: the role by permission matrix, read from `Role::allows`.
//! * `GET /api/ss/me`, `PATCH /api/ss/me`: the signed-in admin's own profile.
//!
//! Security shape: the acting admin is the [`CurrentAdmin`] the sign-in layer resolved from the
//! device key. No route reads an admin id, a role or a permission from a body or query to decide
//! who is acting. `PATCH /api/ss/me` refuses any field it does not know (so `role` or `id` in
//! its body is a 400, never applied).
//!
//! The last Everything admin cannot be demoted or removed. The check runs inside the change's
//! transaction after `SELECT ... FOR UPDATE` on every active Everything admin, so two changes
//! that would each leave one Everything admin run one after the other, and the second sees the
//! first one's result. The acting admin's role is read again under that lock.
//!
//! Cost shape: a role change is one lock query over the (at most a few) active Everything admins,
//! two primary key reads, one update and one activity insert. The list is one query over a
//! handful of admins. Role checks themselves cost nothing extra: the sign-in layer's one indexed
//! lookup per request supplies the role.

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::routing::{get, patch};
use axum::{Json, Router};
use serde::{Deserialize, Deserializer};
use serde_json::{json, Map, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use buzz_core::ss::roles::{Permission, Role};
use buzz_db::ss_admins::{self, AdminRow, ProfileUpdate};

use super::activity::{self, ActivityError, Actor, Entry, Target};
use super::permission::{require, ApiError, CurrentAdmin};

/// The seven agents and their daily job caps, from the corrected AgentsControl board
/// (design/canvas-corrections.json, "<Agent> daily cap", approved 8 Dec 2026). They sum to 490.
pub const AGENT_SEED: [(&str, i32); 7] = [
    ("scout", 100),
    ("messenger", 90),
    ("designer", 10),
    ("support", 60),
    ("success", 20),
    ("publisher", 200),
    ("bookkeeper", 10),
];

/// Write one admin activity line inside the caller's transaction: `actor` did `action` to the
/// admin `target` (target kind `admin`, target id the admin's id). Every admin change goes
/// through here, so the change and its line commit or roll back together.
pub(crate) async fn log_admin_event(
    conn: &mut PgConnection,
    actor: Uuid,
    target: Uuid,
    action: &str,
    details: Value,
) -> Result<(), ActivityError> {
    activity::record(
        conn,
        Entry {
            actor: Actor::admin(actor),
            action,
            target: Target::new("admin", target),
            details,
        },
    )
    .await
    .map(|_| ())
}

// ---- views ----------------------------------------------------------------------------------

fn admin_view(row: &AdminRow) -> Value {
    json!({
        "id": row.id,
        "email": row.email,
        "name": row.name,
        "cell": row.cell,
        "photoMediaId": row.photo_media_id,
        "role": row.role,
        "status": row.status,
        "notify": row.notify,
    })
}

fn rfc3339(at: chrono::DateTime<chrono::Utc>) -> String {
    at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

// ---- list -----------------------------------------------------------------------------------

async fn list_admins(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ConnectAccountsInviteAdmins)?;
    let mut conn = pool.acquire().await?;
    let rows = ss_admins::list_with_last_in(&mut conn).await?;
    let admins: Vec<Value> = rows
        .iter()
        .map(|row| {
            let mut view = admin_view(&row.admin);
            view["lastIn"] = match row.last_seen_at {
                Some(at) => json!({"at": rfc3339(at), "city": row.last_city}),
                None => Value::Null,
            };
            view
        })
        .collect();
    Ok(Json(json!({ "admins": admins })))
}

// ---- change a role or remove an admin -------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AdminChangeBody {
    role: Option<String>,
    status: Option<String>,
}

enum AdminChange {
    Role(Role),
    Remove,
}

fn parse_change(body: &[u8]) -> Result<AdminChange, ApiError> {
    let body: AdminChangeBody = serde_json::from_slice(body).map_err(|_| {
        ApiError::bad_request(
            "bad_body",
            "Send {\"role\": ...} or {\"status\": \"removed\"}.",
        )
    })?;
    match (body.role, body.status) {
        (Some(role), None) => Role::parse(&role)
            .map(AdminChange::Role)
            .ok_or_else(|| ApiError::bad_request("unknown_role", "That is not a role.")),
        (None, Some(status)) if status == "removed" => Ok(AdminChange::Remove),
        _ => Err(ApiError::bad_request(
            "bad_body",
            "Send {\"role\": ...} or {\"status\": \"removed\"}.",
        )),
    }
}

/// Apply a role change or removal to `target`, acting as `actor`.
///
/// Order inside the transaction: lock the Everything admins, read the acting admin again, check
/// they may still do this, then check the last-Everything rule, then write the change and its
/// activity line.
async fn change_admin(
    pool: &PgPool,
    actor: &CurrentAdmin,
    target: Uuid,
    change: AdminChange,
) -> Result<AdminRow, ApiError> {
    let mut tx = pool.begin().await?;
    let everything = ss_admins::lock_everything(&mut tx).await?;

    // The role in the request may be a few milliseconds old: believe the locked rows instead.
    let acting = ss_admins::get(&mut tx, actor.id)
        .await?
        .ok_or_else(ApiError::not_allowed)?;
    let acting_role = Role::parse(&acting.role).ok_or_else(ApiError::not_allowed)?;
    if acting.status != "active" || !acting_role.allows(Permission::ConnectAccountsInviteAdmins) {
        return Err(ApiError::not_allowed());
    }

    let row = ss_admins::get(&mut tx, target)
        .await?
        .filter(|r| r.status == "active")
        .ok_or_else(ApiError::not_found)?;
    let current = Role::parse(&row.role).ok_or_else(ApiError::internal)?;
    let target_is_last_everything = everything.len() == 1 && everything.contains(&target);

    match change {
        AdminChange::Role(new_role) => {
            if new_role == current {
                return Ok(row);
            }
            if target_is_last_everything && new_role != Role::Everything {
                return Err(ApiError::last_everything_admin());
            }
            ss_admins::set_role(&mut tx, target, new_role.as_str()).await?;
            log_admin_event(
                &mut tx,
                actor.id,
                target,
                "admin.role_changed",
                json!({"from": current.as_str(), "to": new_role.as_str()}),
            )
            .await?;
        }
        AdminChange::Remove => {
            if target_is_last_everything {
                return Err(ApiError::last_everything_admin());
            }
            ss_admins::set_removed(&mut tx, target).await?;
            // The agents they owned go to the admin removing them (an Everything admin, so the
            // new owner holds every right), in this same transaction. An admin removing
            // themself hands them to another active Everything admin; one exists, because the
            // last-Everything check above passed for an Everything admin.
            let new_owner = if actor.id == target {
                everything
                    .iter()
                    .copied()
                    .find(|id| *id != target)
                    .ok_or_else(ApiError::last_everything_admin)?
            } else {
                actor.id
            };
            let agents = ss_admins::transfer_agents(&mut tx, target, new_owner).await?;
            log_admin_event(
                &mut tx,
                actor.id,
                target,
                "admin.removed",
                json!({"agents": agents}),
            )
            .await?;
        }
    }
    let updated = ss_admins::get(&mut tx, target)
        .await?
        .ok_or_else(ApiError::internal)?;
    tx.commit().await?;
    Ok(updated)
}

/// Run a role change below the extractor, with a `CurrentAdmin` whose role is stale. Tests only.
#[cfg(test)]
pub(super) async fn change_for_test(
    pool: &PgPool,
    actor: &CurrentAdmin,
    target: Uuid,
    role: Role,
) -> Result<AdminRow, ApiError> {
    change_admin(pool, actor, target, AdminChange::Role(role)).await
}

async fn patch_admin(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    // Who you are, then what your role allows, only then what you sent.
    require(&me, Permission::ConnectAccountsInviteAdmins)?;
    let target = Uuid::parse_str(&id).map_err(|_| ApiError::not_found())?;
    let change = parse_change(&body)?;
    let row = change_admin(&pool, &me, target, change).await?;
    Ok(Json(admin_view(&row)))
}

// ---- roles ----------------------------------------------------------------------------------

async fn get_roles(_me: CurrentAdmin) -> Json<Value> {
    let roles: Vec<Value> = Role::ALL
        .iter()
        .map(|role| {
            let allows: Map<String, Value> = Permission::ALL
                .iter()
                .map(|p| (p.as_str().to_owned(), Value::Bool(role.allows(*p))))
                .collect();
            json!({"role": role.as_str(), "allows": allows})
        })
        .collect();
    Json(json!({
        "permissions": Permission::ALL.iter().map(|p| p.as_str()).collect::<Vec<_>>(),
        "roles": roles,
    }))
}

// ---- me -------------------------------------------------------------------------------------

fn me_view(row: &AdminRow) -> Result<Value, ApiError> {
    let role = Role::parse(&row.role).ok_or_else(ApiError::internal)?;
    let mut view = admin_view(row);
    view["permissions"] = json!(role
        .permissions()
        .iter()
        .map(|p| p.as_str())
        .collect::<Vec<_>>());
    Ok(view)
}

async fn get_me(State(pool): State<PgPool>, me: CurrentAdmin) -> Result<Json<Value>, ApiError> {
    let mut conn = pool.acquire().await?;
    let row = ss_admins::get(&mut conn, me.id)
        .await?
        .filter(|r| r.status == "active")
        .ok_or_else(ApiError::not_signed_in)?;
    Ok(Json(me_view(&row)?))
}

/// Distinguish "field absent" (`None`) from "field is null" (`Some(None)`).
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Ok(Some(Option::deserialize(d)?))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct ProfileBody {
    name: Option<String>,
    #[serde(default, deserialize_with = "present")]
    cell: Option<Option<String>>,
    notify: Option<Value>,
}

const MAX_NOTIFY_KEYS: usize = 20;

/// The largest request body any admin route reads.
const MAX_BODY_BYTES: usize = 16 * 1024;

fn bad_field(message: &'static str) -> ApiError {
    ApiError::bad_request("invalid_field", message)
}

/// A display name as stored: trimmed, 1 to 100 characters. `None` when it is not one.
pub(super) fn valid_name(raw: &str) -> Option<String> {
    let name = raw.trim();
    (!name.is_empty() && name.chars().count() <= 100 && !name.chars().any(char::is_control))
        .then(|| name.to_owned())
}

/// A cell number as stored: trimmed, digits, spaces and `+ - ( )` only, at most 32 characters.
/// `Some(None)` is a blank number (no cell); `None` is a number that is not allowed.
pub(super) fn valid_cell(raw: &str) -> Option<Option<String>> {
    let text = raw.trim();
    if text.is_empty() {
        return Some(None);
    }
    let ok = text.chars().count() <= 32
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, ' ' | '+' | '-' | '(' | ')'));
    ok.then(|| Some(text.to_owned()))
}

fn profile_update(body: ProfileBody) -> Result<(ProfileUpdate, Vec<&'static str>), ApiError> {
    let mut update = ProfileUpdate::default();
    let mut fields = Vec::new();
    if let Some(name) = body.name {
        let name =
            valid_name(&name).ok_or_else(|| bad_field("Use a name of 1 to 100 characters."))?;
        update.name = Some(name);
        fields.push("name");
    }
    if let Some(cell) = body.cell {
        let cell = match cell {
            None => None,
            Some(text) => valid_cell(&text)
                .ok_or_else(|| bad_field("Use digits, spaces, + - and brackets only."))?,
        };
        update.cell = Some(cell);
        fields.push("cell");
    }
    if let Some(notify) = body.notify {
        let ok = notify.as_object().is_some_and(|map| {
            map.len() <= MAX_NOTIFY_KEYS
                && map
                    .iter()
                    .all(|(k, v)| !k.is_empty() && k.chars().count() <= 64 && v.is_boolean())
        });
        if !ok {
            return Err(bad_field("Notices must be on or off for each kind."));
        }
        update.notify = Some(notify);
        fields.push("notify");
    }
    if fields.is_empty() {
        return Err(ApiError::bad_request(
            "bad_body",
            "Send at least one of name, cell, notify.",
        ));
    }
    Ok((update, fields))
}

async fn patch_me(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body: ProfileBody = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request(
            "bad_body",
            "Send name, cell or notify. Nothing else can be changed here.",
        )
    })?;
    let (update, fields) = profile_update(body)?;
    let mut tx = pool.begin().await?;
    let row = ss_admins::update_profile(&mut tx, me.id, &update)
        .await?
        .ok_or_else(ApiError::not_signed_in)?;
    log_admin_event(
        &mut tx,
        me.id,
        me.id,
        "admin.profile_changed",
        json!({"fields": fields}),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(me_view(&row)?))
}

/// The admin routes. Every one needs a [`CurrentAdmin`] from the sign-in layer (Task 9).
pub fn router(pool: PgPool) -> Router {
    Router::new()
        .route("/api/ss/admins", get(list_admins))
        .route("/api/ss/admins/{id}", patch(patch_admin))
        .route("/api/ss/roles", get(get_roles))
        .route("/api/ss/me", get(get_me).patch(patch_me))
        // Every body here is a few dozen bytes; refuse anything past 16 KiB before it is read.
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(pool)
}

// ---- first admin ----------------------------------------------------------------------------

/// Why the first admin could not be created.
#[derive(Debug, thiserror::Error)]
pub enum BootstrapError {
    /// `ss_admins` already has a row.
    #[error("admins already exist")]
    AlreadyExist,
    /// The email does not look like an email address.
    #[error("that is not a valid email address")]
    InvalidEmail,
    /// The name is empty or longer than 100 characters.
    #[error("the name must be 1 to 100 characters")]
    InvalidName,
    /// The database failed.
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
}

/// Trim, lower-case and sanity-check an email address. No mail is sent; this only keeps typos
/// out. Admin emails are stored and looked up in lower case. Only ASCII is accepted, so Rust's
/// lower-casing here and Postgres's `lower()` in the table's CHECK can never disagree.
pub fn normalize_email(raw: &str) -> Option<String> {
    let email = raw.trim();
    let (local, domain) = email.split_once('@')?;
    let ok = !local.is_empty()
        && email.len() <= 254
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && email.is_ascii()
        && !email.chars().any(|c| c.is_whitespace() || c.is_control());
    ok.then(|| email.to_ascii_lowercase())
}

/// Create the first Everything admin and the seven agent rows they own, in one transaction,
/// and only when `ss_admins` is empty. Two runs at once cannot both succeed (advisory lock).
pub async fn bootstrap_first_admin(
    pool: &PgPool,
    email: &str,
    name: &str,
) -> Result<Uuid, BootstrapError> {
    let email = normalize_email(email).ok_or(BootstrapError::InvalidEmail)?;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(BootstrapError::InvalidName);
    }
    let mut tx = pool.begin().await?;
    ss_admins::lock_bootstrap(&mut tx).await?;
    if ss_admins::any_admin(&mut tx).await? {
        return Err(BootstrapError::AlreadyExist);
    }
    let id = ss_admins::insert(&mut tx, &email, name, Role::Everything.as_str(), None).await?;
    for (slug, cap) in AGENT_SEED {
        ss_admins::insert_agent(&mut tx, slug, id, cap).await?;
    }
    tx.commit().await?;
    Ok(id)
}

/// Read `--email <e> --name <n>` (in either order) from the words after the command name.
pub fn parse_bootstrap_args(args: &[String]) -> Result<(String, String), String> {
    let usage = "usage: buzz-relay ss-bootstrap-admin --email <email> --name <name>";
    let mut email = None;
    let mut name = None;
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        let slot = match flag.as_str() {
            "--email" => &mut email,
            "--name" => &mut name,
            _ => return Err(usage.to_owned()),
        };
        let value = iter.next().ok_or_else(|| usage.to_owned())?;
        if slot.replace(value.clone()).is_some() {
            return Err(usage.to_owned());
        }
    }
    match (email, name) {
        (Some(email), Some(name)) => Ok((email, name)),
        _ => Err(usage.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_caps_sum_to_the_board_total() {
        assert_eq!(AGENT_SEED.iter().map(|(_, cap)| cap).sum::<i32>(), 490);
        assert_eq!(AGENT_SEED.len(), 7);
    }

    #[test]
    fn email_check_keeps_typos_out() {
        assert_eq!(
            normalize_email("  ada@example.test "),
            Some("ada@example.test".to_owned())
        );
        assert_eq!(
            normalize_email("Ada@Example.TEST"),
            Some("ada@example.test".to_owned())
        );
        for bad in [
            "",
            "ada",
            "ada@",
            "ad\u{e9}@example.test",
            "@example.test",
            "ada@example",
            "a b@x.test",
            "a@@x.test",
        ] {
            assert_eq!(normalize_email(bad), None, "{bad}");
        }
    }

    #[test]
    fn bootstrap_args_need_both_flags_once() {
        let words = |s: &[&str]| s.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            parse_bootstrap_args(&words(&["--name", "Ada", "--email", "ada@example.test"])),
            Ok(("ada@example.test".to_owned(), "Ada".to_owned()))
        );
        assert!(parse_bootstrap_args(&words(&["--email", "ada@example.test"])).is_err());
        assert!(parse_bootstrap_args(&words(&["--email"])).is_err());
        assert!(parse_bootstrap_args(&words(&[
            "--email", "a@x.test", "--email", "b@x.test", "--name", "A"
        ]))
        .is_err());
        assert!(parse_bootstrap_args(&words(&["--other", "x"])).is_err());
    }
}
