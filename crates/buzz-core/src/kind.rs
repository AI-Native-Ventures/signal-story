//! Buzz V2 kind number registry.
//!
//! This module is the authoritative source for Buzz kind numbers.
//! All constants are `u32` — NIP-01 specifies kind as an unsigned integer,
//! and u32 covers the full range without truncation.

// Standard NIP kinds
/// NIP-01: User profile metadata.
pub const KIND_PROFILE: u32 = 0;
/// NIP-01: Short text note.
pub const KIND_TEXT_NOTE: u32 = 1;
/// NIP-02: Contact list / follow list.
pub const KIND_CONTACT_LIST: u32 = 3;
/// NIP-51: Mute list (replaceable, 10000–19999 range) — pubkeys/events/threads/words a user has muted.
///
/// User-owned global state, keyed by `(pubkey, kind)`. Same ownership/scope shape as kind:3.
pub const KIND_MUTE_LIST: u32 = 10000;
/// NIP-51: Pin list (replaceable) — events the user has pinned to their profile.
///
/// User-owned global state, keyed by `(pubkey, kind)`. The events referenced may live in
/// channels, but the pin list itself is profile-level state.
pub const KIND_PIN_LIST: u32 = 10001;
/// NIP-65: Relay list metadata (replaceable) — read/write relay preferences for the outbox model.
///
/// User-owned global state, keyed by `(pubkey, kind)`. Tags are `["r", url]` or
/// `["r", url, "read"]` / `["r", url, "write"]`.
pub const KIND_NIP65_RELAY_LIST_METADATA: u32 = 10002;
/// NIP-51: Bookmark list (replaceable) — events/articles/hashtags/URLs the user has bookmarked.
///
/// User-owned global state, keyed by `(pubkey, kind)`. References content but is not itself
/// channel-scoped content.
pub const KIND_BOOKMARK_LIST: u32 = 10003;
/// NIP-51: Emoji list (replaceable) — user preferred emojis and pointers to emoji sets.
pub const KIND_EMOJI_LIST: u32 = 10030;
/// NIP-51: Follow set (parameterized replaceable, 30000–39999 range) — named curated lists of pubkeys.
///
/// User-owned, keyed by `(pubkey, kind, d_tag)`. Allows multiple named follow lists on top of
/// the single kind:3 contact list (e.g. "close-friends", "news", "devs").
pub const KIND_FOLLOW_SET: u32 = 30000;
/// NIP-51: Bookmark set (parameterized replaceable) — named curated bookmark collections.
///
/// User-owned, keyed by `(pubkey, kind, d_tag)`.
pub const KIND_BOOKMARK_SET: u32 = 30003;
/// NIP-51 / NIP-30: Emoji set (parameterized replaceable).
///
/// User-owned, keyed by `(pubkey, kind, d_tag)`. Each member publishes their own
/// kind:30030 set (signed as themselves); the workspace emoji "palette" is the
/// client-side union of everyone's sets — a view computed on read, not stored
/// state. Ingest allowlists member-authored kind:30030/10030 (see
/// `required_scope_for_kind`), and the generic NIP-33 replace path keeps only the
/// latest per `(pubkey, d_tag)`.
pub const KIND_EMOJI_SET: u32 = 30030;
/// NIP-01: Channel metadata (replaceable). Not used by Buzz today.
pub const KIND_CHANNEL_METADATA: u32 = 41;
/// NIP-09: Event deletion request.
pub const KIND_DELETION: u32 = 5;
/// NIP-25: Content is emoji char or `+`/`-`.
pub const KIND_REACTION: u32 = 7;
/// NIP-17: Outer envelope for private DMs — hides sender, content, timestamp.
pub const KIND_GIFT_WRAP: u32 = 1059;
/// NIP-94: File metadata attachment.
pub const KIND_FILE_METADATA: u32 = 1063;
/// NIP-23: Long-form content (articles, blog posts, RFCs).
/// Parameterized replaceable (NIP-33, 30000–39999 range) — keyed by `(pubkey, kind, d_tag)`.
/// Stored globally (channel_id = NULL); author-owned, not channel-scoped.
pub const KIND_LONG_FORM: u32 = 30023;
/// NIP-38: User status (general, music, or custom d-tag).
/// Parameterized replaceable (NIP-33, 30000–39999 range) — keyed by `(pubkey, kind, d_tag)`.
/// Stored globally (channel_id = NULL); user-owned personal data, not channel-scoped.
pub const KIND_USER_STATUS: u32 = 30315;
/// NIP-78 / NIP-RS: Per-client read state blob for cross-device read position sync.
/// Parameterized replaceable (NIP-33, 30000–39999 range) — keyed by `(pubkey, kind, d_tag)`.
/// Stored globally (channel_id = NULL); user-owned personal data, not channel-scoped.
/// Content is NIP-44 encrypted to the user's own keypair.
pub const KIND_READ_STATE: u32 = 30078;
/// NIP-42 auth event — never stored (carries bearer tokens).
pub const KIND_AUTH: u32 = 22242;
/// BUD-01: Blossom upload auth (used in upload.rs, not stored).
pub const KIND_BLOSSOM_AUTH: u32 = 24242;
/// Buzz custom one-time identity binding proof (ephemeral, not stored).
pub const KIND_NOSTR_IDENTITY_BINDING: u32 = 24243;
/// NIP-98: HTTP auth event (used in nip98.rs, not stored).
pub const KIND_HTTP_AUTH: u32 = 27235;

// NEW: Buzz command kinds (Pure Nostr plan)
/// Agent metadata + owner reference (replaceable, agent-authored).
pub const KIND_AGENT_PROFILE: u32 = 10100;

/// NIP-AE: Agent Engram (parameterized replaceable, agent-authored).
///
/// Encrypted memory record for AI agents. Addressed by `(pubkey_a, kind, d_tag)`,
/// where `d_tag` is an HMAC over the agent↔owner conversation key. See
/// `docs/nips/NIP-AE.md` and [`crate::engram`].
pub const KIND_AGENT_ENGRAM: u32 = 30174;

/// NIP-ER: Event Reminder (parameterized replaceable, author-only).
///
/// Encrypted, author-only reminder addressed by `(pubkey, kind, d_tag)`. The
/// public `not_before` tag tells supporting relays when the reminder is due;
/// the target, note, and state are NIP-44 encrypted to the author. Reads are
/// author-only (see [`AUTHOR_ONLY_KINDS`]). See `docs/nips/NIP-ER.md`.
pub const KIND_EVENT_REMINDER: u32 = 30300;

/// NIP-PL: encrypted push lease (parameterized replaceable, author-only).
///
/// The source event contains endpoint-bearing NIP-44 ciphertext and is readable
/// only by its authenticated author. Effective delivery state lives in the
/// dedicated push lease tables.
pub const KIND_PUSH_LEASE: u32 = 30350;

/// NIP-PMA: owner-encrypted private managed-agent aggregate.
///
/// Addressed by `(owner pubkey, kind, agent pubkey)`. The signed outer tags
/// expose only the agent coordinate, CAS generation/predecessor, and active/deleted
/// state required for relay enforcement. Content is NIP-44 v2 encrypted from
/// the owner's key to itself and contains the runnable identity/configuration
/// plus exact public projection bindings. See `docs/nips/NIP-PMA.md`.
pub const KIND_PRIVATE_MANAGED_AGENT: u32 = 30179;

/// Kinds whose stored events are readable only by their author.
///
/// The relay must never reveal the existence, count, tags, content, schedule,
/// or search matches of these events to anyone but the authenticated author.
/// Shared across the ingest write path (NIP-ER `not_before` validation) and the
/// read path (REQ/COUNT/subscription author-only filtering).
///
/// Currently a tiny linear set. If this grows past ~4 kinds, convert to a
/// compile-time bitset or sorted array with binary search for hot-path use.
pub const AUTHOR_ONLY_KINDS: &[u32] = &[
    KIND_EVENT_REMINDER,
    KIND_PUSH_LEASE,
    KIND_PRIVATE_MANAGED_AGENT,
];

/// Kinds that require a result-level read gate beyond the filter-layer
/// `#p` check: even a reader who knows an event id MUST match the event's
/// `#p` tag to receive the event. This closes the kindless `{ids:[…]}` read
/// path for events whose existence must not be leaked.
///
/// Used by `filter_can_match_result_gated_kinds` to force the per-event
/// fallback path in COUNT rather than the fast SQL `count_events()`.
pub const RESULT_GATED_KINDS: &[u32] = &[KIND_DM_VISIBILITY, KIND_AGENT_TURN_METRIC];

/// Kinds whose stored events have `#p`-bound read access — readable only by
/// subscribers whose pubkey appears in the event's `#p` tag.
///
/// The relay enforces this at the filter layer (`p_gated_filters_authorized`):
/// a REQ that can match any kind in this set is closed unless the filter's
/// `#p` values exactly equal the authenticated reader's pubkey. For stored
/// (non-ephemeral) kinds in this set, the storage layer additionally writes a
/// NULL `search_tsv` so the event is unsearchable through NIP-50 FTS
/// (`schema/schema.sql` and `migrations/0001_initial_schema.sql` — drift
/// caught by `p_gated_persistent_kinds_have_storage_null_tsvector` in
/// `crates/buzz-search/tests/fts_integration.rs`).
///
/// Ephemeral kinds (20000–29999, e.g. [`KIND_AGENT_OBSERVER_FRAME`]) are
/// included for filter-layer enforcement but are never stored, so the
/// storage-layer search defense does not apply to them.
pub const P_GATED_KINDS: &[u32] = &[
    KIND_AGENT_OBSERVER_FRAME,
    KIND_MEMBER_ADDED_NOTIFICATION,
    KIND_MEMBER_REMOVED_NOTIFICATION,
    KIND_GIFT_WRAP,
    KIND_DM_VISIBILITY,
    // NIP-AM: agent turn metrics are encrypted to the owner and must not be
    // readable by any unauthenticated or non-owner party, including via `ids`
    // filters — see NIP-AM §Relay Behavior.
    KIND_AGENT_TURN_METRIC,
];

/// NIP-AP: Agent Persona (parameterized replaceable, owner-authored).
///
/// Persona definition event published by the workspace owner. Addressed by
/// `(pubkey, kind, d_tag)` where `d_tag` is the plaintext persona slug.
/// Content is a JSON body containing persona fields (system_prompt,
/// display_name, avatar_url, runtime, model, provider, name_pool).
///
/// # Access control: author-only-unless-shared
///
/// Kind 30175 uses **shared-tag-gated** read semantics to protect system
/// prompts and `respond_to_allowlist` pubkeys from being visible to all
/// community members as a side-effect of device sync:
///
/// - Events WITHOUT a `["shared", "true"]` tag are readable only by their
///   author. Foreign REQ/COUNT/fan-out/ids-lookup requests silently omit them.
/// - Events WITH exactly `["shared", "true"]` are readable community-wide,
///   enabling the opt-in agent catalog (`{kinds:[30175]}` all-authors).
///
/// Device sync already queries `authors:[self]`, so this gate never affects
/// self-reads. The `shared` tag is a tag (not a content field) so toggling
/// sharing does not change content bytes or the drift/`source_version` hash
/// (`persona_content_hash`) used by persona sync.
///
/// Ingest rejects malformed `shared` tags (any value other than `"true"`,
/// or more than one `shared` tag) so no ambiguous heads can exist.
pub const KIND_PERSONA: u32 = 30175;

/// Kinds that use the author-only-unless-shared read model.
///
/// Events of these kinds may only be delivered to foreign readers when the
/// event carries exactly `["shared", "true"]`. Every relay read chokepoint
/// consults this set: REQ historical delivery, live fan-out, COUNT fallback,
/// the `ids`-lookup result gate, both HTTP surfaces, and the pre-`LIMIT` SQL
/// visibility pushdown in `buzz-db`.
///
/// Membership is a privacy decision, not a convenience: adding a kind here
/// makes its events invisible to foreign readers until their author opts in,
/// and the opt-in must be a `shared` TAG (not a content field) so that
/// toggling it leaves content bytes — and any content hash derived from them —
/// unchanged.
///
/// `KIND_TEAM` (30176) is deliberately NOT a member. Its writers never emit
/// `shared`, so catalog opt-in semantics do not describe it; it needs
/// owner-private read semantics instead, which is a separate change.
pub const SHARED_GATED_KINDS: &[u32] = &[KIND_PERSONA, KIND_TEAM_CATALOG];

/// Returns `true` if `kind` uses the author-only-unless-shared read model
/// (see [`SHARED_GATED_KINDS`]).
pub fn is_shared_gated_kind(kind: u32) -> bool {
    SHARED_GATED_KINDS.contains(&kind)
}

/// Returns `true` if the event is a shared-gated kind AND the requester is NOT
/// the author AND the event does NOT carry `["shared", "true"]`. All three
/// conditions must hold to withhold the event.
///
/// This is the per-event gate used by REQ historical delivery, live fan-out,
/// and COUNT fallback paths. It is intentionally independent of
/// `is_author_only_event` — shared-gated events with `["shared", "true"]` MUST
/// reach foreign readers; stripping them at the author-only layer would break
/// the catalog query.
pub fn is_unshared_gated_event(event: &nostr::Event, requester_pubkey_bytes: &[u8]) -> bool {
    let kind = event.kind.as_u16() as u32;
    if !is_shared_gated_kind(kind) {
        return false;
    }
    // Author reads are always allowed.
    if event.pubkey.to_bytes() == requester_pubkey_bytes {
        return false;
    }
    // Foreign reader: allowed only if the event is explicitly shared.
    !event_is_shared(event)
}

/// Returns `true` if the event carries exactly one `["shared", "true"]` tag.
///
/// Kind-agnostic: this is purely the tag-shape predicate. The kind check lives
/// in [`is_shared_gated_kind`], so callers that need "is this event shared"
/// for a kind they already know (e.g. a client deciding whether its own
/// retained head is published) can use this directly.
///
/// Requires the tag to have exactly two elements so that a three-element shape
/// like `["shared","true","extra"]` is NOT treated as shared. Ingest enforces
/// the same exact shape, so a well-stored event either has no `shared` tag
/// (author-only) or exactly one with precisely two elements and value `"true"`
/// (community-readable). This helper fails closed on any non-exact shape
/// independently of ingest guarantees.
pub fn event_is_shared(event: &nostr::Event) -> bool {
    let mut count = 0usize;
    for tag in event.tags.iter() {
        let parts = tag.as_slice();
        if parts.len() == 2 && parts[0].as_str() == "shared" {
            if parts[1].as_str() != "true" {
                return false;
            }
            count += 1;
        } else if !parts.is_empty() && parts[0].as_str() == "shared" {
            // Non-exact shape (wrong length) — fail closed: not shared.
            return false;
        }
    }
    count == 1
}

