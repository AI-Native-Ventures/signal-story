//! Proofs for the previews and money work channels (P3-T19): idempotent ensure, the allowlist
//! (owners and entrepreneurs are never members), one root post per preview with replies under it,
//! and the roles board for who sees which channel.
//!
//! The Colony side is a fake held in memory (the real Colony adapter is compiled but not run here:
//! it needs the whole relay). The Postgres tests are `#[ignore = "requires Postgres"]`; locally set
//! `BUZZ_TEST_DATABASE_URL` and pass `--run-ignored all`.

use buzz_core::ss::jobs::AgentSlug;
use buzz_core::ss::roles::Role;
use uuid::Uuid;

use super::channels::fakes::{FakeColony, FakeDirectory};
use super::channels::{
    add_member, ensure, ensure_all, post_under_root, ChannelError, Identity, WorkChannel,
    WorkChannelHost,
};

fn key(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}

/// A directory with the two agents of each channel's staff, three admins (one of each role), an
/// owner and an entrepreneur.
struct People {
    directory: FakeDirectory,
    designer: String,
    support: String,
    bookkeeper: String,
    everything: String,
    run_the_day: String,
    see_money: String,
    owner: String,
    entrepreneur: String,
}

fn people() -> People {
    let p = People {
        directory: FakeDirectory::default(),
        designer: key(1),
        support: key(2),
        bookkeeper: key(3),
        everything: key(4),
        run_the_day: key(5),
        see_money: key(6),
        owner: key(7),
        entrepreneur: key(8),
    };
    p.directory
        .set(&p.designer, Identity::Agent(AgentSlug::Designer));
    p.directory
        .set(&p.support, Identity::Agent(AgentSlug::Support));
    p.directory
        .set(&p.bookkeeper, Identity::Agent(AgentSlug::Bookkeeper));
    p.directory
        .set(&p.everything, Identity::Admin(Role::Everything));
    p.directory
        .set(&p.run_the_day, Identity::Admin(Role::RunTheDay));
    p.directory
        .set(&p.see_money, Identity::Admin(Role::SeeMoney));
    // The owner and the entrepreneur are people the directory knows nothing about as staff.
    p.directory.set(&p.owner, Identity::Other);
    p.directory.set(&p.entrepreneur, Identity::Other);
    p
}

#[tokio::test]
async fn ensure_twice_one_channel() {
    let colony = FakeColony::default();
    let p = people();
    let first = ensure_all(&colony, &p.directory).await.unwrap();
    assert_eq!(colony.channel_count(), 2);
    assert_eq!(colony.creates(), 2);
    assert!(first.iter().all(|e| e.created));

    let before: Vec<Vec<String>> = WorkChannel::ALL
        .iter()
        .map(|c| colony.members_of(c.id()))
        .collect();
    let second = ensure_all(&colony, &p.directory).await.unwrap();
    assert_eq!(
        colony.channel_count(),
        2,
        "a second ensure makes no channel"
    );
    assert_eq!(colony.creates(), 2);
    for e in &second {
        assert!(
            !e.created && e.added.is_empty() && e.removed.is_empty(),
            "{e:?}"
        );
    }
    let after: Vec<Vec<String>> = WorkChannel::ALL
        .iter()
        .map(|c| colony.members_of(c.id()))
        .collect();
    assert_eq!(before, after);
    // Same ids on every run: the channels are found by id, not by name.
    assert_eq!(first[0].id, WorkChannel::Previews.id());
    assert_eq!(first[1].id, WorkChannel::Money.id());
}

#[tokio::test]
async fn ensure_gives_each_channel_its_agents_and_admins() {
    let colony = FakeColony::default();
    let p = people();
    ensure_all(&colony, &p.directory).await.unwrap();
    let mut previews = colony.members_of(WorkChannel::Previews.id());
    previews.sort();
    let mut want_previews = vec![
        p.designer.clone(),
        p.support.clone(),
        p.everything.clone(),
        p.run_the_day.clone(),
    ];
    want_previews.sort();
    assert_eq!(previews, want_previews);
    let mut money = colony.members_of(WorkChannel::Money.id());
    money.sort();
    let mut want_money = vec![
        p.bookkeeper.clone(),
        p.everything.clone(),
        p.see_money.clone(),
    ];
    want_money.sort();
    assert_eq!(money, want_money);
}

