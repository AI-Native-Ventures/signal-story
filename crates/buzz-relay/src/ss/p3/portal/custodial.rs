//! Custodial Nostr keys: one per client account, made with the account, sealed, never shown.
//!
//! A client has no Nostr key of their own. Their messages to Signal Story are posted into the
//! Messages thread under a key Signal Story holds for them. That key:
//!
//! - is made when the account is made ([`generate`]);
//! - is sealed with `SS_SECRETS_KEK` through Colony's `whatsapp::secrets` (AES-256-GCM, a fresh
//!   nonce, bound to the community and the account id so a sealed key cannot be moved to another
//!   account) and stored as nonce then ciphertext in `ss_portal_keys.sealed_nsec`;
//! - is opened only by [`load_keys`], which the Messages thread adapter (`ThreadPort::post`) is the
//!   one caller of. No route returns it, no log line carries it, and the types here print as
//!   `[redacted]`.
//!
//! # Cost shape
//!
//! Making a key is one key generation and one seal (microseconds). Reading it is one primary key
//! probe of `ss_portal_keys`.

use std::fmt;

use buzz_core::tenant::SS_COMMUNITY_ID;
use nostr::Keys;
use sqlx::PgPool;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::whatsapp::secrets::{self, SecretField};

/// Why a key could not be made, sealed or opened. Never carries key material.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CustodialError {
    /// `SS_SECRETS_KEK` is not set.
    #[error("the secrets key is not set")]
    NoKek,
    /// Sealing or opening failed (wrong key, tampered bytes, another account).
    #[error("the sealed key could not be used")]
    Unusable,
    /// The account has no key.
    #[error("the account has no custodial key")]
    Missing,
    /// The database failed.
    #[error("the key could not be read: {0}")]
    Database(String),
}

/// A new key, ready to store: what goes into `ss_portal_keys`.
pub struct NewKey {
    /// The public key, lower case hex (64 characters).
    pub public_key: String,
    /// Nonce then ciphertext.
    pub sealed_nsec: Vec<u8>,
    /// Which key sealed it.
    pub kek_id: String,
}

impl fmt::Debug for NewKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NewKey")
            .field("public_key", &self.public_key)
            .field("sealed_nsec", &"[redacted]")
            .field("kek_id", &self.kek_id)
            .finish()
    }
}

/// Make a key for `account_id` and seal it. The plain secret exists only inside this call.
pub fn generate(kek: &[u8; 32], account_id: Uuid) -> Result<NewKey, CustodialError> {
    let keys = Keys::generate();
    let secret = Zeroizing::new(keys.secret_key().to_secret_hex());
    let sealed = secrets::seal(
        kek,
        SS_COMMUNITY_ID,
        account_id,
        SecretField::AppSecret,
        secret.as_str(),
    )
    .map_err(|_| CustodialError::Unusable)?;
    let mut stored = Vec::with_capacity(sealed.nonce.len() + sealed.ciphertext.len());
    stored.extend_from_slice(&sealed.nonce);
    stored.extend_from_slice(&sealed.ciphertext);
    Ok(NewKey {
        public_key: keys.public_key().to_hex(),
        sealed_nsec: stored,
        kek_id: secrets::kek_id(kek),
    })
}

/// Open a sealed key. Fails for another key, another account or tampered bytes.
pub fn open_secret(
    kek: &[u8; 32],
    kek_id: &str,
    account_id: Uuid,
    sealed: &[u8],
) -> Result<Zeroizing<String>, CustodialError> {
    if sealed.len() < 12 {
        return Err(CustodialError::Unusable);
    }
    let (nonce, ciphertext) = sealed.split_at(12);
    secrets::open(
        kek,
        kek_id,
        SS_COMMUNITY_ID,
        account_id,
        SecretField::AppSecret,
        ciphertext,
        nonce,
    )
    .map_err(|_| CustodialError::Unusable)
}

/// The account's signing keys, for the Messages thread adapter (`ThreadPort::post`) and nothing
/// else. The result is never printed (nostr's `Keys` shows only the public key) and must never be
/// returned from a route.
pub async fn load_keys(
    pool: &PgPool,
    kek: &[u8; 32],
    account_id: Uuid,
) -> Result<Keys, CustodialError> {
    let row: Option<(Vec<u8>, String)> =
        sqlx::query_as("SELECT sealed_nsec, kek_id FROM ss_portal_keys WHERE account_id = $1")
            .bind(account_id)
            .fetch_optional(pool)
            .await
            .map_err(|e| CustodialError::Database(e.to_string()))?;
    let (sealed, kek_id) = row.ok_or(CustodialError::Missing)?;
    let secret = open_secret(kek, &kek_id, account_id, &sealed)?;
    Keys::parse(secret.as_str()).map_err(|_| CustodialError::Unusable)
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEK: [u8; 32] = [0x21; 32];

    #[test]
    fn a_sealed_key_is_not_the_plain_key_and_opens_for_its_account_only() {
        let account = Uuid::new_v4();
        let key = generate(&KEK, account).unwrap();
        assert_eq!(key.public_key.len(), 64);
        let secret = open_secret(&KEK, &key.kek_id, account, &key.sealed_nsec).unwrap();
        assert_eq!(secret.len(), 64, "the secret is 32 bytes of hex");
        // The stored bytes hold neither the secret nor its bytes.
        let stored_hex = hex::encode(&key.sealed_nsec);
        assert!(!stored_hex.contains(secret.as_str()));
        assert!(!key
            .sealed_nsec
            .windows(secret.len())
            .any(|w| w == secret.as_bytes()));
        // The public key matches the secret.
        let keys = Keys::parse(secret.as_str()).unwrap();
        assert_eq!(keys.public_key().to_hex(), key.public_key);
        // Another account, another KEK and a flipped bit all fail.
        assert!(open_secret(&KEK, &key.kek_id, Uuid::new_v4(), &key.sealed_nsec).is_err());
        assert!(open_secret(&[0x22; 32], &key.kek_id, account, &key.sealed_nsec).is_err());
        let mut tampered = key.sealed_nsec.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(open_secret(&KEK, &key.kek_id, account, &tampered).is_err());
    }

    #[test]
    fn every_key_is_new_and_the_debug_print_hides_the_seal() {
        let account = Uuid::new_v4();
        let a = generate(&KEK, account).unwrap();
        let b = generate(&KEK, account).unwrap();
        assert_ne!(a.public_key, b.public_key);
        assert_ne!(a.sealed_nsec, b.sealed_nsec);
        let printed = format!("{a:?}{a:#?}");
        assert!(printed.contains("[redacted]"));
        assert!(!printed.contains(&hex::encode(&a.sealed_nsec)));
    }
}
