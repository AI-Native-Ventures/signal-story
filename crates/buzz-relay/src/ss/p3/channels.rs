//! The two work channels of Phase 3 (P3-T19): `Previews` and `Money`.
//!
//! These are ordinary Colony channels (private streams) where the agents and the people who run
//! the work talk about one preview or one payment at a time. They are NOT Phase 2's chat threads:
//! Phase 2 keeps one thread per business (owner, Support, admins), which this phase reaches only
//! through the thread port. A work channel never holds the owner or an entrepreneur.
//!
//! * `Previews`: the Designer, Support, and every active admin whose role holds
//!   `CheckPreviewsAnswerChats` (Everything, Run the day).
//! * `Money`: the Bookkeeper, and every active admin whose role holds `SeeRevenue` (Everything,
//!   See money).
//!
//! Membership is an allowlist ([`admit`]): a key joins only when it IS one of those agents, one of
//! those admins, or the relay itself. Every other key (an owner, an entrepreneur, a stranger, a
//! revoked device, an admin of the other role) is refused with `not_a_work_member`. [`ensure`]
//! applies the rule both ways: it adds the keys that belong and removes the ones that no longer
//! do (a demoted admin leaves the channel at the next run).
//!
//! The channel ids are fixed (derived from the channel's name), so [`ensure`] is idempotent even
//! when two relay machines start at the same moment: the second finds the channel there.
//!
//! One root post per preview ([`post_preview`]): the first note creates the root and its event id
//! is stored on `ss_previews.work_event_id`; every later note replies under that root. The root
//! carries a link to the admin screen. Posts are relay-signed (the way the other Colony work
//! posts are) and carry an `["agent", slug]` tag naming the agent that wrote them, because agents
//! hold no Nostr keys of their own yet.
//!
//! The root post per PAYMENT exists behind a seam ([`post_payment`] over [`PaymentRootStore`]):
//! `ss_payments.work_event_id` arrives with the payments task (P3-T22), which supplies the real
//! store. Until then the seam is proved against a fake store in the tests, and no payment row is
//! read or written here.
//!
//! Cost shape: [`ensure`] is one channel create-or-find, one member list, one admin list (a handful
//! of rows: the admins and agents) and one add or remove per difference. [`post_preview`] is one
//! locked preview probe, one Colony post and, the first time only, one update. No scan.

use std::sync::Arc;

use async_trait::async_trait;
use buzz_core::ss::jobs::AgentSlug;
use buzz_core::ss::roles::{Permission, Role};
use buzz_db::ss_previews as db;
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::ports::ClockPort;

/// One of the two work channels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkChannel {
    /// Previews: the Designer and Support, with the admins who check previews and answer chats.
    Previews,
    /// Money: the Bookkeeper, with the admins who see revenue.
    Money,
}

impl WorkChannel {
    /// Both channels.
    pub const ALL: [WorkChannel; 2] = [WorkChannel::Previews, WorkChannel::Money];

    /// The channel's name in Colony.
    pub fn name(self) -> &'static str {
        match self {
            WorkChannel::Previews => "Previews",
            WorkChannel::Money => "Money",
        }
    }

    /// What the channel is for.
    pub fn description(self) -> &'static str {
        match self {
            WorkChannel::Previews => {
                "Work channel: one thread per preview. Agents and admins only."
            }
            WorkChannel::Money => "Work channel: one thread per payment. Agents and admins only.",
        }
    }

    /// The channel's id: the same on every machine and every start (the first 16 bytes of the
    /// sha256 of a fixed text, with the version 8 and variant bits set).
    pub fn id(self) -> Uuid {
        let text = format!("signal-story/work-channel/{}", self.name().to_lowercase());
        let digest = Sha256::digest(text.as_bytes());
        let mut bytes = [0u8; 16];
        bytes.copy_from_slice(&digest[..16]);
        bytes[6] = (bytes[6] & 0x0f) | 0x80;
        bytes[8] = (bytes[8] & 0x3f) | 0x80;
        Uuid::from_bytes(bytes)
    }

    /// Whether this agent belongs in the channel.
    pub fn allows_agent(self, agent: AgentSlug) -> bool {
        match self {
            WorkChannel::Previews => matches!(agent, AgentSlug::Designer | AgentSlug::Support),
            WorkChannel::Money => agent == AgentSlug::Bookkeeper,
        }
    }

    /// The permission an admin must hold to belong in the channel.
    pub fn permission(self) -> Permission {
        match self {
            WorkChannel::Previews => Permission::CheckPreviewsAnswerChats,
            WorkChannel::Money => Permission::SeeRevenue,
        }
    }
}

