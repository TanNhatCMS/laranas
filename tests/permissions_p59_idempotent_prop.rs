//! Property 59: the `created_at` migration is idempotent and changes nothing
//! when the column already exists (requirement 21.35).
//!
//! Each case starts from a random state:
//! - fresh install: every migration before the `created_at` one, so
//!   `model_has_roles` has no `created_at`;
//! - old schema: the hand-written legacy DDL (DDL only, `created_at` present)
//!   plus role assignments made through `permissions::assign_role`.
//!
//! The migration's `migrate` function is then run 1..=N times directly. After
//! the first run, and after every later run, the schema (columns, indexes,
//! keys, table ids) and the data (including `created_at` values) must be the
//! same. On the old schema, nothing changes even on the first run.
//!
//! Role assignments only go through `permissions::*`. Fresh installs are
//! seeded after the first run, because `assign_role` writes `created_at`.
//!
//! Every case uses its own temporary database, never `laranas_test`:
//! - SQLite: a new file under `target/permissions-p59`.
//! - PostgreSQL: the database `<test database>_p59`, created through the
//!   `postgres` maintenance database and reset on every case. Without a
//!   reachable server the PostgreSQL test prints `SKIPPED` and returns.

// The migration file is loaded twice on purpose: once here to call its
// `migrate` directly, once by `migrations!` for the registry.
#![allow(clippy::duplicate_mod)]

use app::services::permissions;
use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::AssertSqlSafe;
use laravel::db::{Connection, DatabaseManager, Migrations, Transaction};
use laravel_database::db::migrations::MigrationsInternals;
use laravel_database::db::migrations::Migrator;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

#[path = "../database/migrations/2026_12_06_000200_add_created_at_to_model_has_roles_table.rs"]
mod created_at_migration;

laravel::db::migrations!(fn migrations = "database/migrations");

const PERMISSION_MIGRATION: &str = "2024_07_18_205049_create_permission_tables";
const CREATED_AT_MIGRATION: &str = "2026_12_06_000200_add_created_at_to_model_has_roles_table";
/// Later migrations that read or reference the permission tables: an old database runs them with the new code.
const NEEDS_PERMISSION_TABLES: [&str; 2] = [
    "2026_12_30_000200_convert_folder_roles_to_access_grants",
    "2026_12_30_000300_create_access_expirations_table",
];
const LAST_BEFORE_CREATED_AT: &str = "2026_12_06_000100_create_file_contents_table";

const TABLES: &[&str] = &[
    "roles",
    "permissions",
    "model_has_permissions",
    "model_has_roles",
    "role_has_permissions",
];

const ROLES: &[&str] = &["admin", "manager", "Folder.2.admin", "Folder.3.viewer"];

const SQLITE_CASES: u32 = 6;
const POSTGRES_CASES: u32 = 5;

#[derive(Debug, Clone)]
struct Case {
    /// Start from the old schema (column already present).
    old: bool,
    /// Number of times `migrate` runs.
    runs: usize,
    /// `(user id, index into ROLES)`.
    assignments: Vec<(u64, usize)>,
}

fn case() -> impl Strategy<Value = Case> {
    (
        any::<bool>(),
        1usize..=4,
        prop::collection::vec((1u64..=6, 0..ROLES.len()), 0..8),
    )
        .prop_map(|(old, runs, assignments)| Case { old, runs, assignments })
}

/// Cases with both start states always present, then random ones.
fn cases(count: u32) -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: count,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = case();
    (0..count)
        .map(|i| {
            let mut case = strategy.new_tree(&mut runner).expect("generate").current();
            if i < 2 {
                case.old = i == 1;
            }
            case
        })
        .collect()
}

/// The old hand-written DDL of the five permission tables (DDL only).
async fn legacy_permission_tables(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("permissions", |table| {
            table.big_increments("id");
            table.string("name");
            table.string("guard_name");
            table.timestamps();
            table.unique(["name", "guard_name"]);
        })
        .await?;
    tx.schema()
        .create("roles", |table| {
            table.big_increments("id");
            table.string("name");
            table.string("guard_name");
            table.timestamps();
            table.unique(["name", "guard_name"]);
        })
        .await?;
    tx.schema()
        .create("model_has_permissions", |table| {
            table.big_integer("permission_id");
            table.string("model_type");
            table.big_integer("model_id");
            table
                .index(["model_id", "model_type"])
                .name("model_has_permissions_model_id_model_type_index");
            table
                .foreign("permission_id")
                .references("permissions", ["id"])
                .cascade_on_delete();
            table
                .primary(["permission_id", "model_id", "model_type"])
                .name("model_has_permissions_permission_model_type_primary");
        })
        .await?;
    tx.schema()
        .create("model_has_roles", |table| {
            table.big_integer("role_id");
            table.string("model_type");
            table.big_integer("model_id");
            table
                .index(["model_id", "model_type"])
                .name("model_has_roles_model_id_model_type_index");
            table.foreign("role_id").references("roles", ["id"]).cascade_on_delete();
            table
                .primary(["role_id", "model_id", "model_type"])
                .name("model_has_roles_role_model_type_primary");
            table.timestamp("created_at").use_current();
        })
        .await?;
    tx.schema()
        .create("role_has_permissions", |table| {
            table.big_integer("permission_id");
            table.big_integer("role_id");
            table
                .foreign("permission_id")
                .references("permissions", ["id"])
                .cascade_on_delete();
            table.foreign("role_id").references("roles", ["id"]).cascade_on_delete();
            table
                .primary(["permission_id", "role_id"])
                .name("role_has_permissions_permission_id_role_id_primary");
        })
        .await
}

