//! The channel routes. See the module above for what each one does.
//!
//! One user action is one transaction: a channel, its agents, its post rules, the creator's notify
//! choice and the activity line commit together or not at all. Creating, changing and archiving
//! take the registry lock first, so two admins who make a channel with the same name at the same
//! moment get one 201 and one 409 `name_taken`, never two rows.
//!
//! Cost shape (7 to 30 channels): the list is one statement (see `buzz_db::ss_p6::channels`); a
//! write is the registry lock, a handful of primary key writes and one activity line.

use std::collections::HashSet;

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use buzz_db::ss_p6::channels as store;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;

use buzz_core::ss::roles::Permission;

use super::{is_valid_slug, slug_of_normalized, CHANNEL_AGENT_ORDER};
use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::permission::{require, ApiError, CurrentAdmin};

/// The largest request body a channel route reads.
const MAX_BODY_BYTES: usize = 8 * 1024;
/// The longest channel name, in characters.
const MAX_NAME_CHARS: usize = 60;
/// The longest purpose, in characters.
const MAX_PURPOSE_CHARS: usize = 280;
/// The longest channel address, in characters.
const MAX_SLUG_CHARS: usize = 64;

fn name_taken() -> ApiError {
    ApiError {
        status: StatusCode::CONFLICT,
        code: "name_taken",
        message: "There is a channel with that name already.",
    }
}

fn slug_taken() -> ApiError {
    ApiError {
        status: StatusCode::CONFLICT,
        code: "slug_taken",
        message: "There is a channel with that address already.",
    }
}

fn bad_slug() -> ApiError {
    ApiError::bad_request(
        "bad_slug",
        "The address can have lower case letters, digits and single hyphens only.",
    )
}

fn name_empty() -> ApiError {
    ApiError::bad_request(
        "name_empty",
        "Give the channel a name with letters or numbers.",
    )
}

fn name_too_long() -> ApiError {
    ApiError::bad_request("name_too_long", "That channel name is too long.")
}

fn purpose_too_long() -> ApiError {
    ApiError::bad_request("purpose_too_long", "That purpose is too long.")
}

fn unknown_agent() -> ApiError {
    ApiError::bad_request("unknown_agent", "One of those agents does not exist.")
}

fn bad_body() -> ApiError {
    ApiError::bad_request("bad_body", "That request was not understood.")
}

fn bad_tell_me() -> ApiError {
    ApiError::bad_request(
        "bad_tell_me",
        "Tell me must be named, every_thread or never.",
    )
}

fn default_channel() -> ApiError {
    ApiError {
        status: StatusCode::CONFLICT,
        code: "default_channel",
        message: "The seven starting channels cannot be archived.",
    }
}

fn channel_archived() -> ApiError {
    ApiError {
        status: StatusCode::CONFLICT,
        code: "channel_archived",
        message: "That channel is archived.",
    }
}

/// When agents post, as sent. Any field left out is true when making a channel and unchanged
/// when changing one.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PostWhenBody {
    start: Option<bool>,
    needs_person: Option<bool>,
    finished: Option<bool>,
}

/// `slug` is the address the desktop form worked out from the name. It is optional: when it is
/// left out the server works the address out from the name the same way.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct CreateBody {
    name: String,
    slug: Option<String>,
    #[serde(default)]
    purpose: String,
    #[serde(default)]
    agents: Vec<String>,
    post_when: Option<PostWhenBody>,
    tell_me: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PatchBody {
    name: Option<String>,
    purpose: Option<String>,
    agents: Option<Vec<String>>,
    post_when: Option<PostWhenBody>,
    tell_me: Option<String>,
}

fn channel_json(row: &store::ChannelRow) -> Value {
    json!({
        "slug": row.slug,
        "name": row.name,
        "purpose": row.purpose,
        "isDefault": row.is_default,
        "position": row.position,
        "agents": row.agents,
        "postWhen": {
            "start": row.on_start,
            "needsPerson": row.on_needs_person,
            "finished": row.on_finished,
        },
        "tellMe": row.notify,
        "createdBy": row.created_by,
        "createdAt": row.created_at,
        "archivedAt": row.archived_at,
    })
}

fn agent_order() -> Vec<String> {
    CHANNEL_AGENT_ORDER
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
}

/// The name trimmed, 1 to 60 characters.
fn clean_name(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(name_empty());
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(name_too_long());
    }
    Ok(name.to_owned())
}

