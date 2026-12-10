-- Signal Story Phase 2, the Mac job queue: ss_agent_jobs (typed jobs the Mac app claims and runs)
-- and ss_job_steps (the append-only trail of what a job did).
--
-- job_type has NO database check. The closed JobType enum in buzz-core (ss::jobs) is the only
-- gate, so Phases 3 to 6 add job types in Rust and never need a migration. agent_slug does check
-- the seven agents of Phase 1 (the same list as ss_agents.slug). The job's inputs are typed ids
-- only, never free text (a JSON object, checked in Rust).
--
-- claimed_by_computer_id is a plain uuid: the ss_computers table is Phase 1's and is not on every
-- branch this file is built on. claim_token_hash is the sha256 of the per-job token the Mac app
-- holds (the server never stores the token). claim_generation is the fence Phase 3 uses.
-- business_id and campaign_id are real foreign keys (both tables are 1100 and 1101). This file also
-- adds the one foreign key 1100 could not: ss_campaign_runs.job_id.
--
-- APPEND-ONLY. ss_job_steps is history: row trigger for UPDATE and DELETE, statement trigger for
-- TRUNCATE, for every role (the message is "job steps are append-only"), and UPDATE, DELETE and
-- TRUNCATE revoked from ss_app. It is named in APPEND_ONLY_LATER in
-- crates/buzz-relay/src/ss/settings_postgres_tests.rs.
--
-- COST SHAPE (launch is 100,000 jobs; checked at 10 times that, 1,000,000):
--   claim            one probe of ss_agent_jobs_queued_idx (agent_slug, run_after) where queued, the
--                    first row by run_after, FOR UPDATE SKIP LOCKED: it reads a handful of index
--                    entries however many jobs are done, failed or cancelled.
--   lease sweep      jobs whose lease ran out: a range scan of ss_agent_jobs_lease_idx, which holds
--                    only the claimed and running jobs (a few at a time).
--   enqueue          one probe of the unique dedupe_key index, then the insert.
--   a business's or campaign's jobs   one partial index range each, newest first.
--   an agent's history   keyset on (agent_slug, created_at, id), stops at LIMIT.
--   ss_job_steps     a job has a handful of steps, read by primary key range (job_id, seq).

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

-- The same work is queued once: a rule that fires twice, or an approval clicked twice, leaves one job.
CREATE UNIQUE INDEX ss_agent_jobs_dedupe_key_idx ON ss_agent_jobs (dedupe_key);
-- The claim: the next queued job for an agent, by when it may run.
CREATE INDEX ss_agent_jobs_queued_idx ON ss_agent_jobs (agent_slug, run_after) WHERE status = 'queued';
-- The lease sweep: claimed and running jobs by when their lease ends.
CREATE INDEX ss_agent_jobs_lease_idx
    ON ss_agent_jobs (lease_expires_at) WHERE status IN ('claimed', 'running');
-- A business's and a campaign's jobs, newest first.
CREATE INDEX ss_agent_jobs_business_idx
    ON ss_agent_jobs (business_id, created_at DESC) WHERE business_id IS NOT NULL;
CREATE INDEX ss_agent_jobs_campaign_idx
    ON ss_agent_jobs (campaign_id, created_at DESC) WHERE campaign_id IS NOT NULL;
-- An agent's job history, newest first, keyset.
CREATE INDEX ss_agent_jobs_history_idx ON ss_agent_jobs (agent_slug, created_at DESC, id DESC);

ALTER TABLE ss_campaign_runs
    ADD CONSTRAINT ss_campaign_runs_job_fk FOREIGN KEY (job_id) REFERENCES ss_agent_jobs (id);
-- Which pages one job bought.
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

REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_job_steps FROM ss_app;
GRANT SELECT, INSERT ON TABLE ss_job_steps TO ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_agent_jobs', 'Signal Story single community: typed jobs the Mac app claims and runs'),
    ('ss_job_steps',  'Signal Story single community: append-only trail of what a job did');
