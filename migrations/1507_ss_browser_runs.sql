-- Signal Story Phase 6, the agent browser: one run for each time an agent works in the browser, and
-- the steps it takes.
--
-- ss_browser_runs
--   One row per run. A site has at most ONE open run (ended_at IS NULL): the partial unique index
--   below is what makes a second job on a busy site a 409 site_busy, however many Macs ask at once.
--   state: preparing (started), awaiting_approval, committing, then one of the ends done, stopped,
--   handed_over (a person has the tab) or suppressed (test mode: nothing was posted). A run is open
--   until ended_at is set.
--   paused_at, taken_over_at: an admin paused the run, or took the tab. Steps are refused while either
--   is set. result_url is the link to what was posted; it stays after the pictures are gone.
--   No column here may hold a secret (a password, key, code or cookie): the Mac keeps every sign-in.
--
-- ss_browser_steps
--   One row per step, numbered 1.. inside its run. site_id is copied from the run so the pace check
--   is ONE index range on (site_id, at). `at` is the SERVER's time when the step was accepted, never
--   the Mac's (the Mac cannot move its own pace); reported_at is the Mac's own time, kept for the
--   record. kind is the closed vocabulary below; only post, change, delete and buy are "actions" that
--   the pace rules (work hours, hourly limit, gap between posts) govern.
--   A step that handed the tab over keeps NO picture: the CHECK refuses a proof id or an expiry on a
--   handed-over step, so the database itself backs the API's 422 no_proof_on_handover.
--   proof_expires_at is stored when the step is written (browser.proof_days after it). The purge job
--   deletes the picture and sets proof_media_id to NULL; the step row and the run's result_url stay.
--
-- COST SHAPE (about 100 runs a day, 10 steps a run, 90 days kept: about 90,000 step rows and 9,000
-- runs; ten times that is 900,000 steps and 90,000 runs):
--   * pace check: ONE index range over ss_browser_steps_action_idx (site_id, at DESC), partial on the
--     action kinds, for the last hour of one site: at most a few dozen entries whatever the table holds.
--   * a step write: the run row (primary key, locked), the next number (primary key range, one
--     entry), the insert.
--   * history, one day: a range scan of ss_browser_runs_started_idx (started_at DESC, id DESC) over
--     one Johannesburg day (about 100 rows), keyset paged.
--   * one run: its row and its steps by primary key (about 10 rows).
--   * purge: ss_browser_steps_proof_idx (proof_expires_at) holds only steps that still have a picture;
--     batches of 500 by that index.
-- Neither table is ever deleted from by the app role.

CREATE TABLE ss_browser_runs (
    id             UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    agent_slug     TEXT        NOT NULL CHECK (agent_slug IN
                       ('scout', 'messenger', 'designer', 'support', 'success', 'publisher', 'bookkeeper')),
    job_id         UUID        REFERENCES ss_agent_jobs (id),
    site_id        TEXT        NOT NULL REFERENCES ss_browser_sites (id),
    business_id    UUID,
    summary        TEXT        NOT NULL CHECK (char_length(btrim(summary)) BETWEEN 1 AND 200),
    plan           JSONB       NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(plan) = 'object'),
    state          TEXT        NOT NULL DEFAULT 'preparing' CHECK (state IN
                       ('preparing', 'awaiting_approval', 'committing', 'done', 'stopped',
                        'handed_over', 'suppressed')),
    outcome        TEXT        CHECK (outcome IS NULL OR char_length(btrim(outcome)) BETWEEN 1 AND 100),
    approval_id    UUID,
    result_url     TEXT        CHECK (result_url IS NULL OR
                       (char_length(result_url) <= 2000 AND result_url ~ '^https://[^[:space:]]+$')),
    started_at     TIMESTAMPTZ NOT NULL,
    ended_at       TIMESTAMPTZ,
    took_seconds   INTEGER     CHECK (took_seconds IS NULL OR took_seconds >= 0),
    approved_by    UUID        REFERENCES ss_admins (id),
    paused_at      TIMESTAMPTZ,
    paused_by      UUID        REFERENCES ss_admins (id),
    taken_over_at  TIMESTAMPTZ,
    taken_over_by  UUID        REFERENCES ss_admins (id),
    CONSTRAINT ss_browser_runs_end_has_time CHECK (ended_at IS NULL OR ended_at >= started_at),
    -- A run that is over is in one of the end states, and one still open is not.
    CONSTRAINT ss_browser_runs_end_state CHECK (
        (ended_at IS NULL AND state IN ('preparing', 'awaiting_approval', 'committing', 'handed_over'))
        OR (ended_at IS NOT NULL AND state IN ('done', 'stopped', 'handed_over', 'suppressed'))
    )
);

-- One open run on a site. This index is the whole "one job per site at a time" rule.
CREATE UNIQUE INDEX ss_browser_runs_one_open_per_site
    ON ss_browser_runs (site_id)
    WHERE ended_at IS NULL;

-- History: a day is one range, newest first, keyset paged on (started_at, id).
CREATE INDEX ss_browser_runs_started_idx
    ON ss_browser_runs (started_at DESC, id DESC);

CREATE INDEX ss_browser_runs_job_idx
    ON ss_browser_runs (job_id)
    WHERE job_id IS NOT NULL;

CREATE TABLE ss_browser_steps (
    run_id            UUID        NOT NULL REFERENCES ss_browser_runs (id),
    seq               INTEGER     NOT NULL CHECK (seq >= 1),
    site_id           TEXT        NOT NULL REFERENCES ss_browser_sites (id),
    at                TIMESTAMPTZ NOT NULL,
    reported_at       TIMESTAMPTZ NOT NULL,
    label             TEXT        NOT NULL CHECK (char_length(btrim(label)) BETWEEN 1 AND 200),
    kind              TEXT        NOT NULL CHECK (kind IN
                          ('read', 'fill', 'post', 'change', 'delete', 'buy', 'hand_over', 'other')),
    handed_over       BOOLEAN     NOT NULL DEFAULT false,
    proof_media_id    UUID,
    proof_expires_at  TIMESTAMPTZ,
    PRIMARY KEY (run_id, seq),
    -- A step that handed the tab over keeps no picture, ever.
    CONSTRAINT ss_browser_steps_hand_over_keeps_no_picture CHECK (
        NOT handed_over OR (proof_media_id IS NULL AND proof_expires_at IS NULL)
    ),
    -- A picture comes with the time it expires.
    CONSTRAINT ss_browser_steps_proof_has_expiry CHECK (proof_media_id IS NULL OR proof_expires_at IS NOT NULL)
);

-- The pace check: the actions on one site in the last hour, and the last one.
CREATE INDEX ss_browser_steps_action_idx
    ON ss_browser_steps (site_id, at DESC)
    WHERE kind IN ('post', 'change', 'delete', 'buy');

-- The purge: steps that still hold a picture, oldest expiry first.
CREATE INDEX ss_browser_steps_proof_idx
    ON ss_browser_steps (proof_expires_at, run_id, seq)
    WHERE proof_media_id IS NOT NULL;

REVOKE DELETE, TRUNCATE ON TABLE ss_browser_runs, ss_browser_steps FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_browser_runs',  'Signal Story single community: one row for each time an agent works in the browser'),
    ('ss_browser_steps', 'Signal Story single community: the steps of a browser run')
ON CONFLICT (table_name) DO NOTHING;
