//! The Sites and sign-ins board: `GET` and `POST /api/ss/browser/sites`,
//! `PUT /api/ss/browser/sites/{id}`, `POST /api/ss/browser/sites/{id}/health` and
//! `PUT /api/ss/browser/trust-scope`.
//!
//! * GET needs `SeeHomePipelineNeeds`. Every write needs `ChangeAgentInstructions` and writes its
//!   activity line in the same transaction as the change; a write that changes nothing writes
//!   nothing.
//! * Only the address registrar may buy from the prepaid balance (`may_buy` is set by the seed,
//!   no route sets it). A site that needs no sign-in is read only.
//! * The Mac reports who it is signed in as and one health word. Nothing else: the route refuses
//!   any other field, and no `ss_browser_*` table has a column that could hold a secret. The
//!   report needs `SeeHomePipelineNeeds` (Everything and Run the day hold it, so a Mac signed in
//!   as either can report; see money only cannot), and is stamped with the relay clock.
//! * Narrowing trust narrows everything inside it: choosing "scheduling" for every site, or for
//!   one site, also narrows that scope's per-client rows that say "anything". GET lists the
//!   per-client overrides so the board can show them.
//! * A site address is a lower case host, unique across sites (409 `address_taken`).
//!
//! Cost shape: GET is two statements over tens of rows (all sites, site-level trust) plus one
//! settings probe. Every write is a primary key lock on one site (or one grouped upsert over the
//! tens of sites for a scope change of every site).

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Extension;
use axum::Json;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use buzz_core::ss::roles::Permission;
use buzz_db::ss_p6::browser_sites::{self as store, ClientTrustRow, NewSite, SiteRow, TrustRow};

use super::BrowserError;
use crate::ss::activity::{self, Actor, Entry, Target};
use crate::ss::p6::budgets::usage::BOARD_ORDER;
use crate::ss::p6::SharedClock;
use crate::ss::permission::{require, ApiError, CurrentAdmin};
use crate::ss::settings::{self, SettingError};

/// What agents may do on a site.
const AGENTS_MAY: [&str; 3] = ["read_only", "prepare_you_approve", "buy_from_balance"];
/// Sign-in health words the Mac reports.
const HEALTH: [&str; 3] = ["good", "needs_attention", "not_signed_in"];
/// The most actions an hour an admin may allow on a site.
const MAX_HOURLY_LIMIT: i64 = 10_000;

fn parse_body<T: DeserializeOwned>(body: &Bytes, shape: &'static str) -> Result<T, BrowserError> {
    serde_json::from_slice(body).map_err(|_| {
        BrowserError::Api(ApiError::bad_request(
            "bad_body",
            // The shape is only ever one of the literals below.
            match shape {
                "site" => "Send the site as {\"label\": ..., \"address\": ..., \"needsSignIn\": ..., \"usedBy\": [...], \"agentsMay\": ...}.",
                "change" => "Send {\"agentsMay\": ...} and or {\"hourlyLimit\": ...}.",
                "health" => "Send {\"signedInAs\": ..., \"health\": ...}.",
                _ => "Send {\"scope\": \"scheduling\" or \"anything\"}.",
            },
        ))
    })
}

fn site_json(site: &SiteRow, trust: Option<&TrustRow>, overrides: &[&ClientTrustRow]) -> Value {
    json!({
        "id": site.id,
        "label": site.label,
        "address": site.address,
        "usedBy": site.used_by,
        "agentsMay": site.agents_may,
        "hourlyLimit": site.hourly_limit,
        "signedInAs": site.signed_in_as,
        "signIn": site.sign_in,
        "healthAt": site.health_at,
        "trustScope": trust.map_or("scheduling", |t| t.scope.as_str()),
        // Clients whose trust on this site differs from the site's own row.
        "clientOverrides": overrides
            .iter()
            .map(|c| json!({"businessId": c.business_id, "scope": c.scope}))
            .collect::<Vec<_>>(),
    })
}

/// The earn-trust block: the threshold (one setting for agents and sites) and the scope every
/// site shares, or `scheduling` when the sites differ.
fn earn_trust(threshold: i64, sites: &[SiteRow], trust: &[TrustRow]) -> Value {
    let all_anything = !sites.is_empty()
        && sites.iter().all(|s| {
            trust
                .iter()
                .any(|t| t.site_id == s.id && t.scope == "anything")
        });
    json!({
        "afterApprovals": threshold,
        "scope": if all_anything { "anything" } else { "scheduling" },
        "oneMistakeTakesItBack": true,
    })
}

