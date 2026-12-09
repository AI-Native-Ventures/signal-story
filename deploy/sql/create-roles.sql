-- Signal Story database roles. An administrator runs this ONCE per database, before the first
-- deploy to it. Nothing in the app runs it. See deploy/sql/README.md for the whole procedure.
--
--   psql "$ADMIN_DATABASE_URL" -v dbname="signalstory" -f deploy/sql/create-roles.sql
--
-- Connect to the Signal Story database itself (the schema statements below act on the database
-- you are connected to). PostgreSQL 15 or newer.
--
-- Two roles, two jobs:
--   ss_owner  owns the tables and runs migrations. Its URL is SS_MIGRATION_DATABASE_URL.
--   ss_app    what the relay connects as (DATABASE_URL). It reads and writes rows. It cannot
--             change the schema and cannot rewrite append-only tables (migration 1002 sets
--             that up).
--
-- NO PASSWORDS HERE. The roles are created able to log in but with no password, so nobody can
-- connect as them until the administrator sets one by hand in an interactive psql session:
--
--   \password ss_owner
--   \password ss_app
--
-- `\password` prompts without echo and hashes the password on the client, so it never appears in
-- this file, in a process list, in shell history or in the server log. Do not set passwords with
-- `ALTER ROLE ... PASSWORD '...'` or pass them with `-v`.
--
-- Safe to run again, and it tightens roles that already exist: every run puts both roles back to
-- plain login roles (no superuser, no database or role creation, no replication, no row-level
-- security bypass) and stops if ss_app has been made a member of ss_owner. It never touches a
-- password.
--
-- Run it on an empty database or one whose tables already belong to ss_owner. ALTER DATABASE ...
-- OWNER below does not move tables that exist already; a database restored from another owner
-- must have its tables (and sequences) reassigned to ss_owner before migrating.

\set ON_ERROR_STOP on

-- Create the roles if they are missing. No password.
SELECT 'CREATE ROLE ss_owner LOGIN'
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_owner')
\gexec

SELECT 'CREATE ROLE ss_app LOGIN'
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app')
\gexec

-- Whatever the roles were before, they end up as plain login roles.
ALTER ROLE ss_owner LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;
ALTER ROLE ss_app   LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS;

-- The app role must not be able to become the owner, directly or through another role.
DO $$
BEGIN
    IF pg_has_role('ss_app', 'ss_owner', 'MEMBER') THEN
        RAISE EXCEPTION 'ss_app is a member of ss_owner: remove it (REVOKE ss_owner FROM ss_app, or the role that links them) and run this again';
    END IF;
END
$$;

-- The owner may open the database and create tables in it; it owns the database so that new
-- schemas and tables belong to it.
SELECT format('GRANT ALL ON DATABASE %I TO ss_owner', :'dbname')
\gexec

SELECT format('ALTER DATABASE %I OWNER TO ss_owner', :'dbname')
\gexec

-- ss_app connects and uses what ss_owner creates; migration 1002 grants the table rights.
SELECT format('GRANT CONNECT ON DATABASE %I TO ss_app', :'dbname')
\gexec

-- Nobody but the owner creates objects in the public schema. (PostgreSQL 15 already refuses this
-- to ordinary roles; the explicit revoke keeps it true on a database that was created on an older
-- server and upgraded, and on one where someone granted it back.)
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
REVOKE CREATE ON SCHEMA public FROM ss_app;
GRANT USAGE, CREATE ON SCHEMA public TO ss_owner;