/// Who a key is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Identity {
    /// An agent's identity.
    Agent(AgentSlug),
    /// A signed-in device of an active admin, with that admin's role.
    Admin(Role),
    /// The relay itself (it signs the posts and created the channel).
    Relay,
    /// Anyone else: an owner, an entrepreneur, a stranger, a revoked or removed admin.
    Other,
}

/// Why a channel call was refused.
#[derive(Debug, thiserror::Error)]
pub enum ChannelError {
    /// The key does not belong in this channel.
    #[error("not_a_work_member")]
    NotAWorkMember,
    /// Colony failed.
    #[error("work channel host: {0}")]
    Host(String),
    /// The database failed.
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    /// There is no such preview.
    #[error("not found")]
    NotFound,
}

impl ChannelError {
    /// The code a caller answers with.
    pub fn code(&self) -> &'static str {
        match self {
            ChannelError::NotAWorkMember => "not_a_work_member",
            ChannelError::Host(_) => "channel_unavailable",
            ChannelError::Db(_) => "internal",
            ChannelError::NotFound => "not_found",
        }
    }
}

/// The allowlist: may `who` be a member of `channel`?
pub fn admit(channel: WorkChannel, who: Identity) -> Result<(), ChannelError> {
    let ok = match who {
        Identity::Relay => true,
        Identity::Agent(agent) => channel.allows_agent(agent),
        Identity::Admin(role) => role.allows(channel.permission()),
        Identity::Other => false,
    };
    if ok {
        Ok(())
    } else {
        Err(ChannelError::NotAWorkMember)
    }
}

/// Where keys come from: who a key is, and which keys belong in a channel.
#[async_trait]
pub trait Directory: Send + Sync {
    /// Who a key (64 hex characters) is.
    async fn identity(&self, pubkey: &str) -> Result<Identity, ChannelError>;
    /// Who each of `pubkeys` is, in the same order. The default asks one by one; the database
    /// directory answers the lot with one probe, so [`ensure`] costs a handful of statements,
    /// not one per key.
    async fn identities(&self, pubkeys: &[String]) -> Result<Vec<Identity>, ChannelError> {
        let mut out = Vec::with_capacity(pubkeys.len());
        for key in pubkeys {
            out.push(self.identity(key).await?);
        }
        Ok(out)
    }
    /// The keys that belong in `channel`: its agents and the devices of its admins.
    async fn wanted(&self, channel: WorkChannel) -> Result<Vec<String>, ChannelError>;
}

/// Colony as the work channels see it. Keys are 64 hex characters, event ids are hex.
#[async_trait]
pub trait WorkChannelHost: Send + Sync {
    /// Create the private channel `id` named `name` when it is not there. Returns true when it
    /// was made now.
    async fn ensure_channel(
        &self,
        id: Uuid,
        name: &str,
        description: &str,
    ) -> Result<bool, ChannelError>;
    /// The active members of a channel.
    async fn members(&self, id: Uuid) -> Result<Vec<String>, ChannelError>;
    /// Add a member.
    async fn add_member(&self, id: Uuid, pubkey: &str) -> Result<(), ChannelError>;
    /// Remove a member.
    async fn remove_member(&self, id: Uuid, pubkey: &str) -> Result<(), ChannelError>;
    /// Post a message, relay-signed, tagged with the agent that wrote it. With `root` it is a
    /// reply under that event. Returns the new event's id.
    async fn post(
        &self,
        id: Uuid,
        root: Option<&str>,
        agent: AgentSlug,
        content: &str,
    ) -> Result<String, ChannelError>;
}

/// What [`ensure`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ensured {
    /// The channel's id.
    pub id: Uuid,
    /// True when the channel was made by this call.
    pub created: bool,
    /// Keys added.
    pub added: Vec<String>,
    /// Keys removed because they no longer belong.
    pub removed: Vec<String>,
}

