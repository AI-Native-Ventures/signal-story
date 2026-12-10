//! Test support for Signal Story Postgres tests.
//!
//! [`TestDb`] makes one throwaway database per test on the server named by
//! `BUZZ_TEST_DATABASE_URL` (or `TEST_DATABASE_URL`, or `DATABASE_URL`), runs every migration as
//! the connecting (owner) role, and hands out a second pool that runs as the restricted `ss_app`
//! role, the way the deployed relay does. The database is dropped when the value is dropped.
//!
//! Migrating 81 files costs seconds, so the migrated schema is built once per server into a
//! template database named after a fingerprint of the migrations directory; each test then
//! copies the template. A changed migration changes the fingerprint and builds a new template.
//! (Old templates stay behind on the throwaway server; drop them by hand when it matters.)

use std::path::Path;
use std::str::FromStr;

use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use super::activity;

/// The newest activity line, as the tests read it.
#[derive(Debug, Clone)]
pub struct ActivityLine {
    /// Dotted action name, for example `setting.changed`.
    pub action: String,
    /// What the action carried.
    pub details: Value,
    /// `person`, `agent` or `system`.
    pub actor_kind: String,
    /// The acting person (admin id) or agent (slug), when there is one.
    pub actor_id: Option<String>,
}

/// One throwaway migrated database with an owner pool and an `ss_app` pool.
pub struct TestDb {
    /// Pool that runs as the connecting role (owner of every table).
    pub owner: PgPool,
    /// Pool whose connections run `SET ROLE ss_app`. A test stand-in: in deployment the relay
    /// logs in as `ss_app` directly (never as the owner followed by SET ROLE, which could
    /// RESET ROLE), so privileges and triggers are exercised the same way here.
    pub app: PgPool,
    /// A stand-in admin id (any uuid: no admin table exists yet).
    pub owner_admin: Uuid,
    admin_url: String,
    name: String,
}