/// `GET /api/ss/browser/sites`.
pub async fn get_sites(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
) -> Result<Json<Value>, BrowserError> {
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let mut conn = pool.acquire().await?;
    let sites = store::list_sites(&mut conn).await?;
    let trust = store::site_trust(&mut conn).await?;
    let mut clients = store::client_trust(&mut conn).await?;
    let truncated = i64::try_from(clients.len()).is_ok_and(|n| n > store::CLIENT_OVERRIDE_LIMIT);
    clients.truncate(usize::try_from(store::CLIENT_OVERRIDE_LIMIT).unwrap_or(1000));
    let threshold = settings::get_conn(&mut conn, "trust.approvals_to_earn")
        .await?
        .as_i64()
        .ok_or_else(|| SettingError::TypeMismatch {
            key: "trust.approvals_to_earn".to_owned(),
            expected: "a whole number",
        })?;
    let item = |s: &SiteRow| {
        let own: Vec<&ClientTrustRow> = clients.iter().filter(|c| c.site_id == s.id).collect();
        site_json(s, trust.iter().find(|t| t.site_id == s.id), &own)
    };
    Ok(Json(json!({
        "signedIn": sites.iter().filter(|s| s.needs_sign_in).map(item).collect::<Vec<_>>(),
        "noSignIn": sites.iter().filter(|s| !s.needs_sign_in).map(item).collect::<Vec<_>>(),
        // A constant: no table or column of the browser can hold a password.
        "passwordsHeld": 0,
        "clientOverridesTruncated": truncated,
        "earnTrust": earn_trust(threshold, &sites, &trust),
    })))
}

/// A double option: absent is `None`, `null` is `Some(None)`.
fn present<'de, D, T>(d: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

fn check_hourly(limit: Option<i64>) -> Result<Option<i32>, BrowserError> {
    match limit {
        None => Ok(None),
        Some(n) if (1..=MAX_HOURLY_LIMIT).contains(&n) => Ok(i32::try_from(n).ok()),
        Some(_) => Err(BrowserError::unprocessable(
            "bad_hourly_limit",
            "An hour limit is a whole number from 1 to 10,000, or no limit.",
        )),
    }
}