/// NIP-AP: Agent Team (parameterized replaceable, owner-authored).
///
/// Team definition event published by the workspace owner. Addressed by
/// `(pubkey, kind, d_tag)` where `d_tag` is the team's stable id. Content is a
/// JSON body projecting public team fields (name, description, persona_ids).
/// A team is a user-facing grouping of personas; publishing keeps it
/// authoritative across clients and reboots, mirroring `KIND_PERSONA`.
pub const KIND_TEAM: u32 = 30176;

/// NIP-AP: Managed Agent (parameterized replaceable, owner-authored).
///
/// Managed-agent definition event published by the workspace owner. Addressed
/// by `(pubkey, kind, d_tag)` where `d_tag` is the agent's pubkey. Content is
/// an explicit opt-IN allowlist projection of the agent record — it MUST never
/// carry the agent's secret key, NIP-OA auth tag, env vars, or runtime fields,
/// since these events are world-readable on the relay.
pub const KIND_MANAGED_AGENT: u32 = 30177;

/// NIP-AP: Team Catalog projection (parameterized replaceable, owner-authored).
///
/// The shareable projection of a team, addressed by `(pubkey, kind, d_tag)`
/// where `d_tag` is the team's stable id. Content is a versioned JSON body
/// carrying sanitized team fields plus ordered, EMBEDDED member definition
/// projections.
///
/// # Why this is not a `shared` tag on [`KIND_TEAM`]
///
/// A team's members live in kind 30175 events that are author-only unless
/// individually shared, so a foreign reader of a shared team could never
/// hydrate its members. This kind therefore embeds the member projections
/// rather than referencing them: the share is atomic, it covers built-in
/// members that have no 30175 head at all, it is immune to local-id/d-tag
/// divergence, and an unshared 30175 stays private. Kind 30176's wire body is
/// untouched, so device sync keeps its contract.
///
/// # Access control
///
/// Member of [`SHARED_GATED_KINDS`]: author-only unless the event carries
/// exactly `["shared", "true"]`. Ingest additionally requires exactly one
/// non-empty, bounded `d` tag — generic NIP-33 storage maps a missing `d` to
/// the empty coordinate, which would collapse every team into one slot.
///
/// Content carries only sanitized fields: no env vars, no `respond_to`
/// allowlist pubkeys, no source or local ids, no filesystem paths, no secrets.
pub const KIND_TEAM_CATALOG: u32 = 30178;

// NIP-56 reporting
/// NIP-56: Report an event, pubkey, or blob to relay moderators (kind:1984).
///
/// Accepted at ingest, persisted to the tenant-scoped `moderation_reports`
/// queue, and never fanned out publicly. Reports are signals, not triggers:
/// the relay never auto-actions on them (NIP-56).
pub const KIND_REPORT: u32 = 1984;

/// Buzz product feedback submission. Accepted at ingest, sidecarred to the
/// deployment feedback table, and never stored or fanned out as an event.
pub const KIND_PRODUCT_FEEDBACK: u32 = 42000;

// NIP-29 group admin events
/// NIP-29: Add a user to a group.
pub const KIND_NIP29_PUT_USER: u32 = 9000;
/// NIP-29: Remove a user from a group.
pub const KIND_NIP29_REMOVE_USER: u32 = 9001;
/// NIP-29: Edit group metadata.
pub const KIND_NIP29_EDIT_METADATA: u32 = 9002;
/// NIP-29: Delete an event from a group.
pub const KIND_NIP29_DELETE_EVENT: u32 = 9005;
/// NIP-29: Create a new group.
pub const KIND_NIP29_CREATE_GROUP: u32 = 9007;
/// NIP-29: Delete a group.
pub const KIND_NIP29_DELETE_GROUP: u32 = 9008;
/// NIP-29: Create an invite to a group.
pub const KIND_NIP29_CREATE_INVITE: u32 = 9009;
/// NIP-29: Request to join a group.
pub const KIND_NIP29_JOIN_REQUEST: u32 = 9021;
/// NIP-29: Request to leave a group.
pub const KIND_NIP29_LEAVE_REQUEST: u32 = 9022;

// Buzz community moderation commands (mod-signed, processed like 9030-series:
// validated + executed directly, never stored as regular events; every
// accepted command writes a `moderation_actions` audit row).
/// Moderation: ban a pubkey from the community (`p` tag target, optional
/// `expiration` + `reason` tags).
pub const KIND_MODERATION_BAN: u32 = 9040;
/// Moderation: lift a community ban (`p` tag target).
pub const KIND_MODERATION_UNBAN: u32 = 9041;
/// Moderation: timeout (write-block) a pubkey until an `expiration` tag
/// timestamp (`p` tag target, optional `reason`).
pub const KIND_MODERATION_TIMEOUT: u32 = 9042;
/// Moderation: clear a timeout early (`p` tag target).
pub const KIND_MODERATION_UNTIMEOUT: u32 = 9043;
/// Moderation: resolve a report (`report` tag = report event id hex,
/// `status` tag = resolved|dismissed, `action` tag =
/// delete|kick|ban|timeout|dismiss|escalate — see
/// `handlers/moderation_commands.rs` for the pinned vocabulary).
pub const KIND_MODERATION_RESOLVE_REPORT: u32 = 9044;

/// Returns `true` for community moderation command kinds (9040–9044).
///
/// The canonical route check — use this instead of scattering
/// `9040..=9044` matches across ingest/dispatch.
pub const fn is_moderation_command_kind(kind: u32) -> bool {
    matches!(
        kind,
        KIND_MODERATION_BAN
            | KIND_MODERATION_UNBAN
            | KIND_MODERATION_TIMEOUT
            | KIND_MODERATION_UNTIMEOUT
            | KIND_MODERATION_RESOLVE_REPORT
    )
}

// NIP-43 relay membership admin commands
/// NIP-43: Add a pubkey to the relay member list.
pub const RELAY_ADMIN_ADD_MEMBER: u32 = 9030;
/// NIP-43: Remove a pubkey from the relay member list.
pub const RELAY_ADMIN_REMOVE_MEMBER: u32 = 9031;
/// NIP-43: Change the role of an existing relay member.
pub const RELAY_ADMIN_CHANGE_ROLE: u32 = 9032;
/// Buzz: Set the workspace profile (icon). Admin/owner-signed command.
pub const RELAY_ADMIN_SET_WORKSPACE_PROFILE: u32 = 9033;
// NIP-43 relay membership announcement events (relay-signed)
/// NIP-43: Relay membership list snapshot (relay-signed, replaceable by convention).
pub const KIND_NIP43_MEMBERSHIP_LIST: u32 = 13534;
/// NIP-43: Member added announcement (relay-signed).
pub const KIND_NIP43_MEMBER_ADDED: u32 = 8000;
/// NIP-43: Member removed announcement (relay-signed).
pub const KIND_NIP43_MEMBER_REMOVED: u32 = 8001;
/// NIP-43: User leave request (user-signed, ephemeral).
pub const KIND_NIP43_LEAVE_REQUEST: u32 = 28936;

// NIP-IA identity archival requests (user/agent/owner-signed)
/// NIP-IA: Request that the relay archive a target identity.
pub const KIND_IA_ARCHIVE_REQUEST: u32 = 9035;
/// NIP-IA: Request that the relay unarchive a target identity.
pub const KIND_IA_UNARCHIVE_REQUEST: u32 = 9036;

// NIP-IA identity archival announcement events (relay-signed)
/// NIP-IA: Archived-identity delta (relay-signed).
pub const KIND_IA_ARCHIVED: u32 = 8002;
/// NIP-IA: Unarchived-identity delta (relay-signed).
pub const KIND_IA_UNARCHIVED: u32 = 8003;
/// NIP-IA: Archived identities list snapshot (relay-signed, replaceable).
pub const KIND_IA_ARCHIVED_LIST: u32 = 13535;

// NIP-29 group state (addressable range 39000–39003)
/// NIP-29: Addressable group metadata state.
pub const KIND_NIP29_GROUP_METADATA: u32 = 39000;
/// NIP-29: Addressable group admins list.
pub const KIND_NIP29_GROUP_ADMINS: u32 = 39001;
/// NIP-29: Addressable group members list.
pub const KIND_NIP29_GROUP_MEMBERS: u32 = 39002;
/// NIP-29: Addressable group roles definition.
pub const KIND_NIP29_GROUP_ROLES: u32 = 39003;

// Channel-window overlays (relay-signed, synthesized at query time, never
// stored). Appended to bridge `/query` responses for `top_level` window
// requests — see docs/bridge-channel-window.md.
/// Thread summary overlay: `e`/`d` tag = root event id, content =
/// `{reply_count, descendant_count, last_reply_at, participants}`.
pub const KIND_THREAD_SUMMARY: u32 = 39005;
/// Window bounds overlay: `d` tag = `<channel_id>:<request-cursor-or-head>`,
/// content = `{has_more, next_cursor}`. The only authority on exhaustion —
/// clients must not infer `has_more` from row counts.
pub const KIND_WINDOW_BOUNDS: u32 = 39006;

/// Workflow definition (parameterized replaceable, d=workflow_uuid).
pub const KIND_WORKFLOW_DEF: u32 = 30620;
/// Workflow draft definition, kept separate from the active definition.
pub const KIND_WORKFLOW_DRAFT: u32 = 30623;

/// NIP-DV: per-viewer DM visibility snapshot (relay-signed, parameterized
/// replaceable, d=viewer_pubkey). Carries one `h` tag per DM the viewer has
/// hidden from their sidebar. Re-published by the relay on every hide/unhide so
/// the latest event is always the authoritative hidden set. The relay knows
/// `hidden_at` per viewer; this is the only Nostr-visible projection of it.
pub const KIND_DM_VISIBILITY: u32 = 30622;

/// Lower bound of the NIP-33 parameterized replaceable range (30000–39999).
pub const PARAM_REPLACEABLE_KIND_MIN: u32 = 30000;
/// Upper bound of the NIP-33 parameterized replaceable range (30000–39999).
pub const PARAM_REPLACEABLE_KIND_MAX: u32 = 39999;

/// Lower bound of the ephemeral event range (20000–29999). Never stored.
pub const EPHEMERAL_KIND_MIN: u32 = 20000;
/// Upper bound of the ephemeral event range (20000–29999). Never stored.
pub const EPHEMERAL_KIND_MAX: u32 = 29999;

// Ephemeral events (20000–29999) — Redis pub/sub only, never stored.
/// Ephemeral: user presence update (online/away/offline).
pub const KIND_PRESENCE_UPDATE: u32 = 20001;
/// NIP-AB: Device pairing event. Ephemeral — relay may discard after delivery.
pub const KIND_PAIRING: u32 = 24134;
/// Ephemeral: typing indicator for a channel.
pub const KIND_TYPING_INDICATOR: u32 = 20002;
/// Ephemeral: owner-scoped encrypted agent observer telemetry and control frame.
pub const KIND_AGENT_OBSERVER_FRAME: u32 = 24200;
/// REMOVED, do not reuse. Was "Use this Mac" (a cloud agent borrowing its owner's Mac):
/// a tool call from the agent. The relay drops this kind (see [`is_removed_mac_hands_kind`]).
pub const KIND_MAC_HANDS_REQUEST: u32 = 24210;
/// REMOVED, do not reuse. Was the owner's Mac answering one tool call.
pub const KIND_MAC_HANDS_RESPONSE: u32 = 24211;
/// REMOVED, do not reuse. Was the owner's Mac saying it was lending its hands.
pub const KIND_MAC_HANDS_HEARTBEAT: u32 = 24212;
/// Returns `true` for the three removed "Use this Mac" kinds (24210 to 24212).
/// Old desktops may still send them; the relay drops them and routes nothing.
pub const fn is_removed_mac_hands_kind(kind: u32) -> bool {
    matches!(
        kind,
        KIND_MAC_HANDS_REQUEST | KIND_MAC_HANDS_RESPONSE | KIND_MAC_HANDS_HEARTBEAT
    )
}
/// Ephemeral: huddle emoji reaction burst. Channel-scoped to the ephemeral
/// huddle channel with an `h` tag; never stored in the timeline.
pub const KIND_HUDDLE_REACTION: u32 = 24810;
// Stream messaging
/// NIP-29 group chat message kind. V1 used kind:10001 (replaceable range — wrong), then 40001.
///
/// Agent shutdown convention: the agent's owner sends a kind:9 message with content
/// `"!shutdown"` and a `#p` tag mentioning the agent. The harness exits gracefully.
/// This is a convention, not a new event kind — uses regular stream messages.
pub const KIND_STREAM_MESSAGE: u32 = 9;
/// V1 used kind:10002 (replaceable range — wrong).
pub const KIND_STREAM_MESSAGE_V2: u32 = 40002;
/// V1 used kind:10004 (replaceable range + NIP-51 collision — wrong).
pub const KIND_STREAM_MESSAGE_EDIT: u32 = 40003;
/// A stream message that has been pinned in a channel.
pub const KIND_STREAM_MESSAGE_PINNED: u32 = 40004;
/// A stream message that has been bookmarked by a user.
pub const KIND_STREAM_MESSAGE_BOOKMARKED: u32 = 40005;
/// A stream message scheduled for future delivery.
pub const KIND_STREAM_MESSAGE_SCHEDULED: u32 = 40006;
/// A reminder attached to a stream message or time.
pub const KIND_STREAM_REMINDER: u32 = 40007;
/// A diff/patch message showing file changes (unified diff format).
pub const KIND_STREAM_MESSAGE_DIFF: u32 = 40008;
/// Canvas (shared document) for a channel.
pub const KIND_CANVAS: u32 = 40100;
/// System message for channel state changes (join, leave, rename, etc.).
pub const KIND_SYSTEM_MESSAGE: u32 = 40099;

// Relay-only sidecar kinds (never client-submitted)
/// Channel metadata with computed fields (relay-signed sidecar).
pub const KIND_CHANNEL_SUMMARY: u32 = 40901;
/// Bulk presence state (relay-signed sidecar).
pub const KIND_PRESENCE_SNAPSHOT: u32 = 40902;

