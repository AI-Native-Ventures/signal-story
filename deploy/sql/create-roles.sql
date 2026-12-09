-- Signal Story database roles. An administrator runs this ONCE per database server, before the
-- first deploy to that server. Nothing in the app runs it.
--
--   psql "$ADMIN_DATABASE_URL" \
--        -v owner_password="<typed in, never pasted in chat or committed>" \
--        -v app_password="<typed in, never pasted in chat or committed>" \
--        -v dbname="signalstory" \
--        -f deploy/sql/create-roles.sql
--
-- Two roles, two jobs:
--   ss_owner  owns the tables and runs migrations. Its URL is SS_MIGRATION_DATABASE_URL.
--   ss_app    what the relay connects as (DATABASE_URL). It reads and writes rows. It cannot
--             change the schema and cannot rewrite append-only tables (migration 1002 sets
--             that up).
--
-- Safe to run again: existing roles are left as they are (passwords are not reset).
-- This file holds no secrets: both passwords come from the psql variables above.

SELECT format('CREATE ROLE ss_owner LOGIN PASSWORD %L', :'owner_password')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_owner')
\gexec

SELECT format('CREATE ROLE ss_app LOGIN PASSWORD %L', :'app_password')
WHERE NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app')
\gexec

-- The owner may open the database, create tables in it and hand rows to ss_app.
SELECT format('GRANT ALL ON DATABASE %I TO ss_owner', :'dbname')
\gexec

SELECT format('ALTER DATABASE %I OWNER TO ss_owner', :'dbname')
\gexec

-- ss_app connects and uses what ss_owner creates; migration 1002 grants the table rights.
SELECT format('GRANT CONNECT ON DATABASE %I TO ss_app', :'dbname')
\gexec
