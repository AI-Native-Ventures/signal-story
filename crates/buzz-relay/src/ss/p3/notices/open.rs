//! The link a notice carries, `https://{portal}/n/{token}`, and the mark that it was opened.
//!
//! Two routes, on the portal host only:
//!
//! - `GET /n/{token}` serves the app page and nothing else. It never reads or writes the database,
//!   so a WhatsApp link preview, a virus scanner or a crawler that fetches the link never counts as
//!   an open.
//! - `POST /api/ss/portal/notices/{token}/opened` marks the notice opened. Only the app's own
//!   script makes that call, after a person's browser has loaded the page. The first call stores
//!   the time and every later call changes nothing. The answer is 204 for a known token (first or
//!   repeat) and 404 for any other, with no body either way.
//!
//! The token is 43 characters of base64url, minted when the scheduler claims the notice; only its
//! sha256 is stored. A token opens only a notice that is being sent or was sent: one whose send
//! failed, or that went back to waiting, cannot be marked opened by an old token.
//!
//! Cost shape: `GET` is one file read. `POST` is one probe of `ss_notices_token_idx` and, the first
//! time, one update by primary key. No scan.

use std::sync::Arc;

use axum::extract::{Path, Request, State};
use axum::http::header::{CACHE_CONTROL, HOST};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use buzz_core::ss::clock::Clock;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::config::normalize_host;
use crate::ss::p3::portal::static_files::{not_found, StaticFiles, NO_STORE};

/// A token is base64url, 43 characters from 32 random bytes. Anything outside this shape is
/// answered 404 without a database call.
const MIN_TOKEN: usize = 20;
const MAX_TOKEN: usize = 128;

/// What marking a token did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    /// This call set `opened_at`.
    First,
    /// The notice was already opened; nothing changed.
    Already,
    /// No notice that is being sent or was sent has this token.
    Unknown,
}

/// Whether `token` has the shape a minted token has.
pub fn token_shape_ok(token: &str) -> bool {
    (MIN_TOKEN..=MAX_TOKEN).contains(&token.len())
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The sha256 of a token, the only form of it that is stored.
pub fn token_hash(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// Mark the notice with this token opened, once.
///
/// `clock` supplies the open time: the business's own time when the business has a test offset,
/// the same time `sent_at` was stamped with, so the Messages line "Opened after 4 minutes" is the
/// difference of two readings of one clock.
pub async fn mark_opened(
    pool: &PgPool,
    clock: &dyn Clock,
    token: &str,
) -> Result<Opened, sqlx::Error> {
    if !token_shape_ok(token) {
        return Ok(Opened::Unknown);
    }
    let hash = token_hash(token);
    let row: Option<(Uuid, Option<Uuid>, bool)> = sqlx::query_as(
        "SELECT id, business_id, opened_at IS NOT NULL FROM ss_notices \
         WHERE link_token_hash = $1 AND state IN ('sending', 'sent')",
    )
    .bind(&hash[..])
    .fetch_optional(pool)
    .await?;
    let Some((id, business, already)) = row else {
        return Ok(Opened::Unknown);
    };
    if already {
        return Ok(Opened::Already);
    }
    let now = match business {
        Some(business) => clock.now_for(business),
        None => clock.now(),
    };
    let first = stamp_opened(pool, id, now).await?;
    Ok(if first {
        Opened::First
    } else {
        Opened::Already
    })
}

/// Set `opened_at` on a notice that has none. `true` when this call set it; `false` when an
/// earlier call had (two calls racing past the read in [`mark_opened`] leave the first time).
pub(super) async fn stamp_opened(
    pool: &PgPool,
    id: Uuid,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<bool, sqlx::Error> {
    let changed = sqlx::query(
        "UPDATE ss_notices SET opened_at = $2, updated_at = now() \
         WHERE id = $1 AND opened_at IS NULL",
    )
    .bind(id)
    .bind(now)
    .execute(pool)
    .await?
    .rows_affected();
    Ok(changed == 1)
}

/// What the notice routes need.
#[derive(Clone)]
pub struct OpenState {
    pool: PgPool,
    clock: Arc<dyn Clock>,
    files: StaticFiles,
    portal_host: String,
}

impl OpenState {
    /// Routes for the portal host `portal_host` (in the [`normalize_host`] spelling), serving the
    /// app in `portal_dir`.
    pub fn new(
        pool: PgPool,
        clock: Arc<dyn Clock>,
        portal_dir: std::path::PathBuf,
        portal_host: String,
    ) -> Self {
        Self {
            pool,
            clock,
            files: StaticFiles::new(portal_dir),
            portal_host,
        }
    }

    fn is_portal(&self, request: &Request) -> bool {
        request
            .headers()
            .get(HOST)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|raw| normalize_host(raw) == self.portal_host)
    }
}

/// `GET /n/{token}` and `POST /api/ss/portal/notices/{token}/opened`.
pub fn router(state: OpenState) -> Router {
    Router::new()
        .route("/n/{token}", get(page))
        .route("/api/ss/portal/notices/{token}/opened", post(opened))
        .with_state(state)
}

/// The app page. The token is not read: the page is the same for every link.
async fn page(
    State(state): State<OpenState>,
    Path(_token): Path<String>,
    request: Request,
) -> Response {
    // The portal host guard already answers 404 for every other host; this is the second wall for
    // a relay whose guard is not in front (a test, a future mount).
    if !state.is_portal(&request) {
        return not_found();
    }
    state.files.index(request.method() == Method::HEAD).await
}

async fn opened(
    State(state): State<OpenState>,
    Path(token): Path<String>,
    request: Request,
) -> Response {
    if !state.is_portal(&request) {
        return not_found();
    }
    match mark_opened(&state.pool, state.clock.as_ref(), &token).await {
        Ok(Opened::First | Opened::Already) => {
            let mut response = StatusCode::NO_CONTENT.into_response();
            response
                .headers_mut()
                .insert(CACHE_CONTROL, HeaderValue::from_static(NO_STORE));
            response
        }
        Ok(Opened::Unknown) => not_found(),
        Err(error) => {
            tracing::error!(%error, "could not mark a notice opened");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_shape() {
        assert!(token_shape_ok(&"a".repeat(43)));
        assert!(token_shape_ok("AbC-_123456789012345678901234567890123456"));
        assert!(!token_shape_ok(""));
        assert!(!token_shape_ok("short"));
        assert!(!token_shape_ok(&"a".repeat(129)));
        assert!(!token_shape_ok(&format!("{}/", "a".repeat(43))));
        assert!(!token_shape_ok(&format!("{}%", "a".repeat(43))));
    }

    #[test]
    fn hash_is_sha256_of_the_text() {
        // sha256("abc")
        assert_eq!(
            hex::encode(token_hash("abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