// Direct messages (41000–41999)
/// Open/create DM (p-tags = participants).
pub const KIND_DM_OPEN: u32 = 41010;
/// Add member to group DM.
pub const KIND_DM_ADD_MEMBER: u32 = 41011;
/// Hide DM from sidebar.
pub const KIND_DM_HIDE: u32 = 41012;
/// A new direct-message conversation was created.
pub const KIND_DM_CREATED: u32 = 41001;

// Agent job protocol (43000–43999)
// Not using NIP-90 kinds (5000–6999) — Buzz requires auth chains (depth ≤ 3, breadth ≤ 10).
/// An agent job was requested.
pub const KIND_JOB_REQUEST: u32 = 43001;
/// An agent accepted a job request.
pub const KIND_JOB_ACCEPTED: u32 = 43002;
/// Progress update for an in-flight agent job.
pub const KIND_JOB_PROGRESS: u32 = 43003;
/// Final result of a completed agent job.
pub const KIND_JOB_RESULT: u32 = 43004;
/// A job cancellation was requested.
pub const KIND_JOB_CANCEL: u32 = 43005;
/// An agent job failed with an error.
pub const KIND_JOB_ERROR: u32 = 43006;

/// Relay-signed notification: the target pubkey was added to a channel.
/// Stored globally (channel_id = None) with p-tag = target, h-tag = channel UUID.
pub const KIND_MEMBER_ADDED_NOTIFICATION: u32 = 44100;

/// Relay-signed notification: the target pubkey was removed from a channel.
/// Stored globally (channel_id = None) with p-tag = target, h-tag = channel UUID.
pub const KIND_MEMBER_REMOVED_NOTIFICATION: u32 = 44101;

/// NIP-AM: Agent Turn Metric — durable per-turn token-usage record (agent-authored).
///
/// Regular stored event (append-only, never replaced). The agent publishes one
/// event per completed turn, NIP-44 encrypted to its owner. Tags: exactly one `p`
/// (owner pubkey) and one `agent` (agent pubkey == event pubkey); no `h` tag.
/// Stored globally (channel_id = NULL); owner-scoped reads only (p-gated, NIP-42).
/// See `docs/nips/NIP-AM.md`.
pub const KIND_AGENT_TURN_METRIC: u32 = 44200;

// Forum / social (45000–45999)
// V1 used addressable range (30001–30003) — wrong.
/// A forum post (thread root).
pub const KIND_FORUM_POST: u32 = 45001;
/// A vote on a forum post.
pub const KIND_FORUM_VOTE: u32 = 45002;
/// A comment reply on a forum post.
pub const KIND_FORUM_COMMENT: u32 = 45003;

// Workflow engine (46000–46999)
/// Trigger workflow execution.
pub const KIND_WORKFLOW_TRIGGER: u32 = 46020;
/// Pause or resume an active workflow without changing its definition version.
pub const KIND_WORKFLOW_STATUS: u32 = 46021;
/// Grant pending approval.
pub const KIND_APPROVAL_GRANT: u32 = 46030;
/// Deny pending approval.
pub const KIND_APPROVAL_DENY: u32 = 46031;
/// A workflow was triggered by a matching event.
pub const KIND_WORKFLOW_TRIGGERED: u32 = 46001;
/// A workflow step began execution.
pub const KIND_WORKFLOW_STEP_STARTED: u32 = 46002;
/// A workflow step completed successfully.
pub const KIND_WORKFLOW_STEP_COMPLETED: u32 = 46003;
/// A workflow step failed.
pub const KIND_WORKFLOW_STEP_FAILED: u32 = 46004;
/// The entire workflow completed successfully.
pub const KIND_WORKFLOW_COMPLETED: u32 = 46005;
/// The entire workflow failed.
pub const KIND_WORKFLOW_FAILED: u32 = 46006;
/// The workflow was cancelled before completion.
pub const KIND_WORKFLOW_CANCELLED: u32 = 46007;
/// A workflow step is waiting for human approval.
pub const KIND_WORKFLOW_APPROVAL_REQUESTED: u32 = 46010;
/// A pending workflow approval was granted.
pub const KIND_WORKFLOW_APPROVAL_GRANTED: u32 = 46011;
/// A pending workflow approval was denied.
pub const KIND_WORKFLOW_APPROVAL_DENIED: u32 = 46012;

// User groups (47000–47999)

// System / admin custom range (48000–48999)
/// An audit log entry was recorded.
pub const KIND_AUDIT_ENTRY: u32 = 48001;
/// A huddle (audio/video session) was started.
pub const KIND_HUDDLE_STARTED: u32 = 48100;
/// A participant joined a huddle.
pub const KIND_HUDDLE_PARTICIPANT_JOINED: u32 = 48101;
/// A participant left a huddle.
pub const KIND_HUDDLE_PARTICIPANT_LEFT: u32 = 48102;
/// A huddle ended.
pub const KIND_HUDDLE_ENDED: u32 = 48103;
/// Relay-synthesized authoritative liveness for an active huddle session.
pub const KIND_HUDDLE_LIVENESS: u32 = 48104;
/// Huddle channel guidelines/rules document.
pub const KIND_HUDDLE_GUIDELINES: u32 = 48106;

// Media (49000–49999)
/// Internal kind for media upload audit entries. Not a relay event kind.
pub const KIND_MEDIA_UPLOAD: u32 = 49001;

/// NIP-34: Repository announcement (parameterized replaceable, d-tag = repo-id).
pub const KIND_GIT_REPO_ANNOUNCEMENT: u32 = 30617;
/// NIP-34: Repository state — current branch/tag refs (parameterized replaceable, d-tag = repo-id).
pub const KIND_GIT_REPO_STATE: u32 = 30618;
/// NIP-34: Patch (git format-patch output).
pub const KIND_GIT_PATCH: u32 = 1617;
/// NIP-34: Pull request.
pub const KIND_GIT_PULL_REQUEST: u32 = 1618;
/// NIP-34: Pull request update (tip commit change).
pub const KIND_GIT_PR_UPDATE: u32 = 1619;
/// NIP-34: Issue.
pub const KIND_GIT_ISSUE: u32 = 1621;
/// NIP-34: Status — Open.
pub const KIND_GIT_STATUS_OPEN: u32 = 1630;
/// NIP-34: Status — Applied / Merged.
pub const KIND_GIT_STATUS_MERGED: u32 = 1631;
/// NIP-34: Status — Closed.
pub const KIND_GIT_STATUS_CLOSED: u32 = 1632;
/// NIP-34: Status — Draft.
pub const KIND_GIT_STATUS_DRAFT: u32 = 1633;

/// NIP-MP: Multi-repo project — a named grouping of `kind:30617` repository
/// announcements (parameterized replaceable, d=project slug).
///
/// Members are `a` tags holding `30617:<owner-hex>:<repo-d>` coordinates, so one
/// project may span repositories owned by different pubkeys. The signer gains no
/// authority over any member: push policy reads the repository's own
/// announcement, never a project. See `docs/nips/NIP-MP.md`.
pub const KIND_PROJECT: u32 = 30621;

// Colony business-record heads use the NIP-33 parameterized-replaceable range.
// They are relay-authored projections; member writes use the action/version
// kinds below so the relay can enforce client scope and version preconditions.
/// Canonical person or organization identity head.
pub const KIND_PARTY_HEAD: u32 = 30630;
/// Canonical client relationship head for a party.
pub const KIND_CLIENT_HEAD: u32 = 30631;
/// Business service definition head.
pub const KIND_SERVICE_HEAD: u32 = 30632;
/// Current proposal head.
pub const KIND_PROPOSAL_HEAD: u32 = 30633;
/// Canonical client work item head, including current deliverable version refs.
pub const KIND_WORK_ITEM_HEAD: u32 = 30634;
/// Current client knowledge document head.
pub const KIND_KNOWLEDGE_DOCUMENT_HEAD: u32 = 30635;
/// Current client knowledge fact head.
pub const KIND_KNOWLEDGE_FACT_HEAD: u32 = 30636;
/// Safe metadata for a connected client social account.
pub const KIND_SOCIAL_ACCOUNT_HEAD: u32 = 30637;
/// Current client content campaign head.
pub const KIND_CONTENT_CAMPAIGN_HEAD: u32 = 30638;
/// Current client social post head.
pub const KIND_CONTENT_POST_HEAD: u32 = 30639;
/// Current client website project head.
pub const KIND_SITE_HEAD: u32 = 30640;
/// Current client invoice head.
pub const KIND_INVOICE_HEAD: u32 = 30641;
/// Current business-level prospect head.
pub const KIND_PROSPECT_HEAD: u32 = 30644;
/// Current relay-signed head for an overdue client money follow-up.
pub const KIND_MONEY_FOLLOW_UP_HEAD: u32 = 30645;
/// Current company-scoped commitment suggestion or work watchdog configuration.
pub const KIND_COMPANY_WORK_TRACKING_HEAD: u32 = 30652;
/// Relay-authored canonical employee AI allowance head (community-wide).
pub const KIND_EMPLOYEE_AI_ALLOWANCE_HEAD: u32 = 30653;
/// Relay-authored canonical AI spend record head (community-wide).
pub const KIND_AI_SPEND_RECORD_HEAD: u32 = 30654;

// Member-authored business actions and immutable versions use the 47000 band.
// The company-record kinds reserve 47031 through 47033; business prospect
// actions use 47034 to keep the registries disjoint. Business events are scoped
// to the business channel.
/// Requested change to a canonical party identity.
pub const KIND_PARTY_ACTION: u32 = 47000;
/// Requested change to a client relationship.
pub const KIND_CLIENT_ACTION: u32 = 47001;
/// Requested change to a business service definition.
pub const KIND_SERVICE_ACTION: u32 = 47002;
/// Immutable proposal revision.
pub const KIND_PROPOSAL_VERSION: u32 = 47003;
/// Acceptance of one exact proposal version and conversion claim.
pub const KIND_PROPOSAL_ACCEPTANCE: u32 = 47004;
/// Relay-authored receipt for an idempotent proposal conversion.
pub const KIND_PROPOSAL_CONVERSION_RECEIPT: u32 = 47005;
/// Requested change to a client work item.
pub const KIND_WORK_ITEM_ACTION: u32 = 47006;
/// Immutable deliverable version.
pub const KIND_DELIVERABLE_VERSION: u32 = 47007;
/// Append-only approval or rejection of an exact deliverable version.
pub const KIND_DELIVERABLE_APPROVAL: u32 = 47008;
/// Immutable knowledge document revision.
pub const KIND_KNOWLEDGE_DOCUMENT_VERSION: u32 = 47009;
/// Immutable knowledge fact revision.
pub const KIND_KNOWLEDGE_FACT_VERSION: u32 = 47010;
/// Knowledge access grant or revocation.
pub const KIND_KNOWLEDGE_ACCESS_CHANGE: u32 = 47011;
/// Social provider authorization receipt with opaque credential reference.
pub const KIND_SOCIAL_ACCOUNT_AUTHORIZATION: u32 = 47012;
/// Requested change to a content campaign.
pub const KIND_CONTENT_CAMPAIGN_ACTION: u32 = 47013;
/// Immutable social post revision.
pub const KIND_CONTENT_POST_VERSION: u32 = 47014;
/// Feedback anchored to an exact post version and media location.
pub const KIND_CONTENT_FEEDBACK: u32 = 47015;
/// Approval or rejection of an exact social post version.
pub const KIND_CONTENT_APPROVAL: u32 = 47016;
/// Durable request to publish approved content.
pub const KIND_PUBLISHING_INTENT: u32 = 47017;
/// Provider result or reconciliation receipt for a publish intent.
pub const KIND_PUBLISHING_RECEIPT: u32 = 47018;
/// Social inbox assignment, reply, or resolution action.
pub const KIND_SOCIAL_INBOX_ACTION: u32 = 47019;
/// Sourced and freshness-stamped report snapshot.
pub const KIND_SOURCED_REPORT_SNAPSHOT: u32 = 47020;
/// Immutable website source revision.
pub const KIND_SITE_VERSION: u32 = 47021;
/// Website build result with source and artifact digests.
pub const KIND_SITE_BUILD: u32 = 47022;
/// Deployment intent or provider result.
pub const KIND_SITE_DEPLOYMENT: u32 = 47023;
/// Domain verification and DNS evidence.
pub const KIND_SITE_DOMAIN: u32 = 47024;
/// Sourced website enquiry.
pub const KIND_SITE_ENQUIRY: u32 = 47025;
/// Immutable invoice revision.
pub const KIND_INVOICE_VERSION: u32 = 47026;
/// Sourced payment or collection evidence.
pub const KIND_PAYMENT: u32 = 47027;
/// Refund, credit, fee, or other financial adjustment evidence.
pub const KIND_MONEY_ADJUSTMENT: u32 = 47028;
/// Reconciliation match or exception evidence.
pub const KIND_RECONCILIATION: u32 = 47029;
/// Follow-up draft linked to an invoice or outstanding balance.
pub const KIND_MONEY_FOLLOW_UP: u32 = 47030;
/// Requested change to a prospect qualification or pipeline record.
pub const KIND_PROSPECT_ACTION: u32 = 47034;
/// Requested change to a company work suggestion or watchdog configuration.
pub const KIND_COMPANY_WORK_TRACKING_ACTION: u32 = 47041;
/// Member-authored employee AI allowance update, brokered.
pub const KIND_EMPLOYEE_AI_ALLOWANCE_ACTION: u32 = 47042;
/// Member-authored AI spend record update, brokered.
pub const KIND_AI_SPEND_RECORD_ACTION: u32 = 47043;