async fn rows(db: &Connection, sql: &str, columns: usize) -> Vec<Vec<String>> {
    let rows = db
        .query(AssertSqlSafe(sql.to_owned()))
        .use_write_connection()
        .select()
        .await
        .unwrap_or_else(|e| panic!("`{sql}` failed: {e:?}"));
    let mut out: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            (0..columns)
                .map(|i| row.try_get::<String>(i).expect("text column"))
                .collect()
        })
        .collect();
    out.sort();
    out
}

fn table_list() -> String {
    TABLES.iter().map(|t| format!("'{t}'")).collect::<Vec<_>>().join(", ")
}

/// Table ids, indexes, keys and columns of the five tables.
async fn schema_snapshot(db: &Connection, postgres: bool) -> Vec<Vec<String>> {
    let tables = table_list();
    if !postgres {
        return rows(
            db,
            &format!(
                "SELECT type, name, tbl_name, CAST(rootpage AS TEXT), COALESCE(sql, '<NULL>') \
                 FROM sqlite_master WHERE tbl_name IN ({tables})"
            ),
            5,
        )
        .await;
    }
    let mut out = rows(
        db,
        &format!(
            "SELECT 'table', CAST(c.relname AS TEXT), CAST(c.oid AS TEXT), '' FROM pg_class c \
             JOIN pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = 'public' AND c.relkind = 'r' AND c.relname IN ({tables})"
        ),
        4,
    )
    .await;
    for sql in [
        format!(
            "SELECT 'index', CAST(i.relname AS TEXT), CAST(i.oid AS TEXT), pg_get_indexdef(i.oid) \
             FROM pg_index x JOIN pg_class i ON i.oid = x.indexrelid JOIN pg_class t ON t.oid = x.indrelid \
             JOIN pg_namespace n ON n.oid = t.relnamespace WHERE n.nspname = 'public' AND t.relname IN ({tables})"
        ),
        format!(
            "SELECT 'constraint', CAST(constraint_name AS TEXT), CAST(table_name AS TEXT), CAST(constraint_type AS TEXT) \
             FROM information_schema.table_constraints WHERE table_schema = 'public' AND table_name IN ({tables})"
        ),
        format!(
            "SELECT 'column', CAST(table_name AS TEXT) || '.' || CAST(column_name AS TEXT), CAST(data_type AS TEXT), \
             CAST(is_nullable AS TEXT) || '/' || COALESCE(CAST(column_default AS TEXT), '<NULL>') \
             FROM information_schema.columns WHERE table_schema = 'public' AND table_name IN ({tables})"
        ),
    ] {
        out.extend(rows(db, &sql, 4).await);
    }
    out.sort();
    out
}

/// Rows with ids replaced by names, including `model_has_roles.created_at`.
async fn data_snapshot(db: &Connection) -> Vec<Vec<String>> {
    let queries = [
        "SELECT 'role', name, guard_name, CAST(created_at AS TEXT), CAST(updated_at AS TEXT) FROM roles",
        "SELECT 'permission', name, guard_name, CAST(created_at AS TEXT), CAST(updated_at AS TEXT) FROM permissions",
        "SELECT 'role_permission', r.name, p.name, '', '' FROM role_has_permissions rp \
         JOIN roles r ON r.id = rp.role_id JOIN permissions p ON p.id = rp.permission_id",
        "SELECT 'model_role', r.name, m.model_type, CAST(m.model_id AS TEXT), CAST(m.created_at AS TEXT) \
         FROM model_has_roles m JOIN roles r ON r.id = m.role_id",
        "SELECT 'model_permission', p.name, m.model_type, CAST(m.model_id AS TEXT), '' \
         FROM model_has_permissions m JOIN permissions p ON p.id = m.permission_id",
    ];
    let mut out = Vec::new();
    for sql in queries {
        out.extend(rows(db, sql, 5).await);
    }
    out
}

fn must<T>(result: laravel::Result<T>, what: &str) -> Result<T, String> {
    result.map_err(|e| format!("{what}: {e:?}"))
}

fn selected(all: &Migrations, keep: impl Fn(&str) -> bool) -> Migrations {
    let list = all
        .by_name()
        .into_iter()
        .filter(|(name, _)| keep(name))
        .map(|(_, migration)| *migration)
        .collect();
    Migrations::__new(1, false, list)
}