fn clean_purpose(purpose: &str) -> Result<String, ApiError> {
    let purpose = purpose.trim();
    if purpose.chars().count() > MAX_PURPOSE_CHARS {
        return Err(purpose_too_long());
    }
    Ok(purpose.to_owned())
}

/// Every agent must be one of the seven; repeats are dropped. The result is in board order.
fn clean_agents(agents: &[String]) -> Result<Vec<String>, ApiError> {
    let wanted: HashSet<&str> = agents.iter().map(String::as_str).collect();
    if wanted.iter().any(|a| !CHANNEL_AGENT_ORDER.contains(a)) {
        return Err(unknown_agent());
    }
    Ok(CHANNEL_AGENT_ORDER
        .iter()
        .filter(|a| wanted.contains(**a))
        .map(|a| (*a).to_owned())
        .collect())
}

fn clean_tell_me(choice: &str) -> Result<String, ApiError> {
    if store::NOTIFY_CHOICES.contains(&choice) {
        Ok(choice.to_owned())
    } else {
        Err(bad_tell_me())
    }
}

/// The address of `name`, worked out with Postgres normalising the accents away.
async fn slug_for(conn: &mut sqlx::PgConnection, name: &str) -> Result<String, ApiError> {
    let normalized = store::normalize_name(conn, name).await?;
    let slug = slug_of_normalized(&normalized);
    if slug.is_empty() {
        return Err(name_empty());
    }
    if slug.chars().count() > MAX_SLUG_CHARS {
        return Err(name_too_long());
    }
    Ok(slug)
}

async fn list_channels(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let mut conn = pool.acquire().await?;
    let rows = store::list(&mut conn, me.id, &agent_order()).await?;
    Ok(Json(Value::Array(rows.iter().map(channel_json).collect())))
}

async fn create_channel(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    require(&me, Permission::CheckPreviewsAnswerChats)?;
    let body: CreateBody = serde_json::from_slice(&body).map_err(|_| bad_body())?;
    let name = clean_name(&body.name)?;
    let purpose = clean_purpose(&body.purpose)?;
    let agents = clean_agents(&body.agents)?;
    let tell_me = match &body.tell_me {
        Some(choice) => clean_tell_me(choice)?,
        None => store::DEFAULT_NOTIFY.to_owned(),
    };
    let when = body.post_when.unwrap_or_default();
    let (on_start, on_needs_person, on_finished) = (
        when.start.unwrap_or(store::DEFAULT_POST_WHEN),
        when.needs_person.unwrap_or(store::DEFAULT_POST_WHEN),
        when.finished.unwrap_or(store::DEFAULT_POST_WHEN),
    );
    // A slug that was sent must pass the desktop rule as it stands; nothing is fixed up for it.
    if let Some(slug) = &body.slug {
        if !is_valid_slug(slug) {
            return Err(bad_slug());
        }
    }

    let mut tx = pool.begin().await?;
    store::lock_registry(&mut tx).await?;
    let slug = match body.slug {
        Some(slug) => {
            if store::slug_exists(&mut tx, &slug).await? {
                return Err(slug_taken());
            }
            slug
        }
        None => slug_for(&mut tx, &name).await?,
    };
    let position = store::next_position(&mut tx).await?;
    let made = store::insert(
        &mut tx,
        &store::NewChannel {
            slug: &slug,
            name: &name,
            purpose: &purpose,
            created_by: me.id,
        },
        position,
    )
    .await?;
    if made == store::Inserted::NameTaken {
        return Err(name_taken());
    }
    store::add_agents(&mut tx, &slug, &agents).await?;
    store::set_post_rules(&mut tx, &slug, on_start, on_needs_person, on_finished).await?;
    store::set_notify(&mut tx, &slug, me.id, &tell_me).await?;
    let row = store::get(&mut tx, &slug, me.id, &agent_order())
        .await?
        .ok_or_else(ApiError::internal)?;
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(me.id),
            action: "channel.created",
            target: Target::new("channel", &slug),
            details: json!({
                "name": name,
                "purpose": purpose,
                "agents": agents,
                "postWhen": {
                    "start": on_start,
                    "needsPerson": on_needs_person,
                    "finished": on_finished,
                },
            }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(channel_json(&row))))
}