// Company records (docs/company-records.md). Goals are community-wide; asks
// live in channel threads. Heads are relay-signed like business heads.
/// Relay-authored canonical goal head (community-wide, no `h` tag).
pub const KIND_GOAL_HEAD: u32 = 30642;
/// Relay-authored canonical ask head (channel-scoped).
pub const KIND_ASK_HEAD: u32 = 30643;
/// Relay-authored canonical member-position head (community-wide).
pub const KIND_MEMBER_POSITION_HEAD: u32 = 30648;
/// Relay-authored canonical employee configuration revision head (community-wide).
pub const KIND_EMPLOYEE_REVISION_HEAD: u32 = 30651;
/// Relay-authored canonical employee hire head (community-wide).
pub const KIND_HIRE_HEAD: u32 = 30650;
/// Relay-authored canonical standing tool permission head (community-wide).
pub const KIND_TOOL_PERMISSION_HEAD: u32 = 30646;
/// Relay-authored canonical Factory run preview and pull request head.
pub const KIND_FACTORY_RUN_HEAD: u32 = 30649;
/// Relay-authored canonical employee duty head (community-wide).
pub const KIND_DUTY_HEAD: u32 = 30655;
/// Relay-authored canonical employee lesson head (community-wide).
pub const KIND_LESSON_HEAD: u32 = 30656;
/// Member goal mutation, brokered.
pub const KIND_GOAL_ACTION: u32 = 47031;
/// Member ask create or cancel, brokered; the create is a thread item.
pub const KIND_ASK_ACTION: u32 = 47032;
/// Member ask resolution, brokered and append only.
pub const KIND_ASK_RESPONSE: u32 = 47033;
/// Relay-authored canonical secret binding head (community-wide, no `h` tag).
pub const KIND_SECRET_BINDING_HEAD: u32 = 30647;
/// Member secret binding create, activation, or revocation, brokered.
pub const KIND_SECRET_BINDING_ACTION: u32 = 47036;
/// Member position mutation, brokered and community-wide.
pub const KIND_MEMBER_POSITION_ACTION: u32 = 47037;
/// Member-authored employee configuration revision (brokered and append-only).
pub const KIND_EMPLOYEE_REVISION_ACTION: u32 = 47040;
/// Member hire proposal, approval or completion, brokered.
pub const KIND_HIRE_ACTION: u32 = 47039;
/// Member standing tool permission grant, update or revoke, brokered.
pub const KIND_TOOL_PERMISSION_ACTION: u32 = 47035;
/// Member Factory run preview or pull request action, brokered.
pub const KIND_FACTORY_RUN_ACTION: u32 = 47038;
/// Member duty mutation, brokered and community-wide.
pub const KIND_DUTY_ACTION: u32 = 47044;
/// Member lesson mutation, brokered and community-wide.
pub const KIND_LESSON_ACTION: u32 = 47045;
/// Relay-authored per-company co-founder settings head (community-wide).
pub const KIND_COFOUNDER_HEAD: u32 = 30670;
/// Relay-authored company function slot head (community-wide, one per function).
pub const KIND_COMPANY_FUNCTION_HEAD: u32 = 30671;
/// Member co-founder settings mutation, brokered and community-wide.
pub const KIND_COFOUNDER_ACTION: u32 = 47060;
/// Member function slot mutation, brokered and community-wide.
pub const KIND_COMPANY_FUNCTION_ACTION: u32 = 47061;
/// Relay-authored canonical employee worker run head (co-founder block, community-wide).
pub const KIND_WORKER_RUN_HEAD: u32 = 30672;
/// Employee or admin worker run write, brokered and community-wide (co-founder block).
pub const KIND_WORKER_RUN_ACTION: u32 = 47062;
/// Relay-authored access list, capability gap and slot hire head (co-founder block, community-wide).
pub const KIND_COMPANY_ACCESS_HEAD: u32 = 30676;
/// Member access, capability gap and slot hire write, brokered and community-wide (co-founder block).
pub const KIND_COMPANY_ACCESS_ACTION: u32 = 47066;
/// Relay-authored business brief head (co-founder block, community-wide).
pub const KIND_BRIEF_HEAD: u32 = 30674;
/// Relay-authored co-founder onboarding progress head (community-wide).
pub const KIND_ONBOARDING_HEAD: u32 = 30675;
/// Business brief proposal, confirmation or edit, brokered and community-wide.
pub const KIND_BRIEF_ACTION: u32 = 47064;
/// Co-founder onboarding question, answer or map decision, brokered and community-wide.
pub const KIND_ONBOARDING_ACTION: u32 = 47065;
/// Relay-authored company plan head (co-founder block, community-wide, one per plan).
pub const KIND_PLAN_HEAD: u32 = 30673;
/// Member plan proposal, decision or step update, brokered and community-wide (co-founder block).
pub const KIND_PLAN_ACTION: u32 = 47063;
/// Relay-authored company playbook or running-copy head (co-founder block, community-wide; the d tag tells them apart).
pub const KIND_PLAYBOOK_HEAD: u32 = 30677;
/// Member playbook or running-copy write, brokered and community-wide (co-founder block).
pub const KIND_PLAYBOOK_ACTION: u32 = 47067;
/// Relay-authored scorecard, function goal and weekly review head (co-founder block, community-wide).
pub const KIND_NUMBERS_HEAD: u32 = 30678;
/// Member goal, scorecard refresh and weekly review write, brokered and community-wide (co-founder block).
pub const KIND_NUMBERS_ACTION: u32 = 47068;
/// Relay-authored customer record head (co-founder block, community-wide, one per business).
pub const KIND_CUSTOMER_HEAD: u32 = 30679;
/// Member customer record write (refresh, convert, milestone, email, file), brokered and community-wide (co-founder block).
pub const KIND_CUSTOMER_ACTION: u32 = 47069;
/// Relay-authored record of whether Scout can be reached while co-founder mode is on (community-wide, one per business). Relay only: no member action writes it. The 30670 to 30679 co-founder block is full, so this is the first kind after it.
pub const KIND_COFOUNDER_LEAD_HEAD: u32 = 30680;
/// Relay-authored qualification observation snapshot (business channel, one per lead).
pub const KIND_QUALIFY_OBSERVATION_HEAD: u32 = 30681;
/// Member or agent qualification observation write, brokered by the business relay.
pub const KIND_QUALIFY_OBSERVATION_ACTION: u32 = 47070;
// Cloud agents: where a managed agent works ("This Mac" or "Cloud").
// Contract: docs/superpowers/plans/2026-11-25-cloud-agents.md. These numbers were
// left free by the outreach-lists block and are now assigned to cloud placement.
/// Relay-authored agent placement head (`d` = the agent's pubkey hex; one per agent).
pub const KIND_AGENT_PLACEMENT_HEAD: u32 = 30682;
/// Owner-signed agent placement command (flip home, retry wake, set cloud model), brokered by the relay.
pub const KIND_AGENT_PLACEMENT_ACTION: u32 = 47071;
/// REMOVED, do not reuse. Was the owner's "Notify me" choice for a task waiting for the
/// owner's Mac. The relay no longer accepts it. Rows stored before the removal stay.
pub const KIND_MAC_WAIT_PREFS: u32 = 30683;

// Money rails payment kinds. 30680 is the co-founder lead head, 30681 and 47070 belong to
// qualification, and 30684, 30685, 47075 and 47076 belong to outreach lists, so these four sit after them. Only the payment
// kinds are defined; signing and booking get their own numbers in their own PRs.
// Contract: docs/money-rails-pay-contract.md.
/// Relay-authored payment link card head (money rails, community-wide, one per card).
pub const KIND_PAYMENT_LINK_HEAD: u32 = 30686;
/// Member or owned-agent payment link card command (money rails, community-wide).
pub const KIND_PAYMENT_LINK_ACTION: u32 = 47077;
/// Relay-authored money rails connection head (provider connections, never a secret value).
pub const KIND_MONEY_CONNECTION_HEAD: u32 = 30687;
/// Member or owned-agent money rails connection command (recipes, notice map, default).
pub const KIND_MONEY_CONNECTION_ACTION: u32 = 47078;

// Company job assignments and own-agent jobs (community-wide).
// Agent placement owns 30682 and 47071. Money rails keeps 30688 to 30689 and
// 47079 reserved for its next records, so company jobs use the next free pair.
/// Relay-authored company job assignment or hire-intent head (community-wide).
pub const KIND_COMPANY_JOB_HEAD: u32 = 30690;
/// Member company job assignment or hire-intent write, brokered and community-wide.
pub const KIND_COMPANY_JOB_ACTION: u32 = 47080;

// Outreach lists and shared Discovery campaigns (Sales channel scope, business broker).
// Contract: docs/outreach-lists-contract.md. 30683 and 47072 to 47074 stay free;
// cloud placement owns 30682 and 47071; money rails owns 30686, 30687, 47077 and 47078.
/// Relay-authored outreach list head (business channel, one per list; `d` = the list's coordinate).
pub const KIND_OUTREACH_LIST_HEAD: u32 = 30684;
/// Member or agent outreach list change (create, rename, add or remove leads, archive), brokered.
pub const KIND_OUTREACH_LIST_ACTION: u32 = 47075;
/// Relay-authored Discovery campaign head (business channel, one per campaign).
pub const KIND_DISCOVERY_CAMPAIGN_HEAD: u32 = 30685;
/// Member or agent Discovery campaign change (create, progress, finish, rename, archive), brokered.
pub const KIND_DISCOVERY_CAMPAIGN_ACTION: u32 = 47076;

// WhatsApp outreach (official Cloud API). Member-authored commands handled by
// `buzz-relay/src/handlers/whatsapp_commands.rs`; the relay is the only caller
// of the Graph send API. Events are stored in the company's private Outreach
// channel whatever `h` tag they carry. Contract: docs/whatsapp-outreach.md.
// Reserved block: actions 47048 to 47055, relay-signed heads 30660 to 30667.
// 47046 and 47047 belong to the business profile and team computer actions;
// co-founder mode owns 30670 to 30679 and 47060 to 47069.
/// Agent-prepared batch of template sends. Pending until an owner or admin decides.
pub const KIND_WHATSAPP_BATCH: u32 = 47048;
/// Owner or admin decision on one pending batch (approve, reject, edit or drop rows).
pub const KIND_WHATSAPP_BATCH_DECISION: u32 = 47049;
/// One send to one contact: free text inside the 24 hour window, otherwise a template.
pub const KIND_WHATSAPP_SEND_REQUEST: u32 = 47050;
/// Owner or admin outreach settings (daily cap on new chats, template sync).
pub const KIND_WHATSAPP_SETTINGS: u32 = 47051;
/// Owner, admin, Scout or Outreach member sets a contact's pipeline stage and/or its label.
pub const KIND_WHATSAPP_CONTACT_UPDATE: u32 = 47052;
/// Owner or admin changes a durable WhatsApp safety entry, including an audited undo.
pub const KIND_WHATSAPP_SAFETY_ACTION: u32 = 47053;
/// Owner or admin resolves an unknown WhatsApp send outcome after explicit confirmation.
pub const KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY: u32 = 47054;

/// Every WhatsApp outreach command kind.
pub const WHATSAPP_COMMAND_KINDS: &[u32] = &[
    KIND_WHATSAPP_BATCH,
    KIND_WHATSAPP_BATCH_DECISION,
    KIND_WHATSAPP_SEND_REQUEST,
    KIND_WHATSAPP_SETTINGS,
    KIND_WHATSAPP_CONTACT_UPDATE,
    KIND_WHATSAPP_SAFETY_ACTION,
    KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY,
];

/// Returns `true` for member commands handled by the WhatsApp outreach broker.
pub const fn is_whatsapp_command_kind(kind: u32) -> bool {
    matches!(
        kind,
        KIND_WHATSAPP_BATCH
            | KIND_WHATSAPP_BATCH_DECISION
            | KIND_WHATSAPP_SEND_REQUEST
            | KIND_WHATSAPP_SETTINGS
            | KIND_WHATSAPP_CONTACT_UPDATE
            | KIND_WHATSAPP_SAFETY_ACTION
            | KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY
    )
}

/// Every company-record kind, including heads.
pub const COMPANY_RECORD_KINDS: &[u32] = &[
    KIND_GOAL_HEAD,
    KIND_ASK_HEAD,
    KIND_MEMBER_POSITION_HEAD,
    KIND_HIRE_HEAD,
    KIND_DUTY_HEAD,
    KIND_LESSON_HEAD,
    KIND_COFOUNDER_HEAD,
    KIND_COMPANY_FUNCTION_HEAD,
    KIND_COMPANY_JOB_HEAD,
    KIND_EMPLOYEE_AI_ALLOWANCE_HEAD,
    KIND_AI_SPEND_RECORD_HEAD,
    KIND_GOAL_ACTION,
    KIND_ASK_ACTION,
    KIND_ASK_RESPONSE,
    KIND_SECRET_BINDING_HEAD,
    KIND_SECRET_BINDING_ACTION,
    KIND_TOOL_PERMISSION_HEAD,
    KIND_TOOL_PERMISSION_ACTION,
    KIND_MEMBER_POSITION_ACTION,
    KIND_FACTORY_RUN_HEAD,
    KIND_FACTORY_RUN_ACTION,
    KIND_EMPLOYEE_REVISION_HEAD,
    KIND_EMPLOYEE_REVISION_ACTION,
    KIND_HIRE_ACTION,
    KIND_DUTY_ACTION,
    KIND_LESSON_ACTION,
    KIND_COFOUNDER_ACTION,
    KIND_COMPANY_FUNCTION_ACTION,
    KIND_COMPANY_JOB_ACTION,
    KIND_EMPLOYEE_AI_ALLOWANCE_ACTION,
    KIND_AI_SPEND_RECORD_ACTION,
    KIND_WORKER_RUN_HEAD,
    KIND_WORKER_RUN_ACTION,
    KIND_COMPANY_ACCESS_HEAD,
    KIND_COMPANY_ACCESS_ACTION,
    KIND_BRIEF_HEAD,
    KIND_BRIEF_ACTION,
    KIND_ONBOARDING_HEAD,
    KIND_ONBOARDING_ACTION,
    KIND_PLAN_HEAD,
    KIND_PLAYBOOK_HEAD,
    KIND_PLAN_ACTION,
    KIND_PLAYBOOK_ACTION,
    KIND_NUMBERS_HEAD,
    KIND_NUMBERS_ACTION,
    KIND_CUSTOMER_HEAD,
    KIND_CUSTOMER_ACTION,
    KIND_PAYMENT_LINK_HEAD,
    KIND_PAYMENT_LINK_ACTION,
    KIND_MONEY_CONNECTION_HEAD,
    KIND_MONEY_CONNECTION_ACTION,
    KIND_COFOUNDER_LEAD_HEAD,
];

/// Returns `true` for member actions that execute through the company broker.
pub const fn is_company_command_kind(kind: u32) -> bool {
    matches!(
        kind,
        KIND_GOAL_ACTION
            | KIND_ASK_ACTION
            | KIND_ASK_RESPONSE
            | KIND_SECRET_BINDING_ACTION
            | KIND_MEMBER_POSITION_ACTION
            | KIND_EMPLOYEE_REVISION_ACTION
            | KIND_HIRE_ACTION
            | KIND_TOOL_PERMISSION_ACTION
            | KIND_FACTORY_RUN_ACTION
            | KIND_DUTY_ACTION
            | KIND_LESSON_ACTION
            | KIND_COFOUNDER_ACTION
            | KIND_COMPANY_FUNCTION_ACTION
            | KIND_COMPANY_JOB_ACTION
            | KIND_EMPLOYEE_AI_ALLOWANCE_ACTION
            | KIND_AI_SPEND_RECORD_ACTION
            | KIND_WORKER_RUN_ACTION
            | KIND_COMPANY_ACCESS_ACTION
            | KIND_BRIEF_ACTION
            | KIND_ONBOARDING_ACTION
            | KIND_PLAN_ACTION
            | KIND_PLAYBOOK_ACTION
            | KIND_NUMBERS_ACTION
            | KIND_CUSTOMER_ACTION
            | KIND_PAYMENT_LINK_ACTION
            | KIND_MONEY_CONNECTION_ACTION
    )
}

