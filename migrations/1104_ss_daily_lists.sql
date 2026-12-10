-- Signal Story Phase 2, the daily list: one list of offers per send date and sending number
-- (ss_daily_lists) and one row per business on it (ss_daily_list_items).
--
-- whatsapp_connection_id is a plain uuid: whatsapp_connections is Colony's table with a composite
-- key (community_id, id), and Signal Story reads it by id in code. prepared_job_id is a real
-- foreign key to the job that drew the list up (1103). approved_by is a plain admin id.
--
-- A list for a date and a number exists once: a second "prepare tomorrow's list" run finds the
-- first. An item's state is its place in the sending story; the sender's final claim still reads
-- whatsapp_suppressions, so a list item never decides on its own that a number may be messaged.
--
-- COST SHAPE (a list is 30 to 100 items a day; checked at 10 times that, 1,000 items a list):
--   ss_daily_lists       one row per number per day. Read by (send_date, whatsapp_connection_id),
--                        the unique key, and by send_date range for the history page.
--   ss_daily_list_items  read by list: primary key range (list_id), then ordered by position (the
--                        list is small). The sender takes the next queued item by (list_id,
--                        position) over the partial queued index: one probe. "Has this business
--                        been offered before" is one probe of the business index.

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

-- The sender's next item: the lowest position still queued on a list.
CREATE INDEX ss_daily_list_items_queued_idx ON ss_daily_list_items (list_id, position) WHERE state = 'queued';
-- Every list a business has been on.
CREATE INDEX ss_daily_list_items_business_idx ON ss_daily_list_items (business_id);

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_daily_lists',      'Signal Story single community: the day''s list of offers'),
    ('ss_daily_list_items', 'Signal Story single community: one business on a day''s list');
