-- "Use this Mac" was removed (29 Nov 2026).
--
-- A cloud agent borrowing the owner's Mac (shell and files) left room for prompt
-- injection, so the feature is gone: an agent works in one home at a time. Drop what
-- migration 0073 added for it: the lent Mac and its online mirror on the agent row, and
-- the table of tasks that waited for the Mac. The write fence on `cloud_mac_waits` goes
-- with the table.
DROP TABLE cloud_mac_waits;

ALTER TABLE cloud_agents
    DROP CONSTRAINT IF EXISTS cloud_agents_mac_online_needs_a_mac,
    DROP CONSTRAINT IF EXISTS cloud_agents_mac_hands_pair,
    DROP COLUMN mac_online,
    DROP COLUMN mac_hands_device_id,
    DROP COLUMN mac_hands_device_name;
