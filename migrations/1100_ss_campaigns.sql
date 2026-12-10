-- Signal Story Phase 2, discovery campaigns: what Scout was asked to find (ss_campaigns) and one
-- row per page of search results it paid for (ss_campaign_runs).
--
-- Every enum is text with a check. Money is whole cents (bigint). Times are timestamptz.
-- ss_campaign_runs.job_id points at ss_agent_jobs, which migration 1103 creates; 1103 adds that
-- foreign key. Admin ids (created_by, budget_approved_by) are plain uuids with no foreign key, the
-- same as ss_settings.changed_by: the activity log is the record of who did what, and a stand-in
-- id in a test must not need an ss_admins row.
--
-- COST SHAPE (launch is a handful of campaigns a week; checked at 10 times that):
--   ss_campaigns      tens of rows a month. Read by the Campaigns list (keyset on created_at, id)
--                     and by primary key. Never scanned for counts: found_count and spent_cents
--                     are kept on the row by the code that writes a run.
--   ss_campaign_runs  one row per paid page, at most target / 20 per campaign (about 25 for a 500
--                     target). Read by (campaign_id, page_no), the unique key, so "the next page
--                     to ask for" and "have we paid for this page" are one index probe.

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

-- The Campaigns list, newest first, keyset page.
CREATE INDEX ss_campaigns_recent_idx ON ss_campaigns (created_at DESC, id DESC);

-- "Start a similar campaign" lists the campaigns that came from this one.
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

-- Signal Story is one community, so its own records carry no community_id and are registered
-- here with the other deployment-wide tables (the migration lint reads this registry).
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_campaigns',     'Signal Story single community: discovery campaigns'),
    ('ss_campaign_runs', 'Signal Story single community: one row per paid page of search results');
