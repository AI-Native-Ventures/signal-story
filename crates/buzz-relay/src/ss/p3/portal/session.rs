//! Portal sessions: a signed-in browser.
//!
//! The cookie value is 256 bits from the operating system's random source, shown once (in the
//! `Set-Cookie` of the sign-in answer) and stored only as its SHA-256. Anyone who reads the
//! database therefore cannot sign in as an owner.
//!
//! A session is live while all of these hold:
//!
//! - it has not been signed out (`revoked_at` is null);
//! - it is before its absolute end (`expires_at`, `portal.session_hours` after sign-in, 8 hours);
//! - it was used within the idle limit (`last_seen_at + idle_seconds`, `portal.session_idle_minutes`
//!   after the last request, 60 minutes). Each request moves `last_seen_at` forward, so activity
//!   keeps a session alive until the absolute end and not past it.
//!
//! The idle limit in force when the session was made is stored on the row, so a request reads no
//! setting.
//!
//! # Cost shape
//!
//! [`resolve`] is the statement every portal request runs: ONE update, found by the unique index on
//! `token_hash` (one row), joined to its account by primary key. Writing `last_seen_at` on every
//! request is one row write; the portal's request rate (an owner clicking) makes that cheap.
//! [`create`] is one insert, [`revoke`] one update by the same index.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::{DateTime, Duration, Utc};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;
use zeroize::Zeroizing;

/// A session as the routes see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    /// The session row.
    pub session_id: Uuid,
    /// The account.
    pub account_id: Uuid,
    /// The business the account belongs to.
    pub business_id: Uuid,
}

/// A session just made: the cookie value (shown once) and when the cookie should end.
pub struct NewSession {
    /// The session row.
    pub session_id: Uuid,
    /// The cookie value. Never stored, never logged.
    pub token: Zeroizing<String>,
    /// The absolute end.
    pub expires_at: DateTime<Utc>,
}

impl std::fmt::Debug for NewSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewSession")
            .field("session_id", &self.session_id)
            .field("token", &"[redacted]")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

/// The hash a cookie value is stored as.
pub fn hash_token(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

fn new_token() -> Zeroizing<String> {
    // 32 bytes from the thread's cryptographic generator, which is seeded from the operating system.
    let bytes = Zeroizing::new(rand::random::<[u8; 32]>());
    Zeroizing::new(URL_SAFE_NO_PAD.encode(*bytes))
}

/// Make a session for `account_id` on `conn` (the sign-in transaction). `idle` and `absolute` are
/// the settings in force.
pub async fn create(
    conn: &mut PgConnection,
    account_id: Uuid,
    now: DateTime<Utc>,
    idle: Duration,
    absolute: Duration,
) -> Result<NewSession, sqlx::Error> {
    let token = new_token();
    let session_id = Uuid::new_v4();
    let expires_at = now + absolute;
    sqlx::query(
        "INSERT INTO ss_portal_sessions \
           (id, account_id, token_hash, created_at, last_seen_at, idle_seconds, expires_at) \
         VALUES ($1, $2, $3, $4, $4, $5, $6)",
    )
    .bind(session_id)
    .bind(account_id)
    .bind(hash_token(&token).to_vec())
    .bind(now)
    .bind(i32::try_from(idle.num_seconds()).unwrap_or(i32::MAX))
    .bind(expires_at)
    .execute(&mut *conn)
    .await?;
    Ok(NewSession {
        session_id,
        token,
        expires_at,
    })
}

/// The live session for a cookie value, with its idle clock moved to `now`. `None` for an unknown,
/// signed-out, idle or expired session, and for an account that is not active.
pub async fn resolve(
    pool: &PgPool,
    token: &str,
    now: DateTime<Utc>,
) -> Result<Option<Caller>, sqlx::Error> {
    let row: Option<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "UPDATE ss_portal_sessions s \
            SET last_seen_at = GREATEST(s.last_seen_at, $2) \
           FROM ss_client_accounts a \
          WHERE s.token_hash = $1 \
            AND a.id = s.account_id AND a.status = 'active' \
            AND s.revoked_at IS NULL \
            AND s.expires_at > $2 \
            AND s.last_seen_at > $2 - s.idle_seconds * interval '1 second' \
          RETURNING s.id, s.account_id, a.business_id",
    )
    .bind(hash_token(token).to_vec())
    .bind(now)
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|(session_id, account_id, business_id)| Caller {
        session_id,
        account_id,
        business_id,
    }))
}

/// Whether a session is still live, without moving its idle clock (a long open stream asks this
/// every few seconds and must not keep the session alive by itself).
pub async fn is_live(
    pool: &PgPool,
    session_id: Uuid,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM ss_portal_sessions s \
                         WHERE s.id = $1 AND s.revoked_at IS NULL AND s.expires_at > $2 \
                           AND s.last_seen_at > $2 - s.idle_seconds * interval '1 second')",
    )
    .bind(session_id)
    .bind(now)
    .fetch_one(pool)
    .await
}

/// Sign a session out. Idempotent. Returns the account it belonged to, if it was live.
pub async fn revoke(
    pool: &PgPool,
    token: &str,
    now: DateTime<Utc>,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE ss_portal_sessions SET revoked_at = $2 \
          WHERE token_hash = $1 AND revoked_at IS NULL RETURNING account_id",
    )
    .bind(hash_token(token).to_vec())
    .bind(now)
    .fetch_optional(pool)
    .await
}

/// The cookie value in a `Cookie` header, for the cookie called `name`.
pub fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str> {
    header
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(n, _)| *n == name)
        .map(|(_, v)| v)
        .filter(|v| !v.is_empty() && v.len() <= 128)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_is_256_bits_and_never_repeats() {
        let a = new_token();
        let b = new_token();
        assert_ne!(*a, *b);
        // 32 bytes in unpadded base64url is 43 characters.
        assert_eq!(a.len(), 43);
        assert_eq!(URL_SAFE_NO_PAD.decode(a.as_str()).unwrap().len(), 32);
        assert_ne!(hash_token(&a), hash_token(&b));
    }

    #[test]
    fn the_cookie_is_found_by_its_exact_name() {
        let header = "a=1; __Host-ss_portal=abc123; other=2";
        assert_eq!(cookie_value(header, "__Host-ss_portal"), Some("abc123"));
        assert_eq!(
            cookie_value(header, "ss_portal"),
            None,
            "a suffix is not the name"
        );
        assert_eq!(cookie_value("ss_portal=", "ss_portal"), None);
        assert_eq!(cookie_value("", "ss_portal"), None);
    }

    #[test]
    fn a_session_prints_without_its_token() {
        let session = NewSession {
            session_id: Uuid::nil(),
            token: Zeroizing::new("SECRET-COOKIE-VALUE".to_owned()),
            expires_at: Utc::now(),
        };
        assert!(!format!("{session:?}").contains("SECRET-COOKIE-VALUE"));
    }
}
