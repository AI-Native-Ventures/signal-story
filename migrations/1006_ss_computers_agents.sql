-- Signal Story computers, their AI status and alerts (Phase 1, Task 14).
--
-- ss_computers: one row per linked computer. A computer IS a signed-in admin device (the device
-- key that signed the request), so device_pubkey is unique and points at ss_admin_devices: one
-- device is at most one computer, and a signed-out device (revoked_at set) cannot heartbeat
-- because the sign-in layer refuses it before any computer route runs.
-- last_heartbeat_at starts at link time and moves on every heartbeat; "online" is derived at read
-- time (last_heartbeat_at > now() - 3 x computers.heartbeat_seconds), never stored.
--
-- ss_computer_ai_status: the AI runner check result a computer reports with its heartbeat (filled
-- by Task 18). One row per computer, replaced on each report.
--
-- ss_alerts (shared with Task 15's 1007, which also says IF NOT EXISTS): a raised alert, cleared when the cause goes away. At most ONE open alert per
-- (kind, target): the partial unique index below is what makes "the offline check ran twice, or
-- on two relay machines" raise one alert, not two. Task 14 raises `computer_offline` (target =
-- the computer id); Task 15 raises connection alerts into the same table.
--
-- ss_agents.home_computer_id (created in 1004 without a target) now points at ss_computers.
--
-- ss_app cannot DELETE computers or alerts: a computer is history (its name appears in the
-- activity log) and an alert is cleared, not removed. (1002's default privileges grant DELETE on
-- every new table; take it back here, as 1004 does.)
--
-- Cost shape (computers: a handful of rows, never more than tens; alerts: tens a year):
--   * heartbeat: one primary key UPDATE on ss_computers, at most one primary key upsert on
--     ss_computer_ai_status, one partial-index UPDATE on ss_alerts. Every 30 seconds per computer.
--   * the computers list: one statement. Computers (tens) left-joined to their AI status (primary
--     key) and to one grouped pass over the 7 ss_agents rows. No per-row query.
--   * the offline check, every minute: one pass over ss_computers (tens of rows) restricted to
--     computers that are some agent's home, one insert guarded by the partial unique index.

CREATE TABLE ss_computers (
    id                   UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    device_pubkey        TEXT        NOT NULL UNIQUE REFERENCES ss_admin_devices(pubkey),
    name                 TEXT        NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 100),
    platform             TEXT        NOT NULL CHECK (platform IN ('macos', 'windows')),
    app_version          TEXT        NOT NULL CHECK (char_length(app_version) BETWEEN 1 AND 64),
    builds_folder        TEXT        NOT NULL DEFAULT '' CHECK (char_length(builds_folder) <= 1024),
    builds_folder_bytes  BIGINT      NOT NULL DEFAULT 0 CHECK (builds_folder_bytes >= 0),
    last_heartbeat_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    linked_by            UUID        NOT NULL REFERENCES ss_admins(id),
    created_at           TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE ss_computer_ai_status (
    computer_id  UUID        PRIMARY KEY REFERENCES ss_computers(id),
    runner       TEXT        NOT NULL CHECK (runner IN ('claude_code', 'codex')),
    signed_in    BOOLEAN     NOT NULL,
    test_ok      BOOLEAN     NOT NULL,
    checked_at   TIMESTAMPTZ NOT NULL,
    detail       TEXT        NOT NULL CHECK (detail IN
                     ('ok', 'not_installed', 'not_signed_in', 'test_failed', 'timeout'))
);

-- Ruling R121: the one definition of ss_alerts. Migrations 1006 (P1-T14) and 1007 (P1-T15) carry this
-- block byte for byte (both may run first on a database), and schema/schema.sql carries it once.
CREATE TABLE IF NOT EXISTS ss_alerts (
    id          UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    kind        TEXT        NOT NULL CHECK (char_length(kind) BETWEEN 1 AND 64),
    target      TEXT        NOT NULL CHECK (char_length(target) BETWEEN 1 AND 200),
    detail      JSONB       NOT NULL DEFAULT '{}'::jsonb,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    cleared_at  TIMESTAMPTZ
);

CREATE UNIQUE INDEX IF NOT EXISTS ss_alerts_one_open
    ON ss_alerts (kind, target)
    WHERE cleared_at IS NULL;

REVOKE DELETE ON TABLE ss_alerts FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_alerts', 'Signal Story is a single community; raised and cleared alerts')
ON CONFLICT (table_name) DO NOTHING;

ALTER TABLE ss_agents
    ADD CONSTRAINT ss_agents_home_computer_fk
    FOREIGN KEY (home_computer_id) REFERENCES ss_computers(id);

REVOKE DELETE ON TABLE ss_computers FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_computers',          'Signal Story is a single community; the computers that run the agents'),
    ('ss_computer_ai_status', 'Signal Story is a single community; each computer''s AI runner check');
