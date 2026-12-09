-- The relay runs as the restricted role `ss_app`; migrations run as the table owner (see
-- SS_MIGRATION_DATABASE_URL). `ss_app` can read and write rows but cannot change the schema,
-- and cannot rewrite the history of an append-only table.
--
-- In deployment an administrator creates the role first with deploy/sql/create-roles.sql (it
-- carries the login and password). On a development database this migration creates a
-- passwordless NOLOGIN role when the migrating role is allowed to; otherwise it stops with
-- instructions.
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
GRANT USAGE, SELECT, UPDATE ON ALL SEQUENCES IN SCHEMA public TO ss_app;

-- Append-only tables: history is never rewritten.
REVOKE UPDATE, DELETE, TRUNCATE ON ss_settings FROM ss_app;

-- Tables, sequences and partitions the owner creates later (later migrations, the monthly
-- partitions) are usable by ss_app without another grant.
ALTER DEFAULT PRIVILEGES IN SCHEMA public
    GRANT SELECT, INSERT, UPDATE, DELETE ON TABLES TO ss_app;
ALTER DEFAULT PRIVILEGES IN SCHEMA public
    GRANT USAGE, SELECT, UPDATE ON SEQUENCES TO ss_app;
