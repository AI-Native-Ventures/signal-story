-- Signal Story Phase 6, agent problems: an agent that has stopped because something it needs is not
-- working, and why. One open row per (agent, reason, source); a row is cleared when the cause is
-- gone and kept as history.
--
-- ss_agent_problems
--   agent_slug     the agent that has stopped.
--   reason         'connection' (an outside account needs attention: an open `ss_alerts` row of kind
--                  connection_needs_attention) or 'browser_site' (a site the agent uses in the
--                  browser is signed out or needs attention, `ss_browser_sites.sign_in`).
--   source         the connection kind or the site id the problem comes from.
--   since          when the problem was first seen (the screen shows "Today, 10:12").
--   cleared_at     when the cause was gone. NULL while the agent is stopped.
--   snoozed_until  hides the notice (not the stop) until then. NULL when not snoozed.
--   waiting_count  how many queued jobs of the agent wait because of it, refreshed on every sync.
--
-- COST SHAPE (the problem list stays under 20 open rows: 15 connections and 6 sites, each mapped to
-- one to four of 7 agents; history is one row per episode, a few a month, 5,000 at ten times):
--   * sync: one statement over the open connection alerts (at most 15) joined to a 15-row map, plus
--     the browser sites (tens of rows) unnested by used_by, anti-joined with the open problems
--     (<= 20 rows, partial index). One grouped count of queued jobs for the agents that have a problem.
--     Constant work whatever the history.
--   * list: a probe of the partial open index. Under 20 rows.
--   * snooze: one primary key update.
-- No row is ever deleted by the app role.

CREATE TABLE ss_agent_problems (
    id             UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    agent_slug     TEXT        NOT NULL CHECK (agent_slug IN
                       ('scout', 'messenger', 'designer', 'support', 'success', 'publisher', 'bookkeeper')),
    reason         TEXT        NOT NULL CHECK (reason IN ('connection', 'browser_site')),
    source         TEXT        NOT NULL CHECK (char_length(source) BETWEEN 1 AND 100),
    since          TIMESTAMPTZ NOT NULL,
    cleared_at     TIMESTAMPTZ,
    snoozed_until  TIMESTAMPTZ,
    waiting_count  INTEGER     NOT NULL DEFAULT 0 CHECK (waiting_count >= 0),
    CONSTRAINT ss_agent_problems_clear_after_since CHECK (cleared_at IS NULL OR cleared_at >= since)
);

-- One open problem for each cause an agent has.
CREATE UNIQUE INDEX ss_agent_problems_one_open
    ON ss_agent_problems (agent_slug, reason, source)
    WHERE cleared_at IS NULL;

REVOKE DELETE, TRUNCATE ON TABLE ss_agent_problems FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_agent_problems', 'Signal Story single community: an agent that stopped and why')
ON CONFLICT (table_name) DO NOTHING;
