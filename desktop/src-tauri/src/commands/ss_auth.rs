//! Signal Story sign-in, native half.
//!
//! The device key is the host's identity key: created on the first launch, kept in the macOS Keychain or the
//! Windows Credential Manager (or the 0600 file fallback the identity store already has) and loaded again at every
//! launch. The renderer never sees it. Two commands live here:
//!
//! * [`ss_sign_auth_token`]: the proof the relay checks when it registers this computer
//!   (`crates/buzz-relay/src/ss/auth_link.rs`): a BIP-340 signature by the device key over
//!   `sha256("signalstory-auth:" + token)`. It signs that one shape and nothing else, so the command is not a general
//!   signing oracle: the prefix cannot be the start of a Nostr event id preimage (those begin with `[0,`), and the
//!   token must be exactly what the relay mints (43 URL-safe characters).
//! * [`ss_device_name`]: the name this computer shows in the admin's device list.

use nostr::secp256k1::Message;
use nostr::Keys;
use sha2::{Digest, Sha256};
use tauri::State;

use crate::app_state::AppState;

/// What the device signs: `sha256` of this prefix plus the token. Must equal `SIGNATURE_PREFIX` in the relay.
const SIGNATURE_PREFIX: &str = "signalstory-auth:";

/// The most characters of a computer name the relay accepts.
const MAX_DEVICE_NAME_CHARS: usize = 100;

/// Whether `token` has the shape of a sign-in token: 43 URL-safe base64 characters.
fn token_shape_ok(token: &str) -> bool {
    token.len() == 43
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The 32 bytes the relay verifies the device signature against.
fn auth_digest(token: &str) -> [u8; 32] {
    Sha256::digest(format!("{SIGNATURE_PREFIX}{token}").as_bytes()).into()
}

/// Sign the sign-in proof for `token` with `keys`. The signature is 128 lower-case hex characters.
fn sign_auth_token_with(keys: &Keys, token: &str) -> Result<String, String> {
    if !token_shape_ok(token) {
        return Err("that is not a sign-in token".to_string());
    }
    let signature = keys.sign_schnorr(&Message::from_digest(auth_digest(token)));
    Ok(signature.to_string())
}

/// Sign the sign-in proof for `token` with this computer's device key.
#[tauri::command]
pub async fn ss_sign_auth_token(
    token: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    // `signing_keys` refuses while the identity is lost or the keyring is locked, so a throwaway key is never used
    // to register a computer.
    let keys = state.signing_keys()?;
    tauri::async_runtime::spawn_blocking(move || sign_auth_token_with(&keys, &token))
        .await
        .map_err(|error| format!("spawn_blocking failed: {error}"))?
}

/// The computer's own name, as people know it: `scutil --name` on macOS (the name in System Settings, which is the
/// one the admin recognises), `hostname` elsewhere on Unix, `COMPUTERNAME` on Windows. No `unsafe`.
fn raw_computer_name() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let from_scutil = std::process::Command::new("scutil")
            .args(["--name"])
            .output()
            .ok()
            .filter(|out| out.status.success())
            .and_then(|out| String::from_utf8(out.stdout).ok())
            .filter(|name| !name.trim().is_empty());
        if from_scutil.is_some() {
            return from_scutil;
        }
    }
    #[cfg(unix)]
    {
        std::process::Command::new("hostname")
            .output()
            .ok()
            .filter(|out| out.status.success())
            .and_then(|out| String::from_utf8(out.stdout).ok())
    }
    #[cfg(not(unix))]
    {
        std::env::var("COMPUTERNAME").ok()
    }
}

