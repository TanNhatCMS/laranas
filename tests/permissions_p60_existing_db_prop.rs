//! Property 60: an existing database does not re-run the modified permission
//! migration (requirement 21.36).
//!
//! Each case builds an existing database:
//! - the old migrations in a random prefix of the sorted migration list
//!   (always including `2024_07_18_205049_create_permission_tables`) are
//!   recorded in `migrations`;
//! - the five permission tables come from the old hand-written DDL (DDL only);
//! - a random set of role assignments is written through `permissions::assign_role`.
//!
//! The `Migrator` then runs with the new code. Afterwards:
//! - only the pending migrations ran (the returned count and the new
//!   `migrations` rows match exactly);
//! - `2024_07_18_205049` still has exactly its original row;
//! - the five tables keep their schema (table ids, indexes, keys, columns)
//!   and every row.
//!
//! Every case uses its own temporary database, never `laranas_test`:
//! - SQLite: a new file under `target/permissions-p60`.
//! - PostgreSQL: the database `<test database>_p60`, created through the
//!   `postgres` maintenance database. Without a reachable server the
//!   PostgreSQL test prints `SKIPPED` and returns.

use app::services::permissions;
use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::AssertSqlSafe;
use laravel::db::{Connection, DatabaseManager, Migrations, Transaction};
use laravel_database::db::migrations::MigrationsInternals;
use laravel_database::db::migrations::Migrator;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

laravel::db::migrations!(fn migrations = "database/migrations");

const PERMISSION_MIGRATION: &str = "2024_07_18_205049_create_permission_tables";

const TABLES: &[&str] = &[
    "roles",
    "permissions",
    "model_has_permissions",
    "model_has_roles",
    "role_has_permissions",
];

const ROLES: &[&str] = &["admin", "manager", "Folder.2.admin", "Folder.3.viewer"];

const SQLITE_CASES: u32 = 6;
const POSTGRES_CASES: u32 = 4;

#[derive(Debug, Clone)]
struct Case {
    /// How many of the registered migrations (sorted by name) are recorded.
    /// Clamped to at least the position of the permission migration.
    prefix_extra: usize,
    /// `(user id, index into ROLES)`.
    assignments: Vec<(u64, usize)>,
}

fn case() -> impl Strategy<Value = Case> {
    (0usize..=40, prop::collection::vec((1u64..=6, 0..ROLES.len()), 0..8)).prop_map(|(prefix_extra, assignments)| {
        Case {
            prefix_extra,
            assignments,
        }
    })
}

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
            // Shortest and longest prefix are always covered.
            match i {
                0 => case.prefix_extra = 0,
                1 => case.prefix_extra = usize::MAX,
                _ => {}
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

/// Rows of the five tables with ids replaced by names.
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

/// `(migration, batch)` rows of the `migrations` table.
async fn recorded(db: &Connection) -> Vec<Vec<String>> {
    rows(db, "SELECT migration, CAST(batch AS TEXT) FROM migrations", 2).await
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

async fn check(db: &Connection, postgres: bool, case: &Case) -> Result<(), String> {
    let all = migrations();
    let mut names: Vec<String> = all.by_name().keys().map(|name| name.to_string()).collect();
    names.sort();
    let permission_at = names
        .iter()
        .position(|name| name == PERMISSION_MIGRATION)
        .ok_or("the permission migration must be registered")?;
    let prefix_len = (permission_at + 1).saturating_add(case.prefix_extra).min(names.len());
    let recorded_names: Vec<&str> = names[..prefix_len].iter().map(String::as_str).collect();
    let pending: Vec<&str> = names[prefix_len..].iter().map(String::as_str).collect();

    // Existing database: the other recorded migrations run for real, the
    // permission tables come from the old DDL.
    must(
        db.transaction(async |tx| legacy_permission_tables(tx).await).await,
        "legacy tables",
    )?;
    let existing = selected(&all, |n| recorded_names.contains(&n) && n != PERMISSION_MIGRATION);
    must(
        Migrator {
            connection: db.clone(),
            migrations: &existing,
        }
        .migrate(|_| {})
        .await,
        "existing migrations",
    )?;
    must(
        db.query(AssertSqlSafe(format!(
            "INSERT INTO migrations (migration, batch) VALUES ('{PERMISSION_MIGRATION}', 1)"
        )))
        .statement()
        .await,
        "record permission migration",
    )?;
    for (user, role) in &case.assignments {
        must(permissions::assign_role(*user, ROLES[*role]).await, "assign_role")?;
    }

    let schema = schema_snapshot(db, postgres).await;
    let data = data_snapshot(db).await;
    let migrations_before = recorded(db).await;
    let mut expected_before: Vec<&str> = recorded_names.clone();
    expected_before.sort();
    let mut before_names: Vec<&str> = migrations_before.iter().map(|r| r[0].as_str()).collect();
    before_names.sort();
    if before_names != expected_before {
        return Err(format!(
            "unexpected existing state: {before_names:?} vs {expected_before:?}"
        ));
    }
    let permission_row_before: Vec<_> = migrations_before
        .iter()
        .filter(|r| r[0] == PERMISSION_MIGRATION)
        .cloned()
        .collect();

    // New code.
    let ran = must(
        Migrator {
            connection: db.clone(),
            migrations: &all,
        }
        .migrate(|_| {})
        .await,
        "migrate with new code",
    )?;
    if ran.to_string() != pending.len().to_string() {
        return Err(format!("ran {ran} migrations, expected the {} pending", pending.len()));
    }

    let migrations_after = recorded(db).await;
    let permission_rows: Vec<_> = migrations_after
        .iter()
        .filter(|r| r[0] == PERMISSION_MIGRATION)
        .cloned()
        .collect();
    if permission_rows != permission_row_before || permission_rows.len() != 1 {
        return Err(format!(
            "rows for the permission migration changed: {permission_row_before:?} -> {permission_rows:?}"
        ));
    }
    for row in &migrations_before {
        if !migrations_after.contains(row) {
            return Err(format!("recorded row changed or vanished: {row:?}"));
        }
    }
    let mut new_names: Vec<&str> = migrations_after
        .iter()
        .filter(|r| !migrations_before.contains(r))
        .map(|r| r[0].as_str())
        .collect();
    new_names.sort();
    if new_names != pending {
        return Err(format!("new rows {new_names:?} differ from the pending {pending:?}"));
    }

    let schema_now = schema_snapshot(db, postgres).await;
    if schema != schema_now {
        return Err(format!("schema changed\n before: {schema:#?}\n after: {schema_now:#?}"));
    }
    let data_now = data_snapshot(db).await;
    if data != data_now {
        return Err(format!("data changed\n before: {data:#?}\n after: {data_now:#?}"));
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
            ("JWT_SECRET", "permissions-p60-test-secret-0123456789abcdef"),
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

// Feature: laranas-feature-proposals, Property 60: existing database does not re-run the permission migration
// **Validates: Requirements 21.36**
#[test]
fn sqlite_existing_database_does_not_rerun_permission_migration() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p60");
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
    let from_env = ["P60_TEST_POSTGRES_URL", "MIGRATION_TEST_POSTGRES_URL"]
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
        format!("{server}/{name}_p60{suffix}"),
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

// Feature: laranas-feature-proposals, Property 60: existing database does not re-run the permission migration
// **Validates: Requirements 21.36**
#[test]
fn postgres_existing_database_does_not_rerun_permission_migration() {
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
