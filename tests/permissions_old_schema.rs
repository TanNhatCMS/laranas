//! Existing databases keep working with the permission library (requirements
//! 21.36, 21.39, 21.41).
//!
//! An existing database was built by the old hand-written
//! `2024_07_18_205049_create_permission_tables` migration. The migrator only
//! compares migration names, so the rewritten body never runs on it. Each test
//! builds that old schema (`legacy_permission_tables`), records every old
//! migration in `migrations`, seeds role/permission/pivot rows, runs `migrate`
//! with the new code and checks that:
//! - no table is recreated (table ids, indexes and primary keys are the same);
//! - the seeded rows are intact;
//! - `migrations` gains no row for `2024_07_18_205049` and exactly one row for
//!   the `created_at` migration, which changes nothing;
//! - `has_role`, `has_permission` (`check_permission_to`), `assign_role` and
//!   `roles_with_created_at` work on the library backend.
//!
//! Every test uses its own temporary database, never `laranas_test`:
//! - SQLite: a new file under `target/permissions-old-schema`.
//! - PostgreSQL: the database `<test database>_oldschema`, created through the
//!   `postgres` maintenance database and reset (`DROP SCHEMA public CASCADE`)
//!   on every run. The URL comes from `OLD_SCHEMA_TEST_POSTGRES_URL`,
//!   `MIGRATION_TEST_POSTGRES_URL` or `DATABASE_URL` in `.env.testing`; its
//!   database name must contain `test`. Without a reachable server the
//!   PostgreSQL test prints `SKIPPED` and returns.
//!
//! The `INSERT`s below write the five permission tables directly. This file is
//! the fixture exception of requirement 21.11 (like `migration_preservation_prop.rs`):
//! the rows must exist before the library does, as in a database from the old app.

use app::services::permissions;
use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::AssertSqlSafe;
use laravel::db::{Connection, DatabaseManager, Migrations, Transaction};
use laravel_database::db::migrations::MigrationsInternals;
use laravel_database::db::migrations::Migrator;

laravel::db::migrations!(fn migrations = "database/migrations");

const PERMISSION_MIGRATION: &str = "2024_07_18_205049_create_permission_tables";
const CREATED_AT_MIGRATION: &str = "2026_12_06_000200_add_created_at_to_model_has_roles_table";
/// Later migrations that read or reference the permission tables: an old database runs them with the new code.
const NEEDS_PERMISSION_TABLES: [&str; 2] = [
    "2026_12_30_000200_convert_folder_roles_to_access_grants",
    "2026_12_30_000300_create_access_expirations_table",
];

const TABLES: &[&str] = &[
    "roles",
    "permissions",
    "model_has_permissions",
    "model_has_roles",
    "role_has_permissions",
];

const TS: &str = "2024-07-18 10:00:00";
const MODEL_TYPE: &str = "App\\Models\\User";

/// The old hand-written DDL of the five permission tables, copied from the
/// body of `2024_07_18_205049_create_permission_tables` before the library
/// replaced it (`created_at` on `model_has_roles`, old index and key names).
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

/// Users 7 and 8 get roles/permissions; user 9 has nothing.
fn fixture_statements() -> Vec<String> {
    let mut out = Vec::new();
    for role in ["admin", "Folder.2.admin", "Folder.3.viewer"] {
        out.push(format!(
            "INSERT INTO roles (name, guard_name, created_at, updated_at) VALUES ('{role}', 'api', '{TS}', '{TS}')"
        ));
    }
    for permission in ["Folder.2.read", "Folder.2.update", "Folder.3.read"] {
        out.push(format!(
            "INSERT INTO permissions (name, guard_name, created_at, updated_at) \
             VALUES ('{permission}', 'api', '{TS}', '{TS}')"
        ));
    }
    for (role, permission) in [
        ("Folder.2.admin", "Folder.2.read"),
        ("Folder.2.admin", "Folder.2.update"),
        ("Folder.3.viewer", "Folder.3.read"),
    ] {
        out.push(format!(
            "INSERT INTO role_has_permissions (permission_id, role_id) \
             SELECT p.id, r.id FROM permissions p, roles r WHERE p.name = '{permission}' AND r.name = '{role}'"
        ));
    }
    for (user, role, ts) in [
        (7, "admin", "2024-07-18 10:00:01"),
        (7, "Folder.2.admin", "2024-07-18 10:00:02"),
        (8, "Folder.3.viewer", "2024-07-18 10:00:03"),
    ] {
        out.push(format!(
            "INSERT INTO model_has_roles (role_id, model_type, model_id, created_at) \
             SELECT id, '{MODEL_TYPE}', {user}, '{ts}' FROM roles WHERE name = '{role}'"
        ));
    }
    out.push(format!(
        "INSERT INTO model_has_permissions (permission_id, model_type, model_id) \
         SELECT id, '{MODEL_TYPE}', 8 FROM permissions WHERE name = 'Folder.2.read'"
    ));
    out
}

