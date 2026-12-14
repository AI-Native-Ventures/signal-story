-- Buzz initial Postgres schema — multi-tenant.
--
-- Source of truth for fresh database setup. This is a clean, from-scratch
-- schema in which `community_id` is a first-class, server-resolved key on
-- every tenant-scoped row. It is NOT additive over the single-community
-- schema; the rewrite replaces it. Existing single-community deployments
-- migrate via the documented backfill migration (0002), which assigns all
-- pre-existing rows to one default community.
--
-- The governing contract is docs/multi-tenant-conformance.md. Every table
-- below cites the conformance surface it implements. The invariant behind the
-- whole schema (conformance "row zero"): a request's community is resolved
-- from the connection host by the server, never supplied by the client, and
-- every scoped row carries that immutable `community_id`.
--
-- Migration-lint obligations enforced by the Lane 0 lint harness:
--   1. Every tenant-scoped table has `community_id NOT NULL`.
--   2. No UNIQUE / PRIMARY KEY / FK on a scoped table is observable across
--      communities: each leads with `community_id` (or, for child rows whose
--      parent already pins the community, joins carry the community tuple).
--   3. `channels.community_id` is immutable (trigger below; no UPDATE path).
--   4. Operator-global tables are named in the explicit allowlist, not implied.

CREATE EXTENSION IF NOT EXISTS pgcrypto;

-- ── Custom types ──────────────────────────────────────────────────────────────

CREATE TYPE channel_type AS ENUM ('stream', 'forum', 'dm', 'workflow');
CREATE TYPE channel_visibility AS ENUM ('open', 'private');
CREATE TYPE member_role AS ENUM ('owner', 'admin', 'member', 'guest', 'bot');
CREATE TYPE workflow_status AS ENUM ('active', 'disabled', 'archived');
CREATE TYPE run_status AS ENUM ('pending', 'running', 'waiting_approval', 'waiting_agent', 'completed', 'failed', 'cancelled', 'timed_out');
CREATE TYPE approval_status AS ENUM ('pending', 'granted', 'denied', 'expired');
CREATE TYPE workflow_agent_wait_status AS ENUM ('pending', 'completed', 'timed_out', 'failed');
CREATE TYPE delivery_method AS ENUM ('webhook', 'websocket');
CREATE TYPE subscription_status AS ENUM ('active', 'paused', 'deleted');
CREATE TYPE pause_reason AS ENUM ('user', 'system', 'rate_limit');
CREATE TYPE channel_add_policy AS ENUM ('anyone', 'owner_only', 'nobody');

-- ── Communities ───────────────────────────────────────────────────────────────
-- Conformance: row zero (host binding). The host map. `resolve_host(host)`
-- reads exactly one row here to mint the request's TenantContext. This table
-- is OPERATOR-GLOBAL: it is the registry of tenants, not itself tenant-scoped,
-- so it carries no `community_id` of its own (its `id` IS the community key).
-- Listed in the lint allowlist as operator-global.
--
-- Host normalization (Lane 0 contract): `host` is stored already-normalized —
-- ASCII-lowercased, trailing dot stripped, default port omitted. The UNIQUE is
-- on `lower(host)` belt-and-suspenders so `Relay.Example` and `relay.example`
-- can never become two tenants even if a writer forgets to normalize.
-- `resolve_host()` (buzz-core) applies the identical normalization before
-- lookup, so resolution and storage agree by construction.

CREATE TABLE communities (
    id              UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    host            VARCHAR(255) NOT NULL,
    signing_key     BYTEA,
    business_channel_id UUID,
    -- Per-community workspace icon (NIP-11 `icon`), set via kind:9033.
    -- Added by migration 0003; kept here so desired-state applies match.
    icon            TEXT,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    archived_at     TIMESTAMPTZ,
    deletion_state  TEXT NOT NULL DEFAULT 'active' CHECK (deletion_state IN ('active', 'quiescing', 'fenced', 'tombstone')),
    deletion_fence_generation BIGINT NOT NULL DEFAULT 0 CHECK (deletion_fence_generation >= 0),
    deleted_at      TIMESTAMPTZ,
    CONSTRAINT chk_communities_id_not_nil CHECK (id <> '00000000-0000-0000-0000-000000000000'::uuid)
);

CREATE UNIQUE INDEX idx_communities_host ON communities (lower(host));

-- ── Channels ──────────────────────────────────────────────────────────────────
-- Conformance: "Channels and channel membership". `community_id` immutable.
-- Channel UUIDs stay valid wire identifiers, but they are NOT globally unique:
-- the PK is `(community_id, id)`, so the same UUID may legitimately exist in two
-- communities (conformance lists "same channel UUID collision in two
-- communities" as a required isolation test). Handlers always carry `ctx`, so
-- `(ctx.community, h)` names exactly one channel; a client-supplied `h` can
-- never reach another community's channel.

CREATE TABLE channels (
    id              UUID NOT NULL DEFAULT gen_random_uuid(),
    community_id    UUID NOT NULL REFERENCES communities(id),
    name            VARCHAR(255) NOT NULL,
    channel_type    channel_type NOT NULL DEFAULT 'stream',
    visibility      channel_visibility NOT NULL DEFAULT 'open',
    description     TEXT,
    canvas          TEXT,
    created_by      BYTEA NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    archived_at     TIMESTAMPTZ,
    deleted_at      TIMESTAMPTZ,
    nip29_group_id  VARCHAR(255),
    topic_required  BOOLEAN NOT NULL DEFAULT FALSE,
    max_members     INT,
    topic           TEXT,
    topic_set_by    BYTEA,
    topic_set_at    TIMESTAMPTZ,
    purpose         TEXT,
    purpose_set_by  BYTEA,
    purpose_set_at  TIMESTAMPTZ,
    participant_hash BYTEA,
    ttl_seconds     INT,
    ttl_deadline    TIMESTAMPTZ,
    PRIMARY KEY (community_id, id),
    CONSTRAINT chk_channels_id_not_nil CHECK (id <> '00000000-0000-0000-0000-000000000000'::uuid)
);

-- nip29 group id and DM participant hash are unique WITHIN a community, not globally.
CREATE UNIQUE INDEX idx_channels_nip29_group ON channels (community_id, nip29_group_id)
    WHERE nip29_group_id IS NOT NULL;
CREATE UNIQUE INDEX idx_channels_dm_hash ON channels (community_id, participant_hash)
    WHERE participant_hash IS NOT NULL;
CREATE INDEX idx_channels_community_type ON channels (community_id, channel_type);
CREATE INDEX idx_channels_community_visibility ON channels (community_id, visibility);
CREATE INDEX idx_channels_created_by ON channels (community_id, created_by);
CREATE INDEX idx_channels_ttl_expiry ON channels (ttl_deadline)
    WHERE ttl_seconds IS NOT NULL AND archived_at IS NULL AND deleted_at IS NULL;
-- Tenant-independent channel-id → community lookups (Db::communities_of_channels,
-- Db::community_of_channel) carry no community_id predicate, so no
-- community_id-leading index can serve them. Covering + partial: index-only scan.
-- Not UNIQUE — the same channel id may exist under more than one community.
CREATE INDEX idx_channels_id_live ON channels (id) INCLUDE (community_id)
    WHERE deleted_at IS NULL;

ALTER TABLE communities
    ADD CONSTRAINT communities_business_channel_fk
    FOREIGN KEY (id, business_channel_id)
    REFERENCES channels (community_id, id);

-- One accepted proposal version may reserve only one conversion result.
CREATE TABLE business_proposal_conversion_claims (
    community_id UUID NOT NULL REFERENCES communities(id),
    business_channel_id UUID NOT NULL,
    conversion_id UUID NOT NULL,
    proposal_id UUID NOT NULL,
    proposal_version_event_id BYTEA NOT NULL
        CHECK (octet_length(proposal_version_event_id) = 32),
    proposal_version_digest BYTEA NOT NULL
        CHECK (octet_length(proposal_version_digest) = 32),
    acceptance_event_id BYTEA NOT NULL
        CHECK (octet_length(acceptance_event_id) = 32),
    receipt_event_id BYTEA NOT NULL
        CHECK (octet_length(receipt_event_id) = 32),
    accepted_by_pubkey BYTEA NOT NULL
        CHECK (octet_length(accepted_by_pubkey) = 32),
    client_id UUID NOT NULL,
    work_item_id UUID NOT NULL,
    draft_invoice_id UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT transaction_timestamp(),
    PRIMARY KEY (community_id, conversion_id),
    FOREIGN KEY (community_id, business_channel_id)
        REFERENCES channels (community_id, id),
    UNIQUE (community_id, proposal_version_event_id),
    UNIQUE (community_id, work_item_id),
    UNIQUE (community_id, draft_invoice_id),
    UNIQUE (community_id, acceptance_event_id),
    CHECK (client_id <> '00000000-0000-0000-0000-000000000000'::uuid),
    CHECK (conversion_id <> '00000000-0000-0000-0000-000000000000'::uuid),
    CHECK (proposal_id <> '00000000-0000-0000-0000-000000000000'::uuid),
    CHECK (work_item_id <> '00000000-0000-0000-0000-000000000000'::uuid),
    CHECK (draft_invoice_id <> '00000000-0000-0000-0000-000000000000'::uuid)
);

CREATE INDEX business_proposal_conversion_claims_client_idx
    ON business_proposal_conversion_claims (community_id, client_id, created_at DESC);

-- channels.community_id is immutable: a channel can never be re-tenanted.
-- (Conformance: "Migration lint forbids channel re-tenanting except through an
-- explicitly modeled admission path." We have no such path, so: hard block.)
CREATE FUNCTION channels_community_id_immutable() RETURNS TRIGGER AS $$
BEGIN
    IF NEW.community_id IS DISTINCT FROM OLD.community_id THEN
        RAISE EXCEPTION 'channels.community_id is immutable (channel % cannot be re-tenanted)', OLD.id
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER trg_channels_community_id_immutable
    BEFORE UPDATE ON channels
    FOR EACH ROW EXECUTE FUNCTION channels_community_id_immutable();

-- ── Channel members ───────────────────────────────────────────────────────────
-- Conformance: "Channels and channel membership". PK leads with community_id.

CREATE TABLE channel_members (
    community_id UUID NOT NULL REFERENCES communities(id),
    channel_id  UUID NOT NULL,
    pubkey      BYTEA NOT NULL,
    role        member_role NOT NULL DEFAULT 'member',
    joined_at   TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    invited_by  BYTEA,
    removed_at  TIMESTAMPTZ,
    removed_by  BYTEA,
    hidden_at   TIMESTAMPTZ,
    PRIMARY KEY (community_id, channel_id, pubkey),
    FOREIGN KEY (community_id, channel_id)
        REFERENCES channels (community_id, id) ON DELETE CASCADE
);

CREATE INDEX idx_channel_members_pubkey ON channel_members (community_id, pubkey)
    WHERE removed_at IS NULL;

-- ── Users ─────────────────────────────────────────────────────────────────────
-- Conformance: "Users, profiles, NIP-05, and user search". One profile per
-- (community, pubkey): the same key reposts kind:0 in each community it joins.

CREATE TABLE users (
    community_id        UUID NOT NULL REFERENCES communities(id),
    pubkey              BYTEA NOT NULL,
    nip05_handle        VARCHAR(255),
    display_name        VARCHAR(255),
    avatar_url          TEXT,
    about               TEXT,
    agent_type          VARCHAR(255),
    capabilities        JSONB,
    okta_user_id        VARCHAR(255),
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    deactivated_at      TIMESTAMPTZ,
    metadata_event_id   BYTEA,
    agent_owner_pubkey  BYTEA,
    channel_add_policy  channel_add_policy NOT NULL DEFAULT 'anyone',
    PRIMARY KEY (community_id, pubkey),
    CONSTRAINT chk_users_pubkey_len CHECK (LENGTH(pubkey) = 32),
    -- agent owner is a user in the SAME community.
    FOREIGN KEY (community_id, agent_owner_pubkey)
        REFERENCES users (community_id, pubkey) ON DELETE SET NULL
);

-- NIP-05 handle and Okta id unique within a community, not globally.
CREATE UNIQUE INDEX idx_users_nip05 ON users (community_id, lower(nip05_handle))
    WHERE nip05_handle IS NOT NULL;
CREATE UNIQUE INDEX idx_users_okta ON users (community_id, okta_user_id)
    WHERE okta_user_id IS NOT NULL;

-- ── Events (partitioned by month on created_at) ──────────────────────────────
-- Conformance: "Channel-less global events and DMs". `community_id` leads the
-- PK and every hot-path index. Partition stays BY RANGE (created_at) — the
-- monthly partition manager is unchanged (Max's call, plan §5/Lane0 contract).
-- Cross-community dedup: same signed event may exist in two communities;
-- (community_id, created_at, id) dedupes within one, allows across.

CREATE TABLE events (
    community_id UUID NOT NULL REFERENCES communities(id),
    id          BYTEA NOT NULL,
    pubkey      BYTEA NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL,
    kind        INT NOT NULL,
    tags        JSONB NOT NULL,
    content     TEXT NOT NULL,
    -- Full-text search vector (Typesense → Postgres FTS). Generated/STORED so
    -- it is a single source of truth — no sidecar indexer to keep coherent
    -- (Quinn option A, Lane-0 call). 'simple' config = no stemming/stopwords,
    -- matching the existing substring-ish search semantics; the search lane can
    -- revisit the config behind evidence. Tenant scoping is by the
    -- community-leading btree filters BitmapAnd-ed with the GIN probe, so the
    -- GIN index itself stays the minimal `GIN (search_tsv)` (Max's caveat:
    -- avoid btree_gin unless EXPLAIN proves it buys something).
    -- Privacy: encrypted/private routing wrappers and p-gated membership notices
    -- must never be discoverable through NIP-50 full-text search. NULL tsvector
    -- never matches `@@`.
    -- Keep in sync with migrations (final state: 0001 + 0005 + 0014 + 0033 + 0052).
    search_tsv  TSVECTOR GENERATED ALWAYS AS (
        CASE WHEN kind IN (1059, 30179, 30300, 30350, 30622, 30642, 30643, 30646, 30647, 30648, 44100, 44101, 44200, 47031, 47032, 47033, 47035, 47036, 47037) THEN NULL::tsvector
             ELSE to_tsvector('simple', content)
        END
    ) STORED,
    sig         BYTEA NOT NULL,
    received_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    channel_id  UUID,
    deleted_at  TIMESTAMPTZ,
    d_tag       TEXT,
    not_before  BIGINT,
    delivered_at BIGINT,
    PRIMARY KEY (community_id, created_at, id)
) PARTITION BY RANGE (created_at);

CREATE TABLE events_p_past PARTITION OF events
    FOR VALUES FROM (MINVALUE) TO ('2026-01-01');
CREATE TABLE events_p2026_01 PARTITION OF events
    FOR VALUES FROM ('2026-01-01') TO ('2026-02-01');
CREATE TABLE events_p2026_02 PARTITION OF events
    FOR VALUES FROM ('2026-02-01') TO ('2026-03-01');
CREATE TABLE events_p2026_03 PARTITION OF events
    FOR VALUES FROM ('2026-03-01') TO ('2026-04-01');
CREATE TABLE events_p2026_04 PARTITION OF events
    FOR VALUES FROM ('2026-04-01') TO ('2026-05-01');
CREATE TABLE events_p2026_05 PARTITION OF events
    FOR VALUES FROM ('2026-05-01') TO ('2026-06-01');
CREATE TABLE events_p2026_06 PARTITION OF events
    FOR VALUES FROM ('2026-06-01') TO ('2026-07-01');
CREATE TABLE events_p_future PARTITION OF events
    FOR VALUES FROM ('2026-07-01') TO (MAXVALUE);

-- Direct id lookup: the PK can't serve `WHERE id=$1` because created_at sits
-- between community_id and id. This index makes the scoped form
-- `WHERE community_id=$ AND id=$` index-served, not a partition scan.
CREATE INDEX idx_events_community_id ON events (community_id, id, created_at DESC);
-- Hot-path indexes, all community-leading.
CREATE INDEX idx_events_community_channel_created
    ON events (community_id, channel_id, created_at DESC, id);
CREATE INDEX idx_events_community_pubkey_kind_created
    ON events (community_id, pubkey, kind, created_at DESC, id);
CREATE INDEX idx_events_community_kind_created
    ON events (community_id, kind, created_at DESC, id);
CREATE INDEX idx_events_community_deleted ON events (community_id, deleted_at);
-- Addressable (replaceable) and NIP-33 parameterized lookups.
CREATE INDEX idx_events_addressable
    ON events (community_id, kind, pubkey, channel_id, deleted_at);
CREATE INDEX idx_events_parameterized
    ON events (community_id, kind, pubkey, d_tag, created_at DESC, id)
    WHERE d_tag IS NOT NULL AND deleted_at IS NULL;
CREATE INDEX idx_events_not_before ON events (community_id, not_before)
    WHERE not_before IS NOT NULL AND deleted_at IS NULL AND delivered_at IS NULL;
-- Full-text search. Minimal GIN over the generated tsvector; community scoping
-- is supplied by the community-leading btree filters above (BitmapAnd), so this
-- stays a single-column GIN. The search lane confirms the final spelling with
-- EXPLAIN before its work lands (Quinn option A; Max's index-spelling caveat).
CREATE INDEX idx_events_search_tsv ON events USING GIN (search_tsv);

-- ── Event mentions ────────────────────────────────────────────────────────────
-- Conformance: "Channel-less global events and DMs" (#p fan-out). The join to
-- events MUST carry the community tuple (e.community_id = m.community_id AND
-- e.id = m.event_id) — bare e.id = m.event_id would leak cross-community
-- mentions (Max, verified at event.rs:222).

CREATE TABLE event_mentions (
    community_id        UUID NOT NULL REFERENCES communities(id),
    pubkey_hex          VARCHAR(64) NOT NULL,
    event_id            BYTEA NOT NULL,
    event_created_at    TIMESTAMPTZ NOT NULL,
    channel_id          UUID,
    event_kind          INT,
    PRIMARY KEY (community_id, pubkey_hex, event_id)
);

CREATE INDEX idx_event_mentions_pubkey_created
    ON event_mentions (community_id, pubkey_hex, event_created_at DESC);
CREATE INDEX idx_event_mentions_pubkey_kind_created
    ON event_mentions (community_id, pubkey_hex, event_kind, event_created_at DESC);

-- ── Subscriptions ─────────────────────────────────────────────────────────────
-- Conformance: "Mesh, agents, ACP/MCP, and CLI" (persisted subscriptions).

CREATE TABLE subscriptions (
    community_id        UUID NOT NULL REFERENCES communities(id),
    id                  VARCHAR(255) NOT NULL,
    owner_pubkey        BYTEA NOT NULL,
    filter_kinds        JSONB,
    filter_authors      JSONB,
    filter_channel_ids  JSONB,
    filter_since        TIMESTAMPTZ,
    filter_until        TIMESTAMPTZ,
    delivery_method     delivery_method NOT NULL DEFAULT 'webhook',
    delivery_url        TEXT,
    status              subscription_status NOT NULL DEFAULT 'active',
    pause_reason        pause_reason,
    delivered_count     BIGINT NOT NULL DEFAULT 0,
    error_count         BIGINT NOT NULL DEFAULT 0,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (community_id, id),
    FOREIGN KEY (community_id, owner_pubkey) REFERENCES users (community_id, pubkey)
);

-- ── Delivery log (partitioned by month on delivered_at) ──────────────────────
-- Conformance: subscription delivery audit. community_id carried for tenant
-- attribution; child of subscriptions.

CREATE TABLE delivery_log (
    community_id    UUID NOT NULL REFERENCES communities(id),
    id              BIGINT GENERATED ALWAYS AS IDENTITY,
    subscription_id VARCHAR(255),
    event_id        BYTEA,
    method          delivery_method,
    delivered_at    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    success         BOOLEAN,
    http_status     INT,
    error_message   TEXT,
    attempt_number  INT DEFAULT 1,
    PRIMARY KEY (delivered_at, id)
) PARTITION BY RANGE (delivered_at);

CREATE TABLE delivery_log_p_past PARTITION OF delivery_log
    FOR VALUES FROM (MINVALUE) TO ('2026-03-01');
CREATE TABLE delivery_log_p2026_03 PARTITION OF delivery_log
    FOR VALUES FROM ('2026-03-01') TO ('2026-04-01');
CREATE TABLE delivery_log_p2026_04 PARTITION OF delivery_log
    FOR VALUES FROM ('2026-04-01') TO ('2026-05-01');
CREATE TABLE delivery_log_p2026_05 PARTITION OF delivery_log
    FOR VALUES FROM ('2026-05-01') TO ('2026-06-01');
CREATE TABLE delivery_log_p2026_06 PARTITION OF delivery_log
    FOR VALUES FROM ('2026-06-01') TO ('2026-07-01');
CREATE TABLE delivery_log_p_future PARTITION OF delivery_log
    FOR VALUES FROM ('2026-07-01') TO (MAXVALUE);

CREATE INDEX idx_delivery_log_community_sub ON delivery_log (community_id, subscription_id);

-- ── Workflows ─────────────────────────────────────────────────────────────────
-- Conformance: "Workflows, runs, approvals, webhooks, schedules". Definition's
-- community fixed at create from req.community; runs/approvals inherit it.

CREATE TABLE workflows (
    community_id    UUID NOT NULL REFERENCES communities(id),
    id              UUID NOT NULL DEFAULT gen_random_uuid(),
    name            VARCHAR(255) NOT NULL,
    owner_pubkey    BYTEA NOT NULL,
    channel_id      UUID,
    definition      JSONB NOT NULL,
    definition_hash BYTEA NOT NULL,
    status          workflow_status NOT NULL DEFAULT 'active',
    enabled         BOOLEAN NOT NULL DEFAULT TRUE,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (community_id, id),
    FOREIGN KEY (community_id, owner_pubkey) REFERENCES users (community_id, pubkey),
    FOREIGN KEY (community_id, channel_id) REFERENCES channels (community_id, id)
);

CREATE INDEX idx_workflows_channel_active ON workflows (community_id, channel_id, status, enabled);
-- Scheduler scans enabled schedule workflows; community_id returned per row so
-- side effects run under the owning tenant's context (Lane0 contract §4a.5).
CREATE INDEX idx_workflows_enabled ON workflows (enabled, status) WHERE enabled;

-- ── Workflow runs ─────────────────────────────────────────────────────────────

CREATE TABLE workflow_runs (
    community_id        UUID NOT NULL REFERENCES communities(id),
    id                  UUID NOT NULL DEFAULT gen_random_uuid(),
    workflow_id         UUID NOT NULL,
    workflow_channel_id UUID,
    definition_version  BYTEA CHECK (definition_version IS NULL OR octet_length(definition_version) = 32),
    definition_snapshot JSONB,
    status              run_status NOT NULL DEFAULT 'pending',
    trigger_event_id    BYTEA,
    current_step        INT NOT NULL DEFAULT 0,
    execution_trace     JSONB NOT NULL DEFAULT '[]',
    trigger_context     JSONB,
    started_at          TIMESTAMPTZ,
    completed_at        TIMESTAMPTZ,
    error_message       TEXT,
    error_code          TEXT,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (community_id, id),
    FOREIGN KEY (community_id, workflow_id)
        REFERENCES workflows (community_id, id) ON DELETE CASCADE
);

CREATE INDEX idx_workflow_runs_workflow ON workflow_runs (community_id, workflow_id);
CREATE INDEX idx_workflow_runs_status ON workflow_runs (community_id, status);

-- ── Workflow approvals ────────────────────────────────────────────────────────
-- token-hash lookup scoped: approval token grants cannot act on another
-- community's same hash (conformance).

CREATE TABLE workflow_approvals (
    community_id    UUID NOT NULL REFERENCES communities(id),
    token           BYTEA NOT NULL,
    workflow_id     UUID NOT NULL,
    run_id          UUID NOT NULL,
    step_id         VARCHAR(64) NOT NULL,
    step_index      INT NOT NULL,
    approver_spec   TEXT NOT NULL,
    status          approval_status NOT NULL DEFAULT 'pending',
    approver_pubkey BYTEA,
    note            TEXT,
    granted_at      TIMESTAMPTZ,
    denied_at       TIMESTAMPTZ,
    expires_at      TIMESTAMPTZ NOT NULL,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (community_id, token),
    FOREIGN KEY (community_id, workflow_id)
        REFERENCES workflows (community_id, id) ON DELETE CASCADE,
    FOREIGN KEY (community_id, run_id)
        REFERENCES workflow_runs (community_id, id) ON DELETE CASCADE
);

CREATE INDEX idx_workflow_approvals_workflow ON workflow_approvals (community_id, workflow_id);
CREATE INDEX idx_workflow_approvals_run ON workflow_approvals (community_id, run_id);
CREATE INDEX idx_workflow_approvals_status ON workflow_approvals (community_id, status);

-- ── Workflow agent waits ─────────────────────────────────────────────────────

CREATE TABLE workflow_agent_waits (
    community_id UUID NOT NULL REFERENCES communities(id),
    workflow_id UUID NOT NULL,
    run_id UUID NOT NULL,
    step_id VARCHAR(64) NOT NULL,
    step_index INT NOT NULL,
    channel_id UUID NOT NULL,
    agent_pubkey BYTEA NOT NULL CHECK (octet_length(agent_pubkey) = 32),
    request_event_id BYTEA NOT NULL CHECK (octet_length(request_event_id) = 32),
    status workflow_agent_wait_status NOT NULL DEFAULT 'pending',
    reply_event_id BYTEA CHECK (reply_event_id IS NULL OR octet_length(reply_event_id) = 32),
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (community_id, run_id, step_id),
    UNIQUE (community_id, request_event_id),
    FOREIGN KEY (community_id, workflow_id)
        REFERENCES workflows (community_id, id) ON DELETE CASCADE,
    FOREIGN KEY (community_id, run_id)
        REFERENCES workflow_runs (community_id, id) ON DELETE CASCADE,
    FOREIGN KEY (community_id, channel_id)
        REFERENCES channels (community_id, id) ON DELETE CASCADE
);

CREATE INDEX idx_workflow_agent_waits_pending_expiry
    ON workflow_agent_waits (expires_at, community_id) WHERE status = 'pending';
CREATE INDEX idx_workflow_agent_waits_request
    ON workflow_agent_waits (community_id, request_event_id, agent_pubkey)
    WHERE status = 'pending';

-- ── Scheduled workflow fires (cron claim) ─────────────────────────────────────
-- Plan §5: the at-most-once cron fire claim. UNIQUE (community_id, workflow_id,
-- scheduled_for) — only the pod that wins the claim insert creates the run.
-- Restart-safe (DB-durable). community is server provenance: the scheduler passes
-- workflow.community_id from list_all_enabled_workflows(), never a client input.
-- workflow_id is NOT globally unique under the (community_id, id) workflow key, so
-- the claim binds both community and id explicitly rather than resolving from id.
-- workflow_run_id links the won claim to the run it created (audit; NULL until the
-- post-insert attach, and stays NULL if run creation failed after a won claim).
-- The FK to workflow_runs uses NO ACTION (not SET NULL): community_id is shared
-- with the claim PK and is NOT NULL, so SET NULL is unimplementable here; a future
-- delete of a still-linked run is blocked rather than orphaning the at-most-once
-- claim row. workflow_runs are not pruned today, so this is a guardrail, not a path.

CREATE TABLE scheduled_workflow_fires (
    community_id    UUID NOT NULL REFERENCES communities(id),
    workflow_id     UUID NOT NULL,
    scheduled_for   TIMESTAMPTZ NOT NULL,
    claimed_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    workflow_run_id UUID,
    PRIMARY KEY (community_id, workflow_id, scheduled_for),
    FOREIGN KEY (community_id, workflow_id)
        REFERENCES workflows (community_id, id) ON DELETE CASCADE,
    FOREIGN KEY (community_id, workflow_run_id)
        REFERENCES workflow_runs (community_id, id) ON DELETE NO ACTION
);

-- The interval anchor reads MAX(scheduled_for) per workflow; the janitor prunes
-- by claimed_at globally (operator concern). See plan §5 retention coupling.
CREATE INDEX idx_scheduled_fires_claimed_at ON scheduled_workflow_fires (claimed_at);

-- ── Company work watchdog delivery journal ───────────────────────────────────
-- Durable retry state for explicit company work watchdog check-ins. Timing
-- remains entirely in the signed configuration event; this table records only
-- scheduled occurrences and bounded delivery attempts.

CREATE TABLE company_work_watchdog_deliveries (
    community_id UUID NOT NULL REFERENCES communities(id),
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    work_item_id UUID NOT NULL,
    config_event_id BYTEA NOT NULL CHECK (octet_length(config_event_id) = 32),
    channel_id UUID NOT NULL,
    thread_root_event_id BYTEA NOT NULL CHECK (octet_length(thread_root_event_id) = 32),
    scheduled_for TIMESTAMPTZ NOT NULL,
    next_attempt_at TIMESTAMPTZ NOT NULL,
    attempt_count INTEGER NOT NULL DEFAULT 0 CHECK (attempt_count >= 0),
    state TEXT NOT NULL DEFAULT 'pending'
        CHECK (state IN ('pending', 'sending', 'delivered', 'cancelled', 'failed')),
    lease_owner TEXT,
    lease_token UUID,
    lease_until TIMESTAMPTZ,
    message_event_id BYTEA CHECK (
        message_event_id IS NULL OR octet_length(message_event_id) = 32
    ),
    last_error TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, id),
    FOREIGN KEY (community_id, channel_id)
        REFERENCES channels (community_id, id),
    UNIQUE (community_id, work_item_id, config_event_id, scheduled_for),
    CHECK (
        (state = 'sending' AND lease_owner IS NOT NULL AND lease_token IS NOT NULL
            AND lease_until IS NOT NULL)
        OR (state <> 'sending' AND lease_owner IS NULL AND lease_token IS NULL
            AND lease_until IS NULL)
    ),
    CHECK (
        (state = 'delivered' AND message_event_id IS NOT NULL)
        OR (state <> 'delivered' AND message_event_id IS NULL)
    )
);

CREATE INDEX company_work_watchdog_deliveries_due
    ON company_work_watchdog_deliveries (next_attempt_at, scheduled_for)
    WHERE state = 'pending';
CREATE INDEX company_work_watchdog_deliveries_recovery
    ON company_work_watchdog_deliveries (lease_until)
    WHERE state = 'sending';
CREATE INDEX company_work_watchdog_deliveries_work
    ON company_work_watchdog_deliveries (community_id, work_item_id, scheduled_for DESC);

-- ── Discovery usage ──────────────────────────────────────────────────────────
-- Per-company monthly count of Discovery results served by the relay. The relay
-- refuses searches once a company reaches its monthly cap (cost guard only).

CREATE TABLE discovery_usage (
    community_id UUID NOT NULL REFERENCES communities(id),
    month DATE NOT NULL CHECK (EXTRACT(DAY FROM month) = 1),
    results INTEGER NOT NULL DEFAULT 0 CHECK (results >= 0),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, month)
);

-- Durable queue of wakes for Scout in co-founder mode. A wake is a reason (daily
-- start, inbound reply, worker finished, approval given, deadline near) that the
-- relay turns into one short message to Scout. The unique dedupe key makes every
-- wake idempotent, and a worker coalesces everything pending into one message per
-- company per interval, so a burst of events cannot storm Scout. The queue holds
-- reasons and ids only, never message text from outside the company.
CREATE TABLE cofounder_wakes (
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    community_id UUID NOT NULL REFERENCES communities(id),
    reason TEXT NOT NULL
        CHECK (reason IN ('mode_on', 'daily_start', 'inbound_reply', 'worker_finished',
                          'approval_given', 'deadline_near')),
    dedupe_key TEXT NOT NULL CHECK (char_length(dedupe_key) BETWEEN 1 AND 200),
    detail TEXT NOT NULL DEFAULT '' CHECK (char_length(detail) <= 300),
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'delivered', 'skipped')),
    outcome TEXT NOT NULL DEFAULT '' CHECK (char_length(outcome) <= 300),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    delivered_at TIMESTAMPTZ,
    message_event_id BYTEA,
    PRIMARY KEY (community_id, id),
    UNIQUE (community_id, dedupe_key)
);

CREATE INDEX cofounder_wakes_pending
    ON cofounder_wakes (community_id, next_attempt_at)
    WHERE status = 'pending';
CREATE INDEX cofounder_wakes_delivered
    ON cofounder_wakes (community_id, delivered_at DESC)
    WHERE status = 'delivered';

-- Cloud agents: where each managed agent works ("This Mac" or "Cloud"), the sealed key and
-- runnable config the relay needs to start the agent's cloud machine, the durable journal
-- of Fly operations, and the once-per-account starter credit marker.
--
-- One row per agent that has uploaded a cloud bundle. The agent nsec is sealed with the
-- deployment key (envelope encryption, the same scheme as account keys) and is only
-- decrypted to configure that agent's own machine. The home token and boot token are
-- stored as SHA-256 hashes only.

CREATE TABLE cloud_agents (
    community_id UUID NOT NULL REFERENCES communities(id),
    agent_pubkey BYTEA NOT NULL CHECK (octet_length(agent_pubkey) = 32),
    owner_pubkey BYTEA NOT NULL CHECK (octet_length(owner_pubkey) = 32),
    home TEXT NOT NULL DEFAULT 'mac' CHECK (home IN ('mac', 'cloud')),
    generation BIGINT NOT NULL DEFAULT 0 CHECK (generation >= 0),
    cloud_model TEXT CHECK (cloud_model IS NULL OR char_length(cloud_model) BETWEEN 1 AND 120),
    status TEXT CHECK (status IS NULL OR status IN ('asleep', 'waking', 'working', 'failed', 'outOfCredit')),
    wrapped_dek BYTEA NOT NULL CHECK (octet_length(wrapped_dek) >= 28),
    sealed_nsec BYTEA NOT NULL CHECK (octet_length(sealed_nsec) >= 16),
    nonce BYTEA NOT NULL CHECK (octet_length(nonce) = 12),
    kek_id TEXT NOT NULL CHECK (char_length(kek_id) BETWEEN 1 AND 64),
    auth_tag TEXT CHECK (auth_tag IS NULL OR char_length(auth_tag) <= 2048),
    config JSONB NOT NULL CHECK (jsonb_typeof(config) = 'object'),
    config_version BIGINT NOT NULL DEFAULT 0 CHECK (config_version >= 0),
    fly_machine_id TEXT CHECK (fly_machine_id IS NULL OR char_length(fly_machine_id) BETWEEN 1 AND 64),
    fly_volume_id TEXT CHECK (fly_volume_id IS NULL OR char_length(fly_volume_id) BETWEEN 1 AND 64),
    home_token_hash BYTEA CHECK (home_token_hash IS NULL OR octet_length(home_token_hash) = 32),
    boot_token_hash BYTEA CHECK (boot_token_hash IS NULL OR octet_length(boot_token_hash) = 32),
    boot_token_expires_at TIMESTAMPTZ,
    wake_attempts INTEGER NOT NULL DEFAULT 0 CHECK (wake_attempts >= 0),
    last_wake_at TIMESTAMPTZ,
    last_error TEXT CHECK (last_error IS NULL OR char_length(last_error) <= 500),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    free_route_until TIMESTAMPTZ,
    PRIMARY KEY (community_id, agent_pubkey),
    CHECK ((home = 'cloud') = (status IS NOT NULL)),
    CHECK ((boot_token_hash IS NULL) = (boot_token_expires_at IS NULL))
);

-- Boot tokens are looked up by hash alone (the machine knows no community), so this
-- index does not lead with community_id. It is not unique: tokens are 256 random bits.
CREATE INDEX cloud_agents_boot_token_lookup
    ON cloud_agents (boot_token_hash)
    WHERE boot_token_hash IS NOT NULL;
CREATE INDEX cloud_agents_owner_cloud
    ON cloud_agents (owner_pubkey)
    WHERE home = 'cloud';
CREATE INDEX cloud_agents_machines
    ON cloud_agents (community_id)
    WHERE fly_machine_id IS NOT NULL;

-- Durable journal of Fly operations. A worker claims a due operation with a short lease, so
-- a crash never loses it and never runs it twice at once. An operation older than the
-- agent's current placement generation is skipped by the worker.
CREATE TABLE cloud_agent_ops (
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    community_id UUID NOT NULL REFERENCES communities(id),
    agent_pubkey BYTEA NOT NULL CHECK (octet_length(agent_pubkey) = 32),
    op TEXT NOT NULL CHECK (op IN ('ensure', 'start', 'stop', 'destroy')),
    generation BIGINT NOT NULL CHECK (generation >= 0),
    attempt INTEGER NOT NULL DEFAULT 0 CHECK (attempt >= 0),
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    claimed_until TIMESTAMPTZ,
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'done', 'failed')),
    last_error TEXT CHECK (last_error IS NULL OR char_length(last_error) <= 500),
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, id)
);

CREATE UNIQUE INDEX cloud_agent_ops_pending_once
    ON cloud_agent_ops (community_id, agent_pubkey, op, generation)
    WHERE status = 'pending';
