-- Signal Story Phase 2, the Mac job queue: two more indexes on ss_agent_jobs (P2-T24 fix round 1).
--
-- The daily cap counts the jobs an agent STARTED inside the current Johannesburg day, whenever they
-- were created: counting by creation let a backlog older than the lookback run uncapped (a Mac
-- away for a weekend, an agent with more work queued than its cap). The count is a range scan of
-- ss_agent_jobs_started_idx over today only, newest first, stopped at the cap, so it reads at most
-- `daily_job_cap` index entries however many jobs the table holds. Never-started jobs are not in
-- the index.
--
-- The jobs list filtered by a status that almost nothing has (failed, cancelled, or the few
-- queued, claimed and running jobs) walked the agent's whole history looking for it: 587 ms at
-- 1,000,000 jobs. ss_agent_jobs_open_idx holds every job that is not done (done is nearly all of
-- them), in the history order, so that list is a bounded range over the unfinished and failed
-- work only. The list query for those statuses names `status <> 'done'` so the planner uses it.
CREATE INDEX ss_agent_jobs_started_idx
    ON ss_agent_jobs (agent_slug, started_at DESC) WHERE started_at IS NOT NULL;
CREATE INDEX ss_agent_jobs_open_idx
    ON ss_agent_jobs (agent_slug, created_at DESC, id DESC) WHERE status <> 'done';