#[tokio::test]
async fn owner_and_entrepreneur_never_members() {
    let colony = FakeColony::default();
    let p = people();
    ensure_all(&colony, &p.directory).await.unwrap();
    for channel in WorkChannel::ALL {
        let members = colony.members_of(channel.id());
        assert!(!members.contains(&p.owner), "{channel:?} holds the owner");
        assert!(
            !members.contains(&p.entrepreneur),
            "{channel:?} holds an entrepreneur"
        );
        // Adding one is refused, with the code, and changes nothing.
        for who in [&p.owner, &p.entrepreneur, &key(99)] {
            let refused = add_member(&colony, &p.directory, channel, who)
                .await
                .unwrap_err();
            assert!(
                matches!(refused, ChannelError::NotAWorkMember),
                "{refused:?}"
            );
            assert_eq!(refused.code(), "not_a_work_member");
        }
        assert_eq!(colony.members_of(channel.id()), members);
    }
    // A key put there by hand in Colony is taken out at the next ensure.
    colony.force_member(WorkChannel::Previews.id(), &p.owner);
    let done = ensure(&colony, &p.directory, WorkChannel::Previews)
        .await
        .unwrap();
    assert_eq!(done.removed, vec![p.owner.clone()]);
    assert!(!colony
        .members_of(WorkChannel::Previews.id())
        .contains(&p.owner));
}

#[tokio::test]
async fn money_channel_only_for_see_revenue() {
    let colony = FakeColony::default();
    let p = people();
    ensure_all(&colony, &p.directory).await.unwrap();
    let previews = colony.members_of(WorkChannel::Previews.id());
    let money = colony.members_of(WorkChannel::Money.id());
    // A run_the_day admin is in previews and not in money: they cannot read money events.
    assert!(previews.contains(&p.run_the_day) && !money.contains(&p.run_the_day));
    // A see_money admin is in money and not in previews.
    assert!(money.contains(&p.see_money) && !previews.contains(&p.see_money));
    // Everything is in both.
    assert!(previews.contains(&p.everything) && money.contains(&p.everything));
    // And the refusal is the same when asked by hand.
    let refused = add_member(&colony, &p.directory, WorkChannel::Money, &p.run_the_day)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "not_a_work_member");
    let refused = add_member(&colony, &p.directory, WorkChannel::Previews, &p.see_money)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "not_a_work_member");
    // The agents stay on their own side.
    assert!(!money.contains(&p.designer) && !money.contains(&p.support));
    assert!(!previews.contains(&p.bookkeeper));
}

#[tokio::test]
async fn a_demoted_admin_leaves_the_channel_at_the_next_ensure() {
    let colony = FakeColony::default();
    let p = people();
    ensure_all(&colony, &p.directory).await.unwrap();
    // The Run the day admin becomes See money.
    p.directory
        .set(&p.run_the_day, Identity::Admin(Role::SeeMoney));
    let again = ensure_all(&colony, &p.directory).await.unwrap();
    assert_eq!(again[0].removed, vec![p.run_the_day.clone()]);
    assert_eq!(again[1].added, vec![p.run_the_day.clone()]);
    assert!(!colony
        .members_of(WorkChannel::Previews.id())
        .contains(&p.run_the_day));
    assert!(colony
        .members_of(WorkChannel::Money.id())
        .contains(&p.run_the_day));
}

#[tokio::test]
async fn the_channel_host_is_not_asked_to_add_a_key_the_rule_refuses() {
    // A directory that lists a key as wanted but knows it as Other must not get it added.
    struct Lying(FakeDirectory, String);
    #[async_trait::async_trait]
    impl super::channels::Directory for Lying {
        async fn identity(&self, pubkey: &str) -> Result<Identity, ChannelError> {
            self.0.identity(pubkey).await
        }
        async fn wanted(&self, channel: WorkChannel) -> Result<Vec<String>, ChannelError> {
            let mut keys = self.0.wanted(channel).await?;
            keys.push(self.1.clone());
            Ok(keys)
        }
    }
    let colony = FakeColony::default();
    let p = people();
    let lying = Lying(p.directory.clone(), p.owner.clone());
    let refused = ensure(&colony, &lying, WorkChannel::Previews)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "not_a_work_member");
    assert!(!colony
        .members_of(WorkChannel::Previews.id())
        .contains(&p.owner));
}

#[tokio::test]
async fn channel_ids_belong_to_the_channels() {
    let colony = FakeColony::default();
    let p = people();
    ensure(&colony, &p.directory, WorkChannel::Money)
        .await
        .unwrap();
    assert_eq!(colony.channel_count(), 1);
    assert!(colony.members(WorkChannel::Money.id()).await.unwrap().len() >= 3);
    assert!(colony.members_of(Uuid::new_v4()).is_empty());
}