/// Make sure `channel` exists with exactly the members it should have. Safe to run at every
/// start and from two machines at once: a second run finds the channel and the members and
/// changes nothing.
pub async fn ensure(
    host: &dyn WorkChannelHost,
    directory: &dyn Directory,
    channel: WorkChannel,
) -> Result<Ensured, ChannelError> {
    let id = channel.id();
    let created = host
        .ensure_channel(id, channel.name(), channel.description())
        .await?;
    let wanted = directory.wanted(channel).await?;
    let current = host.members(id).await?;
    // One batch identity answer for each side, not one probe per key.
    let wanted_who = directory.identities(&wanted).await?;
    let current_who = directory.identities(&current).await?;
    let mut added = Vec::new();
    for (key, who) in wanted.iter().zip(&wanted_who) {
        if current.contains(key) {
            continue;
        }
        // The directory is trusted, but the rule is checked again on the way in: a key that is
        // not allowed never gets added, whoever asked for it.
        admit(channel, *who)?;
        host.add_member(id, key).await?;
        added.push(key.clone());
    }
    let mut removed = Vec::new();
    for (key, who) in current.iter().zip(&current_who) {
        if admit(channel, *who).is_err() {
            host.remove_member(id, key).await?;
            removed.push(key.clone());
        }
    }
    Ok(Ensured {
        id,
        created,
        added,
        removed,
    })
}

/// Add one key to a channel, when the allowlist lets it in. Anything else is `not_a_work_member`
/// and nothing is changed.
pub async fn add_member(
    host: &dyn WorkChannelHost,
    directory: &dyn Directory,
    channel: WorkChannel,
    pubkey: &str,
) -> Result<(), ChannelError> {
    admit(channel, directory.identity(pubkey).await?)?;
    host.add_member(channel.id(), pubkey).await
}

/// Both channels, at startup.
pub async fn ensure_all(
    host: &dyn WorkChannelHost,
    directory: &dyn Directory,
) -> Result<Vec<Ensured>, ChannelError> {
    let mut done = Vec::new();
    for channel in WorkChannel::ALL {
        done.push(ensure(host, directory, channel).await?);
    }
    Ok(done)
}

/// Ensure both work channels for a running relay: the Colony host over the relay's own channel
/// store, the directory over its pool. Agents hold no keys of their own yet, so the wanted
/// members are the relay and the admins' live devices; when agent keys land, they join here in
/// one place. The relay startup calls this once (see `main.rs`); a failure is logged there and
/// retried at the next restart, never fatal to serving.
pub async fn ensure_all_from_state(
    state: &Arc<crate::state::AppState>,
) -> Result<Vec<Ensured>, ChannelError> {
    let host_name = state
        .config
        .ss
        .public_origin
        .as_deref()
        .or(state.config.ss.portal_host.as_deref())
        .unwrap_or("localhost")
        .to_owned();
    let tenant = buzz_core::TenantContext::resolved(
        buzz_core::tenant::CommunityId::from_uuid(buzz_core::tenant::SS_COMMUNITY_ID),
        host_name,
    );
    let host = ColonyWorkChannels::new(Arc::clone(state), tenant);
    let relay = hex::encode(state.relay_keypair.public_key().to_bytes());
    let directory = DbDirectory::new(state.db.ss_writer_pool().clone(), Vec::new(), relay);
    ensure_all(&host, &directory).await
}

/// What a post did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Posted {
    /// The new event.
    pub event_id: String,
    /// The root of the item's thread (the same for every post about the item).
    pub root_id: String,
    /// True when this post made the root.
    pub is_root: bool,
}

/// Post `content` about one work item: a reply under `existing_root`, or the root itself when the
/// item has none yet. The caller stores the root id the first time (`is_root`).
///
/// The acting agent is admit-checked against the channel first: an agent of the other channel
/// (the Bookkeeper in Previews, the Designer in Money) posts nothing.
pub async fn post_under_root(
    host: &dyn WorkChannelHost,
    channel: WorkChannel,
    existing_root: Option<&str>,
    agent: AgentSlug,
    content: &str,
) -> Result<Posted, ChannelError> {
    admit(channel, Identity::Agent(agent))?;
    match existing_root {
        Some(root) => {
            let event_id = host.post(channel.id(), Some(root), agent, content).await?;
            Ok(Posted {
                event_id,
                root_id: root.to_owned(),
                is_root: false,
            })
        }
        None => {
            let event_id = host.post(channel.id(), None, agent, content).await?;
            Ok(Posted {
                root_id: event_id.clone(),
                event_id,
                is_root: true,
            })
        }
    }
}