CREATE INDEX cloud_agent_ops_due
    ON cloud_agent_ops (next_attempt_at)
    WHERE status = 'pending';

-- WhatsApp outreach on the official Cloud API, one or more numbers per company.
-- Secrets are sealed with the relay KEK (AES-GCM); the plaintext never lands here.
-- A company's settings (cap, Outreach channel, visible issues) survive a disconnect;
-- the connection rows, and with them the sealed secrets, do not.
-- The pause columns of the settings row other than `send_paused` and `owner_paused*` are
-- legacy since migration 0074: each number carries its own quality, Meta and token pause.
CREATE TABLE whatsapp_settings (
    community_id UUID NOT NULL PRIMARY KEY REFERENCES communities(id),
    daily_new_chat_cap INTEGER NOT NULL DEFAULT 30
        CHECK (daily_new_chat_cap BETWEEN 0 AND 1000),
    outreach_channel_id UUID,
    send_paused BOOLEAN NOT NULL DEFAULT false,
    pause_reason TEXT,
    owner_paused BOOLEAN NOT NULL DEFAULT false,
    owner_paused_by BYTEA CHECK (
        owner_paused_by IS NULL OR octet_length(owner_paused_by) = 32
    ),
    owner_paused_at TIMESTAMPTZ,
    quality_paused BOOLEAN NOT NULL DEFAULT false,
    system_paused BOOLEAN NOT NULL DEFAULT false,
    system_pause_reason TEXT CHECK (
        system_pause_reason IS NULL OR char_length(system_pause_reason) <= 500
    ),
    CHECK (
        (owner_paused AND owner_paused_by IS NOT NULL AND owner_paused_at IS NOT NULL)
        OR (NOT owner_paused AND owner_paused_by IS NULL AND owner_paused_at IS NULL)
    ),
    account_health_code TEXT CHECK (
        account_health_code IS NULL OR char_length(account_health_code) BETWEEN 1 AND 64
    ),
    account_health_text TEXT CHECK (
        account_health_text IS NULL OR char_length(account_health_text) BETWEEN 1 AND 500
    ),
    account_health_at TIMESTAMPTZ,
    account_health_resume_requested_at TIMESTAMPTZ,
    issues JSONB NOT NULL DEFAULT '[]'::jsonb,
    templates_synced_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    FOREIGN KEY (community_id, outreach_channel_id)
        REFERENCES channels (community_id, id)
);

CREATE TABLE whatsapp_connections (
    community_id UUID NOT NULL REFERENCES communities(id),
    id UUID NOT NULL,
    phone_number_id TEXT NOT NULL CHECK (length(phone_number_id) BETWEEN 1 AND 64),
    waba_id TEXT NOT NULL CHECK (length(waba_id) BETWEEN 1 AND 64),
    display_phone_number TEXT,
    verified_name TEXT,
    quality_rating TEXT NOT NULL DEFAULT 'UNKNOWN',
    phone_status TEXT,
    kek_id TEXT NOT NULL,
    sealed_token BYTEA NOT NULL,
    token_nonce BYTEA NOT NULL CHECK (octet_length(token_nonce) = 12),
    sealed_app_secret BYTEA NOT NULL,
    app_secret_nonce BYTEA NOT NULL CHECK (octet_length(app_secret_nonce) = 12),
    verify_token_hash BYTEA NOT NULL CHECK (octet_length(verify_token_hash) = 32),
    created_by BYTEA NOT NULL CHECK (octet_length(created_by) = 32),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    owner_paused BOOLEAN NOT NULL DEFAULT false,
    owner_paused_by BYTEA CHECK (
        owner_paused_by IS NULL OR octet_length(owner_paused_by) = 32
    ),
    owner_paused_at TIMESTAMPTZ,
    quality_paused BOOLEAN NOT NULL DEFAULT false,
    meta_paused BOOLEAN NOT NULL DEFAULT false,
    meta_pause_reason TEXT CHECK (
        meta_pause_reason IS NULL OR char_length(meta_pause_reason) <= 500
    ),
    meta_paused_at TIMESTAMPTZ,
    token_paused BOOLEAN NOT NULL DEFAULT false,
    account_health_code TEXT CHECK (
        account_health_code IS NULL OR char_length(account_health_code) BETWEEN 1 AND 64
    ),
    account_health_text TEXT CHECK (
        account_health_text IS NULL OR char_length(account_health_text) BETWEEN 1 AND 500
    ),
    account_health_at TIMESTAMPTZ,
    account_health_resume_requested_at TIMESTAMPTZ,
    health_payment BOOLEAN NOT NULL DEFAULT false,
    health_meta BOOLEAN NOT NULL DEFAULT false,
    health_detail TEXT CHECK (health_detail IS NULL OR char_length(health_detail) <= 500),
    daily_new_chat_cap INTEGER NOT NULL DEFAULT 30
        CHECK (daily_new_chat_cap BETWEEN 0 AND 1000),
    PRIMARY KEY (community_id, id),
    UNIQUE (community_id, phone_number_id),
    CONSTRAINT whatsapp_connections_owner_pause_metadata_check CHECK (
        (owner_paused AND owner_paused_by IS NOT NULL AND owner_paused_at IS NOT NULL)
        OR (NOT owner_paused AND owner_paused_by IS NULL AND owner_paused_at IS NULL)
    )
);

CREATE TABLE whatsapp_templates (
    community_id UUID NOT NULL REFERENCES communities(id),
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 512),
    language TEXT NOT NULL CHECK (length(language) BETWEEN 1 AND 16),
    category TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT '',
    body TEXT NOT NULL DEFAULT '',
    slots INTEGER NOT NULL DEFAULT 0 CHECK (slots BETWEEN 0 AND 64),
    buttons JSONB NOT NULL DEFAULT '[]'::jsonb,
    title TEXT NOT NULL DEFAULT '' CHECK (length(title) <= 120),
    title_custom BOOLEAN NOT NULL DEFAULT false,
    proposed_title TEXT CHECK (proposed_title IS NULL OR length(proposed_title) <= 120),
    proposed_by BYTEA CHECK (proposed_by IS NULL OR octet_length(proposed_by) = 32),
    synced_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    waba_id TEXT NOT NULL CHECK (length(waba_id) BETWEEN 1 AND 64),
    PRIMARY KEY (community_id, waba_id, name, language)
);

CREATE TABLE whatsapp_contacts (
    community_id UUID NOT NULL REFERENCES communities(id),
    wa_id TEXT NOT NULL CHECK (wa_id ~ '^[0-9]{6,15}$'),
    display_name TEXT NOT NULL DEFAULT '',
    lead_id TEXT,
    lead_link_checked_at TIMESTAMPTZ,
    owner_pubkey BYTEA CHECK (owner_pubkey IS NULL OR octet_length(owner_pubkey) = 32),
    thread_root_event_id BYTEA CHECK (
        thread_root_event_id IS NULL OR octet_length(thread_root_event_id) = 32
    ),
    last_inbound_at TIMESTAMPTZ,
    last_outbound_at TIMESTAMPTZ,
    outbound_since_inbound INTEGER NOT NULL DEFAULT 0 CHECK (outbound_since_inbound >= 0),
    opted_out_at TIMESTAMPTZ,
    opt_out_reason TEXT,
    paused_at TIMESTAMPTZ,
    pause_reason TEXT,
    retry_after TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    label TEXT CHECK (label IS NULL OR char_length(label) BETWEEN 1 AND 120),
    manual_stage TEXT CHECK (
        manual_stage IS NULL OR manual_stage IN
            ('contacted', 'replied', 'wants_call', 'approved_for_design', 'design_ready',
             'ready_to_show', 'shown', 'ready_to_call', 'call_booked', 'quote_sent', 'client',
             'no_thanks')
    ),
    manual_stage_by BYTEA CHECK (
        manual_stage_by IS NULL OR octet_length(manual_stage_by) = 32
    ),
    manual_stage_at TIMESTAMPTZ,
    call_brief_link TEXT CHECK (
        call_brief_link IS NULL OR char_length(call_brief_link) BETWEEN 1 AND 2000
    ),
    call_brief_note TEXT CHECK (
        call_brief_note IS NULL OR char_length(call_brief_note) BETWEEN 1 AND 2000
    ),
    call_assignee BYTEA CHECK (
        call_assignee IS NULL OR octet_length(call_assignee) = 32
    ),
    call_brief_by BYTEA CHECK (
        call_brief_by IS NULL OR octet_length(call_brief_by) = 32
    ),
    call_brief_at TIMESTAMPTZ,
    connection_id UUID,
    design_note TEXT CHECK (
        design_note IS NULL OR char_length(design_note) BETWEEN 1 AND 4000
    ),
    design_links TEXT[] NOT NULL DEFAULT '{}' CHECK (
        cardinality(design_links) <= 8
    ),
    design_designer BYTEA CHECK (
        design_designer IS NULL OR octet_length(design_designer) = 32
    ),
    design_requested_at TIMESTAMPTZ,
    design_started_at TIMESTAMPTZ,
    design_attempts INTEGER NOT NULL DEFAULT 0 CHECK (design_attempts >= 0),
    design_failed_reason TEXT CHECK (
        design_failed_reason IS NULL OR char_length(design_failed_reason) BETWEEN 1 AND 500
    ),
    design_notified_at TIMESTAMPTZ,
    design_mentions INTEGER NOT NULL DEFAULT 0 CHECK (design_mentions >= 0),
    design_canvas_url TEXT CHECK (
        design_canvas_url IS NULL OR char_length(design_canvas_url) BETWEEN 1 AND 500
    ),
    design_ready_at TIMESTAMPTZ,
    design_approved_at TIMESTAMPTZ,
    design_approved_by BYTEA CHECK (
        design_approved_by IS NULL OR octet_length(design_approved_by) = 32
    ),
    design_host_started_at TIMESTAMPTZ,
    design_host_attempts INTEGER NOT NULL DEFAULT 0 CHECK (design_host_attempts >= 0),
    design_host_failed_reason TEXT CHECK (
        design_host_failed_reason IS NULL OR char_length(design_host_failed_reason) BETWEEN 1 AND 500
    ),
    design_host_notified_at TIMESTAMPTZ,
    design_host_mentions INTEGER NOT NULL DEFAULT 0 CHECK (design_host_mentions >= 0),
    design_site_url TEXT CHECK (
        design_site_url IS NULL OR char_length(design_site_url) BETWEEN 1 AND 500
    ),
    design_hosted_at TIMESTAMPTZ,
    design_notice TEXT CHECK (
        design_notice IS NULL OR design_notice IN
            ('design_ready', 'design_failed', 'site_live', 'design_host_failed')
    ),
    design_notice_tries INTEGER NOT NULL DEFAULT 0 CHECK (design_notice_tries >= 0),
    design_notice_at TIMESTAMPTZ,
    PRIMARY KEY (community_id, wa_id),
    CONSTRAINT whatsapp_contacts_manual_stage_complete CHECK (
        (manual_stage IS NULL) = (manual_stage_by IS NULL)
        AND (manual_stage IS NULL) = (manual_stage_at IS NULL)
    ),
    CONSTRAINT whatsapp_contacts_call_brief_complete CHECK (
        (call_brief_by IS NULL) = (call_brief_at IS NULL)
    )
);

-- A durable do-not-contact ledger. `identity_kind` deliberately includes email and domain even
-- though WhatsApp currently writes phone entries only, so later channels do not need a schema
-- migration just to respect the same safety decision.
CREATE TABLE whatsapp_suppressions (
    community_id UUID NOT NULL REFERENCES communities(id),
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    identity_kind TEXT NOT NULL CHECK (identity_kind IN ('phone', 'email', 'domain')),
    identity_value TEXT NOT NULL CHECK (char_length(identity_value) BETWEEN 1 AND 320),
    scope TEXT NOT NULL CHECK (scope IN ('opt_out', 'never_contact')),
    reason TEXT NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 500),
    matched_rule TEXT CHECK (matched_rule IS NULL OR char_length(matched_rule) <= 120),
    source TEXT NOT NULL CHECK (source IN ('inbound', 'owner')),
    created_by BYTEA CHECK (created_by IS NULL OR octet_length(created_by) = 32),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    undone_by BYTEA CHECK (undone_by IS NULL OR octet_length(undone_by) = 32),
    undone_at TIMESTAMPTZ,
    undo_reason TEXT CHECK (undo_reason IS NULL OR char_length(undo_reason) <= 500),
    PRIMARY KEY (community_id, id),
    CHECK ((undone_at IS NULL) = (undone_by IS NULL))
);

CREATE UNIQUE INDEX whatsapp_suppressions_active_identity_scope
    ON whatsapp_suppressions (community_id, identity_kind, identity_value, scope)
    WHERE undone_at IS NULL;
CREATE INDEX whatsapp_suppressions_active_lookup
    ON whatsapp_suppressions (community_id, identity_kind, identity_value)
    WHERE undone_at IS NULL;

-- A linked opt-out puts the entire business on hold. The contact-level opt-out ledger above
-- stays separate so one number's consent record remains explainable after the business stop.
CREATE TABLE whatsapp_business_stops (
    community_id UUID NOT NULL REFERENCES communities(id),
    business_id TEXT NOT NULL CHECK (char_length(business_id) BETWEEN 1 AND 128),
    source_wa_id TEXT NOT NULL CHECK (source_wa_id ~ '^[0-9]{6,15}$'),
    reason TEXT NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 500),
    matched_rule TEXT CHECK (matched_rule IS NULL OR char_length(matched_rule) <= 120),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, business_id)
);

CREATE INDEX whatsapp_business_stops_source
    ON whatsapp_business_stops (community_id, source_wa_id);

CREATE TABLE whatsapp_batches (
    community_id UUID NOT NULL REFERENCES communities(id),
    id UUID NOT NULL,
    created_by BYTEA NOT NULL CHECK (octet_length(created_by) = 32),
    template_name TEXT NOT NULL,
    language TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'approved', 'rejected', 'completed')),
    note TEXT NOT NULL DEFAULT '',
    material_links JSONB NOT NULL DEFAULT '[]'::jsonb,
    request_event_id BYTEA CHECK (
        request_event_id IS NULL OR octet_length(request_event_id) = 32
    ),
    decided_by BYTEA CHECK (decided_by IS NULL OR octet_length(decided_by) = 32),
    decided_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, id)
);

-- Inbound and outbound messages. An outbound batch row is a message in state
-- 'held' (pending approval), 'ready' (approved, waiting for its pacing slot) or
-- 'dropped'. An agent's later message is a 'draft' until an owner or admin approves it
-- ('queued') or rejects it ('rejected'); the sender never reads a draft. One idempotency key is at most one Graph send.
CREATE TABLE whatsapp_messages (
    community_id UUID NOT NULL REFERENCES communities(id),
    id UUID NOT NULL,
    wa_id TEXT NOT NULL CHECK (wa_id ~ '^[0-9]{6,15}$'),
    direction TEXT NOT NULL CHECK (direction IN ('in', 'out')),
    kind TEXT NOT NULL DEFAULT 'text'
        CHECK (kind IN ('text', 'template', 'media', 'button', 'other')),
    body TEXT NOT NULL DEFAULT '',
    template_name TEXT,
    template_language TEXT,
    params JSONB NOT NULL DEFAULT '[]'::jsonb,
    state TEXT NOT NULL
        CHECK (state IN ('held', 'ready', 'dropped', 'skipped', 'draft', 'rejected', 'queued',
                         'sending', 'sent', 'delivered', 'read', 'failed', 'unconfirmed',
                         'received')),
    skip_reason TEXT,
    wamid TEXT,
    error_code TEXT,
    error_text TEXT,
    event_id BYTEA CHECK (event_id IS NULL OR octet_length(event_id) = 32),
    idempotency_key TEXT,
    batch_id UUID,
    batch_idx INTEGER,
    new_chat BOOLEAN NOT NULL DEFAULT false,
    sender_pubkey BYTEA CHECK (sender_pubkey IS NULL OR octet_length(sender_pubkey) = 32),
    send_after TIMESTAMPTZ,
    lease_token UUID,
    lease_until TIMESTAMPTZ,
    sent_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    post_attempts INTEGER NOT NULL DEFAULT 0 CHECK (post_attempts >= 0),
    post_retry_at TIMESTAMPTZ,
    post_gave_up_at TIMESTAMPTZ,
    intent TEXT CHECK (intent IS NULL OR intent IN ('wants_call')),
    media JSONB,
    media_state TEXT CHECK (
        media_state IS NULL OR media_state IN ('pending', 'stored', 'failed', 'gone')
    ),
    media_stored JSONB,
    media_attempts INTEGER NOT NULL DEFAULT 0 CHECK (media_attempts >= 0),
    media_retry_at TIMESTAMPTZ,
    media_error TEXT,
    media_linked BOOLEAN NOT NULL DEFAULT false,
    connection_id UUID,
    PRIMARY KEY (community_id, id),
    FOREIGN KEY (community_id, wa_id) REFERENCES whatsapp_contacts (community_id, wa_id),
    FOREIGN KEY (community_id, batch_id) REFERENCES whatsapp_batches (community_id, id),
    UNIQUE (community_id, idempotency_key),
    UNIQUE (community_id, wamid),
    UNIQUE (community_id, batch_id, batch_idx),
    CHECK ((state = 'sending') = (lease_token IS NOT NULL AND lease_until IS NOT NULL))
);

CREATE INDEX whatsapp_messages_due
    ON whatsapp_messages (community_id, created_at)
    WHERE state IN ('ready', 'queued', 'sending');
CREATE INDEX whatsapp_contacts_retry_due
    ON whatsapp_contacts (community_id, retry_after)
    WHERE retry_after IS NOT NULL;
CREATE INDEX whatsapp_contacts_lead_link_due
    ON whatsapp_contacts (community_id, lead_link_checked_at, created_at, wa_id)
    WHERE lead_id IS NULL;
CREATE INDEX whatsapp_contacts_design_open_idx
    ON whatsapp_contacts (design_requested_at, wa_id)
    WHERE manual_stage = 'approved_for_design' AND design_failed_reason IS NULL;
CREATE INDEX whatsapp_contacts_design_host_open_idx
    ON whatsapp_contacts (design_approved_at, wa_id)
    WHERE manual_stage = 'design_ready' AND design_approved_at IS NOT NULL
      AND design_host_failed_reason IS NULL;
CREATE INDEX whatsapp_contacts_design_notice_idx
    ON whatsapp_contacts (design_notice_at, wa_id)
    WHERE design_notice IS NOT NULL;
CREATE INDEX whatsapp_messages_thread
    ON whatsapp_messages (community_id, wa_id, created_at DESC);
CREATE INDEX whatsapp_messages_new_chat_day
    ON whatsapp_messages (community_id, sent_at)
    WHERE new_chat AND sent_at IS NOT NULL;
CREATE INDEX whatsapp_messages_connection_new_chat_day
    ON whatsapp_messages (community_id, connection_id, sent_at)
    WHERE new_chat AND sent_at IS NOT NULL;
CREATE INDEX whatsapp_messages_media_due
    ON whatsapp_messages (community_id, media_retry_at)
    WHERE media_state = 'pending';
-- Signal Story connections (migration 1009): the "verified webhook event in the last 24 hours"
-- read of the WhatsApp health check is one probe per number.
CREATE INDEX whatsapp_messages_connection_recent_event
    ON whatsapp_messages (community_id, connection_id, updated_at)
    WHERE state IN ('received', 'delivered', 'read');

-- An unknown Graph outcome must never be retried implicitly. The original message stays
-- `unconfirmed`; this record is the owner-only recovery trail, including any new replacement.
CREATE TABLE whatsapp_unknown_send_recoveries (
    community_id UUID NOT NULL REFERENCES communities(id),
    message_id UUID NOT NULL,
    checked_at TIMESTAMPTZ,
    checked_by BYTEA CHECK (checked_by IS NULL OR octet_length(checked_by) = 32),
    marked_delivered_at TIMESTAMPTZ,
    marked_delivered_by BYTEA CHECK (
        marked_delivered_by IS NULL OR octet_length(marked_delivered_by) = 32
    ),
    replacement_message_id UUID,
    replacement_created_at TIMESTAMPTZ,
    replacement_created_by BYTEA CHECK (
        replacement_created_by IS NULL OR octet_length(replacement_created_by) = 32
    ),
    PRIMARY KEY (community_id, message_id),
    FOREIGN KEY (community_id, message_id)
        REFERENCES whatsapp_messages (community_id, id),
    FOREIGN KEY (community_id, replacement_message_id)
        REFERENCES whatsapp_messages (community_id, id),
    CHECK (
        (replacement_message_id IS NULL)
        = (replacement_created_at IS NULL)
        AND (replacement_message_id IS NULL)
        = (replacement_created_by IS NULL)
    )
);

CREATE UNIQUE INDEX whatsapp_unknown_send_recoveries_replacement
    ON whatsapp_unknown_send_recoveries (community_id, replacement_message_id)
    WHERE replacement_message_id IS NOT NULL;

-- ── Money rails: payment links (docs/money-rails-pay-contract.md) ────────────
CREATE TABLE money_rails_connections (
    community_id UUID NOT NULL REFERENCES communities(id),
    id UUID NOT NULL,
    notice_id UUID NOT NULL,
    provider TEXT NOT NULL CHECK (length(provider) BETWEEN 1 AND 48),
    route TEXT NOT NULL CHECK (route IN ('api', 'browser')),
    status TEXT NOT NULL DEFAULT 'connected'
        CHECK (status IN ('connected', 'needs_attention', 'disconnected')),
    is_default BOOLEAN NOT NULL DEFAULT false,
    config JSONB NOT NULL,
    kek_id TEXT,
    sealed_api_key BYTEA,
    api_key_nonce BYTEA CHECK (api_key_nonce IS NULL OR octet_length(api_key_nonce) = 12),
    sealed_signing_secret BYTEA,
    signing_secret_nonce BYTEA
        CHECK (signing_secret_nonce IS NULL OR octet_length(signing_secret_nonce) = 12),
    created_by BYTEA NOT NULL CHECK (octet_length(created_by) = 32),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at TIMESTAMPTZ,
    PRIMARY KEY (community_id, id),
    UNIQUE (community_id, notice_id),
    CHECK ((sealed_api_key IS NULL) = (api_key_nonce IS NULL)),
    CHECK ((sealed_signing_secret IS NULL) = (signing_secret_nonce IS NULL)),
    CHECK ((sealed_api_key IS NULL AND sealed_signing_secret IS NULL) OR kek_id IS NOT NULL)
);

CREATE UNIQUE INDEX money_rails_connections_one_default
    ON money_rails_connections (community_id)
    WHERE is_default AND status <> 'disconnected';

-- The private side of a payment link card. The full address never enters an event; the head
-- carries only this row's opaque reference and a masked display. Rows are never updated: a
-- changed recipient is a new reference, so an approval stays pinned to the address it covered.
CREATE TABLE money_rails_recipients (
    community_id UUID NOT NULL REFERENCES communities(id),
    recipient_ref UUID NOT NULL,
    link_id UUID NOT NULL,
    channel TEXT NOT NULL CHECK (channel IN ('whatsapp', 'email')),
    address TEXT NOT NULL CHECK (length(address) BETWEEN 3 AND 254),
    name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 400),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, recipient_ref)
);

CREATE INDEX money_rails_recipients_link
    ON money_rails_recipients (community_id, link_id);

-- Durable work for a card: create the link, send the message, record payment evidence, expire
-- the link, close the browser window. One row per (card, kind); the sweeper leases due rows and
-- retries with a bounded backoff.
CREATE TABLE money_rails_jobs (
    community_id UUID NOT NULL REFERENCES communities(id),
    link_id UUID NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('create', 'send', 'evidence', 'expire', 'grant')),
    payload JSONB NOT NULL DEFAULT '{}'::jsonb,
    result JSONB,
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    next_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    lease_until TIMESTAMPTZ,
    last_error TEXT CHECK (last_error IS NULL OR length(last_error) <= 400),
    done_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, link_id, kind)
);

CREATE INDEX money_rails_jobs_due
    ON money_rails_jobs (next_at)
    WHERE done_at IS NULL;

-- Payment notices posted to a connection's private address. Raw bodies are kept 90 days and
-- then reduced to the evidence fields; the dedupe row stays so a replay is still a duplicate.
CREATE TABLE money_rails_notices (
    community_id UUID NOT NULL REFERENCES communities(id),
    id UUID NOT NULL,
    connection_id UUID NOT NULL,
    dedupe_key TEXT NOT NULL CHECK (length(dedupe_key) <= 300),
    received_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    body BYTEA CHECK (body IS NULL OR octet_length(body) <= 65536),
    signature_state TEXT NOT NULL
        CHECK (signature_state IN ('verified', 'invalid', 'unsigned', 'no_secret')),
    signature_header TEXT CHECK (signature_header IS NULL OR length(signature_header) <= 512),
    link_id UUID,
    reference TEXT CHECK (reference IS NULL OR length(reference) <= 200),
    amount_minor BIGINT,
    currency TEXT CHECK (currency IS NULL OR length(currency) = 3),
    judgement TEXT NOT NULL DEFAULT 'unmatched'
        CHECK (judgement IN ('unmatched', 'ignored', 'reported', 'verified')),
    reduced_at TIMESTAMPTZ,
    PRIMARY KEY (community_id, id),
    UNIQUE (community_id, connection_id, dedupe_key),
    FOREIGN KEY (community_id, connection_id)
        REFERENCES money_rails_connections (community_id, id)
);

CREATE INDEX money_rails_notices_link
    ON money_rails_notices (community_id, link_id)
    WHERE link_id IS NOT NULL;
CREATE INDEX money_rails_notices_rate
    ON money_rails_notices (community_id, connection_id, received_at DESC);
CREATE INDEX money_rails_notices_reduce
    ON money_rails_notices (received_at)
    WHERE body IS NOT NULL;

-- ── API tokens ────────────────────────────────────────────────────────────────
-- Conformance: "API tokens and NIP-98 replay". token_hash uniqueness scoped to
-- (community_id, token_hash); channel claims reference channels in same community.

CREATE TABLE api_tokens (
    community_id        UUID NOT NULL REFERENCES communities(id),
    id                  UUID NOT NULL DEFAULT gen_random_uuid(),
    token_hash          BYTEA NOT NULL,
    owner_pubkey        BYTEA NOT NULL,
    name                VARCHAR(255) NOT NULL,
    scopes              JSONB NOT NULL,
    channel_ids         JSONB,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    expires_at          TIMESTAMPTZ,
    last_used_at        TIMESTAMPTZ,
    revoked_at          TIMESTAMPTZ,
    revoked_by          BYTEA,
    created_by_self_mint BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (community_id, id),
    FOREIGN KEY (community_id, owner_pubkey) REFERENCES users (community_id, pubkey),
    CONSTRAINT chk_api_tokens_hash_len CHECK (LENGTH(token_hash) = 32)
);

CREATE UNIQUE INDEX idx_api_tokens_hash ON api_tokens (community_id, token_hash);

-- ── Rate limit violations ─────────────────────────────────────────────────────
-- OPERATOR-GLOBAL: a deployment-health / abuse table, never tenant-observable.
-- Listed in the lint allowlist. Carries community_id as an attribution label
-- only (nullable, no uniqueness over it).

CREATE TABLE rate_limit_violations (
    id              BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    community_id    UUID,
    pubkey          BYTEA,
    violation_at    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    limit_type      VARCHAR(64),
    limit_value     INT,
    actual_value    INT,
    action_taken    VARCHAR(64)
);

-- ── Thread metadata ───────────────────────────────────────────────────────────
-- Conformance: thread lookups filter by community before event matching.

CREATE TABLE thread_metadata (
    community_id            UUID NOT NULL REFERENCES communities(id),
    event_created_at        TIMESTAMPTZ NOT NULL,
    event_id                BYTEA NOT NULL,
    channel_id              UUID NOT NULL,
    parent_event_id         BYTEA,
    parent_event_created_at TIMESTAMPTZ,
    root_event_id           BYTEA,
    root_event_created_at   TIMESTAMPTZ,
    depth                   INT NOT NULL DEFAULT 0,
    reply_count             INT NOT NULL DEFAULT 0,
    descendant_count        INT NOT NULL DEFAULT 0,
    last_reply_at           TIMESTAMPTZ,
    broadcast               BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (community_id, event_created_at, event_id),
    FOREIGN KEY (community_id, channel_id) REFERENCES channels (community_id, id)
);

CREATE INDEX idx_thread_metadata_parent ON thread_metadata (community_id, parent_event_id);
CREATE INDEX idx_thread_metadata_root ON thread_metadata (community_id, root_event_id);
CREATE INDEX idx_thread_metadata_channel_depth
    ON thread_metadata (community_id, channel_id, depth, event_created_at);
CREATE INDEX idx_thread_metadata_event_id ON thread_metadata (community_id, event_id);

-- ── Reactions ─────────────────────────────────────────────────────────────────
-- Conformance: reactions filter by community before event/pubkey matching.

CREATE TABLE reactions (
    community_id        UUID NOT NULL REFERENCES communities(id),
    event_created_at    TIMESTAMPTZ NOT NULL,
    event_id            BYTEA NOT NULL,
    pubkey              BYTEA NOT NULL,
    emoji               VARCHAR(66) NOT NULL,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    removed_at          TIMESTAMPTZ,
    reaction_event_id   BYTEA,
    PRIMARY KEY (community_id, event_created_at, event_id, pubkey, emoji)
);

CREATE INDEX idx_reactions_event ON reactions (community_id, event_id, event_created_at);
CREATE INDEX idx_reactions_pubkey ON reactions (community_id, pubkey);
-- A reaction's source event id is unique within a community.
CREATE UNIQUE INDEX idx_reactions_source_event ON reactions (community_id, reaction_event_id)
    WHERE reaction_event_id IS NOT NULL;

-- ── Pubkey allowlist ──────────────────────────────────────────────────────────
-- Conformance: "Relay membership, pubkey allowlist, archived identities".
-- PK becomes (community_id, pubkey).

CREATE TABLE pubkey_allowlist (
    community_id UUID NOT NULL REFERENCES communities(id),
    pubkey      BYTEA NOT NULL,
    added_by    BYTEA,
    added_at    TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    note        TEXT,
    PRIMARY KEY (community_id, pubkey)
);

-- ── Relay members (NIP-43) ────────────────────────────────────────────────────
-- Conformance: membership gate, community-scoped. pubkey stored as hex TEXT
-- (unchanged wire form). PK (community_id, pubkey).

CREATE TABLE relay_members (
    community_id UUID NOT NULL REFERENCES communities(id),
    pubkey      TEXT NOT NULL,
    role        TEXT NOT NULL CHECK (role IN ('owner', 'admin', 'member')),
    added_by    TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, pubkey)
);

CREATE INDEX idx_relay_members_role ON relay_members (community_id, role);

-- ── Join policy acceptances ──────────────────────────────────────────────────
-- Durable evidence of the policy version accepted when an invite claim grants
-- relay membership. The composite foreign key keeps evidence bound to a live
-- member in the same community and removes it with that membership.

CREATE TABLE join_policy_acceptances (
    community_id UUID NOT NULL,
    pubkey TEXT NOT NULL,
    policy_version TEXT NOT NULL CHECK (length(policy_version) = 64),
    accepted_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, pubkey, policy_version),
    FOREIGN KEY (community_id, pubkey)
        REFERENCES relay_members (community_id, pubkey) ON DELETE CASCADE
);

-- ── Relay invites (use-limited invite links) ──────────────────────────────────
-- Conformance: durable invite records for atomic redemption, community-scoped.
-- Stores only SHA-256(code) as 32-byte BYTEA; never the reusable bearer code.
-- PK and UNIQUE both lead with community_id. max_uses NULL = unlimited.

CREATE TABLE relay_invites (
    community_id  UUID        NOT NULL REFERENCES communities(id),
    id           UUID        NOT NULL DEFAULT gen_random_uuid(),
    token_hash   BYTEA       NOT NULL CHECK (length(token_hash) = 32),
    role         TEXT        NOT NULL DEFAULT 'member' CHECK (role = 'member'),
    max_uses     INTEGER     CHECK (max_uses BETWEEN 1 AND 10000),
    use_count    INTEGER     NOT NULL DEFAULT 0 CHECK (use_count >= 0),
    expires_at   TIMESTAMPTZ NOT NULL,
    created_by   TEXT        NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, id),
    UNIQUE (community_id, token_hash),
    CHECK (max_uses IS NULL OR use_count <= max_uses)
);

CREATE INDEX relay_invites_expires_at_idx ON relay_invites (expires_at);

-- ── Archived identities (NIP-IA) ──────────────────────────────────────────────
-- Conformance: archive cannot hide a key in another community. PK scoped.

CREATE TABLE archived_identities (
    community_id      UUID NOT NULL REFERENCES communities(id),
    pubkey            TEXT NOT NULL,
    consent_path      TEXT NOT NULL CHECK (consent_path IN ('self', 'owner', 'admin')),
    actor             TEXT NOT NULL,
    reason            TEXT,
    replaced_by       TEXT,
    request_event_id  TEXT NOT NULL,
    archived_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, pubkey)
);

-- ── Audit log ─────────────────────────────────────────────────────────────────
-- Conformance: "Audit log and observability". Per-community hash chain:
-- uniqueness (community_id, seq) and (community_id, hash). One chain per tenant.
-- (Lane Audit/Dawn builds the chain logic; Lane 0 fixes the scoped schema.)

CREATE TABLE audit_log (
    community_id    UUID NOT NULL REFERENCES communities(id),
    seq             BIGINT NOT NULL,
    hash            BYTEA NOT NULL,
    prev_hash       BYTEA,
    action          VARCHAR(64) NOT NULL,
    actor_pubkey    BYTEA,
    object_id       TEXT,
    detail          JSONB,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    -- Signal Story activity lines (migration 1003).
    id              BIGINT GENERATED ALWAYS AS IDENTITY,
    actor_kind      TEXT,
    actor_id        TEXT,
    owner_admin_id  UUID,
    target_kind     TEXT,
    target_id       TEXT,
    PRIMARY KEY (community_id, seq),
    CONSTRAINT audit_log_activity_columns CHECK (
        (actor_kind IS NULL AND actor_id IS NULL AND owner_admin_id IS NULL
            AND target_kind IS NULL AND target_id IS NULL)
        OR (actor_kind IS NOT NULL AND target_kind IS NOT NULL AND target_id IS NOT NULL AND (
               (actor_kind = 'person' AND actor_id IS NOT NULL AND owner_admin_id IS NULL)
            OR (actor_kind = 'agent'  AND actor_id IS NOT NULL AND owner_admin_id IS NOT NULL)
            OR (actor_kind = 'system' AND actor_id IS NULL     AND owner_admin_id IS NULL)
        ))
    )
);

CREATE UNIQUE INDEX idx_audit_log_hash ON audit_log (community_id, hash);
CREATE INDEX idx_audit_log_activity_time
    ON audit_log (created_at DESC, id DESC) WHERE actor_kind IS NOT NULL;
CREATE INDEX idx_audit_log_activity_actor
    ON audit_log (actor_id, created_at DESC, id DESC) WHERE actor_kind IS NOT NULL;
CREATE INDEX idx_audit_log_activity_action
    ON audit_log (action, created_at DESC, id DESC) WHERE actor_kind IS NOT NULL;
CREATE INDEX idx_audit_log_activity_actor_action
    ON audit_log (actor_id, action, created_at DESC, id DESC) WHERE actor_kind IS NOT NULL;
CREATE INDEX idx_audit_log_activity_system_action
    ON audit_log (action, created_at DESC, id DESC) WHERE actor_kind = 'system';
CREATE UNIQUE INDEX idx_audit_log_community_id ON audit_log (community_id, id);

-- The log is append-only for everyone, owner included (migration 1003).
CREATE FUNCTION audit_log_refuse_change() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    executor_community TEXT := pg_catalog.current_setting('buzz.deletion_executor_community', true);
    executor_generation TEXT := pg_catalog.current_setting('buzz.deletion_fence_generation', true);
    table_owner NAME;
BEGIN
    -- The one path that removes rows: the community deletion executor purging a community.
    -- Every condition must hold:
    --   * it is a row DELETE (never UPDATE, never TRUNCATE);
    --   * the session is not the app role (session_user and current_user);
    --   * the session AND the current role are the table owner, the role the executor runs as;
    --   * the transaction presents the community's exact fence generation in the two settings
    --     the executor sets (any connection can set those, so they are only half of the proof);
    --   * the community is in a state the executor purges in: 'fenced' (the purge) or
    --     'tombstone' (a resumed purge), the same two states `verify_lease_and_fence` requires.
    -- `public.communities` is schema-qualified and the function pins its search_path with
    -- pg_temp LAST (a temporary table is otherwise looked up first), so a temporary table named
    -- communities cannot stand in for the real one. pgschema writes the body without the
    -- `public.` prefix, so the pinned path is what protects the schema.sql copy.
    IF TG_OP = 'DELETE'
       AND session_user <> 'ss_app'
       AND current_user <> 'ss_app'
       AND executor_community = OLD.community_id::TEXT
       AND executor_generation ~ '^[0-9]{1,18}$' THEN
        SELECT pg_catalog.pg_get_userbyid(c.relowner)
          INTO table_owner
          FROM pg_catalog.pg_class c
         WHERE c.oid = TG_RELID;
        IF session_user = table_owner
           AND current_user = table_owner
           AND EXISTS (
               SELECT 1 FROM public.communities c
                WHERE c.id = OLD.community_id
                  AND c.deletion_state IN ('fenced', 'tombstone')
                  AND c.deletion_fence_generation = executor_generation::BIGINT
           ) THEN
            RETURN OLD;
        END IF;
    END IF;
    RAISE EXCEPTION 'activity log is append-only';