#[tokio::test]
async fn a_post_by_an_agent_of_the_other_channel_is_refused() {
    // The post paths admit-check the acting agent: the Bookkeeper never posts in Previews and
    // the Designer never posts in Money, root or reply, and nothing reaches Colony.
    let colony = FakeColony::default();
    for (channel, agent) in [
        (WorkChannel::Previews, AgentSlug::Bookkeeper),
        (WorkChannel::Money, AgentSlug::Designer),
        (WorkChannel::Money, AgentSlug::Support),
    ] {
        let refused = post_under_root(&colony, channel, None, agent, "hello")
            .await
            .unwrap_err();
        assert!(
            matches!(refused, ChannelError::NotAWorkMember),
            "{channel:?} by {agent:?}: {refused:?}"
        );
        let refused = post_under_root(&colony, channel, Some("an-existing-root"), agent, "hi")
            .await
            .unwrap_err();
        assert!(matches!(refused, ChannelError::NotAWorkMember));
    }
    assert!(colony.posts().is_empty(), "nothing was posted");
}

mod postgres_tests {
    use std::sync::Arc;

    use buzz_core::ss::jobs::AgentSlug;
    use buzz_core::ss::roles::Role;
    use buzz_db::ss_previews as db;
    use uuid::Uuid;

    use crate::ss::activity::Actor;
    use crate::ss::p3::channels::fakes::{FakeColony, FakePaymentStore};
    use crate::ss::p3::channels::{
        ensure_all_from_state, post_payment, post_preview, DbDirectory, Directory, Identity,
        WorkChannel,
    };
    use crate::ss::p3::fakes::Fakes;
    use crate::ss::p3::previews;
    use crate::ss::test_support::{TestApp, TestDb};

    const LINK: &str = "https://admin.example.test/previews/";

    async fn preview(t: &TestDb, fakes: &Fakes) -> Uuid {
        let business = fakes
            .business
            .add("Zodwa Hair Studio", "Zodwa", "27831234567");
        let ports = fakes.ports();
        let mut tx = t.app.begin().await.unwrap();
        let id = previews::start(&mut tx, &ports, business, &Actor::system())
            .await
            .unwrap();
        tx.commit().await.unwrap();
        id
    }

    async fn note(
        t: &TestDb,
        fakes: &Fakes,
        colony: &FakeColony,
        preview: Uuid,
        agent: AgentSlug,
        text: &str,
    ) -> crate::ss::p3::channels::Posted {
        let ports = fakes.ports();
        let mut tx = t.app.begin().await.unwrap();
        let posted = post_preview(
            &mut tx,
            colony,
            ports.clock.as_ref(),
            preview,
            agent,
            &format!("{LINK}{preview}"),
            text,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
        posted
    }

    async fn stored_root(t: &TestDb, preview: Uuid) -> Option<String> {
        let mut conn = t.app.acquire().await.unwrap();
        db::preview(&mut conn, preview)
            .await
            .unwrap()
            .unwrap()
            .work_event_id
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn root_post_per_preview_idempotent() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let colony = FakeColony::default();
        let id = preview(&t, &fakes).await;
        assert_eq!(stored_root(&t, id).await, None);

        let first = note(
            &t,
            &fakes,
            &colony,
            id,
            AgentSlug::Designer,
            "Built version 1",
        )
        .await;
        assert!(first.is_root);
        assert_eq!(
            stored_root(&t, id).await.as_deref(),
            Some(first.event_id.as_str())
        );

        // The second post for the same preview replies under the same root; the id is unchanged.
        let second = note(
            &t,
            &fakes,
            &colony,
            id,
            AgentSlug::Support,
            "Owner asked about price",
        )
        .await;
        assert!(!second.is_root);
        assert_eq!(second.root_id, first.event_id);
        assert_ne!(second.event_id, first.event_id);
        assert_eq!(
            stored_root(&t, id).await.as_deref(),
            Some(first.event_id.as_str())
        );

        let posts = colony.posts();
        assert_eq!(posts.len(), 2);
        assert_eq!(posts[0].channel, WorkChannel::Previews.id());
        assert_eq!(posts[0].root, None);
        assert!(
            posts[0].content.contains(&format!("{LINK}{id}")),
            "the root links to the admin screen"
        );
        assert_eq!(posts[1].root.as_deref(), Some(first.event_id.as_str()));
        assert_eq!(posts[1].agent, AgentSlug::Support);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn each_preview_has_its_own_root() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let colony = FakeColony::default();
        let a = preview(&t, &fakes).await;
        let b = preview(&t, &fakes).await;
        let ra = note(&t, &fakes, &colony, a, AgentSlug::Designer, "a").await;
        let rb = note(&t, &fakes, &colony, b, AgentSlug::Designer, "b").await;
        assert!(ra.is_root && rb.is_root);
        assert_ne!(ra.root_id, rb.root_id);
        assert_eq!(
            stored_root(&t, a).await.as_deref(),
            Some(ra.root_id.as_str())
        );
        assert_eq!(
            stored_root(&t, b).await.as_deref(),
            Some(rb.root_id.as_str())
        );
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn two_notes_at_once_make_one_root() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let colony = FakeColony::default();
        let id = preview(&t, &fakes).await;
        let (a, b) = tokio::join!(
            note(&t, &fakes, &colony, id, AgentSlug::Designer, "one"),
            note(&t, &fakes, &colony, id, AgentSlug::Support, "two"),
        );
        assert_eq!([a.is_root, b.is_root].iter().filter(|r| **r).count(), 1);
        assert_eq!(a.root_id, b.root_id);
        let roots = colony.posts().iter().filter(|p| p.root.is_none()).count();
        assert_eq!(roots, 1, "one root post");
        assert_eq!(
            stored_root(&t, id).await.as_deref(),
            Some(a.root_id.as_str())
        );
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn a_note_by_the_wrong_agent_posts_nothing_and_stores_no_root() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let colony = FakeColony::default();
        let id = preview(&t, &fakes).await;
        let ports = fakes.ports();
        let mut tx = t.app.begin().await.unwrap();
        let refused = post_preview(
            &mut tx,
            &colony,
            ports.clock.as_ref(),
            id,
            AgentSlug::Bookkeeper,
            LINK,
            "not my channel",
        )
        .await
        .unwrap_err();
        assert_eq!(refused.code(), "not_a_work_member");
        tx.rollback().await.unwrap();
        assert!(colony.posts().is_empty());
        assert_eq!(stored_root(&t, id).await, None);
    }

    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn a_preview_that_is_not_there_is_not_found() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let colony = FakeColony::default();
        let ports = fakes.ports();
        let mut tx = t.app.begin().await.unwrap();
        let refused = post_preview(
            &mut tx,
            &colony,
            ports.clock.as_ref(),
            Uuid::new_v4(),
            AgentSlug::Designer,
            LINK,
            "x",
        )
        .await
        .unwrap_err();
        assert_eq!(refused.code(), "not_found");
        assert!(colony.posts().is_empty());
    }