/// The text of a preview's root post: what it is, and the link to its admin screen.
pub fn preview_root_text(preview_id: Uuid, admin_link: &str, text: &str) -> String {
    format!("Preview {preview_id}\n{admin_link}\n{text}")
}

/// Post a note about a preview. The first note makes the root (with the admin link) and stores its
/// event id on the preview; every later note replies under that root and leaves it alone. The
/// preview row is locked for the call, so two notes at once make one root.
///
/// The caller commits `conn`'s transaction. Should that commit fail after the root was posted,
/// the next call posts a second root (Colony has no way to take the first back); the stored id is
/// always the one the preview's later notes reply under.
pub async fn post_preview(
    conn: &mut PgConnection,
    host: &dyn WorkChannelHost,
    clock: &dyn ClockPort,
    preview_id: Uuid,
    agent: AgentSlug,
    admin_link: &str,
    text: &str,
) -> Result<Posted, ChannelError> {
    let preview = db::preview_for_update(conn, preview_id)
        .await?
        .ok_or(ChannelError::NotFound)?;
    let content = if preview.work_event_id.is_none() {
        preview_root_text(preview_id, admin_link, text)
    } else {
        text.to_owned()
    };
    let posted = post_under_root(
        host,
        WorkChannel::Previews,
        preview.work_event_id.as_deref(),
        agent,
        &content,
    )
    .await?;
    if posted.is_root {
        db::set_work_event(
            conn,
            preview_id,
            &posted.root_id,
            clock.now_for(preview.business_id),
        )
        .await?;
    }
    Ok(posted)
}

/// Where a payment's work root lives, behind a seam until `ss_payments` exists (P3-T22).
///
/// The real store (the payments task) locks the payment row, reads its `work_event_id` and
/// writes it back on the first post, in the caller's transaction like [`post_preview`]'s preview
/// lock. `lock_work_event` answers `Ok(None)` for no such payment and `Ok(Some(root))` where
/// `root` is the stored event id or `None` when the payment has no root yet.
#[async_trait]
pub trait PaymentRootStore: Send + Sync {
    /// Lock the payment's row and read its stored root event id.
    async fn lock_work_event(
        &self,
        conn: &mut PgConnection,
        payment_id: Uuid,
    ) -> Result<Option<Option<String>>, ChannelError>;
    /// Store the root event id `event_id` made at `at`.
    async fn set_work_event(
        &self,
        conn: &mut PgConnection,
        payment_id: Uuid,
        event_id: &str,
        at: DateTime<Utc>,
    ) -> Result<(), ChannelError>;
}

/// The text of a payment's root post: what it is, and the link to its admin screen.
pub fn payment_root_text(payment_id: Uuid, admin_link: &str, text: &str) -> String {
    format!("Payment {payment_id}\n{admin_link}\n{text}")
}

/// Post a note about a payment in the Money channel. The first note makes the root (with the
/// admin link) and stores its event id through `store`; every later note replies under that
/// root and leaves it alone. The acting agent is admit-checked by [`post_under_root`] (only the
/// Bookkeeper posts in Money).
///
/// The caller commits `conn`'s transaction, as with [`post_preview`].
#[allow(clippy::too_many_arguments)] // conn, host, clock, store, payment, agent, link, text
pub async fn post_payment(
    conn: &mut PgConnection,
    host: &dyn WorkChannelHost,
    clock: &dyn ClockPort,
    store: &dyn PaymentRootStore,
    payment_id: Uuid,
    agent: AgentSlug,
    admin_link: &str,
    text: &str,
) -> Result<Posted, ChannelError> {
    let existing = store
        .lock_work_event(conn, payment_id)
        .await?
        .ok_or(ChannelError::NotFound)?;
    let content = if existing.is_none() {
        payment_root_text(payment_id, admin_link, text)
    } else {
        text.to_owned()
    };
    let posted = post_under_root(
        host,
        WorkChannel::Money,
        existing.as_deref(),
        agent,
        &content,
    )
    .await?;
    if posted.is_root {
        store
            .set_work_event(conn, payment_id, &posted.root_id, clock.now_utc())
            .await?;
    }
    Ok(posted)
}