/// Returns `true` for company kinds with no channel scope (community-wide).
pub const fn is_company_global_kind(kind: u32) -> bool {
    matches!(
        kind,
        KIND_GOAL_HEAD
            | KIND_GOAL_ACTION
            | KIND_SECRET_BINDING_HEAD
            | KIND_SECRET_BINDING_ACTION
            | KIND_MEMBER_POSITION_HEAD
            | KIND_MEMBER_POSITION_ACTION
            | KIND_EMPLOYEE_REVISION_HEAD
            | KIND_EMPLOYEE_REVISION_ACTION
            | KIND_HIRE_HEAD
            | KIND_HIRE_ACTION
            | KIND_TOOL_PERMISSION_HEAD
            | KIND_TOOL_PERMISSION_ACTION
            | KIND_FACTORY_RUN_HEAD
            | KIND_FACTORY_RUN_ACTION
            | KIND_DUTY_HEAD
            | KIND_DUTY_ACTION
            | KIND_LESSON_HEAD
            | KIND_COFOUNDER_HEAD
            | KIND_COMPANY_FUNCTION_HEAD
            | KIND_COMPANY_JOB_HEAD
            | KIND_LESSON_ACTION
            | KIND_COFOUNDER_ACTION
            | KIND_COMPANY_FUNCTION_ACTION
            | KIND_COMPANY_JOB_ACTION
            | KIND_EMPLOYEE_AI_ALLOWANCE_HEAD
            | KIND_EMPLOYEE_AI_ALLOWANCE_ACTION
            | KIND_AI_SPEND_RECORD_HEAD
            | KIND_AI_SPEND_RECORD_ACTION
            | KIND_WORKER_RUN_HEAD
            | KIND_WORKER_RUN_ACTION
            | KIND_COMPANY_ACCESS_HEAD
            | KIND_COMPANY_ACCESS_ACTION
            | KIND_BRIEF_HEAD
            | KIND_BRIEF_ACTION
            | KIND_ONBOARDING_HEAD
            | KIND_ONBOARDING_ACTION
            | KIND_PLAN_HEAD
            | KIND_PLAYBOOK_HEAD
            | KIND_PLAN_ACTION
            | KIND_PLAYBOOK_ACTION
            | KIND_NUMBERS_HEAD
            | KIND_NUMBERS_ACTION
            | KIND_CUSTOMER_HEAD
            | KIND_CUSTOMER_ACTION
            | KIND_PAYMENT_LINK_HEAD
            | KIND_PAYMENT_LINK_ACTION
            | KIND_MONEY_CONNECTION_HEAD
            | KIND_MONEY_CONNECTION_ACTION
            | KIND_COFOUNDER_LEAD_HEAD
    )
}

/// Every Phase 2 business-record kind, including heads and immutable events.
pub const BUSINESS_RECORD_KINDS: &[u32] = &[
    KIND_PARTY_HEAD,
    KIND_CLIENT_HEAD,
    KIND_SERVICE_HEAD,
    KIND_PROPOSAL_HEAD,
    KIND_WORK_ITEM_HEAD,
    KIND_KNOWLEDGE_DOCUMENT_HEAD,
    KIND_KNOWLEDGE_FACT_HEAD,
    KIND_SOCIAL_ACCOUNT_HEAD,
    KIND_CONTENT_CAMPAIGN_HEAD,
    KIND_CONTENT_POST_HEAD,
    KIND_SITE_HEAD,
    KIND_INVOICE_HEAD,
    KIND_PROSPECT_HEAD,
    KIND_MONEY_FOLLOW_UP_HEAD,
    KIND_COMPANY_WORK_TRACKING_HEAD,
    KIND_QUALIFY_OBSERVATION_HEAD,
    KIND_OUTREACH_LIST_HEAD,
    KIND_DISCOVERY_CAMPAIGN_HEAD,
    KIND_PARTY_ACTION,
    KIND_CLIENT_ACTION,
    KIND_SERVICE_ACTION,
    KIND_PROSPECT_ACTION,
    KIND_PROPOSAL_VERSION,
    KIND_PROPOSAL_ACCEPTANCE,
    KIND_PROPOSAL_CONVERSION_RECEIPT,
    KIND_WORK_ITEM_ACTION,
    KIND_DELIVERABLE_VERSION,
    KIND_DELIVERABLE_APPROVAL,
    KIND_KNOWLEDGE_DOCUMENT_VERSION,
    KIND_KNOWLEDGE_FACT_VERSION,
    KIND_KNOWLEDGE_ACCESS_CHANGE,
    KIND_SOCIAL_ACCOUNT_AUTHORIZATION,
    KIND_CONTENT_CAMPAIGN_ACTION,
    KIND_CONTENT_POST_VERSION,
    KIND_CONTENT_FEEDBACK,
    KIND_CONTENT_APPROVAL,
    KIND_PUBLISHING_INTENT,
    KIND_PUBLISHING_RECEIPT,
    KIND_SOCIAL_INBOX_ACTION,
    KIND_SOURCED_REPORT_SNAPSHOT,
    KIND_SITE_VERSION,
    KIND_SITE_BUILD,
    KIND_SITE_DEPLOYMENT,
    KIND_SITE_DOMAIN,
    KIND_SITE_ENQUIRY,
    KIND_INVOICE_VERSION,
    KIND_PAYMENT,
    KIND_MONEY_ADJUSTMENT,
    KIND_RECONCILIATION,
    KIND_MONEY_FOLLOW_UP,
    KIND_COMPANY_WORK_TRACKING_ACTION,
    KIND_QUALIFY_OBSERVATION_ACTION,
    KIND_OUTREACH_LIST_ACTION,
    KIND_DISCOVERY_CAMPAIGN_ACTION,
];

/// Returns `true` for a kind allocated to the Phase 2 business-record contract.
pub fn is_business_record_kind(kind: u32) -> bool {
    BUSINESS_RECORD_KINDS.contains(&kind)
}

/// Returns `true` for relay-authored business heads and conversion receipts.
pub const fn is_business_relay_only_kind(kind: u32) -> bool {
    matches!(
        kind,
        KIND_PARTY_HEAD
            | KIND_CLIENT_HEAD
            | KIND_SERVICE_HEAD
            | KIND_PROPOSAL_HEAD
            | KIND_WORK_ITEM_HEAD
            | KIND_KNOWLEDGE_DOCUMENT_HEAD
            | KIND_KNOWLEDGE_FACT_HEAD
            | KIND_SOCIAL_ACCOUNT_HEAD
            | KIND_CONTENT_CAMPAIGN_HEAD
            | KIND_CONTENT_POST_HEAD
            | KIND_SITE_HEAD
            | KIND_INVOICE_HEAD
            | KIND_PROSPECT_HEAD
            | KIND_MONEY_FOLLOW_UP_HEAD
            | KIND_COMPANY_WORK_TRACKING_HEAD
            | KIND_QUALIFY_OBSERVATION_HEAD
            | KIND_OUTREACH_LIST_HEAD
            | KIND_DISCOVERY_CAMPAIGN_HEAD
            | KIND_PROPOSAL_CONVERSION_RECEIPT
    )
}

/// Returns `true` for member actions that execute through the business broker.
pub const fn is_business_command_kind(kind: u32) -> bool {
    matches!(
        kind,
        KIND_PARTY_ACTION
            | KIND_CLIENT_ACTION
            | KIND_SERVICE_ACTION
            | KIND_PROSPECT_ACTION
            | KIND_WORK_ITEM_ACTION
            | KIND_PROPOSAL_VERSION
            | KIND_PROPOSAL_ACCEPTANCE
            | KIND_DELIVERABLE_VERSION
            | KIND_DELIVERABLE_APPROVAL
            | KIND_INVOICE_VERSION
            | KIND_PAYMENT
            | KIND_MONEY_ADJUSTMENT
            | KIND_MONEY_FOLLOW_UP
            | KIND_COMPANY_WORK_TRACKING_ACTION
            | KIND_QUALIFY_OBSERVATION_ACTION
            | KIND_OUTREACH_LIST_ACTION
            | KIND_DISCOVERY_CAMPAIGN_ACTION
    )
}

