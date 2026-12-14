//! How long a step's picture is kept: the rule, written once.
//!
//! A step that carries a picture (`proofMediaId`) stores, at write time, when the picture expires:
//! `browser.proof_days` after the step. With `browser.keep_proof` off nothing is kept: the picture
//! expires at once and the next purge removes it (the Mac has already uploaded it, so it must still
//! be deleted, never left behind). A step that handed the tab over keeps no picture at all.

use chrono::{DateTime, Duration, Utc};

/// When a picture written at `now` expires.
pub fn proof_expiry(keep_proof: bool, proof_days: i64, now: DateTime<Utc>) -> DateTime<Utc> {
    if keep_proof {
        now + Duration::days(proof_days.max(0))
    } else {
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(text)
            .expect("an instant")
            .with_timezone(&Utc)
    }

    #[test]
    fn kept_pictures_expire_after_the_days() {
        let now = at("2026-12-10T08:00:00Z");
        assert_eq!(proof_expiry(true, 90, now), at("2027-03-10T08:00:00Z"));
        assert_eq!(proof_expiry(true, 7, now), at("2026-12-17T08:00:00Z"));
    }

    #[test]
    fn nothing_kept_means_expired_now() {
        let now = at("2026-12-10T08:00:00Z");
        assert_eq!(proof_expiry(false, 90, now), now);
    }
}
