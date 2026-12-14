//! The trust routes.
//!
//! * `GET /api/ss/trust`: the Autonomy page (eight rows with their record, the week tiles, where
//!   trust goes back to).
//! * `PUT /api/ss/trust/{type}` `{ "mode": ... }`: change how much one kind of ask comes to an admin.
//! * `PUT /api/ss/trust/withdraw-to` `{ "spotCheck": bool }`: where trust goes back to.
//! * `POST /api/ss/approvals/{id}/seen`: the first time an approval card is opened.
//! * `GET /api/ss/agents/tools`: the 14 by 7 tools grid.
//!
//! Only an admin who may change an agent's instructions and budget (Everything) changes trust. Any
//! signed-in admin reads the page and notes that a card was opened.
//!
//! Cost shape. The page is: the 13 kinds (13 rows), the 8 modes, four setting reads (a primary key
//! lookup each) and ONE grouped query over the window of the ledger, answered from the
//! `(approval_type, decided_at DESC)` index (about 12,000 rows a month, 120,000 at ten times). It
//! never reads a row per approval and never runs a query per kind. Every other route is a handful of
//! keyed statements.

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::{DateTime, Duration, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use ss_p6_rules::trust::{self as rule, AlwaysAdmin, ApprovalType, Mode, TypeRecord};
use uuid::Uuid;

use buzz_core::ss::clock::Clock;
use buzz_core::ss::roles::Permission;
use buzz_db::ss_p6::trust as store;

use super::tools;
use super::ApprovalDirectory;
use super::ACTION_MODE_CHANGED;
use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::permission::{require, ApiError, CurrentAdmin};
use crate::ss::settings;

const WITHDRAW_SETTING: &str = "trust.withdraw_to_spot_check";
const SECONDS_IN_A_DAY: i64 = 86_400;
/// The week the tiles cover.
const WEEK_DAYS: i64 = 7;

/// What every route here needs: the pool, where "now" comes from and who knows the approvals.
#[derive(Clone)]
struct Ctx {
    pool: PgPool,
    clock: Arc<dyn Clock>,
    approvals: Arc<dyn ApprovalDirectory>,
}

fn unprocessable(code: &'static str, message: &'static str) -> ApiError {
    ApiError {
        status: StatusCode::UNPROCESSABLE_ENTITY,
        code,
        message,
    }
}

fn internal(error: impl std::fmt::Display) -> ApiError {
    tracing::error!(%error, "signal story trust route failed");
    ApiError::internal()
}

fn rfc3339(at: DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

async fn int_setting(conn: &mut sqlx::PgConnection, key: &str) -> Result<i64, ApiError> {
    Ok(super::setting_value(conn, key).await?.as_i64().unwrap_or(0))
}

/// "Ready to trust": the kind's record is ready and the kind is not trusted already. The counts come
/// from the database; the rule is the rules crate's own (`TypeRecord::from_counts`, then
/// `ready_to_trust`), the same one `fold` uses.
pub(super) fn ready(fold: &store::TypeFold, earn: i64, mode: Mode) -> bool {
    let count = |n: i64| u32::try_from(n.max(0)).unwrap_or(u32::MAX);
    let record = TypeRecord::from_counts(
        count(fold.approvals),
        count(fold.changed),
        count(fold.undone),
        count(fold.complaints),
        count(earn),
    );
    rule::ready_to_trust(&record, mode)
}

// ---- GET /api/ss/trust ----------------------------------------------------------------------------

async fn get_trust(State(ctx): State<Ctx>, _me: CurrentAdmin) -> Result<Json<Value>, ApiError> {
    let now = ctx.clock.now();
    let pool = ctx.pool.clone();
    let mut conn = pool.acquire().await?;
    let types = store::list_types(&mut conn).await?;
    let modes: HashMap<String, Mode> = store::modes(&mut conn)
        .await?
        .into_iter()
        .map(|row| (row.approval_type, Mode::from_stored(&row.mode)))
        .collect();
    let window_days = int_setting(&mut conn, "trust.window_days").await?;
    let earn = int_setting(&mut conn, "trust.approvals_to_earn").await?;
    let spot_every = int_setting(&mut conn, "trust.spot_check_every").await?;
    let to_spot = super::setting_value(&mut conn, WITHDRAW_SETTING)
        .await?
        .as_bool()
        .unwrap_or(false);

    let keys: Vec<String> = types.iter().map(|t| t.key.clone()).collect();
    let window_start = now - Duration::seconds(window_days.saturating_mul(SECONDS_IN_A_DAY));
    let week_start = now - Duration::days(WEEK_DAYS);
    let folds: HashMap<String, store::TypeFold> =
        store::fold(&mut conn, &keys, window_start, week_start, now)
            .await?
            .into_iter()
            .map(|row| (row.approval_type, row.fold))
            .collect();

    let mut rows = Vec::new();
    let mut always = Vec::new();
    let (mut week_approvals, mut week_changed, mut ready_count) = (0_i64, 0_i64, 0_i64);
    let mut week_seconds = 0_i64;
    for kind in &types {
        let fold = folds.get(&kind.key).copied().unwrap_or_default();
        week_seconds += fold.week_seconds;
        if kind.always_admin {
            always.push(kind.label.clone());
            continue;
        }
        let default_mode =
            ApprovalType::from_key(&kind.key).map_or(Mode::Ask, ApprovalType::default_mode);
        let mode = modes.get(&kind.key).copied().unwrap_or(default_mode);
        let is_ready = ready(&fold, earn, mode);
        week_approvals += fold.week_approvals;
        week_changed += fold.week_changed;
        ready_count += i64::from(is_ready);
        rows.push(json!({
            "key": kind.key,
            "agent": kind.agent_slug,
            "label": kind.label,
            "mode": mode.key(),
            "spotCheckEvery": (mode == Mode::SpotCheck).then_some(spot_every),
            "ready": is_ready,
            "record": {
                "approvals": fold.approvals,
                "autoApproved": fold.auto_approved,
                "changed": fold.changed,
                "undone": fold.undone,
                "complaints": fold.complaints,
                "windowDays": window_days,
            },
        }));
    }
    let changed_percent = if week_approvals > 0 {
        ((week_changed as f64) * 100.0 / (week_approvals as f64)).round() as i64
    } else {
        0
    };
    // Seconds spent on approvals, averaged over the days of the week, in whole minutes.
    let minutes_per_day = ((week_seconds as f64) / (WEEK_DAYS as f64 * 60.0)).round() as i64;
    Ok(Json(json!({
        "week": {
            "approvals": week_approvals,
            "changedByYou": week_changed,
            "changedPercent": changed_percent,
            "readyToTrust": ready_count,
            "minutesPerDay": minutes_per_day,
        },
        "rows": rows,
        "alwaysWithAdmin": always,
        "withdrawTo": if to_spot { "spot_check" } else { "ask" },
        "withdrawOn": {"changed": true, "complaint": true},
        "approvalsToEarn": earn,
        "windowDays": window_days,
    })))
}

// ---- PUT /api/ss/trust/{type} -----------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModeBody {
    mode: String,
}

async fn put_mode(
    State(ctx): State<Ctx>,
    me: CurrentAdmin,
    Path(key): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    // Order matters: who you are, then what you may touch, only then what you sent.
    require(&me, Permission::ChangeAgentInstructions)?;
    let ModeBody { mode } = serde_json::from_slice(&body)
        .map_err(|_| ApiError::bad_request("bad_body", "Send the mode as {\"mode\": \"ask\"}."))?;
    let mode = Mode::parse(&mode)
        .ok_or_else(|| unprocessable("bad_mode", "The mode is ask, spot_check or trusted."))?;

    let now = ctx.clock.now();
    let pool = ctx.pool.clone();
    let mut tx = pool.begin().await?;
    let kind = store::type_by_key(&mut tx, &key).await?.ok_or(ApiError {
        status: StatusCode::NOT_FOUND,
        code: "unknown_approval_type",
        message: "There is no kind of ask with that name.",
    })?;
    if kind.always_admin {
        // These always ask: the only mode they can have is "ask", and they have no row to change.
        // A key the rule does not know is refused too (fail closed).
        let refused = match AlwaysAdmin::from_key(&key) {
            Some(always) => rule::set_mode_always(always, mode).is_err(),
            None => true,
        };
        return if refused {
            Err(unprocessable(
                "always_stays_with_you",
                "This one always stays with you, so it cannot be trusted.",
            ))
        } else {
            Ok(Json(
                json!({"key": key, "mode": "ask", "since": Value::Null}),
            ))
        };
    }
    let from = store::mode_for_update(&mut tx, &key)
        .await?
        .map(|stored| Mode::from_stored(&stored))
        .ok_or_else(|| unprocessable("not_trustable", "This kind of ask has no trust setting."))?;
    if from != mode {
        store::set_mode(&mut tx, &key, mode.key(), now, Some(me.id)).await?;
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: ACTION_MODE_CHANGED,
                target: Target::new("approval_type", &key),
                details: json!({"approvalType": key, "from": from.key(), "to": mode.key()}),
            },
        )
        .await?;
    }
    let since = if from != mode {
        now
    } else {
        store::modes(&mut tx)
            .await?
            .into_iter()
            .find(|row| row.approval_type == key)
            .map_or(now, |row| row.since)
    };
    tx.commit().await?;
    Ok(Json(
        json!({"key": key, "mode": mode.key(), "since": rfc3339(since)}),
    ))
}