impl TestDb {
    /// Create the database, migrate it as owner and open both pools.
    pub async fn new() -> Self {
        let admin_url = crate::test_support::database_url();
        let admin = PgPoolOptions::new()
            .max_connections(2)
            .connect(&admin_url)
            .await
            .expect("connect to the test Postgres server");

        // The role is cluster-wide, so parallel tests race to create it; losing is fine.
        sqlx::raw_sql(
            "DO $$ BEGIN \
               IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'ss_app') THEN \
                 CREATE ROLE ss_app NOLOGIN; \
               END IF; \
             EXCEPTION WHEN duplicate_object OR unique_violation THEN NULL; \
             END $$",
        )
        .execute(&admin)
        .await
        .expect("create role ss_app");
        // The owner needs membership to SET ROLE (a superuser has it already; ignore a refusal).
        let _ = sqlx::raw_sql("GRANT ss_app TO CURRENT_USER")
            .execute(&admin)
            .await;

        let template = ensure_template(&admin, &admin_url).await;
        let name = format!("ss_t6_{}", Uuid::new_v4().simple());
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE {name} TEMPLATE {template}"
        )))
        .execute(&admin)
        .await
        .expect("create the test database from the template");
        admin.close().await;

        let options = PgConnectOptions::from_str(&admin_url)
            .expect("parse the test database url")
            .database(&name);
        let owner = PgPoolOptions::new()
            .max_connections(4)
            .connect_with(options.clone())
            .await
            .expect("connect owner pool");
        let app = PgPoolOptions::new()
            .max_connections(4)
            .after_connect(|conn, _meta| {
                Box::pin(async move {
                    sqlx::raw_sql("SET ROLE ss_app").execute(&mut *conn).await?;
                    Ok(())
                })
            })
            .connect_with(options)
            .await
            .expect("connect app pool");

        Self {
            owner,
            app,
            owner_admin: Uuid::new_v4(),
            admin_url,
            name,
        }
    }

    /// The newest activity line, read through `activity::page` as the app role.
    pub async fn last_activity(&self) -> ActivityLine {
        let page = activity::page(&self.app, activity::Filter::default(), None, 1)
            .await
            .expect("read the activity log");
        let row = page
            .rows
            .into_iter()
            .next()
            .expect("an activity line exists");
        ActivityLine {
            action: row.action,
            details: row.details,
            actor_kind: row.actor.kind,
            actor_id: row.actor.id,
        }
    }

    /// How many activity lines exist (Colony's own audit entries are not counted).
    pub async fn activity_count(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM audit_log WHERE actor_kind IS NOT NULL")
            .fetch_one(&self.owner)
            .await
            .expect("count activity")
    }

    /// A pool that logs in as `user` with `password` to this test's database (a real login, so
    /// `session_user` is that role, unlike the app pool, which switches role after logging in).
    pub async fn connect_as(&self, user: &str, password: &str) -> PgPool {
        let options = PgConnectOptions::from_str(&self.admin_url)
            .expect("parse the test database url")
            .database(&self.name)
            .username(user)
            .password(password);
        PgPoolOptions::new()
            .max_connections(2)
            .connect_with(options)
            .await
            .expect("connect as the login role")
    }

    /// Record one line through the real write path (as the app role) and return its id.
    pub async fn record_sample(&self) -> i64 {
        self.record_one("admin.signed_in", activity::Actor::admin(self.owner_admin))
            .await
    }

    /// Record `n` lines through the real write path, one transaction each.
    pub async fn record_n(&self, n: usize) {
        for i in 0..n {
            let (action, actor) = match i % 3 {
                0 => ("admin.signed_in", activity::Actor::admin(self.owner_admin)),
                1 => (
                    "agents.home_set",
                    activity::Actor::agent("scout", self.owner_admin),
                ),
                _ => ("connection.healthy", activity::Actor::system()),
            };
            self.record_one(action, actor).await;
        }
    }

    async fn record_one(&self, action: &str, actor: activity::Actor) -> i64 {
        let mut tx = self.app.begin().await.expect("begin");
        let id = activity::record(
            &mut tx,
            activity::Entry {
                actor,
                action,
                target: activity::Target::new("admin", self.owner_admin),
                details: serde_json::json!({"note": "sample"}),
            },
        )
        .await
        .expect("record a line");
        tx.commit().await.expect("commit");
        id
    }

    /// Insert `n` lines that all happened at the same instant, straight into the table (as owner).
    /// Their hashes are placeholders: use this to test paging, not the chain.
    pub async fn record_n_at_same_instant(&self, n: i64) {
        self.insert_lines_at(
            n,
            "2026-12-01T10:00:00.000001Z",
            "admin.signed_in",
            "person",
        )
        .await;
    }

    /// Insert `n` placeholder-hash lines at `at` for `actor_kind` (`person` uses the stand-in
    /// admin id, `agent` uses `scout` owned by it, `system` has no id).
    pub async fn insert_lines_at(&self, n: i64, at: &str, action: &str, actor_kind: &str) {
        sqlx::query(
            "INSERT INTO audit_log \
                 (community_id, seq, hash, action, detail, created_at, \
                  actor_kind, actor_id, owner_admin_id, target_kind, target_id) \
             SELECT $1, base.seq + g, sha256(convert_to(gen_random_uuid()::text, 'UTF8')), \
                    $3, '{}'::jsonb, $2::timestamptz, \
                    $4, \
                    CASE $4 WHEN 'person' THEN $5 WHEN 'agent' THEN 'scout' END, \
                    CASE $4 WHEN 'agent' THEN $5::uuid END, \
                    'admin', $5 \
             FROM (SELECT coalesce(max(seq), 0) AS seq FROM audit_log WHERE community_id = $1) base, \
                  generate_series(1, $6::bigint) g",
        )
        .bind(buzz_core::tenant::SS_COMMUNITY_ID)
        .bind(at)
        .bind(action)
        .bind(actor_kind)
        .bind(self.owner_admin.to_string())
        .bind(n)
        .execute(&self.owner)
        .await
        .expect("insert placeholder lines");
    }
}

/// A short fingerprint of every migration file (names and bytes, in order).
fn migrations_fingerprint() -> String {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .expect("read the migrations directory")
        .map(|entry| entry.expect("migration entry").path())
        .collect();
    files.sort();
    let mut hasher = Sha256::new();
    for file in files {
        hasher.update(file.file_name().expect("file name").as_encoded_bytes());
        hasher.update(std::fs::read(&file).expect("read a migration"));
    }
    hex::encode(&hasher.finalize()[..8])
}