/// Who keys are, from the database: the devices of active admins, plus the agents' keys and the
/// relay's key given at start.
#[derive(Clone)]
pub struct DbDirectory {
    pool: PgPool,
    agents: Vec<(AgentSlug, String)>,
    relay: String,
}

impl std::fmt::Debug for DbDirectory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DbDirectory")
    }
}

impl DbDirectory {
    /// A directory over the `ss_app` pool. `agents` lists the agents' keys known now (an agent
    /// with no key yet is simply not added); `relay` is the relay's own key.
    pub fn new(pool: PgPool, agents: Vec<(AgentSlug, String)>, relay: String) -> Self {
        Self {
            pool,
            agents,
            relay,
        }
    }
}

#[async_trait]
impl Directory for DbDirectory {
    async fn identity(&self, pubkey: &str) -> Result<Identity, ChannelError> {
        if pubkey == self.relay {
            return Ok(Identity::Relay);
        }
        if let Some((agent, _)) = self.agents.iter().find(|(_, key)| key == pubkey) {
            return Ok(Identity::Agent(*agent));
        }
        // One primary-key probe of the device, one of its admin.
        let role: Option<String> = sqlx::query_scalar(
            "SELECT a.role FROM ss_admin_devices d JOIN ss_admins a ON a.id = d.admin_id \
             WHERE d.pubkey = $1 AND d.revoked_at IS NULL AND a.status = 'active'",
        )
        .bind(pubkey)
        .fetch_optional(&self.pool)
        .await?;
        Ok(role
            .as_deref()
            .and_then(Role::parse)
            .map_or(Identity::Other, Identity::Admin))
    }

    async fn identities(&self, pubkeys: &[String]) -> Result<Vec<Identity>, ChannelError> {
        // The relay and the agents are answered from memory; the rest take one indexed probe
        // for the lot (one statement over the device and admin primary keys), not one per key.
        let mut out: Vec<Option<Identity>> = vec![None; pubkeys.len()];
        let mut ask: Vec<String> = Vec::new();
        for (slot, key) in out.iter_mut().zip(pubkeys) {
            if key == &self.relay {
                *slot = Some(Identity::Relay);
            } else if let Some((agent, _)) = self.agents.iter().find(|(_, k)| k == key) {
                *slot = Some(Identity::Agent(*agent));
            } else {
                ask.push(key.clone());
            }
        }
        if !ask.is_empty() {
            let rows: Vec<(String, String)> = sqlx::query_as(
                "SELECT d.pubkey, a.role FROM ss_admin_devices d \
                 JOIN ss_admins a ON a.id = d.admin_id \
                 WHERE d.pubkey = ANY($1) AND d.revoked_at IS NULL AND a.status = 'active'",
            )
            .bind(&ask)
            .fetch_all(&self.pool)
            .await?;
            let roles: std::collections::BTreeMap<&str, &str> = rows
                .iter()
                .map(|(key, role)| (key.as_str(), role.as_str()))
                .collect();
            for (slot, key) in out.iter_mut().zip(pubkeys) {
                if slot.is_none() {
                    *slot = Some(
                        roles
                            .get(key.as_str())
                            .and_then(|role| Role::parse(role))
                            .map_or(Identity::Other, Identity::Admin),
                    );
                }
            }
        }
        Ok(out
            .into_iter()
            .map(|who| who.unwrap_or(Identity::Other))
            .collect())
    }

    async fn wanted(&self, channel: WorkChannel) -> Result<Vec<String>, ChannelError> {
        let mut keys: Vec<String> = self
            .agents
            .iter()
            .filter(|(agent, _)| channel.allows_agent(*agent))
            .map(|(_, key)| key.clone())
            .collect();
        let roles: Vec<String> = Role::ALL
            .into_iter()
            .filter(|role| role.allows(channel.permission()))
            .map(|role| role.as_str().to_owned())
            .collect();
        // The live devices of the active admins with those roles: a handful of rows (the admins).
        let admins: Vec<String> = sqlx::query_scalar(
            "SELECT d.pubkey FROM ss_admins a JOIN ss_admin_devices d ON d.admin_id = a.id \
             WHERE a.status = 'active' AND a.role = ANY($1) AND d.revoked_at IS NULL \
             ORDER BY d.pubkey",
        )
        .bind(&roles)
        .fetch_all(&self.pool)
        .await?;
        keys.extend(admins);
        keys.sort();
        keys.dedup();
        Ok(keys)
    }
}

