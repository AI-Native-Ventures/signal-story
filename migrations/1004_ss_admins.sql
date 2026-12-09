-- Signal Story admins, their devices and the seven agents.
--
-- ss_admins: one row per person who can sign in. `role` is one of the three roles (see
-- `buzz_core::ss::roles`); `status` is active or removed (a removed admin keeps their row so the
-- activity log still points at someone). Email is stored lower case (a CHECK refuses anything
-- else), so Ada@x and ada@x are one person and a plain equality lookup on a lower-cased input
-- uses the unique index. The brief called for citext; that extension is not created by
-- pgschema, so every schema bootstrap path (CI template, harness, smoke) would need a new step.
-- Callers lower-case the address before they look it up (`buzz_relay::ss::admins::normalize_email`).
--
-- ss_admin_devices: the device keys an admin signed in with. Task 9 fills it; Task 8 reads it
-- (the admins list shows the last time each admin was in, and every request resolves the
-- signing device to its admin and role).
--
-- ss_agents: the seven agents. The bootstrap command seeds them, owned by the first admin.
--
-- Cost shape:
--   * Per request role lookup: one primary key lookup on ss_admin_devices (pubkey) joined to one
--     primary key lookup on ss_admins (id): two index probes, no scan.
--   * The admins list: one grouped pass over ss_admin_devices using the (admin_id) index. A
--     handful of admins and a few devices each, so tens of rows.
--   * The last-Everything-admin lock reads the partial index ss_admins_active_everything: at most
--     a few rows.

CREATE TABLE ss_admins (
    id                UUID        PRIMARY KEY DEFAULT gen_random_uuid(),
    email             TEXT        NOT NULL UNIQUE CHECK (email = lower(email) AND char_length(email) <= 254),
    name              TEXT        NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 100),
    cell              TEXT,
    photo_media_id    UUID,
    role              TEXT        NOT NULL CHECK (role IN ('everything', 'run_the_day', 'see_money')),
    status            TEXT        NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'removed')),
    notify            JSONB       NOT NULL DEFAULT '{}'::jsonb,
    created_by        UUID        REFERENCES ss_admins(id),
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- The admins the last-Everything rule counts and locks.
CREATE INDEX ss_admins_active_everything
    ON ss_admins (id)
    WHERE role = 'everything' AND status = 'active';

CREATE TABLE IF NOT EXISTS ss_admin_devices (
    pubkey        TEXT        PRIMARY KEY CHECK (pubkey ~ '^[0-9a-f]{64}$'),
    admin_id      UUID        NOT NULL REFERENCES ss_admins(id),
    name          TEXT        NOT NULL,
    platform      TEXT        NOT NULL CHECK (platform IN ('macos', 'windows')),
    last_seen_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_city     TEXT,
    revoked_at    TIMESTAMPTZ,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX IF NOT EXISTS ss_admin_devices_admin_live
    ON ss_admin_devices (admin_id)
    WHERE revoked_at IS NULL;

CREATE TABLE ss_agents (
    slug              TEXT        PRIMARY KEY CHECK (slug IN
                          ('scout', 'messenger', 'designer', 'support', 'success', 'publisher', 'bookkeeper')),
    owner_admin_id    UUID        NOT NULL REFERENCES ss_admins(id),
    runs_on           TEXT        NOT NULL DEFAULT 'mac' CHECK (runs_on IN ('mac', 'cloud')),
    home_computer_id  UUID,
    runner            TEXT        NOT NULL DEFAULT 'claude_code' CHECK (runner IN ('claude_code', 'codex')),
    model             TEXT,
    daily_job_cap     INTEGER     NOT NULL CHECK (daily_job_cap >= 0),
    status            TEXT        NOT NULL DEFAULT 'not_started'
                          CHECK (status IN ('not_started', 'idle', 'working', 'off')),
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- "Removed" is the only way out for an admin, an admin device or an agent: the app login (ss_app)
-- cannot DELETE these rows, so the last-Everything-admin rule cannot be walked around with a
-- stray DELETE. (1002's default privileges grant DELETE on every new table; take it back here.)
REVOKE DELETE ON TABLE ss_admins, ss_admin_devices, ss_agents FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_admins',        'Signal Story is a single community; the people who run it'),
    ('ss_admin_devices', 'Signal Story is a single community; admin device keys'),
    ('ss_agents',        'Signal Story is a single community; the seven agents');