/// All registered kind constants — used for duplicate detection and iteration.
pub const ALL_KINDS: &[u32] = &[
    KIND_PROFILE,
    KIND_TEXT_NOTE,
    KIND_CONTACT_LIST,
    KIND_MUTE_LIST,
    KIND_PIN_LIST,
    KIND_NIP65_RELAY_LIST_METADATA,
    KIND_BOOKMARK_LIST,
    KIND_EMOJI_LIST,
    KIND_FOLLOW_SET,
    KIND_BOOKMARK_SET,
    KIND_EMOJI_SET,
    KIND_CHANNEL_METADATA,
    KIND_DELETION,
    KIND_REACTION,
    KIND_GIFT_WRAP,
    KIND_FILE_METADATA,
    KIND_AGENT_PROFILE,
    KIND_AGENT_ENGRAM,
    KIND_EVENT_REMINDER,
    KIND_PERSONA,
    KIND_TEAM,
    KIND_MANAGED_AGENT,
    KIND_TEAM_CATALOG,
    KIND_PRIVATE_MANAGED_AGENT,
    KIND_REPORT,
    KIND_PRODUCT_FEEDBACK,
    KIND_NIP29_PUT_USER,
    KIND_NIP29_REMOVE_USER,
    KIND_NIP29_EDIT_METADATA,
    KIND_NIP29_DELETE_EVENT,
    KIND_NIP29_CREATE_GROUP,
    KIND_NIP29_DELETE_GROUP,
    KIND_NIP29_CREATE_INVITE,
    KIND_NIP29_JOIN_REQUEST,
    KIND_NIP29_LEAVE_REQUEST,
    KIND_MODERATION_BAN,
    KIND_MODERATION_UNBAN,
    KIND_MODERATION_TIMEOUT,
    KIND_MODERATION_UNTIMEOUT,
    KIND_MODERATION_RESOLVE_REPORT,
    RELAY_ADMIN_ADD_MEMBER,
    RELAY_ADMIN_REMOVE_MEMBER,
    RELAY_ADMIN_CHANGE_ROLE,
    RELAY_ADMIN_SET_WORKSPACE_PROFILE,
    KIND_NIP43_MEMBERSHIP_LIST,
    KIND_NIP43_MEMBER_ADDED,
    KIND_NIP43_MEMBER_REMOVED,
    KIND_NIP43_LEAVE_REQUEST,
    KIND_IA_ARCHIVE_REQUEST,
    KIND_IA_UNARCHIVE_REQUEST,
    KIND_IA_ARCHIVED,
    KIND_IA_UNARCHIVED,
    KIND_IA_ARCHIVED_LIST,
    KIND_NIP29_GROUP_METADATA,
    KIND_NIP29_GROUP_ADMINS,
    KIND_NIP29_GROUP_MEMBERS,
    KIND_NIP29_GROUP_ROLES,
    KIND_THREAD_SUMMARY,
    KIND_WINDOW_BOUNDS,
    KIND_PRESENCE_UPDATE,
    KIND_TYPING_INDICATOR,
    KIND_HUDDLE_REACTION,
    KIND_BLOSSOM_AUTH,
    KIND_PAIRING,
    KIND_AGENT_OBSERVER_FRAME,
    KIND_HTTP_AUTH,
    KIND_STREAM_MESSAGE,
    KIND_STREAM_MESSAGE_V2,
    KIND_STREAM_MESSAGE_EDIT,
    KIND_STREAM_MESSAGE_PINNED,
    KIND_STREAM_MESSAGE_BOOKMARKED,
    KIND_STREAM_MESSAGE_SCHEDULED,
    KIND_STREAM_REMINDER,
    KIND_STREAM_MESSAGE_DIFF,
    KIND_CANVAS,
    KIND_SYSTEM_MESSAGE,
    KIND_CHANNEL_SUMMARY,
    KIND_PRESENCE_SNAPSHOT,
    KIND_DM_VISIBILITY,
    KIND_DM_OPEN,
    KIND_DM_ADD_MEMBER,
    KIND_DM_HIDE,
    KIND_DM_CREATED,
    KIND_JOB_REQUEST,
    KIND_JOB_ACCEPTED,
    KIND_JOB_PROGRESS,
    KIND_JOB_RESULT,
    KIND_JOB_CANCEL,
    KIND_JOB_ERROR,
    KIND_MEMBER_ADDED_NOTIFICATION,
    KIND_MEMBER_REMOVED_NOTIFICATION,
    KIND_AGENT_TURN_METRIC,
    KIND_WORKFLOW_DEF,
    KIND_WORKFLOW_DRAFT,
    KIND_LONG_FORM,
    KIND_USER_STATUS,
    KIND_READ_STATE,
    KIND_FORUM_POST,
    KIND_FORUM_VOTE,
    KIND_FORUM_COMMENT,
    KIND_WORKFLOW_TRIGGER,
    KIND_WORKFLOW_STATUS,
    KIND_APPROVAL_GRANT,
    KIND_APPROVAL_DENY,
    KIND_WORKFLOW_TRIGGERED,
    KIND_WORKFLOW_STEP_STARTED,
    KIND_WORKFLOW_STEP_COMPLETED,
    KIND_WORKFLOW_STEP_FAILED,
    KIND_WORKFLOW_COMPLETED,
    KIND_WORKFLOW_FAILED,
    KIND_WORKFLOW_CANCELLED,
    KIND_WORKFLOW_APPROVAL_REQUESTED,
    KIND_WORKFLOW_APPROVAL_GRANTED,
    KIND_WORKFLOW_APPROVAL_DENIED,
    KIND_AUDIT_ENTRY,
    KIND_HUDDLE_STARTED,
    KIND_HUDDLE_PARTICIPANT_JOINED,
    KIND_HUDDLE_PARTICIPANT_LEFT,
    KIND_HUDDLE_ENDED,
    KIND_HUDDLE_LIVENESS,
    KIND_HUDDLE_GUIDELINES,
    KIND_MEDIA_UPLOAD,
    KIND_GIT_REPO_ANNOUNCEMENT,
    KIND_GIT_REPO_STATE,
    KIND_GIT_PATCH,
    KIND_GIT_PULL_REQUEST,
    KIND_GIT_PR_UPDATE,
    KIND_GIT_ISSUE,
    KIND_GIT_STATUS_OPEN,
    KIND_GIT_STATUS_MERGED,
    KIND_GIT_STATUS_CLOSED,
    KIND_GIT_STATUS_DRAFT,
    KIND_PROJECT,
    KIND_PARTY_HEAD,
    KIND_CLIENT_HEAD,
    KIND_SERVICE_HEAD,
    KIND_PROPOSAL_HEAD,
    KIND_WORK_ITEM_HEAD,
    KIND_KNOWLEDGE_DOCUMENT_HEAD,
    KIND_KNOWLEDGE_FACT_HEAD,
    KIND_SOCIAL_ACCOUNT_HEAD,
    KIND_CONTENT_CAMPAIGN_HEAD,
    KIND_CONTENT_POST_HEAD,
    KIND_SITE_HEAD,
    KIND_INVOICE_HEAD,
    KIND_PROSPECT_HEAD,
    KIND_MONEY_FOLLOW_UP_HEAD,
    KIND_COMPANY_WORK_TRACKING_HEAD,
    KIND_PARTY_ACTION,
    KIND_CLIENT_ACTION,
    KIND_SERVICE_ACTION,
    KIND_PROSPECT_ACTION,
    KIND_PROPOSAL_VERSION,
    KIND_PROPOSAL_ACCEPTANCE,
    KIND_PROPOSAL_CONVERSION_RECEIPT,
    KIND_WORK_ITEM_ACTION,
    KIND_DELIVERABLE_VERSION,
    KIND_DELIVERABLE_APPROVAL,
    KIND_KNOWLEDGE_DOCUMENT_VERSION,
    KIND_KNOWLEDGE_FACT_VERSION,
    KIND_KNOWLEDGE_ACCESS_CHANGE,
    KIND_SOCIAL_ACCOUNT_AUTHORIZATION,
    KIND_CONTENT_CAMPAIGN_ACTION,
    KIND_CONTENT_POST_VERSION,
    KIND_CONTENT_FEEDBACK,
    KIND_CONTENT_APPROVAL,
    KIND_PUBLISHING_INTENT,
    KIND_PUBLISHING_RECEIPT,
    KIND_SOCIAL_INBOX_ACTION,
    KIND_SOURCED_REPORT_SNAPSHOT,
    KIND_SITE_VERSION,
    KIND_SITE_BUILD,
    KIND_SITE_DEPLOYMENT,
    KIND_SITE_DOMAIN,
    KIND_SITE_ENQUIRY,
    KIND_INVOICE_VERSION,
    KIND_PAYMENT,
    KIND_MONEY_ADJUSTMENT,
    KIND_RECONCILIATION,
    KIND_MONEY_FOLLOW_UP,
    KIND_COMPANY_WORK_TRACKING_ACTION,
    KIND_GOAL_HEAD,
    KIND_ASK_HEAD,
    KIND_MEMBER_POSITION_HEAD,
    KIND_HIRE_HEAD,
    KIND_FACTORY_RUN_HEAD,
    KIND_DUTY_HEAD,
    KIND_LESSON_HEAD,
    KIND_COFOUNDER_HEAD,
    KIND_COMPANY_FUNCTION_HEAD,
    KIND_COMPANY_JOB_HEAD,
    KIND_FACTORY_RUN_ACTION,
    KIND_EMPLOYEE_AI_ALLOWANCE_HEAD,
    KIND_AI_SPEND_RECORD_HEAD,
    KIND_EMPLOYEE_AI_ALLOWANCE_ACTION,
    KIND_AI_SPEND_RECORD_ACTION,
    KIND_GOAL_ACTION,
    KIND_ASK_ACTION,
    KIND_ASK_RESPONSE,
    KIND_TOOL_PERMISSION_HEAD,
    KIND_TOOL_PERMISSION_ACTION,
    KIND_MEMBER_POSITION_ACTION,
    KIND_EMPLOYEE_REVISION_HEAD,
    KIND_EMPLOYEE_REVISION_ACTION,
    KIND_HIRE_ACTION,
    KIND_DUTY_ACTION,
    KIND_LESSON_ACTION,
    KIND_COFOUNDER_ACTION,
    KIND_COMPANY_FUNCTION_ACTION,
    KIND_COMPANY_JOB_ACTION,
    KIND_WORKER_RUN_HEAD,
    KIND_WORKER_RUN_ACTION,
    KIND_COMPANY_ACCESS_HEAD,
    KIND_COMPANY_ACCESS_ACTION,
    KIND_BRIEF_HEAD,
    KIND_BRIEF_ACTION,
    KIND_ONBOARDING_HEAD,
    KIND_ONBOARDING_ACTION,
    KIND_PLAN_HEAD,
    KIND_PLAYBOOK_HEAD,
    KIND_PLAN_ACTION,
    KIND_PLAYBOOK_ACTION,
    KIND_NUMBERS_HEAD,
    KIND_NUMBERS_ACTION,
    KIND_CUSTOMER_HEAD,
    KIND_CUSTOMER_ACTION,
    KIND_PAYMENT_LINK_HEAD,
    KIND_PAYMENT_LINK_ACTION,
    KIND_MONEY_CONNECTION_HEAD,
    KIND_MONEY_CONNECTION_ACTION,
    KIND_COFOUNDER_LEAD_HEAD,
    KIND_QUALIFY_OBSERVATION_HEAD,
    KIND_QUALIFY_OBSERVATION_ACTION,
    KIND_AGENT_PLACEMENT_HEAD,
    KIND_AGENT_PLACEMENT_ACTION,
    KIND_OUTREACH_LIST_HEAD,
    KIND_OUTREACH_LIST_ACTION,
    KIND_DISCOVERY_CAMPAIGN_HEAD,
    KIND_DISCOVERY_CAMPAIGN_ACTION,
    KIND_WHATSAPP_BATCH,
    KIND_WHATSAPP_BATCH_DECISION,
    KIND_WHATSAPP_SEND_REQUEST,
    KIND_WHATSAPP_SETTINGS,
    KIND_WHATSAPP_CONTACT_UPDATE,
    KIND_WHATSAPP_SAFETY_ACTION,
    KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY,
];

/// Returns `true` if `kind` is in the ephemeral range (20000–29999).
pub const fn is_ephemeral(kind: u32) -> bool {
    kind >= EPHEMERAL_KIND_MIN && kind <= EPHEMERAL_KIND_MAX
}

/// Returns `true` if `kind` is replaceable (NIP-01: kinds 0, 3, 41, 10000–19999).
/// NIP-33 parameterized-replaceable kinds (30000–39999) use a different replacement
/// key (includes `d`-tag) and are handled separately via `replace_parameterized_event`.
pub const fn is_replaceable(kind: u32) -> bool {
    matches!(kind, 0 | 3 | KIND_CHANNEL_METADATA | 10000..=19999)
}

/// Returns `true` if `kind` is in the NIP-33 parameterized replaceable range (30000–39999).
///
/// These events are keyed by `(pubkey, kind, d_tag)` — the latest `created_at` wins.
pub const fn is_parameterized_replaceable(kind: u32) -> bool {
    kind >= PARAM_REPLACEABLE_KIND_MIN && kind <= PARAM_REPLACEABLE_KIND_MAX
}

/// Returns `true` if `kind` is a workflow execution event (46001–46012).
/// These must not trigger workflows (prevents infinite loops).
pub const fn is_workflow_execution_kind(kind: u32) -> bool {
    kind >= KIND_WORKFLOW_TRIGGERED && kind <= KIND_WORKFLOW_APPROVAL_DENIED
}

/// Returns `true` if `kind` is a NIP-43 relay membership admin command (9030–9032)
/// or the Buzz workspace-profile admin command (9033).
pub const fn is_relay_admin_kind(kind: u32) -> bool {
    matches!(
        kind,
        RELAY_ADMIN_ADD_MEMBER
            | RELAY_ADMIN_REMOVE_MEMBER
            | RELAY_ADMIN_CHANGE_ROLE
            | RELAY_ADMIN_SET_WORKSPACE_PROFILE
    )
}

/// Returns `true` if `kind` is a NIP-IA identity archival request (9035–9036).
///
/// Only the user-signed *request* kinds are matched. The relay-signed delta and
/// snapshot kinds (8002/8003/13535) are emitted by the relay, never ingested as
/// commands, so they are intentionally excluded.
pub const fn is_identity_archive_request_kind(kind: u32) -> bool {
    matches!(kind, KIND_IA_ARCHIVE_REQUEST | KIND_IA_UNARCHIVE_REQUEST)
}

/// Returns `true` if `kind` is a Buzz command kind that requires transactional execution.
pub const fn is_command_kind(kind: u32) -> bool {
    matches!(
        kind,
        KIND_WORKFLOW_DEF
            | KIND_WORKFLOW_DRAFT
            | KIND_DM_OPEN
            | KIND_DM_ADD_MEMBER
            | KIND_DM_HIDE
            | KIND_WORKFLOW_TRIGGER
            | KIND_WORKFLOW_STATUS
            | KIND_APPROVAL_GRANT
            | KIND_APPROVAL_DENY
            | KIND_PARTY_ACTION
            | KIND_CLIENT_ACTION
            | KIND_SERVICE_ACTION
            | KIND_PROSPECT_ACTION
            | KIND_WORK_ITEM_ACTION
            | KIND_PROPOSAL_VERSION
            | KIND_PROPOSAL_ACCEPTANCE
            | KIND_DELIVERABLE_VERSION
            | KIND_DELIVERABLE_APPROVAL
            | KIND_INVOICE_VERSION
            | KIND_PAYMENT
            | KIND_MONEY_ADJUSTMENT
            | KIND_MONEY_FOLLOW_UP
            | KIND_COMPANY_WORK_TRACKING_ACTION
            | KIND_QUALIFY_OBSERVATION_ACTION
            | KIND_AGENT_PLACEMENT_ACTION
            | KIND_OUTREACH_LIST_ACTION
            | KIND_DISCOVERY_CAMPAIGN_ACTION
            | KIND_GOAL_ACTION
            | KIND_ASK_ACTION
            | KIND_ASK_RESPONSE
            | KIND_SECRET_BINDING_ACTION
            | KIND_TOOL_PERMISSION_ACTION
            | KIND_MEMBER_POSITION_ACTION
            | KIND_HIRE_ACTION
            | KIND_FACTORY_RUN_ACTION
            | KIND_DUTY_ACTION
            | KIND_LESSON_ACTION
            | KIND_COFOUNDER_ACTION
            | KIND_COMPANY_FUNCTION_ACTION
            | KIND_COMPANY_JOB_ACTION
            | KIND_EMPLOYEE_AI_ALLOWANCE_ACTION
            | KIND_AI_SPEND_RECORD_ACTION
            | KIND_WORKER_RUN_ACTION
            | KIND_COMPANY_ACCESS_ACTION
            | KIND_BRIEF_ACTION
            | KIND_ONBOARDING_ACTION
            | KIND_PLAN_ACTION
            | KIND_PLAYBOOK_ACTION
            | KIND_NUMBERS_ACTION
            | KIND_CUSTOMER_ACTION
            | KIND_PAYMENT_LINK_ACTION
            | KIND_MONEY_CONNECTION_ACTION
            | KIND_WHATSAPP_BATCH
            | KIND_WHATSAPP_BATCH_DECISION
            | KIND_WHATSAPP_SEND_REQUEST
            | KIND_WHATSAPP_SETTINGS
            | KIND_WHATSAPP_CONTACT_UPDATE
            | KIND_WHATSAPP_SAFETY_ACTION
            | KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY
    )
}

/// Returns `true` if `kind` may only be authored by the relay.
/// Client submission of these kinds must be rejected.
pub const fn is_relay_only_kind(kind: u32) -> bool {
    matches!(
        kind,
        KIND_NIP43_MEMBERSHIP_LIST
            | KIND_CHANNEL_SUMMARY
            | KIND_PRESENCE_SNAPSHOT
            | KIND_DM_VISIBILITY
            | KIND_THREAD_SUMMARY
            | KIND_WINDOW_BOUNDS
            | KIND_PARTY_HEAD
            | KIND_CLIENT_HEAD
            | KIND_SERVICE_HEAD
            | KIND_PROPOSAL_HEAD
            | KIND_WORK_ITEM_HEAD
            | KIND_KNOWLEDGE_DOCUMENT_HEAD
            | KIND_KNOWLEDGE_FACT_HEAD
            | KIND_SOCIAL_ACCOUNT_HEAD
            | KIND_CONTENT_CAMPAIGN_HEAD
            | KIND_CONTENT_POST_HEAD
            | KIND_SITE_HEAD
            | KIND_INVOICE_HEAD
            | KIND_PROSPECT_HEAD
            | KIND_QUALIFY_OBSERVATION_HEAD
            | KIND_AGENT_PLACEMENT_HEAD
            | KIND_OUTREACH_LIST_HEAD
            | KIND_DISCOVERY_CAMPAIGN_HEAD
            | KIND_MONEY_FOLLOW_UP_HEAD
            | KIND_COMPANY_WORK_TRACKING_HEAD
            | KIND_PROPOSAL_CONVERSION_RECEIPT
            | KIND_GOAL_HEAD
            | KIND_ASK_HEAD
            | KIND_SECRET_BINDING_HEAD
            | KIND_TOOL_PERMISSION_HEAD
            | KIND_MEMBER_POSITION_HEAD
            | KIND_EMPLOYEE_REVISION_HEAD
            | KIND_HIRE_HEAD
            | KIND_FACTORY_RUN_HEAD
            | KIND_DUTY_HEAD
            | KIND_LESSON_HEAD
            | KIND_COFOUNDER_HEAD
            | KIND_COMPANY_FUNCTION_HEAD
            | KIND_COMPANY_JOB_HEAD
            | KIND_EMPLOYEE_AI_ALLOWANCE_HEAD
            | KIND_AI_SPEND_RECORD_HEAD
            | KIND_WORKER_RUN_HEAD
            | KIND_COMPANY_ACCESS_HEAD
            | KIND_BRIEF_HEAD
            | KIND_ONBOARDING_HEAD
            | KIND_PLAN_HEAD
            | KIND_PLAYBOOK_HEAD
            | KIND_NUMBERS_HEAD
            | KIND_CUSTOMER_HEAD
            | KIND_PAYMENT_LINK_HEAD
            | KIND_MONEY_CONNECTION_HEAD
            | KIND_COFOUNDER_LEAD_HEAD
    )
}

