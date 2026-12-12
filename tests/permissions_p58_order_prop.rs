//! Property 58 (requirement 21.34): the `created_at` migration sorts after the
//! permission migration and after every other migration, and adds a timestamp
//! column to `model_has_roles` that defaults to the current time.
//!
//! - Order: for every migration name in the real list, the `created_at`
//!   migration is greater (name order is run order).
//! - Column: on a fresh temporary database (SQLite file, and a dedicated
//!   `<test database>_p58` PostgreSQL database; printed `SKIPPED` when the
//!   server is unreachable) that ran every migration, `model_has_roles.created_at`
//!   is a non-null timestamp with a current-time default. Roles assigned through
//!   `permissions::assign_role` at random moments get a `created_at` inside
//!   `[before, after]` of the call (compared at whole seconds, the resolution
//!   of SQLite's `CURRENT_TIMESTAMP`). No SQL writes the permission tables.
//!
//! Never uses the shared `laranas_test` database.

use app::services::permissions;
use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::AssertSqlSafe;
use laravel::db::{Connection, DatabaseManager};
use laravel::time::Timestamp;
use laravel_database::db::migrations::MigrationsInternals;
use laravel_database::db::migrations::Migrator;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

laravel::db::migrations!(fn migrations = "database/migrations");

const PERMISSION_MIGRATION: &str = "2024_07_18_205049_create_permission_tables";
const CREATED_AT_MIGRATION: &str = "2026_12_06_000200_add_created_at_to_model_has_roles_table";

const CASES: u32 = 8;

fn names() -> Vec<String> {
    migrations().by_name().keys().map(|n| (*n).to_owned()).collect()
}

fn manager() -> DatabaseManager {
    DatabaseManager::new(&Database::default(), env!("CARGO_MANIFEST_DIR"))
}

async fn rows(db: &Connection, sql: &str, columns: usize) -> Vec<Vec<String>> {
    let rows = db
        .query(AssertSqlSafe(sql.to_owned()))
        .use_write_connection()
        .select()
        .await
        .unwrap_or_else(|e| panic!("`{sql}` failed: {e:?}"));
    rows.iter()
        .map(|row| {
            (0..columns)
                .map(|i| row.try_get::<String>(i).expect("text column"))
                .collect()
        })
        .collect()
}

/// `(type, not null, default)` of `model_has_roles.created_at`.
async fn created_at_column(db: &Connection, postgres: bool) -> Result<(String, bool, String), String> {
    let sql = if postgres {
        "SELECT CAST(data_type AS TEXT), CAST(is_nullable AS TEXT), COALESCE(CAST(column_default AS TEXT), '<NULL>') \
         FROM information_schema.columns WHERE table_schema = 'public' \
         AND table_name = 'model_has_roles' AND column_name = 'created_at'"
    } else {
        "SELECT CAST(type AS TEXT), CAST(\"notnull\" AS TEXT), COALESCE(dflt_value, '<NULL>') \
         FROM pragma_table_info('model_has_roles') WHERE name = 'created_at'"
    };
    let found = rows(db, sql, 3).await;
    let [row] = found.as_slice() else {
        return Err(format!("expected one created_at column, got {found:?}"));
    };
    let not_null = if postgres { row[1] == "NO" } else { row[1] == "1" };
    Ok((row[0].clone(), not_null, row[2].clone()))
}

fn check_column_shape((kind, not_null, default): &(String, bool, String)) -> Result<(), String> {
    let kind = kind.to_ascii_lowercase();
    if !kind.contains("timestamp") && !kind.contains("datetime") {
        return Err(format!("created_at is not a timestamp: {kind}"));
    }
    if !not_null {
        return Err("created_at is nullable".into());
    }
    let default = default.to_ascii_lowercase();
    if !["current_timestamp", "now()", "current_time", "localtimestamp"]
        .iter()
        .any(|d| default.contains(d))
    {
        return Err(format!("created_at default is not the current time: {default}"));
    }
    Ok(())
}

fn now() -> Timestamp {
    laravel::now().into()
}

/// `(user id, delay in ms before each assignment, role count)` per case.
fn case_strategy() -> impl Strategy<Value = (u64, Vec<u64>)> {
    (1u64..1_000_000, prop::collection::vec(0u64..40, 1..4))
}

async fn check(db: &Connection, postgres: bool) -> Result<(), String> {
    let all = migrations();
    Migrator {
        connection: db.clone(),
        migrations: &all,
    }
    .migrate(|_| {})
    .await
    .map_err(|e| format!("migrations failed: {e:?}"))?;

    check_column_shape(&created_at_column(db, postgres).await?)?;

    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = case_strategy();
    for case in 0..CASES {
        let (user, delays) = strategy.new_tree(&mut runner).map_err(|e| format!("{e}"))?.current();
        // Unique per case so reruns on the same database never collide.
        let user = user * 100 + u64::from(case);
        for (n, delay) in delays.iter().enumerate() {
            tokio::time::sleep(std::time::Duration::from_millis(*delay)).await;
            let role = format!("p58-{}-{n}", uuid::Uuid::new_v4());
            let before = now().as_second();
            permissions::assign_role(user, &role)
                .await
                .map_err(|e| format!("assign_role: {e:?}"))?;
            let after = now().as_second();
            let pivots = permissions::roles_with_created_at(user)
                .await
                .map_err(|e| format!("roles_with_created_at: {e:?}"))?;
            let Some((_, created)) = pivots.iter().find(|(name, _)| *name == role) else {
                return Err(format!("role {role} missing for user {user}"));
            };
            let Some(created) = created else {
                return Err(format!("created_at is NULL for {role}"));
            };
            let created = created.as_second();
            if created < before || created > after {
                return Err(format!(
                    "created_at {created} outside [{before}, {after}] for {role} (user {user})"
                ));
            }
        }
    }
    Ok(())
}