async fn patch_channel(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    Path(slug): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    let body: PatchBody = serde_json::from_slice(&body).map_err(|_| bad_body())?;
    let changes_channel = body.name.is_some()
        || body.purpose.is_some()
        || body.agents.is_some()
        || body.post_when.is_some();
    if !changes_channel && body.tell_me.is_none() {
        return Err(ApiError::bad_request(
            "bad_body",
            "Send something to change.",
        ));
    }
    // A notify choice is the admin's own; anything about the channel itself is work organising.
    if changes_channel {
        require(&me, Permission::CheckPreviewsAnswerChats)?;
    } else {
        require(&me, Permission::SeeHomePipelineNeeds)?;
    }
    let name = body.name.as_deref().map(clean_name).transpose()?;
    let purpose = body.purpose.as_deref().map(clean_purpose).transpose()?;
    let agents = body.agents.as_deref().map(clean_agents).transpose()?;
    let tell_me = body.tell_me.as_deref().map(clean_tell_me).transpose()?;

    let mut tx = pool.begin().await?;
    store::lock_registry(&mut tx).await?;
    let (_, archived) = store::lock_one(&mut tx, &slug)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if archived {
        return Err(channel_archived());
    }
    let before = store::get(&mut tx, &slug, me.id, &agent_order())
        .await?
        .ok_or_else(ApiError::not_found)?;

    let mut changed: Vec<&str> = Vec::new();
    if let Some(name) = &name {
        if *name != before.name {
            let new_slug = slug_for(&mut tx, name).await?;
            if store::name_or_slug_taken(&mut tx, &new_slug, name, &slug).await? {
                return Err(name_taken());
            }
            changed.push("name");
        }
    }
    if let Some(purpose) = &purpose {
        if *purpose != before.purpose {
            changed.push("purpose");
        }
    }
    if name.is_some() || purpose.is_some() {
        let new_name = name.as_deref().filter(|n| *n != before.name);
        let new_purpose = purpose.as_deref().filter(|p| *p != before.purpose);
        store::update_details(&mut tx, &slug, new_name, new_purpose).await?;
    }
    if let Some(agents) = &agents {
        if *agents != before.agents {
            store::replace_agents(&mut tx, &slug, agents).await?;
            changed.push("agents");
        }
    }
    if let Some(when) = &body.post_when {
        let next = (
            when.start.unwrap_or(before.on_start),
            when.needs_person.unwrap_or(before.on_needs_person),
            when.finished.unwrap_or(before.on_finished),
        );
        if next != (before.on_start, before.on_needs_person, before.on_finished) {
            store::set_post_rules(&mut tx, &slug, next.0, next.1, next.2).await?;
            changed.push("postWhen");
        }
    }
    if let Some(choice) = &tell_me {
        if *choice != before.notify {
            store::set_notify(&mut tx, &slug, me.id, choice).await?;
        }
    }
    let after = store::get(&mut tx, &slug, me.id, &agent_order())
        .await?
        .ok_or_else(ApiError::internal)?;
    if !changed.is_empty() {
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: "channel.changed",
                target: Target::new("channel", &slug),
                details: json!({
                    "fields": changed,
                    "name": after.name,
                    "agents": after.agents,
                }),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(channel_json(&after)))
}

async fn archive_channel(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    Path(slug): Path<String>,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::CheckPreviewsAnswerChats)?;
    let mut tx = pool.begin().await?;
    store::lock_registry(&mut tx).await?;
    let (is_default, _) = store::lock_one(&mut tx, &slug)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if is_default {
        return Err(default_channel());
    }
    // Archiving twice is the same answer the second time, and one activity line.
    if let Some(name) = store::archive(&mut tx, &slug).await? {
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: "channel.archived",
                target: Target::new("channel", &slug),
                details: json!({ "name": name }),
            },
        )
        .await?;
    }
    let row = store::get(&mut tx, &slug, me.id, &agent_order())
        .await?
        .ok_or_else(ApiError::internal)?;
    tx.commit().await?;
    Ok(Json(channel_json(&row)))
}

/// The channel routes. Every one needs a [`CurrentAdmin`] from the sign-in layer.
pub fn routes(pool: PgPool) -> Router {
    Router::new()
        .route("/api/ss/channels", get(list_channels).post(create_channel))
        .route(
            "/api/ss/channels/{slug}",
            axum::routing::patch(patch_channel),
        )
        .route("/api/ss/channels/{slug}/archive", post(archive_channel))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(pool)
}
