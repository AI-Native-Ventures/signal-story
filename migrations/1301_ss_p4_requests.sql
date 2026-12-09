-- Signal Story Phase 4, requests: what a client asks for (a change, photos, a brand update, more
-- pages, or something passed on from a chat) and the photos that came with it.
--
-- with_party says who has the request now. It is the same short list the add-on setup uses
-- (1302): admin (shown as "You"), designer, publisher, success, client, or person (a named
-- person, whose id is with_person_id). A request is "with a person" exactly when it names one.
--
-- Ids that point at other phases' tables are plain uuids with no foreign key.
-- MIGRATION 1307 IS RESERVED for the cross-phase foreign keys (a later task owns it).
-- It must add, for this file:
--   ss_requests.business_id -> ss_businesses (id)                                      (Phase 2, 1101)
--   ss_requests.thread_id -> ss_threads (id)                                           (Phase 2, 1105)
--   ss_requests.job_id -> ss_agent_jobs (id)                                           (Phase 2, 1103)
--   ss_requests.via_entrepreneur_id, ss_requests.with_person_id -> ss_entrepreneurs (id)
--     (Phase 5: confirm the table name when that task wires it)
-- ss_request_files.media_id points at the media store, not at a table, so it gets no key.
--
-- COST SHAPE: one row per request, at launch about 500 clients x a few a month, 5,000 clients at
-- 10x. The admin Requests screen is a keyset list on (created_at, id) filtered by status, and the
-- four tiles are one grouped pass over the open rows plus the last 30 days of done ones. A client
-- reads its own requests newest first.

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

-- Admin tabs: one status, newest first, keyset on (created_at, id).
CREATE INDEX ss_requests_status_idx ON ss_requests (status, created_at DESC, id DESC);

-- A client's own list, newest first.
CREATE INDEX ss_requests_business_idx ON ss_requests (business_id, created_at DESC, id DESC);

-- "Done by agents this week" and the usual hours: done rows in a time window.
CREATE INDEX ss_requests_done_idx ON ss_requests (done_at) WHERE done_at IS NOT NULL;

CREATE TABLE ss_request_files (
    request_id  UUID        NOT NULL REFERENCES ss_requests (id),
    media_id    UUID        NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (request_id, media_id)
);

-- The app role reads, inserts and changes these rows, and cannot delete or truncate them.
REVOKE DELETE, TRUNCATE ON TABLE ss_requests, ss_request_files FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_requests',      'Signal Story single community: client requests'),
    ('ss_request_files', 'Signal Story single community: photos that came with a request');