/// Make a raw host name fit the relay's rules for a device name: no control characters, 1 to 100 characters, no
/// `.local` tail macOS adds. Falls back to the platform name when nothing usable is left.
fn clean_device_name(raw: Option<&str>) -> String {
    let fallback = if cfg!(target_os = "macos") {
        "Mac"
    } else {
        "Windows computer"
    };
    let Some(raw) = raw else {
        return fallback.to_string();
    };
    let cleaned: String = raw.chars().filter(|c| !c.is_control()).collect();
    let trimmed = cleaned.trim();
    let trimmed = trimmed.strip_suffix(".local").unwrap_or(trimmed).trim();
    if trimmed.is_empty() {
        return fallback.to_string();
    }
    trimmed.chars().take(MAX_DEVICE_NAME_CHARS).collect()
}

/// The name this computer shows in the admin's device list.
#[tauri::command]
pub fn ss_device_name() -> String {
    clean_device_name(raw_computer_name().as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nostr::secp256k1::schnorr::Signature;
    use std::str::FromStr;

    const TOKEN: &str = "Ab3-_Ab3-_Ab3-_Ab3-_Ab3-_Ab3-_Ab3-_Ab3-_Ab3";

    /// Verify the way the relay does (`device_signature_ok` in `buzz-relay`'s `auth_link.rs`).
    fn relay_accepts(token: &str, pubkey: &nostr::PublicKey, signature_hex: &str) -> bool {
        let digest: [u8; 32] =
            Sha256::digest(format!("signalstory-auth:{token}").as_bytes()).into();
        let Ok(xonly) = pubkey.xonly() else {
            return false;
        };
        let Ok(signature) = Signature::from_str(signature_hex) else {
            return false;
        };
        nostr::SECP256K1
            .verify_schnorr(&signature, &Message::from_digest(digest), &xonly)
            .is_ok()
    }

    #[test]
    fn the_token_is_signed_the_way_the_relay_checks_it() {
        assert_eq!(TOKEN.len(), 43);
        let keys = Keys::generate();
        let signature = sign_auth_token_with(&keys, TOKEN).expect("signs");
        assert_eq!(signature.len(), 128);
        assert!(signature.bytes().all(|b| b.is_ascii_hexdigit()));
        assert!(relay_accepts(TOKEN, &keys.public_key(), &signature));
    }

    #[test]
    fn the_signature_binds_the_key_and_the_token() {
        let keys = Keys::generate();
        let other = Keys::generate();
        let signature = sign_auth_token_with(&keys, TOKEN).expect("signs");
        let other_token = TOKEN.replace('A', "B");
        assert!(!relay_accepts(&other_token, &keys.public_key(), &signature));
        assert!(!relay_accepts(TOKEN, &other.public_key(), &signature));
    }

    #[test]
    fn only_a_token_shaped_value_is_signed() {
        let keys = Keys::generate();
        for bad in [
            "",
            "short",
            &"a".repeat(42),
            &"a".repeat(44),
            &format!("{}=", "a".repeat(42)),
            &format!("{} ", "a".repeat(42)),
            // The first bytes of a Nostr event id preimage are never signable here.
            "[0,\"00\",1,1,[],\"\"]",
        ] {
            assert!(sign_auth_token_with(&keys, bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_device_name_fits_the_relays_rules() {
        let fallback = clean_device_name(None);
        assert!(!fallback.is_empty());
        assert_eq!(clean_device_name(Some("Studio-Mac.local")), "Studio-Mac");
        assert_eq!(clean_device_name(Some("  Ada's Mac \n")), "Ada's Mac");
        assert_eq!(clean_device_name(Some("a\u{0}b\u{7}c")), "abc");
        assert_eq!(clean_device_name(Some("   ")), fallback);
        assert_eq!(clean_device_name(Some(".local")), fallback);
        assert_eq!(
            clean_device_name(Some(&"x".repeat(300))).chars().count(),
            100
        );
    }

    #[test]
    fn this_computer_has_a_usable_name() {
        let name = ss_device_name();
        assert!(!name.is_empty());
        assert!(name.chars().count() <= 100);
        assert!(!name.chars().any(char::is_control));
    }
}
