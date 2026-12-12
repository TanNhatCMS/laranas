//! Property 56: the modified permission migration creates exactly the five
//! tables with BIGINT keys, no `team_id` and no `created_at` on the pivot
//! (requirement 21.32, design A.2.17).
//!
//! Only migration `2024_07_18_205049_create_permission_tables` runs, so the
//! result is checked before the `created_at` migration. Every case uses its own
//! temporary database (SQLite file, or PostgreSQL `<test database>_p56` whose
//! public schema is reset per case), never the shared `laranas_test`. Without a
//! reachable PostgreSQL the PostgreSQL part prints `SKIPPED` and passes.

use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::AssertSqlSafe;
use laravel::db::{Connection, DatabaseManager, Migrations};
use laravel_database::db::migrations::MigrationsInternals;
use laravel_database::db::migrations::Migrator;
use spatie_permission::PermissionConfig;

laravel::db::migrations!(fn migrations = "database/migrations");

const PERMISSION_MIGRATION: &str = "2024_07_18_205049_create_permission_tables";

const TABLES: &[&str] = &[
    "roles",
    "permissions",
    "model_has_permissions",
    "model_has_roles",
    "role_has_permissions",
];

/// `(table, column)` pairs that hold ids and must be 64-bit integers.
const KEYS: &[(&str, &str)] = &[
    ("roles", "id"),
    ("permissions", "id"),
    ("model_has_permissions", "permission_id"),
    ("model_has_permissions", "model_id"),
    ("model_has_roles", "role_id"),
    ("model_has_roles", "model_id"),
    ("role_has_permissions", "permission_id"),
    ("role_has_permissions", "role_id"),
];

const CASES: usize = 3;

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

/// `(table, column, type)` of the five tables.
async fn columns(db: &Connection, postgres: bool) -> Vec<Vec<String>> {
    let list = TABLES.iter().map(|t| format!("'{t}'")).collect::<Vec<_>>().join(", ");
    let sql = if postgres {
        format!(
            "SELECT CAST(table_name AS TEXT), CAST(column_name AS TEXT), CAST(data_type AS TEXT) \
             FROM information_schema.columns WHERE table_schema = 'public' AND table_name IN ({list})"
        )
    } else {
        TABLES
            .iter()
            .map(|t| format!("SELECT '{t}', name, type FROM pragma_table_info('{t}')"))
            .collect::<Vec<_>>()
            .join(" UNION ALL ")
    };
    rows(db, &sql, 3).await
}

async fn check_case(db: &Connection, postgres: bool) -> Result<(), String> {
    let teams = laravel::config()
        .get::<PermissionConfig>()
        .map(|config| config.teams)
        .ok_or("PermissionConfig is not registered")?;
    if teams {
        return Err("PermissionConfig.teams must be false while the migration runs".into());
    }

    let all = migrations();
    let only: Vec<_> = all
        .by_name()
        .iter()
        .filter(|(name, _)| ***name == *PERMISSION_MIGRATION)
        .map(|(_, migration)| **migration)
        .collect();
    if only.len() != 1 {
        return Err(format!(
            "expected exactly one `{PERMISSION_MIGRATION}`, found {}",
            only.len()
        ));
    }
    let only = Migrations::__new(1, false, only);
    let ran = Migrator {
        connection: db.clone(),
        migrations: &only,
    }
    .migrate(|_| {})
    .await
    .map_err(|e| format!("permission migration failed: {e:?}"))?;
    if ran != 1 {
        return Err(format!("expected 1 migration to run, ran {ran}"));
    }

    let columns = columns(db, postgres).await;
    for table in TABLES {
        if !columns.iter().any(|c| c[0] == *table) {
            return Err(format!("table `{table}` is missing"));
        }
    }
    if let Some(c) = columns.iter().find(|c| c[1] == "team_id") {
        return Err(format!("`{}` must not have team_id", c[0]));
    }
    if columns
        .iter()
        .any(|c| c[0] == "model_has_roles" && c[1] == "created_at")
    {
        return Err("model_has_roles.created_at must not exist before the created_at migration".into());
    }
    for (table, column) in KEYS {
        let found = columns
            .iter()
            .find(|c| c[0] == *table && c[1] == *column)
            .ok_or_else(|| format!("{table}.{column} is missing"))?;
        let ty = found[2].to_ascii_lowercase();
        let ok = if postgres { ty == "bigint" } else { ty.contains("int") };
        if !ok {
            return Err(format!("{table}.{column} is `{ty}`, expected a 64-bit integer"));
        }
    }

    // Exactly the five permission tables: no other table of the library appears.
    let extra = if postgres {
        "SELECT CAST(table_name AS TEXT) FROM information_schema.tables WHERE table_schema = 'public' \
         AND table_name <> 'migrations' ORDER BY 1"
    } else {
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' \
         AND name <> 'migrations' ORDER BY 1"
    };
    let mut created: Vec<String> = rows(db, extra, 1).await.into_iter().map(|mut r| r.remove(0)).collect();
    created.sort();
    let mut expected: Vec<String> = TABLES.iter().map(|t| (*t).to_string()).collect();
    expected.sort();
    if created != expected {
        return Err(format!("tables created: {created:?}, expected {expected:?}"));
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
            ("DATABASE_URL", url),
            ("DB_CONNECTION", "primary"),
            ("JWT_SECRET", "permissions-p56-test-secret-0123456789"),
            ("APP_URL", "http://localhost"),
            ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
            ("PERMISSION_TEAMS", "false"),
        ])
        .create()
}

/// Runs the cases inside a booted application scope; `urls` yields one
/// database URL per case (the scope's own database is the first).
fn run(scope_url: String, postgres: bool, urls: Vec<String>) {
    let app = application(&scope_url);
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for (n, url) in urls.iter().enumerate() {
                let db = manager()
                    .connect(ConnectionConfig::new(url.clone()))
                    .expect("connection");
                if postgres {
                    for sql in ["DROP SCHEMA public CASCADE", "CREATE SCHEMA public"] {
                        db.query(sql).statement().await.expect("reset schema");
                    }
                }
                if let Err(message) = check_case(&db, postgres).await {
                    panic!(
                        "case {n} ({}) failed: {message}",
                        if postgres { "PostgreSQL" } else { "SQLite" }
                    );
                }
            }
        }));
}

// Feature: laranas-feature-proposals, Property 56: permission migration creates five BIGINT tables without team_id / pivot created_at
// Validates: Requirements 21.32
#[test]
fn sqlite_permission_migration_creates_five_tables() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p56");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let url = |name: String| {
        format!(
            "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
            dir.join(name).to_string_lossy().replace('\\', "/")
        )
    };
    let scope = url(format!("scope-{}.sqlite", uuid::Uuid::new_v4()));
    let urls = (0..CASES)
        .map(|_| url(format!("{}.sqlite", uuid::Uuid::new_v4())))
        .collect();
    run(scope, false, urls);
}

fn base_url() -> Option<String> {
    let from_env = ["P56_TEST_POSTGRES_URL", "MIGRATION_TEST_POSTGRES_URL"]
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
        format!("{server}/{name}_p56{suffix}"),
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

// Feature: laranas-feature-proposals, Property 56: permission migration creates five BIGINT tables without team_id / pivot created_at
// Validates: Requirements 21.32
#[test]
fn postgres_permission_migration_creates_five_tables() {
    let probe = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let Some(url) = probe.block_on(prepare_postgres()) else {
        return;
    };
    drop(probe);
    run(url.clone(), true, vec![url; CASES]);
}