/// Colony itself: the relay's own channel store and relay-signed posts.
#[derive(Clone)]
pub struct ColonyWorkChannels {
    state: Arc<crate::state::AppState>,
    tenant: buzz_core::TenantContext,
}

impl std::fmt::Debug for ColonyWorkChannels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ColonyWorkChannels")
    }
}

impl ColonyWorkChannels {
    /// The work channels of one community (Signal Story is a single community).
    pub fn new(state: Arc<crate::state::AppState>, tenant: buzz_core::TenantContext) -> Self {
        Self { state, tenant }
    }

    fn relay_key(&self) -> Vec<u8> {
        self.state.relay_keypair.public_key().to_bytes().to_vec()
    }

    fn decode(pubkey: &str) -> Result<Vec<u8>, ChannelError> {
        hex::decode(pubkey)
            .ok()
            .filter(|bytes| bytes.len() == 32)
            .ok_or_else(|| ChannelError::Host("a key must be 64 hex characters".to_owned()))
    }
}

fn host_err(error: impl std::fmt::Display) -> ChannelError {
    ChannelError::Host(error.to_string())
}

#[async_trait]
impl WorkChannelHost for ColonyWorkChannels {
    async fn ensure_channel(
        &self,
        id: Uuid,
        name: &str,
        description: &str,
    ) -> Result<bool, ChannelError> {
        use buzz_db::channel::{ChannelType, ChannelVisibility};
        let (_, created) = self
            .state
            .db
            .create_channel_with_id(
                self.tenant.community(),
                id,
                name,
                ChannelType::Stream,
                ChannelVisibility::Private,
                Some(description),
                &self.relay_key(),
                None,
            )
            .await
            .map_err(host_err)?;
        if created {
            if let Err(error) = crate::handlers::side_effects::emit_group_discovery_events(
                &self.tenant,
                &self.state,
                id,
            )
            .await
            {
                tracing::warn!(%id, "work channel discovery events failed: {error}");
            }
        }
        Ok(created)
    }

    async fn members(&self, id: Uuid) -> Result<Vec<String>, ChannelError> {
        let members = self
            .state
            .db
            .get_members(self.tenant.community(), id)
            .await
            .map_err(host_err)?;
        Ok(members.iter().map(|m| hex::encode(&m.pubkey)).collect())
    }

    async fn add_member(&self, id: Uuid, pubkey: &str) -> Result<(), ChannelError> {
        let key = Self::decode(pubkey)?;
        self.state
            .db
            .add_member(
                self.tenant.community(),
                id,
                &key,
                buzz_core::channel::MemberRole::Member,
                Some(&self.relay_key()),
            )
            .await
            .map_err(host_err)?;
        self.state.invalidate_membership(&self.tenant, id, &key);
        Ok(())
    }

    async fn remove_member(&self, id: Uuid, pubkey: &str) -> Result<(), ChannelError> {
        let key = Self::decode(pubkey)?;
        self.state
            .db
            .remove_member(self.tenant.community(), id, &key, &self.relay_key())
            .await
            .map_err(host_err)?;
        self.state.invalidate_membership(&self.tenant, id, &key);
        Ok(())
    }

    async fn post(
        &self,
        id: Uuid,
        root: Option<&str>,
        agent: AgentSlug,
        content: &str,
    ) -> Result<String, ChannelError> {
        let now = self.state.clock.now();
        let event = crate::whatsapp::channel::post_message(
            &self.state,
            &self.tenant,
            id,
            root,
            content.to_owned(),
            vec![vec!["agent".to_owned(), agent.as_str().to_owned()]],
            now,
        )
        .await
        .map_err(ChannelError::Host)?;
        Ok(event.id.to_hex())
    }
}

