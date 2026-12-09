-- Signal Story typed settings: append-only, one row per (key, version). The newest version is
-- the value in force. Version 1 of every Phase 1 key is its default; the values and ranges are
-- checked against `buzz_core::ss::settings` by a test.
--
-- Cost shape: reads are one primary key lookup (key, version DESC) returning one row; a change
-- is one insert. The table gains one row per change of a handful of keys.

CREATE TABLE ss_settings (
    key         TEXT        NOT NULL,
    version     INTEGER     NOT NULL CHECK (version >= 1),
    value       JSONB       NOT NULL,
    changed_by  UUID,
    changed_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (key, version)
);

INSERT INTO ss_settings (key, version, value) VALUES
    ('computers.takeover_minutes',            1, '10'::jsonb),
    ('computers.offline_alert_minutes',       1, '15'::jsonb),
    ('computers.heartbeat_seconds',           1, '30'::jsonb),
    ('connections.check_interval_minutes',    1, '15'::jsonb),
    ('connections.failures_before_attention', 1, '2'::jsonb);

-- THIN STUB until Task 7: the activity line a change leaves. Task 7 alters `audit_log`
-- (actor kind and id, owner, target, details; append-only), moves `activity::record` onto it
-- and drops this table. When Task 7 drops it, in the same change move `ss_activity_stub` from the
-- append-only list into `RETIRED` in crates/buzz-relay/src/ss/settings_postgres_tests.rs (the
-- refusal and guard tests treat a listed table that no longer exists as a failure unless it is
-- retired there) and drop the `activity` writes in `ss::activity::record` and the TestDb helpers
-- that read this table (`last_activity`, `activity_count`).
CREATE TABLE ss_activity_stub (
    id            BIGINT      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    community_id  UUID        NOT NULL REFERENCES communities(id),
    action        TEXT        NOT NULL,
    actor_kind    TEXT        NOT NULL CHECK (actor_kind IN ('person', 'agent', 'system')),
    actor_id      UUID,
    details       JSONB       NOT NULL DEFAULT '{}'::jsonb,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Signal Story is one community, so its own records carry no community_id and are registered
-- here with the other deployment-wide tables (the migration lint reads this registry).
INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_settings',      'Signal Story is a single community; versioned admin settings'),
    ('ss_activity_stub', 'Signal Story activity lines until Task 7 moves them onto audit_log');
