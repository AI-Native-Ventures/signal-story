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
-- The one exception is Colony's community deletion executor, and only when it runs as the table
-- owner: its purge transaction may DELETE the rows of a community in the 'fenced' or 'tombstone'
-- state when it presents that community's exact fence generation (see the function below).
-- Signal Story's own community is never fenced, so for it nothing is removable. The app role
-- is refused twice for DELETE: by the missing privilege, and by the trigger, which also pins
-- its search_path and reads `public.communities` so a session cannot fake the community row.
-- Which role runs the executor: the buzz-deletion executor connects with DATABASE_URL, which in
-- a Signal Story deployment is the app role, so there it fails closed (permission denied) and
-- an operator purges by running the executor against the owner role's URL. Cost of the
-- exception: one primary key lookup on `communities` per purged row, in a rare operator purge.
--
-- Indexes. Every read is "newest first, after a cursor, limited". Four partial indexes match
-- the ways admins filter (nothing, who, what, who and what), each ending in
-- (created_at DESC, id DESC), so a keyset page is an index range scan that stops after LIMIT
-- rows. A fifth, for the system actor only (its actor_id is NULL, which the who-and-what index
-- cannot serve in order), is described at its definition below. They are partial
-- (`actor_kind IS NOT NULL`): Colony's own per-event audit entries are not activity lines, can
-- be far more numerous, and must neither slow a page nor bloat the indexes. The read in
-- `ss::activity::page` repeats the predicate so the planner can use them. A sixth, unique
-- index on (community_id, id) keeps the keyset tie-break unique. Cost shape: each activity
-- insert maintains the five partial indexes (the system one only for system lines) plus the
-- unique one; a page reads LIMIT+1 index entries and as many heap rows, whatever the table size
-- (measured at 1,000,000 rows in the task report).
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
-- Who and what together (the heaviest actor, the system, holds a large share of the lines).
CREATE INDEX idx_audit_log_activity_actor_action
    ON audit_log (actor_id, action, created_at DESC, id DESC) WHERE actor_kind IS NOT NULL;
-- The system has no actor_id (NULL), and "actor_id IS NULL" is not an equality the planner can
-- drop from the sort, so the index above cannot serve it in order. Without this, "the system
-- and an action it never does" walks every other actor's lines for that action.
CREATE INDEX idx_audit_log_activity_system_action
    ON audit_log (action, created_at DESC, id DESC) WHERE actor_kind = 'system';
-- Who and what are strongly correlated (the system only does connection.*, an agent does one
-- thing). Without this the planner believes "who and what together" matches a handful of rows
-- and picks a bitmap scan plus sort over one actor's whole history, or scans the wrong index
-- and filters; with it, it seeks the index above (measured in the task report).
CREATE STATISTICS audit_log_activity_actor_action_stats (dependencies, mcv)
    ON actor_kind, actor_id, action FROM audit_log;
ANALYZE audit_log;
-- `id` is the keyset tie-break, so it must be unique; the app role cannot repeat one
-- (OVERRIDING SYSTEM VALUE) without this refusing it. Leads with community_id like every
-- unique on a tenant table.
CREATE UNIQUE INDEX idx_audit_log_community_id ON audit_log (community_id, id);

CREATE FUNCTION audit_log_refuse_change() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public, pg_temp
AS $$
DECLARE
    executor_community TEXT := pg_catalog.current_setting('buzz.deletion_executor_community', true);
    executor_generation TEXT := pg_catalog.current_setting('buzz.deletion_fence_generation', true);
    table_owner NAME;
BEGIN
    -- The one path that removes rows: the community deletion executor purging a community.
    -- Every condition must hold:
    --   * it is a row DELETE (never UPDATE, never TRUNCATE);
    --   * the session is not the app role (session_user and current_user);
    --   * the session AND the current role are the table owner, the role the executor runs as;
    --   * the transaction presents the community's exact fence generation in the two settings
    --     the executor sets (any connection can set those, so they are only half of the proof);
    --   * the community is in a state the executor purges in: 'fenced' (the purge) or
    --     'tombstone' (a resumed purge), the same two states `verify_lease_and_fence` requires.
    -- `public.communities` is schema-qualified and the function pins its search_path with
    -- pg_temp LAST (a temporary table is otherwise looked up first), so a temporary table named
    -- communities cannot stand in for the real one. pgschema writes the body without the
    -- `public.` prefix, so the pinned path is what protects the schema.sql copy.
    IF TG_OP = 'DELETE'
       AND session_user <> 'ss_app'
       AND current_user <> 'ss_app'
       AND executor_community = OLD.community_id::TEXT
       AND executor_generation ~ '^[0-9]{1,18}$' THEN
        SELECT pg_catalog.pg_get_userbyid(c.relowner)
          INTO table_owner
          FROM pg_catalog.pg_class c
         WHERE c.oid = TG_RELID;
        IF session_user = table_owner
           AND current_user = table_owner
           AND EXISTS (
               SELECT 1 FROM public.communities c
                WHERE c.id = OLD.community_id
                  AND c.deletion_state IN ('fenced', 'tombstone')
                  AND c.deletion_fence_generation = executor_generation::BIGINT
           ) THEN
            RETURN OLD;
        END IF;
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
