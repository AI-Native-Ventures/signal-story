-- The relay runs as the restricted role `ss_app`; migrations run as the table owner (see
-- SS_MIGRATION_DATABASE_URL). `ss_app` can read and write rows but cannot change the schema,
-- and cannot rewrite the history of an append-only table.
--
-- In deployment an administrator creates the role first with deploy/sql/create-roles.sql (it
-- creates the login without a password; the administrator sets passwords with psql's \password).
-- On a development database this migration creates a passwordless NOLOGIN role when the
-- migrating role is allowed to; otherwise it stops with instructions.
--
-- Run this on a database where `ss_owner` owns the tables. ALTER DATABASE ... OWNER does not
-- move tables that already exist, so a database that already holds tables owned by someone else
-- (for example a restored Colony database) must have its owner changed first.
--
-- APPEND-ONLY TABLES. The blanket grant below gives ss_app UPDATE and DELETE on every table, and
-- the default privileges at the bottom hand the same to every table created later. So every
-- table that is a record of history must have those rights revoked. The list below is the set
-- that exists at this point in time (this migration is immutable once it has run). A table added
-- later is made append-only by the migration that creates it (its own REVOKE for ss_app), and
-- its name is added to the guard test's own list in
-- crates/buzz-relay/src/ss/settings_postgres_tests.rs (`APPEND_ONLY_LATER`), which also keeps the
-- names of tables that were dropped (`RETIRED`). The Postgres guard test
-- (`cluster_global_every_audit_or_activity_table_is_in_the_append_only_list`) fails when a table
-- whose name contains "audit" or "activity" is in neither list. A partitioned table is covered
-- together with every partition it has today; partitions created later are not (they pick up the
-- default privileges), so a partitioned append-only table must revoke on each new partition.
--
-- Cost shape: catalog statements only, no table scans. Run once.

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN
        BEGIN
            CREATE ROLE ss_app NOLOGIN;
        EXCEPTION
            WHEN duplicate_object THEN NULL;
            WHEN insufficient_privilege THEN
                RAISE EXCEPTION 'role ss_app does not exist and this role cannot create it: run deploy/sql/create-roles.sql as an administrator first';
        END;
    END IF;
END
$$;

GRANT USAGE ON SCHEMA public TO ss_app;

-- Rows only: no TRUNCATE, no DDL, no ownership.
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO ss_app;

-- Sequences: nextval (USAGE) and currval/last_value (SELECT). No UPDATE, so no setval: ss_app
-- cannot move an identity sequence.
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO ss_app;
REVOKE UPDATE ON ALL SEQUENCES IN SCHEMA public FROM ss_app;

-- Append-only tables: history is never rewritten. ss_app keeps SELECT and INSERT.
DO $$
DECLARE
    append_only CONSTANT text[] := ARRAY[
        -- begin append-only list
        'ss_settings',
        'ss_activity_stub',
        'audit_log',
        'relay_operator_audit',
        'relay_operator_read_audit',
        'relay_operator_email_login_audit'
        -- end append-only list
    ];
    named text;
    target regclass;
BEGIN
    FOREACH named IN ARRAY append_only LOOP
        -- A name that does not exist stops the migration (the cast raises), so a typo or a
        -- renamed table cannot leave a table open. pg_partition_tree returns nothing for an
        -- ordinary table, so the table itself is named explicitly next to its partitions.
        FOR target IN
            SELECT named::regclass
            UNION
            SELECT relid FROM pg_partition_tree(named::regclass)
        LOOP
            EXECUTE format('REVOKE UPDATE, DELETE, TRUNCATE ON TABLE %s FROM ss_app', target);
        END LOOP;
    END LOOP;
END
$$;

-- The migration ledger: ss_app has no use for it and must not be able to read or edit it.
-- Only the owner role runs migrations.
REVOKE ALL ON TABLE _sqlx_migrations FROM ss_app;

-- Tables, sequences and partitions the owner creates later (later migrations, the monthly
-- partitions) are usable by ss_app without another grant. A new append-only table must be added
-- to the list above, because this default gives it UPDATE and DELETE.
ALTER DEFAULT PRIVILEGES IN SCHEMA public
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO ss_app;
ALTER DEFAULT PRIVILEGES IN SCHEMA public
    GRANT USAGE, SELECT ON SEQUENCES TO ss_app;