/// The migrations are embedded into `buzz-db` when it is compiled (by the SQLx migrate macro), but the
/// template is named after the files on disk. After editing a `.sql` file without rebuilding
/// `buzz-db`, the migrator would apply the OLD text under the NEW name, and that wrong template
/// would then be reused by every later run. Compare what was applied (sqlx records the SHA-384 of
/// each file's text) with the files now on disk; `Some(message)` when they differ.
async fn embedded_migrations_differ_from_disk(pool: &PgPool) -> Option<String> {
    let applied: Vec<(i64, Vec<u8>)> =
        sqlx::query_as("SELECT version, checksum FROM _sqlx_migrations ORDER BY version")
            .fetch_all(pool)
            .await
            .expect("read the migration ledger");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
    for (version, checksum) in applied {
        let prefix = format!("{version:04}_");
        let Some(file) = std::fs::read_dir(&dir)
            .expect("read the migrations directory")
            .map(|entry| entry.expect("migration entry").path())
            .find(|path| {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".sql"))
            })
        else {
            return Some(format!(
                "migration {version} was applied but has no file on disk: rebuild buzz-db"
            ));
        };
        let text = std::fs::read(&file).expect("read a migration");
        if sha2::Sha384::digest(&text).as_slice() != checksum.as_slice() {
            return Some(format!(
                "migration {} on disk differs from the one compiled into buzz-db: touch \
                 crates/buzz-db/src/runtime/migration.rs (or run `cargo clean -p buzz-db`) and run again",
                file.display()
            ));
        }
    }
    None
}

/// Make sure the migrated template exists and return its name. Safe to call from many test
/// processes at once: one builds it under an advisory lock, the rest wait and reuse it. The lock
/// only covers processes connected to the same database; when each test has its own (the
/// PostgreSQL lane), several may build, and the first to publish wins (see the rename below).
async fn ensure_template(admin: &PgPool, admin_url: &str) -> String {
    let template = format!("ss_tpl_{}", migrations_fingerprint());
    let mut lock: sqlx::pool::PoolConnection<sqlx::Postgres> =
        admin.acquire().await.expect("acquire admin connection");
    let conn: &mut PgConnection = &mut lock;
    sqlx::query("SELECT pg_advisory_lock(5353054)")
        .execute(&mut *conn)
        .await
        .expect("take the template lock");
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
            .bind(&template)
            .fetch_one(&mut *conn)
            .await
            .expect("look for the template");
    if !exists {
        // Build under a temporary name and rename at the end, so a crashed build never leaves
        // a half-migrated database under the real template name.
        let building = format!("ss_tpl_building_{}", Uuid::new_v4().simple());
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {building}")))
            .execute(&mut *conn)
            .await
            .expect("create the template database");
        let options = PgConnectOptions::from_str(admin_url)
            .expect("parse the test database url")
            .database(&building);
        let pool = PgPoolOptions::new()
            .max_connections(2)
            .connect_with(options)
            .await
            .expect("connect to the template database");
        buzz_db::migration::run_migrations(&pool)
            .await
            .expect("run migrations as owner");
        let stale = embedded_migrations_differ_from_disk(&pool).await;
        pool.close().await;
        if let Some(message) = stale {
            sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                "DROP DATABASE IF EXISTS {building}"
            )))
            .execute(&mut *conn)
            .await
            .expect("drop the stale template");
            panic!("{message}");
        }
        match sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "ALTER DATABASE {building} RENAME TO {template}"
        )))
        .execute(&mut *conn)
        .await
        {
            Ok(_) => {}
            // Another process published the same template first (42P04, duplicate_database). The
            // advisory lock cannot prevent this under the PostgreSQL lane: advisory locks belong
            // to one database, and that lane gives every test its own database, so two tests that
            // both saw no template both built one. Theirs is identical (same fingerprint), so
            // drop ours and use it.
            Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some("42P04") => {
                sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                    "DROP DATABASE IF EXISTS {building}"
                )))
                .execute(&mut *conn)
                .await
                .expect("drop the duplicate template build");
            }
            Err(error) => panic!("publish the template: {error:?}"),
        }
    }
    sqlx::query("SELECT pg_advisory_unlock(5353054)")
        .execute(&mut *conn)
        .await
        .expect("release the template lock");
    template
}

impl Drop for TestDb {
    fn drop(&mut self) {
        let admin_url = self.admin_url.clone();
        let name = self.name.clone();
        // Drop runs inside the test's runtime, so use a thread with its own small runtime.
        let _ = std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                if let Ok(admin) = PgPoolOptions::new()
                    .max_connections(1)
                    .connect(&admin_url)
                    .await
                {
                    let _ = sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
                        "DROP DATABASE IF EXISTS {name} WITH (FORCE)"
                    )))
                    .execute(&admin)
                    .await;
                }
            });
        })
        .join();
    }
}
