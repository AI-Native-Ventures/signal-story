-- Cloud brain, Mac hands (28 Nov 2026).
--
-- A cloud agent may borrow the owner's Mac while it is on. Two things need a durable home:
--   * which Mac the owner lends (and whether its heartbeat is current), kept on the agent's
--     row and copied into the relay-signed placement head, and
--   * the tasks that are waiting for the Mac to come back, so the agent can finish them by
--     itself after it slept or restarted.
--
-- `mac_online` mirrors the published head, not the Redis heartbeat key: it flips only when the
-- Mac comes or goes, so the head is re-published on those two edges and never on every beat.
ALTER TABLE cloud_agents
    ADD COLUMN mac_hands_device_id TEXT
        CHECK (mac_hands_device_id IS NULL OR mac_hands_device_id ~ '^[A-Za-z0-9-]{1,64}$'),
    ADD COLUMN mac_hands_device_name TEXT
        CHECK (mac_hands_device_name IS NULL OR char_length(mac_hands_device_name) BETWEEN 1 AND 80),
    ADD COLUMN mac_online BOOLEAN NOT NULL DEFAULT false,
    ADD CONSTRAINT cloud_agents_mac_hands_pair
        CHECK ((mac_hands_device_id IS NULL) = (mac_hands_device_name IS NULL)),
    ADD CONSTRAINT cloud_agents_mac_online_needs_a_mac
        CHECK (NOT mac_online OR mac_hands_device_id IS NOT NULL);

-- A task that needs the Mac while the Mac is off. The harness writes the row with its home
-- token; the relay wakes the agent when the Mac's heartbeat returns while a row is `waiting`.
CREATE TABLE cloud_mac_waits (
    id UUID NOT NULL DEFAULT gen_random_uuid(),
    community_id UUID NOT NULL REFERENCES communities(id),
    agent_pubkey BYTEA NOT NULL CHECK (octet_length(agent_pubkey) = 32),
    channel_id UUID NOT NULL,
    root_event BYTEA NOT NULL CHECK (octet_length(root_event) = 32),
    notice_event BYTEA CHECK (notice_event IS NULL OR octet_length(notice_event) = 32),
    need TEXT NOT NULL CHECK (char_length(need) BETWEEN 1 AND 200),
    state TEXT NOT NULL DEFAULT 'waiting' CHECK (state IN ('waiting', 'resumed', 'done', 'cancelled')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (community_id, id)
);

-- One waiting row per task: a second `mac_offline` in the same task finds the first.
CREATE UNIQUE INDEX cloud_mac_waits_one_waiting_per_task
    ON cloud_mac_waits (community_id, agent_pubkey, root_event)
    WHERE state = 'waiting';
CREATE INDEX cloud_mac_waits_agent_open
    ON cloud_mac_waits (community_id, agent_pubkey)
    WHERE state IN ('waiting', 'resumed');

SELECT attach_community_write_fence('cloud_mac_waits');
