-- Signal Story Phase 4, requests: what a client asks for (a change, photos, a brand update, more
-- pages, or something passed on from a chat) and the photos that came with it.
--
-- with_party says who has the request now. It is the same short list the add-on setup uses
-- (1302): admin (shown as "You"), designer, publisher, success, client, or person (a named
-- person, whose id is with_person_id). Ids that point at other phases' tables (business, thread,
-- job, media, entrepreneur, person) are plain uuids with no foreign key.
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
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now()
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

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_requests',      'Signal Story single community: client requests'),
    ('ss_request_files', 'Signal Story single community: photos that came with a request');
