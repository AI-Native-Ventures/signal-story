-- Signal Story Phase 6, test mode: what an agent WOULD have done while test mode was on, and the stamp
-- a job carries from the moment it was claimed.
--
-- ss_test_effects
--   One row each time the effect guard suppressed one of the 12 kinds of effect (a message that was
--   not sent, a charge that was not made, a site that was not put live). `summary` is a short plain
--   sentence; `details` is typed data (ids, amounts in cents), never a secret and never the text of a
--   message. The same transaction also writes the activity line `test.suppressed`, so the activity
--   log filter shows what would have happened. Append only: ss_app has no UPDATE, DELETE or TRUNCATE.
--
-- ss_agent_jobs.test_mode_at_claim
--   Set when the job is claimed: true when test mode was on for the job's agent at that moment. An
--   effect of that job is suppressed when this stamp is true OR the live switch is on, so switching
--   test mode off in the middle of a job never lets half-test work go live.
--
-- COST SHAPE. Effect rows are written only while test mode is on, about as many as the effects of a
-- test day: a few hundred a day, 30,000 a year, 300,000 at ten times. They are read on a screen of
-- the activity log by time (ss_test_effects_at_idx, keyset on (at, id)) and by job
-- (ss_test_effects_job_idx). The guard itself reads two settings (primary key probes) and, for a
-- suppressed effect, inserts one row. Adding the column to ss_agent_jobs rewrites nothing (a constant
-- default).

CREATE TABLE ss_test_effects (
    id          BIGINT      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    at          TIMESTAMPTZ NOT NULL,
    agent_slug  TEXT        NOT NULL CHECK (agent_slug IN
                    ('scout', 'messenger', 'designer', 'support', 'success', 'publisher', 'bookkeeper')),
    job_id      UUID        REFERENCES ss_agent_jobs (id),
    kind        TEXT        NOT NULL CHECK (kind IN
                    ('whatsapp_offer', 'whatsapp_notice', 'email_send', 'preview_link_send',
                     'payfast_charge', 'payfast_refund', 'website_live', 'domain_buy',
                     'post_schedule', 'review_reply_post', 'payout_run', 'github_or_cloudflare_write')),
    summary     TEXT        NOT NULL CHECK (char_length(btrim(summary)) BETWEEN 1 AND 200),
    details     JSONB       NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(details) = 'object')
);

CREATE INDEX ss_test_effects_at_idx ON ss_test_effects (at DESC, id DESC);
CREATE INDEX ss_test_effects_job_idx ON ss_test_effects (job_id, id) WHERE job_id IS NOT NULL;

REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_test_effects FROM ss_app;

ALTER TABLE ss_agent_jobs ADD COLUMN test_mode_at_claim BOOLEAN NOT NULL DEFAULT false;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_test_effects', 'Signal Story single community: what test mode suppressed')
ON CONFLICT (table_name) DO NOTHING;
