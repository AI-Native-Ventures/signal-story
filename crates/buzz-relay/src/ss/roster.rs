//! Ruling R91: in the Signal Story community the `relay_members` roster is written only by Signal
//! Story code.
//!
//! The roster decides who may use the relay at all (see `check_relay_membership`). Colony shipped
//! several ways to write it: relay-admin commands (kinds 9030 to 9032), invite codes anyone can
//! claim, the operator transfer and provisioning routes, and an owner bootstrap from
//! `RELAY_OWNER_PUBKEY`. In a closed relay whose members are admin devices and registered agent
//! keys, each of those would let someone outside Signal Story's own tables add a member or raise
//! a role. They are refused here, for the Signal Story community id, with one code
//! (`roster_closed`) in the `{error, message}` body every `/api/ss` route uses (ruling R69), or the
//! Nostr `OK false` equivalent.
//!
//! What stays: a key removing its own row when it leaves (NIP-43 leave), and the deployer's own
//! tooling with database access (`buzz-admin`).

use axum::http::StatusCode;
use axum::response::Json;
use buzz_core::tenant::{CommunityId, SS_COMMUNITY_ID};
use serde_json::{json, Value};
use uuid::Uuid;

/// The error code every refusal carries.
pub(crate) const CODE: &str = "roster_closed";

/// What a refused caller is told.
pub(crate) const MESSAGE: &str = "The member list of this relay is managed by Signal Story.";

/// Whether `community` is the Signal Story community, whose roster is closed to Colony writers.
pub(crate) fn is_closed(community: CommunityId) -> bool {
    is_closed_id(community.as_uuid())
}

/// [`is_closed`] for a bare community id (the operator routes carry one in a request body).
pub(crate) fn is_closed_id(community: &Uuid) -> bool {
    *community == SS_COMMUNITY_ID
}

/// The HTTP refusal: 403 and `{"error": "roster_closed", "message": ...}`.
pub(crate) fn refusal() -> (StatusCode, Json<Value>) {
    (
        StatusCode::FORBIDDEN,
        Json(json!({ "error": CODE, "message": MESSAGE })),
    )
}

/// The Nostr `OK false` text, and the error string the provisioning code returns: the code first,
/// then the words, the way every relay refusal prefix reads.
pub(crate) fn nostr_refusal() -> String {
    format!("{CODE}: {MESSAGE}")
}

/// What startup decides from what it was given: whether `RELAY_OWNER_PUBKEY` is set and whether
/// the Signal Story community already has an owner or admin row.
pub(crate) fn startup_verdict(owner_env_set: bool, has_staff_row: bool) -> Result<(), String> {
    if owner_env_set {
        return Err(
            "RELAY_OWNER_PUBKEY is set, but Signal Story has no roster owner: its member list is \
             written only by Signal Story code (ruling R91). Unset RELAY_OWNER_PUBKEY."
                .to_owned(),
        );
    }
    if has_staff_row {
        return Err(
            "the Signal Story community has an owner or admin row in relay_members, which would \
             let that key add members and mint invites (ruling R91). Remove the row as the \
             deployer (buzz-admin or SQL as the table owner) and start again."
                .to_owned(),
        );
    }
    Ok(())
}

/// Startup check, fail closed: refuse to start when `RELAY_OWNER_PUBKEY` is set or the Signal
/// Story community has any owner or admin roster row. Startup does not bootstrap an owner or
/// backfill the roster for this community either (see `main.rs`). A database that cannot be read
/// is also a refusal: the answer is not known.
pub async fn check_startup(
    db: &buzz_db::Db,
    relay_owner_pubkey: Option<&str>,
) -> Result<(), String> {
    let has_staff_row = db
        .has_admin_or_owner(CommunityId::from_uuid(SS_COMMUNITY_ID))
        .await
        .map_err(|e| format!("could not read the Signal Story roster at startup: {e}"))?;
    startup_verdict(relay_owner_pubkey.is_some(), has_staff_row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_signal_story_community_is_closed() {
        assert!(is_closed(CommunityId::from_uuid(SS_COMMUNITY_ID)));
        assert!(!is_closed(CommunityId::from_uuid(Uuid::from_u128(7))));
        assert!(is_closed_id(&SS_COMMUNITY_ID));
    }

    #[test]
    fn the_refusal_is_the_r69_body_with_the_roster_closed_code() {
        let (status, Json(body)) = refusal();
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["error"], "roster_closed");
        assert_eq!(body["message"], MESSAGE);
        assert_eq!(body.as_object().map(|o| o.len()), Some(2));
        assert!(nostr_refusal().starts_with("roster_closed: "));
    }

    mod postgres_tests {
        use super::*;

        /// The real startup check against a real database: an owner variable refuses, an owner or an
        /// admin row refuses, member rows alone do not, and a database that cannot be read refuses.
        #[tokio::test]
        #[ignore = "requires Postgres"]
        async fn startup_refuses_an_owner_variable_or_a_staff_row_in_the_database() {
            let test_db = crate::ss::test_support::TestDb::new().await;
            let db = buzz_db::Db::from_pool(test_db.app.clone());
            let insert = |pubkey: &str, role: &'static str| {
                let pool = test_db.owner.clone();
                let pubkey = pubkey.to_owned();
                async move {
                    sqlx::query(
                    "INSERT INTO relay_members (community_id, pubkey, role) VALUES ($1, $2, $3)",
                )
                .bind(SS_COMMUNITY_ID)
                .bind(pubkey)
                .bind(role)
                .execute(&pool)
                .await
                .expect("insert roster row");
                }
            };

            check_startup(&db, None)
                .await
                .expect("an empty roster starts");
            let owner_var = check_startup(&db, Some(&"a".repeat(64)))
                .await
                .expect_err("RELAY_OWNER_PUBKEY set");
            assert!(owner_var.contains("RELAY_OWNER_PUBKEY"), "{owner_var}");

            insert(&"1".repeat(64), "member").await;
            check_startup(&db, None)
                .await
                .expect("member rows alone start (registered agent keys)");

            insert(&"2".repeat(64), "admin").await;
            let admin = check_startup(&db, None).await.expect_err("an admin row");
            assert!(admin.contains("owner or admin row"), "{admin}");

            sqlx::query("DELETE FROM relay_members WHERE role = 'admin'")
                .execute(&test_db.owner)
                .await
                .expect("remove the admin row");
            insert(&"3".repeat(64), "owner").await;
            let owner_row = check_startup(&db, None).await.expect_err("an owner row");
            assert!(owner_row.contains("owner or admin row"), "{owner_row}");

            test_db.app.close().await;
            let unreadable = check_startup(&db, None).await.expect_err("database down");
            assert!(unreadable.contains("could not read"), "{unreadable}");
        }

        #[test]
        fn startup_refuses_an_owner_variable_or_a_staff_row() {
            assert!(startup_verdict(false, false).is_ok());
            let owner = startup_verdict(true, false).expect_err("owner variable");
            assert!(owner.contains("RELAY_OWNER_PUBKEY"), "{owner}");
            let staff = startup_verdict(false, true).expect_err("staff row");
            assert!(staff.contains("owner or admin row"), "{staff}");
            assert!(startup_verdict(true, true).is_err());
        }
    }
}
