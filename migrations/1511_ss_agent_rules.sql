-- Signal Story Phase 6, agent rules: an agent's instructions, what it may do alone, and its limits.
--
-- ss_agent_instructions   one row per saved version of an agent's instruction list. Append only:
--                         a save writes version + 1, nothing is ever changed or removed, so the
--                         history on the screen is the table. `items` is a JSON array of plain
--                         text (500 characters each, 30 at most: the relay checks it). The text
--                         is only ever prompt text for the agent; the relay never parses or runs
--                         an item. Version 0 is "nothing saved yet" and has no row.
-- ss_agent_permissions    the level of one thing an agent may do: alone, ask first or never. The
--                         things come from a registry in the relay, so a typo cannot add one. A
--                         thing with no row is at the registry's start level.
-- ss_agent_limits         one number an agent works within (previews at once, spend in cents).
--                         The keys come from the same registry. A limit with no row is at the
--                         registry's start value.
--
-- The agent slug is the one of ss_agents. It is a CHECK on the seven slugs and not a foreign key,
-- like ss_agent_jobs, so a database without the seven rows (a test database) still holds rules.
--
-- changed_by has no foreign key: the admin ids of history rows are plain values, like
-- ss_settings.changed_by.
--
-- COST SHAPE (7 agents, under 40 rows each, versions grow by one a save so a few hundred rows in
-- a year): the screen reads the newest version by primary key (agent_slug, version DESC LIMIT 1),
-- the last 20 versions by the same index and the agent's levels and limits by their primary key
-- prefix: four index range scans of at most 40 rows. A save is one advisory lock, one read, one
-- insert, and one upsert for each level or limit that changed. Nothing scans a table.

CREATE TABLE ss_agent_instructions (
    agent_slug  TEXT        NOT NULL
                CHECK (agent_slug IN ('scout', 'messenger', 'designer', 'support',
                                      'success', 'publisher', 'bookkeeper')),
    version     INTEGER     NOT NULL CHECK (version >= 1),
    items       JSONB       NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(items) = 'array'),
    note        TEXT        NOT NULL DEFAULT '' CHECK (char_length(note) <= 200),
    changed_by  UUID,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (agent_slug, version)
);

CREATE TABLE ss_agent_permissions (
    agent_slug  TEXT        NOT NULL
                CHECK (agent_slug IN ('scout', 'messenger', 'designer', 'support',
                                      'success', 'publisher', 'bookkeeper')),
    action_key  TEXT        NOT NULL CHECK (action_key ~ '^[a-z][a-z0-9_]{0,63}$'),
    level       TEXT        NOT NULL CHECK (level IN ('alone', 'ask_first', 'never')),
    PRIMARY KEY (agent_slug, action_key)
);

CREATE TABLE ss_agent_limits (
    agent_slug  TEXT        NOT NULL
                CHECK (agent_slug IN ('scout', 'messenger', 'designer', 'support',
                                      'success', 'publisher', 'bookkeeper')),
    key         TEXT        NOT NULL CHECK (key ~ '^[a-z][a-z0-9_]{0,63}$'),
    value       JSONB       NOT NULL,
    PRIMARY KEY (agent_slug, key)
);

-- History is never rewritten. The levels and limits are the current state: the app role changes
-- them but cannot delete them.
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_agent_instructions FROM ss_app;
REVOKE DELETE, TRUNCATE ON TABLE ss_agent_permissions, ss_agent_limits FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_agent_instructions', 'Signal Story single community: append-only versions of an agent''s instructions'),
    ('ss_agent_permissions',  'Signal Story single community: what each agent may do alone, ask first or never'),
    ('ss_agent_limits',       'Signal Story single community: the numbers each agent works within');