// ---- PUT /api/ss/trust/withdraw-to -------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct WithdrawBody {
    spot_check: bool,
}

async fn put_withdraw_to(
    State(ctx): State<Ctx>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Json<Value>, ApiError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    let pool = ctx.pool.clone();
    let WithdrawBody { spot_check } = serde_json::from_slice(&body).map_err(|_| {
        ApiError::bad_request("bad_body", "Send the choice as {\"spotCheck\": true}.")
    })?;
    let (_, current) = settings::get_versioned(&pool, WITHDRAW_SETTING)
        .await
        .map_err(internal)?;
    if current.as_bool() != Some(spot_check) {
        settings::set_checked(
            &pool,
            WITHDRAW_SETTING,
            json!(spot_check),
            Actor::admin(me.id),
            None,
        )
        .await
        .map_err(internal)?;
    }
    Ok(Json(json!({"spotCheck": spot_check})))
}

// ---- POST /api/ss/approvals/{id}/seen -----------------------------------------------------------------

async fn post_seen(
    State(ctx): State<Ctx>,
    me: CurrentAdmin,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    // Whoever may see what needs a person may note that a card was opened. A See money admin may not.
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let id = Uuid::parse_str(&id)
        .map_err(|_| ApiError::bad_request("bad_id", "That is not an approval id."))?;
    let mut conn = ctx.pool.acquire().await?;
    if !ctx
        .approvals
        .exists(&mut conn, id)
        .await
        .map_err(internal)?
    {
        return Err(ApiError {
            status: StatusCode::NOT_FOUND,
            code: "unknown_approval",
            message: "There is no approval with that id.",
        });
    }
    let seen = store::mark_seen(&mut conn, id, ctx.clock.now(), me.id).await?;
    Ok(Json(json!({"approvalId": id, "seenAt": rfc3339(seen)})))
}

