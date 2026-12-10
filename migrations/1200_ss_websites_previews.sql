-- Signal Story Phase 3, websites and previews (P3-T10): the website of a business and the versions
-- the Designer built for it (ss_websites, ss_website_versions), the preview an owner is shown
-- before paying (ss_previews), the links that open it (ss_preview_tokens), what happened to it
-- (ss_preview_events, ss_preview_change_asks), the work the publisher still has to do for a
-- website (ss_website_outbox) and a small table of named counters (ss_counters).
--
-- business_id is a plain uuid with an index and NO foreign key: ss_businesses is Phase 2's table
-- and the foreign keys to it arrive together in migration 1290. Phase 3 code never reads a Phase 2
-- table directly; it goes through the ports in crates/buzz-relay/src/ss/p3/ports.rs.
--
-- ss_websites.slug is left without a unique index on purpose: migration 1208 adds the unique index
-- with the reserved-word check. current_version_id is a plain uuid (no foreign key) because the
-- version table points back at the website; the code that sets it always sets a version of the same
-- website. One website per business (ss_websites_business_idx), one ACTIVE preview per business
-- (ss_previews_one_active_idx: every state but closed), so a business can be previewed again only
-- after its earlier preview was closed.
--
-- A preview link is a random token (32 bytes, base64url, 43 characters). ONLY the sha256 of the
-- token is stored (ss_preview_tokens.token_hash), never the token. Revoking sets revoked_at; a
-- token row is never deleted.
--
-- GRANTS for ss_app (the default privileges of 1002 give every table SELECT, INSERT, UPDATE and
-- DELETE; this file takes DELETE away from all eight tables, and UPDATE as well from the history
-- table ss_preview_events, which is append-only). TRUNCATE is never granted. The append-only table
-- is named in APPEND_ONLY_LATER in crates/buzz-relay/src/ss/settings_postgres_tests.rs.
--
-- COST SHAPE (launch is 5,000 businesses; checked at 10 times that, 50,000 businesses, 50,000
-- previews, 500,000 events, 100,000 outbox rows). Nothing here scans a table:
--   ss_websites        read by primary key, or by business_id (unique index): one probe.
--   ss_website_versions  read by primary key, or by (website_id, n) / (website_id, zip_sha256) (the
--                      two unique indexes): one probe. Next n: one backwards probe of (website_id, n).
--   ss_previews        read by primary key, by token (token -> preview by primary key), by the one
--                      active preview of a business (partial unique index: one probe). Board lists
--                      are keyset on (state, updated_at, id): one range that stops at LIMIT.
--   ss_preview_tokens  read by token_hash (primary key): one probe. Revoke all of a preview: a range
--                      of ss_preview_tokens_preview_idx (preview_id) over that preview's few tokens.
--   ss_preview_events  one row per open or state change, read by (preview_id, at, id) range.
--   ss_preview_change_asks  a handful per preview, read by (preview_id, created_at) range.
--   ss_website_outbox  enqueue is one probe of the unique (website_id, kind, version_id) index.
--                      The claim reads ONLY ss_website_outbox_due_idx (next_at, for queued and
--                      running rows): rows that are done are not in it, so it holds the live work
--                      (a few hundred rows) however many rows the table has.
--   ss_counters        one row per counter, read and bumped by primary key.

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
    updated_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- A held back preview always says why; every other state has no reason.
    CONSTRAINT ss_previews_held_reason_matches_state
        CHECK ((state = 'held_back') = (held_reason IS NOT NULL))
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
        FOREIGN KEY (website_id, version_id) REFERENCES ss_website_versions (website_id, id),
    -- A running row is always held under a claim.
    CONSTRAINT ss_website_outbox_running_has_claim
        CHECK (state <> 'running' OR claim_id IS NOT NULL)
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

REVOKE DELETE ON TABLE ss_websites, ss_website_versions, ss_previews, ss_preview_tokens,
                       ss_preview_change_asks, ss_website_outbox, ss_counters FROM ss_app;
-- History: read and insert only.
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_preview_events FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_websites',            'Signal Story single community: the website of each business'),
    ('ss_website_versions',    'Signal Story single community: the versions of a website the Designer built'),
    ('ss_previews',            'Signal Story single community: the preview an owner is shown before paying'),
    ('ss_preview_tokens',      'Signal Story single community: preview links, only the hash is kept'),
    ('ss_preview_events',      'Signal Story single community: append-only history of a preview'),
    ('ss_preview_change_asks', 'Signal Story single community: what an owner asked to change in a preview'),
    ('ss_website_outbox',      'Signal Story single community: publishing work waiting to run or retry'),
    ('ss_counters',            'Signal Story single community: named counters');