async fn run_migration(db: &Connection) -> Result<(), String> {
    must(
        db.transaction(async |tx| created_at_migration::migrate(tx).await).await,
        "created_at migrate",
    )
}

async fn has_created_at(db: &Connection) -> Result<bool, String> {
    must(
        db.schema().has_column("model_has_roles", "created_at").await,
        "has_column",
    )
}

async fn seed(case: &Case) -> Result<(), String> {
    for (user, role) in &case.assignments {
        must(permissions::assign_role(*user, ROLES[*role]).await, "assign_role")?;
    }
    Ok(())
}

async fn check(db: &Connection, postgres: bool, case: &Case) -> Result<(), String> {
    let all = migrations();
    assert!(
        all.by_name().contains_key(CREATED_AT_MIGRATION) && all.by_name().contains_key(PERMISSION_MIGRATION),
        "both permission migrations must be registered"
    );

    let mut done = 0;
    if case.old {
        let old = selected(&all, |n| {
            n != CREATED_AT_MIGRATION && n != PERMISSION_MIGRATION && !NEEDS_PERMISSION_TABLES.contains(&n)
        });
        must(
            Migrator {
                connection: db.clone(),
                migrations: &old,
            }
            .migrate(|_| {})
            .await,
            "old migrations",
        )?;
        must(
            db.transaction(async |tx| legacy_permission_tables(tx).await).await,
            "legacy tables",
        )?;
        must(
            db.query(AssertSqlSafe(format!(
                "INSERT INTO migrations (migration, batch) VALUES ('{PERMISSION_MIGRATION}', 1)"
            )))
            .statement()
            .await,
            "record permission migration",
        )?;
        if !has_created_at(db).await? {
            return Err("old schema must already have created_at".into());
        }
        seed(case).await?;
    } else {
        let fresh = selected(&all, |n| n <= LAST_BEFORE_CREATED_AT);
        must(
            Migrator {
                connection: db.clone(),
                migrations: &fresh,
            }
            .migrate(|_| {})
            .await,
            "fresh migrations",
        )?;
        if has_created_at(db).await? {
            return Err("fresh install must not have created_at yet".into());
        }
        run_migration(db).await?;
        done = 1;
        if !has_created_at(db).await? {
            return Err("first run did not add created_at".into());
        }
        seed(case).await?;
    }

    let schema = schema_snapshot(db, postgres).await;
    let data = data_snapshot(db).await;
    let pairs: std::collections::BTreeSet<_> = case.assignments.iter().collect();
    let pivots = data.iter().filter(|row| row[0] == "model_role").count();
    if pivots != pairs.len() {
        return Err(format!(
            "expected {} seeded pivot rows, found {pivots}: {data:?}",
            pairs.len()
        ));
    }

    for run in done..case.runs {
        run_migration(db).await?;
        if !has_created_at(db).await? {
            return Err(format!("created_at missing after run {}", run + 1));
        }
        let schema_now = schema_snapshot(db, postgres).await;
        if schema != schema_now {
            return Err(format!(
                "schema changed on run {}\n before: {schema:#?}\n after: {schema_now:#?}",
                run + 1
            ));
        }
        let data_now = data_snapshot(db).await;
        if data != data_now {
            return Err(format!(
                "data changed on run {}\n before: {data:#?}\n after: {data_now:#?}",
                run + 1
            ));
        }
    }
    Ok(())
}

fn manager() -> DatabaseManager {
    DatabaseManager::new(&Database::default(), env!("CARGO_MANIFEST_DIR"))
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
            ("JWT_SECRET", "permissions-p59-test-secret-0123456789abcdef"),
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

fn run_case(url: String, postgres: bool, case: Case) {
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
            if let Err(message) = check(&db, postgres, &case).await {
                panic!("{case:?}: {message}");
            }
        }));
}

// Feature: laranas-feature-proposals, Property 59: created_at migration is idempotent
// **Validates: Requirements 21.35**
#[test]
fn sqlite_created_at_migration_is_idempotent() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p59");
    std::fs::create_dir_all(&dir).expect("temp dir");
    for case in cases(SQLITE_CASES) {
        let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
        let url = format!(
            "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
            path.to_string_lossy().replace('\\', "/")
        );
        run_case(url, false, case);
    }
}

fn base_url() -> Option<String> {
    let from_env = ["P59_TEST_POSTGRES_URL", "MIGRATION_TEST_POSTGRES_URL"]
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
        format!("{server}/{name}_p59{suffix}"),
    )
}

/// Creates the dedicated database; `None` (after printing why) skips the test.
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

// Feature: laranas-feature-proposals, Property 59: created_at migration is idempotent
// **Validates: Requirements 21.35**
#[test]
fn postgres_created_at_migration_is_idempotent() {
    let probe = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let Some(url) = probe.block_on(prepare_postgres()) else {
        return;
    };
    drop(probe);
    for case in cases(POSTGRES_CASES) {
        run_case(url.clone(), true, case);
    }
}
