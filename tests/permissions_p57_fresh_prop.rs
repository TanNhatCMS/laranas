//! Property 57: a fresh install gets the complete permission schema, and index
//! and primary-key names are not constrained (requirement 21.33).
//!
//! For each driver (SQLite, PostgreSQL) the test runs every migration on an
//! empty temporary database and checks:
//! - the five tables exist with exactly the expected columns (name and logical
//!   type), including `model_has_roles.created_at` and no `team_id`;
//! - the foreign keys cascade on delete and `(name, guard_name)` is unique on
//!   `roles` and `permissions`; every table has a primary key, whatever its name;
//! - for generated scenarios, `assign_role`, `has_role`, `role_names` and
//!   `folder_permissions` behave correctly. These go through `permissions::*`
//!   only, so they work with whatever index and primary-key names the library
//!   generated.
//!
//! The test never writes to the permission tables with SQL. Databases are
//! temporary, never `laranas_test`:
//! - SQLite: a new file under `target/permissions-p57`.
//! - PostgreSQL: `<test database>_p57`, created through the `postgres`
//!   maintenance database and reset on every run. Without a reachable server
//!   the PostgreSQL test prints `SKIPPED` and returns.

use app::services::permissions;
use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::sqlx::AssertSqlSafe;
use laravel::db::{AnyConnection, DatabaseManager};
use laravel_database::db::migrations::Migrator;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};
use std::collections::BTreeSet;

laravel::db::migrations!(fn migrations = "database/migrations");

const CASES: u32 = 12;

const TABLES: &[&str] = &[
    "roles",
    "permissions",
    "model_has_permissions",
    "model_has_roles",
    "role_has_permissions",
];

/// `(table, column, logical type)`: `int`, `str` or `ts`.
const COLUMNS: &[(&str, &str, &str)] = &[
    ("roles", "id", "int"),
    ("roles", "name", "str"),
    ("roles", "guard_name", "str"),
    ("roles", "created_at", "ts"),
    ("roles", "updated_at", "ts"),
    ("permissions", "id", "int"),
    ("permissions", "name", "str"),
    ("permissions", "guard_name", "str"),
    ("permissions", "created_at", "ts"),
    ("permissions", "updated_at", "ts"),
    ("model_has_permissions", "permission_id", "int"),
    ("model_has_permissions", "model_type", "str"),
    ("model_has_permissions", "model_id", "int"),
    ("model_has_roles", "role_id", "int"),
    ("model_has_roles", "model_type", "str"),
    ("model_has_roles", "model_id", "int"),
    ("model_has_roles", "created_at", "ts"),
    ("role_has_permissions", "permission_id", "int"),
    ("role_has_permissions", "role_id", "int"),
];

/// `(table, column)` of every foreign key.
const FOREIGN_KEYS: &[(&str, &str)] = &[
    ("model_has_permissions", "permission_id"),
    ("model_has_roles", "role_id"),
    ("role_has_permissions", "permission_id"),
    ("role_has_permissions", "role_id"),
];

#[derive(Debug, Clone)]
struct Case {
    /// create, read, update, delete granted through the folder role.
    grants: [bool; 4],
    admin: bool,
}

fn cases() -> Vec<Case> {
    let strategy = (prop::array::uniform4(any::<bool>()), prop::bool::weighted(0.25))
        .prop_map(|(grants, admin)| Case { grants, admin });
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

async fn rows(db: &AnyConnection, sql: &str, columns: usize) -> Result<Vec<Vec<String>>, String> {
    let rows = db
        .query(AssertSqlSafe(sql.to_owned()))
        .use_write_connection()
        .select()
        .await
        .map_err(|e| format!("`{sql}` failed: {e:?}"))?;
    Ok(rows
        .iter()
        .map(|row| {
            (0..columns)
                .map(|i| row.try_get::<String>(i).expect("text column"))
                .collect()
        })
        .collect())
}

fn table_list() -> String {
    TABLES.iter().map(|t| format!("'{t}'")).collect::<Vec<_>>().join(", ")
}

fn category(sql_type: &str) -> &'static str {
    let t = sql_type.to_ascii_lowercase();
    if t.contains("time") || t.contains("date") {
        "ts"
    } else if t.contains("char") || t.contains("text") {
        "str"
    } else if t.contains("int") {
        "int"
    } else {
        "other"
    }
}

