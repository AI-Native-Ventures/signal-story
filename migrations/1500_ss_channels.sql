-- Signal Story Phase 6, channels: the registry of channels (ss_channels), which agents are in each
-- one (ss_channel_agents), when agents post there (ss_channel_post_rules) and how much each admin
-- wants to hear about a channel (ss_channel_admin_prefs).
--
-- Threads (Phase 2) point at a channel by its slug as plain text, so nothing here has a foreign
-- key into Phase 2, and no agent column has one into ss_agents: the seven agents exist from the
-- first-admin bootstrap, which runs after the migrations. The relay checks agent slugs against
-- the fixed list of seven before it writes.
--
-- The seven channels below are the default channels. They can be edited but never archived.
-- A channel is archived, never deleted (its slug is what old threads point at), so ss_app
-- cannot DELETE or TRUNCATE ss_channels. Membership rows are replaced when a channel's agents
-- change, so ss_channel_agents keeps DELETE.
--
-- COST SHAPE (7 channels at launch, 30 at most; 10x is 300 rows and still trivial):
--   GET /api/ss/channels   one statement: ss_channels (seq scan of tens of rows) left-joined to
--                          one grouped pass over ss_channel_agents (7 x 30 = 210 rows at most),
--                          the post rules (primary key) and this admin's prefs (primary key).
--   create / patch         one lock, a handful of primary key writes and one activity line.
--   agent_may_post         one primary key probe on ss_channel_agents joined to ss_channels.

CREATE TABLE ss_channels (
    slug         TEXT        PRIMARY KEY
                 CONSTRAINT ss_channels_slug_length CHECK (char_length(slug) BETWEEN 1 AND 64)
                 CONSTRAINT ss_channels_slug_shape CHECK (slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$'),
    name         TEXT        NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 60),
    purpose      TEXT        NOT NULL DEFAULT '' CHECK (char_length(purpose) <= 280),
    is_default   BOOLEAN     NOT NULL DEFAULT false,
    position     INTEGER     NOT NULL CHECK (position >= 1),
    created_by   UUID        REFERENCES ss_admins (id),
    archived_at  TIMESTAMPTZ,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Board order, and no two channels in the same place.
CREATE UNIQUE INDEX ss_channels_position_idx ON ss_channels (position);
-- A name is taken whatever its case (the slug is already unique as the primary key).
CREATE UNIQUE INDEX ss_channels_name_idx ON ss_channels (lower(btrim(name)));

CREATE TABLE ss_channel_agents (
    channel_slug  TEXT        NOT NULL REFERENCES ss_channels (slug),
    agent_slug    TEXT        NOT NULL CHECK (char_length(agent_slug) BETWEEN 1 AND 32),
    PRIMARY KEY (channel_slug, agent_slug)
);

-- "May this agent post in that channel?" starts from the agent.
CREATE INDEX ss_channel_agents_agent_idx ON ss_channel_agents (agent_slug, channel_slug);

CREATE TABLE ss_channel_post_rules (
    channel_slug     TEXT    PRIMARY KEY REFERENCES ss_channels (slug),
    on_start         BOOLEAN NOT NULL DEFAULT true,
    on_needs_person  BOOLEAN NOT NULL DEFAULT true,
    on_finished      BOOLEAN NOT NULL DEFAULT true
);

CREATE TABLE ss_channel_admin_prefs (
    channel_slug  TEXT        NOT NULL REFERENCES ss_channels (slug),
    admin_id      UUID        NOT NULL REFERENCES ss_admins (id),
    notify        TEXT        NOT NULL CHECK (notify IN ('named', 'every_thread', 'never')),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (channel_slug, admin_id)
);

REVOKE DELETE, TRUNCATE ON TABLE ss_channels FROM ss_app;
REVOKE TRUNCATE ON TABLE ss_channel_agents FROM ss_app;
REVOKE DELETE, TRUNCATE ON TABLE ss_channel_post_rules, ss_channel_admin_prefs FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_channels',            'Signal Story single community: the registry of channels'),
    ('ss_channel_agents',      'Signal Story single community: which agents are in which channel'),
    ('ss_channel_post_rules',  'Signal Story single community: when agents post in a channel'),
    ('ss_channel_admin_prefs', 'Signal Story single community: how much each admin hears about a channel');

-- The seven default channels, in board order. Nothing but these seven is seeded.
INSERT INTO ss_channels (slug, name, purpose, is_default, position) VALUES
    ('today',         'today',         'What needs doing today.',               true, 1),
    ('outreach',      'outreach',      'Finding and writing to new businesses.', true, 2),
    ('previews',      'previews',      'Previews being built and checked.',      true, 3),
    ('going-live',    'going-live',    'Sites going live.',                      true, 4),
    ('posts',         'posts',         'Posts for clients.',                     true, 5),
    ('money',         'money',         'Payments, refunds and the books.',       true, 6),
    ('entrepreneurs', 'entrepreneurs', 'Entrepreneurs and their clients.',       true, 7);

INSERT INTO ss_channel_post_rules (channel_slug)
SELECT slug FROM ss_channels;

INSERT INTO ss_channel_agents (channel_slug, agent_slug) VALUES
    ('today',         'designer'),
    ('today',         'publisher'),
    ('today',         'success'),
    ('today',         'bookkeeper'),
    ('today',         'scout'),
    ('today',         'messenger'),
    ('today',         'support'),
    ('outreach',      'scout'),
    ('outreach',      'messenger'),
    ('previews',      'designer'),
    ('previews',      'scout'),
    ('previews',      'support'),
    ('going-live',    'designer'),
    ('going-live',    'success'),
    ('posts',         'publisher'),
    ('posts',         'success'),
    ('money',         'bookkeeper'),
    ('money',         'support'),
    ('entrepreneurs', 'support'),
    ('entrepreneurs', 'success');
