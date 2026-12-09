# Signal Story database roles

The relay does not connect as the table owner. Two roles split the work:

| Role | Used for | Connection setting |
|---|---|---|
| `ss_owner` | owns the tables, runs migrations and creates partitions | `SS_MIGRATION_DATABASE_URL` |
| `ss_app` | what the running relay uses: reads and writes rows, cannot change the schema or rewrite append-only tables | `DATABASE_URL` |

## First setup (once per database, by an administrator)

1. Connect to the Signal Story database as an administrator and run the script. It holds no
   passwords and takes none on the command line.

   ```
   psql "$ADMIN_DATABASE_URL" -v dbname="signalstory" -f deploy/sql/create-roles.sql
   ```

2. In an interactive `psql` session on the same server, set both passwords with `\password`. It
   asks for the password without echoing it and hashes it on your machine, so the password is
   never in a file, a process list, shell history or the server log.

   ```
   \password ss_owner
   \password ss_app
   ```

   Do not use `ALTER ROLE ... PASSWORD '...'`, `CREATE ROLE ... PASSWORD`, or a `-v password=...`
   argument: all of those put the password in plain text where others can read it.

3. Put the two passwords in the deployment's secret store (not in the repository) and build the two
   URLs from them: `SS_MIGRATION_DATABASE_URL` for `ss_owner` and `DATABASE_URL` for `ss_app`.
   Also set `SS_ENV` to `canary` or `prod`; the relay refuses to start with an owner URL and no
   `SS_ENV`.

4. Deploy. On canary the migrations are Fly's release command in `deploy/fly/signal-story-relay-canary.toml`
   (`buzz-admin migrate` with `DATABASE_URL` set to the `ss_owner` URL for that one process; migration 1002
   gives `ss_app` its rights). The running relay serves as `ss_app`, leaves `BUZZ_AUTO_MIGRATE` unset, and
   uses `ss_owner` only to create future partitions at startup. On a developer machine you can instead set
   `BUZZ_AUTO_MIGRATE=true` with `SS_MIGRATION_DATABASE_URL`, and the relay migrates as `ss_owner` itself.

## Running it again

The script is safe to run again. Each run puts both roles back to plain login roles (no
superuser, no database or role creation, no replication, no row-level security bypass), stops if
`ss_app` has become a member of `ss_owner`, and never touches a password.

## Requirements

- PostgreSQL 15 or newer.
- The tables must belong to `ss_owner`. `ALTER DATABASE ... OWNER` in the script does not move
  tables that already exist, so a database restored from another owner needs its tables and
  sequences reassigned to `ss_owner` before the migrations run.