// ---- GET /api/ss/agents/tools -------------------------------------------------------------------------

async fn get_tools(State(ctx): State<Ctx>, _me: CurrentAdmin) -> Result<Json<Value>, ApiError> {
    let mut conn = ctx.pool.acquire().await?;
    let modes: HashMap<String, Mode> = store::modes(&mut conn)
        .await?
        .into_iter()
        .map(|row| (row.approval_type, Mode::from_stored(&row.mode)))
        .collect();
    let mode_of = |kind: ApprovalType| {
        modes
            .get(kind.key())
            .copied()
            .unwrap_or_else(|| kind.default_mode())
    };
    let rows: Vec<Value> = tools::ROWS
        .iter()
        .map(|row| {
            let cells: Vec<&str> = row.cells.iter().map(|c| tools::word(*c, mode_of)).collect();
            json!({"key": row.key, "label": row.label, "cells": cells})
        })
        .collect();
    Ok(Json(json!({"agents": tools::AGENTS, "rows": rows})))
}

/// The trust routes. The static `withdraw-to` segment wins over the `{type}` capture.
pub(super) fn router(
    pool: PgPool,
    clock: Arc<dyn Clock>,
    approvals: Arc<dyn ApprovalDirectory>,
) -> Router {
    Router::new()
        .route("/api/ss/trust", get(get_trust))
        .route("/api/ss/trust/withdraw-to", put(put_withdraw_to))
        .route("/api/ss/trust/{approval_type}", put(put_mode))
        .route("/api/ss/approvals/{id}/seen", post(post_seen))
        .route("/api/ss/agents/tools", get(get_tools))
        .with_state(Ctx {
            pool,
            clock,
            approvals,
        })
}