fn check_agents_may(value: &str, may_buy: bool, needs_sign_in: bool) -> Result<(), BrowserError> {
    if !AGENTS_MAY.contains(&value) {
        return Err(BrowserError::unprocessable(
            "bad_agents_may",
            "Agents may read only, prepare for you to approve, or buy from the balance.",
        ));
    }
    if value == "buy_from_balance" && !may_buy {
        return Err(BrowserError::unprocessable(
            "only_the_registrar_buys",
            "Only the address registrar may buy from the balance.",
        ));
    }
    if !needs_sign_in && value != "read_only" {
        return Err(BrowserError::unprocessable(
            "read_only_site",
            "A site with no sign-in can only be read.",
        ));
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PutSite {
    agents_may: Option<String>,
    #[serde(default, deserialize_with = "present")]
    hourly_limit: Option<Option<i64>>,
}

/// `PUT /api/ss/browser/sites/{id}`: what agents may do and the hour limit.
pub async fn put_site(
    State(pool): State<PgPool>,
    Extension(clock): Extension<SharedClock>,
    me: CurrentAdmin,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, BrowserError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    let body: PutSite = parse_body(&body, "change")?;
    if body.agents_may.is_none() && body.hourly_limit.is_none() {
        return Err(BrowserError::Api(ApiError::bad_request(
            "bad_body",
            "Send what to change.",
        )));
    }
    let new_limit = match body.hourly_limit {
        Some(limit) => Some(check_hourly(limit)?),
        None => None,
    };

    let mut tx = pool.begin().await?;
    let site = store::site_for_update(&mut tx, &id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    let agents_may = body.agents_may.as_deref().unwrap_or(&site.agents_may);
    check_agents_may(agents_may, site.may_buy, site.needs_sign_in)?;
    let hourly = new_limit.unwrap_or(site.hourly_limit);
    if agents_may != site.agents_may || hourly != site.hourly_limit {
        store::update_site(&mut tx, &id, agents_may, hourly, clock.now()).await?;
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: "browser.site_changed",
                target: Target::new("browser_site", &id),
                details: json!({
                    "from": {"agentsMay": site.agents_may, "hourlyLimit": site.hourly_limit},
                    "to": {"agentsMay": agents_may, "hourlyLimit": hourly},
                }),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(json!({
        "id": id,
        "agentsMay": agents_may,
        "hourlyLimit": hourly,
    })))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PostSite {
    label: String,
    address: String,
    needs_sign_in: bool,
    used_by: Vec<String>,
    agents_may: String,
    #[serde(default)]
    hourly_limit: Option<i64>,
}

/// A lower-case host name (one trailing dot dropped, so `Example.com.` and `example.com` are the
/// same host), or `None`.
fn clean_address(raw: &str) -> Option<String> {
    let lowered = raw.trim().to_ascii_lowercase();
    let host = lowered.strip_suffix('.').unwrap_or(&lowered).to_owned();
    let ok = (3..=253).contains(&host.len())
        && host.contains('.')
        && !host.starts_with(['.', '-'])
        && !host.ends_with(['.', '-'])
        && !host.contains("..")
        && host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-');
    ok.then_some(host)
}

/// `label` as a site id: lower case words joined by dashes, at most 50 characters.
fn slugify(label: &str) -> String {
    let mut out = String::new();
    for ch in label.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-');
    let cut: String = trimmed.chars().take(50).collect();
    let cut = cut.trim_matches('-').to_owned();
    if cut.is_empty() {
        "site".to_owned()
    } else {
        cut
    }
}

/// `POST /api/ss/browser/sites` (Add a site). A new site can never buy.
pub async fn post_site(
    State(pool): State<PgPool>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Response, BrowserError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    let body: PostSite = parse_body(&body, "site")?;
    let label = body.label.trim();
    if label.is_empty() || label.chars().count() > 100 {
        return Err(BrowserError::unprocessable(
            "bad_label",
            "Give the site a name of 1 to 100 characters.",
        ));
    }
    let address = clean_address(&body.address).ok_or_else(|| {
        BrowserError::unprocessable("bad_address", "Give the site's address, like example.com.")
    })?;
    let mut used_by: Vec<String> = Vec::new();
    for slug in &body.used_by {
        if !BOARD_ORDER.contains(&slug.as_str()) {
            return Err(BrowserError::unprocessable(
                "bad_used_by",
                "Name agents from the list of seven.",
            ));
        }
        if !used_by.contains(slug) {
            used_by.push(slug.clone());
        }
    }
    if used_by.is_empty() {
        return Err(BrowserError::unprocessable(
            "bad_used_by",
            "Name at least one agent that uses the site.",
        ));
    }
    check_agents_may(&body.agents_may, false, body.needs_sign_in)?;
    let hourly = check_hourly(body.hourly_limit)?;

    let base = slugify(label);
    let mut tx = pool.begin().await?;
    let mut added = None;
    for n in 1..=20 {
        let id = if n == 1 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        let site = NewSite {
            id: &id,
            label,
            address: &address,
            needs_sign_in: body.needs_sign_in,
            used_by: &used_by,
            agents_may: &body.agents_may,
            hourly_limit: hourly,
        };
        match store::insert_site(&mut tx, &site).await {
            Ok(true) => {
                added = Some(id);
                break;
            }
            Ok(false) => {}
            Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
                return Err(BrowserError::Conflict {
                    code: "address_taken",
                    message: "Another site already uses that address.",
                });
            }
            Err(e) => return Err(e.into()),
        }
    }
    let Some(id) = added else {
        return Err(BrowserError::Conflict {
            code: "site_exists",
            message: "A site with that name already exists.",
        });
    };
    activity::record(
        &mut tx,
        Entry {
            actor: Actor::admin(me.id),
            action: "browser.site_added",
            target: Target::new("browser_site", &id),
            details: json!({
                "label": label,
                "address": address,
                "needsSignIn": body.needs_sign_in,
                "usedBy": used_by,
                "agentsMay": body.agents_may,
                "hourlyLimit": hourly,
            }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "label": label,
            "address": address,
            "usedBy": used_by,
            "agentsMay": body.agents_may,
            "hourlyLimit": hourly,
            "needsSignIn": body.needs_sign_in,
        })),
    )
        .into_response())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PostHealth {
    signed_in_as: Option<String>,
    health: String,
}

/// `POST /api/ss/browser/sites/{id}/health`: the Mac says who it is signed in as and how it is.
pub async fn post_health(
    State(pool): State<PgPool>,
    Extension(clock): Extension<SharedClock>,
    me: CurrentAdmin,
    Path(id): Path<String>,
    body: Bytes,
) -> Result<Json<Value>, BrowserError> {
    // The Mac reports its own state, signed in as Everything or Run the day: the permission both
    // hold (the one that lets a person see Home), not the one that changes instructions.
    require(&me, Permission::SeeHomePipelineNeeds)?;
    let body: PostHealth = parse_body(&body, "health")?;
    if !HEALTH.contains(&body.health.as_str()) {
        return Err(BrowserError::unprocessable(
            "bad_health",
            "Health is good, needs attention or not signed in.",
        ));
    }
    let signed_in_as = match body.signed_in_as.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(name) if name.chars().count() <= 100 => Some(name.to_owned()),
        Some(_) => {
            return Err(BrowserError::unprocessable(
                "bad_signed_in_as",
                "Who it is signed in as is 100 characters at most.",
            ))
        }
    };

    let mut tx = pool.begin().await?;
    let site = store::site_for_update(&mut tx, &id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    if !site.needs_sign_in {
        return Err(BrowserError::unprocessable(
            "no_sign_in_needed",
            "That site needs no sign-in, so it has no health to report.",
        ));
    }
    store::record_health(
        &mut tx,
        &id,
        signed_in_as.as_deref(),
        &body.health,
        clock.now(),
    )
    .await?;
    // The Mac reports often; only a change is worth a line in the activity log.
    if site.sign_in.as_deref() != Some(body.health.as_str()) || site.signed_in_as != signed_in_as {
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: "browser.site_health_changed",
                target: Target::new("browser_site", &id),
                details: json!({
                    "from": {"health": site.sign_in, "signedInAs": site.signed_in_as},
                    "to": {"health": body.health, "signedInAs": signed_in_as},
                }),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(
        json!({"id": id, "health": body.health, "signedInAs": signed_in_as}),
    ))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct PutScope {
    scope: String,
    #[serde(default)]
    site_id: Option<String>,
    #[serde(default)]
    business_id: Option<Uuid>,
}

/// `PUT /api/ss/browser/trust-scope`: what trust covers ("Only for"). With no `siteId` it covers
/// every site; with a `siteId` that site; with both a `siteId` and a `businessId` one client on it.
pub async fn put_trust_scope(
    State(pool): State<PgPool>,
    Extension(clock): Extension<SharedClock>,
    me: CurrentAdmin,
    body: Bytes,
) -> Result<Json<Value>, BrowserError> {
    require(&me, Permission::ChangeAgentInstructions)?;
    let body: PutScope = parse_body(&body, "scope")?;
    if !matches!(body.scope.as_str(), "scheduling" | "anything") {
        return Err(BrowserError::unprocessable(
            "bad_scope",
            "Trust covers scheduling posts or anything on that site.",
        ));
    }
    if body.business_id.is_some() && body.site_id.is_none() {
        return Err(BrowserError::unprocessable(
            "site_needed",
            "Name the site when you name a client.",
        ));
    }

    let mut tx = pool.begin().await?;
    if let Some(site) = &body.site_id {
        store::site_for_update(&mut tx, site)
            .await?
            .ok_or_else(ApiError::not_found)?;
    }
    let changed = store::set_trust_scope(
        &mut tx,
        &body.scope,
        body.site_id.as_deref(),
        body.business_id,
        clock.now(),
    )
    .await?;
    if !changed.sites.is_empty() || !changed.clients_narrowed.is_empty() {
        activity::record(
            &mut tx,
            Entry {
                actor: Actor::admin(me.id),
                action: "browser.trust_scope_changed",
                target: Target::new("browser_site", body.site_id.as_deref().unwrap_or("all")),
                details: json!({
                    "scope": body.scope,
                    "sites": changed.sites,
                    "businessId": body.business_id,
                    "clientsNarrowed": changed.clients_narrowed.len(),
                }),
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(json!({
        "scope": body.scope,
        "changed": changed.sites,
        "clientsNarrowed": changed
            .clients_narrowed
            .iter()
            .map(|(site, business)| json!({"siteId": site, "businessId": business}))
            .collect::<Vec<_>>(),
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_becomes_a_site_id() {
        assert_eq!(slugify("Meta Business Suite"), "meta-business-suite");
        assert_eq!(slugify("  A lead's page! "), "a-lead-s-page");
        assert_eq!(slugify("???"), "site");
        assert!(slugify(&"x".repeat(200)).len() <= 50);
    }

    #[test]
    fn only_a_plain_host_name_is_an_address() {
        assert_eq!(clean_address(" Example.COM "), Some("example.com".into()));
        assert_eq!(clean_address("Example.com."), Some("example.com".into()));
        assert_eq!(clean_address("example.com.."), None);
        assert_eq!(
            clean_address("shop.example.co.za"),
            Some("shop.example.co.za".into())
        );
        for bad in [
            "",
            "localhost",
            "https://example.com",
            "example.com/path",
            "a..b.com",
            "-a.com",
            "a b.com",
            "example.com:8080",
        ] {
            assert_eq!(clean_address(bad), None, "{bad:?}");
        }
    }
}