async fn check_columns(db: &AnyConnection, postgres: bool) -> Result<(), String> {
    let mut found = Vec::new();
    if postgres {
        found = rows(
            db,
            &format!(
                "SELECT CAST(table_name AS TEXT), CAST(column_name AS TEXT), CAST(data_type AS TEXT) \
                 FROM information_schema.columns WHERE table_schema = 'public' AND table_name IN ({})",
                table_list()
            ),
            3,
        )
        .await?;
    } else {
        for table in TABLES {
            for row in rows(
                db,
                &format!("SELECT '{table}', name, type FROM pragma_table_info('{table}')"),
                3,
            )
            .await?
            {
                found.push(row);
            }
        }
    }
    let actual: BTreeSet<(String, String, String)> = found
        .into_iter()
        .map(|r| (r[0].clone(), r[1].clone(), category(&r[2]).to_owned()))
        .collect();
    let expected: BTreeSet<(String, String, String)> = COLUMNS
        .iter()
        .map(|(t, c, k)| ((*t).to_owned(), (*c).to_owned(), (*k).to_owned()))
        .collect();
    if actual != expected {
        return Err(format!(
            "columns differ\n missing: {:?}\n unexpected: {:?}",
            expected.difference(&actual).collect::<Vec<_>>(),
            actual.difference(&expected).collect::<Vec<_>>()
        ));
    }
    Ok(())
}

async fn check_keys(db: &AnyConnection, postgres: bool) -> Result<(), String> {
    // (table, column, delete rule) of every foreign key.
    let mut fks: Vec<Vec<String>> = Vec::new();
    // (table, columns) of every unique, non-primary index.
    let mut uniques: Vec<(String, String, BTreeSet<String>)> = Vec::new();
    // Tables that have a primary key (any name).
    let mut with_pk: BTreeSet<String> = BTreeSet::new();

    if postgres {
        fks = rows(
            db,
            "SELECT CAST(tc.table_name AS TEXT), CAST(kcu.column_name AS TEXT), CAST(rc.delete_rule AS TEXT) \
             FROM information_schema.table_constraints tc \
             JOIN information_schema.key_column_usage kcu \
               ON kcu.constraint_name = tc.constraint_name AND kcu.constraint_schema = tc.constraint_schema \
             JOIN information_schema.referential_constraints rc \
               ON rc.constraint_name = tc.constraint_name AND rc.constraint_schema = tc.constraint_schema \
             WHERE tc.constraint_type = 'FOREIGN KEY' AND tc.table_schema = 'public' \
               AND tc.table_name IN ('model_has_permissions', 'model_has_roles', 'role_has_permissions')",
            3,
        )
        .await?;
        for row in rows(
            db,
            &format!(
                "SELECT CAST(t.relname AS TEXT), CAST(x.indexrelid AS TEXT), CAST(a.attname AS TEXT) \
                 FROM pg_index x JOIN pg_class t ON t.oid = x.indrelid \
                 JOIN pg_namespace n ON n.oid = t.relnamespace \
                 JOIN pg_attribute a ON a.attrelid = t.oid AND a.attnum = ANY(x.indkey) \
                 WHERE n.nspname = 'public' AND x.indisunique AND NOT x.indisprimary AND t.relname IN ({})",
                table_list()
            ),
            3,
        )
        .await?
        {
            push_unique(&mut uniques, &row);
        }
        for row in rows(
            db,
            &format!(
                "SELECT CAST(table_name AS TEXT) FROM information_schema.table_constraints \
                 WHERE table_schema = 'public' AND constraint_type = 'PRIMARY KEY' AND table_name IN ({})",
                table_list()
            ),
            1,
        )
        .await?
        {
            with_pk.insert(row[0].clone());
        }
    } else {
        for table in TABLES {
            fks.extend(
                rows(
                    db,
                    &format!("SELECT '{table}', \"from\", on_delete FROM pragma_foreign_key_list('{table}')"),
                    3,
                )
                .await?,
            );
            for row in rows(
                db,
                &format!(
                    "SELECT '{table}', l.name, i.name FROM pragma_index_list('{table}') l, \
                     pragma_index_info(l.name) i WHERE l.\"unique\" = 1 AND l.origin <> 'pk'"
                ),
                3,
            )
            .await?
            {
                push_unique(&mut uniques, &row);
            }
            if !rows(
                db,
                &format!("SELECT name FROM pragma_table_info('{table}') WHERE pk > 0"),
                1,
            )
            .await?
            .is_empty()
            {
                with_pk.insert((*table).to_owned());
            }
        }
    }

    let actual: BTreeSet<(String, String)> = fks.iter().map(|r| (r[0].clone(), r[1].clone())).collect();
    let expected: BTreeSet<(String, String)> = FOREIGN_KEYS
        .iter()
        .map(|(t, c)| ((*t).to_owned(), (*c).to_owned()))
        .collect();
    if actual != expected {
        return Err(format!("foreign keys differ: expected {expected:?}, got {actual:?}"));
    }
    if let Some(bad) = fks.iter().find(|r| !r[2].eq_ignore_ascii_case("CASCADE")) {
        return Err(format!("foreign key is not cascading: {bad:?}"));
    }

    let wanted: BTreeSet<String> = ["name", "guard_name"].iter().map(|s| (*s).to_owned()).collect();
    for table in ["roles", "permissions"] {
        if !uniques.iter().any(|(t, _, cols)| t == table && *cols == wanted) {
            return Err(format!("`{table}` lacks a unique (name, guard_name): {uniques:?}"));
        }
    }
    let all: BTreeSet<String> = TABLES.iter().map(|t| (*t).to_owned()).collect();
    if with_pk != all {
        return Err(format!("tables without a primary key: {:?}", all.difference(&with_pk)));
    }
    Ok(())
}

