-- Signal Story Phase 3, laptop takeover (P3-T32): where the seven agents run, and the generation
-- that fences a computer that lost its place.
--
-- ss_agent_placements is HISTORY, one row per move. The agents move together (all seven or, for an
-- agent whose status is off, none), so a takeover or a give-back inserts one row per agent that
-- moved, each with that agent's next generation. An agent that has never moved has NO row: its
-- placement is its home computer (ss_agents.home_computer_id) at generation 1. So the first row
-- an agent gets is generation 2, which is what the CHECK below says. The current placement of an
-- agent is its row with the highest generation (primary key order), or the implied one.
--   reason      takeover (the placed computer went silent) or giveback (the home computer is back).
--   lease_until the first lease granted when the move was made (changed_at plus
--               computers.lease_beats times the heartbeat seconds). Each heartbeat reply hands the
--               computer a fresh lease; that is computed, not stored.
-- A claim or a result that carries a generation that is not the agent's current one, or comes from
-- a computer that is not the placed one, is refused with 409 (the fence).
--
-- ss_computer_presence: when a computer has been continuously online since. A heartbeat moves
-- seen_at; when the gap since the last one was longer than three beats (the "online" window of
-- migration 1006), online_since restarts. The give-back rule ("online for 2 minutes, or 10") and
-- the flap guard read it. One row per computer, written by the heartbeat route in the same
-- transaction as the heartbeat.
--
-- Neither table can be deleted from or truncated by ss_app. Placements are append-only for ss_app
-- (no UPDATE either): a placement is never edited, a newer generation supersedes it.
--
-- Cost shape (computers: tens, up to 2,000 at ten times; placements: 7 rows per move, a move is
-- rare, so tens of thousands of rows at ten times):
--   * the current placement of one agent: one primary key range probe (agent, generation DESC),
--     LIMIT 1. All seven agents: seven probes, driven by the 7 rows of ss_agents.
--   * the heartbeat reply: the same seven probes plus a primary key probe of ss_settings.
--   * presence: one primary key upsert per heartbeat (every 30 seconds per computer).
--   * the takeover tick (every 60 seconds): one statement that reads the settings (primary key
--     probes), the seven placements, the handful of relevant computers (primary key probes), their
--     presence and AI status (primary key probes), the claimed or running jobs of those computers
--     (ss_agent_jobs_lease_idx holds only claimed and running jobs) and one probe of
--     ss_alerts_one_open. A move is one insert of at most seven rows plus the activity line.

CREATE TABLE ss_agent_placements (
    agent        TEXT        NOT NULL REFERENCES ss_agents(slug),
    generation   BIGINT      NOT NULL CHECK (generation >= 2),
    computer_id  UUID        NOT NULL REFERENCES ss_computers(id),
    lease_until  TIMESTAMPTZ NOT NULL,
    reason       TEXT        NOT NULL CHECK (reason IN ('takeover', 'giveback')),
    changed_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (agent, generation)
);

CREATE TABLE ss_computer_presence (
    computer_id   UUID        PRIMARY KEY REFERENCES ss_computers(id),
    seen_at       TIMESTAMPTZ NOT NULL,
    online_since  TIMESTAMPTZ NOT NULL
);

REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_agent_placements FROM ss_app;
REVOKE DELETE, TRUNCATE ON TABLE ss_computer_presence FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_agent_placements',  'Signal Story is a single community; which computer runs the seven agents, with its generation'),
    ('ss_computer_presence', 'Signal Story is a single community; how long each computer has been online without a gap');