END;
$$;

CREATE TRIGGER audit_log_append_only_rows
    BEFORE UPDATE OR DELETE ON audit_log
    FOR EACH ROW EXECUTE FUNCTION audit_log_refuse_change();
CREATE TRIGGER audit_log_append_only_truncate
    BEFORE TRUNCATE ON audit_log
    FOR EACH STATEMENT EXECUTE FUNCTION audit_log_refuse_change();

-- ── NIP-56 reports (kind:1984 ingest) ─────────────────────────────────────────
-- One row per accepted report event. Reports are signals, never triggers:
-- nothing auto-actions on them (NIP-56). Reporter identity is visible to
-- moderators in the queue but never revealed to the reported author.

CREATE TABLE moderation_reports (
    community_id        UUID NOT NULL REFERENCES communities(id),
    id                  UUID NOT NULL DEFAULT gen_random_uuid(),
    -- The signed kind:1984 event id (stored for audit/idempotency).
    report_event_id     BYTEA NOT NULL CHECK (length(report_event_id) = 32),
    reporter_pubkey     BYTEA NOT NULL CHECK (length(reporter_pubkey) = 32),
    -- What was reported. Exactly one target class per row (CHECK-enforced below).
    target_kind         TEXT NOT NULL CHECK (target_kind IN ('event', 'pubkey', 'blob')),
    target_event_id     BYTEA CHECK (target_event_id IS NULL OR length(target_event_id) = 32),
    target_pubkey       BYTEA CHECK (target_pubkey IS NULL OR length(target_pubkey) = 32),
    target_blob_sha256  BYTEA CHECK (target_blob_sha256 IS NULL OR length(target_blob_sha256) = 32),
    -- Channel inferred from an in-tenant target event row, when resolvable.
    channel_id          UUID,
    -- NIP-56 report type: illegal|nudity|malware|spam|impersonation|profanity|other.
    report_type         TEXT NOT NULL,
    -- Reporter's optional free-text context (mod-queue-only; never public).
    note                TEXT,
    status              TEXT NOT NULL DEFAULT 'open'
                        CHECK (status IN ('open', 'processing', 'resolved', 'dismissed', 'escalated')),
    -- Non-null when status='processing': the relay_admin_actions row that claimed this report.
    active_action_id    UUID,
    resolved_by         BYTEA,
    resolved_at         TIMESTAMPTZ,
    -- moderation_actions row that resolved this report, if any.
    action_id           UUID,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, id),
    -- Exactly one target class per row: target_kind is authoritative and the
    -- matching column (only) is populated. Queue/action code never guesses.
    CHECK (
        (target_kind = 'event'  AND target_event_id IS NOT NULL AND target_pubkey IS NULL     AND target_blob_sha256 IS NULL) OR
        (target_kind = 'pubkey' AND target_event_id IS NULL     AND target_pubkey IS NOT NULL AND target_blob_sha256 IS NULL) OR
        (target_kind = 'blob'   AND target_event_id IS NULL     AND target_pubkey IS NULL     AND target_blob_sha256 IS NOT NULL)
    ),
    -- Same-community channel provenance (channels are soft-deleted, never
    -- hard-deleted, so this FK cannot dangle).
    FOREIGN KEY (community_id, channel_id) REFERENCES channels (community_id, id)
);

-- Queue reads: open reports, newest first, per community.
CREATE INDEX idx_moderation_reports_status
    ON moderation_reports (community_id, status, created_at DESC);
-- Group-by-target for triage aggregation.
CREATE INDEX idx_moderation_reports_target_event
    ON moderation_reports (community_id, target_event_id)
    WHERE target_event_id IS NOT NULL;
CREATE INDEX idx_moderation_reports_target_pubkey
    ON moderation_reports (community_id, target_pubkey)
    WHERE target_pubkey IS NOT NULL;
-- Idempotency: one row per report event per community.
CREATE UNIQUE INDEX idx_moderation_reports_event
    ON moderation_reports (community_id, report_event_id);

-- ── Bans + timeouts (one restriction row per member) ──────────────────────────
-- Ban = connection block, enforced at the NIP-42 auth seam
-- ("blocked: you are banned from this community") + join/ingest surfaces.
-- Timeout = write-block only ("restricted: you are timed out until <ts>").
-- A row may be ban-only, timeout-only, or both over its lifetime.

CREATE TABLE community_bans (
    community_id    UUID NOT NULL REFERENCES communities(id),
    pubkey          BYTEA NOT NULL CHECK (length(pubkey) = 32),
    banned          BOOLEAN NOT NULL DEFAULT false,
    -- NULL + banned=true ⇒ permanent.
    ban_expires_at  TIMESTAMPTZ,
    ban_reason      TEXT,
    -- Write-block until this timestamp; NULL or past ⇒ not timed out.
    muted_until     TIMESTAMPTZ,
    mute_reason     TEXT,
    -- Moderator who last modified this row.
    actor_pubkey    BYTEA NOT NULL CHECK (length(actor_pubkey) = 32),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, pubkey)
);

-- ── Moderation audit ──────────────────────────────────────────────────────────
-- One row per accepted moderation action. Full detail (reporter identities,
-- private reasons, matched NIP-OA principal) stays mod/audit-only; the public
-- tombstone carries only action_id + reason_code + sanitized public_reason.

CREATE TABLE moderation_actions (
    community_id    UUID NOT NULL REFERENCES communities(id),
    id              UUID NOT NULL DEFAULT gen_random_uuid(),
    actor_pubkey    BYTEA NOT NULL CHECK (length(actor_pubkey) = 32),
    action          TEXT NOT NULL CHECK (action IN (
                        'delete_message', 'kick', 'ban', 'unban',
                        'timeout', 'untimeout', 'dismiss_report', 'escalate',
                        'resolve:delete', 'resolve:kick', 'resolve:ban',
                        'resolve:timeout')),
    target_pubkey   BYTEA CHECK (target_pubkey IS NULL OR length(target_pubkey) = 32),
    target_event_id BYTEA CHECK (target_event_id IS NULL OR length(target_event_id) = 32),
    channel_id      UUID,
    -- Machine-readable rule/reason code (e.g. "spam", "community_rule_3").
    reason_code     TEXT,
    -- Sanitized, safe for the public tombstone.
    public_reason   TEXT,
    -- Mod-only context; never leaves the audit surface.
    private_reason  TEXT,
    -- NIP-OA: which principal matched a ban ('self' | 'owner'); audit-only,
    -- the client never learns which.
    matched_principal TEXT CHECK (matched_principal IS NULL OR matched_principal IN ('self', 'owner')),
    -- Deployment authority type for HTTP-initiated actions.
    actor_authority   TEXT NOT NULL DEFAULT 'community'
                      CHECK (actor_authority IN ('community', 'relay_operator', 'relay_moderator')),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, id),
    FOREIGN KEY (community_id, channel_id) REFERENCES channels (community_id, id)
);

CREATE INDEX idx_moderation_actions_created
    ON moderation_actions (community_id, created_at DESC);
CREATE INDEX idx_moderation_actions_target_pubkey
    ON moderation_actions (community_id, target_pubkey)
    WHERE target_pubkey IS NOT NULL;

-- Same-community resolution provenance: a report can only be resolved by an
-- action row in its own community. Added after moderation_actions exists.
ALTER TABLE moderation_reports
    ADD FOREIGN KEY (community_id, action_id)
    REFERENCES moderation_actions (community_id, id);

-- ── Lint allowlist registry ───────────────────────────────────────────────────
-- The explicit registry of tables that are deliberately operator-global (NOT
-- tenant-scoped). The migration-lint harness reads this: any table NOT listed
-- here MUST carry a NOT NULL community_id and lead its uniques with it. Making
-- the allowlist a DB table (not a hard-coded list in the linter) keeps the
-- registry next to the schema it governs and reviewable in one migration diff.

CREATE TABLE _operator_global_tables (
    table_name  TEXT PRIMARY KEY,
    reason      TEXT NOT NULL
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('communities',           'the tenant registry itself; id IS the community key'),
    ('rate_limit_violations', 'deployment abuse/health; never tenant-observable; community_id is an attribution label only'),
    ('_operator_global_tables', 'the registry table itself');

-- ── Additive tenant tables represented in migrations 0002/0007/0017 ──────────
-- Keep desired-state schema parity with the embedded SQLx migration path.
CREATE TABLE git_repo_names (
    community_id  UUID NOT NULL REFERENCES communities(id),
    repo_id       TEXT NOT NULL,
    owner_pubkey  TEXT NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, repo_id)
);
CREATE INDEX idx_git_repo_names_owner ON git_repo_names (community_id, owner_pubkey);

CREATE TABLE parameterized_event_watermarks (
    community_id  UUID NOT NULL REFERENCES communities(id),
    kind          INT NOT NULL,
    pubkey        BYTEA NOT NULL,
    d_tag         TEXT NOT NULL,
    created_at    TIMESTAMPTZ NOT NULL,
    event_id      BYTEA NOT NULL,
    PRIMARY KEY (community_id, kind, pubkey, d_tag)
);
CREATE INDEX idx_event_mentions_community_event
    ON event_mentions (community_id, event_id);

CREATE TABLE product_feedback (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    community_id UUID REFERENCES communities(id) ON DELETE SET NULL,
    event_id BYTEA NOT NULL CHECK (length(event_id) = 32),
    submitter_pubkey BYTEA NOT NULL CHECK (length(submitter_pubkey) = 32),
    category TEXT CHECK (category IN ('bug', 'praise', 'needs-work')),
    body TEXT NOT NULL CHECK (length(btrim(body)) > 0),
    tags JSONB NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(tags) = 'array'),
    event_created_at TIMESTAMPTZ NOT NULL,
    received_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Operator-managed lifecycle status.
    status TEXT NOT NULL DEFAULT 'new' CHECK (status IN ('new', 'reviewed', 'archived')),
    UNIQUE (event_id)
);
CREATE INDEX idx_product_feedback_received
    ON product_feedback (received_at DESC, id);
CREATE INDEX idx_product_feedback_community_received
    ON product_feedback (community_id, received_at DESC, id);
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('product_feedback', 'deployment product inbox; community_id is provenance only');
-- NIP-PL effective lease state and durable wake outbox. Every key is led by
-- community_id: client-provided origin is confirmation only, never routing.
CREATE TABLE push_leases (
    community_id UUID NOT NULL REFERENCES communities(id),
    author BYTEA NOT NULL CHECK (length(author) = 32),
    installation_id TEXT NOT NULL CHECK (octet_length(installation_id) BETWEEN 1 AND 64),
    source_event_id BYTEA NOT NULL CHECK (length(source_event_id) = 32),
    source_created_at BIGINT NOT NULL,
    generation BIGINT NOT NULL CHECK (generation > 0),
    active BOOLEAN NOT NULL,
    endpoint_enabled BOOLEAN NOT NULL DEFAULT true,
    app_profile TEXT,
    endpoint_hash BYTEA CHECK (endpoint_hash IS NULL OR length(endpoint_hash) = 32),
    endpoint_grant TEXT,
    max_class TEXT CHECK (max_class IS NULL OR max_class IN ('silent','default','time_sensitive','urgent')),
    subscriptions JSONB,
    expires_at BIGINT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, author, installation_id),
    UNIQUE (community_id, source_event_id),
    CHECK ((active AND app_profile IS NOT NULL AND endpoint_hash IS NOT NULL AND endpoint_grant IS NOT NULL AND max_class IS NOT NULL AND subscriptions IS NOT NULL)
        OR (NOT active AND app_profile IS NULL AND endpoint_hash IS NULL AND endpoint_grant IS NULL AND max_class IS NULL AND subscriptions IS NULL))
);
CREATE UNIQUE INDEX push_leases_endpoint_unique
    ON push_leases (community_id, author, app_profile, endpoint_hash)
    WHERE active;
CREATE INDEX push_leases_expiry ON push_leases (community_id, expires_at) WHERE active;

CREATE TABLE push_wake_outbox (
    community_id UUID NOT NULL REFERENCES communities(id),
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    author BYTEA NOT NULL CHECK (length(author) = 32),
    installation_id TEXT NOT NULL,
    lease_generation BIGINT NOT NULL CHECK (lease_generation > 0),
    endpoint_hash BYTEA NOT NULL CHECK (length(endpoint_hash) = 32),
    event_id BYTEA NOT NULL CHECK (length(event_id) = 32),
    class TEXT NOT NULL CHECK (class IN ('silent','default','time_sensitive','urgent')),
    expires_at BIGINT NOT NULL,
    state TEXT NOT NULL DEFAULT 'pending' CHECK (state IN ('pending','sending','delivered','failed')),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    lease_until TIMESTAMPTZ,
    claim_id UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, id),
    FOREIGN KEY (community_id, author, installation_id)
        REFERENCES push_leases (community_id, author, installation_id),
    UNIQUE (community_id, endpoint_hash, event_id)
);
CREATE INDEX push_wake_outbox_due
    ON push_wake_outbox (community_id, next_attempt_at) WHERE state = 'pending';
CREATE INDEX push_wake_outbox_recovery
    ON push_wake_outbox (community_id, lease_until) WHERE state = 'sending';
-- Durable event-to-push matching follower. The trigger runs in the event insert
-- transaction, so every accepted persistent event has a crash-safe match job and
-- rejected/rolled-back events never do. Processing is idempotent through the
-- push_wake_outbox endpoint/event unique key.
CREATE TABLE push_match_queue (
    community_id UUID NOT NULL REFERENCES communities(id),
    event_id BYTEA NOT NULL CHECK (length(event_id) = 32),
    state TEXT NOT NULL DEFAULT 'pending' CHECK (state IN ('pending','matching')),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    lease_until TIMESTAMPTZ,
    claim_id UUID,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, event_id)
);
CREATE INDEX push_match_queue_due
    ON push_match_queue (next_attempt_at, created_at) WHERE state = 'pending';
CREATE INDEX push_match_queue_recovery
    ON push_match_queue (lease_until) WHERE state = 'matching';

-- T1b push gate (keep in sync with migrations/0023). Enqueue only when the
-- community has an active, endpoint-enabled, unexpired lease; the shared
-- advisory lock pairs with the exclusive lock taken by lease activations
-- (crates/buzz-db/src/push.rs) to close the lost-wake race.
CREATE FUNCTION enqueue_push_match_job() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    -- Keep this allowlist identical to the relay's validated NIP-PL descriptor.
    -- Centralizing it on the events table covers every durable producer,
    -- including internal paths that bypass live dispatch.
    IF NEW.kind IN (9, 40002, 45001, 45003) THEN
        PERFORM pg_advisory_xact_lock_shared(
            hashtextextended('buzz_push_gate:' || NEW.community_id::text, 0));
        IF EXISTS (
            SELECT 1 FROM push_leases
            WHERE community_id = NEW.community_id
              AND active
              AND endpoint_enabled
              AND expires_at > EXTRACT(EPOCH FROM now())::bigint
        ) THEN
            INSERT INTO push_match_queue (community_id, event_id)
            VALUES (NEW.community_id, NEW.id)
            ON CONFLICT DO NOTHING;
        END IF;
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER events_enqueue_push_match
AFTER INSERT ON events
FOR EACH ROW EXECUTE FUNCTION enqueue_push_match_job();

-- Channel TTL refresh (keep in sync with migrations/0024). Runs deferred, in
-- the transaction that makes a channel-scoped event durable, so a TTL
-- transition committed while ingest was in flight is never missed. The
-- per-channel advisory lock is SHARED here — permanent-channel commits admit
-- each other — and taken EXCLUSIVE by TTL transitions (update_channel in
-- crates/buzz-db/src/channel.rs), which forces the same total order the
-- 0022 row lock provided without serializing the hot path.
CREATE FUNCTION refresh_channel_ttl_after_event_insert() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    channel_ttl INTEGER;
BEGIN
    -- Kind 9007 creates the channel and initializes its deadline itself.
    IF NEW.channel_id IS NOT NULL AND NEW.kind <> 9007 THEN
        BEGIN
            PERFORM pg_advisory_xact_lock_shared(hashtextextended(
                'buzz_channel_ttl:' || NEW.community_id::text || ':' || NEW.channel_id::text, 0));

            SELECT ttl_seconds INTO channel_ttl
            FROM channels
            WHERE community_id = NEW.community_id AND id = NEW.channel_id;

            IF channel_ttl IS NOT NULL THEN
                UPDATE channels
                SET ttl_deadline = clock_timestamp() + make_interval(secs => ttl_seconds)
                WHERE community_id = NEW.community_id
                  AND id = NEW.channel_id
                  AND ttl_seconds IS NOT NULL
                  AND archived_at IS NULL
                  AND deleted_at IS NULL;
            END IF;
        EXCEPTION WHEN OTHERS THEN
            -- Preserve the existing best-effort contract: a TTL refresh failure
            -- must not reject an otherwise valid durable event.
            RAISE WARNING 'channel TTL refresh failed for community %, channel %: %',
                NEW.community_id, NEW.channel_id, SQLERRM;
        END;
    END IF;
    RETURN NULL;
END
$$;

CREATE CONSTRAINT TRIGGER events_refresh_channel_ttl
AFTER INSERT ON events
DEFERRABLE INITIALLY DEFERRED
FOR EACH ROW EXECUTE FUNCTION refresh_channel_ttl_after_event_insert();

-- Channel roster snapshot fence (keep in sync with migrations/0032).
-- Prevent mixed-version relay pods from publishing a stale NIP-29 member
-- snapshot after a newer canonical roster has been committed.
--
-- Old binaries already serialize kind 39002 replacement on the replacement
-- advisory key. This trigger adds the channel-membership key at INSERT time,
-- after that canonical key, and validates every p tag against the current
-- active membership set and roles. New binaries take both keys in the same
-- order before capture and replacement. Thus old and new writers remain
-- compatible during a rolling deploy.
CREATE OR REPLACE FUNCTION guard_channel_roster_snapshot()
RETURNS TRIGGER AS $$
DECLARE
    canonical_members TEXT[];
    snapshot_members TEXT[];
BEGIN
    IF NEW.kind <> 39002 OR NEW.channel_id IS NULL THEN
        RETURN NEW;
    END IF;

    PERFORM pg_advisory_xact_lock(hashtextextended(
        'buzz_channel_membership:' || NEW.community_id::text || ':' || NEW.channel_id::text,
        0
    ));

    SELECT COALESCE(
               array_agg(encode(cm.pubkey, 'hex') || ':' || cm.role::text ORDER BY cm.pubkey),
               ARRAY[]::TEXT[]
           )
      INTO canonical_members
      FROM channel_members cm
     WHERE cm.community_id = NEW.community_id
       AND cm.channel_id = NEW.channel_id
       AND cm.removed_at IS NULL;

    -- A roster is canonical only when every p tag uses the emitted four-field
    -- shape, contains a 32-byte hex pubkey and valid authoritative role, has no
    -- duplicate members, and exactly matches the active membership rows.
    IF EXISTS (
        SELECT 1
          FROM jsonb_array_elements(NEW.tags) AS roster_tag(tag_json)
         WHERE roster_tag.tag_json->>0 = 'p'
           AND (
               jsonb_array_length(roster_tag.tag_json) <> 4
               OR COALESCE(roster_tag.tag_json->>1, '') !~ '^[0-9a-fA-F]{64}$'
               OR roster_tag.tag_json->>2 <> ''
               OR COALESCE(roster_tag.tag_json->>3, '') NOT IN ('owner', 'admin', 'bot', 'member', 'guest')
           )
    ) THEN
        RAISE EXCEPTION 'kind 39002 roster contains an invalid p tag'
            USING ERRCODE = '23514';
    END IF;

    SELECT COALESCE(
               array_agg(
                   lower((roster_tag.tag_json->>1)) || ':' || (roster_tag.tag_json->>3)
                   ORDER BY decode((roster_tag.tag_json->>1), 'hex')
               ),
               ARRAY[]::TEXT[]
           )
      INTO snapshot_members
      FROM jsonb_array_elements(NEW.tags) AS roster_tag(tag_json)
     WHERE roster_tag.tag_json->>0 = 'p';

    IF snapshot_members IS DISTINCT FROM canonical_members THEN
        RAISE EXCEPTION 'kind 39002 roster does not match canonical channel membership'
            USING ERRCODE = '23514';
    END IF;

    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS trg_events_guard_channel_roster_snapshot ON events;
CREATE TRIGGER trg_events_guard_channel_roster_snapshot
    BEFORE INSERT ON events
    FOR EACH ROW EXECUTE FUNCTION guard_channel_roster_snapshot();


