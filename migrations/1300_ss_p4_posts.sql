-- Signal Story Phase 4, posts: the weekly posts a client sees, the week each set belongs to, and
-- the client's own choices about them (wait for my OK, which messages they get, language).
--
-- business_id and every other id that points at a Phase 2 or Phase 3 table (jobs, media, threads)
-- is a plain uuid with no foreign key: those tables are created by other phases and may not exist
-- when this file runs. The relay code checks the business before it writes.
--
-- Every enum is text with a check. Money does not appear here. Times are timestamptz and the
-- calendar days are date (a week is named by its first day).
--
-- COST SHAPE (launch is 500 clients, the check runs at 10 times that, 5,000):
--   ss_posts        about 7 rows per we-post client per week: 3,500 a week and 180k a year at
--                   launch, 1.8M a year at 10x. Read by: today's posting queue and the Sunday
--                   scheduling pass (range on goes_out_at over the partial index), this week's
--                   counts (range on week_start), a client's own week (the unique key leads with
--                   business_id).
--   ss_post_weeks   one row per client per week: 500 a week at launch, 5,000 at 10x. Read by the
--                   Sunday pass (partial index on the states that still have work to do).
--   ss_client_prefs one row per client, read by primary key.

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
    -- A picture always says where it came from (stock people are refused by the code, not here).
    CONSTRAINT ss_posts_image_has_source CHECK (image_media_id IS NULL OR image_source IS NOT NULL),
    -- One post per slot per week per client: a second run of the weekly maker cannot double up.
    CONSTRAINT ss_posts_slot_unique UNIQUE (business_id, week_start, slot)
);

-- The posting queue and the Sunday pass: posts that are on their way out, by the time they go.
CREATE INDEX ss_posts_goes_out_open_idx
    ON ss_posts (goes_out_at)
    WHERE status IN ('ready', 'client_ok', 'scheduled');

-- This week's counts and the weekly maker's own-week check, across clients.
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

-- Weeks that still have scheduling to do: the Sunday pass reads only these.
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

-- Signal Story is one community, so its own records carry no community_id and are registered
-- here with the other deployment-wide tables (the migration lint reads this registry).
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_posts',        'Signal Story single community: weekly posts'),
    ('ss_post_weeks',   'Signal Story single community: the week each set of posts belongs to'),
    ('ss_client_prefs', 'Signal Story single community: client choices about posts, notices and language');