/// Text rows of `sql`; every selected column must already be text.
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

/// Seeded rows, with ids replaced by names so the result does not depend on ids.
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

async fn migration_names(db: &Connection) -> Vec<String> {
    let mut names: Vec<String> = rows(db, "SELECT migration, CAST(batch AS TEXT) FROM migrations", 2)
        .await
        .into_iter()
        .map(|row| row[0].clone())
        .collect();
    names.sort();
    names
}

/// Every migration except the `created_at` one and those that need the tables is "old" (the permission
/// migration is recorded by hand, its tables come from the legacy DDL).
fn old_migrations(all: &Migrations) -> Migrations {
    let old = all
        .by_name()
        .into_iter()
        .filter(|(name, _)| {
            *name != CREATED_AT_MIGRATION && *name != PERMISSION_MIGRATION && !NEEDS_PERMISSION_TABLES.contains(name)
        })
        .map(|(_, migration)| *migration)
        .collect();
    Migrations::__new(1, false, old)
}

async fn check(db: &Connection, postgres: bool) -> Result<(), String> {
    let all = migrations();
    assert!(
        all.by_name().contains_key(CREATED_AT_MIGRATION) && all.by_name().contains_key(PERMISSION_MIGRATION),
        "both permission migrations must be registered"
    );

    // Old database: other migrations, the hand-written permission tables, and
    // the permission migration recorded as already run.
    must(
        Migrator {
            connection: db.clone(),
            migrations: &old_migrations(&all),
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
    for sql in fixture_statements() {
        must(db.query(AssertSqlSafe(sql.clone())).statement().await, &sql)?;
    }

    let schema_before = schema_snapshot(db, postgres).await;
    let data_before = data_snapshot(db).await;
    let names_before = migration_names(db).await;
    let joined = schema_before.iter().flatten().cloned().collect::<Vec<_>>().join("\n");
    for legacy_name in [
        "model_has_roles_model_id_model_type_index",
        "model_has_permissions_model_id_model_type_index",
    ] {
        if !joined.contains(legacy_name) {
            return Err(format!("legacy fixture lacks `{legacy_name}`"));
        }
    }
    if postgres && !joined.contains("PRIMARY KEY") {
        return Err("legacy fixture has no primary key constraint".into());
    }
    if data_before.len() != 3 + 3 + 3 + 3 + 1 {
        return Err(format!("unexpected fixture size: {data_before:?}"));
    }
    if names_before.iter().any(|n| n == CREATED_AT_MIGRATION) || !names_before.iter().any(|n| n == PERMISSION_MIGRATION)
    {
        return Err(format!("unexpected recorded migrations: {names_before:?}"));
    }

    // New code.
    let ran = must(
        Migrator {
            connection: db.clone(),
            migrations: &all,
        }
        .migrate(|_| {})
        .await,
        "new migrations",
    )?;
    if ran != 1 + NEEDS_PERMISSION_TABLES.len() {
        return Err(format!(
            "expected only the created_at migration and the later ones that need the tables, ran {ran}"
        ));
    }

    let schema_after = schema_snapshot(db, postgres).await;
    if schema_before != schema_after {
        return Err(format!(
            "schema changed (a table was recreated or altered)\n before: {schema_before:#?}\n after: {schema_after:#?}"
        ));
    }
    let data_after = data_snapshot(db).await;
    if data_before != data_after {
        return Err(format!(
            "seeded data changed\n before: {data_before:#?}\n after: {data_after:#?}"
        ));
    }

    let names_after = migration_names(db).await;
    let count = |names: &[String], wanted: &str| names.iter().filter(|n| *n == wanted).count();
    if count(&names_after, PERMISSION_MIGRATION) != 1 || count(&names_before, PERMISSION_MIGRATION) != 1 {
        return Err(format!(
            "`{PERMISSION_MIGRATION}` must keep exactly one row: {names_after:?}"
        ));
    }
    if count(&names_after, CREATED_AT_MIGRATION) != 1 {
        return Err(format!("expected one `{CREATED_AT_MIGRATION}` row: {names_after:?}"));
    }
    if names_after.len() != names_before.len() + 1 + NEEDS_PERMISSION_TABLES.len() {
        return Err(format!(
            "expected one new migrations row per migration that ran: {names_before:?} -> {names_after:?}"
        ));
    }
    Ok(())
}

/// Library backend on the migrated old database (the application's default
/// connection points at it).
async fn check_library() -> Result<(), String> {
    let mut failures = Vec::new();
    let mut expect = |condition: bool, what: &str| {
        if !condition {
            failures.push(what.to_owned());
        }
    };
    macro_rules! ok {
        ($call:expr) => {
            must($call.await, stringify!($call))?
        };
    }

    expect(ok!(permissions::has_role(7, "admin")), "user 7 has role admin");
    expect(
        ok!(permissions::has_role(7, "Folder.2.admin")),
        "user 7 has Folder.2.admin",
    );
    expect(!ok!(permissions::has_role(8, "admin")), "user 8 is not admin");
    expect(!ok!(permissions::has_role(9, "admin")), "user 9 is not admin");

    expect(
        ok!(permissions::has_permission(7, "Folder.2.update")),
        "user 7 gets Folder.2.update through its role",
    );
    expect(
        ok!(permissions::has_permission(8, "Folder.3.read")),
        "user 8 gets Folder.3.read through its role",
    );
    expect(
        ok!(permissions::has_permission(8, "Folder.2.read")),
        "user 8 has the direct permission Folder.2.read",
    );
    expect(
        !ok!(permissions::has_permission(8, "Folder.2.update")),
        "user 8 lacks Folder.2.update",
    );
    expect(
        !ok!(permissions::has_permission(9, "Folder.2.read")),
        "user 9 lacks Folder.2.read",
    );

    let roles = ok!(permissions::roles_with_created_at(7));
    let mut names: Vec<_> = roles.iter().map(|(name, _)| name.as_str()).collect();
    names.sort_unstable();
    expect(
        names == ["Folder.2.admin", "admin"],
        "roles_with_created_at lists both roles of user 7",
    );
    expect(
        roles
            .iter()
            .all(|(_, at)| at.is_some_and(|at| format!("{at:?}").contains("2024"))),
        "roles_with_created_at keeps the old created_at values",
    );

    ok!(permissions::assign_role(9, "manager"));
    ok!(permissions::assign_role(9, "manager"));
    expect(
        ok!(permissions::role_names(9)) == ["manager"],
        "assign_role gives user 9 exactly one manager role",
    );
    let assigned = ok!(permissions::roles_with_created_at(9));
    expect(
        assigned.len() == 1 && assigned[0].0 == "manager" && assigned[0].1.is_some(),
        "assign_role writes a non-null created_at",
    );
    ok!(permissions::remove_role(9, "manager"));
    expect(
        ok!(permissions::role_names(9)).is_empty(),
        "remove_role clears the new assignment",
    );

    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

fn manager() -> DatabaseManager {
    DatabaseManager::new(&Database::default(), env!("CARGO_MANIFEST_DIR"))
}

/// An application on the library backend whose default connection is `url`.
/// No `refresh_database`: the test builds the database itself.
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
            ("JWT_SECRET", "permissions-old-schema-test-secret-0123456789"),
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
            if let Err(message) = check_library().await {
                panic!("library backend: {message}");
            }
        }));
}

#[test]
fn sqlite_old_schema_is_kept_and_works_with_the_library() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-old-schema");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    );
    run(url, false);
}

fn base_url() -> Option<String> {
    let from_env = ["OLD_SCHEMA_TEST_POSTGRES_URL", "MIGRATION_TEST_POSTGRES_URL"]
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
        format!("{server}/{name}_oldschema{suffix}"),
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

#[test]
fn postgres_old_schema_is_kept_and_works_with_the_library() {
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