-- Replica-fence floor guard (keep in sync with migrations/0021). A deferred
-- constraint trigger re-checks, inside COMMIT processing, that channel-bearing
-- event rows are no older than `buzz.created_at_floor` seconds before commit
-- time (clock_timestamp(), NOT the transaction-frozen now()). This turns the
-- relay's ingest-time created_at envelope into a commit-time storage
-- invariant, which is what lets keyset-cursor pages below the replica fence
-- be served by a read replica without holes. Enforcement is armed per session
-- via the GUC (set by the relay's writer pool on connect); sessions without
-- the GUC (pg_restore, manual backfills) bypass it and must hold the replica
-- fence closed for their duration. The only structural exemption is
-- channel_id IS NULL: those rows never appear in keyset-paged windows.
CREATE FUNCTION events_created_at_floor_guard() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    floor_secs numeric := nullif(current_setting('buzz.created_at_floor', true), '')::numeric;
BEGIN
    IF floor_secs IS NOT NULL
       AND floor_secs > 0
       AND NEW.channel_id IS NOT NULL
       AND NEW.created_at < clock_timestamp() - make_interval(secs => floor_secs)
    THEN
        RAISE EXCEPTION
            'events.created_at % is more than % s before commit time %; below the replica-fence floor',
            NEW.created_at, floor_secs, clock_timestamp()
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NULL;
END
$$;

-- INSERT OR UPDATE OF: an UPDATE can move a previously exempt row into the
-- guarded set (channel_id NULL -> NOT NULL) or move a channel row's
-- created_at below the fence, so both mutation paths re-run the guard on the
-- NEW row. A created_at rewrite that crosses partition bounds runs as
-- DELETE + INSERT and hits the cloned AFTER INSERT guard on the destination
-- partition; an in-partition rewrite fires the UPDATE OF arm.
CREATE CONSTRAINT TRIGGER events_created_at_floor
    AFTER INSERT OR UPDATE OF created_at, channel_id ON events
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW
    EXECUTE FUNCTION events_created_at_floor_guard();

-- Durable, deployment-global authority for the public NIP-PL push gateway.
-- This state is intentionally outside relay community tenancy: installations
-- delegate to relay signing keys and may authorize multiple relay deployments.
CREATE TABLE push_gateway_challenges (
    id UUID PRIMARY KEY,
    challenge_hash BYTEA NOT NULL CHECK (length(challenge_hash) = 32),
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX push_gateway_challenges_expiry ON push_gateway_challenges (expires_at);

CREATE TABLE push_gateway_installations (
    id UUID PRIMARY KEY,
    app_attest_key_id BYTEA NOT NULL CHECK (octet_length(app_attest_key_id) BETWEEN 1 AND 128),
    app_attest_public_key BYTEA NOT NULL CHECK (octet_length(app_attest_public_key) BETWEEN 33 AND 256),
    assertion_counter BIGINT NOT NULL CHECK (assertion_counter BETWEEN 0 AND 4294967295),
    app_profile TEXT NOT NULL CHECK (app_profile = 'buzz-ios-dogfood'),
    token_ciphertext BYTEA NOT NULL CHECK (octet_length(token_ciphertext) BETWEEN 1 AND 2048),
    token_fingerprint BYTEA NOT NULL CHECK (length(token_fingerprint) = 32),
    endpoint_epoch BIGINT NOT NULL CHECK (endpoint_epoch > 0),
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX push_gateway_installations_active_app_attest_key
    ON push_gateway_installations (app_attest_key_id) WHERE revoked_at IS NULL;
CREATE UNIQUE INDEX push_gateway_installations_active_profile_token
    ON push_gateway_installations (app_profile, token_fingerprint) WHERE revoked_at IS NULL;
CREATE INDEX push_gateway_installations_expiry ON push_gateway_installations (expires_at) WHERE revoked_at IS NULL;

CREATE TABLE push_gateway_delegations (
    id UUID PRIMARY KEY,
    installation_id UUID NOT NULL REFERENCES push_gateway_installations(id),
    relay_pubkey BYTEA NOT NULL CHECK (length(relay_pubkey) = 32),
    endpoint_epoch BIGINT NOT NULL CHECK (endpoint_epoch > 0),
    generation BIGINT NOT NULL CHECK (generation > 0),
    not_before TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (installation_id, relay_pubkey),
    CHECK (not_before < expires_at)
);
CREATE INDEX push_gateway_delegations_expiry ON push_gateway_delegations (expires_at) WHERE revoked_at IS NULL;

CREATE TABLE push_gateway_endpoint_quotas (
    token_fingerprint BYTEA PRIMARY KEY CHECK (length(token_fingerprint) = 32),
    window_started_at TIMESTAMPTZ NOT NULL,
    admitted BIGINT NOT NULL CHECK (admitted >= 0),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX push_gateway_endpoint_quotas_updated ON push_gateway_endpoint_quotas (updated_at);

CREATE TABLE push_gateway_delivery_auth_replays (
    relay_pubkey BYTEA NOT NULL CHECK (length(relay_pubkey) = 32),
    auth_event_id BYTEA NOT NULL CHECK (length(auth_event_id) = 32),
    expires_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (relay_pubkey, auth_event_id)
);
CREATE INDEX push_gateway_delivery_auth_replays_expiry ON push_gateway_delivery_auth_replays (expires_at);

CREATE TABLE push_gateway_delivery_request_replays (
    relay_pubkey BYTEA NOT NULL CHECK (length(relay_pubkey) = 32),
    request_id UUID NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (relay_pubkey, request_id)
);
CREATE INDEX push_gateway_delivery_request_replays_expiry ON push_gateway_delivery_request_replays (expires_at);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('push_gateway_challenges', 'public gateway one-time challenges span relay communities'),
    ('push_gateway_installations', 'public gateway installation authority spans relay communities'),
    ('push_gateway_delegations', 'public gateway relay delegations span relay communities'),
    ('push_gateway_endpoint_quotas', 'public gateway endpoint abuse ceilings span relay communities'),
    ('push_gateway_delivery_auth_replays', 'public gateway signed-event replay admission spans relay communities'),
    ('push_gateway_delivery_request_replays', 'public gateway stable request-id admission spans relay communities');

-- ── Replica heartbeat (read-replica freshness fence) ─────────────────────────
-- Portable read-side freshness observation for the replica fence (see
-- crates/buzz-db/src/replica_fence.rs and migrations/0026). Exactly one row;
-- the single-row token UPDATE is the serialization point that makes tokens
-- globally commit-ordered across relay pods. `epoch` detects token resets
-- (restore/re-seed) so a stale retained token can never masquerade as fresh
-- coverage. Deployment-global by design: describes replication topology,
-- never tenant data.

CREATE TABLE replica_heartbeat (
    id    smallint PRIMARY KEY CHECK (id = 1),
    epoch uuid     NOT NULL DEFAULT gen_random_uuid(),
    token bigint   NOT NULL DEFAULT 0
) WITH (
    vacuum_truncate = false
);

INSERT INTO replica_heartbeat (id) VALUES (1);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('replica_heartbeat', 'single-row replication freshness token; describes deployment topology, never tenant data');

-- ── Whole-community deletion control plane (migration 0029) ─────────────────
CREATE TABLE community_deletion_requests (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    community_id UUID NOT NULL REFERENCES communities(id),
    community_host TEXT NOT NULL,
    stage TEXT NOT NULL DEFAULT 'submitted' CHECK (stage IN (
        'submitted', 'inventoried', 'approved', 'fenced', 'drained',
        'bindings_removed', 'postgres_purged', 'cache_purged',
        'logically_verified', 'retention_pending', 'aborted'
    )),
    requested_by TEXT NOT NULL,
    reason TEXT,
    schema_manifest JSONB,
    storage_manifest JSONB,
    destructive_storage_manifest JSONB,
    destructive_storage_frozen_at TIMESTAMPTZ,
    inventory_manifest JSONB,
    inventory_digest BYTEA CHECK (inventory_digest IS NULL OR length(inventory_digest) = 32),
    inventory_frozen_at TIMESTAMPTZ,
    fence_generation BIGINT CHECK (fence_generation IS NULL OR fence_generation > 0),
    lease_owner TEXT,
    lease_generation BIGINT NOT NULL DEFAULT 0 CHECK (lease_generation >= 0),
    lease_until TIMESTAMPTZ,
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    retry_count INTEGER NOT NULL DEFAULT 0 CHECK (retry_count >= 0),
    retry_stage TEXT CHECK (retry_stage IS NULL OR retry_stage IN (
        'approved', 'fenced', 'drained', 'bindings_removed',
        'postgres_purged', 'cache_purged', 'logically_verified'
    )),
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_error TEXT,
    last_error_at TIMESTAMPTZ,
    blocked_at TIMESTAMPTZ,
    blocked_reason TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    pre_quiesce_archived_at TIMESTAMPTZ,
    quiescing_started_at TIMESTAMPTZ,
    aborted_by TEXT,
    abort_reason TEXT,
    aborted_at TIMESTAMPTZ,
    completed_at TIMESTAMPTZ,
    CHECK ((blocked_at IS NULL) = (blocked_reason IS NULL)),
    CHECK ((stage = 'aborted') = (aborted_at IS NOT NULL)),
    CHECK ((aborted_at IS NULL) = (aborted_by IS NULL)),
    CHECK ((aborted_at IS NULL) = (abort_reason IS NULL)),
    CHECK ((inventory_frozen_at IS NULL) = (inventory_digest IS NULL)),
    UNIQUE (id, community_id, inventory_digest)
);
CREATE UNIQUE INDEX community_deletion_requests_active_community
    ON community_deletion_requests (community_id)
    WHERE stage <> 'aborted';
CREATE INDEX community_deletion_requests_runnable
    ON community_deletion_requests (next_attempt_at, created_at)
    WHERE blocked_at IS NULL
      AND stage IN ('approved', 'fenced', 'drained', 'bindings_removed',
                    'postgres_purged', 'cache_purged', 'logically_verified');
CREATE INDEX community_deletion_requests_lease
    ON community_deletion_requests (lease_until) WHERE lease_owner IS NOT NULL;

CREATE TABLE community_deletion_approvals (
    request_id UUID PRIMARY KEY,
    community_id UUID NOT NULL,
    inventory_digest BYTEA NOT NULL CHECK (length(inventory_digest) = 32),
    approved_by TEXT NOT NULL,
    note TEXT,
    approved_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    FOREIGN KEY (request_id, community_id, inventory_digest)
        REFERENCES community_deletion_requests(id, community_id, inventory_digest)
        ON DELETE RESTRICT
);

CREATE FUNCTION prevent_community_deletion_request_retargeting()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF NEW.community_id IS DISTINCT FROM OLD.community_id
        OR NEW.community_host IS DISTINCT FROM OLD.community_host
    THEN
        RAISE EXCEPTION 'community deletion target identity is immutable'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF OLD.inventory_frozen_at IS NOT NULL AND (
        NEW.schema_manifest IS DISTINCT FROM OLD.schema_manifest
        OR NEW.storage_manifest IS DISTINCT FROM OLD.storage_manifest
        OR NEW.inventory_manifest IS DISTINCT FROM OLD.inventory_manifest
        OR NEW.inventory_digest IS DISTINCT FROM OLD.inventory_digest
        OR NEW.inventory_frozen_at IS DISTINCT FROM OLD.inventory_frozen_at
    ) THEN
        RAISE EXCEPTION 'frozen community deletion inventory is immutable'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF OLD.destructive_storage_frozen_at IS NOT NULL AND (
        NEW.destructive_storage_manifest IS DISTINCT FROM OLD.destructive_storage_manifest
        OR NEW.destructive_storage_frozen_at IS DISTINCT FROM OLD.destructive_storage_frozen_at
    ) THEN
        RAISE EXCEPTION 'frozen destructive storage manifest is immutable'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER community_deletion_request_retargeting_guard
BEFORE UPDATE ON community_deletion_requests
FOR EACH ROW
EXECUTE FUNCTION prevent_community_deletion_request_retargeting();

CREATE FUNCTION prevent_community_deletion_approval_removal()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'community deletion approval evidence is immutable'
        USING ERRCODE = 'integrity_constraint_violation';
END;
$$;

CREATE TRIGGER community_deletion_approval_removal_guard
BEFORE UPDATE OR DELETE ON community_deletion_approvals
FOR EACH ROW
EXECUTE FUNCTION prevent_community_deletion_approval_removal();

CREATE TABLE community_deletion_checkpoints (
    request_id UUID NOT NULL REFERENCES community_deletion_requests(id) ON DELETE RESTRICT,
    sequence BIGINT GENERATED ALWAYS AS IDENTITY,
    stage TEXT NOT NULL,
    unit_key TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('started', 'completed', 'failed')),
    lease_generation BIGINT NOT NULL CHECK (lease_generation > 0),
    attempts INTEGER NOT NULL DEFAULT 1 CHECK (attempts > 0),
    detail JSONB NOT NULL DEFAULT '{}'::jsonb,
    error TEXT,
    started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    completed_at TIMESTAMPTZ,
    PRIMARY KEY (request_id, sequence),
    UNIQUE (request_id, stage, unit_key),
    CHECK ((status = 'completed') = (completed_at IS NOT NULL)),
    CHECK ((status = 'failed') = (error IS NOT NULL))
);

-- Frozen destructive key list, chunked out of the request row so a large
-- tenant (100k-1M objects) never materializes as one multi-hundred-MB JSONB
-- value. Rows are written once in the fenced stage, stamped `deleted_at` as
-- the executor confirms each chunk removed, and dropped at logical
-- verification. The request row keeps only per-prefix count/bytes/digest
-- summaries; the chunk stream must hash to those frozen digests.
CREATE TABLE community_deletion_manifest_keys (
    request_id UUID NOT NULL REFERENCES community_deletion_requests(id) ON DELETE CASCADE,
    chunk_no BIGINT NOT NULL CHECK (chunk_no >= 0),
    prefix TEXT NOT NULL,
    keys JSONB NOT NULL,
    deleted_at TIMESTAMPTZ,
    PRIMARY KEY (request_id, chunk_no)
);

-- Chunk content is immutable once written; the only permitted update is the
-- one-way deleted_at stamp. New chunks are permitted only while the request is
-- fenced and its destructive manifest remains unfrozen. Removal is permitted
-- only while the destructive manifest has not yet frozen (a retried partial
-- freeze rewrites its chunks) or once the request has passed logical
-- verification (terminal cleanup).
CREATE FUNCTION protect_community_deletion_manifest_keys()
RETURNS trigger
LANGUAGE plpgsql
AS $$
DECLARE
    frozen_at TIMESTAMPTZ;
    request_stage TEXT;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        IF NEW.request_id IS DISTINCT FROM OLD.request_id
            OR NEW.chunk_no IS DISTINCT FROM OLD.chunk_no
            OR NEW.prefix IS DISTINCT FROM OLD.prefix
            OR NEW.keys IS DISTINCT FROM OLD.keys
            OR OLD.deleted_at IS NOT NULL
        THEN
            RAISE EXCEPTION 'community deletion manifest key chunks are immutable'
                USING ERRCODE = 'integrity_constraint_violation';
        END IF;
        RETURN NEW;
    END IF;
    SELECT destructive_storage_frozen_at, stage
      INTO frozen_at, request_stage
      FROM community_deletion_requests
     WHERE id = CASE WHEN TG_OP = 'INSERT' THEN NEW.request_id ELSE OLD.request_id END
     FOR UPDATE;
    IF TG_OP = 'INSERT' THEN
        IF FOUND AND frozen_at IS NULL AND request_stage = 'fenced' THEN
            RETURN NEW;
        END IF;
        RAISE EXCEPTION 'community deletion manifest key chunks require an unfrozen fenced request'
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF NOT FOUND
        OR frozen_at IS NULL
        OR request_stage IN ('logically_verified', 'retention_pending')
    THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'community deletion manifest key chunks cannot be removed mid-execution'
        USING ERRCODE = 'integrity_constraint_violation';
END;
$$;

CREATE TRIGGER community_deletion_manifest_keys_guard
BEFORE INSERT OR UPDATE OR DELETE ON community_deletion_manifest_keys
FOR EACH ROW
EXECUTE FUNCTION protect_community_deletion_manifest_keys();

-- Fleet-wide object-store taxonomy sweep evidence. This is an independent
-- observability record: community deletion inventories only the target's owned
-- prefixes and does not gate submission or execution on sweep state.
CREATE TABLE storage_taxonomy_sweeps (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    started_at TIMESTAMPTZ NOT NULL,
    completed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    listed_objects BIGINT NOT NULL CHECK (listed_objects >= 0),
    unknown_object_count BIGINT NOT NULL CHECK (unknown_object_count >= 0),
    unknown_key_sample JSONB NOT NULL DEFAULT '[]'::jsonb,
    object_cap BIGINT NOT NULL CHECK (object_cap > 0),
    CHECK (completed_at >= started_at)
);
CREATE INDEX storage_taxonomy_sweeps_latest
    ON storage_taxonomy_sweeps (completed_at DESC);

CREATE TABLE community_serving_write_leases (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    community_id UUID NOT NULL REFERENCES communities(id),
    operation TEXT NOT NULL,
    owner TEXT NOT NULL,
    generation BIGINT NOT NULL DEFAULT 1 CHECK (generation > 0),
    -- Community fence generation observed when this lease was acquired.
    fence_generation BIGINT NOT NULL CHECK (fence_generation >= 0),
    lease_until TIMESTAMPTZ NOT NULL,
    heartbeat_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX community_serving_write_leases_active
    ON community_serving_write_leases (community_id, lease_until);

CREATE TABLE community_deletion_executor_heartbeats (
    executor_id TEXT PRIMARY KEY,
    mode TEXT NOT NULL CHECK (mode IN ('run', 'drain', 'worker')),
    request_id UUID REFERENCES community_deletion_requests(id) ON DELETE SET NULL,
    started_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    heartbeat_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    draining BOOLEAN NOT NULL DEFAULT false,
    stopped_at TIMESTAMPTZ
);
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('community_deletion_requests', 'deployment deletion lifecycle and frozen inventory'),
    ('community_deletion_approvals', 'deployment operator destructive approvals'),
    ('community_deletion_checkpoints', 'deployment deletion executor checkpoints and failures'),
    ('community_deletion_manifest_keys', 'deployment deletion frozen destructive key chunks'),
    ('storage_taxonomy_sweeps', 'deployment object-store taxonomy sweep evidence'),
    ('community_serving_write_leases', 'deployment serving side-effect leases drained by deletion'),
    ('community_deletion_executor_heartbeats', 'deployment deletion worker liveness');

CREATE FUNCTION community_deletion_lock_key(target UUID) RETURNS BIGINT
LANGUAGE SQL IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT hashtextextended('buzz-community-deletion:' || target::text, 0)
$$;
-- Keep the deletion control plane writable while its target tenant is fenced.
-- This predicate is the single SQL source of truth used by attachment and live
-- catalog validation.
CREATE FUNCTION community_write_fence_excluded_table(target NAME) RETURNS BOOLEAN
LANGUAGE SQL IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT target::TEXT = ANY (ARRAY[
        'community_deletion_requests', 'community_deletion_approvals',
        'community_deletion_checkpoints', 'community_serving_write_leases',
        'community_deletion_executor_heartbeats', 'product_feedback',
        'metrics_person_daily', 'metrics_agent_daily', 'metrics_ai_daily',
        'metrics_app_sessions_daily',
        'rate_limit_violations', 'account_ai_sessions'
    ]::TEXT[])
$$;

-- Fleet-wide writers filter candidates through this VOLATILE predicate in
-- the mutating statement so fenced tenants are skipped before row triggers run.
CREATE FUNCTION community_write_allowed(target UUID) RETURNS BOOLEAN
LANGUAGE plpgsql VOLATILE AS $$
DECLARE
    lifecycle TEXT;
BEGIN
    IF current_setting('transaction_isolation') <> 'read committed' THEN
        RAISE EXCEPTION 'community writes require READ COMMITTED isolation'
            USING ERRCODE = 'invalid_transaction_state';
    END IF;

    IF target IS NULL THEN
        RETURN true;
    END IF;

    PERFORM pg_advisory_xact_lock_shared(community_deletion_lock_key(target));
    SELECT deletion_state
      INTO lifecycle
      FROM communities
     WHERE id = target;
    RETURN FOUND AND lifecycle = 'active';
END
$$;

CREATE FUNCTION assert_community_write_allowed(target UUID) RETURNS VOID
LANGUAGE plpgsql AS $$
DECLARE
    lifecycle TEXT;
    generation BIGINT;
    executor_community TEXT;
    executor_generation TEXT;
    serving_community TEXT;
    serving_lease_id TEXT;
    serving_owner TEXT;
    serving_generation TEXT;
    serving_fence_generation TEXT;
    serving_lease_valid BOOLEAN := false;
BEGIN
    -- The fence proof requires a fresh statement snapshot after lock grant;
    -- pinned RR/Serializable snapshots can retain pre-fence authorization.
    IF current_setting('transaction_isolation') <> 'read committed' THEN
        RAISE EXCEPTION 'community writes require READ COMMITTED isolation'
            USING ERRCODE = 'invalid_transaction_state';
    END IF;

    -- Nullable operator-attribution rows without a tenant are unrelated.
    IF target IS NULL THEN
        RETURN;
    END IF;

    PERFORM pg_advisory_xact_lock_shared(community_deletion_lock_key(target));
    SELECT deletion_state, deletion_fence_generation
      INTO lifecycle, generation
      FROM communities
     WHERE id = target;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'community write rejected: community % is missing', target
            USING ERRCODE = 'object_not_in_prerequisite_state';
    END IF;

    -- Authorization is evaluated independently for every community checked.
    executor_community := current_setting('buzz.deletion_executor_community', true);
    executor_generation := current_setting('buzz.deletion_fence_generation', true);
    IF executor_community = target::TEXT
       AND executor_generation ~ '^[0-9]+$'
       AND executor_generation::BIGINT = generation THEN
        RETURN;
    END IF;

    -- A serving mutation admitted before quiescing may finish only while its
    -- exact durable lease remains current and bound to this fence generation.
    serving_community := current_setting('buzz.serving_write_community', true);
    serving_lease_id := current_setting('buzz.serving_write_lease_id', true);
    serving_owner := current_setting('buzz.serving_write_owner', true);
    serving_generation := current_setting('buzz.serving_write_generation', true);
    serving_fence_generation := current_setting('buzz.serving_write_fence_generation', true);
    IF lifecycle IN ('active', 'quiescing')
       AND serving_community = target::TEXT
       AND serving_lease_id ~ '^[0-9a-fA-F-]{36}$'
       AND serving_generation ~ '^[0-9]+$'
       AND serving_fence_generation ~ '^[0-9]+$'
       AND serving_fence_generation::BIGINT = generation THEN
        SELECT EXISTS(
            SELECT 1 FROM community_serving_write_leases lease
             WHERE lease.id = serving_lease_id::UUID
               AND lease.community_id = target
               AND lease.owner = serving_owner
               AND lease.generation = serving_generation::BIGINT
               AND lease.fence_generation = serving_fence_generation::BIGINT
               AND lease.lease_until >= now()
        ) INTO serving_lease_valid;
        IF serving_lease_valid THEN
            RETURN;
        END IF;
    END IF;

    IF lifecycle <> 'active' THEN
        RAISE EXCEPTION 'community write fenced: community % generation %', target, generation
            USING ERRCODE = 'object_not_in_prerequisite_state';
    END IF;
END
$$;

CREATE FUNCTION enforce_community_write_fence() RETURNS TRIGGER
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        PERFORM assert_community_write_allowed(NEW.community_id);
    ELSIF TG_OP = 'DELETE' THEN
        PERFORM assert_community_write_allowed(OLD.community_id);
    ELSIF OLD.community_id IS NOT DISTINCT FROM NEW.community_id THEN
        PERFORM assert_community_write_allowed(OLD.community_id);
    ELSIF OLD.community_id IS NULL THEN
        PERFORM assert_community_write_allowed(NEW.community_id);
    ELSIF NEW.community_id IS NULL THEN
        PERFORM assert_community_write_allowed(OLD.community_id);
    ELSIF OLD.community_id < NEW.community_id THEN
        PERFORM assert_community_write_allowed(OLD.community_id);
        PERFORM assert_community_write_allowed(NEW.community_id);
    ELSE
        PERFORM assert_community_write_allowed(NEW.community_id);
        PERFORM assert_community_write_allowed(OLD.community_id);
    END IF;

    RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
END
$$;

CREATE FUNCTION enforce_community_tombstone() RETURNS TRIGGER
LANGUAGE plpgsql AS $$
DECLARE
    executor_community TEXT := current_setting('buzz.deletion_executor_community', true);
    executor_generation TEXT := current_setting('buzz.deletion_fence_generation', true);
    expected_generation BIGINT;
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.deletion_state <> 'active' OR OLD.deleted_at IS NOT NULL THEN
            RAISE EXCEPTION 'community tombstones are permanent'
                USING ERRCODE = 'object_not_in_prerequisite_state';
        END IF;
        RETURN OLD;
    END IF;
    expected_generation := CASE WHEN NEW.deletion_fence_generation > OLD.deletion_fence_generation
        THEN NEW.deletion_fence_generation ELSE OLD.deletion_fence_generation END;
    IF executor_community = OLD.id::text AND executor_generation ~ '^[0-9]+$'
       AND executor_generation::BIGINT = expected_generation THEN RETURN NEW; END IF;
    IF OLD.deletion_state <> 'active' OR NEW.deletion_state <> OLD.deletion_state
       OR NEW.deletion_fence_generation <> OLD.deletion_fence_generation
       OR NEW.deleted_at IS DISTINCT FROM OLD.deleted_at THEN
        RAISE EXCEPTION 'community tombstone mutation rejected: community % generation %',
            OLD.id, OLD.deletion_fence_generation
            USING ERRCODE = 'object_not_in_prerequisite_state';
    END IF;
    RETURN NEW;
END
$$;
CREATE TRIGGER communities_deletion_tombstone BEFORE UPDATE OR DELETE ON communities
FOR EACH ROW EXECUTE FUNCTION enforce_community_tombstone();
-- Attach the universal fence to one community-scoped relation. Future
-- migrations must invoke this helper explicitly after CREATE/ALTER introduces
-- community_id; the migration lint enforces that contract.
CREATE FUNCTION attach_community_write_fence(target REGCLASS) RETURNS VOID
LANGUAGE plpgsql AS $$
DECLARE
    relation_name NAME;
BEGIN
    SELECT c.relname
      INTO relation_name
      FROM pg_class c
      JOIN pg_namespace n ON n.oid = c.relnamespace
     WHERE c.oid = target
       AND n.nspname = current_schema()
       AND c.relkind IN ('r', 'p')
       AND NOT c.relispartition;
    IF NOT FOUND THEN
        RAISE EXCEPTION 'community write fence target % is not a table in the current schema', target
            USING ERRCODE = 'wrong_object_type';
    END IF;
    IF community_write_fence_excluded_table(relation_name) THEN
        RETURN;
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_attribute
         WHERE attrelid = target AND attname = 'community_id' AND NOT attisdropped
    ) THEN
        RAISE EXCEPTION 'community write fence target % has no community_id', target
            USING ERRCODE = 'undefined_column';
    END IF;
    IF NOT EXISTS (
        SELECT 1 FROM pg_trigger
         WHERE tgrelid = target
           AND tgname = 'community_write_fence_' || relation_name
           AND NOT tgisinternal
    ) THEN
        EXECUTE format(
            'CREATE TRIGGER %I BEFORE INSERT OR UPDATE OR DELETE ON %s '
            'FOR EACH ROW EXECUTE FUNCTION enforce_community_write_fence()',
            'community_write_fence_' || relation_name,
            target
        );
    END IF;
END
$$;

-- Attach the universal fence to every existing table carrying community_id,
-- including deployment-private sidecars whose community_id is provenance.
DO $$
DECLARE
    target REGCLASS;
BEGIN
    FOR target IN
        SELECT c.oid::REGCLASS
          FROM pg_class c
          JOIN pg_namespace n ON n.oid = c.relnamespace
          JOIN pg_attribute a ON a.attrelid = c.oid
         WHERE n.nspname = current_schema()
           AND c.relkind IN ('r', 'p')
           AND NOT c.relispartition
           AND a.attname = 'community_id'
           AND NOT a.attisdropped
           AND NOT community_write_fence_excluded_table(c.relname)
         ORDER BY c.oid::REGCLASS::TEXT
    LOOP
        PERFORM attach_community_write_fence(target);
    END LOOP;
END
$$;

-- Desired-state schema application does not replay migration history, so keep
-- these explicit calls as first-class catalog declarations. They also make the
-- fence contract visible to migration linting instead of hiding it only in the
-- dynamic bootstrap loop above.
SELECT attach_community_write_fence('api_tokens');
SELECT attach_community_write_fence('archived_identities');
SELECT attach_community_write_fence('audit_log');
SELECT attach_community_write_fence('business_proposal_conversion_claims');
SELECT attach_community_write_fence('company_work_watchdog_deliveries');
SELECT attach_community_write_fence('cloud_agents');
SELECT attach_community_write_fence('cloud_agent_ops');
SELECT attach_community_write_fence('cofounder_wakes');
SELECT attach_community_write_fence('discovery_usage');
SELECT attach_community_write_fence('whatsapp_settings');
SELECT attach_community_write_fence('whatsapp_connections');
SELECT attach_community_write_fence('whatsapp_templates');
SELECT attach_community_write_fence('whatsapp_contacts');
SELECT attach_community_write_fence('whatsapp_suppressions');
SELECT attach_community_write_fence('whatsapp_business_stops');
SELECT attach_community_write_fence('whatsapp_batches');
SELECT attach_community_write_fence('whatsapp_messages');
SELECT attach_community_write_fence('whatsapp_unknown_send_recoveries');
SELECT attach_community_write_fence('money_rails_connections');
SELECT attach_community_write_fence('money_rails_recipients');
SELECT attach_community_write_fence('money_rails_jobs');
SELECT attach_community_write_fence('money_rails_notices');
SELECT attach_community_write_fence('channel_members');
SELECT attach_community_write_fence('channels');
SELECT attach_community_write_fence('community_bans');
SELECT attach_community_write_fence('delivery_log');
SELECT attach_community_write_fence('event_mentions');
SELECT attach_community_write_fence('events');
SELECT attach_community_write_fence('git_repo_names');
SELECT attach_community_write_fence('join_policy_acceptances');
SELECT attach_community_write_fence('moderation_actions');
SELECT attach_community_write_fence('moderation_reports');
SELECT attach_community_write_fence('parameterized_event_watermarks');
SELECT attach_community_write_fence('pubkey_allowlist');
SELECT attach_community_write_fence('push_leases');
SELECT attach_community_write_fence('push_match_queue');
SELECT attach_community_write_fence('push_wake_outbox');
SELECT attach_community_write_fence('reactions');
SELECT attach_community_write_fence('relay_invites');
SELECT attach_community_write_fence('relay_members');
SELECT attach_community_write_fence('scheduled_workflow_fires');
SELECT attach_community_write_fence('subscriptions');
SELECT attach_community_write_fence('thread_metadata');
SELECT attach_community_write_fence('users');
SELECT attach_community_write_fence('workflow_approvals');
SELECT attach_community_write_fence('workflow_agent_waits');
SELECT attach_community_write_fence('workflow_runs');
SELECT attach_community_write_fence('workflows');

-- ── Relay operator/moderator roster ──────────────────────────────────────────
-- Deployment-level principals staffed via the admin API. Config-backed operators
-- (RELAY_OPERATOR_PUBKEYS, RELAY_OWNER_PUBKEY owner-fallback) are NOT seeded here;
-- they are authoritative in config and outrank any DB row.

CREATE TABLE relay_operators (
    pubkey      BYTEA NOT NULL PRIMARY KEY CHECK (length(pubkey) = 32),
    role        TEXT NOT NULL CHECK (role IN ('operator', 'moderator')),
    added_by    BYTEA NOT NULL CHECK (length(added_by) = 32),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('relay_operators', 'deployment-global operator/moderator roster; no community_id intentionally');

-- ── Relay admin actions (HTTP enforcement state machine) ──────────────────────
-- One row per HTTP report-resolution enforcement action. Tracks the durable
-- state machine from claim → enforcing → succeeded|failed|cancelled.

CREATE TABLE relay_admin_actions (
    id              UUID NOT NULL PRIMARY KEY DEFAULT gen_random_uuid(),
    report_id       UUID NOT NULL,
    report_community_id UUID NOT NULL,
    -- Client-generated idempotency key (signed in NIP-98 request body).
    request_id      UUID NOT NULL,
    -- Principal who claimed the report.
    actor_pubkey    BYTEA NOT NULL CHECK (length(actor_pubkey) = 32),
    actor_role      TEXT NOT NULL CHECK (actor_role IN ('operator', 'moderator')),
    -- The enforcement action requested.
    action          TEXT NOT NULL,
    reason          TEXT,
    -- Timeout expiration for timeout actions; NULL otherwise.
    timeout_until   TIMESTAMPTZ,
    -- Durable state machine: pending → enforcing → succeeded|failed|cancelled.
    state           TEXT NOT NULL DEFAULT 'pending'
                    CHECK (state IN ('pending', 'enforcing', 'succeeded', 'failed', 'cancelled')),
    -- Step marker: the last durably committed mutation step (NULL = none yet).
    -- Values: 'mutation_committed' (core DB mutation done), 'artifacts_done' (tombstone/notice done).
    step_marker     TEXT CHECK (step_marker IN ('mutation_committed', 'artifacts_done')),
    -- Principal who cancelled a pre-mutation failed action; NULL until cancelled.
    -- Attributes the cancel transition on the action row itself, mirroring
    -- moderation_reports.resolved_by for report resolution.
    cancelled_by    BYTEA CHECK (cancelled_by IS NULL OR length(cancelled_by) = 32),
    -- Error from the last failure, if any.
    error_message   TEXT,
    -- Per-action exclusive lease (migration 0037): fences concurrent same-request
    -- retries and lets the recovery worker claim/re-drive stranded actions.
    action_lease_token      UUID,
    action_lease_expires_at TIMESTAMPTZ,
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Report-scoped idempotency: one action per (report, request_id).
    UNIQUE (report_community_id, report_id, request_id),
    FOREIGN KEY (report_community_id, report_id)
        REFERENCES moderation_reports (community_id, id)
);

CREATE INDEX idx_relay_admin_actions_report
    ON relay_admin_actions (report_community_id, report_id);
CREATE INDEX idx_relay_admin_actions_state
    ON relay_admin_actions (state)
    WHERE state IN ('pending', 'enforcing');
-- Recovery worker (migration 0037): find stranded actions by lease expiry.
CREATE INDEX idx_relay_admin_actions_lease
    ON relay_admin_actions (action_lease_expires_at)
    WHERE state IN ('pending', 'enforcing');

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('relay_admin_actions', 'deployment-global enforcement state machine; community_id is embedded in report FK');

-- ── Relay admin outbox (durable enforcement delivery) ────────────────────────
-- Transactional outbox for durable artifact/notice delivery.

CREATE TABLE relay_admin_outbox (
    id          UUID NOT NULL PRIMARY KEY DEFAULT gen_random_uuid(),
    action_id   UUID NOT NULL REFERENCES relay_admin_actions(id),
    -- Delivery task type: 'tombstone' | 'system_message' | 'reporter_notice'.
    task_type   TEXT NOT NULL,
    -- Task payload (JSON).
    payload     JSONB NOT NULL DEFAULT '{}'::jsonb,
    -- Lease-based delivery: held_by identifies the worker pod.
    held_by     TEXT,
    lease_expires_at TIMESTAMPTZ,
    -- Delivery state: pending → delivered | failed.
    state       TEXT NOT NULL DEFAULT 'pending'
                CHECK (state IN ('pending', 'delivered', 'failed')),
    -- Deduplication key: prevents re-creating an artifact after delivery.
    dedup_key   TEXT UNIQUE,
    error_message TEXT,
    -- Retryable delivery with backoff (migration 0037): failures reschedule via
    -- retry_after rather than terminating immediately.
    attempt_count INT NOT NULL DEFAULT 0,
    retry_after   TIMESTAMPTZ,
    -- Per-claim ownership fence (migration 0038): completion/failure updates
    -- require the token written at claim time, so a stale worker cannot overwrite
    -- a newer worker's terminal update.
    outbox_claim_token UUID,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX idx_relay_admin_outbox_action
    ON relay_admin_outbox (action_id);
CREATE INDEX idx_relay_admin_outbox_pending
    ON relay_admin_outbox (retry_after, created_at)
    WHERE state = 'pending';

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('relay_admin_outbox', 'deployment-global enforcement artifact delivery queue');

-- ── Relay operator audit (append-only roster mutation trail) ─────────────────
-- One row per PUT/DELETE /operators/{pubkey} mutation. The roster is the
-- deployment-wide root of trust and its mutations overwrite/remove in place;
-- this append-only trail records who granted, elevated, or revoked whom, and
-- when, so privilege changes are as auditable as the enforcement actions those
-- principals perform. Written only inside the upsert/delete transactions; no
-- UPDATE/DELETE path.

CREATE TABLE relay_operator_audit (
    id            UUID NOT NULL PRIMARY KEY DEFAULT gen_random_uuid(),
    actor_pubkey  BYTEA NOT NULL CHECK (length(actor_pubkey) = 32),
    target_pubkey BYTEA NOT NULL CHECK (length(target_pubkey) = 32),
    op            TEXT NOT NULL CHECK (op IN ('grant', 'revoke')),
    prev_role     TEXT CHECK (prev_role IN ('operator', 'moderator')),
    new_role      TEXT CHECK (new_role IN ('operator', 'moderator')),
    -- created_at is wall-clock occurrence time (clock_timestamp()), informational
    -- only — not monotonic, so it never establishes order. `seq` is the sole
    -- chronology key: mutations write their audit row under the serializing lock,
    -- so identity order equals the true privilege chain. Reads use ORDER BY seq.
    created_at    TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    seq           BIGINT GENERATED ALWAYS AS IDENTITY
);

CREATE INDEX idx_relay_operator_audit_target
    ON relay_operator_audit (target_pubkey, seq);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('relay_operator_audit', 'deployment-global append-only roster mutation audit trail; no community_id intentionally');

-- ── Storage accounting snapshot ─────────────────────────────────────────────
-- Deployment-global singleton produced by the isolated S3 accounting worker.

CREATE TABLE storage_accounting_snapshots (
    singleton BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (singleton),
    snapshot JSONB NOT NULL CHECK (jsonb_typeof(snapshot) = 'object'),
    completed_at TIMESTAMPTZ NOT NULL DEFAULT transaction_timestamp(),
    duration_ms BIGINT NOT NULL CHECK (duration_ms >= 0),
    max_objects BIGINT NOT NULL CHECK (max_objects > 0),
    code_sha TEXT NOT NULL CHECK (octet_length(code_sha) BETWEEN 1 AND 128)
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('storage_accounting_snapshots', 'deployment-global completed media accounting handoff');

-- ── Deployment-global account identities and mail delivery ──────────────────
-- Account identities and server-held key custody span every community on the
-- relay deployment. Email codes and queued mail are likewise not tenant data.

CREATE TABLE accounts (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    email TEXT NOT NULL CHECK (email = lower(btrim(email)) AND length(email) <= 254),
    email_verified_at TIMESTAMPTZ,
    pubkey TEXT NOT NULL UNIQUE CHECK (pubkey ~ '^[0-9a-f]{64}$'),
    password_hash TEXT,
    wrapped_dek BYTEA NOT NULL CHECK (octet_length(wrapped_dek) >= 28),
    kek_id TEXT NOT NULL CHECK (length(kek_id) BETWEEN 1 AND 64),
    sealed_nsec BYTEA NOT NULL CHECK (octet_length(sealed_nsec) >= 16),
    nonce BYTEA NOT NULL CHECK (octet_length(nonce) = 12),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_signin_at TIMESTAMPTZ,
    failed_attempts INTEGER NOT NULL DEFAULT 0 CHECK (failed_attempts >= 0),
    locked_until TIMESTAMPTZ
);
CREATE UNIQUE INDEX accounts_email_lower_key ON accounts (lower(email));

CREATE TABLE account_google_identities (
    sub TEXT PRIMARY KEY CHECK (length(sub) BETWEEN 1 AND 255),
    account_id UUID NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    email TEXT NOT NULL CHECK (email = lower(btrim(email)) AND length(email) <= 254),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX account_google_identities_account_idx ON account_google_identities (account_id);

CREATE TABLE account_codes (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    account_id UUID NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    purpose TEXT NOT NULL CHECK (purpose IN ('verify_email', 'reset_password')),
    code_hash BYTEA NOT NULL CHECK (octet_length(code_hash) = 32),
    expires_at TIMESTAMPTZ NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts BETWEEN 0 AND 5),
    consumed_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX account_codes_one_active_purpose
    ON account_codes (account_id, purpose) WHERE consumed_at IS NULL;
CREATE INDEX account_codes_expiry_idx ON account_codes (expires_at);

CREATE TABLE account_mail_outbox (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    account_id UUID NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    code_id UUID NOT NULL UNIQUE REFERENCES account_codes(id) ON DELETE CASCADE,
    recipient TEXT NOT NULL CHECK (length(recipient) <= 254),
    purpose TEXT NOT NULL CHECK (purpose IN ('verify_email', 'reset_password')),
    code_ciphertext BYTEA NOT NULL CHECK (octet_length(code_ciphertext) >= 16),
    nonce BYTEA NOT NULL CHECK (octet_length(nonce) = 12),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    next_attempt_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    lease_until TIMESTAMPTZ,
    attempts BIGINT NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    claim_token UUID,
    delivered_at TIMESTAMPTZ,
    last_error_code TEXT CHECK (last_error_code IS NULL OR length(last_error_code) <= 64)
);
CREATE INDEX account_mail_outbox_due_idx
    ON account_mail_outbox (next_attempt_at, created_at)
    WHERE delivered_at IS NULL;

-- Used only by COLONY_MAIL_SINK=log in development and CI. Production mail
-- delivery never writes plaintext verification codes to this table.
CREATE TABLE account_test_mail (
    outbox_id UUID PRIMARY KEY REFERENCES account_mail_outbox(id) ON DELETE CASCADE,
    account_id UUID NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    recipient TEXT NOT NULL CHECK (length(recipient) <= 254),
    purpose TEXT NOT NULL CHECK (purpose IN ('verify_email', 'reset_password')),
    code TEXT NOT NULL CHECK (code ~ '^[0-9]{6}$'),
    delivered_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('accounts', 'deployment-global identities and server-held signing-key custody'),
    ('account_google_identities', 'deployment-global provider links to account identities'),
    ('account_codes', 'deployment-global one-time account recovery and verification codes'),
    ('account_mail_outbox', 'deployment-global durable account email delivery retry queue'),
    ('account_test_mail', 'development and CI account mail sink; not tenant-visible');

-- Deployment-global PayFast checkout, settlement, and account credit records.
CREATE TABLE account_credit_ledger (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    account_id UUID NOT NULL REFERENCES accounts(id) ON DELETE RESTRICT,
    entry_type TEXT NOT NULL CHECK (entry_type IN ('purchase', 'usage', 'refund', 'adjustment')),
    amount_nanousd BIGINT NOT NULL CHECK (amount_nanousd <> 0),
    source_id TEXT NOT NULL CHECK (length(source_id) BETWEEN 1 AND 200),
    reference TEXT CHECK (reference IS NULL OR length(reference) <= 200),
    description TEXT NOT NULL CHECK (length(description) BETWEEN 1 AND 256),
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(metadata) = 'object'),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (account_id, source_id)
);
CREATE INDEX account_credit_ledger_history_idx
    ON account_credit_ledger (account_id, created_at DESC, id DESC);
CREATE INDEX account_credit_ledger_usage_idx
    ON account_credit_ledger (account_id, created_at DESC)
    WHERE entry_type = 'usage' AND amount_nanousd < 0;

CREATE TABLE account_payment_intents (
    reference TEXT PRIMARY KEY CHECK (length(reference) BETWEEN 1 AND 200),
    account_id UUID NOT NULL REFERENCES accounts(id) ON DELETE RESTRICT,
    idempotency_key UUID NOT NULL,
    provider TEXT NOT NULL,
    pack_id TEXT NOT NULL CHECK (length(pack_id) BETWEEN 1 AND 64),
    charge_minor_units BIGINT NOT NULL CHECK (charge_minor_units > 0),
    charge_currency TEXT NOT NULL,
    grant_nanousd BIGINT NOT NULL CHECK (grant_nanousd > 0),
    status TEXT NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'paid', 'delayed', 'failed', 'cancelled', 'uncertain')),
    provider_payment_id TEXT UNIQUE,
    provider_status TEXT CHECK (provider_status IS NULL OR length(provider_status) <= 64),
    paid_minor_units BIGINT CHECK (paid_minor_units IS NULL OR paid_minor_units >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT account_payment_intents_provider_currency_check CHECK (
        (provider = 'payfast' AND charge_currency = 'ZAR') OR
        (provider = 'stripe' AND charge_currency = 'USD')
    ),
    CONSTRAINT account_payment_intents_provider_payment_id_check CHECK (
        provider_payment_id IS NULL OR
        (provider = 'payfast' AND provider_payment_id ~ '^[0-9]{1,32}$') OR
        (provider = 'stripe' AND provider_payment_id ~ '^cs_[A-Za-z0-9_]{1,197}$')
    ),
    UNIQUE (account_id, idempotency_key)
);
CREATE UNIQUE INDEX account_payment_intents_one_open_idx
    ON account_payment_intents (account_id)
    WHERE status IN ('pending', 'delayed', 'uncertain');
CREATE INDEX account_payment_intents_history_idx
    ON account_payment_intents (account_id, created_at DESC, reference DESC);

CREATE TABLE account_site_subscriptions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    account_id UUID NOT NULL REFERENCES accounts(id) ON DELETE RESTRICT,
    site_id TEXT NOT NULL CHECK (length(site_id) BETWEEN 1 AND 128),
    reference TEXT NOT NULL UNIQUE CHECK (length(reference) BETWEEN 1 AND 200),
    idempotency_key UUID NOT NULL,
    provider TEXT NOT NULL CHECK (provider = 'payfast'),
    provider_token TEXT UNIQUE CHECK (
        provider_token IS NULL OR provider_token ~ '^[A-Za-z0-9-]{1,36}$'
    ),
    status TEXT NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'active', 'delayed', 'failed', 'cancelled', 'uncertain')),
    monthly_usd_cents INTEGER NOT NULL DEFAULT 1000 CHECK (monthly_usd_cents = 1000),
    monthly_zar_cents BIGINT NOT NULL CHECK (monthly_zar_cents >= 500),
    provider_status TEXT CHECK (provider_status IS NULL OR length(provider_status) <= 64),
    last_provider_payment_id TEXT CHECK (
        last_provider_payment_id IS NULL OR last_provider_payment_id ~ '^[0-9]{1,32}$'
    ),
    provider_cycles_complete INTEGER NOT NULL DEFAULT 0 CHECK (provider_cycles_complete >= 0),
    last_provider_payment_cycle INTEGER NOT NULL DEFAULT 0 CHECK (last_provider_payment_cycle >= 0),
    cancel_requested_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (account_id, idempotency_key)
);
CREATE UNIQUE INDEX account_site_subscriptions_one_current_idx
    ON account_site_subscriptions (account_id, site_id)
    WHERE status IN ('pending', 'active', 'delayed', 'failed', 'uncertain');
CREATE INDEX account_site_subscriptions_history_idx
    ON account_site_subscriptions (account_id, created_at DESC, id DESC);

CREATE TABLE account_site_subscription_payments (
    provider_payment_id TEXT PRIMARY KEY CHECK (provider_payment_id ~ '^[0-9]{1,32}$'),
    subscription_id UUID NOT NULL REFERENCES account_site_subscriptions(id) ON DELETE RESTRICT,
    provider_status TEXT NOT NULL CHECK (length(provider_status) BETWEEN 1 AND 64),
    status TEXT NOT NULL CHECK (status IN ('paid', 'delayed', 'failed', 'cancelled', 'uncertain')),
    amount_zar_cents BIGINT CHECK (amount_zar_cents IS NULL OR amount_zar_cents >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX account_site_subscription_payments_history_idx
    ON account_site_subscription_payments (subscription_id, created_at DESC, provider_payment_id DESC);

CREATE TABLE account_payment_notifications (
    event_id TEXT PRIMARY KEY,
    provider TEXT NOT NULL DEFAULT 'payfast' CHECK (provider IN ('payfast', 'stripe')),
    charge_currency TEXT NOT NULL DEFAULT 'ZAR' CHECK (charge_currency ~ '^[A-Z]{3}$'),
    reference TEXT CHECK (reference IS NULL OR length(reference) <= 200),
    provider_payment_id TEXT,
    provider_status TEXT NOT NULL CHECK (length(provider_status) <= 64),
    amount_minor_units BIGINT CHECK (amount_minor_units IS NULL OR amount_minor_units >= 0),
    result TEXT NOT NULL CHECK (result IN (
        'processing', 'applied', 'already_applied', 'unmatched', 'uncertain', 'duplicate_payment'
    )),
    CONSTRAINT account_payment_notifications_event_id_check CHECK (
        (provider = 'payfast' AND event_id ~ '^[0-9a-f]{64}$') OR
        (provider = 'stripe' AND event_id ~ '^evt_[A-Za-z0-9_]{1,196}$')
    ),
    CONSTRAINT account_payment_notifications_provider_payment_id_check CHECK (
        provider_payment_id IS NULL OR
        (provider = 'payfast' AND provider_payment_id ~ '^[0-9]{1,32}$') OR
        (provider = 'stripe' AND provider_payment_id ~ '^cs_[A-Za-z0-9_]{1,197}$')
    ),
    received_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    processed_at TIMESTAMPTZ
);
CREATE INDEX account_payment_notifications_reference_idx
    ON account_payment_notifications (reference, received_at DESC)
    WHERE reference IS NOT NULL;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('account_credit_ledger', 'deployment-global account credit balance and server-confirmed usage'),
    ('account_payment_intents', 'deployment-global PayFast credit checkout and settlement state'),
    ('account_site_subscriptions', 'deployment-global PayFast website hosting subscriptions'),
    ('account_site_subscription_payments', 'deployment-global PayFast subscription payment history'),
    ('account_payment_notifications', 'deployment-global idempotent PayFast ITN processing journal');

-- Private managed-session inference billing, independent of checkout providers.
CREATE TABLE account_ai_sessions (
    id UUID PRIMARY KEY,
    account_id UUID NOT NULL REFERENCES accounts(id) ON DELETE RESTRICT,
    community_id UUID NOT NULL REFERENCES communities(id) ON DELETE RESTRICT,
    agent_pubkey BYTEA NOT NULL CHECK (octet_length(agent_pubkey) = 32),
    expires_at TIMESTAMPTZ NOT NULL,
    revoked BOOLEAN NOT NULL DEFAULT false,
    cloud BOOLEAN NOT NULL DEFAULT false,
    paid_allowed BOOLEAN NOT NULL DEFAULT false
);
CREATE INDEX account_ai_active_sessions ON account_ai_sessions(account_id, expires_at) WHERE NOT revoked;
CREATE TABLE account_ai_requests (
    id UUID PRIMARY KEY,
    account_id UUID NOT NULL REFERENCES accounts(id) ON DELETE RESTRICT,
    session_id UUID NOT NULL REFERENCES account_ai_sessions(id) ON DELETE RESTRICT,
    upstream_id TEXT NOT NULL CHECK (length(upstream_id) BETWEEN 1 AND 64),
    body_sha256 TEXT NOT NULL CHECK (body_sha256 ~ '^[0-9a-f]{64}$'),
    reserved_nanousd BIGINT NOT NULL CHECK (reserved_nanousd > 0 AND reserved_nanousd <= 400000000),
    charged_nanousd BIGINT CHECK (charged_nanousd >= 0 AND charged_nanousd <= reserved_nanousd),
    generation_id TEXT CHECK (generation_id IS NULL OR length(generation_id) BETWEEN 1 AND 200),
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'settled', 'estimated')),
    usage JSONB NOT NULL DEFAULT '{}'::jsonb,
    observed_nanousd BIGINT CHECK (observed_nanousd >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    settled_at TIMESTAMPTZ,
    next_retry_at TIMESTAMPTZ NOT NULL DEFAULT now() + interval '15 seconds',
    recovery_attempts INTEGER NOT NULL DEFAULT 0 CHECK (recovery_attempts BETWEEN 0 AND 16),
    model TEXT GENERATED ALWAYS AS (NULLIF(left(usage ->> 'model', 120), '')) STORED,
    input_tokens BIGINT GENERATED ALWAYS AS (
        CASE WHEN usage ->> 'prompt_tokens' ~ '^[0-9]{1,15}$'
             THEN (usage ->> 'prompt_tokens')::bigint END
    ) STORED,
    output_tokens BIGINT GENERATED ALWAYS AS (
        CASE WHEN usage ->> 'completion_tokens' ~ '^[0-9]{1,15}$'
             THEN (usage ->> 'completion_tokens')::bigint END
    ) STORED,
    UNIQUE (upstream_id, generation_id),
    CHECK ((status <> 'pending') = (charged_nanousd IS NOT NULL))
);
CREATE UNIQUE INDEX account_ai_one_session_request ON account_ai_requests(session_id) WHERE status = 'pending';
CREATE INDEX account_ai_pending_account ON account_ai_requests(account_id) WHERE status = 'pending';
CREATE INDEX account_ai_recovery_due ON account_ai_requests(next_retry_at) WHERE status = 'pending';
CREATE INDEX account_ai_request_history ON account_ai_requests(account_id, created_at DESC);
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('account_ai_sessions', 'deployment-global payer authorization bound to a managed agent and community'),
    ('account_ai_requests', 'deployment-global durable AI spend reservation and reconciliation journal');
CREATE INDEX account_ai_requests_created ON account_ai_requests (created_at);

-- Each account gets one starter credit, the first time it puts an agent in the cloud.
CREATE TABLE cloud_starter_grants (
    account_id UUID PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
    granted_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('cloud_starter_grants', 'deployment-global once-per-account cloud starter credit marker');

-- Operator admin: precomputed counts for the admin boards (docs/admin-api-contract.md).
--
-- Every table here is deployment-global (operator-only reads), holds counts, ids and
-- timestamps only, and never a message, a WhatsApp text or lead data. The rollup tables are
-- rebuilt idempotently by the relay's metrics job, so a day can always be recomputed from
-- events, users and the AI journal; the collector tables are written live by the relay.

-- One row per UTC day: the headline people and business counts.
CREATE TABLE metrics_daily_active (
    day DATE PRIMARY KEY,
    dau INTEGER NOT NULL CHECK (dau >= 0),
    wau INTEGER NOT NULL CHECK (wau >= 0),
    mau INTEGER NOT NULL CHECK (mau >= 0),
    people_total INTEGER NOT NULL CHECK (people_total >= 0),
    new_people INTEGER NOT NULL CHECK (new_people >= 0),
    new_accounts INTEGER NOT NULL CHECK (new_accounts >= 0),
    businesses_total INTEGER NOT NULL CHECK (businesses_total >= 0),
    businesses_archived INTEGER NOT NULL CHECK (businesses_archived >= 0),
    businesses_active_7d INTEGER NOT NULL CHECK (businesses_active_7d >= 0),
    businesses_created INTEGER NOT NULL CHECK (businesses_created >= 0),
    agents_total INTEGER NOT NULL CHECK (agents_total >= 0),
    agents_scout INTEGER NOT NULL CHECK (agents_scout >= 0),
    agents_active_7d INTEGER NOT NULL CHECK (agents_active_7d >= 0),
    agents_never_started INTEGER NOT NULL CHECK (agents_never_started >= 0),
    -- false while the day is still running (refreshed every 15 minutes), true once finalised.
    is_final BOOLEAN NOT NULL DEFAULT false,
    computed_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Which humans were active in which business on which day (a count of events, no content).
-- DAU, WAU and MAU are distinct pubkeys over this table, so the nightly job scans one day of
-- events, never a 30 day window.
CREATE TABLE metrics_person_daily (
    day DATE NOT NULL,
    community_id UUID NOT NULL,
    pubkey BYTEA NOT NULL CHECK (octet_length(pubkey) = 32),
    human_events INTEGER NOT NULL CHECK (human_events > 0),
    last_event_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (day, community_id, pubkey)
);
CREATE INDEX metrics_person_daily_by_community ON metrics_person_daily (community_id, day);
CREATE INDEX metrics_person_daily_by_person ON metrics_person_daily (pubkey, day);

-- Per agent per day: events published, and the mention-to-answer pairs behind the
-- "answers within 5 minutes" rate (an answer is a reply by that agent in the same channel).
CREATE TABLE metrics_agent_daily (
    day DATE NOT NULL,
    community_id UUID NOT NULL,
    agent_pubkey BYTEA NOT NULL CHECK (octet_length(agent_pubkey) = 32),
    events INTEGER NOT NULL DEFAULT 0 CHECK (events >= 0),
    last_event_at TIMESTAMPTZ,
    mentions INTEGER NOT NULL DEFAULT 0 CHECK (mentions >= 0),
    answered_5m INTEGER NOT NULL DEFAULT 0 CHECK (answered_5m >= 0 AND answered_5m <= mentions),
    answer_seconds_sum BIGINT NOT NULL DEFAULT 0 CHECK (answer_seconds_sum >= 0),
    PRIMARY KEY (day, community_id, agent_pubkey)
);
CREATE INDEX metrics_agent_daily_by_community ON metrics_agent_daily (community_id, day);

-- Free AI gateway usage per day per business per model, from the AI journal.
CREATE TABLE metrics_ai_daily (
    day DATE NOT NULL,
    community_id UUID NOT NULL,
    model TEXT NOT NULL DEFAULT '',
    requests BIGINT NOT NULL CHECK (requests >= 0),
    settled BIGINT NOT NULL CHECK (settled >= 0),
    estimated BIGINT NOT NULL CHECK (estimated >= 0),
    rejected BIGINT NOT NULL CHECK (rejected >= 0),
    input_tokens BIGINT NOT NULL CHECK (input_tokens >= 0),
    output_tokens BIGINT NOT NULL CHECK (output_tokens >= 0),
    charged_nanousd BIGINT NOT NULL CHECK (charged_nanousd >= 0),
    PRIMARY KEY (day, community_id, model)
);
CREATE INDEX metrics_ai_daily_by_community ON metrics_ai_daily (community_id, day);

-- App opens: one row per person per business per day, written when a WebSocket connection
-- authenticates. A new session starts when the previous connection was over 30 minutes ago.
-- app_version is the desktop's own version from the AUTH event's client tag, when it sent one.
CREATE TABLE metrics_app_sessions_daily (
    day DATE NOT NULL,
    community_id UUID NOT NULL,
    pubkey BYTEA NOT NULL CHECK (octet_length(pubkey) = 32),
    sessions INTEGER NOT NULL DEFAULT 1 CHECK (sessions >= 1),
    connections INTEGER NOT NULL DEFAULT 1 CHECK (connections >= 1),
    first_seen_at TIMESTAMPTZ NOT NULL,
    last_seen_at TIMESTAMPTZ NOT NULL,
    app_version TEXT CHECK (app_version IS NULL OR char_length(app_version) BETWEEN 1 AND 40),
    PRIMARY KEY (day, community_id, pubkey)
);
CREATE INDEX metrics_app_sessions_daily_by_person ON metrics_app_sessions_daily (pubkey, day);

-- Relay HTTP responses per hour per route template: the 5xx counter.
CREATE TABLE metrics_http_hourly (
    hour TIMESTAMPTZ NOT NULL,
    route TEXT NOT NULL CHECK (char_length(route) BETWEEN 1 AND 200),
    requests BIGINT NOT NULL DEFAULT 0 CHECK (requests >= 0),
    errors_4xx BIGINT NOT NULL DEFAULT 0 CHECK (errors_4xx >= 0),
    errors_5xx BIGINT NOT NULL DEFAULT 0 CHECK (errors_5xx >= 0),
    PRIMARY KEY (hour, route)
);

-- How each free AI gateway request ended, per hour: answered, handed to the next model,
-- refused, timed out. handed_on is true when more than one model was called.
CREATE TABLE metrics_gateway_outcomes_hourly (
    hour TIMESTAMPTZ NOT NULL,
    outcome TEXT NOT NULL CHECK (char_length(outcome) BETWEEN 1 AND 40),
    handed_on BOOLEAN NOT NULL,
    requests BIGINT NOT NULL DEFAULT 0 CHECK (requests >= 0),
    PRIMARY KEY (hour, outcome, handed_on)
);

-- Append-only record of operator reads of the admin boards. Roster changes keep their own
-- trail in relay_operator_audit; this one holds reads only (actor, route, time).
CREATE TABLE relay_operator_read_audit (
    id UUID NOT NULL PRIMARY KEY DEFAULT gen_random_uuid(),
    actor_pubkey BYTEA NOT NULL CHECK (octet_length(actor_pubkey) = 32),
    route TEXT NOT NULL CHECK (char_length(route) BETWEEN 1 AND 200),
    read_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX relay_operator_read_audit_recent ON relay_operator_read_audit (read_at DESC);

-- Append-only audit for the allowlisted emailed operator-session flow. It has
-- only keyed identity hashes: the code, code hash, and salt are short-lived
-- Redis state and never enter the durable audit database.
CREATE TABLE relay_operator_email_login_audit (
    id UUID NOT NULL PRIMARY KEY DEFAULT gen_random_uuid(),
    operation TEXT NOT NULL CHECK (operation IN ('start', 'verify')),
    outcome TEXT NOT NULL CHECK (char_length(outcome) BETWEEN 1 AND 64),
    email_hash BYTEA NOT NULL CHECK (octet_length(email_hash) = 32),
    ip_bucket_hash BYTEA NOT NULL CHECK (octet_length(ip_bucket_hash) = 32),
    created_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX relay_operator_email_login_audit_recent
    ON relay_operator_email_login_audit (created_at DESC);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('metrics_daily_active', 'deployment-global daily people and business rollup for the operator admin'),
    ('metrics_person_daily', 'deployment-global per-person activity counts for the operator admin'),
    ('metrics_agent_daily', 'deployment-global per-agent activity and answer counts for the operator admin'),
    ('metrics_ai_daily', 'deployment-global free AI gateway rollup for the operator admin'),
    ('metrics_app_sessions_daily', 'deployment-global app session counter for the operator admin'),
    ('metrics_http_hourly', 'deployment-global relay HTTP response counter'),
    ('metrics_gateway_outcomes_hourly', 'deployment-global free AI gateway outcome counter'),
    ('relay_operator_read_audit', 'deployment-global append-only record of operator admin reads'),
    ('relay_operator_email_login_audit', 'deployment-global append-only audit for emailed operator-session attempts');

-- Signal Story Phase 4 (migrations 1300 to 1309): posts, requests, add-ons, going live, billing,
-- leaving and revenue. Keep this section in step with those migrations; the schema parity test in
-- buzz-db compares a database built from this file (plus the reconcile script) with one built by
-- running every migration. The app role's grants and REVOKEs (1300 to 1306, 1309) cannot be
-- written here: they are in scripts/reconcile-schema-after-pgschema.sql.
-- The business and thread ids that point at other phases' tables are plain uuids (migration 1307
-- is reserved for those keys).

CREATE TABLE ss_posts (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id      UUID        NOT NULL,
    week_start       DATE        NOT NULL,
    slot             SMALLINT    NOT NULL CHECK (slot >= 1),
    goes_out_at      TIMESTAMPTZ NOT NULL,
    visible_from     TIMESTAMPTZ NOT NULL,
    body             TEXT        NOT NULL,
    image_media_id   UUID,
    image_source     TEXT        CHECK (image_source IN ('client_photo', 'stock', 'generated')),
    targets          TEXT[]      NOT NULL
                     CHECK (cardinality(targets) >= 1 AND targets <@ ARRAY['facebook', 'instagram']),
    mode             TEXT        NOT NULL CHECK (mode IN ('client_posts', 'we_post')),
    status           TEXT        NOT NULL DEFAULT 'made'
                     CHECK (status IN ('made', 'held', 'ready', 'client_ok', 'client_fix',
                                       'scheduled', 'posted', 'skipped')),
    client_answer    TEXT        NOT NULL DEFAULT 'none' CHECK (client_answer IN ('none', 'ok', 'fix')),
    fix_note         TEXT,
    scheduled_at     TIMESTAMPTZ,
    posted_at        TIMESTAMPTZ,
    posted_url       TEXT,
    proof_media_id   UUID,
    made_by_job      UUID,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_posts_image_has_source CHECK (image_media_id IS NULL OR image_source IS NOT NULL),
    CONSTRAINT ss_posts_slot_unique UNIQUE (business_id, week_start, slot)
);

CREATE INDEX ss_posts_goes_out_open_idx
    ON ss_posts (goes_out_at)
    WHERE status IN ('ready', 'client_ok', 'scheduled');

CREATE INDEX ss_posts_week_idx ON ss_posts (week_start, status);

CREATE TABLE ss_post_weeks (
    business_id   UUID        NOT NULL,
    week_start    DATE        NOT NULL,
    status        TEXT        NOT NULL DEFAULT 'made'
                  CHECK (status IN ('made', 'ready_to_schedule', 'partly_scheduled', 'scheduled')),
    made_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    scheduled_at  TIMESTAMPTZ,
    job_id        UUID,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (business_id, week_start)
);

CREATE INDEX ss_post_weeks_open_idx
    ON ss_post_weeks (week_start)
    WHERE status IN ('ready_to_schedule', 'partly_scheduled');

CREATE TABLE ss_client_prefs (
    business_id      UUID        PRIMARY KEY,
    approve_first    BOOLEAN     NOT NULL DEFAULT false,
    notice_messages  BOOLEAN     NOT NULL DEFAULT true,
    notice_posts     BOOLEAN     NOT NULL DEFAULT true,
    notice_payments  BOOLEAN     NOT NULL DEFAULT true,
    notice_changes   BOOLEAN     NOT NULL DEFAULT true,
    language         TEXT        NOT NULL DEFAULT 'en' CHECK (language IN ('en', 'fr')),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE ss_requests (
    id                   UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id          UUID        NOT NULL,
    kind                 TEXT        NOT NULL
                         CHECK (kind IN ('change', 'photos', 'brand', 'add_more', 'passed_on')),
    topic                TEXT,
    body                 TEXT        NOT NULL,
    came_in_through      TEXT        NOT NULL,
    via_entrepreneur_id  UUID,
    with_party           TEXT        NOT NULL
                         CHECK (with_party IN ('admin', 'designer', 'publisher', 'success',
                                               'client', 'person')),
    with_person_id       UUID,
    status               TEXT        NOT NULL DEFAULT 'open'
                         CHECK (status IN ('open', 'needs_you', 'being_done', 'answered', 'done',
                                           'cancelled')),
    thread_id            UUID,
    job_id               UUID,
    done_at              TIMESTAMPTZ,
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_requests_person_is_named CHECK ((with_party = 'person') = (with_person_id IS NOT NULL))
);

CREATE INDEX ss_requests_status_idx ON ss_requests (status, created_at DESC, id DESC);

CREATE INDEX ss_requests_business_idx ON ss_requests (business_id, created_at DESC, id DESC);

CREATE INDEX ss_requests_done_idx ON ss_requests (done_at) WHERE done_at IS NOT NULL;

CREATE TABLE ss_request_files (
    request_id  UUID        NOT NULL REFERENCES ss_requests (id),
    media_id    UUID        NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (request_id, media_id)
);

CREATE TABLE ss_addons (
    id                    UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id           UUID        NOT NULL,
    kind                  TEXT        NOT NULL
                          CHECK (kind IN ('posting', 'google_care', 'whatsapp_assistant',
                                          'menu_orders', 'person_support', 'ads')),
    price_cents           BIGINT      NOT NULL CHECK (price_cents >= 0),
    status                TEXT        NOT NULL DEFAULT 'setting_up'
                          CHECK (status IN ('setting_up', 'waiting_client', 'running', 'cancelled')),
    step                  TEXT,
    with_party            TEXT        NOT NULL
                          CHECK (with_party IN ('admin', 'designer', 'publisher', 'success',
                                                'client', 'person')),
    since                 TIMESTAMPTZ NOT NULL DEFAULT now(),
    started_on            DATE,
    part_month_charge_id  UUID,
    ended_on              DATE,
    created_at            TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX ss_addons_one_active_idx
    ON ss_addons (business_id, kind)
    WHERE status <> 'cancelled';

CREATE INDEX ss_addons_setup_idx
    ON ss_addons (since)
    WHERE status IN ('setting_up', 'waiting_client');

CREATE TABLE ss_client_access (
    business_id      UUID        PRIMARY KEY,
    facebook         TEXT        NOT NULL DEFAULT 'missing'
                     CHECK (facebook IN ('missing', 'have', 'claiming', 'pointing',
                                         'waiting_login', 'not_needed')),
    instagram        TEXT        NOT NULL DEFAULT 'missing'
                     CHECK (instagram IN ('missing', 'have', 'claiming', 'pointing',
                                          'waiting_login', 'not_needed')),
    google_profile   TEXT        NOT NULL DEFAULT 'missing'
                     CHECK (google_profile IN ('missing', 'have', 'claiming', 'pointing',
                                               'waiting_login', 'not_needed')),
    website_address  TEXT        NOT NULL DEFAULT 'missing'
                     CHECK (website_address IN ('missing', 'have', 'claiming', 'pointing',
                                                'waiting_login', 'not_needed')),
    nudged_at        TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_client_access_open_idx
    ON ss_client_access (nudged_at NULLS FIRST)
    WHERE facebook IN ('missing', 'claiming', 'waiting_login')
       OR instagram IN ('missing', 'claiming', 'waiting_login')
       OR google_profile IN ('missing', 'claiming', 'waiting_login')
       OR website_address IN ('missing', 'claiming', 'waiting_login');

CREATE TABLE ss_golive (
    business_id   UUID        PRIMARY KEY,
    address       TEXT,
    address_mode  TEXT        CHECK (address_mode IN ('we_buy', 'has_login', 'has_no_login',
                                                      'not_sure')),
    step          TEXT        NOT NULL DEFAULT 'waiting_to_start'
                  CHECK (step IN ('waiting_to_start', 'buying_address', 'waiting_login',
                                  'cannot_login', 'pointing', 'checks_before_live', 'live')),
    step_since    TIMESTAMPTZ NOT NULL DEFAULT now(),
    live_at       TIMESTAMPTZ,
    renews_on     DATE,
    nudged_at     TIMESTAMPTZ,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_golive_step_idx ON ss_golive (step, step_since);

CREATE INDEX ss_golive_renews_idx ON ss_golive (renews_on) WHERE renews_on IS NOT NULL;

CREATE TABLE ss_client_roles (
    account_id   UUID        PRIMARY KEY,
    business_id  UUID        NOT NULL,
    role         TEXT        NOT NULL CHECK (role IN ('owner', 'helper')),
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_client_roles_business_idx ON ss_client_roles (business_id);

CREATE TABLE ss_charges (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id       UUID        NOT NULL,
    kind              TEXT        NOT NULL
                      CHECK (kind IN ('cycle', 'retry', 'addon_part_month', 'upgrade_part_month',
                                      'fix_now', 'buyout')),
    cycle_end         DATE        NOT NULL,
    attempt           SMALLINT    NOT NULL DEFAULT 0 CHECK (attempt >= 0),
    amount_cents      BIGINT      NOT NULL CHECK (amount_cents >= 0),
    credit_used_cents BIGINT      NOT NULL DEFAULT 0 CHECK (credit_used_cents >= 0),
    lines             JSONB       NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(lines) = 'array'),
    reference         TEXT        NOT NULL CHECK (reference ~ '^SS.+'),
    idempotency_key   TEXT        NOT NULL CHECK (length(idempotency_key) > 0),
    status            TEXT        NOT NULL DEFAULT 'pending'
                      CHECK (status IN ('pending', 'paid', 'declined', 'errored', 'simulated')),
    payment_id        UUID,
    decline_code      TEXT,
    due_on            DATE        NOT NULL,
    attempted_at      TIMESTAMPTZ,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_charges_reference_unique UNIQUE (reference),
    CONSTRAINT ss_charges_idempotency_key_unique UNIQUE (idempotency_key)
);

-- Double-charge guards (see migration 1304): one live charge per business per cycle, and retry N
-- of a cycle exists once.
CREATE UNIQUE INDEX ss_charges_one_live_per_cycle_idx
    ON ss_charges (business_id, cycle_end)
    WHERE kind IN ('cycle', 'retry', 'fix_now')
      AND status IN ('pending', 'paid', 'simulated', 'errored');

CREATE UNIQUE INDEX ss_charges_one_retry_per_attempt_idx
    ON ss_charges (business_id, cycle_end, attempt)
    WHERE kind = 'retry';

CREATE INDEX ss_charges_business_idx ON ss_charges (business_id, created_at DESC);

CREATE INDEX ss_charges_cycle_idx ON ss_charges (cycle_end, kind, status);

CREATE INDEX ss_charges_unsettled_idx
    ON ss_charges (created_at)
    WHERE status IN ('pending', 'errored');

CREATE FUNCTION ss_charges_guard_update() RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    IF (NEW.business_id, NEW.kind, NEW.cycle_end, NEW.attempt, NEW.amount_cents,
        NEW.credit_used_cents, NEW.lines, NEW.reference, NEW.idempotency_key, NEW.due_on)
       IS DISTINCT FROM
       (OLD.business_id, OLD.kind, OLD.cycle_end, OLD.attempt, OLD.amount_cents,
        OLD.credit_used_cents, OLD.lines, OLD.reference, OLD.idempotency_key, OLD.due_on)
    THEN
        RAISE EXCEPTION 'ss_charges: the money fields of a charge cannot be changed'
            USING ERRCODE = 'restrict_violation';
    END IF;
    IF NEW.status IS DISTINCT FROM OLD.status
       AND NOT (
           (OLD.status = 'pending' AND NEW.status IN ('paid', 'declined', 'errored', 'simulated'))
        OR (OLD.status = 'errored' AND NEW.status IN ('paid', 'declined'))
       )
    THEN
        RAISE EXCEPTION 'ss_charges: a charge cannot go from % to %', OLD.status, NEW.status
            USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER ss_charges_guard_update
    BEFORE UPDATE ON ss_charges
    FOR EACH ROW EXECUTE FUNCTION ss_charges_guard_update();

CREATE TABLE ss_dunning (
    id             UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id    UUID        NOT NULL,
    state          TEXT        NOT NULL
                   CHECK (state IN ('retrying', 'being_called', 'paused', 'taken_down')),
    failed_on      DATE        NOT NULL,
    amount_cents   BIGINT      NOT NULL CHECK (amount_cents >= 0),
    retries_done   SMALLINT    NOT NULL DEFAULT 0 CHECK (retries_done >= 0),
    next_retry_on  DATE,
    call_with      TEXT        CHECK (call_with IN ('admin', 'entrepreneur')),
    called_at      TIMESTAMPTZ,
    paused_at      TIMESTAMPTZ,
    taken_down_at  TIMESTAMPTZ,
    resolved_at    TIMESTAMPTZ,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX ss_dunning_one_open_idx
    ON ss_dunning (business_id)
    WHERE resolved_at IS NULL;

CREATE INDEX ss_dunning_open_idx
    ON ss_dunning (state, next_retry_on)
    WHERE resolved_at IS NULL;

CREATE TABLE ss_site_serving (
    website_id     UUID        PRIMARY KEY,
    state          TEXT        NOT NULL DEFAULT 'live' CHECK (state IN ('live', 'paused', 'down')),
    reason         TEXT,
    pending_apply  BOOLEAN     NOT NULL DEFAULT false,
    changed_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_site_serving_pending_idx
    ON ss_site_serving (changed_at)
    WHERE pending_apply;

CREATE TABLE ss_subscription_events (
    id            BIGINT      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    business_id   UUID        NOT NULL,
    kind          TEXT        NOT NULL
                  CHECK (kind IN ('addon_added', 'plan_upgraded', 'plan_ended', 'cancelled', 'paid',
                                  'failed', 'paused', 'taken_down', 'restored', 'bought')),
    at            TIMESTAMPTZ NOT NULL DEFAULT now(),
    amount_cents  BIGINT      CHECK (amount_cents >= 0),
    details       JSONB       NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(details) = 'object'),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_subscription_events_business_idx ON ss_subscription_events (business_id, at DESC);

CREATE INDEX ss_subscription_events_kind_idx ON ss_subscription_events (kind, at);

ALTER TABLE ss_addons
    ADD CONSTRAINT ss_addons_part_month_charge_fk
    FOREIGN KEY (part_month_charge_id) REFERENCES ss_charges (id);

CREATE UNIQUE INDEX ss_addons_part_month_charge_idx
    ON ss_addons (part_month_charge_id)
    WHERE part_month_charge_id IS NOT NULL;

CREATE TABLE ss_cancellations (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id       UUID        NOT NULL,
    option            TEXT        NOT NULL CHECK (option IN ('cancel', 'buy')),
    reason            TEXT        CHECK (reason IN ('too_expensive', 'closing', 'wants_to_own',
                                                    'found_other', 'other')),
    requested_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    effective_on      DATE        NOT NULL,
    status            TEXT        NOT NULL DEFAULT 'requested'
                      CHECK (status IN ('requested', 'won_back', 'effective', 'bought')),
    takedown_done_at  TIMESTAMPTZ,
    won_back_at       TIMESTAMPTZ,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_cancellations_id_business_unique UNIQUE (id, business_id)
);

CREATE UNIQUE INDEX ss_cancellations_one_requested_idx
    ON ss_cancellations (business_id)
    WHERE status = 'requested';

CREATE INDEX ss_cancellations_due_idx
    ON ss_cancellations (effective_on)
    WHERE status IN ('requested', 'effective') AND takedown_done_at IS NULL;

CREATE INDEX ss_cancellations_requested_idx ON ss_cancellations (requested_at DESC);
CREATE INDEX ss_cancellations_business_idx ON ss_cancellations (business_id, requested_at DESC);

CREATE TABLE ss_buyouts (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id       UUID        NOT NULL,
    cancellation_id   UUID        NOT NULL,
    price_cents       BIGINT      NOT NULL CHECK (price_cents >= 0),
    charge_id         UUID        REFERENCES ss_charges (id),
    paid_at           TIMESTAMPTZ,
    address_moved_at  TIMESTAMPTZ,
    site_moved_at     TIMESTAMPTZ,
    files_sent_at     TIMESTAMPTZ,
    job_id            UUID,
    done_at           TIMESTAMPTZ,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_buyouts_one_per_cancellation UNIQUE (cancellation_id),
    CONSTRAINT ss_buyouts_cancellation_fk FOREIGN KEY (cancellation_id, business_id)
        REFERENCES ss_cancellations (id, business_id)
);

CREATE UNIQUE INDEX ss_buyouts_charge_idx ON ss_buyouts (charge_id) WHERE charge_id IS NOT NULL;

CREATE INDEX ss_buyouts_open_idx ON ss_buyouts (created_at) WHERE done_at IS NULL;

CREATE TABLE ss_mrr_snapshots (
    day              DATE        PRIMARY KEY,
    mrr_cents        BIGINT      NOT NULL CHECK (mrr_cents >= 0),
    clients          INTEGER     NOT NULL CHECK (clients >= 0),
    plan1_clients    INTEGER     NOT NULL CHECK (plan1_clients >= 0),
    plan2_clients    INTEGER     NOT NULL CHECK (plan2_clients >= 0),
    addon_clients    INTEGER     NOT NULL CHECK (addon_clients >= 0),
    new_cents        BIGINT      NOT NULL CHECK (new_cents >= 0),
    addon_cents      BIGINT      NOT NULL CHECK (addon_cents >= 0),
    upgraded_cents   BIGINT      NOT NULL CHECK (upgraded_cents >= 0),
    cancelled_cents  BIGINT      NOT NULL CHECK (cancelled_cents >= 0),
    joined           INTEGER     NOT NULL CHECK (joined >= 0),
    left_count       INTEGER     NOT NULL CHECK (left_count >= 0),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_posts',                'Signal Story single community: weekly posts'),
    ('ss_post_weeks',           'Signal Story single community: the week each set of posts belongs to'),
    ('ss_client_prefs',         'Signal Story single community: client choices about posts, notices and language'),
    ('ss_requests',             'Signal Story single community: client requests'),
    ('ss_request_files',        'Signal Story single community: photos that came with a request'),
    ('ss_addons',               'Signal Story single community: add-ons a client has bought'),
    ('ss_client_access',        'Signal Story single community: which accounts we have from each client'),
    ('ss_golive',               'Signal Story single community: going live, one row per client website'),
    ('ss_client_roles',         'Signal Story single community: client portal roles (owner or helper)'),
    ('ss_charges',              'Signal Story single community: every attempt to take money'),
    ('ss_dunning',              'Signal Story single community: the failed-payment ladder'),
    ('ss_site_serving',         'Signal Story single community: whether a website is serving'),
    ('ss_subscription_events',  'Signal Story single community: append-only subscription history'),
    ('ss_cancellations',        'Signal Story single community: requests to leave'),
    ('ss_buyouts',              'Signal Story single community: websites a client bought'),
    ('ss_mrr_snapshots',        'Signal Story single community: append-only daily revenue snapshots');

-- Signal Story: typed settings (migration 1001). The activity log is `audit_log` (migration 1003).
CREATE TABLE ss_settings (
    key         TEXT        NOT NULL,
    version     INTEGER     NOT NULL CHECK (version >= 1),
    value       JSONB       NOT NULL,
    changed_by  UUID,
    changed_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (key, version)
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_settings', 'Signal Story is a single community; versioned admin settings');

-- Signal Story: admins, their devices and the seven agents (migration 1004).
CREATE TABLE ss_admins (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    email             TEXT        NOT NULL UNIQUE CHECK (email = lower(email) AND char_length(email) <= 254),
    name              TEXT        NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 100),
    cell              TEXT,
    photo_media_id    UUID,
    role              TEXT        NOT NULL CHECK (role IN ('everything', 'run_the_day', 'see_money')),
    status            TEXT        NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'removed')),
    notify            JSONB       NOT NULL DEFAULT '{}'::jsonb,
    created_by        UUID        REFERENCES ss_admins(id),
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_admins_active_everything
    ON ss_admins (id)
    WHERE role = 'everything' AND status = 'active';

CREATE TABLE ss_admin_devices (
    pubkey        TEXT        PRIMARY KEY CHECK (pubkey ~ '^[0-9a-f]{64}$'),
    admin_id      UUID        NOT NULL REFERENCES ss_admins(id),
    name          TEXT        NOT NULL,
    platform      TEXT        NOT NULL CHECK (platform IN ('macos', 'windows')),
    last_seen_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_city     TEXT,
    revoked_at    TIMESTAMPTZ,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_admin_devices_admin_live
    ON ss_admin_devices (admin_id)
    WHERE revoked_at IS NULL;

CREATE TABLE ss_agents (
    slug              TEXT        PRIMARY KEY CHECK (slug IN
                          ('scout', 'messenger', 'designer', 'support', 'success', 'publisher', 'bookkeeper')),
    owner_admin_id    UUID        NOT NULL REFERENCES ss_admins(id),
    runs_on           TEXT        NOT NULL DEFAULT 'mac' CHECK (runs_on IN ('mac', 'cloud')),
    home_computer_id  UUID,
    runner            TEXT        NOT NULL DEFAULT 'claude_code' CHECK (runner IN ('claude_code', 'codex')),
    model             TEXT,
    daily_job_cap     INTEGER     NOT NULL CHECK (daily_job_cap >= 0),
    status            TEXT        NOT NULL DEFAULT 'not_started'
                          CHECK (status IN ('not_started', 'idle', 'working', 'off')),
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_admins',        'Signal Story is a single community; the people who run it'),
    ('ss_admin_devices', 'Signal Story is a single community; admin device keys'),
    ('ss_agents',        'Signal Story is a single community; the seven agents');

-- Signal Story: invitations to become an admin (migration 1005, name added in 1008).
CREATE TABLE ss_admin_invites (
    id           UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    email        TEXT        NOT NULL UNIQUE CHECK (email = lower(email) AND char_length(email) <= 254),
    role         TEXT        NOT NULL CHECK (role IN ('everything', 'run_the_day', 'see_money')),
    token_hash   BYTEA       NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    invited_by   UUID        NOT NULL REFERENCES ss_admins(id),
    expires_at   TIMESTAMPTZ NOT NULL,
    accepted_at  TIMESTAMPTZ,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    name         TEXT        CHECK (char_length(btrim(name)) BETWEEN 1 AND 100)
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_admin_invites', 'Signal Story is a single community; invitations to become an admin');

-- Signal Story Phase 2: records for getting clients (migrations 1100 to 1106). Grants and the
-- registry rows live in scripts/reconcile-schema-after-pgschema.sql (pgschema carries neither).

-- migration 1100
CREATE TABLE ss_campaigns (
    id                  UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    name                TEXT        NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 200),
    business_type_ids   TEXT[]      NOT NULL DEFAULT '{}',
    location            TEXT        NOT NULL CHECK (char_length(btrim(location)) BETWEEN 1 AND 200),
    target              INTEGER     NOT NULL CHECK (target >= 1),
    fit_note            TEXT        CHECK (fit_note IS NULL OR char_length(fit_note) <= 2000),
    budget_cents        BIGINT      NOT NULL CHECK (budget_cents >= 0),
    budget_approved_by  UUID,
    budget_approved_at  TIMESTAMPTZ,
    status              TEXT        NOT NULL DEFAULT 'finding'
                        CHECK (status IN ('finding', 'paused', 'complete', 'cancelled')),
    found_count         INTEGER     NOT NULL DEFAULT 0 CHECK (found_count >= 0),
    spent_cents         BIGINT      NOT NULL DEFAULT 0 CHECK (spent_cents >= 0),
    search_tags         TEXT[]      NOT NULL DEFAULT '{}',
    parent_id           UUID        REFERENCES ss_campaigns (id),
    started_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at         TIMESTAMPTZ,
    created_by          UUID        NOT NULL,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- A budget is approved by someone at some time, or not at all.
    CONSTRAINT ss_campaigns_budget_approval_pair
        CHECK ((budget_approved_by IS NULL) = (budget_approved_at IS NULL))
);

CREATE INDEX ss_campaigns_recent_idx ON ss_campaigns (created_at DESC, id DESC);

CREATE INDEX ss_campaigns_parent_idx ON ss_campaigns (parent_id) WHERE parent_id IS NOT NULL;

CREATE TABLE ss_campaign_runs (
    id            UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    campaign_id   UUID        NOT NULL REFERENCES ss_campaigns (id),
    page_no       INTEGER     NOT NULL CHECK (page_no >= 1),
    cursor        TEXT,
    results       INTEGER     NOT NULL DEFAULT 0 CHECK (results >= 0),
    cost_cents    BIGINT      NOT NULL DEFAULT 0 CHECK (cost_cents >= 0),
    status        TEXT        NOT NULL CHECK (status IN ('ok', 'failed', 'capped')),
    job_id        UUID,
    error_code    TEXT,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- A page is paid for once: a retried job cannot buy the same page twice.
    CONSTRAINT ss_campaign_runs_page_unique UNIQUE (campaign_id, page_no)
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_campaigns',     'Signal Story single community: discovery campaigns'),
    ('ss_campaign_runs', 'Signal Story single community: one row per paid page of search results');

-- migration 1101
CREATE TABLE ss_businesses (
    id                  UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    name                TEXT        NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 200),
    contact_name        TEXT,
    wa_id               TEXT        CHECK (wa_id ~ '^[0-9]{6,15}$'),
    email               TEXT,
    website             TEXT,
    industry_id         TEXT,
    business_type_id    TEXT,
    location            TEXT,
    area_key            TEXT,
    google_place_id     TEXT        CHECK (google_place_id <> ''),
    dedupe_key          TEXT        NOT NULL CHECK (dedupe_key <> ''),
    rating_hundredths   INTEGER     CHECK (rating_hundredths BETWEEN 0 AND 500),
    review_count        INTEGER     CHECK (review_count >= 0),
    source              TEXT        NOT NULL
                        CHECK (source IN ('scout', 'manual', 'website', 'entrepreneur_link')),
    campaign_id         UUID        REFERENCES ss_campaigns (id),
    fit_score           SMALLINT    CHECK (fit_score BETWEEN 0 AND 100),
    fit_signals         JSONB       NOT NULL DEFAULT '[]'::jsonb,
    accepted_at         TIMESTAMPTZ,
    accepted_by         UUID,
    stage               TEXT        NOT NULL DEFAULT 'not_contacted'
                        CHECK (stage IN ('not_contacted', 'offer_sent', 'said_build_it',
                                         'preview_sent', 'opened_not_paying', 'paying', 'lost')),
    stage_changed_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_activity_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    lost_reason         TEXT,
    entrepreneur_id     UUID,
    language            TEXT        NOT NULL DEFAULT 'en' CHECK (char_length(language) BETWEEN 2 AND 12),
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    wa_has_inbound      BOOLEAN     NOT NULL DEFAULT false,
    wa_has_outbound     BOOLEAN     NOT NULL DEFAULT false,
    -- Someone who accepted a prospect did it at some time. (The system can accept with no admin.)
    CONSTRAINT ss_businesses_accepted_by_needs_time CHECK (accepted_by IS NULL OR accepted_at IS NOT NULL)
);

CREATE UNIQUE INDEX ss_businesses_dedupe_key_idx ON ss_businesses (dedupe_key);
CREATE UNIQUE INDEX ss_businesses_wa_id_idx ON ss_businesses (wa_id) WHERE wa_id IS NOT NULL;
CREATE UNIQUE INDEX ss_businesses_google_place_id_idx
    ON ss_businesses (google_place_id) WHERE google_place_id IS NOT NULL;

CREATE INDEX ss_businesses_stage_activity_idx
    ON ss_businesses (stage, last_activity_at DESC, id DESC);
CREATE INDEX ss_businesses_stage_changed_idx
    ON ss_businesses (stage, stage_changed_at DESC, id DESC);
CREATE INDEX ss_businesses_next_to_offer_idx
    ON ss_businesses (fit_score DESC NULLS LAST, id DESC)
    WHERE stage = 'not_contacted' AND accepted_at IS NOT NULL;
CREATE INDEX ss_businesses_accepted_stage_idx ON ss_businesses (stage) WHERE accepted_at IS NOT NULL;
CREATE INDEX ss_businesses_campaign_idx ON ss_businesses (campaign_id) WHERE campaign_id IS NOT NULL;
CREATE INDEX ss_businesses_accepted_counts_idx
    ON ss_businesses (stage)
    WHERE accepted_at IS NOT NULL AND entrepreneur_id IS NULL;
CREATE INDEX ss_businesses_accepted_counts_entrepreneur_idx
    ON ss_businesses (stage)
    WHERE accepted_at IS NOT NULL AND entrepreneur_id IS NOT NULL;
CREATE INDEX ss_businesses_location_activity_idx
    ON ss_businesses (lower(location), last_activity_at DESC, id DESC)
    WHERE accepted_at IS NOT NULL;
CREATE INDEX ss_businesses_replied_idx
    ON ss_businesses (stage, entrepreneur_id, wa_id)
    WHERE accepted_at IS NOT NULL AND wa_has_inbound;
CREATE INDEX ss_businesses_sent_idx
    ON ss_businesses (stage, entrepreneur_id, wa_id, id)
    WHERE accepted_at IS NOT NULL AND wa_has_outbound AND NOT wa_has_inbound;
CREATE INDEX ss_businesses_entrepreneur_activity_idx
    ON ss_businesses (last_activity_at DESC, id DESC)
    WHERE accepted_at IS NOT NULL AND entrepreneur_id IS NOT NULL;

CREATE TABLE ss_prospect_scores (
    business_id      UUID        NOT NULL REFERENCES ss_businesses (id),
    version          INTEGER     NOT NULL CHECK (version >= 1),
    score            SMALLINT    CHECK (score BETWEEN 0 AND 100),
    parts            JSONB       NOT NULL DEFAULT '{}'::jsonb,
    checked_signals  TEXT[]      NOT NULL DEFAULT '{}',
    fit_note_match   TEXT,
    scored_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (business_id, version)
);

CREATE TABLE ss_stage_events (
    id             BIGINT      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    business_id    UUID        NOT NULL REFERENCES ss_businesses (id),
    from_stage     TEXT        CHECK (from_stage IN ('not_contacted', 'offer_sent', 'said_build_it',
                                                     'preview_sent', 'opened_not_paying', 'paying',
                                                     'lost')),
    to_stage       TEXT        NOT NULL
                   CHECK (to_stage IN ('not_contacted', 'offer_sent', 'said_build_it',
                                       'preview_sent', 'opened_not_paying', 'paying', 'lost')),
    at             TIMESTAMPTZ NOT NULL DEFAULT now(),
    actor_kind     TEXT        NOT NULL
                   CHECK (actor_kind IN ('admin', 'agent', 'owner', 'entrepreneur', 'system')),
    actor_id       TEXT,
    evidence_kind  TEXT        NOT NULL CHECK (evidence_kind IN ('message', 'manual', 'payment', 'system')),
    evidence_ref   TEXT,
    CONSTRAINT ss_stage_events_moves CHECK (from_stage IS DISTINCT FROM to_stage)
);

CREATE INDEX ss_stage_events_business_idx ON ss_stage_events (business_id, at);
CREATE INDEX ss_stage_events_stage_idx ON ss_stage_events (to_stage, at);

CREATE FUNCTION ss_refuse_history_change() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    RAISE EXCEPTION '%', TG_ARGV[0] USING ERRCODE = 'restrict_violation';
END
$$;

CREATE TRIGGER ss_stage_events_append_only_rows
    BEFORE UPDATE OR DELETE ON ss_stage_events
    FOR EACH ROW EXECUTE FUNCTION ss_refuse_history_change('stage history is append-only');
CREATE TRIGGER ss_stage_events_append_only_truncate
    BEFORE TRUNCATE ON ss_stage_events
    FOR EACH STATEMENT EXECUTE FUNCTION ss_refuse_history_change('stage history is append-only');

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_businesses',      'Signal Story single community: prospects, leads and clients'),
    ('ss_prospect_scores', 'Signal Story single community: fit score per scoring version'),
    ('ss_stage_events',    'Signal Story single community: append-only pipeline stage history');

-- migration 1102
CREATE TABLE ss_stop_list (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    wa_id            TEXT        NOT NULL,
    business_id      UUID        REFERENCES ss_businesses (id),
    said             TEXT        NOT NULL DEFAULT '' CHECK (char_length(said) <= 1000),
    reason_kind      TEXT        NOT NULL
                     CHECK (reason_kind IN ('stop_word', 'no_thanks', 'not_for_me_preview',
                                            'told_entrepreneur', 'manual')),
    source           TEXT        NOT NULL
                     CHECK (source IN ('inbound', 'owner', 'preview_button', 'entrepreneur')),
    campaign_id      UUID        REFERENCES ss_campaigns (id),
    added_by_kind    TEXT        NOT NULL
                     CHECK (added_by_kind IN ('admin', 'agent', 'owner', 'entrepreneur', 'system')),
    added_by_id      TEXT,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    removed_at       TIMESTAMPTZ,
    removed_by       UUID,
    remove_reason    TEXT        CHECK (remove_reason IS NULL OR char_length(remove_reason) <= 500),
    -- Who removed an entry and why only mean something on a removed entry.
    CONSTRAINT ss_stop_list_removal_needs_time
        CHECK (removed_at IS NOT NULL OR (removed_by IS NULL AND remove_reason IS NULL)),
    -- migration 1130: one canonical spelling (a full international number, digits only).
    CONSTRAINT ss_stop_list_wa_id_check CHECK (
        removed_at IS NOT NULL
        OR wa_id ~ '^27[1-9][0-9]{8}$'
        OR (wa_id ~ '^[1-9][0-9]{9,14}$' AND wa_id !~ '^27')
    )
);

CREATE UNIQUE INDEX ss_stop_list_active_wa_id_idx ON ss_stop_list (wa_id) WHERE removed_at IS NULL;
CREATE INDEX ss_stop_list_active_recent_idx
    ON ss_stop_list (created_at DESC, id DESC) WHERE removed_at IS NULL;
CREATE INDEX ss_stop_list_business_idx ON ss_stop_list (business_id) WHERE business_id IS NOT NULL;

CREATE FUNCTION ss_stop_list_guard_update() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    IF NEW.wa_id IS DISTINCT FROM OLD.wa_id THEN
        RAISE EXCEPTION 'a stop list entry keeps its number: add the new number as a new entry'
            USING ERRCODE = 'restrict_violation';
    END IF;
    IF OLD.removed_at IS NOT NULL AND NEW IS DISTINCT FROM OLD THEN
        RAISE EXCEPTION 'a removed stop list entry cannot be changed: add the number again as a new entry'
            USING ERRCODE = 'restrict_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE FUNCTION ss_stop_list_guard_removed_at() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, pg_temp
AS $$
BEGIN
    IF NEW.removed_at IS NOT NULL AND NEW.removed_at > clock_timestamp() THEN
        RAISE EXCEPTION 'removed_at cannot be in the future: use now()'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE FUNCTION ss_stop_list_write_through() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    IF TG_OP = 'INSERT' THEN
        IF NEW.removed_at IS NULL THEN
            INSERT INTO public.whatsapp_suppressions
                (community_id, id, identity_kind, identity_value, scope, reason, source, created_at)
            VALUES
                ('5195e000-0000-4000-8000-000000000001', gen_random_uuid(), 'phone', NEW.wa_id,
                 'opt_out', 'stop list: ' || NEW.reason_kind,
                 CASE WHEN NEW.source IN ('inbound', 'preview_button', 'owner') THEN 'inbound' ELSE 'owner' END,
                 NEW.created_at)
            ON CONFLICT (community_id, identity_kind, identity_value, scope) WHERE undone_at IS NULL
            DO NOTHING;
            -- The same contact projection Colony's inbound STOP writes: the first opt-out time wins.
            UPDATE public.whatsapp_contacts
               SET opted_out_at = NEW.created_at,
                   opt_out_reason = left('stop list: ' || NEW.reason_kind, 200),
                   updated_at = now()
             WHERE community_id = '5195e000-0000-4000-8000-000000000001'
               AND wa_id = NEW.wa_id
               AND opted_out_at IS NULL;
            -- Rows already queued for the number do not wait for a later sender tick.
            UPDATE public.whatsapp_messages
               SET state = 'skipped', skip_reason = 'contact opted out', updated_at = now()
             WHERE community_id = '5195e000-0000-4000-8000-000000000001'
               AND wa_id = NEW.wa_id
               AND direction = 'out'
               AND state IN ('queued', 'ready');
        END IF;
    ELSIF OLD.removed_at IS NULL AND NEW.removed_at IS NOT NULL THEN
        UPDATE public.whatsapp_suppressions
           SET undone_at = NEW.removed_at,
               undone_by = sha256(convert_to('ss_admin:' || coalesce(NEW.removed_by::text, 'system'), 'UTF8')),
               undo_reason = left('stop list: removed' || coalesce(': ' || NEW.remove_reason, ''), 500)
         WHERE community_id = '5195e000-0000-4000-8000-000000000001'
           AND identity_kind = 'phone'
           AND identity_value = NEW.wa_id
           AND scope = 'opt_out'
           AND undone_at IS NULL;
        -- Colony's undo clears the contact projection only when it ended a suppression.
        IF FOUND THEN
            UPDATE public.whatsapp_contacts
               SET opted_out_at = NULL, opt_out_reason = NULL, updated_at = now()
             WHERE community_id = '5195e000-0000-4000-8000-000000000001'
               AND wa_id = NEW.wa_id;
        END IF;
    END IF;
    RETURN NULL;
END
$$;

-- migration 1131
CREATE FUNCTION ss_stop_list_flag_threads() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    UPDATE ss_threads t
       SET flagged_by_stop = EXISTS (
           SELECT 1 FROM ss_stop_list s
            WHERE s.removed_at IS NULL
              AND (s.business_id = t.business_id
                   OR s.wa_id = (SELECT b.wa_id FROM ss_businesses b WHERE b.id = t.business_id)))
     WHERE t.business_id IN (
               SELECT NEW.business_id WHERE NEW.business_id IS NOT NULL
               UNION
               SELECT b.id FROM ss_businesses b WHERE b.wa_id = NEW.wa_id);
    RETURN NULL;
END
$$;

CREATE TRIGGER ss_stop_list_guard_removed_at
    BEFORE INSERT OR UPDATE ON ss_stop_list
    FOR EACH ROW EXECUTE FUNCTION ss_stop_list_guard_removed_at();
CREATE TRIGGER ss_stop_list_guard_update
    BEFORE UPDATE ON ss_stop_list
    FOR EACH ROW EXECUTE FUNCTION ss_stop_list_guard_update();
CREATE TRIGGER ss_stop_list_write_through
    AFTER INSERT OR UPDATE ON ss_stop_list
    FOR EACH ROW EXECUTE FUNCTION ss_stop_list_write_through();
CREATE TRIGGER ss_stop_list_flag_threads
    AFTER INSERT OR UPDATE ON ss_stop_list
    FOR EACH ROW EXECUTE FUNCTION ss_stop_list_flag_threads();
CREATE TRIGGER ss_stop_list_never_deleted_rows
    BEFORE DELETE ON ss_stop_list
    FOR EACH ROW EXECUTE FUNCTION ss_refuse_history_change('the stop list is never deleted from: set removed_at');
CREATE TRIGGER ss_stop_list_never_deleted_truncate
    BEFORE TRUNCATE ON ss_stop_list
    FOR EACH STATEMENT EXECUTE FUNCTION ss_refuse_history_change('the stop list is never deleted from: set removed_at');

CREATE TABLE ss_notice_consents (
    id           UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id  UUID        NOT NULL REFERENCES ss_businesses (id),
    wa_id        TEXT        NOT NULL CHECK (wa_id ~ '^[0-9]{6,15}$'),
    source       TEXT        NOT NULL CHECK (source IN ('build_it_reply', 'pay_screen_tick')),
    message_id   UUID,
    granted_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    revoked_at   TIMESTAMPTZ
);

CREATE UNIQUE INDEX ss_notice_consents_active_idx
    ON ss_notice_consents (business_id, source) WHERE revoked_at IS NULL;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_stop_list',       'Signal Story single community: numbers we never message'),
    ('ss_notice_consents', 'Signal Story single community: an owner''s consent to be messaged about their website');

-- migration 1103
CREATE TABLE ss_agent_jobs (
    id                       UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    agent_slug               TEXT        NOT NULL
                             CHECK (agent_slug IN ('scout', 'messenger', 'designer', 'support',
                                                   'success', 'publisher', 'bookkeeper')),
    job_type                 TEXT        NOT NULL CHECK (char_length(job_type) BETWEEN 1 AND 100),
    inputs                   JSONB       NOT NULL DEFAULT '{}'::jsonb
                             CHECK (jsonb_typeof(inputs) = 'object'),
    status                   TEXT        NOT NULL DEFAULT 'queued'
                             CHECK (status IN ('queued', 'claimed', 'running', 'done', 'failed',
                                               'cancelled')),
    origin_kind              TEXT        NOT NULL CHECK (origin_kind IN ('rule', 'admin_approval')),
    origin_ref               TEXT        NOT NULL,
    dedupe_key               TEXT        NOT NULL CHECK (dedupe_key <> ''),
    attempts                 INTEGER     NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    run_after                TIMESTAMPTZ NOT NULL DEFAULT now(),
    claimed_by_computer_id   UUID,
    claim_token_hash         BYTEA       CHECK (claim_token_hash IS NULL OR octet_length(claim_token_hash) = 32),
    claim_generation         BIGINT      NOT NULL DEFAULT 0 CHECK (claim_generation >= 0),
    lease_expires_at         TIMESTAMPTZ,
    started_at               TIMESTAMPTZ,
    finished_at              TIMESTAMPTZ,
    result                   JSONB,
    error_code               TEXT,
    business_id              UUID        REFERENCES ss_businesses (id),
    campaign_id              UUID        REFERENCES ss_campaigns (id),
    created_at               TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX ss_agent_jobs_dedupe_key_idx ON ss_agent_jobs (dedupe_key);
CREATE INDEX ss_agent_jobs_queued_idx ON ss_agent_jobs (agent_slug, run_after) WHERE status = 'queued';
CREATE INDEX ss_agent_jobs_lease_idx
    ON ss_agent_jobs (lease_expires_at) WHERE status IN ('claimed', 'running');
CREATE INDEX ss_agent_jobs_business_idx
    ON ss_agent_jobs (business_id, created_at DESC) WHERE business_id IS NOT NULL;
CREATE INDEX ss_agent_jobs_campaign_idx
    ON ss_agent_jobs (campaign_id, created_at DESC) WHERE campaign_id IS NOT NULL;
CREATE INDEX ss_agent_jobs_history_idx ON ss_agent_jobs (agent_slug, created_at DESC, id DESC);
CREATE INDEX ss_agent_jobs_started_idx
    ON ss_agent_jobs (agent_slug, started_at DESC) WHERE started_at IS NOT NULL;
CREATE INDEX ss_agent_jobs_open_idx
    ON ss_agent_jobs (agent_slug, created_at DESC, id DESC) WHERE status <> 'done';

ALTER TABLE ss_campaign_runs
    ADD CONSTRAINT ss_campaign_runs_job_fk FOREIGN KEY (job_id) REFERENCES ss_agent_jobs (id);
CREATE INDEX ss_campaign_runs_job_idx ON ss_campaign_runs (job_id) WHERE job_id IS NOT NULL;

CREATE TABLE ss_job_steps (
    job_id      UUID        NOT NULL REFERENCES ss_agent_jobs (id),
    seq         INTEGER     NOT NULL CHECK (seq >= 1),
    label       TEXT        NOT NULL,
    detail      TEXT,
    cost_cents  BIGINT      NOT NULL DEFAULT 0 CHECK (cost_cents >= 0),
    started_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    ended_at    TIMESTAMPTZ,
    PRIMARY KEY (job_id, seq)
);

CREATE TRIGGER ss_job_steps_append_only_rows
    BEFORE UPDATE OR DELETE ON ss_job_steps
    FOR EACH ROW EXECUTE FUNCTION ss_refuse_history_change('job steps are append-only');
CREATE TRIGGER ss_job_steps_append_only_truncate
    BEFORE TRUNCATE ON ss_job_steps
    FOR EACH STATEMENT EXECUTE FUNCTION ss_refuse_history_change('job steps are append-only');

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_agent_jobs', 'Signal Story single community: typed jobs the Mac app claims and runs'),
    ('ss_job_steps',  'Signal Story single community: append-only trail of what a job did');

-- migration 1104
CREATE TABLE ss_daily_lists (
    id                      UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    send_date               DATE        NOT NULL,
    whatsapp_connection_id  UUID        NOT NULL,
    template_name           TEXT        NOT NULL,
    status                  TEXT        NOT NULL DEFAULT 'drafting'
                            CHECK (status IN ('drafting', 'needs_ok', 'approved', 'held', 'sending',
                                              'done', 'missed', 'cancelled')),
    item_count              INTEGER     NOT NULL DEFAULT 0 CHECK (item_count >= 0),
    cost_cents              BIGINT      NOT NULL DEFAULT 0 CHECK (cost_cents >= 0),
    prepared_job_id         UUID        REFERENCES ss_agent_jobs (id),
    approved_by             UUID,
    approved_at             TIMESTAMPTZ,
    created_at              TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- One list per day per sending number.
    CONSTRAINT ss_daily_lists_date_number_unique UNIQUE (send_date, whatsapp_connection_id)
);

CREATE TABLE ss_daily_list_items (
    list_id              UUID        NOT NULL REFERENCES ss_daily_lists (id),
    business_id          UUID        NOT NULL REFERENCES ss_businesses (id),
    position             INTEGER     NOT NULL CHECK (position >= 1),
    fit_at_prep          SMALLINT    CHECK (fit_at_prep BETWEEN 0 AND 100),
    why                  TEXT        NOT NULL DEFAULT '',
    owner_first_name     TEXT,
    display_name         TEXT        NOT NULL,
    note                 TEXT,
    state                TEXT        NOT NULL DEFAULT 'candidate'
                         CHECK (state IN ('candidate', 'kept', 'removed', 'held_by_stop', 'queued',
                                          'sent', 'test_sent', 'blocked')),
    whatsapp_message_id  UUID,
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (list_id, business_id)
);

CREATE INDEX ss_daily_list_items_queued_idx ON ss_daily_list_items (list_id, position) WHERE state = 'queued';
CREATE INDEX ss_daily_list_items_business_idx ON ss_daily_list_items (business_id);
-- migration 1132
CREATE INDEX ss_daily_list_items_held_idx
    ON ss_daily_list_items (list_id) WHERE state = 'held_by_stop';

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_daily_lists',      'Signal Story single community: the day''s list of offers'),
    ('ss_daily_list_items', 'Signal Story single community: one business on a day''s list');

-- migration 1105
CREATE TABLE ss_threads (
    id                    UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id           UUID        NOT NULL REFERENCES ss_businesses (id),
    nostr_root_event_id   TEXT,
    last_message_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    unanswered            BOOLEAN     NOT NULL DEFAULT false,
    needs_you             BOOLEAN     NOT NULL DEFAULT false,
    flagged_by_stop       BOOLEAN     NOT NULL DEFAULT false,
    created_at            TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_heard_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    with_entrepreneur     BOOLEAN     NOT NULL DEFAULT false,
    -- One thread per business.
    CONSTRAINT ss_threads_business_unique UNIQUE (business_id)
);

CREATE INDEX ss_threads_recent_idx ON ss_threads (last_message_at DESC, id DESC);
CREATE INDEX ss_threads_needs_you_idx ON ss_threads (last_message_at DESC, id DESC) WHERE needs_you;
CREATE INDEX ss_threads_unanswered_idx ON ss_threads (last_message_at DESC, id DESC) WHERE unanswered;

CREATE TABLE ss_thread_participants (
    thread_id         UUID        NOT NULL REFERENCES ss_threads (id),
    participant_kind  TEXT        NOT NULL CHECK (participant_kind IN ('agent', 'entrepreneur', 'client_owner')),
    participant_id    TEXT        NOT NULL CHECK (participant_id <> ''),
    added_by          TEXT,
    added_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    removed_at        TIMESTAMPTZ,
    PRIMARY KEY (thread_id, participant_kind, participant_id)
);

CREATE TABLE ss_messages (
    id                    UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    thread_id             UUID        NOT NULL REFERENCES ss_threads (id),
    business_id           UUID        NOT NULL REFERENCES ss_businesses (id),
    direction             TEXT        NOT NULL CHECK (direction IN ('out', 'in')),
    channel               TEXT        NOT NULL CHECK (channel IN ('whatsapp', 'app', 'notice')),
    sender_kind           TEXT        NOT NULL
                          CHECK (sender_kind IN ('agent', 'admin', 'owner', 'entrepreneur', 'system')),
    sender_id             TEXT,
    body                  TEXT        NOT NULL,
    template_name         TEXT,
    whatsapp_message_id   UUID,
    nostr_event_id        TEXT,
    intent                TEXT,
    summary               TEXT,
    created_at            TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_messages_thread_idx ON ss_messages (thread_id, created_at DESC, id DESC);

CREATE FUNCTION ss_messages_set_wa_flags() RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    IF NEW.direction = 'in' THEN
        UPDATE ss_businesses SET wa_has_inbound = true WHERE id = NEW.business_id AND NOT wa_has_inbound;
    ELSE
        UPDATE ss_businesses SET wa_has_outbound = true WHERE id = NEW.business_id AND NOT wa_has_outbound;
    END IF;
    RETURN NULL;
END
$$;

CREATE TRIGGER ss_messages_wa_flags
    AFTER INSERT ON ss_messages
    FOR EACH ROW EXECUTE FUNCTION ss_messages_set_wa_flags();

-- Recompute both flags of every business from its messages. Returns the businesses changed.
CREATE FUNCTION ss_businesses_rebuild_wa_flags() RETURNS BIGINT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    changed bigint;
BEGIN
    UPDATE ss_businesses b
       SET wa_has_inbound = x.has_in, wa_has_outbound = x.has_out
      FROM (SELECT b2.id,
                   coalesce(m.has_in, false) AS has_in,
                   coalesce(m.has_out, false) AS has_out
            FROM ss_businesses b2
            LEFT JOIN (SELECT business_id,
                              bool_or(direction = 'in') AS has_in,
                              bool_or(direction = 'out') AS has_out
                       FROM ss_messages GROUP BY business_id) m ON m.business_id = b2.id) x
     WHERE x.id = b.id
       AND (b.wa_has_inbound, b.wa_has_outbound) IS DISTINCT FROM (x.has_in, x.has_out);
    GET DIAGNOSTICS changed = ROW_COUNT;
    RETURN changed;
END
$$;

-- migration 1140
CREATE INDEX ss_threads_with_entrepreneur_idx
    ON ss_threads (last_message_at DESC, id DESC) WHERE with_entrepreneur AND NOT needs_you;
CREATE INDEX ss_threads_open_idx
    ON ss_threads (last_message_at DESC, id DESC, last_heard_at)
    WHERE NOT needs_you AND NOT with_entrepreneur;
CREATE UNIQUE INDEX ss_messages_whatsapp_message_idx
    ON ss_messages (whatsapp_message_id) WHERE whatsapp_message_id IS NOT NULL;
CREATE UNIQUE INDEX ss_messages_nostr_event_idx
    ON ss_messages (nostr_event_id) WHERE nostr_event_id IS NOT NULL;
CREATE INDEX ss_thread_participants_active_idx
    ON ss_thread_participants (participant_kind, participant_id) WHERE removed_at IS NULL;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_threads',             'Signal Story single community: one conversation per business'),
    ('ss_thread_participants', 'Signal Story single community: who may see a thread besides the admins'),
    ('ss_messages',            'Signal Story single community: messages in a conversation');

-- migration 1106
CREATE TABLE ss_test_clock (
    business_id     UUID        PRIMARY KEY,
    offset_seconds  BIGINT      NOT NULL DEFAULT 0,
    force_decline   BOOLEAN     NOT NULL DEFAULT false,
    updated_at      TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_test_clock', 'Signal Story single community: per-business test clock offsets (dev and canary only)');

-- migration 1115
-- The board's stages in order: the one definition in SQL. A test compares it with
-- buzz_core::ss::stage::Stage (the Rust order is the source).
CREATE FUNCTION ss_board_stages() RETURNS TEXT[]
LANGUAGE sql IMMUTABLE PARALLEL SAFE
AS $$
    SELECT ARRAY['not_contacted', 'offer_sent', 'said_build_it', 'preview_sent',
                 'opened_not_paying', 'paying']::text[]
$$;

-- 1 to 6 for a board stage, 0 for anything else (Lost, NULL). No search_path pin: it names no
-- table, and a pinned function cannot be inlined.
CREATE FUNCTION ss_stage_rank(stage TEXT) RETURNS INTEGER
LANGUAGE sql IMMUTABLE PARALLEL SAFE
AS $$
    SELECT coalesce(array_position(ss_board_stages(), stage), 0)
$$;

CREATE TABLE ss_stage_rollup (
    grain         CHAR(1) NOT NULL CHECK (grain IN ('d', 'w', 't')),
    bucket        DATE    NOT NULL,
    campaign_key  UUID    NOT NULL,
    stage         TEXT    NOT NULL CHECK (stage IN ('not_contacted', 'offer_sent', 'said_build_it',
                                                    'preview_sent', 'opened_not_paying', 'paying')),
    entered       BIGINT  NOT NULL DEFAULT 0 CHECK (entered >= 0),
    moved_on      BIGINT  NOT NULL DEFAULT 0 CHECK (moved_on >= 0),
    CONSTRAINT ss_stage_rollup_total_bucket CHECK (grain <> 't' OR bucket = DATE '1970-01-01'),
    PRIMARY KEY (grain, bucket, campaign_key, stage)
);

CREATE INDEX ss_stage_rollup_campaign_idx ON ss_stage_rollup (campaign_key, grain, bucket);

-- Book the entries of one INSERT statement (any number of events) into the day, week and total
-- rows, set-based. A statement-level trigger sees all its rows at once (the transition table),
-- so 5,000 events cost one pass, not 5,000 trigger calls.
--
-- For each event that is the FIRST entry of its business into a board stage (no event of that
-- business and stage with a lower id):
--   entered:  one for its day.
--   case (a): the business already has an event into the NEXT stage with a lower id: moved_on
--             one for the same day (the move-on happened before this entry).
--   case (b): the business has an earlier first entry into the PREVIOUS stage (lower id):
--             moved_on one on that entry's day (this entry is the move-on).
-- A pair of first entries is booked exactly once, by whichever of the two has the higher id, so
-- the order the events arrive in does not matter.
CREATE FUNCTION ss_stage_rollup_add() RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    -- One writer at a time into the rollup rows until its transaction ends, so two
    -- transactions that write events in opposite stage orders cannot deadlock on the same rows.
    -- Card moves already serialize on the activity chain, so this adds nothing to them. The lock
    -- order of a move is: the card's row, then this lock (when the stage event is inserted),
    -- then whatever the hooks lock, then the activity chain (see move_with in the relay).
    -- A transaction that holds the activity chain lock or another card's row and then writes a
    -- stage event takes the locks in the other order and can deadlock with a move.
    PERFORM pg_advisory_xact_lock(hashtext('ss_stage_rollup'));
    WITH n AS (
        SELECT e.id, e.business_id, e.to_stage AS stage, e.at, ss_stage_rank(e.to_stage) AS rank
        FROM new_events e
        WHERE ss_stage_rank(e.to_stage) > 0
    ),
    f AS (
        SELECT n.id, n.business_id, n.stage, n.rank, n.at,
               coalesce(b.campaign_id, '00000000-0000-0000-0000-000000000000'::uuid) AS campaign
        FROM n
        JOIN ss_businesses b ON b.id = n.business_id AND b.accepted_at IS NOT NULL
        WHERE NOT EXISTS (SELECT 1 FROM ss_stage_events x
                          WHERE x.business_id = n.business_id AND x.to_stage = n.stage AND x.id < n.id)
    ),
    lines AS (
        SELECT (f.at AT TIME ZONE 'Africa/Johannesburg')::date AS day, f.campaign, f.stage,
               1 AS entered, 0 AS moved
        FROM f
        UNION ALL
        SELECT (f.at AT TIME ZONE 'Africa/Johannesburg')::date, f.campaign, f.stage, 0, 1
        FROM f
        WHERE f.rank < cardinality(ss_board_stages())
          AND EXISTS (SELECT 1 FROM ss_stage_events x
                      WHERE x.business_id = f.business_id
                        AND x.to_stage = (ss_board_stages())[f.rank + 1] AND x.id < f.id)
        UNION ALL
        SELECT (p.at AT TIME ZONE 'Africa/Johannesburg')::date, f.campaign,
               (ss_board_stages())[f.rank - 1], 0, 1
        FROM f
        CROSS JOIN LATERAL (SELECT x.at FROM ss_stage_events x
                            WHERE x.business_id = f.business_id
                              AND x.to_stage = (ss_board_stages())[f.rank - 1] AND x.id < f.id
                            ORDER BY x.id LIMIT 1) p
        WHERE f.rank > 1
    ),
    per_day AS (
        SELECT day, campaign, stage, sum(entered) AS entered, sum(moved) AS moved
        FROM lines GROUP BY day, campaign, stage
    ),
    grains AS (
        SELECT 'd'::char(1) AS grain, day AS bucket, campaign, stage, entered, moved FROM per_day
        UNION ALL
        SELECT 'w', date_trunc('week', day::timestamp)::date, campaign, stage, sum(entered), sum(moved)
        FROM per_day GROUP BY date_trunc('week', day::timestamp)::date, campaign, stage
        UNION ALL
        SELECT 't', DATE '1970-01-01', campaign, stage, sum(entered), sum(moved)
        FROM per_day GROUP BY campaign, stage
    )
    INSERT INTO ss_stage_rollup AS r (grain, bucket, campaign_key, stage, entered, moved_on)
    SELECT grain, bucket, campaign, stage, entered, moved FROM grains
    ORDER BY grain, bucket, campaign, stage
    ON CONFLICT (grain, bucket, campaign_key, stage)
    DO UPDATE SET entered = r.entered + EXCLUDED.entered, moved_on = r.moved_on + EXCLUDED.moved_on;
    RETURN NULL;
END
$$;

CREATE TRIGGER ss_stage_events_rollup
    AFTER INSERT ON ss_stage_events
    REFERENCING NEW TABLE AS new_events
    FOR EACH STATEMENT EXECUTE FUNCTION ss_stage_rollup_add();

-- Recompute every row from the stage events. Returns the number of rows written.
CREATE FUNCTION ss_stage_rollup_rebuild() RETURNS BIGINT
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    written bigint;
BEGIN
    PERFORM pg_advisory_xact_lock(hashtext('ss_stage_rollup'));
    DELETE FROM ss_stage_rollup;
    WITH first_entry AS (
        SELECT DISTINCT ON (e.business_id, e.to_stage)
               e.business_id, e.to_stage AS stage, e.at
        FROM ss_stage_events e
        WHERE ss_stage_rank(e.to_stage) > 0
        ORDER BY e.business_id, e.to_stage, e.id
    ),
    cohort AS (
        SELECT (f.at AT TIME ZONE 'Africa/Johannesburg')::date AS day,
               coalesce(b.campaign_id, '00000000-0000-0000-0000-000000000000'::uuid) AS campaign_key,
               f.stage,
               (nx.business_id IS NOT NULL) AS moved
        FROM first_entry f
        JOIN ss_businesses b ON b.id = f.business_id AND b.accepted_at IS NOT NULL
        LEFT JOIN first_entry nx ON nx.business_id = f.business_id
                                AND ss_stage_rank(nx.stage) = ss_stage_rank(f.stage) + 1
    ),
    per_day AS (
        SELECT day, campaign_key, stage, count(*) AS entered, count(*) FILTER (WHERE moved) AS moved_on
        FROM cohort GROUP BY day, campaign_key, stage
    )
    INSERT INTO ss_stage_rollup (grain, bucket, campaign_key, stage, entered, moved_on)
    SELECT 'd', day, campaign_key, stage, entered, moved_on FROM per_day
    UNION ALL
    SELECT 'w', date_trunc('week', day::timestamp)::date, campaign_key, stage, sum(entered), sum(moved_on)
    FROM per_day GROUP BY date_trunc('week', day::timestamp)::date, campaign_key, stage
    UNION ALL
    SELECT 't', DATE '1970-01-01', campaign_key, stage, sum(entered), sum(moved_on)
    FROM per_day GROUP BY campaign_key, stage;
    GET DIAGNOSTICS written = ROW_COUNT;
    RETURN written;
END
$$;

CREATE INDEX ss_businesses_accepted_stage_changed_idx
    ON ss_businesses (stage, stage_changed_at DESC, id DESC)
    WHERE accepted_at IS NOT NULL;

-- The board filtered to one entrepreneur's businesses, and the Leads tab of businesses that have
-- one: about 3 in 100 rows have an entrepreneur, so this stays small.
CREATE INDEX ss_businesses_entrepreneur_idx
    ON ss_businesses (entrepreneur_id, id) WHERE entrepreneur_id IS NOT NULL;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_stage_rollup', 'Signal Story single community: per day and campaign counts of stage events, for the pipeline board');

-- Signal Story: the 15 outside accounts and the alerts raised for them (migration 1007).
CREATE TABLE ss_connections (
    kind                 TEXT        PRIMARY KEY CHECK (kind IN (
                             'whatsapp_business', 'email_sending', 'payfast', 'outscraper',
                             'logo_dev', 'ai_account', 'github', 'cloudflare',
                             'address_registrar', 'stock_photos', 'website_forms',
                             'facebook_instagram', 'google_business_profile',
                             'uptime_checks', 'file_storage')),
    status               TEXT        NOT NULL DEFAULT 'not_connected'
                             CHECK (status IN ('not_connected', 'checking', 'healthy', 'needs_attention')),
    sealed_secret        BYTEA,
    kek_id               TEXT,
    secret_last4         TEXT        CHECK (secret_last4 IS NULL OR char_length(secret_last4) = 4),
    config               JSONB       NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(config) = 'object'),
    detail               JSONB,
    settings_version     BIGINT      NOT NULL DEFAULT 0,
    last_checked_at      TIMESTAMPTZ,
    last_ok_at           TIMESTAMPTZ,
    consecutive_failures INTEGER     NOT NULL DEFAULT 0 CHECK (consecutive_failures >= 0),
    last_error_code      TEXT,
    connected_by         UUID        REFERENCES ss_admins(id),
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_connections_secret_has_kek CHECK ((sealed_secret IS NULL) = (kek_id IS NULL))
);

CREATE INDEX ss_connections_check_due
    ON ss_connections (last_checked_at NULLS FIRST)
    WHERE status <> 'not_connected';

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_connections', 'Signal Story is a single community; the 15 outside accounts and their sealed keys')
ON CONFLICT (table_name) DO NOTHING;

-- Signal Story: computers, their AI status and alerts (migration 1006).
CREATE TABLE ss_computers (
    id                   UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    device_pubkey        TEXT        NOT NULL UNIQUE REFERENCES ss_admin_devices(pubkey),
    name                 TEXT        NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 100),
    platform             TEXT        NOT NULL CHECK (platform IN ('macos', 'windows')),
    app_version          TEXT        NOT NULL CHECK (char_length(app_version) BETWEEN 1 AND 64),
    builds_folder        TEXT        NOT NULL DEFAULT '' CHECK (char_length(builds_folder) <= 1024),
    builds_folder_bytes  BIGINT      NOT NULL DEFAULT 0 CHECK (builds_folder_bytes >= 0),
    last_heartbeat_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    linked_by            UUID        NOT NULL REFERENCES ss_admins(id),
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE ss_computer_ai_status (
    computer_id  UUID        PRIMARY KEY REFERENCES ss_computers(id),
    runner       TEXT        NOT NULL CHECK (runner IN ('claude_code', 'codex')),
    signed_in    BOOLEAN     NOT NULL,
    test_ok      BOOLEAN     NOT NULL,
    checked_at   TIMESTAMPTZ NOT NULL,
    detail       TEXT        NOT NULL CHECK (detail IN
                     ('ok', 'not_installed', 'not_signed_in', 'test_failed', 'timeout'))
);

-- Ruling R121: the one definition of ss_alerts. Migrations 1006 (P1-T14) and 1007 (P1-T15) carry this
-- block byte for byte (both may run first on a database), and schema/schema.sql carries it once.
CREATE TABLE IF NOT EXISTS ss_alerts (
    id          UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    kind        TEXT        NOT NULL CHECK (char_length(kind) BETWEEN 1 AND 64),
    target      TEXT        NOT NULL CHECK (char_length(target) BETWEEN 1 AND 200),
    detail      JSONB       NOT NULL DEFAULT '{}'::jsonb,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    cleared_at  TIMESTAMPTZ
);

CREATE UNIQUE INDEX IF NOT EXISTS ss_alerts_one_open
    ON ss_alerts (kind, target)
    WHERE cleared_at IS NULL;

REVOKE DELETE ON TABLE ss_alerts FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_alerts', 'Signal Story is a single community; raised and cleared alerts')
ON CONFLICT (table_name) DO NOTHING;

ALTER TABLE ss_agents
    ADD CONSTRAINT ss_agents_home_computer_fk
    FOREIGN KEY (home_computer_id) REFERENCES ss_computers(id);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_computers',          'Signal Story is a single community; the computers that run the agents'),
    ('ss_computer_ai_status', 'Signal Story is a single community; each computer''s AI runner check');

-- Signal Story Phase 5 (migrations 1400 to 1406): entrepreneurs, training, calls, step credits,
-- support, absence and cover, payouts, alerts and notes. Keep this section in step with those
-- migrations; the schema parity test compares a database built from this file (plus the
-- reconcile script) with one built by running every migration. The app role's REVOKEs and the
-- pinned search_path of the trigger functions are in scripts/reconcile-schema-after-pgschema.sql.
-- business_id columns are plain uuids (migration 1407 is reserved for the cross-phase keys).

-- Migration 1400: ss entrepreneurs.
CREATE TABLE ss_entrepreneurs (
    id                      UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    name                    TEXT        NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 100),
    -- E.164, with the plus sign. The one sign-in identity of the portal.
    cell                    TEXT        NOT NULL UNIQUE CHECK (cell ~ '^\+[1-9][0-9]{6,14}$'),
    cell_confirmed_at       TIMESTAMPTZ,
    area                    TEXT,
    speaks                  TEXT[]      NOT NULL DEFAULT '{}',
    hours_per_week          TEXT        CHECK (hours_per_week IN ('under_10', '10_to_20', 'over_20')),
    -- 1 is Monday and 7 is Sunday.
    work_days               SMALLINT[]  NOT NULL DEFAULT '{}'
                            CHECK (work_days <@ ARRAY[1, 2, 3, 4, 5, 6, 7]::SMALLINT[]),
    day_parts               TEXT[]      NOT NULL DEFAULT '{}',
    language                TEXT        NOT NULL DEFAULT 'en' CHECK (language IN ('en', 'fr')),
    photo_media_id          UUID,
    -- The slug in the start link a client opens (attribution reads it).
    link_slug               TEXT        UNIQUE CHECK (char_length(link_slug) BETWEEN 1 AND 64),
    status                  TEXT        NOT NULL DEFAULT 'applied'
                            CHECK (status IN ('applied', 'waiting', 'declined', 'approved', 'trial',
                                              'active', 'on_break', 'paused', 'left')),
    source                  TEXT        NOT NULL DEFAULT 'apply_page'
                            CHECK (source IN ('apply_page', 'invite', 'entrepreneur')),
    source_entrepreneur_id  UUID        REFERENCES ss_entrepreneurs (id),
    invited_by              UUID        REFERENCES ss_admins (id),
    skip_voice              BOOLEAN     NOT NULL DEFAULT false,
    skip_waiting            BOOLEAN     NOT NULL DEFAULT false,
    approved_by             UUID        REFERENCES ss_admins (id),
    approved_at             TIMESTAMPTZ,
    active_from             TIMESTAMPTZ,
    left_at                 TIMESTAMPTZ,
    leave_reason            TEXT,
    apply_again_from        DATE,
    notify_whatsapp         BOOLEAN     NOT NULL DEFAULT true,
    tips_seen               TEXT[]      NOT NULL DEFAULT '{}',
    created_at              TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- The People list and the Applications list: one status, newest first, keyset paged.
CREATE INDEX ss_entrepreneurs_status_idx
    ON ss_entrepreneurs (status, created_at DESC, id DESC);

CREATE TABLE ss_applications (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL UNIQUE REFERENCES ss_entrepreneurs (id),
    voice_media_id   UUID,
    voice_seconds    INTEGER     CHECK (voice_seconds >= 0),
    peaks            JSONB,
    -- The words the phone's speech recognition produced. Null means "not scored yet".
    transcript       TEXT,
    rating           TEXT        CHECK (rating IN ('strong', 'fair', 'weak')),
    checks           JSONB,
    answers          JSONB       NOT NULL DEFAULT '{}'::jsonb,
    decision         TEXT        CHECK (decision IN ('approve', 'waiting_list', 'decline')),
    decided_by       UUID        REFERENCES ss_admins (id),
    decided_at       TIMESTAMPTZ,
    decline_reason   TEXT,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_applications_decision_is_dated CHECK ((decision IS NULL) = (decided_at IS NULL))
);

CREATE TABLE ss_agreement_versions (
    version     INTEGER     PRIMARY KEY CHECK (version >= 1),
    lines       JSONB       NOT NULL,
    changed_by  UUID        REFERENCES ss_admins (id),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE ss_agreement_signatures (
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    version          INTEGER     NOT NULL REFERENCES ss_agreement_versions (version),
    signed_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- What proved it was them: the id of the confirmed code check, never the code.
    evidence         JSONB       NOT NULL,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (entrepreneur_id, version)
);

CREATE TABLE ss_team_sessions (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    -- SHA-256 of the cookie token. The token itself is never stored.
    token_hash       BYTEA       NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    last_seen_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at       TIMESTAMPTZ NOT NULL,
    revoked_at       TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_team_sessions_live_idx
    ON ss_team_sessions (entrepreneur_id)
    WHERE revoked_at IS NULL;

-- Bank and ID details are sealed (AES-256-GCM, key id in kek_id) before they reach this table and
-- are never logged or returned; screens show account_last4 at most.
CREATE TABLE ss_entrepreneur_bank (
    entrepreneur_id    UUID        PRIMARY KEY REFERENCES ss_entrepreneurs (id),
    name_on_id_sealed  BYTEA       NOT NULL,
    id_number_sealed   BYTEA       NOT NULL,
    bank               TEXT        NOT NULL,
    account_sealed     BYTEA       NOT NULL,
    account_last4      TEXT        NOT NULL CHECK (char_length(account_last4) BETWEEN 1 AND 4),
    kek_id             TEXT        NOT NULL,
    saved_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);


INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_entrepreneurs',        'Signal Story single community: the people who bring in and look after clients'),
    ('ss_applications',         'Signal Story single community: one application per entrepreneur'),
    ('ss_agreement_versions',   'Signal Story single community: the agreement text, one row per version'),
    ('ss_agreement_signatures', 'Signal Story single community: who signed which agreement version'),
    ('ss_team_sessions',        'Signal Story single community: entrepreneur portal sign-ins'),
    ('ss_entrepreneur_bank',    'Signal Story single community: sealed bank details for payouts');

-- Migration 1401: ss training.
CREATE TABLE ss_training_steps (
    slug        TEXT        PRIMARY KEY CHECK (slug IN ('sell', 'earn', 'call', 'quiz', 'practice')),
    pos         INTEGER     NOT NULL UNIQUE CHECK (pos >= 1),
    kind        TEXT        NOT NULL,
    minutes     INTEGER     CHECK (minutes >= 0),
    body        JSONB       NOT NULL,
    version     INTEGER     NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE ss_training_progress (
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    slug             TEXT        NOT NULL REFERENCES ss_training_steps (slug),
    done_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (entrepreneur_id, slug)
);

CREATE TABLE ss_quiz_attempts (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    score            INTEGER     NOT NULL,
    total            INTEGER     NOT NULL,
    answers          JSONB       NOT NULL,
    passed           BOOLEAN     NOT NULL,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_quiz_attempts_score_in_range CHECK (score >= 0 AND score <= total AND total >= 1)
);

CREATE INDEX ss_quiz_attempts_person_idx
    ON ss_quiz_attempts (entrepreneur_id, created_at DESC, id DESC);

CREATE TABLE ss_practice_calls (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    state            TEXT        NOT NULL DEFAULT 'live' CHECK (state IN ('live', 'done', 'abandoned')),
    transcript       JSONB       NOT NULL DEFAULT '[]'::jsonb,
    checks           JSONB       NOT NULL DEFAULT '{}'::jsonb,
    passed           BOOLEAN     NOT NULL DEFAULT false,
    started_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    ended_at         TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_practice_calls_person_idx
    ON ss_practice_calls (entrepreneur_id, started_at DESC, id DESC);

CREATE TABLE ss_guide_topics (
    id           UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    pos          INTEGER     NOT NULL CHECK (pos >= 1),
    title        TEXT        NOT NULL,
    -- The step or screen the topic opens from (a slug or a route), when it has one.
    opens_from   TEXT,
    body         JSONB       NOT NULL,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_guide_topics_pos_idx ON ss_guide_topics (pos);


INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_training_steps',    'Signal Story single community: the five training steps'),
    ('ss_training_progress', 'Signal Story single community: which training steps a person finished'),
    ('ss_quiz_attempts',     'Signal Story single community: quiz tries, never changed'),
    ('ss_practice_calls',    'Signal Story single community: practice calls with an agent playing the owner'),
    ('ss_guide_topics',      'Signal Story single community: the guide topics');

-- Migration 1402: ss calls.
CREATE FUNCTION ss_ledger_refuse_change() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    RAISE EXCEPTION 'ss ledger is append-only'
        USING ERRCODE = 'restrict_violation',
              DETAIL = format('%s on %s was refused', TG_OP, TG_TABLE_NAME);
END;
$$;

CREATE TABLE ss_calls (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id       UUID        NOT NULL,
    reason            TEXT        NOT NULL
                      CHECK (reason IN ('offer_ignored', 'preview_unopened', 'preview_unpaid',
                                        'asked_for_person', 'self_added')),
    entrepreneur_id   UUID        REFERENCES ss_entrepreneurs (id),
    state             TEXT        NOT NULL DEFAULT 'waiting_unassigned'
                      CHECK (state IN ('waiting_unassigned', 'to_call', 'call_back', 'done', 'left_list')),
    tries_used        INTEGER     NOT NULL DEFAULT 0 CHECK (tries_used >= 0),
    call_back_at      TIMESTAMPTZ,
    is_trial          BOOLEAN     NOT NULL DEFAULT false,
    trial_no          INTEGER     CHECK (trial_no >= 1),
    assigned_at       TIMESTAMPTZ,
    closed_at         TIMESTAMPTZ,
    close_reason      TEXT,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- A call nobody has taken has no person; a closed call has a close time and an open one has none.
    CONSTRAINT ss_calls_unassigned_has_no_person
        CHECK (state <> 'waiting_unassigned' OR entrepreneur_id IS NULL),
    CONSTRAINT ss_calls_closed_matches_state
        CHECK ((closed_at IS NOT NULL) = (state IN ('done', 'left_list'))),
    CONSTRAINT ss_calls_trial_number_is_for_trials
        CHECK (trial_no IS NULL OR is_trial)
);

-- One open call per business, however many sweeps run or relay machines there are.
CREATE UNIQUE INDEX ss_calls_one_open_per_business
    ON ss_calls (business_id)
    WHERE state IN ('waiting_unassigned', 'to_call', 'call_back');

-- A person's calls by tab, newest first, keyset paged.
CREATE INDEX ss_calls_person_idx
    ON ss_calls (entrepreneur_id, state, created_at DESC, id DESC)
    WHERE entrepreneur_id IS NOT NULL;

-- Calls nobody has taken yet, oldest first (the share-out reads these).
CREATE INDEX ss_calls_waiting_idx
    ON ss_calls (created_at, id)
    WHERE state = 'waiting_unassigned';

-- Call-backs that have come due.
CREATE INDEX ss_calls_call_back_idx
    ON ss_calls (call_back_at)
    WHERE state = 'call_back';

-- A business's history of calls, newest first.
CREATE INDEX ss_calls_business_idx
    ON ss_calls (business_id, created_at DESC, id DESC);

CREATE TABLE ss_call_attempts (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    call_id           UUID        NOT NULL REFERENCES ss_calls (id),
    business_id       UUID        NOT NULL,
    entrepreneur_id   UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    try_no            INTEGER     NOT NULL CHECK (try_no >= 1),
    result            TEXT        NOT NULL
                      CHECK (result IN ('will_pay', 'wants_change', 'call_back', 'no_answer',
                                        'not_interested')),
    note              TEXT,
    call_started_at   TIMESTAMPTZ,
    recorded_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    call_back_at      TIMESTAMPTZ,
    link_sent_at      TIMESTAMPTZ,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_call_attempts_try_unique UNIQUE (call_id, try_no)
);

CREATE INDEX ss_call_attempts_person_idx
    ON ss_call_attempts (entrepreneur_id, recorded_at DESC, id DESC);

CREATE INDEX ss_call_attempts_business_idx
    ON ss_call_attempts (business_id, recorded_at DESC, id DESC);

CREATE TRIGGER ss_call_attempts_append_only_rows
    BEFORE UPDATE OR DELETE ON ss_call_attempts
    FOR EACH ROW EXECUTE FUNCTION ss_ledger_refuse_change();
CREATE TRIGGER ss_call_attempts_append_only_truncate
    BEFORE TRUNCATE ON ss_call_attempts
    FOR EACH STATEMENT EXECUTE FUNCTION ss_ledger_refuse_change();

CREATE TABLE ss_call_helpful (
    attempt_id   UUID        PRIMARY KEY REFERENCES ss_call_attempts (id),
    -- SHA-256 of the 128 bit token in the owner's one tap link. The token is never stored.
    token_hash   BYTEA       NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    helpful      BOOLEAN,
    tapped_at    TIMESTAMPTZ,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_call_helpful_tap_is_dated CHECK ((helpful IS NULL) = (tapped_at IS NULL))
);


INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_calls',         'Signal Story single community: the call list'),
    ('ss_call_attempts', 'Signal Story single community: append-only record of every call attempt'),
    ('ss_call_helpful',  'Signal Story single community: the owner''s one tap on a call');

-- Migration 1403: ss step credits.
CREATE TABLE ss_business_entrepreneur (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id      UUID        NOT NULL,
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    from_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    to_at            TIMESTAMPTZ,
    via              TEXT        NOT NULL CHECK (via IN ('link', 'added', 'call', 'admin')),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_business_entrepreneur_ends_after_it_starts CHECK (to_at IS NULL OR to_at >= from_at)
);

-- One entrepreneur per business at a time.
CREATE UNIQUE INDEX ss_business_entrepreneur_one_open
    ON ss_business_entrepreneur (business_id)
    WHERE to_at IS NULL;

-- A person's clients right now.
CREATE INDEX ss_business_entrepreneur_person_idx
    ON ss_business_entrepreneur (entrepreneur_id, business_id)
    WHERE to_at IS NULL;

-- A business's ownership history.
CREATE INDEX ss_business_entrepreneur_history_idx
    ON ss_business_entrepreneur (business_id, from_at DESC, id DESC);

CREATE TABLE ss_step_credits (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id      UUID        NOT NULL,
    step             TEXT        NOT NULL CHECK (step IN ('brought_in', 'got_yes', 'got_payment')),
    entrepreneur_id  UUID        REFERENCES ss_entrepreneurs (id),
    -- What proves it: never empty. A credit with nothing behind it is refused.
    evidence         JSONB       NOT NULL
                     CHECK (jsonb_typeof(evidence) = 'object' AND evidence <> '{}'::jsonb),
    reverses_id      UUID        REFERENCES ss_step_credits (id),
    reason           TEXT,
    created_by       UUID,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- A reversing row says why.
    CONSTRAINT ss_step_credits_reversal_has_reason CHECK (reverses_id IS NULL OR reason IS NOT NULL)
);

-- The credits of one (business, step), which the one-live-credit check and the commission facts read.
CREATE INDEX ss_step_credits_live_idx
    ON ss_step_credits (business_id, step)
    WHERE reverses_id IS NULL;

-- A credit is reversed at most once.
CREATE UNIQUE INDEX ss_step_credits_reverses_once
    ON ss_step_credits (reverses_id)
    WHERE reverses_id IS NOT NULL;

-- What a person holds (the earnings and People views).
CREATE INDEX ss_step_credits_person_idx
    ON ss_step_credits (entrepreneur_id, created_at DESC, id DESC)
    WHERE entrepreneur_id IS NOT NULL AND reverses_id IS NULL;

CREATE FUNCTION ss_step_credits_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    target RECORD;
BEGIN
    -- Serve inserts for one business one after the other, so two at the same moment cannot both
    -- see "no live credit" and both insert. The lock is released when the transaction ends.
    PERFORM pg_advisory_xact_lock(hashtextextended('ss_step_credits:' || NEW.business_id::text, 0));

    IF NEW.reverses_id IS NULL THEN
        IF EXISTS (
            SELECT 1
              FROM ss_step_credits c
             WHERE c.business_id = NEW.business_id
               AND c.step = NEW.step
               AND c.reverses_id IS NULL
               AND NOT EXISTS (SELECT 1 FROM ss_step_credits r WHERE r.reverses_id = c.id)
        ) THEN
            RAISE EXCEPTION 'a live step credit already exists for this business and step'
                USING ERRCODE = 'unique_violation',
                      CONSTRAINT = 'ss_step_credits_one_live_per_business_step';
        END IF;
    ELSE
        SELECT c.business_id, c.step, c.reverses_id INTO target
          FROM ss_step_credits c
         WHERE c.id = NEW.reverses_id;
        IF NOT FOUND
           OR target.reverses_id IS NOT NULL
           OR target.business_id <> NEW.business_id
           OR target.step <> NEW.step THEN
            RAISE EXCEPTION 'a reversal must point at a credit of the same business and step'
                USING ERRCODE = 'check_violation',
                      CONSTRAINT = 'ss_step_credits_reversal_matches_credit';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER ss_step_credits_check_insert
    BEFORE INSERT ON ss_step_credits
    FOR EACH ROW EXECUTE FUNCTION ss_step_credits_check();
CREATE TRIGGER ss_step_credits_append_only_rows
    BEFORE UPDATE OR DELETE ON ss_step_credits
    FOR EACH ROW EXECUTE FUNCTION ss_ledger_refuse_change();
CREATE TRIGGER ss_step_credits_append_only_truncate
    BEFORE TRUNCATE ON ss_step_credits
    FOR EACH STATEMENT EXECUTE FUNCTION ss_ledger_refuse_change();

CREATE TABLE ss_commission_queries (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    business_id      UUID        NOT NULL,
    step             TEXT        NOT NULL CHECK (step IN ('brought_in', 'got_yes', 'got_payment')),
    text             TEXT        NOT NULL,
    state            TEXT        NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'granted', 'kept', 'asked')),
    answer           TEXT,
    decided_by       UUID        REFERENCES ss_admins (id),
    decided_at       TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- What an admin still has to decide, oldest first.
CREATE INDEX ss_commission_queries_undecided_idx
    ON ss_commission_queries (created_at, id)
    WHERE state IN ('open', 'asked');

CREATE INDEX ss_commission_queries_person_idx
    ON ss_commission_queries (entrepreneur_id, created_at DESC, id DESC);

CREATE INDEX ss_commission_queries_business_idx
    ON ss_commission_queries (business_id, created_at DESC);


INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_business_entrepreneur', 'Signal Story single community: which entrepreneur owns which business, with history'),
    ('ss_step_credits',          'Signal Story single community: append-only commission step credits'),
    ('ss_commission_queries',    'Signal Story single community: an entrepreneur asks about a step credit');

-- Migration 1404: ss support absence.
CREATE TABLE ss_support_assignments (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id      UUID        NOT NULL,
    entrepreneur_id  UUID        REFERENCES ss_entrepreneurs (id),
    kind             TEXT        NOT NULL DEFAULT 'primary' CHECK (kind IN ('primary', 'cover')),
    covers_for       UUID        REFERENCES ss_entrepreneurs (id),
    from_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    to_at            TIMESTAMPTZ,
    reason           TEXT,
    created_by       UUID,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- A cover row says whom it covers for; a primary row does not.
    CONSTRAINT ss_support_assignments_cover_names_who CHECK ((kind = 'cover') = (covers_for IS NOT NULL)),
    CONSTRAINT ss_support_assignments_ends_after_it_starts CHECK (to_at IS NULL OR to_at >= from_at)
);

CREATE UNIQUE INDEX ss_support_assignments_one_open_primary
    ON ss_support_assignments (business_id)
    WHERE to_at IS NULL AND kind = 'primary';

CREATE UNIQUE INDEX ss_support_assignments_one_open_cover
    ON ss_support_assignments (business_id)
    WHERE to_at IS NULL AND kind = 'cover';

-- The clients a person looks after, or covers, right now.
CREATE INDEX ss_support_assignments_person_idx
    ON ss_support_assignments (entrepreneur_id, kind, business_id)
    WHERE to_at IS NULL AND entrepreneur_id IS NOT NULL;

-- Who is being covered for (a person coming back closes these).
CREATE INDEX ss_support_assignments_covers_for_idx
    ON ss_support_assignments (covers_for)
    WHERE to_at IS NULL AND covers_for IS NOT NULL;

-- A business's support history.
CREATE INDEX ss_support_assignments_history_idx
    ON ss_support_assignments (business_id, from_at DESC, id DESC);

CREATE TABLE ss_absence_events (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    kind             TEXT        NOT NULL CHECK (kind IN ('break_start', 'pause_start', 'resume', 'left')),
    -- The Johannesburg day it counts from.
    at               DATE        NOT NULL,
    -- For a break: the first day back. Null means "until I say".
    until            DATE,
    evidence         JSONB       NOT NULL DEFAULT '{}'::jsonb,
    created_by       UUID,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_absence_events_until_is_after_start CHECK (until IS NULL OR until > at)
);

CREATE INDEX ss_absence_events_person_idx
    ON ss_absence_events (entrepreneur_id, at, id);

CREATE TRIGGER ss_absence_events_append_only_rows
    BEFORE UPDATE OR DELETE ON ss_absence_events
    FOR EACH ROW EXECUTE FUNCTION ss_ledger_refuse_change();
CREATE TRIGGER ss_absence_events_append_only_truncate
    BEFORE TRUNCATE ON ss_absence_events
    FOR EACH STATEMENT EXECUTE FUNCTION ss_ledger_refuse_change();

CREATE TABLE ss_cover_days (
    id                            UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    day                           DATE        NOT NULL,
    business_id                   UUID        NOT NULL,
    cover_entrepreneur_id         UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    covers_for_entrepreneur_id    UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    kind                          TEXT        NOT NULL CHECK (kind IN ('call', 'change', 'question')),
    -- The call attempt, change or chat message that is the evidence.
    evidence_ref                  UUID        NOT NULL,
    reverses_id                   UUID        REFERENCES ss_cover_days (id),
    created_at                    TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_cover_days_nobody_covers_themselves
        CHECK (cover_entrepreneur_id <> covers_for_entrepreneur_id)
);

-- The rows of one (day, business, cover) key, which the one-live-row check reads.
CREATE INDEX ss_cover_days_live_idx
    ON ss_cover_days (day, business_id, cover_entrepreneur_id)
    WHERE reverses_id IS NULL;

-- A row is reversed at most once.
CREATE UNIQUE INDEX ss_cover_days_reverses_once
    ON ss_cover_days (reverses_id)
    WHERE reverses_id IS NOT NULL;

-- A month of cover for one person (what they earn) and a month covered for one person (what is
-- taken from them).
CREATE INDEX ss_cover_days_cover_idx
    ON ss_cover_days (cover_entrepreneur_id, day);
CREATE INDEX ss_cover_days_covers_for_idx
    ON ss_cover_days (covers_for_entrepreneur_id, day);

CREATE FUNCTION ss_cover_days_check() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    target RECORD;
BEGIN
    PERFORM pg_advisory_xact_lock(hashtextextended(
        'ss_cover_days:' || NEW.day::text || ':' || NEW.business_id::text || ':'
            || NEW.cover_entrepreneur_id::text, 0));

    IF NEW.reverses_id IS NULL THEN
        IF EXISTS (
            SELECT 1
              FROM ss_cover_days c
             WHERE c.day = NEW.day
               AND c.business_id = NEW.business_id
               AND c.cover_entrepreneur_id = NEW.cover_entrepreneur_id
               AND c.reverses_id IS NULL
               AND NOT EXISTS (SELECT 1 FROM ss_cover_days r WHERE r.reverses_id = c.id)
        ) THEN
            RAISE EXCEPTION 'a live cover day already exists for this day, business and person'
                USING ERRCODE = 'unique_violation',
                      CONSTRAINT = 'ss_cover_days_one_live_per_day_business_cover';
        END IF;
    ELSE
        SELECT c.day, c.business_id, c.cover_entrepreneur_id, c.reverses_id INTO target
          FROM ss_cover_days c
         WHERE c.id = NEW.reverses_id;
        IF NOT FOUND
           OR target.reverses_id IS NOT NULL
           OR target.day <> NEW.day
           OR target.business_id <> NEW.business_id
           OR target.cover_entrepreneur_id <> NEW.cover_entrepreneur_id THEN
            RAISE EXCEPTION 'a reversal must point at a cover day of the same day, business and person'
                USING ERRCODE = 'check_violation',
                      CONSTRAINT = 'ss_cover_days_reversal_matches_row';
        END IF;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER ss_cover_days_check_insert
    BEFORE INSERT ON ss_cover_days
    FOR EACH ROW EXECUTE FUNCTION ss_cover_days_check();
CREATE TRIGGER ss_cover_days_append_only_rows
    BEFORE UPDATE OR DELETE ON ss_cover_days
    FOR EACH ROW EXECUTE FUNCTION ss_ledger_refuse_change();
CREATE TRIGGER ss_cover_days_append_only_truncate
    BEFORE TRUNCATE ON ss_cover_days
    FOR EACH STATEMENT EXECUTE FUNCTION ss_ledger_refuse_change();


INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_support_assignments', 'Signal Story single community: who looks after and who covers each client'),
    ('ss_absence_events',      'Signal Story single community: append-only breaks, pauses, returns and leavers'),
    ('ss_cover_days',          'Signal Story single community: append-only days one person covered for another');

-- Migration 1405: ss payouts.
CREATE TABLE ss_payout_runs (
    id            UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    -- The first day of the month the run pays for.
    month         DATE        NOT NULL UNIQUE CHECK (month = date_trunc('month', month)::date),
    pay_date      DATE        NOT NULL,
    state         TEXT        NOT NULL DEFAULT 'draft' CHECK (state IN ('draft', 'approved', 'paid')),
    total_cents   BIGINT      NOT NULL DEFAULT 0,
    bank_missing  INTEGER     NOT NULL DEFAULT 0 CHECK (bank_missing >= 0),
    drafted_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    approved_by   UUID        REFERENCES ss_admins (id),
    approved_at   TIMESTAMPTZ,
    paid_at       TIMESTAMPTZ,
    -- SHA-256 of the lines as approved, so the export can prove it matches.
    lines_hash    BYTEA       CHECK (octet_length(lines_hash) = 32),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_payout_runs_draft_is_not_approved
        CHECK (state <> 'draft' OR (approved_by IS NULL AND approved_at IS NULL AND paid_at IS NULL)),
    CONSTRAINT ss_payout_runs_approved_is_signed
        CHECK (state = 'draft' OR (approved_by IS NOT NULL AND approved_at IS NOT NULL
                                   AND lines_hash IS NOT NULL)),
    CONSTRAINT ss_payout_runs_paid_is_dated CHECK ((state = 'paid') = (paid_at IS NOT NULL))
);

CREATE TABLE ss_payout_lines (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    run_id           UUID        NOT NULL REFERENCES ss_payout_runs (id),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    kind             TEXT        NOT NULL CHECK (kind IN ('commission', 'support', 'cover', 'adjustment')),
    business_id      UUID,
    cents            BIGINT      NOT NULL,
    state            TEXT        NOT NULL DEFAULT 'ready' CHECK (state IN ('ready', 'held')),
    -- For a late line: the month it should have been paid in.
    late_for         DATE,
    -- The working: bps, base, counted items, absent days. Printed on the statement.
    basis            JSONB       NOT NULL DEFAULT '{}'::jsonb,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Only an adjustment (a refund taken back) may be negative.
    CONSTRAINT ss_payout_lines_only_adjustments_are_negative CHECK (kind = 'adjustment' OR cents >= 0)
);

CREATE INDEX ss_payout_lines_run_idx
    ON ss_payout_lines (run_id, entrepreneur_id, kind, id);

CREATE INDEX ss_payout_lines_person_idx
    ON ss_payout_lines (entrepreneur_id, run_id);

CREATE FUNCTION ss_payout_lines_freeze() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    run_state TEXT;
BEGIN
    -- The run the line belongs to (for a line moved from one run to another, both runs).
    IF TG_OP <> 'INSERT' THEN
        SELECT r.state INTO run_state FROM ss_payout_runs r WHERE r.id = OLD.run_id FOR SHARE;
        IF FOUND AND run_state <> 'draft' THEN
            RAISE EXCEPTION 'payout lines are frozen once the run is approved'
                USING ERRCODE = 'restrict_violation';
        END IF;
    END IF;
    IF TG_OP <> 'DELETE' THEN
        SELECT r.state INTO run_state FROM ss_payout_runs r WHERE r.id = NEW.run_id FOR SHARE;
        -- A line for a run that does not exist is left to the foreign key to refuse.
        IF FOUND AND run_state <> 'draft' THEN
            RAISE EXCEPTION 'payout lines are frozen once the run is approved'
                USING ERRCODE = 'restrict_violation';
        END IF;
    END IF;
    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER ss_payout_lines_freeze_rows
    BEFORE INSERT OR UPDATE OR DELETE ON ss_payout_lines
    FOR EACH ROW EXECUTE FUNCTION ss_payout_lines_freeze();

CREATE FUNCTION ss_payout_runs_freeze() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.state <> 'draft' THEN
            RAISE EXCEPTION 'an approved payout run cannot be deleted'
                USING ERRCODE = 'restrict_violation';
        END IF;
        RETURN OLD;
    END IF;
    -- UPDATE. A draft may change freely, but it must be approved before it is paid (the checks on
    -- the table still apply, including "approved needs a signer, a time and a lines hash").
    IF OLD.state = 'draft' THEN
        IF NEW.state = 'paid' THEN
            RAISE EXCEPTION 'a payout run must be approved before it is paid'
                USING ERRCODE = 'restrict_violation';
        END IF;
        RETURN NEW;
    END IF;
    -- An approved run may only become paid, and only the payment time may differ.
    IF OLD.state = 'approved'
       AND NEW.state = 'paid'
       AND NEW.id = OLD.id
       AND NEW.month = OLD.month
       AND NEW.pay_date = OLD.pay_date
       AND NEW.total_cents = OLD.total_cents
       AND NEW.bank_missing = OLD.bank_missing
       AND NEW.drafted_at = OLD.drafted_at
       AND NEW.approved_by = OLD.approved_by
       AND NEW.approved_at = OLD.approved_at
       AND NEW.lines_hash = OLD.lines_hash
       AND NEW.created_at = OLD.created_at THEN
        RETURN NEW;
    END IF;
    RAISE EXCEPTION 'an approved payout run is frozen: it can only be marked paid'
        USING ERRCODE = 'restrict_violation';
END;
$$;

CREATE TRIGGER ss_payout_runs_freeze_rows
    BEFORE UPDATE OR DELETE ON ss_payout_runs
    FOR EACH ROW EXECUTE FUNCTION ss_payout_runs_freeze();


INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_payout_runs',  'Signal Story single community: one payout run a month'),
    ('ss_payout_lines', 'Signal Story single community: the lines of a payout run, frozen once approved');

-- Migration 1406: ss alerts notes.
CREATE TABLE ss_entrepreneur_alerts (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    kind             TEXT        NOT NULL,
    title            TEXT        NOT NULL,
    detail           JSONB       NOT NULL DEFAULT '{}'::jsonb,
    link             TEXT,
    read_at          TIMESTAMPTZ,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_entrepreneur_alerts_person_idx
    ON ss_entrepreneur_alerts (entrepreneur_id, created_at DESC, id DESC);

CREATE INDEX ss_entrepreneur_alerts_unread_idx
    ON ss_entrepreneur_alerts (entrepreneur_id)
    WHERE read_at IS NULL;

CREATE TABLE ss_client_notes (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id      UUID        NOT NULL,
    entrepreneur_id  UUID        NOT NULL REFERENCES ss_entrepreneurs (id),
    body             TEXT        NOT NULL CHECK (char_length(btrim(body)) BETWEEN 1 AND 4000),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_client_notes_business_idx
    ON ss_client_notes (business_id, created_at DESC, id DESC);

CREATE INDEX ss_client_notes_person_idx
    ON ss_client_notes (entrepreneur_id, created_at DESC, id DESC);


INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_entrepreneur_alerts', 'Signal Story single community: what the portal tells an entrepreneur'),
    ('ss_client_notes',        'Signal Story single community: an entrepreneur''s notes on a client');

-- Signal Story Phase 3 (migration 1205): the notices ledger. The REVOKE of DELETE and TRUNCATE
-- from ss_app is in scripts/reconcile-schema-after-pgschema.sql.
CREATE TABLE ss_notices (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    person_key       TEXT        NOT NULL CHECK (person_key ~ '^[0-9]{6,15}$'),
    business_id      UUID,
    kind             TEXT        NOT NULL CHECK (char_length(kind) BETWEEN 1 AND 64),
    vars             JSONB       NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(vars) = 'array'),
    supersede_key    TEXT        NOT NULL CHECK (char_length(supersede_key) BETWEEN 1 AND 200),
    state            TEXT        NOT NULL DEFAULT 'pending'
                     CHECK (state IN ('pending', 'deferred', 'sending', 'sent', 'skipped', 'failed')),
    send_after       TIMESTAMPTZ NOT NULL,
    attempts         INTEGER     NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    claimed_at       TIMESTAMPTZ,
    sent_at          TIMESTAMPTZ,
    opened_at        TIMESTAMPTZ,
    skip_reason      TEXT        CHECK (char_length(skip_reason) BETWEEN 1 AND 64),
    defer_reason     TEXT        CHECK (char_length(defer_reason) BETWEEN 1 AND 64),
    last_error       TEXT        CHECK (char_length(last_error) <= 500),
    link_token_hash  BYTEA       CHECK (octet_length(link_token_hash) = 32),
    provider_ref     TEXT        CHECK (char_length(provider_ref) <= 200),
    indexed_at       TIMESTAMPTZ,
    -- Times the Messages thread could not be told about this sent notice; at 10 it is left alone.
    -- Each miss waits twice as long as the last (next_index_at), so the ten tries span 8 hours.
    index_attempts   INTEGER     NOT NULL DEFAULT 0 CHECK (index_attempts >= 0),
    next_index_at    TIMESTAMPTZ,
    -- Times the facts source had no answer for this notice (or none at all); at 20 it fails
    -- visibly as facts_unavailable. The claim takes the fewest misses first.
    facts_misses     INTEGER     NOT NULL DEFAULT 0 CHECK (facts_misses >= 0),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- A skipped or failed notice says why, and nothing else carries a skip reason.
    CONSTRAINT ss_notices_skip_has_reason
        CHECK ((state IN ('skipped', 'failed')) = (skip_reason IS NOT NULL)),
    -- A notice has a sent time exactly when it was sent.
    CONSTRAINT ss_notices_sent_is_dated CHECK ((state = 'sent') = (sent_at IS NOT NULL))
);

-- One notice per person, kind and subject: enqueueing again finds this row.
CREATE UNIQUE INDEX ss_notices_subject_idx ON ss_notices (person_key, kind, supersede_key);
-- What the scheduler claims: not sent yet, soonest first. The facts source has never missed these.
CREATE INDEX ss_notices_due_idx ON ss_notices (send_after, id)
    WHERE state IN ('pending', 'deferred') AND facts_misses = 0;
-- The notices the facts source missed at least once, fewest misses first, then soonest. A small set
-- (the rows of an outage and the odd poison notice), claimed after the others; the claim reads it
-- in index order, so a large backlog is never sorted.
CREATE INDEX ss_notices_missed_idx ON ss_notices (facts_misses, send_after, id)
    WHERE state IN ('pending', 'deferred') AND facts_misses > 0;
-- A tick's history: what each person was sent in the last two days.
CREATE INDEX ss_notices_person_sent_idx ON ss_notices (person_key, sent_at DESC) WHERE state = 'sent';
-- The open link.
CREATE UNIQUE INDEX ss_notices_token_idx ON ss_notices (link_token_hash) WHERE link_token_hash IS NOT NULL;
-- Rows a crashed tick left claimed.
CREATE INDEX ss_notices_sending_idx ON ss_notices (claimed_at) WHERE state = 'sending';
-- Sent notices the Messages thread has not been told about yet.
CREATE INDEX ss_notices_unindexed_idx ON ss_notices (index_attempts, sent_at, id)
    WHERE state = 'sent' AND indexed_at IS NULL AND index_attempts < 10;
-- One business's notice lines, newest first, keyset.
CREATE INDEX ss_notices_business_idx
    ON ss_notices (business_id, created_at DESC, id DESC) WHERE business_id IS NOT NULL;

-- How many scheduler ticks in a row the facts source failed as a whole (see migration 1205). The
-- REVOKE of DELETE and TRUNCATE from ss_app is in scripts/reconcile-schema-after-pgschema.sql.
CREATE TABLE ss_notice_facts_health (
    id            BOOLEAN     PRIMARY KEY DEFAULT true CHECK (id),
    failed_ticks  INTEGER     NOT NULL DEFAULT 0 CHECK (failed_ticks >= 0),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_notices', 'Signal Story single community: every WhatsApp notice, its state, why it was held back or skipped, and when it was opened'),
    ('ss_notice_facts_health', 'Signal Story single community: how many scheduler ticks in a row the facts source failed');

-- Migration 1502: ss trust.
CREATE TABLE ss_approval_types (
    key           TEXT    PRIMARY KEY CHECK (key ~ '^[a-z_]{3,40}$'),
    label         TEXT    NOT NULL CHECK (char_length(label) BETWEEN 1 AND 120),
    always_admin  BOOLEAN NOT NULL,
    position      INTEGER NOT NULL UNIQUE CHECK (position >= 1),
    agent_slug    TEXT    CHECK (agent_slug IN ('scout', 'messenger', 'designer', 'support', 'success',
                                                'publisher', 'bookkeeper')),
    UNIQUE (key, always_admin)
);

CREATE TABLE ss_trust (
    approval_type  TEXT        PRIMARY KEY,
    always_admin   BOOLEAN     NOT NULL DEFAULT false CHECK (always_admin = false),
    mode           TEXT        NOT NULL CHECK (mode IN ('ask', 'spot_check', 'trusted')),
    since          TIMESTAMPTZ NOT NULL DEFAULT now(),
    changed_by     UUID        REFERENCES ss_admins (id),
    FOREIGN KEY (approval_type, always_admin) REFERENCES ss_approval_types (key, always_admin)
);

CREATE TABLE ss_trust_ledger (
    id             BIGINT      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    approval_type  TEXT        NOT NULL REFERENCES ss_approval_types (key),
    approval_id    UUID,
    outcome        TEXT        NOT NULL CHECK (outcome IN ('approved_unchanged', 'approved_edited', 'rejected',
                                                           'undone', 'complaint', 'auto_approved',
                                                           'spot_checked')),
    actor_kind     TEXT        NOT NULL CHECK (actor_kind IN ('person', 'agent', 'system')),
    actor_id       TEXT,
    seen_at        TIMESTAMPTZ,
    decided_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    reverses_id    BIGINT      REFERENCES ss_trust_ledger (id)
);

CREATE INDEX ss_trust_ledger_type_time_idx
    ON ss_trust_ledger (approval_type, decided_at DESC);

CREATE UNIQUE INDEX ss_trust_ledger_resolved_once_idx
    ON ss_trust_ledger (approval_id)
    WHERE approval_id IS NOT NULL AND reverses_id IS NULL
      AND outcome IN ('approved_unchanged', 'approved_edited', 'rejected', 'auto_approved');

CREATE INDEX ss_trust_ledger_reverses_idx
    ON ss_trust_ledger (reverses_id) WHERE reverses_id IS NOT NULL;

CREATE TRIGGER ss_trust_ledger_append_only_rows
    BEFORE UPDATE OR DELETE ON ss_trust_ledger
    FOR EACH ROW EXECUTE FUNCTION ss_refuse_history_change('trust ledger is append-only');
CREATE TRIGGER ss_trust_ledger_append_only_truncate
    BEFORE TRUNCATE ON ss_trust_ledger
    FOR EACH STATEMENT EXECUTE FUNCTION ss_refuse_history_change('trust ledger is append-only');

-- ss_trust_hourly: the ledger folded by kind and UTC hour, kept by an AFTER INSERT trigger on the
-- ledger so it is updated in the same transaction as every ledger row and can never miss one. The
-- Autonomy page sums these buckets for the window (kinds x 720 hours) and reads only the partial
-- hours at the edges from the ledger. It is derived data: ss_trust_hourly_rebuild() recomputes it
-- from the ledger and gives the same rows the trigger built.
-- The summary must never drift from the ledger, so only the trigger function and the rebuild
-- write it: both are SECURITY DEFINER (they run as the table owner) with a pinned search_path,
-- and the app role has SELECT only on the table (and no EXECUTE on either function).
CREATE TABLE ss_trust_hourly (
    approval_type  TEXT        NOT NULL,
    bucket         TIMESTAMPTZ NOT NULL,
    approvals      BIGINT      NOT NULL DEFAULT 0,
    auto_approved  BIGINT      NOT NULL DEFAULT 0,
    changed        BIGINT      NOT NULL DEFAULT 0,
    undone         BIGINT      NOT NULL DEFAULT 0,
    complaints     BIGINT      NOT NULL DEFAULT 0,
    seconds        NUMERIC     NOT NULL DEFAULT 0,
    PRIMARY KEY (approval_type, bucket)
);

CREATE FUNCTION ss_trust_hourly_add() RETURNS trigger
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $$
BEGIN
    INSERT INTO ss_trust_hourly AS h
        (approval_type, bucket, approvals, auto_approved, changed, undone, complaints, seconds)
    VALUES (
        NEW.approval_type,
        date_trunc('hour', NEW.decided_at, 'UTC'),
        (NEW.reverses_id IS NULL
            AND NEW.outcome IN ('approved_unchanged', 'approved_edited', 'auto_approved'))::int,
        (NEW.reverses_id IS NULL AND NEW.outcome = 'auto_approved')::int,
        (NEW.outcome = 'approved_edited')::int,
        (NEW.outcome = 'undone')::int,
        (NEW.outcome = 'complaint')::int,
        CASE WHEN NEW.seen_at IS NOT NULL AND NEW.reverses_id IS NULL
                  AND NEW.outcome IN ('approved_unchanged', 'approved_edited', 'rejected')
             THEN least(600, greatest(5, extract(epoch FROM NEW.decided_at - NEW.seen_at)))
             ELSE 0 END
    )
    ON CONFLICT (approval_type, bucket) DO UPDATE SET
        approvals     = h.approvals + EXCLUDED.approvals,
        auto_approved = h.auto_approved + EXCLUDED.auto_approved,
        changed       = h.changed + EXCLUDED.changed,
        undone        = h.undone + EXCLUDED.undone,
        complaints    = h.complaints + EXCLUDED.complaints,
        seconds       = h.seconds + EXCLUDED.seconds;
    RETURN NULL;
END
$$;

CREATE TRIGGER ss_trust_ledger_hourly
    AFTER INSERT ON ss_trust_ledger
    FOR EACH ROW EXECUTE FUNCTION ss_trust_hourly_add();

-- Recompute every bucket from the ledger and return how many buckets there are. An operator repair,
-- run as the table owner: it is idempotent, and safe to run at any time and any number of times: the table lock makes an insert that is in flight finish first and
-- makes later ones wait until the new buckets are committed.
CREATE FUNCTION ss_trust_hourly_rebuild() RETURNS bigint
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    buckets bigint;
BEGIN
    LOCK TABLE ss_trust_hourly IN SHARE ROW EXCLUSIVE MODE;
    DELETE FROM ss_trust_hourly;
    INSERT INTO ss_trust_hourly
        (approval_type, bucket, approvals, auto_approved, changed, undone, complaints, seconds)
    SELECT approval_type,
           date_trunc('hour', decided_at, 'UTC'),
           count(*) FILTER (WHERE reverses_id IS NULL
               AND outcome IN ('approved_unchanged', 'approved_edited', 'auto_approved')),
           count(*) FILTER (WHERE reverses_id IS NULL AND outcome = 'auto_approved'),
           count(*) FILTER (WHERE outcome = 'approved_edited'),
           count(*) FILTER (WHERE outcome = 'undone'),
           count(*) FILTER (WHERE outcome = 'complaint'),
           coalesce(sum(least(600, greatest(5, extract(epoch FROM decided_at - seen_at))))
               FILTER (WHERE seen_at IS NOT NULL AND reverses_id IS NULL
                   AND outcome IN ('approved_unchanged', 'approved_edited', 'rejected')), 0)
      FROM ss_trust_ledger
     GROUP BY approval_type, date_trunc('hour', decided_at, 'UTC');
    GET DIAGNOSTICS buckets = ROW_COUNT;
    RETURN buckets;
END
$$;

CREATE TABLE ss_approval_seen (
    approval_id  UUID        PRIMARY KEY,
    seen_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    seen_by      UUID        REFERENCES ss_admins (id)
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_approval_types',  'Signal Story single community: the 13 kinds of ask and which can be trusted'),
    ('ss_trust',           'Signal Story single community: how much each trustable kind of ask comes to an admin'),
    ('ss_trust_ledger',    'Signal Story single community: append-only record of how each approval went'),
    ('ss_approval_seen',   'Signal Story single community: when an admin first opened an approval'),
    ('ss_trust_hourly',    'Signal Story single community: the trust ledger folded by kind and hour');

-- Migration 1505: ss standin.
CREATE TABLE ss_approval_stand_in (
    approval_id        UUID        PRIMARY KEY,
    stand_in_admin_id  UUID        NOT NULL REFERENCES ss_admins (id),
    handed_at          TIMESTAMPTZ NOT NULL,
    auto_resolved_at   TIMESTAMPTZ,
    closed_at          TIMESTAMPTZ
);

CREATE INDEX ss_approval_stand_in_open_idx
    ON ss_approval_stand_in (handed_at DESC) WHERE closed_at IS NULL;

CREATE TABLE ss_stand_in_runs (
    id        BIGINT      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    kind      TEXT        NOT NULL CHECK (kind IN ('daily_list', 'posts')),
    due_on    DATE        NOT NULL,
    outcome   TEXT        NOT NULL CHECK (outcome IN ('auto_approved', 'held_changed', 'held_setting',
                                                      'held_no_stand_in', 'person_approved')),
    at        TIMESTAMPTZ NOT NULL,
    UNIQUE (kind, due_on)
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_approval_stand_in', 'Signal Story single community: approvals handed to the named stand-in'),
    ('ss_stand_in_runs',     'Signal Story single community: one row each time a stand-in rule acted or held');

-- Migration 1503: ss budgets.
CREATE TABLE ss_agent_schedules (
    agent        TEXT        PRIMARY KEY CHECK (agent IN
                     ('scout', 'messenger', 'designer', 'support', 'success', 'publisher', 'bookkeeper')),
    kind         TEXT        NOT NULL CHECK (kind IN
                     ('weekdays', 'every_day', 'day_and_night', 'on_trigger', 'weekly')),
    weekday      SMALLINT    CHECK (weekday BETWEEN 0 AND 6),
    from_minute  SMALLINT    CHECK (from_minute BETWEEN 0 AND 1439),
    to_minute    SMALLINT    CHECK (to_minute BETWEEN 1 AND 1440),
    label        TEXT        NOT NULL CHECK (char_length(label) BETWEEN 1 AND 100),
    is_on        BOOLEAN     NOT NULL DEFAULT true,
    CONSTRAINT ss_agent_schedules_shape CHECK (
        (kind IN ('weekdays', 'every_day') AND weekday IS NULL
            AND from_minute IS NOT NULL AND to_minute IS NOT NULL)
        OR (kind = 'weekly' AND weekday IS NOT NULL AND from_minute IS NOT NULL)
        OR (kind IN ('day_and_night', 'on_trigger') AND weekday IS NULL
            AND from_minute IS NULL AND to_minute IS NULL)
    )
);

CREATE TABLE ss_agent_usage_daily (
    day          DATE        NOT NULL,
    agent        TEXT        NOT NULL CHECK (agent IN
                     ('scout', 'messenger', 'designer', 'support', 'success', 'publisher', 'bookkeeper')),
    jobs         INTEGER     NOT NULL DEFAULT 0 CHECK (jobs >= 0),
    warned_at    TIMESTAMPTZ,
    capped_at    TIMESTAMPTZ,
    over_cap_at  TIMESTAMPTZ,
    PRIMARY KEY (day, agent)
);

CREATE TABLE ss_agent_usage_client_daily (
    day          DATE        NOT NULL,
    business_id  UUID        NOT NULL,
    jobs         INTEGER     NOT NULL DEFAULT 0 CHECK (jobs >= 0),
    PRIMARY KEY (day, business_id)
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_agent_schedules',          'Signal Story single community: the seven agent work windows and On switches'),
    ('ss_agent_usage_daily',        'Signal Story single community: jobs each agent ran per Johannesburg day'),
    ('ss_agent_usage_client_daily', 'Signal Story single community: jobs run for each client per Johannesburg day');

-- Migration 1506: ss browser sites.
CREATE TABLE ss_browser_sites (
    id                TEXT        PRIMARY KEY CHECK (id ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND char_length(id) <= 60),
    label             TEXT        NOT NULL CHECK (char_length(btrim(label)) BETWEEN 1 AND 100),
    address           TEXT        CHECK (address IS NULL OR
                          (char_length(address) >= 1 AND char_length(address) <= 253 AND address = lower(btrim(address)))),
    needs_sign_in     BOOLEAN     NOT NULL,
    signed_in_as      TEXT        CHECK (signed_in_as IS NULL OR char_length(signed_in_as) BETWEEN 1 AND 100),
    sign_in           TEXT        CHECK (sign_in IN ('good', 'needs_attention', 'not_signed_in')),
    health_at         TIMESTAMPTZ,
    used_by           TEXT[]      NOT NULL DEFAULT '{}',
    agents_may        TEXT        NOT NULL CHECK (agents_may IN
                          ('read_only', 'prepare_you_approve', 'buy_from_balance')),
    may_buy           BOOLEAN     NOT NULL DEFAULT false,
    hourly_limit      INTEGER     CHECK (hourly_limit IS NULL OR hourly_limit BETWEEN 1 AND 10000),
    position          INTEGER     NOT NULL CHECK (position >= 0),
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT ss_browser_sites_no_sign_in_is_read_only CHECK (needs_sign_in OR agents_may = 'read_only'),
    CONSTRAINT ss_browser_sites_only_a_buying_site_buys CHECK (agents_may <> 'buy_from_balance' OR may_buy),
    CONSTRAINT ss_browser_sites_no_sign_in_no_sign_in_state CHECK (needs_sign_in OR (signed_in_as IS NULL AND sign_in IS NULL))
);

CREATE UNIQUE INDEX ss_browser_sites_position_idx ON ss_browser_sites (position, id);

-- One row per host: two rows for one host could carry different hourly limits and the broker
-- could not tell which governs. Hosts are stored lower case (the CHECK above).
CREATE UNIQUE INDEX ss_browser_sites_address_idx ON ss_browser_sites (address) WHERE address IS NOT NULL;

CREATE TABLE ss_browser_site_trust (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    site_id          TEXT        NOT NULL REFERENCES ss_browser_sites (id),
    business_id      UUID,
    scope            TEXT        NOT NULL DEFAULT 'scheduling' CHECK (scope IN ('scheduling', 'anything')),
    clean_approvals  INTEGER     NOT NULL DEFAULT 0 CHECK (clean_approvals >= 0),
    trusted_at       TIMESTAMPTZ,
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- One row for the whole site, and at most one for each client on it.
CREATE UNIQUE INDEX ss_browser_site_trust_site_idx
    ON ss_browser_site_trust (site_id)
    WHERE business_id IS NULL;

CREATE UNIQUE INDEX ss_browser_site_trust_client_idx
    ON ss_browser_site_trust (site_id, business_id)
    WHERE business_id IS NOT NULL;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_browser_sites',      'Signal Story single community: the sites an agent may use in the browser'),
    ('ss_browser_site_trust', 'Signal Story single community: what trust covers on a site');

-- Migration 1510: ss language.
CREATE TABLE ss_message_gloss (
    message_id  UUID        PRIMARY KEY REFERENCES ss_messages (id),
    lang        TEXT        NOT NULL CHECK (lang IN ('en', 'fr')),
    english     TEXT        CHECK (english IS NULL OR char_length(english) BETWEEN 1 AND 20000),
    job_id      UUID        REFERENCES ss_agent_jobs (id),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_message_gloss', 'Signal Story single community: the English reading of a French message');

-- Migration 1511: ss agent rules.
CREATE TABLE ss_agent_instructions (
    agent_slug  TEXT        NOT NULL
                CHECK (agent_slug IN ('scout', 'messenger', 'designer', 'support',
                                      'success', 'publisher', 'bookkeeper')),
    version     INTEGER     NOT NULL CHECK (version >= 1),
    items       JSONB       NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(items) = 'array'),
    note        TEXT        NOT NULL DEFAULT '' CHECK (char_length(note) <= 200),
    changed_by  UUID,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (agent_slug, version)
);

CREATE TABLE ss_agent_permissions (
    agent_slug  TEXT        NOT NULL
                CHECK (agent_slug IN ('scout', 'messenger', 'designer', 'support',
                                      'success', 'publisher', 'bookkeeper')),
    action_key  TEXT        NOT NULL CHECK (action_key ~ '^[a-z][a-z0-9_]{0,63}$'),
    level       TEXT        NOT NULL CHECK (level IN ('alone', 'ask_first', 'never')),
    PRIMARY KEY (agent_slug, action_key)
);

CREATE TABLE ss_agent_limits (
    agent_slug  TEXT        NOT NULL
                CHECK (agent_slug IN ('scout', 'messenger', 'designer', 'support',
                                      'success', 'publisher', 'bookkeeper')),
    key         TEXT        NOT NULL CHECK (key ~ '^[a-z][a-z0-9_]{0,63}$'),
    value       JSONB       NOT NULL,
    PRIMARY KEY (agent_slug, key)
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_agent_instructions', 'Signal Story single community: append-only versions of an agent''s instructions'),
    ('ss_agent_permissions',  'Signal Story single community: what each agent may do alone, ask first or never'),
    ('ss_agent_limits',       'Signal Story single community: the numbers each agent works within');
-- migration 1200
CREATE TABLE ss_websites (
    id                  UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id         UUID        NOT NULL,
    slug                TEXT        CHECK (slug IS NULL OR char_length(slug) BETWEEN 1 AND 63),
    state               TEXT        NOT NULL DEFAULT 'draft'
                        CHECK (state IN ('draft', 'publishing', 'live', 'taken_down')),
    repo_name           TEXT        CHECK (repo_name IS NULL OR char_length(repo_name) BETWEEN 1 AND 100),
    current_version_id  UUID,
    domain_choice       TEXT        CHECK (domain_choice IS NULL OR char_length(domain_choice) BETWEEN 1 AND 40),
    domain_address      TEXT        CHECK (domain_address IS NULL OR char_length(domain_address) BETWEEN 1 AND 253),
    live_host           TEXT        CHECK (live_host IS NULL OR char_length(live_host) BETWEEN 1 AND 253),
    live_at             TIMESTAMPTZ,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- One website per business.
CREATE UNIQUE INDEX ss_websites_business_idx ON ss_websites (business_id);

CREATE TABLE ss_website_versions (
    id            UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    website_id    UUID        NOT NULL REFERENCES ss_websites (id),
    n             INTEGER     NOT NULL CHECK (n >= 1),
    zip_sha256    BYTEA       NOT NULL CHECK (octet_length(zip_sha256) = 32),
    files_count   INTEGER     NOT NULL DEFAULT 0 CHECK (files_count >= 0),
    bytes         BIGINT      NOT NULL DEFAULT 0 CHECK (bytes >= 0),
    manifest      JSONB       NOT NULL DEFAULT '{}'::jsonb,
    findings      JSONB       NOT NULL DEFAULT '[]'::jsonb,
    tries         INTEGER     NOT NULL DEFAULT 0 CHECK (tries >= 0),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- Versions of one website are numbered 1, 2, 3, ... and the same zip is the same version.
    CONSTRAINT ss_website_versions_n_unique UNIQUE (website_id, n),
    CONSTRAINT ss_website_versions_zip_unique UNIQUE (website_id, zip_sha256),
    -- The target of the outbox's composite foreign key: a version of THIS website.
    CONSTRAINT ss_website_versions_website_id_id_unique UNIQUE (website_id, id)
);

CREATE TABLE ss_previews (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id      UUID        NOT NULL,
    website_id       UUID        NOT NULL REFERENCES ss_websites (id),
    state            TEXT        NOT NULL DEFAULT 'building'
                     CHECK (state IN ('building', 'held_back', 'ready', 'ready_test', 'sent',
                                      'opened', 'changes_asked', 'paid', 'closed')),
    held_reason      TEXT        CHECK (held_reason IS NULL
                                        OR held_reason IN ('lint_failed', 'self_check', 'spot_check')),
    first_opened_at  TIMESTAMPTZ,
    open_count       INTEGER     NOT NULL DEFAULT 0 CHECK (open_count >= 0),
    sent_at          TIMESTAMPTZ,
    work_event_id    TEXT        CHECK (work_event_id IS NULL OR char_length(work_event_id) BETWEEN 1 AND 128),
    tries            INTEGER     NOT NULL DEFAULT 0 CHECK (tries >= 0),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now()
    -- ss_previews_held_reason_matches_state (a held back preview always says why, every other
    -- state has no reason) is added by scripts/reconcile-schema-after-pgschema.sql: pgschema
    -- drops that CHECK.
);

-- One active (not closed) preview per business: a second start is the same preview.
CREATE UNIQUE INDEX ss_previews_one_active_idx ON ss_previews (business_id) WHERE state <> 'closed';
-- A business's previews, newest first.
CREATE INDEX ss_previews_business_idx ON ss_previews (business_id, created_at DESC);
-- The Previews board: one state, most recently changed first, keyset.
CREATE INDEX ss_previews_state_idx ON ss_previews (state, updated_at DESC, id DESC);
-- The foreign key from the website.
CREATE INDEX ss_previews_website_idx ON ss_previews (website_id);

CREATE TABLE ss_preview_tokens (
    token_hash      BYTEA       PRIMARY KEY CHECK (octet_length(token_hash) = 32),
    preview_id      UUID        NOT NULL REFERENCES ss_previews (id),
    created_at      TIMESTAMPTZ NOT NULL DEFAULT now(),
    revoked_at      TIMESTAMPTZ,
    revoked_reason  TEXT        CHECK (revoked_reason IS NULL OR char_length(revoked_reason) BETWEEN 1 AND 60)
);

-- The foreign key, "all links ever made for a preview" and revoking the live ones: a preview has a
-- handful of tokens, so one range of this index with a revoked_at filter is enough.
CREATE INDEX ss_preview_tokens_preview_idx ON ss_preview_tokens (preview_id);

CREATE TABLE ss_preview_events (
    id          BIGINT      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    preview_id  UUID        NOT NULL REFERENCES ss_previews (id),
    kind        TEXT        NOT NULL CHECK (char_length(kind) BETWEEN 1 AND 40),
    at          TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_preview_events_preview_idx ON ss_preview_events (preview_id, at, id);

CREATE TABLE ss_preview_change_asks (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    preview_id       UUID        NOT NULL REFERENCES ss_previews (id),
    what             TEXT        NOT NULL CHECK (char_length(what) BETWEEN 1 AND 40),
    text             TEXT        NOT NULL DEFAULT '' CHECK (char_length(text) <= 4000),
    photo_media_ids  TEXT[]      NOT NULL DEFAULT '{}'::text[] CHECK (cardinality(photo_media_ids) <= 20),
    state            TEXT        NOT NULL DEFAULT 'asked'
                     CHECK (state IN ('asked', 'building', 'done', 'cancelled')),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX ss_preview_change_asks_preview_idx ON ss_preview_change_asks (preview_id, created_at DESC);

CREATE TABLE ss_website_outbox (
    id               UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    website_id       UUID        NOT NULL REFERENCES ss_websites (id),
    kind             TEXT        NOT NULL
                     CHECK (kind IN ('commit_version', 'publish_live', 'live_check', 'payment_paid')),
    version_id       UUID        NOT NULL,
    state            TEXT        NOT NULL DEFAULT 'queued' CHECK (state IN ('queued', 'running', 'done')),
    attempts         INTEGER     NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    next_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- The claim a running row is held under: set afresh by every claim, cleared when the row
    -- is finished, failed or its lease is lost. complete and fail must present it, so a worker
    -- whose lease ran out cannot finish or fail a row another worker now holds.
    claim_id         UUID,
    last_error_code  TEXT        CHECK (last_error_code IS NULL OR char_length(last_error_code) BETWEEN 1 AND 100),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- The same work for the same version is queued once.
    CONSTRAINT ss_website_outbox_once UNIQUE (website_id, kind, version_id),
    -- The version belongs to the website the work is for.
    CONSTRAINT ss_website_outbox_version_of_website_fkey
        FOREIGN KEY (website_id, version_id) REFERENCES ss_website_versions (website_id, id)
);

-- The claim: due work, oldest first. Done rows are not in the index.
CREATE INDEX ss_website_outbox_due_idx ON ss_website_outbox (next_at) WHERE state IN ('queued', 'running');
-- The foreign key from the version.
CREATE INDEX ss_website_outbox_version_idx ON ss_website_outbox (website_id, version_id);

CREATE TABLE ss_counters (
    key         TEXT        PRIMARY KEY CHECK (char_length(key) BETWEEN 1 AND 100),
    n           BIGINT      NOT NULL DEFAULT 0 CHECK (n >= 0),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_websites',            'Signal Story single community: the website of each business'),
    ('ss_website_versions',    'Signal Story single community: the versions of a website the Designer built'),
    ('ss_previews',            'Signal Story single community: the preview an owner is shown before paying'),
    ('ss_preview_tokens',      'Signal Story single community: preview links, only the hash is kept'),
    ('ss_preview_events',      'Signal Story single community: append-only history of a preview'),
    ('ss_preview_change_asks', 'Signal Story single community: what an owner asked to change in a preview'),
    ('ss_website_outbox',      'Signal Story single community: publishing work waiting to run or retry'),
    ('ss_counters',            'Signal Story single community: named counters');

-- Migration 1206: ss agent placements (Phase 3, laptop takeover). The app role's REVOKEs and the
-- operator-global seed rows are in scripts/reconcile-schema-after-pgschema.sql.
CREATE TABLE ss_agent_placements (
    agent        TEXT        NOT NULL REFERENCES ss_agents(slug),
    generation   BIGINT      NOT NULL CHECK (generation >= 2),
    computer_id  UUID        NOT NULL REFERENCES ss_computers(id),
    lease_until  TIMESTAMPTZ NOT NULL,
    reason       TEXT        NOT NULL CHECK (reason IN ('takeover', 'giveback')),
    changed_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (agent, generation)
);

CREATE TABLE ss_computer_presence (
    computer_id   UUID        PRIMARY KEY REFERENCES ss_computers(id),
    seen_at       TIMESTAMPTZ NOT NULL,
    online_since  TIMESTAMPTZ NOT NULL
);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_agent_placements',  'Signal Story is a single community; which computer runs the seven agents, with its generation'),
    ('ss_computer_presence', 'Signal Story is a single community; how long each computer has been online without a gap');

-- Signal Story Phase 3 (migration 1201): client accounts, portal sessions and custodial keys. The
-- REVOKEs from ss_app are in scripts/reconcile-schema-after-pgschema.sql.
CREATE TABLE ss_client_accounts (
    id                   UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id          UUID        NOT NULL,
    wa_id                TEXT        NOT NULL CHECK (wa_id ~ '^[0-9]{6,15}$'),
    status               TEXT        NOT NULL DEFAULT 'preview_only'
                         CHECK (status IN ('preview_only', 'active')),
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    activated_at         TIMESTAMPTZ,
    signed_in_at         TIMESTAMPTZ,
    previews_revoked_at  TIMESTAMPTZ
);

CREATE UNIQUE INDEX ss_client_accounts_business_idx ON ss_client_accounts (business_id);
CREATE UNIQUE INDEX ss_client_accounts_wa_id_idx ON ss_client_accounts (wa_id);

CREATE TABLE ss_portal_sessions (
    id            UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    account_id    UUID        NOT NULL REFERENCES ss_client_accounts (id),
    token_hash    BYTEA       NOT NULL CHECK (octet_length(token_hash) = 32),
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_seen_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    idle_seconds  INTEGER     NOT NULL CHECK (idle_seconds > 0),
    expires_at    TIMESTAMPTZ NOT NULL,
    revoked_at    TIMESTAMPTZ
);

CREATE UNIQUE INDEX ss_portal_sessions_token_idx ON ss_portal_sessions (token_hash);
-- Sign an account out everywhere, and find an account's live sessions.
CREATE INDEX ss_portal_sessions_account_idx ON ss_portal_sessions (account_id) WHERE revoked_at IS NULL;

CREATE TABLE ss_portal_keys (
    account_id   UUID        PRIMARY KEY REFERENCES ss_client_accounts (id),
    public_key   TEXT        NOT NULL CHECK (public_key ~ '^[0-9a-f]{64}$'),
    sealed_nsec  BYTEA       NOT NULL CHECK (octet_length(sealed_nsec) > 12),
    kek_id       TEXT        NOT NULL CHECK (char_length(kek_id) BETWEEN 1 AND 64),
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX ss_portal_keys_public_key_idx ON ss_portal_keys (public_key);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_client_accounts', 'Signal Story single community: the owner portal accounts, one per business with a preview'),
    ('ss_portal_sessions', 'Signal Story single community: signed-in portal browsers, stored as a hash of the cookie'),
    ('ss_portal_keys', 'Signal Story single community: each account''s sealed custodial Nostr key');


-- Migration 1500: ss channels.
CREATE TABLE ss_channels (
    slug         TEXT        PRIMARY KEY
                 CONSTRAINT ss_channels_slug_length CHECK (char_length(slug) BETWEEN 1 AND 64)
                 CONSTRAINT ss_channels_slug_shape CHECK (slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$'),
    name         TEXT        NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 60),
    purpose      TEXT        NOT NULL DEFAULT '' CHECK (char_length(purpose) <= 280),
    is_default   BOOLEAN     NOT NULL DEFAULT false,
    position     INTEGER     NOT NULL CHECK (position >= 1),
    created_by   UUID        REFERENCES ss_admins (id),
    archived_at  TIMESTAMPTZ,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Board order, and no two channels in the same place.
CREATE UNIQUE INDEX ss_channels_position_idx ON ss_channels (position);
-- A name is taken whatever its case (the slug is already unique as the primary key).
CREATE UNIQUE INDEX ss_channels_name_idx ON ss_channels (lower(btrim(name)));

CREATE TABLE ss_channel_agents (
    channel_slug  TEXT        NOT NULL REFERENCES ss_channels (slug),
    agent_slug    TEXT        NOT NULL CHECK (char_length(agent_slug) BETWEEN 1 AND 32),
    PRIMARY KEY (channel_slug, agent_slug)
);

-- "May this agent post in that channel?" starts from the agent.
CREATE INDEX ss_channel_agents_agent_idx ON ss_channel_agents (agent_slug, channel_slug);

CREATE TABLE ss_channel_post_rules (
    channel_slug     TEXT    PRIMARY KEY REFERENCES ss_channels (slug),
    on_start         BOOLEAN NOT NULL DEFAULT true,
    on_needs_person  BOOLEAN NOT NULL DEFAULT true,
    on_finished      BOOLEAN NOT NULL DEFAULT true
);

CREATE TABLE ss_channel_admin_prefs (
    channel_slug  TEXT        NOT NULL REFERENCES ss_channels (slug),
    admin_id      UUID        NOT NULL REFERENCES ss_admins (id),
    notify        TEXT        NOT NULL CHECK (notify IN ('named', 'every_thread', 'never')),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (channel_slug, admin_id)
);


INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_channels',            'Signal Story single community: the registry of channels'),
    ('ss_channel_agents',      'Signal Story single community: which agents are in which channel'),
    ('ss_channel_post_rules',  'Signal Story single community: when agents post in a channel'),
    ('ss_channel_admin_prefs', 'Signal Story single community: how much each admin hears about a channel');

-- The seven default channels, in board order. Nothing but these seven is seeded.
INSERT INTO ss_channels (slug, name, purpose, is_default, position) VALUES
    ('today',         'today',         'What needs doing today.',               true, 1),
    ('outreach',      'outreach',      'Finding and writing to new businesses.', true, 2),
    ('previews',      'previews',      'Previews being built and checked.',      true, 3),
    ('going-live',    'going-live',    'Sites going live.',                      true, 4),
    ('posts',         'posts',         'Posts for clients.',                     true, 5),
    ('money',         'money',         'Payments, refunds and the books.',       true, 6),
    ('entrepreneurs', 'entrepreneurs', 'Entrepreneurs and their clients.',       true, 7);

INSERT INTO ss_channel_post_rules (channel_slug)
SELECT slug FROM ss_channels;

INSERT INTO ss_channel_agents (channel_slug, agent_slug) VALUES
    ('today',         'designer'),
    ('today',         'publisher'),
    ('today',         'success'),
    ('today',         'bookkeeper'),
    ('today',         'scout'),
    ('today',         'messenger'),
    ('today',         'support'),
    ('outreach',      'scout'),
    ('outreach',      'messenger'),
    ('previews',      'designer'),
    ('previews',      'scout'),
    ('previews',      'support'),
    ('going-live',    'designer'),
    ('going-live',    'success'),
    ('posts',         'publisher'),
    ('posts',         'success'),
    ('money',         'bookkeeper'),
    ('money',         'support'),
    ('entrepreneurs', 'support'),
    ('entrepreneurs', 'success');

-- Migration 1501: ss inbox.
CREATE TABLE ss_inbox_threads (
    thread_id             UUID        PRIMARY KEY,
    channel_slug          TEXT        NOT NULL CHECK (char_length(channel_slug) BETWEEN 1 AND 64),
    business_id           UUID,
    title                 TEXT        NOT NULL CHECK (char_length(title) BETWEEN 1 AND 200),
    state                 TEXT        NOT NULL CHECK (state IN ('waiting', 'quiet')),
    ask_id                UUID,
    ask_kind              TEXT        CHECK (char_length(ask_kind) BETWEEN 1 AND 64),
    with_kind             TEXT        CHECK (with_kind IN ('signal_story', 'entrepreneur')),
    with_entrepreneur_id  UUID,
    waiting_since         TIMESTAMPTZ,
    last_author           TEXT        NOT NULL CHECK (char_length(last_author) BETWEEN 1 AND 200),
    last_preview          TEXT        NOT NULL CHECK (char_length(last_preview) <= 160),
    last_at               TIMESTAMPTZ NOT NULL,
    resolved_at           TIMESTAMPTZ,
    resolved_by           TEXT        CHECK (char_length(resolved_by) BETWEEN 1 AND 200),
    CONSTRAINT ss_inbox_threads_waiting_has_since
        CHECK ((state = 'waiting') = (waiting_since IS NOT NULL)),
    -- "a implies b" is written (a) <= (b) on booleans, so no CHECK needs an OR.
    CONSTRAINT ss_inbox_threads_waiting_has_ask
        CHECK ((state = 'waiting') <= (ask_id IS NOT NULL)),
    CONSTRAINT ss_inbox_threads_waiting_not_resolved
        CHECK ((state = 'waiting') <= (resolved_at IS NULL AND resolved_by IS NULL)),
    CONSTRAINT ss_inbox_threads_entrepreneur_has_id
        CHECK ((with_kind = 'entrepreneur') = (with_entrepreneur_id IS NOT NULL))
);

-- The waiting tab: oldest waiting first, keyset on (waiting_since, thread_id).
CREATE INDEX ss_inbox_threads_waiting_idx
    ON ss_inbox_threads (waiting_since, thread_id)
    WHERE state = 'waiting';

-- Done today: newest resolved first.
CREATE INDEX ss_inbox_threads_resolved_idx
    ON ss_inbox_threads (resolved_at DESC, thread_id DESC)
    WHERE resolved_at IS NOT NULL;

-- A channel's feed, newest first.
CREATE INDEX ss_inbox_threads_channel_idx
    ON ss_inbox_threads (channel_slug, last_at DESC, thread_id DESC);

CREATE TABLE ss_inbox_open_asks (
    thread_id  UUID        NOT NULL REFERENCES ss_inbox_threads (thread_id),
    ask_id     UUID        NOT NULL,
    ask_kind   TEXT        NOT NULL CHECK (char_length(ask_kind) BETWEEN 1 AND 64),
    opened_at  TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (thread_id, ask_id)
);

CREATE TABLE ss_inbox_follows (
    thread_id   UUID        NOT NULL REFERENCES ss_inbox_threads (thread_id),
    admin_id    UUID        NOT NULL REFERENCES ss_admins (id),
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (thread_id, admin_id)
);

-- The Following tab starts from the admin.
CREATE INDEX ss_inbox_follows_admin_idx ON ss_inbox_follows (admin_id, thread_id);

CREATE TABLE ss_inbox_checkpoint (
    source      TEXT        PRIMARY KEY CHECK (char_length(source) BETWEEN 1 AND 64),
    last_seq    BIGINT      NOT NULL CHECK (last_seq >= 0),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- A thread is history (resolved asks are what "done today" shows), never deleted; the projector
-- only moves rows forward. Following is undone by deleting the follow row.

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_inbox_threads',    'Signal Story single community: the inbox read model, one row per thread'),
    ('ss_inbox_open_asks',  'Signal Story single community: the asks that are open in each inbox thread'),
    ('ss_inbox_follows',    'Signal Story single community: which admin follows which thread'),
    ('ss_inbox_checkpoint', 'Signal Story single community: how far the inbox projector has read');