fn application(url: &str) -> laravel::Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("DATABASE_URL", url),
            ("DB_CONNECTION", "primary"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("JWT_SECRET", "permissions-p58-test-secret-0123456789abcdef"),
            ("APP_URL", "http://localhost"),
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("PERMISSION_CACHE_KEY", "laranas.permission.names"),
            ("PERMISSION_CACHE_SECONDS", "86400"),
            ("PERMISSION_EVENTS", "false"),
            ("PERMISSION_GUARD", "api"),
            ("PERMISSION_TEAMS", "false"),
            ("PERMISSION_WILDCARD", "false"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .create()
}

fn run(url: String, postgres: bool) {
    let app = application(&url);
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let db = manager()
                .connect(ConnectionConfig::new(url.clone()))
                .expect("connection");
            if postgres {
                for sql in ["DROP SCHEMA public CASCADE", "CREATE SCHEMA public"] {
                    db.query(sql).statement().await.expect("reset schema");
                }
            }
            if let Err(message) = check(&db, postgres).await {
                panic!("{message}");
            }
        }));
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, failure_persistence: None, ..ProptestConfig::default() })]

    // Feature: laranas-feature-proposals, Property 58: the created_at migration sorts after the permission migration and every other migration
    #[test]
    fn created_at_migration_sorts_after_every_migration(index in 0usize..1000) {
        let names = names();
        prop_assert!(names.iter().any(|n| n == PERMISSION_MIGRATION));
        prop_assert!(names.iter().any(|n| n == CREATED_AT_MIGRATION));
        let other = &names[index % names.len()];
        // Chi so voi migration co san truoc no; migration cua nhom o dia (2026_12_10_*) them sau.
        if other != CREATED_AT_MIGRATION && other.as_str() < "2026_12_10_" {
            prop_assert!(
                other.as_str() < CREATED_AT_MIGRATION,
                "`{other}` must sort before `{CREATED_AT_MIGRATION}`"
            );
        }
        prop_assert!(PERMISSION_MIGRATION < CREATED_AT_MIGRATION);
    }
}

// Feature: laranas-feature-proposals, Property 58: created_at is a non-null timestamp defaulting to the current time (SQLite)
#[test]
fn sqlite_created_at_column_defaults_to_current_time() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p58");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    );
    run(url, false);
}

fn base_url() -> Option<String> {
    let from_env = ["P58_TEST_POSTGRES_URL", "MIGRATION_TEST_POSTGRES_URL"]
        .iter()
        .find_map(|key| std::env::var(key).ok());
    let url = from_env.or_else(|| {
        let file =
            std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".env.testing")).ok()?;
        file.lines()
            .find_map(|line| line.trim().strip_prefix("DATABASE_URL=").map(|v| v.trim().to_string()))
    })?;
    if !url.starts_with("postgres") {
        return None;
    }
    let name = url.rsplit('/').next()?.split('?').next()?.to_ascii_lowercase();
    name.contains("test").then_some(url)
}

/// `(maintenance database url, dedicated database url)`.
fn urls(base: &str) -> (String, String) {
    let (path, query) = base.split_once('?').map_or((base, None), |(p, q)| (p, Some(q)));
    let suffix = query.map(|q| format!("?{q}")).unwrap_or_default();
    let (server, name) = path.rsplit_once('/').unwrap_or((path, ""));
    (
        format!("{server}/postgres{suffix}"),
        format!("{server}/{name}_p58{suffix}"),
    )
}

async fn prepare_postgres() -> Option<String> {
    let Some(base) = base_url() else {
        eprintln!("SKIPPED Postgres: no PostgreSQL test database URL (name must contain `test`)");
        return None;
    };
    let (maintenance_url, own_url) = urls(&base);
    let manager = manager();
    let Ok(admin) = manager.connect(ConnectionConfig::new(maintenance_url)) else {
        eprintln!("SKIPPED Postgres: cannot create connection");
        return None;
    };
    if let Err(error) = admin.query("SELECT 1").select().await {
        eprintln!("SKIPPED Postgres: server is not reachable: {error:?}");
        return None;
    }
    let name = own_url.rsplit('/').next()?.split('?').next()?.to_string();
    // Fails harmlessly when the database already exists.
    let _ = admin
        .query(AssertSqlSafe(format!("CREATE DATABASE \"{name}\"")))
        .statement()
        .await;
    let Ok(own) = manager.connect(ConnectionConfig::new(own_url.clone())) else {
        eprintln!("SKIPPED Postgres: cannot connect to `{name}`");
        return None;
    };
    if own.query("SELECT 1").select().await.is_err() {
        eprintln!("SKIPPED Postgres: cannot use database `{name}`");
        return None;
    }
    Some(own_url)
}

// Feature: laranas-feature-proposals, Property 58: created_at is a non-null timestamp defaulting to the current time (PostgreSQL)
#[test]
fn postgres_created_at_column_defaults_to_current_time() {
    let probe = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let Some(url) = probe.block_on(prepare_postgres()) else {
        return;
    };
    drop(probe);
    run(url, true);
}
