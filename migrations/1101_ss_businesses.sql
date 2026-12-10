-- Signal Story Phase 2, businesses: every prospect, lead and client is one row in ss_businesses.
-- Its pipeline stage lives on the row; every change of stage is also one row in the append-only
-- ss_stage_events, and a fit score is one row per scoring version in ss_prospect_scores.
--
-- entrepreneur_id has no foreign key: the table is Phase 5's. The admin id columns (accepted_by,
-- actor_id) are plain values with no foreign key, like ss_settings.changed_by.
--
-- APPEND-ONLY. ss_stage_events is history. A row trigger refuses UPDATE and DELETE and a
-- statement trigger refuses TRUNCATE, for every role including the owner (the message is
-- "stage history is append-only"). ss_app is also refused by privilege: UPDATE, DELETE and
-- TRUNCATE are revoked below, so it sees "permission denied" first. Migration 1002 hands every
-- new table the blanket grant, so this revoke is what makes the table append-only for ss_app, and
-- the table is named in APPEND_ONLY_LATER in crates/buzz-relay/src/ss/settings_postgres_tests.rs.
-- The refusing function is shared with ss_job_steps (1103): the message is its argument.
--
-- COST SHAPE (launch is 50,000 leads; checked at 10 times that, 500,000, with 2,000,000 stage
-- events). Nothing here scans a table for a list or a count:
--   ss_businesses       Pipeline and Leads lists: keyset on (stage, last_activity_at, id) or
--                       (stage, stage_changed_at, id), one index range scan that stops at LIMIT.
--                       Tab counts: one GROUP BY stage over the partial (stage) index, index only.
--                       Accepting and ranking prospects: the partial fit index, descending.
--                       Duplicate check on add or find: dedupe_key, wa_id and google_place_id are
--                       each one unique-index probe per row. A write maintains 9 indexes; the
--                       heaviest write is a 500-row bulk accept, measured in the task report.
--   ss_prospect_scores  one row per business per scoring version, read by primary key.
--   ss_stage_events     one row per move, about 4 per business at most. Read by (business_id, at)
--                       for a card's history and by (to_stage, at) for "entered stage X between".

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
    -- Someone who accepted a prospect did it at some time. (The system can accept with no admin.)
    CONSTRAINT ss_businesses_accepted_by_needs_time CHECK (accepted_by IS NULL OR accepted_at IS NOT NULL)
);

-- One row per business, however it was found: the same number, the same Google place, the same
-- normalised name and area are the same business. A second insert is refused.
CREATE UNIQUE INDEX ss_businesses_dedupe_key_idx ON ss_businesses (dedupe_key);
CREATE UNIQUE INDEX ss_businesses_wa_id_idx ON ss_businesses (wa_id) WHERE wa_id IS NOT NULL;
CREATE UNIQUE INDEX ss_businesses_google_place_id_idx
    ON ss_businesses (google_place_id) WHERE google_place_id IS NOT NULL;

-- Pipeline and Leads lists: one stage, newest activity first, keyset.
CREATE INDEX ss_businesses_stage_activity_idx
    ON ss_businesses (stage, last_activity_at DESC, id DESC);
-- The same lists ordered by when the card entered the stage.
CREATE INDEX ss_businesses_stage_changed_idx
    ON ss_businesses (stage, stage_changed_at DESC, id DESC);
-- Who to message next: accepted, not contacted, best fit first (an unscored one last). id is the
-- keyset tie-break, so a page boundary never repeats or skips a business with an equal score.
CREATE INDEX ss_businesses_next_to_offer_idx
    ON ss_businesses (fit_score DESC NULLS LAST, id DESC)
    WHERE stage = 'not_contacted' AND accepted_at IS NOT NULL;
-- The stage tab counts: GROUP BY stage over accepted businesses is an index-only scan.
CREATE INDEX ss_businesses_accepted_stage_idx ON ss_businesses (stage) WHERE accepted_at IS NOT NULL;
-- What a campaign found.
CREATE INDEX ss_businesses_campaign_idx ON ss_businesses (campaign_id) WHERE campaign_id IS NOT NULL;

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

-- A card's history, oldest or newest first.
CREATE INDEX ss_stage_events_business_idx ON ss_stage_events (business_id, at);
-- "Entered stage X between two times" (Home figures, weekly counts).
CREATE INDEX ss_stage_events_stage_idx ON ss_stage_events (to_stage, at);

-- Shared by every Phase 2 append-only table: refuses the change with the message it is given.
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

REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_stage_events FROM ss_app;
GRANT SELECT, INSERT ON TABLE ss_stage_events TO ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_businesses',      'Signal Story single community: prospects, leads and clients'),
    ('ss_prospect_scores', 'Signal Story single community: fit score per scoring version'),
    ('ss_stage_events',    'Signal Story single community: append-only pipeline stage history');
