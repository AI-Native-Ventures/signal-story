-- Signal Story activity log: the existing hash-chained `audit_log` gains who did it and to what,
-- becomes append-only for everyone (triggers), and gets the indexes its reads need. The thin
-- stub table from migration 1001 is dropped.
--
-- This migration is immutable once applied.
--
-- Columns. `id` is the keyset tie-break and the number `activity::record` returns. The activity
-- columns are NULL on every Colony entry and all set on an activity line (the CHECK below), and
-- they are part of the entry's hash (`buzz_audit::compute_hash`), so editing one is detected by
-- `buzz_audit::verify_chain`. The line's "details" are stored in the existing `detail` column,
-- which was already hashed. `actor_id` is text: an admin id for a person, the agent's slug for an
-- agent (agents are keyed by slug), NULL for the system.
--
-- Append-only. A row trigger refuses UPDATE and DELETE and a statement trigger refuses TRUNCATE,
-- for every role including the table owner; `ss_app` is also refused by privilege (migration 1002
-- already revoked UPDATE, DELETE and TRUNCATE, repeated below so this file stands alone). A
-- superuser can still disable a trigger; the hash chain is what detects an edit made that way.
-- The one exception is Colony's community deletion executor: its purge transaction may DELETE
-- the rows of a community that has left the 'active' state, when it presents that community's
-- exact fence generation (see the function below). Signal Story's own community is never
-- fenced, so for it nothing is removable. The purge runs as the table owner: `ss_app` has no
-- DELETE privilege, so it can never purge, whatever it sets. Cost of the exception: one primary
-- key lookup on `communities` per purged row, in a rare operator-run purge.
--
-- Indexes. Every read is "newest first, after a cursor, limited". The three indexes below match
-- the three ways admins filter (nothing, who, what), each ending in (created_at DESC, id DESC) so
-- a keyset page is an index range scan that stops after LIMIT rows. They are partial
-- (`actor_kind IS NOT NULL`): Colony's own per-event audit entries are not activity lines, can
-- be far more numerous, and must neither slow a page nor bloat the indexes. The read in
-- `ss::activity::page` repeats the predicate so the planner can use them. Cost shape: each
-- activity insert maintains three small btrees; a page reads LIMIT+1 index entries and as many
-- heap rows, whatever the table size (measured at 1,000,000 rows in the task report).
--
-- ADD COLUMN ... IDENTITY rewrites `audit_log` once. Signal Story's database holds only its own
-- few entries when this runs, so the rewrite is instant. Do not run this migration on a database
-- with a large Colony audit history without planning for the rewrite.

ALTER TABLE audit_log
    ADD COLUMN id             BIGINT GENERATED ALWAYS AS IDENTITY,
    ADD COLUMN actor_kind     TEXT,
    ADD COLUMN actor_id       TEXT,
    ADD COLUMN owner_admin_id UUID,
    ADD COLUMN target_kind    TEXT,
    ADD COLUMN target_id      TEXT;

ALTER TABLE audit_log
    ADD CONSTRAINT audit_log_activity_columns CHECK (
        (actor_kind IS NULL AND actor_id IS NULL AND owner_admin_id IS NULL
            AND target_kind IS NULL AND target_id IS NULL)
        OR (actor_kind IS NOT NULL AND target_kind IS NOT NULL AND target_id IS NOT NULL AND (
               (actor_kind = 'person' AND actor_id IS NOT NULL AND owner_admin_id IS NULL)
            OR (actor_kind = 'agent'  AND actor_id IS NOT NULL AND owner_admin_id IS NOT NULL)
            OR (actor_kind = 'system' AND actor_id IS NULL     AND owner_admin_id IS NULL)
        ))
    );

CREATE INDEX idx_audit_log_activity_time
    ON audit_log (created_at DESC, id DESC) WHERE actor_kind IS NOT NULL;
CREATE INDEX idx_audit_log_activity_actor
    ON audit_log (actor_id, created_at DESC, id DESC) WHERE actor_kind IS NOT NULL;
CREATE INDEX idx_audit_log_activity_action
    ON audit_log (action, created_at DESC, id DESC) WHERE actor_kind IS NOT NULL;

CREATE FUNCTION audit_log_refuse_change() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    executor_community TEXT := current_setting('buzz.deletion_executor_community', true);
    executor_generation TEXT := current_setting('buzz.deletion_fence_generation', true);
BEGIN
    -- The one path that removes rows: the community deletion executor, purging a community that
    -- is no longer active, in a transaction that presents that community's exact fence
    -- generation (the same proof `assert_community_write_allowed` accepts, plus a lifecycle
    -- that has left 'active'). Signal Story's own community is never fenced, so for it nothing
    -- passes. Never UPDATE, never TRUNCATE.
    IF TG_OP = 'DELETE'
       AND executor_community = OLD.community_id::TEXT
       AND executor_generation ~ '^[0-9]+$'
       AND EXISTS (
           SELECT 1 FROM communities c
            WHERE c.id = OLD.community_id
              AND c.deletion_state <> 'active'
              AND c.deletion_fence_generation = executor_generation::BIGINT
       ) THEN
        RETURN OLD;
    END IF;
    RAISE EXCEPTION 'activity log is append-only';
END;
$$;

CREATE TRIGGER audit_log_append_only_rows
    BEFORE UPDATE OR DELETE ON audit_log
    FOR EACH ROW EXECUTE FUNCTION audit_log_refuse_change();
CREATE TRIGGER audit_log_append_only_truncate
    BEFORE TRUNCATE ON audit_log
    FOR EACH STATEMENT EXECUTE FUNCTION audit_log_refuse_change();

REVOKE UPDATE, DELETE, TRUNCATE ON TABLE audit_log FROM ss_app;
GRANT SELECT, INSERT ON TABLE audit_log TO ss_app;

-- The stub is replaced by audit_log. Refuse to throw away lines it holds: nothing writes to it
-- before the sign-in middleware exists, so this should never fire; if it does, move the lines
-- by hand first.
DO $$
BEGIN
    IF EXISTS (SELECT 1 FROM ss_activity_stub) THEN
        RAISE EXCEPTION 'ss_activity_stub still holds activity lines: copy them into audit_log before dropping it';
    END IF;
END
$$;

DELETE FROM _operator_global_tables WHERE table_name = 'ss_activity_stub';
DROP TABLE ss_activity_stub;
