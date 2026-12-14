//! Preview links: make one, find the preview behind one, revoke them.
//!
//! A link carries a token: 32 random bytes as 43 base64url characters (`A-Za-z0-9_-`). Only the
//! sha256 of the token is stored (`ss_preview_tokens.token_hash`), so a copy of the database holds
//! no working link and a lost token cannot be read back, only replaced. The token is shown once,
//! when [`issue`] returns it.
//!
//! A closed preview takes no new link ([`issue`] refuses) and no link of a closed preview works
//! ([`resolve`] answers `Revoked`, even for a link made after the close by some other path).
//! Times come from the clock port, `now_for` the preview's business.
//!
//! Cost shape: [`issue`] is one locked preview probe and one insert, [`resolve`] is one primary
//! key probe of the token table and one of the preview, [`revoke_all`] is a range of the
//! preview's tokens (a handful).

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use buzz_db::ss_previews as db;
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use uuid::Uuid;

use super::state::PreviewState;
use super::PreviewError;
use crate::ss::p3::ports::ClockPort;

/// How long a token is, in characters.
pub const TOKEN_LEN: usize = 43;

/// Why links were revoked, stored in `ss_preview_tokens.revoked_reason`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevokeReason {
    /// The owner signed in with a code for the first time after paying (ruling R11).
    FirstSignIn,
    /// The preview was closed.
    Closed,
    /// An admin took the link away.
    Admin,
}

impl RevokeReason {
    /// The value stored.
    pub fn as_str(self) -> &'static str {
        match self {
            RevokeReason::FirstSignIn => "first_sign_in",
            RevokeReason::Closed => "closed",
            RevokeReason::Admin => "admin",
        }
    }
}

/// The preview a token belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewRef {
    /// The preview.
    pub preview_id: Uuid,
    /// The business it is for.
    pub business_id: Uuid,
    /// Its state now.
    pub state: PreviewState,
}

/// What a token turned out to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolved {
    /// No such link (never made, or not even shaped like one).
    Unknown,
    /// The link existed and was revoked.
    Revoked(PreviewRef),
    /// The link works.
    Active(PreviewRef),
}

/// A fresh token: 32 random bytes as 43 base64url characters.
pub fn mint() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; 32]>())
}

/// The sha256 of a token: what is stored.
pub fn hash(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

/// Whether `text` is shaped like a token: 43 characters of `A-Za-z0-9_-`. A request with anything
/// else is answered "unknown" without touching the database.
pub fn has_token_shape(text: &str) -> bool {
    text.len() == TOKEN_LEN
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Make a link for a preview and return its token. The token is not stored, only its hash.
/// Refused for a closed preview ([`PreviewError::Closed`]). The preview row is locked while the
/// link is made, so a close at the same moment either comes first (this is refused) or comes
/// after (and revokes the new link with the rest).
pub async fn issue(
    conn: &mut PgConnection,
    clock: &dyn ClockPort,
    preview_id: Uuid,
) -> Result<String, PreviewError> {
    let preview = db::preview_for_update(conn, preview_id)
        .await?
        .ok_or(PreviewError::NotFound)?;
    if preview.state == PreviewState::Closed.as_str() {
        return Err(PreviewError::Closed);
    }
    let now = clock.now_for(preview.business_id);
    let token = mint();
    db::insert_token(conn, &hash(&token), preview_id, now).await?;
    Ok(token)
}

/// Find the preview behind a token.
pub async fn resolve(conn: &mut PgConnection, token: &str) -> Result<Resolved, PreviewError> {
    if !has_token_shape(token) {
        return Ok(Resolved::Unknown);
    }
    let Some(found) = db::lookup_token(conn, &hash(token)).await? else {
        return Ok(Resolved::Unknown);
    };
    let state = PreviewState::parse(&found.state).ok_or_else(|| {
        PreviewError::BadRow(format!(
            "preview {} has state {:?}",
            found.preview_id, found.state
        ))
    })?;
    let preview = PreviewRef {
        preview_id: found.preview_id,
        business_id: found.business_id,
        state,
    };
    // A link of a closed preview never works, whatever its own row says.
    Ok(
        if found.revoked_at.is_some() || state == PreviewState::Closed {
            Resolved::Revoked(preview)
        } else {
            Resolved::Active(preview)
        },
    )
}

/// Revoke every working link of a preview. Returns how many were revoked (0 when none was left).
pub async fn revoke_all(
    conn: &mut PgConnection,
    clock: &dyn ClockPort,
    preview_id: Uuid,
    reason: RevokeReason,
) -> Result<u64, PreviewError> {
    let preview = db::preview(conn, preview_id)
        .await?
        .ok_or(PreviewError::NotFound)?;
    revoke_at(conn, preview_id, reason, clock.now_for(preview.business_id)).await
}

/// [`revoke_all`] at a time the caller already took from the clock for the preview's business
/// (a state change that has the preview row in hand).
pub(super) async fn revoke_at(
    conn: &mut PgConnection,
    preview_id: Uuid,
    reason: RevokeReason,
    now: DateTime<Utc>,
) -> Result<u64, PreviewError> {
    Ok(db::revoke_tokens(conn, preview_id, reason.as_str(), now).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_minted_token_has_the_shape_and_is_new_every_time() {
        let a = mint();
        let b = mint();
        assert_eq!(a.len(), TOKEN_LEN);
        assert!(has_token_shape(&a));
        assert_ne!(a, b);
    }

    #[test]
    fn the_shape_check_refuses_everything_else() {
        assert!(!has_token_shape(""));
        assert!(!has_token_shape(&"a".repeat(42)));
        assert!(!has_token_shape(&"a".repeat(44)));
        assert!(!has_token_shape(&format!("{}+", "a".repeat(42))));
        assert!(!has_token_shape(&format!("{}/", "a".repeat(42))));
        assert!(!has_token_shape(&format!("{}=", "a".repeat(42))));
        assert!(!has_token_shape(&format!("{} ", "a".repeat(42))));
        assert!(!has_token_shape(&format!("{}\u{e9}", "a".repeat(41))));
        assert!(has_token_shape(&format!("{}-_", "a".repeat(41))));
    }

    #[test]
    fn the_hash_is_a_sha256_of_the_text() {
        // sha256("abc")
        assert_eq!(
            hex::encode(hash("abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