/// Groups `(table, index, column)` rows into one column set per index.
fn push_unique(uniques: &mut Vec<(String, String, BTreeSet<String>)>, row: &[String]) {
    match uniques.iter_mut().find(|(t, i, _)| *t == row[0] && *i == row[1]) {
        Some((_, _, cols)) => {
            cols.insert(row[2].clone());
        }
        None => uniques.push((row[0].clone(), row[1].clone(), BTreeSet::from([row[2].clone()]))),
    }
}

const NAMES: [&str; 4] = ["create", "read", "update", "delete"];

async fn check_behavior(n: usize, c: &Case) -> Result<(), String> {
    let e = |e: laravel::Error| format!("{e:?}");
    let user = 10_000 + n as u64;
    let other = 20_000 + n as u64;
    let folder = 100 + n as u64;
    let role = format!("Folder.{folder}.member");

    let role_id = permissions::ensure_role(&role).await.map_err(e)?;
    for (i, granted) in c.grants.iter().enumerate() {
        if *granted {
            let permission = permissions::ensure_permission(&format!("Folder.{folder}.{}", NAMES[i]))
                .await
                .map_err(e)?;
            permissions::give_permission_to_role(role_id, permission)
                .await
                .map_err(e)?;
        }
    }
    permissions::assign_role(user, &role).await.map_err(e)?;
    permissions::assign_role(user, &role).await.map_err(e)?;
    if c.admin {
        permissions::assign_role(user, "admin").await.map_err(e)?;
    }

    if !permissions::has_role(user, &role).await.map_err(e)? {
        return Err("assigned role is not reported by has_role".into());
    }
    if permissions::has_role(other, &role).await.map_err(e)? {
        return Err("a user without the role reports has_role".into());
    }
    if permissions::has_role(user, "admin").await.map_err(e)? != c.admin {
        return Err("has_role(admin) does not match the assignment".into());
    }
    let mut names = permissions::role_names(user).await.map_err(e)?;
    names.sort();
    let mut expected = vec![role.clone()];
    if c.admin {
        expected.push("admin".to_owned());
    }
    expected.sort();
    if names != expected {
        return Err(format!("role_names {names:?}, expected {expected:?}"));
    }

    let got = permissions::folder_permissions(user, folder).await.map_err(e)?;
    let want = if c.admin { [true; 4] } else { c.grants };
    if [got.create, got.read, got.update, got.delete] != want {
        return Err(format!("folder_permissions {got:?}, expected {want:?}"));
    }
    let none = permissions::folder_permissions(other, folder).await.map_err(e)?;
    if [none.create, none.read, none.update, none.delete] != [false; 4] {
        return Err(format!("a user without roles got folder permissions: {none:?}"));
    }

    permissions::remove_role(user, &role).await.map_err(e)?;
    if permissions::has_role(user, &role).await.map_err(e)? {
        return Err("remove_role left the role assigned".into());
    }
    Ok(())
}

async fn check(db: &AnyConnection, postgres: bool, cases: &[Case]) -> Result<(), String> {
    let ran = Migrator {
        connection: db.clone(),
        migrations: &migrations(),
    }
    .migrate(|_| {})
    .await
    .map_err(|e| format!("migrations failed: {e:?}"))?;
    if ran == 0 {
        return Err("no migration ran on the empty database".into());
    }
    check_columns(db, postgres).await?;
    check_keys(db, postgres).await?;
    for (n, c) in cases.iter().enumerate() {
        check_behavior(n, c).await.map_err(|m| format!("case {n} {c:?}: {m}"))?;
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
            ("JWT_SECRET", "permissions-p57-test-secret-0123456789"),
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
    let cases = cases();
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
            if let Err(message) = check(&db, postgres, &cases).await {
                panic!("{message}");
            }
        }));
}

// Feature: laranas-feature-proposals, Property 57: fresh install has the full permission schema, index and primary-key names unconstrained
/// **Validates: Requirements 21.33**
#[test]
fn sqlite_fresh_install_has_complete_schema_and_works() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p57");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    );
    run(url, false);
}

fn base_url() -> Option<String> {
    let from_env = ["P57_TEST_POSTGRES_URL", "MIGRATION_TEST_POSTGRES_URL"]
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
        format!("{server}/{name}_p57{suffix}"),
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

// Feature: laranas-feature-proposals, Property 57: fresh install has the full permission schema, index and primary-key names unconstrained
/// **Validates: Requirements 21.33**
#[test]
fn postgres_fresh_install_has_complete_schema_and_works() {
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