    /// The directory over the real admin tables: only live devices of active admins with the
    /// right role, the agents and the relay.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn the_database_directory_reads_roles_and_ignores_removed_admins_and_revoked_devices() {
        let app = TestApp::new().await;
        let run_the_day = app.admin(Role::RunTheDay).await;
        let see_money = app.admin(Role::SeeMoney).await;
        let removed = app.admin(Role::Everything).await;
        sqlx::query("UPDATE ss_admins SET status = 'removed' WHERE id = $1")
            .bind(removed.id)
            .execute(&app.db.owner)
            .await
            .unwrap();
        let revoked = app.admin(Role::RunTheDay).await;
        sqlx::query("UPDATE ss_admin_devices SET revoked_at = now() WHERE pubkey = $1")
            .bind(&revoked.device)
            .execute(&app.db.owner)
            .await
            .unwrap();
        let ada = &app.owner_admin;
        let designer = "d1".repeat(32);
        let bookkeeper = "b0".repeat(32);
        let relay = "ee".repeat(32);
        let dir = DbDirectory::new(
            app.db.app.clone(),
            vec![
                (AgentSlug::Designer, designer.clone()),
                (AgentSlug::Bookkeeper, bookkeeper.clone()),
            ],
            relay.clone(),
        );
        let _ = Arc::new(&dir);

        assert_eq!(dir.identity(&relay).await.unwrap(), Identity::Relay);
        assert_eq!(
            dir.identity(&designer).await.unwrap(),
            Identity::Agent(AgentSlug::Designer)
        );
        assert_eq!(
            dir.identity(&run_the_day.device).await.unwrap(),
            Identity::Admin(Role::RunTheDay)
        );
        for gone in [&removed.device, &revoked.device, &"aa".repeat(32)] {
            assert_eq!(dir.identity(gone).await.unwrap(), Identity::Other, "{gone}");
        }
        // The batch answer matches the one-by-one answers, in order.
        assert_eq!(
            dir.identities(&[
                relay.clone(),
                designer.clone(),
                run_the_day.device.clone(),
                "aa".repeat(32),
            ])
            .await
            .unwrap(),
            vec![
                Identity::Relay,
                Identity::Agent(AgentSlug::Designer),
                Identity::Admin(Role::RunTheDay),
                Identity::Other,
            ]
        );

