-- Signal Story Phase 6, the inbox read model: one row per thread (ss_inbox_threads), who follows
-- which thread (ss_inbox_follows) and how far the projector has read its source
-- (ss_inbox_checkpoint).
--
-- Phase 2 owns threads and messages and Phases 3 to 5 add asks, so Phase 6 keeps its own table and
-- is fed through one trait (see crates/buzz-relay/src/ss/p6/inbox). The three places that show
-- a waiting thread (Channels, Needs a person, Browser approvals) all read the same row. Nothing
-- here has a foreign key into another phase: ids are plain uuids, channels are slugs as text, and
-- the projector never trusts the source to be tidy (every length is checked here as well).
--
-- A thread is `waiting` while one of its asks is open and `quiet` otherwise. The checks pin the
-- two states together, so a row can never say waiting without a waiting_since and an ask, or
-- carry a resolved_at while it is still waiting.
--
-- A thread can have several asks open at once, so every open ask has a row in ss_inbox_open_asks
-- (the projector adds one when an ask opens and removes it when the ask resolves). The thread row
-- is the summary of those rows: while any is open the thread is `waiting` and its ask_id,
-- ask_kind and waiting_since are those of the OLDEST open ask. Resolving one ask while another is
-- open keeps the thread waiting on the other. Once none is open the thread is `quiet` and keeps
-- the ask that closed it (ask_id) with resolved_at and resolved_by.
--
-- ask_id is a uuid. author and resolver columns are text: an author label as the source gives it
-- (an agent slug, a person, a client) and an actor reference for the resolver (person:<uuid>,
-- agent:<slug>, system).
--
-- COST SHAPE (about 20 rows per client: 10,000 at the target of 500 clients, 100,000 at 10x):
--   waiting rows stay under 500 and have their own partial index, so a page of the waiting tab
--   is an index scan of at most those rows (target under 10 ms at 100,000 rows).
--   done today reads ss_inbox_threads_resolved_idx, newest first, and stops at the page size.
--   a channel feed reads ss_inbox_threads_channel_idx, newest first, keyset.
--   the projector writes 500 events a batch in a fixed number of statements: one read of the
--   thread rows and one of their open asks (primary key probes by thread_id), one upsert of the
--   threads that changed, one delete and one insert of open asks, one checkpoint upsert.
--   ss_inbox_open_asks holds one row per open ask (the waiting threads, so well under 1,000 rows).
-- ss_inbox_follows holds a handful of rows per admin and is read by admin_id.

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
REVOKE DELETE, TRUNCATE ON TABLE ss_inbox_threads, ss_inbox_checkpoint FROM ss_app;
REVOKE TRUNCATE ON TABLE ss_inbox_open_asks, ss_inbox_follows FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_inbox_threads',    'Signal Story single community: the inbox read model, one row per thread'),
    ('ss_inbox_open_asks',  'Signal Story single community: the asks that are open in each inbox thread'),
    ('ss_inbox_follows',    'Signal Story single community: which admin follows which thread'),
    ('ss_inbox_checkpoint', 'Signal Story single community: how far the inbox projector has read');