/// Extract the kind from a nostr Event as u32.
/// NIP-01 specifies kind as an unsigned integer; u32 covers the full range.
pub fn event_kind_u32(event: &nostr::Event) -> u32 {
    event.kind.as_u16() as u32
}

/// Extract the kind from a nostr Event as i32 (for Postgres INT columns).
/// Safe: all Buzz kinds fit in i32 (max 65535 < i32::MAX).
pub fn event_kind_i32(event: &nostr::Event) -> i32 {
    event.kind.as_u16() as i32
}

// Compile-time: new kinds are in the expected ranges.
const _: () = assert!(is_replaceable(KIND_AGENT_PROFILE)); // 10100 ∈ 10000–19999
const _: () = assert!(is_parameterized_replaceable(KIND_PERSONA)); // 30175 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_TEAM)); // 30176 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_MANAGED_AGENT)); // 30177 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_TEAM_CATALOG)); // 30178 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_PRIVATE_MANAGED_AGENT)); // 30179 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_WORKFLOW_DEF)); // 30620 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_WORKFLOW_DRAFT)); // 30623 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_EVENT_REMINDER)); // 30300 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_DM_VISIBILITY)); // 30622 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_PROJECT)); // 30621 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_THREAD_SUMMARY)); // 39005 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_WINDOW_BOUNDS)); // 39006 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_GOAL_HEAD)); // 30642 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_ASK_HEAD)); // 30643 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_MEMBER_POSITION_HEAD)); // 30648 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_HIRE_HEAD)); // 30650 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_FACTORY_RUN_HEAD)); // 30649 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(
    KIND_COMPANY_WORK_TRACKING_HEAD
)); // 30652 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_EMPLOYEE_REVISION_HEAD)); // 30651 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(
    KIND_EMPLOYEE_AI_ALLOWANCE_HEAD
)); // 30653 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_AI_SPEND_RECORD_HEAD)); // 30654 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_TOOL_PERMISSION_HEAD)); // 30646 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_COFOUNDER_HEAD)); // 30670 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_COMPANY_FUNCTION_HEAD)); // 30671 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_COMPANY_JOB_HEAD)); // 30690 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_PROSPECT_HEAD)); // 30644 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_MONEY_FOLLOW_UP_HEAD)); // 30645 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_WORKER_RUN_HEAD)); // 30672 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_COMPANY_ACCESS_HEAD)); // 30676 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_BRIEF_HEAD)); // 30674 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_ONBOARDING_HEAD)); // 30675 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_PLAN_HEAD)); // 30673 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_PLAYBOOK_HEAD)); // 30677 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_NUMBERS_HEAD)); // 30678 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_CUSTOMER_HEAD)); // 30679 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_PAYMENT_LINK_HEAD)); // 30686 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_MONEY_CONNECTION_HEAD)); // 30687 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_COFOUNDER_LEAD_HEAD)); // 30680 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_QUALIFY_OBSERVATION_HEAD)); // 30681 in 30000..=39999
const _: () = assert!(is_parameterized_replaceable(KIND_AGENT_PLACEMENT_HEAD)); // 30682 in 30000..=39999
const _: () = assert!(is_parameterized_replaceable(KIND_OUTREACH_LIST_HEAD)); // 30684 ∈ 30000–39999
const _: () = assert!(is_parameterized_replaceable(KIND_DISCOVERY_CAMPAIGN_HEAD)); // 30685 ∈ 30000–39999

// Compile-time: WhatsApp outreach kinds stay inside their reserved action block.
const _: () = assert!(
    KIND_WHATSAPP_BATCH >= 47048
        && KIND_WHATSAPP_BATCH_DECISION >= 47048
        && KIND_WHATSAPP_SEND_REQUEST >= 47048
        && KIND_WHATSAPP_SETTINGS >= 47048
        && KIND_WHATSAPP_CONTACT_UPDATE >= 47048
        && KIND_WHATSAPP_SAFETY_ACTION >= 47048
        && KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY >= 47048
        && KIND_WHATSAPP_BATCH <= 47055
        && KIND_WHATSAPP_BATCH_DECISION <= 47055
        && KIND_WHATSAPP_SEND_REQUEST <= 47055
        && KIND_WHATSAPP_SETTINGS <= 47055
        && KIND_WHATSAPP_CONTACT_UPDATE <= 47055
        && KIND_WHATSAPP_SAFETY_ACTION <= 47055
        && KIND_WHATSAPP_UNKNOWN_SEND_RECOVERY <= 47055
);

// Compile-time: NIP-34 parameterized replaceable kinds are in the correct range.
const _: () = assert!(
    KIND_GIT_REPO_ANNOUNCEMENT >= PARAM_REPLACEABLE_KIND_MIN
        && KIND_GIT_REPO_ANNOUNCEMENT <= PARAM_REPLACEABLE_KIND_MAX
);
const _: () = assert!(
    KIND_GIT_REPO_STATE >= PARAM_REPLACEABLE_KIND_MIN
        && KIND_GIT_REPO_STATE <= PARAM_REPLACEABLE_KIND_MAX
);