        let mut previews = dir.wanted(WorkChannel::Previews).await.unwrap();
        previews.sort();
        let mut want = vec![
            designer.clone(),
            run_the_day.device.clone(),
            ada.device.clone(),
        ];
        want.sort();
        assert_eq!(previews, want);
        let mut money = dir.wanted(WorkChannel::Money).await.unwrap();
        money.sort();
        let mut want = vec![
            bookkeeper.clone(),
            see_money.device.clone(),
            ada.device.clone(),
        ];
        want.sort();
        assert_eq!(money, want);
    }

    /// The payment root post over its store seam (the real `ss_payments` store lands with
    /// P3-T22): one root in Money with the admin link, replies under it, the stored root id
    /// never changes, and only the Bookkeeper may post.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn root_post_per_payment_uses_the_store_seam() {
        let t = TestDb::new().await;
        let fakes = Fakes::new();
        let colony = FakeColony::default();
        let store = FakePaymentStore::default();
        let payment = Uuid::new_v4();
        store.add(payment);
        let ports = fakes.ports();
        let mut conn = t.app.acquire().await.unwrap();
        let link = format!("{LINK}{payment}");

        let first = post_payment(
            &mut conn,
            &colony,
            ports.clock.as_ref(),
            &store,
            payment,
            AgentSlug::Bookkeeper,
            &link,
            "Paid R367",
        )
        .await
        .unwrap();
        assert!(first.is_root);
        assert_eq!(
            store.root(payment).as_deref(),
            Some(first.event_id.as_str())
        );

        let second = post_payment(
            &mut conn,
            &colony,
            ports.clock.as_ref(),
            &store,
            payment,
            AgentSlug::Bookkeeper,
            &link,
            "Invoice issued",
        )
        .await
        .unwrap();
        assert!(!second.is_root);
        assert_eq!(second.root_id, first.event_id);
        assert_eq!(
            store.root(payment).as_deref(),
            Some(first.event_id.as_str()),
            "the stored root id is unchanged"
        );

        let posts = colony.posts();
        assert_eq!(posts.len(), 2);
        assert_eq!(posts[0].channel, WorkChannel::Money.id());
        assert!(
            posts[0].content.contains(&format!("Payment {payment}")),
            "the root names the payment: {}",
            posts[0].content
        );
        assert!(
            posts[0].content.contains(&link),
            "the root links to the admin screen"
        );
        assert_eq!(posts[1].root.as_deref(), Some(first.event_id.as_str()));

        // The Designer never posts in Money.
        let refused = post_payment(
            &mut conn,
            &colony,
            ports.clock.as_ref(),
            &store,
            payment,
            AgentSlug::Designer,
            &link,
            "wrong channel",
        )
        .await
        .unwrap_err();
        assert_eq!(refused.code(), "not_a_work_member");
        assert_eq!(colony.posts().len(), 2, "nothing more was posted");

        // A payment the store does not know is not found.
        let refused = post_payment(
            &mut conn,
            &colony,
            ports.clock.as_ref(),
            &store,
            Uuid::new_v4(),
            AgentSlug::Bookkeeper,
            &link,
            "ghost",
        )
        .await
        .unwrap_err();
        assert_eq!(refused.code(), "not_found");
    }

    /// The production startup path: both channels are made in the real channel tables with
    /// the relay as a member, and a second run changes nothing.
    #[tokio::test]
    #[ignore = "requires Postgres"]
    async fn ensure_all_from_state_makes_both_channels() {
        let t = TestDb::new().await;
        let state = crate::state::tests::test_state_with_database_pool(t.app.clone()).await;
        let ensured = ensure_all_from_state(&state).await.unwrap();
        assert_eq!(ensured.len(), 2);
        assert!(ensured.iter().all(|e| e.created), "{ensured:?}");

        let tenant = buzz_core::TenantContext::resolved(
            buzz_core::tenant::CommunityId::from_uuid(buzz_core::tenant::SS_COMMUNITY_ID),
            "localhost".to_owned(),
        );
        let relay_hex = hex::encode(state.relay_keypair.public_key().to_bytes());
        for channel in WorkChannel::ALL {
            let members = state
                .db
                .get_members(tenant.community(), channel.id())
                .await
                .unwrap();
            assert!(
                members.iter().any(|m| hex::encode(&m.pubkey) == relay_hex),
                "the relay is a member of {channel:?}"
            );
        }

        let again = ensure_all_from_state(&state).await.unwrap();
        assert!(
            again
                .iter()
                .all(|e| !e.created && e.added.is_empty() && e.removed.is_empty()),
            "a second startup changes nothing: {again:?}"
        );
    }
}
