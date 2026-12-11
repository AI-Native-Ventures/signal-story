-- Signal Story Phase 6, the stand-in: what is handed to a named admin when the owner has not
-- touched an approval, and the record that makes each deadline rule run once.
--
-- ss_approval_stand_in: one row per approval handed to the stand-in. The approval id belongs to
--   the phase that owns the ask (Phase 6 keeps no approval record of its own), so it is a plain
--   uuid. A hand-over is an assignment, not a lock: the owner can still decide it. auto_resolved_at
--   is set when a stand-in rule decided the approval on its own. closed_at is set when the approval
--   is no longer open (a rule or a person decided it): a tick asks the owning phase which handed-over
--   approvals are still open and closes the rest, so the open count on the People screen falls.
-- ss_stand_in_runs: one row per rule per due day (the daily list at its deadline, the weekly posts
--   on their deadline day). The unique key (kind, due_on) is the idempotence key: two relays, two
--   ticks or a retry cannot both act, because only one insert can win. The outcome says what the rule
--   did or why it held (the owner reads it on the People screen). A held run is final for that day.
--   person_approved is written when a person approved the list or the posts before the rule acted, so
--   the rest of that day costs no more reads.
--
-- COST SHAPE. A tick runs every 60 seconds: one grouped read of open approvals older than the
-- hand-off age (under 500 rows, supplied by the owning phase), one insert for the ones not yet
-- handed over (set based, ON CONFLICT DO NOTHING on the primary key), and two keyed lookups of
-- ss_stand_in_runs by (kind, due_on). ss_stand_in_runs gets at most two rows a day (730 a year,
-- 7,300 at ten times); ss_approval_stand_in at most a few hundred a year.

CREATE TABLE ss_approval_stand_in (
    approval_id        UUID        PRIMARY KEY,
    stand_in_admin_id  UUID        NOT NULL REFERENCES ss_admins (id),
    handed_at          TIMESTAMPTZ NOT NULL,
    auto_resolved_at   TIMESTAMPTZ,
    closed_at          TIMESTAMPTZ
);

CREATE INDEX ss_approval_stand_in_open_idx
    ON ss_approval_stand_in (handed_at DESC) WHERE closed_at IS NULL;

CREATE TABLE ss_stand_in_runs (
    id        BIGINT      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    kind      TEXT        NOT NULL CHECK (kind IN ('daily_list', 'posts')),
    due_on    DATE        NOT NULL,
    outcome   TEXT        NOT NULL CHECK (outcome IN ('auto_approved', 'held_changed', 'held_setting',
                                                      'held_no_stand_in', 'person_approved')),
    at        TIMESTAMPTZ NOT NULL,
    UNIQUE (kind, due_on)
);

REVOKE DELETE, TRUNCATE ON TABLE ss_approval_stand_in FROM ss_app;
REVOKE UPDATE, DELETE, TRUNCATE ON TABLE ss_stand_in_runs FROM ss_app;
GRANT SELECT, INSERT ON TABLE ss_stand_in_runs TO ss_app;

INSERT INTO _operator_global_tables (table_name, reason) VALUES
    ('ss_approval_stand_in', 'Signal Story single community: approvals handed to the named stand-in'),
    ('ss_stand_in_runs',     'Signal Story single community: one row each time a stand-in rule acted or held');