// Compile-time: all Buzz kind constants fit in nostr's u16-backed Kind.
const _: () = assert!(KIND_AUTH <= u16::MAX as u32);
const _: () = assert!(KIND_CANVAS <= u16::MAX as u32);
const _: () = assert!(KIND_HUDDLE_GUIDELINES <= u16::MAX as u32);
const _: () = assert!(EPHEMERAL_KIND_MIN < EPHEMERAL_KIND_MAX);
// Compile-time: KIND_AGENT_TURN_METRIC is a regular stored kind (not ephemeral, not replaceable).
const _: () = assert!(!is_ephemeral(KIND_AGENT_TURN_METRIC));
const _: () = assert!(!is_replaceable(KIND_AGENT_TURN_METRIC));
const _: () = assert!(!is_parameterized_replaceable(KIND_AGENT_TURN_METRIC));
const _: () = assert!(KIND_AGENT_TURN_METRIC <= u16::MAX as u32);
// Moderation kinds fit u16 and are neither replaceable nor ephemeral:
// 1984 is a regular event (persisted to the queue, never fanned out);
// 9040–9044 are direct commands (executed, never stored).
const _: () = assert!(KIND_REPORT <= u16::MAX as u32);
const _: () = assert!(KIND_MODERATION_RESOLVE_REPORT <= u16::MAX as u32);
const _: () = assert!(!is_ephemeral(KIND_REPORT));
const _: () = assert!(is_moderation_command_kind(KIND_MODERATION_BAN));
const _: () = assert!(is_moderation_command_kind(KIND_MODERATION_RESOLVE_REPORT));
const _: () = assert!(!is_moderation_command_kind(KIND_REPORT));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_duplicate_kind_values() {
        let mut seen = std::collections::HashSet::new();
        for &k in ALL_KINDS {
            assert!(seen.insert(k), "duplicate kind value: {k}");
        }
    }

    #[test]
    fn nip43_membership_snapshot_is_relay_only() {
        assert!(is_relay_only_kind(KIND_NIP43_MEMBERSHIP_LIST));
        assert!(!is_relay_only_kind(KIND_NIP43_LEAVE_REQUEST));
    }

    #[test]
    fn money_kinds_are_registered_with_write_authority() {
        for kind in [
            KIND_INVOICE_VERSION,
            KIND_PAYMENT,
            KIND_MONEY_ADJUSTMENT,
            KIND_MONEY_FOLLOW_UP,
        ] {
            assert!(is_business_record_kind(kind));
            assert!(is_business_command_kind(kind));
            assert!(!is_relay_only_kind(kind));
        }
        assert!(is_business_record_kind(KIND_MONEY_FOLLOW_UP_HEAD));
        assert!(is_business_relay_only_kind(KIND_MONEY_FOLLOW_UP_HEAD));
        assert!(is_relay_only_kind(KIND_MONEY_FOLLOW_UP_HEAD));
    }

    #[test]
    fn outreach_list_and_campaign_kinds_have_expected_write_authority() {
        assert_eq!(KIND_OUTREACH_LIST_HEAD, 30684);
        assert_eq!(KIND_OUTREACH_LIST_ACTION, 47075);
        assert_eq!(KIND_DISCOVERY_CAMPAIGN_HEAD, 30685);
        assert_eq!(KIND_DISCOVERY_CAMPAIGN_ACTION, 47076);
        for head in [KIND_OUTREACH_LIST_HEAD, KIND_DISCOVERY_CAMPAIGN_HEAD] {
            assert!(is_business_record_kind(head));
            assert!(is_business_relay_only_kind(head));
            assert!(is_relay_only_kind(head));
            assert!(!is_command_kind(head));
        }
        for action in [KIND_OUTREACH_LIST_ACTION, KIND_DISCOVERY_CAMPAIGN_ACTION] {
            assert!(is_business_record_kind(action));
            assert!(is_business_command_kind(action));
            assert!(is_command_kind(action));
            assert!(!is_relay_only_kind(action));
        }
    }

    #[test]
    fn qualification_kinds_have_expected_write_authority() {
        assert_eq!(KIND_QUALIFY_OBSERVATION_HEAD, 30681);
        assert_eq!(KIND_QUALIFY_OBSERVATION_ACTION, 47070);
        assert!(is_business_record_kind(KIND_QUALIFY_OBSERVATION_HEAD));
        assert!(is_business_relay_only_kind(KIND_QUALIFY_OBSERVATION_HEAD));
        assert!(is_relay_only_kind(KIND_QUALIFY_OBSERVATION_HEAD));
        assert!(!is_command_kind(KIND_QUALIFY_OBSERVATION_HEAD));
        assert!(is_business_record_kind(KIND_QUALIFY_OBSERVATION_ACTION));
        assert!(is_business_command_kind(KIND_QUALIFY_OBSERVATION_ACTION));
        assert!(is_command_kind(KIND_QUALIFY_OBSERVATION_ACTION));
        assert!(!is_relay_only_kind(KIND_QUALIFY_OBSERVATION_ACTION));
    }

    /// The removed "Use this Mac" kinds keep their numbers so nothing reuses them,
    /// and are no longer registered kinds.
    #[test]
    fn removed_mac_hands_kinds_keep_their_numbers_and_are_not_registered() {
        assert_eq!(KIND_MAC_HANDS_REQUEST, 24210);
        assert_eq!(KIND_MAC_HANDS_RESPONSE, 24211);
        assert_eq!(KIND_MAC_HANDS_HEARTBEAT, 24212);
        assert_eq!(KIND_MAC_WAIT_PREFS, 30683);
        for kind in [24210, 24211, 24212] {
            assert!(is_removed_mac_hands_kind(kind));
            assert!(!ALL_KINDS.contains(&kind), "kind {kind} is not registered");
            assert!(!P_GATED_KINDS.contains(&kind));
        }
        assert!(!ALL_KINDS.contains(&KIND_MAC_WAIT_PREFS));
        assert!(!is_removed_mac_hands_kind(KIND_AGENT_OBSERVER_FRAME));
        assert!(!is_removed_mac_hands_kind(KIND_MAC_WAIT_PREFS));
    }

    #[test]
    fn agent_placement_kinds_have_expected_write_authority() {
        assert_eq!(KIND_AGENT_PLACEMENT_HEAD, 30682);
        assert_eq!(KIND_AGENT_PLACEMENT_ACTION, 47071);
        assert!(is_relay_only_kind(KIND_AGENT_PLACEMENT_HEAD));
        assert!(!is_command_kind(KIND_AGENT_PLACEMENT_HEAD));
        assert!(is_command_kind(KIND_AGENT_PLACEMENT_ACTION));
        assert!(!is_relay_only_kind(KIND_AGENT_PLACEMENT_ACTION));
        // Placement is per agent, not a company or business record.
        assert!(!COMPANY_RECORD_KINDS.contains(&KIND_AGENT_PLACEMENT_HEAD));
        assert!(!is_business_record_kind(KIND_AGENT_PLACEMENT_HEAD));
        assert!(ALL_KINDS.contains(&KIND_AGENT_PLACEMENT_HEAD));
        assert!(ALL_KINDS.contains(&KIND_AGENT_PLACEMENT_ACTION));
    }

    #[test]
    fn company_work_tracking_kinds_have_expected_write_authority() {
        assert!(is_business_record_kind(KIND_COMPANY_WORK_TRACKING_HEAD));
        assert!(is_business_relay_only_kind(KIND_COMPANY_WORK_TRACKING_HEAD));
        assert!(is_relay_only_kind(KIND_COMPANY_WORK_TRACKING_HEAD));
        assert!(is_business_record_kind(KIND_COMPANY_WORK_TRACKING_ACTION));
        assert!(is_business_command_kind(KIND_COMPANY_WORK_TRACKING_ACTION));
        assert!(is_command_kind(KIND_COMPANY_WORK_TRACKING_ACTION));
        assert!(!is_relay_only_kind(KIND_COMPANY_WORK_TRACKING_ACTION));
    }

    #[test]
    fn duty_and_lesson_kinds_have_expected_write_authority() {
        for (head, action) in [
            (KIND_DUTY_HEAD, KIND_DUTY_ACTION),
            (KIND_LESSON_HEAD, KIND_LESSON_ACTION),
            (KIND_COFOUNDER_HEAD, KIND_COFOUNDER_ACTION),
            (KIND_COMPANY_FUNCTION_HEAD, KIND_COMPANY_FUNCTION_ACTION),
            (KIND_COMPANY_JOB_HEAD, KIND_COMPANY_JOB_ACTION),
            (KIND_COMPANY_ACCESS_HEAD, KIND_COMPANY_ACCESS_ACTION),
            (KIND_BRIEF_HEAD, KIND_BRIEF_ACTION),
            (KIND_ONBOARDING_HEAD, KIND_ONBOARDING_ACTION),
        ] {
            assert!(COMPANY_RECORD_KINDS.contains(&head));
            assert!(COMPANY_RECORD_KINDS.contains(&action));
            assert!(is_company_global_kind(head));
            assert!(is_company_global_kind(action));
            assert!(is_relay_only_kind(head));
            assert!(is_company_command_kind(action));
            assert!(is_command_kind(action));
            assert!(!is_relay_only_kind(action));
        }
    }

    #[test]
    fn company_job_kinds_use_the_free_pair_after_cloud_and_money_rails() {
        assert_eq!(KIND_COMPANY_JOB_HEAD, 30690);
        assert_eq!(KIND_COMPANY_JOB_ACTION, 47080);
        assert!(is_parameterized_replaceable(KIND_COMPANY_JOB_HEAD));
        assert!(is_company_command_kind(KIND_COMPANY_JOB_ACTION));
    }

    #[test]
    fn worker_run_kinds_have_expected_write_authority() {
        assert!(COMPANY_RECORD_KINDS.contains(&KIND_WORKER_RUN_HEAD));
        assert!(COMPANY_RECORD_KINDS.contains(&KIND_WORKER_RUN_ACTION));
        assert!(is_company_global_kind(KIND_WORKER_RUN_HEAD));
        assert!(is_company_global_kind(KIND_WORKER_RUN_ACTION));
        assert!(is_relay_only_kind(KIND_WORKER_RUN_HEAD));
        assert!(is_company_command_kind(KIND_WORKER_RUN_ACTION));
        assert!(is_command_kind(KIND_WORKER_RUN_ACTION));
        assert!(!is_relay_only_kind(KIND_WORKER_RUN_ACTION));
        assert!(!is_company_command_kind(KIND_WORKER_RUN_HEAD));
    }

    #[test]
    fn plan_kinds_have_expected_write_authority() {
        assert!(COMPANY_RECORD_KINDS.contains(&KIND_PLAN_HEAD));
        assert!(COMPANY_RECORD_KINDS.contains(&KIND_PLAN_ACTION));
        assert!(is_company_global_kind(KIND_PLAN_HEAD));
        assert!(is_company_global_kind(KIND_PLAN_ACTION));
        assert!(is_relay_only_kind(KIND_PLAN_HEAD));
        assert!(is_company_command_kind(KIND_PLAN_ACTION));
        assert!(is_command_kind(KIND_PLAN_ACTION));
        assert!(!is_relay_only_kind(KIND_PLAN_ACTION));
        assert!(!is_company_command_kind(KIND_PLAN_HEAD));
        assert!((30670..=30679).contains(&KIND_PLAN_HEAD));
        assert!((47060..=47069).contains(&KIND_PLAN_ACTION));
    }

    #[test]
    fn playbook_kinds_have_expected_write_authority() {
        assert!(COMPANY_RECORD_KINDS.contains(&KIND_PLAYBOOK_HEAD));
        assert!(COMPANY_RECORD_KINDS.contains(&KIND_PLAYBOOK_ACTION));
        assert!(is_company_global_kind(KIND_PLAYBOOK_HEAD));
        assert!(is_company_global_kind(KIND_PLAYBOOK_ACTION));
        assert!(is_relay_only_kind(KIND_PLAYBOOK_HEAD));
        assert!(is_company_command_kind(KIND_PLAYBOOK_ACTION));
        assert!(is_command_kind(KIND_PLAYBOOK_ACTION));
        assert!(!is_relay_only_kind(KIND_PLAYBOOK_ACTION));
        assert!(!is_company_command_kind(KIND_PLAYBOOK_HEAD));
        assert_eq!(KIND_PLAYBOOK_HEAD, 30677);
        assert_eq!(KIND_PLAYBOOK_ACTION, 47067);
        assert!((30670..=30679).contains(&KIND_PLAYBOOK_HEAD));
        assert!((47060..=47069).contains(&KIND_PLAYBOOK_ACTION));
    }

    #[test]
    fn numbers_kinds_have_expected_write_authority() {
        assert!(COMPANY_RECORD_KINDS.contains(&KIND_NUMBERS_HEAD));
        assert!(COMPANY_RECORD_KINDS.contains(&KIND_NUMBERS_ACTION));
        assert!(is_company_global_kind(KIND_NUMBERS_HEAD));
        assert!(is_company_global_kind(KIND_NUMBERS_ACTION));
        assert!(is_relay_only_kind(KIND_NUMBERS_HEAD));
        assert!(is_company_command_kind(KIND_NUMBERS_ACTION));
        assert!(is_command_kind(KIND_NUMBERS_ACTION));
        assert!(!is_relay_only_kind(KIND_NUMBERS_ACTION));
        assert!(!is_company_command_kind(KIND_NUMBERS_HEAD));
        assert_eq!(KIND_NUMBERS_HEAD, 30678);
        assert_eq!(KIND_NUMBERS_ACTION, 47068);
    }

    #[test]
    fn cofounder_lead_kind_is_relay_only_and_has_no_member_action() {
        assert!(COMPANY_RECORD_KINDS.contains(&KIND_COFOUNDER_LEAD_HEAD));
        assert!(is_company_global_kind(KIND_COFOUNDER_LEAD_HEAD));
        assert!(is_relay_only_kind(KIND_COFOUNDER_LEAD_HEAD));
        assert!(!is_company_command_kind(KIND_COFOUNDER_LEAD_HEAD));
        assert!(!is_command_kind(KIND_COFOUNDER_LEAD_HEAD));
        assert_eq!(KIND_COFOUNDER_LEAD_HEAD, 30680);
    }

    #[test]
    fn customer_kinds_have_expected_write_authority() {
        assert!(COMPANY_RECORD_KINDS.contains(&KIND_CUSTOMER_HEAD));
        assert!(COMPANY_RECORD_KINDS.contains(&KIND_CUSTOMER_ACTION));
        assert!(is_company_global_kind(KIND_CUSTOMER_HEAD));
        assert!(is_company_global_kind(KIND_CUSTOMER_ACTION));
        assert!(is_relay_only_kind(KIND_CUSTOMER_HEAD));
        assert!(is_company_command_kind(KIND_CUSTOMER_ACTION));
        assert!(is_command_kind(KIND_CUSTOMER_ACTION));
        assert!(!is_relay_only_kind(KIND_CUSTOMER_ACTION));
        assert!(!is_company_command_kind(KIND_CUSTOMER_HEAD));
        assert_eq!(KIND_CUSTOMER_HEAD, 30679);
        assert_eq!(KIND_CUSTOMER_ACTION, 47069);
        assert!((30670..=30679).contains(&KIND_CUSTOMER_HEAD));
        assert!((47060..=47069).contains(&KIND_CUSTOMER_ACTION));
    }

    #[test]
    fn money_rails_kinds_have_expected_write_authority() {
        for head in [KIND_PAYMENT_LINK_HEAD, KIND_MONEY_CONNECTION_HEAD] {
            assert!(COMPANY_RECORD_KINDS.contains(&head));
            assert!(is_company_global_kind(head));
            assert!(is_relay_only_kind(head));
            assert!(!is_company_command_kind(head));
            assert!((30686..=30689).contains(&head));
        }
        for action in [KIND_PAYMENT_LINK_ACTION, KIND_MONEY_CONNECTION_ACTION] {
            assert!(COMPANY_RECORD_KINDS.contains(&action));
            assert!(is_company_global_kind(action));
            assert!(is_company_command_kind(action));
            assert!(is_command_kind(action));
            assert!(!is_relay_only_kind(action));
            assert!((47077..=47079).contains(&action));
        }
        assert_eq!(KIND_PAYMENT_LINK_HEAD, 30686);
        assert_eq!(KIND_PAYMENT_LINK_ACTION, 47077);
        assert_eq!(KIND_MONEY_CONNECTION_HEAD, 30687);
        assert_eq!(KIND_MONEY_CONNECTION_ACTION, 47078);
    }

    #[test]
    fn employee_spend_actions_are_transactional_company_commands() {
        for kind in [
            KIND_EMPLOYEE_AI_ALLOWANCE_ACTION,
            KIND_AI_SPEND_RECORD_ACTION,
        ] {
            assert!(is_company_command_kind(kind));
            assert!(is_command_kind(kind));
            assert!(is_company_global_kind(kind));
            assert!(!is_relay_only_kind(kind));
        }
    }

    #[test]
    fn parameterized_replaceable_range() {
        assert!(!is_parameterized_replaceable(29999));
        assert!(is_parameterized_replaceable(30000));
        assert!(is_parameterized_replaceable(30023)); // NIP-23 long-form
        assert!(is_parameterized_replaceable(39000)); // NIP-29 group metadata
        assert!(is_parameterized_replaceable(39999));
        assert!(!is_parameterized_replaceable(40000));
    }

    #[test]
    fn replaceable_and_parameterized_are_disjoint() {
        for kind in 0..=65535u32 {
            assert!(
                !(is_replaceable(kind) && is_parameterized_replaceable(kind)),
                "kind {kind} is both replaceable and parameterized replaceable"
            );
        }
    }

    // ── event_is_shared / is_unshared_gated_event ────────────────────────

    fn make_event_of_kind(kind: u32, tags: &[&[&str]]) -> nostr::Event {
        use nostr::{EventBuilder, Keys, Kind, Tag};
        let keys = Keys::generate();
        let tag_vec: Vec<Tag> = tags
            .iter()
            .map(|parts| Tag::parse(parts.iter().copied()).unwrap())
            .collect();
        EventBuilder::new(Kind::Custom(kind as u16), "")
            .tags(tag_vec)
            .sign_with_keys(&keys)
            .unwrap()
    }

    fn make_persona_event(tags: &[&[&str]]) -> nostr::Event {
        make_event_of_kind(KIND_PERSONA, tags)
    }

    #[test]
    fn event_is_shared_true_tag() {
        let ev = make_persona_event(&[&["d", "my-agent"], &["shared", "true"]]);
        assert!(event_is_shared(&ev));
    }

    #[test]
    fn event_is_shared_no_tag() {
        let ev = make_persona_event(&[&["d", "my-agent"]]);
        assert!(!event_is_shared(&ev));
    }

    #[test]
    fn event_is_shared_wrong_value() {
        let ev = make_persona_event(&[&["d", "my-agent"], &["shared", "false"]]);
        assert!(!event_is_shared(&ev));
    }

    #[test]
    fn event_is_shared_duplicate_shared_tags() {
        // Two ["shared","true"] tags → ambiguous; not considered shared.
        let ev =
            make_persona_event(&[&["d", "my-agent"], &["shared", "true"], &["shared", "true"]]);
        assert!(!event_is_shared(&ev));
    }

    #[test]
    fn event_is_shared_three_element_tag_not_shared() {
        // ["shared","true","extra"] — three elements — must NOT be treated as shared.
        // The helper fails closed on any non-exact shape independently of ingest guarantees.
        let ev = make_persona_event(&[&["d", "my-agent"], &["shared", "true", "extra"]]);
        assert!(!event_is_shared(&ev));
    }

    #[test]
    fn event_is_shared_one_element_tag_not_shared() {
        // ["shared"] — only one element — not shared (fails the == 2 check).
        let ev = make_persona_event(&[&["d", "my-agent"], &["shared"]]);
        assert!(!event_is_shared(&ev));
    }

    #[test]
    fn is_unshared_gated_event_author_always_allowed() {
        // Even without a shared tag the event author should not be blocked.
        use nostr::{EventBuilder, Keys, Kind, Tag};
        let keys = Keys::generate();
        let ev = EventBuilder::new(Kind::Custom(KIND_PERSONA as u16), "")
            .tags(vec![Tag::parse(["d", "my-agent"]).unwrap()])
            .sign_with_keys(&keys)
            .unwrap();
        let author_bytes = keys.public_key().to_bytes();
        assert!(!is_unshared_gated_event(&ev, &author_bytes));
    }

    #[test]
    fn is_unshared_gated_event_foreign_no_tag() {
        let ev = make_persona_event(&[&["d", "my-agent"]]);
        let foreign = [0u8; 32];
        assert!(is_unshared_gated_event(&ev, &foreign));
    }

    #[test]
    fn is_unshared_gated_event_foreign_shared_tag() {
        let ev = make_persona_event(&[&["d", "my-agent"], &["shared", "true"]]);
        let foreign = [0u8; 32];
        assert!(!is_unshared_gated_event(&ev, &foreign));
    }

    #[test]
    fn is_unshared_gated_event_ungated_kind_passthrough() {
        use nostr::{EventBuilder, Keys, Kind};
        let keys = Keys::generate();
        let ev = EventBuilder::new(Kind::Custom(KIND_TEAM as u16), "")
            .sign_with_keys(&keys)
            .unwrap();
        let foreign = [0u8; 32];
        // Kinds outside SHARED_GATED_KINDS are never blocked by this gate.
        assert!(!is_unshared_gated_event(&ev, &foreign));
    }

    #[test]
    fn is_unshared_gated_event_team_catalog_foreign_no_tag() {
        // The gate must cover 30178 identically to 30175 — an unshared team
        // catalog projection is author-only.
        let ev = make_event_of_kind(KIND_TEAM_CATALOG, &[&["d", "team-1"]]);
        let foreign = [0u8; 32];
        assert!(is_unshared_gated_event(&ev, &foreign));
    }

    #[test]
    fn is_unshared_gated_event_team_catalog_foreign_shared_tag() {
        let ev = make_event_of_kind(KIND_TEAM_CATALOG, &[&["d", "team-1"], &["shared", "true"]]);
        let foreign = [0u8; 32];
        assert!(!is_unshared_gated_event(&ev, &foreign));
    }

    #[test]
    fn is_unshared_gated_event_team_catalog_author_always_allowed() {
        use nostr::{EventBuilder, Keys, Kind, Tag};
        let keys = Keys::generate();
        let ev = EventBuilder::new(Kind::Custom(KIND_TEAM_CATALOG as u16), "")
            .tags(vec![Tag::parse(["d", "team-1"]).unwrap()])
            .sign_with_keys(&keys)
            .unwrap();
        let author_bytes = keys.public_key().to_bytes();
        assert!(!is_unshared_gated_event(&ev, &author_bytes));
    }

    #[test]
    fn is_unshared_gated_event_team_catalog_malformed_shared_tag_fails_closed() {
        // A three-element `shared` tag can never be stored (ingest rejects it),
        // but the read gate must independently treat it as NOT shared.
        let ev = make_event_of_kind(
            KIND_TEAM_CATALOG,
            &[&["d", "team-1"], &["shared", "true", "extra"]],
        );
        let foreign = [0u8; 32];
        assert!(is_unshared_gated_event(&ev, &foreign));
    }

    #[test]
    fn shared_gated_kinds_membership() {
        assert!(is_shared_gated_kind(KIND_PERSONA));
        assert!(is_shared_gated_kind(KIND_TEAM_CATALOG));
        // 30176 has owner-private semantics, not catalog opt-in semantics: its
        // writers never emit `shared`, so gating it here would hide every team
        // from its own delegated readers.
        assert!(!is_shared_gated_kind(KIND_TEAM));
        assert!(!is_shared_gated_kind(KIND_MANAGED_AGENT));
    }
}