/// An in-memory Colony and directory, for tests.
#[cfg(any(test, feature = "test-fakes"))]
pub mod fakes {
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::{Arc, Mutex};

    use super::*;

    /// One post a [`FakeColony`] received.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct FakePost {
        /// The channel.
        pub channel: Uuid,
        /// The event id given.
        pub event_id: String,
        /// The root it replies under, when it is a reply.
        pub root: Option<String>,
        /// The agent tag.
        pub agent: AgentSlug,
        /// The text.
        pub content: String,
    }

    #[derive(Debug, Default)]
    struct State {
        channels: BTreeMap<Uuid, (String, BTreeSet<String>)>,
        posts: Vec<FakePost>,
        creates: u32,
    }

    /// A Colony in memory. It can be told to add a key behind the rule's back (as a manual Colony
    /// edit would).
    #[derive(Debug, Clone, Default)]
    pub struct FakeColony {
        state: Arc<Mutex<State>>,
    }

    impl FakeColony {
        fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
            f(&mut self
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner))
        }

        /// How many channels exist.
        pub fn channel_count(&self) -> usize {
            self.with(|s| s.channels.len())
        }

        /// How many times a channel was really made.
        pub fn creates(&self) -> u32 {
            self.with(|s| s.creates)
        }

        /// The members of a channel, sorted.
        pub fn members_of(&self, id: Uuid) -> Vec<String> {
            self.with(|s| {
                s.channels
                    .get(&id)
                    .map(|(_, m)| m.iter().cloned().collect())
                    .unwrap_or_default()
            })
        }

        /// Put a key in a channel directly, with no rule (a manual edit in Colony).
        pub fn force_member(&self, id: Uuid, pubkey: &str) {
            self.with(|s| {
                if let Some((_, members)) = s.channels.get_mut(&id) {
                    members.insert(pubkey.to_owned());
                }
            });
        }

        /// Every post, oldest first.
        pub fn posts(&self) -> Vec<FakePost> {
            self.with(|s| s.posts.clone())
        }
    }

    #[async_trait]
    impl WorkChannelHost for FakeColony {
        async fn ensure_channel(
            &self,
            id: Uuid,
            name: &str,
            _description: &str,
        ) -> Result<bool, ChannelError> {
            Ok(self.with(|s| {
                if let std::collections::btree_map::Entry::Vacant(entry) = s.channels.entry(id) {
                    entry.insert((name.to_owned(), BTreeSet::new()));
                    s.creates += 1;
                    true
                } else {
                    false
                }
            }))
        }

        async fn members(&self, id: Uuid) -> Result<Vec<String>, ChannelError> {
            Ok(self.members_of(id))
        }

        async fn add_member(&self, id: Uuid, pubkey: &str) -> Result<(), ChannelError> {
            self.force_member(id, pubkey);
            Ok(())
        }

        async fn remove_member(&self, id: Uuid, pubkey: &str) -> Result<(), ChannelError> {
            self.with(|s| {
                if let Some((_, members)) = s.channels.get_mut(&id) {
                    members.remove(pubkey);
                }
            });
            Ok(())
        }

        async fn post(
            &self,
            id: Uuid,
            root: Option<&str>,
            agent: AgentSlug,
            content: &str,
        ) -> Result<String, ChannelError> {
            Ok(self.with(|s| {
                let event_id = format!("{:064x}", s.posts.len() + 1);
                s.posts.push(FakePost {
                    channel: id,
                    event_id: event_id.clone(),
                    root: root.map(str::to_owned),
                    agent,
                    content: content.to_owned(),
                });
                event_id
            }))
        }
    }

    /// A payment root store in memory, for tests of [`post_payment`](super::post_payment):
    /// payments are added with [`FakePaymentStore::add`]; the connection is ignored.
    #[derive(Debug, Clone, Default)]
    pub struct FakePaymentStore {
        roots: Arc<Mutex<BTreeMap<Uuid, Option<String>>>>,
    }

    impl FakePaymentStore {
        /// A payment with no root yet.
        pub fn add(&self, payment_id: Uuid) {
            self.roots
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(payment_id, None);
        }

        /// The stored root event id of a payment, when it has one.
        pub fn root(&self, payment_id: Uuid) -> Option<String> {
            self.roots
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&payment_id)
                .cloned()
                .flatten()
        }
    }

    #[async_trait]
    impl PaymentRootStore for FakePaymentStore {
        async fn lock_work_event(
            &self,
            _conn: &mut PgConnection,
            payment_id: Uuid,
        ) -> Result<Option<Option<String>>, ChannelError> {
            Ok(self
                .roots
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&payment_id)
                .cloned())
        }

        async fn set_work_event(
            &self,
            _conn: &mut PgConnection,
            payment_id: Uuid,
            event_id: &str,
            _at: DateTime<Utc>,
        ) -> Result<(), ChannelError> {
            self.roots
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(payment_id, Some(event_id.to_owned()));
            Ok(())
        }
    }

    /// A directory in memory: keys with an identity, and the relay's key.
    #[derive(Debug, Clone, Default)]
    pub struct FakeDirectory {
        people: Arc<Mutex<BTreeMap<String, Identity>>>,
    }

    impl FakeDirectory {
        /// Say who a key is.
        pub fn set(&self, pubkey: &str, who: Identity) {
            self.people
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(pubkey.to_owned(), who);
        }
    }

    #[async_trait]
    impl Directory for FakeDirectory {
        async fn identity(&self, pubkey: &str) -> Result<Identity, ChannelError> {
            Ok(self
                .people
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(pubkey)
                .copied()
                .unwrap_or(Identity::Other))
        }

        async fn wanted(&self, channel: WorkChannel) -> Result<Vec<String>, ChannelError> {
            let people = self
                .people
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            Ok(people
                .iter()
                .filter(|(_, who)| matches!(who, Identity::Agent(_) | Identity::Admin(_)))
                .filter(|(_, who)| admit(channel, **who).is_ok())
                .map(|(key, _)| key.clone())
                .collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The startup wiring itself: `main.rs` must call [`ensure_all_from_state`] on the
    /// production path (a source guard, so removing the call fails a test no database needs).
    #[test]
    fn main_ensures_the_work_channels_at_startup() {
        let main_rs = include_str!("../../main.rs");
        assert!(
            main_rs.contains("ensure_all_from_state"),
            "relay startup must ensure the work channels (channels::ensure_all_from_state)"
        );
    }

    #[test]
    fn the_channel_ids_are_fixed_and_different() {
        assert_eq!(WorkChannel::Previews.id(), WorkChannel::Previews.id());
        assert_ne!(WorkChannel::Previews.id(), WorkChannel::Money.id());
        assert_ne!(WorkChannel::Previews.id(), Uuid::nil());
    }

    #[test]
    fn the_allowlist_is_the_roles_board_and_the_agent_lists() {
        use AgentSlug::*;
        // Previews: Designer, Support, admins with CheckPreviewsAnswerChats.
        for (agent, ok) in [
            (Designer, true),
            (Support, true),
            (Bookkeeper, false),
            (Scout, false),
            (Messenger, false),
            (Success, false),
            (Publisher, false),
        ] {
            assert_eq!(
                admit(WorkChannel::Previews, Identity::Agent(agent)).is_ok(),
                ok
            );
        }
        for (role, ok) in [
            (Role::Everything, true),
            (Role::RunTheDay, true),
            (Role::SeeMoney, false),
        ] {
            assert_eq!(
                admit(WorkChannel::Previews, Identity::Admin(role)).is_ok(),
                ok
            );
        }
        // Money: Bookkeeper, admins with SeeRevenue.
        for (agent, ok) in [(Bookkeeper, true), (Designer, false), (Support, false)] {
            assert_eq!(
                admit(WorkChannel::Money, Identity::Agent(agent)).is_ok(),
                ok
            );
        }
        for (role, ok) in [
            (Role::Everything, true),
            (Role::RunTheDay, false),
            (Role::SeeMoney, true),
        ] {
            assert_eq!(admit(WorkChannel::Money, Identity::Admin(role)).is_ok(), ok);
        }
        // Nobody else, ever.
        for channel in WorkChannel::ALL {
            assert!(matches!(
                admit(channel, Identity::Other),
                Err(ChannelError::NotAWorkMember)
            ));
            assert!(admit(channel, Identity::Relay).is_ok());
        }
    }
}
