-- Signal Story Phase 6, budgets and schedules: how many jobs each agent may run in a Johannesburg
-- day, how many jobs one client may cost in a day, and the window each agent works in.
--
-- ss_agent_schedules   the seven windows, seeded here and changed only by this migration (the board
--                      has no editor). kind and the minute columns are what admit() reads; label is
--                      the text the AgentsControl board draws in its "Works" column. is_on is the
--                      On switch of the board.
-- ss_agent_usage_daily one row per (day, agent): jobs admitted, and the one-time marks for warn,
--                      cap and over-cap.
-- ss_agent_usage_client_daily
--                      one row per (day, business): jobs admitted for that client across all agents.
--
-- The daily cap itself stays on ss_agents.daily_job_cap (migration 1004). business_id carries no
-- foreign key: admit() runs once per claimed job and the row must cost one primary key upsert.
--
-- COST SHAPE (10x target: 5,000 clients, about 5,000 jobs a day):
--   admit()            one primary key read of ss_agents joined to ss_agent_schedules, one primary key
--                      probe each of three ss_settings keys, one upsert on ss_agent_usage_daily
--                      (7 rows a day), one upsert on ss_agent_usage_client_daily (one row per client
--                      a day, at most 5,000). Never a scan.
--   GET /api/ss/budgets  7 agents plus at most 31 x 7 = 217 usage rows (primary key range on day).
--   ss_agent_usage_client_daily grows by at most 5,000 rows a day; only today's rows are read.
--   Old rows may be deleted (ss_app keeps DELETE on that one table) by a later retention job.

CREATE TABLE ss_agent_schedules (
    agent        TEXT        PRIMARY KEY CHECK (agent IN
                     ('scout', 'messenger', 'designer', 'support', 'success', 'publisher', 'bookkeeper')),
    kind         TEXT        NOT NULL CHECK (kind IN
                     ('weekdays', 'every_day', 'day_and_night', 'on_trigger', 'weekly')),
    weekday      SMALLINT    CHECK (weekday BETWEEN 0 AND 6),
    from_minute  SMALLINT    CHECK (from_minute BETWEEN 0 AND 1439),
    to_minute    SMALLINT    CHECK (to_minute BETWEEN 1 AND 1440),
    label        TEXT        NOT NULL CHECK (char_length(label) BETWEEN 1 AND 100),
    is_on        BOOLEAN     NOT NULL DEFAULT true,
    CONSTRAINT ss_agent_schedules_shape CHECK (
        (kind IN ('weekdays', 'every_day') AND weekday IS NULL
            AND from_minute IS NOT NULL AND to_minute IS NOT NULL)
        OR (kind = 'weekly' AND weekday IS NOT NULL AND from_minute IS NOT NULL)
        OR (kind IN ('day_and_night', 'on_trigger') AND weekday IS NULL
            AND from_minute IS NULL AND to_minute IS NULL)
    )
);

INSERT INTO ss_agent_schedules (agent, kind, weekday, from_minute, to_minute, label) VALUES
    ('scout',      'weekdays',      NULL, 360,  480,  'Weekdays, 06:00 to 08:00'),
    ('messenger',  'every_day',     NULL, 480,  1080, 'Every day, 08:00 to 18:00'),
    ('designer',   'on_trigger',    NULL, NULL, NULL, 'When an owner says Build it'),
    ('support',    'day_and_night', NULL, NULL, NULL, 'Day and night'),
    ('success',    'day_and_night', NULL, NULL, NULL, 'Day and night'),
    ('publisher',  'weekly',        0,    1080, NULL, 'Sundays, 18:00'),
    ('bookkeeper', 'day_and_night', NULL, NULL, NULL, 'Day and night');

CREATE TABLE ss_agent_usage_daily (
    day          DATE        NOT NULL,
    agent        TEXT        NOT NULL CHECK (agent IN
                     ('scout', 'messenger', 'designer', 'support', 'success', 'publisher', 'bookkeeper')),
    jobs         INTEGER     NOT NULL DEFAULT 0 CHECK (jobs >= 0),
    warned_at    TIMESTAMPTZ,
    capped_at    TIMESTAMPTZ,
    over_cap_at  TIMESTAMPTZ,
    PRIMARY KEY (day, agent)
);

CREATE TABLE ss_agent_usage_client_daily (
    day          DATE        NOT NULL,
    business_id  UUID        NOT NULL,
    jobs         INTEGER     NOT NULL DEFAULT 0 CHECK (jobs >= 0),
    PRIMARY KEY (day, business_id)
);

-- A schedule row and a day's usage are history: changed, never deleted. (1002's default privileges
-- grant DELETE on every new table; take it back, as 1004 does.) The per-client rows keep DELETE so
-- a retention job can trim them.
REVOKE DELETE ON TABLE ss_agent_schedules, ss_agent_usage_daily FROM ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_agent_schedules',          'Signal Story single community: the seven agent work windows and On switches'),
    ('ss_agent_usage_daily',        'Signal Story single community: jobs each agent ran per Johannesburg day'),
    ('ss_agent_usage_client_daily', 'Signal Story single community: jobs run for each client per Johannesburg day');
