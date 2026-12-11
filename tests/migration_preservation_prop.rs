//! Property test: the Drive Parity migrations do not change existing rows.
//!
//! Each case migrates a fresh database with the pre-existing migration set,
//! inserts rows into the pre-existing tables, applies every new migration
//! (every file after `LAST_EXISTING_MIGRATION`), and compares a snapshot of
//! those tables taken before and after.
//!
//! Databases:
//! - SQLite: always run (a temp file per case, enabled for tests through the
//!   `database-sqlite` feature in `[dev-dependencies]`).
//! - Postgres: run only when `MIGRATION_TEST_POSTGRES_URL` is set and the
//!   database name contains `test` (the schema `public` is dropped for every
//!   case). Otherwise the Postgres tests print `SKIPPED` and pass.
//!
//! Data: random rows (proptest, 100 cases) and a fixed demo-seed shaped data
//! set, each starting from an empty database. The "empty" case is a generated
//! set with zero rows.
//!
//! Inputs are generated up front with a proptest `TestRunner` and checked in
//! an async loop, so a failure prints the generated statements but is not
//! shrunk.

use std::collections::{BTreeMap, BTreeSet};

use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::AssertSqlSafe;
use laravel::db::{Connection, DatabaseManager, Migrations};
use laravel_database::db::migrations::MigrationsInternals;
use laravel_database::db::migrations::Migrator;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

laravel::db::migrations!(fn migrations = "database/migrations");

/// Last migration that existed before the Drive Parity work. Every
/// migration sorted after it is "new".
const LAST_EXISTING_MIGRATION: &str = "2026_12_03_100000_create_refresh_tokens_table";

const NEW_TABLES: &[&str] = &[
    "share_links",
    "file_versions",
    "file_stars",
    "comments",
    "comment_mentions",
    "activity_log",
    "upload_sessions",
    "upload_session_parts",
    "user_quotas",
    "shared_drives",
    "file_requests",
];

const CASES: u32 = 100;
const TS: &str = "2024-07-18 10:00:00";
const MODEL_TYPE: &str = "App\\Models\\User";

/// (table, columns). Property 1 tables.
const TABLES: &[(&str, &[&str])] = &[
    (
        "users",
        &[
            "id",
            "name",
            "username",
            "password",
            "remember_token",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "folders",
        &[
            "id",
            "name",
            "permission",
            "folder_id",
            "deleted_at",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "files",
        &[
            "id",
            "name",
            "path",
            "type",
            "size",
            "folder_id",
            "user_id",
            "deleted_at",
            "created_at",
            "updated_at",
        ],
    ),
    (
        "folder_shortcuts",
        &["id", "user_id", "folder_id", "created_at", "updated_at"],
    ),
    (
        "file_shortcuts",
        &["id", "user_id", "file_id", "created_at", "updated_at"],
    ),
    ("roles", &["id", "name", "guard_name", "created_at", "updated_at"]),
    ("permissions", &["id", "name", "guard_name", "created_at", "updated_at"]),
    ("model_has_roles", &["role_id", "model_type", "model_id", "created_at"]),
    ("model_has_permissions", &["permission_id", "model_type", "model_id"]),
    ("role_has_permissions", &["permission_id", "role_id"]),
];

// ---------------------------------------------------------------- data

#[derive(Debug, Clone)]
struct Params {
    users: usize,
    folders: usize,
    files: usize,
    roles: usize,
    permissions: usize,
    stems: Vec<String>,
    choices: Vec<u16>,
}

fn params() -> impl Strategy<Value = Params> {
    (
        0usize..5,
        0usize..7,
        0usize..9,
        0usize..6,
        0usize..6,
        proptest::collection::vec("[a-zA-Z0-9 ]{0,12}", 8),
        proptest::collection::vec(any::<u16>(), 64),
    )
        .prop_map(|(users, folders, files, roles, permissions, stems, choices)| Params {
            users,
            folders,
            files,
            roles,
            permissions,
            stems,
            choices,
        })
}

fn lit(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn opt(value: Option<i64>) -> String {
    value.map_or_else(|| "NULL".to_owned(), |v| v.to_string())
}

/// INSERT statements for the pre-existing tables, in foreign-key order.
fn statements(p: &Params) -> Vec<String> {
    let mut next = {
        let mut i = 0usize;
        move || {
            let value = p.choices[i % p.choices.len()] as usize;
            i += 1;
            value
        }
    };
    let stem = |i: usize| p.stems[i % p.stems.len()].clone();
    let mut out = Vec::new();

    for i in 1..=p.users {
        let remember = if next() % 2 == 0 {
            "NULL".to_owned()
        } else {
            lit(&stem(i + 1))
        };
        out.push(format!(
            "INSERT INTO users (id, name, username, password, remember_token, created_at, updated_at) \
             VALUES ({i}, {}, {}, {}, {remember}, '{TS}', '{TS}')",
            lit(&stem(i)),
            lit(&format!("user{i}")),
            lit(&format!("hash-{}", stem(i + 2))),
        ));
    }

    let perms = ["read", "create,read", "create,read,update,delete"];
    for i in 1..=p.folders {
        let parent = (i > 1 && next() % 3 != 0).then(|| 1 + (next() % (i - 1)) as i64);
        let deleted = if next() % 4 == 0 {
            format!("'{TS}'")
        } else {
            "NULL".to_owned()
        };
        out.push(format!(
            "INSERT INTO folders (id, name, permission, folder_id, deleted_at, created_at, updated_at) \
             VALUES ({i}, {}, {}, {}, {deleted}, '{TS}', '{TS}')",
            lit(&format!("{}-{i}", stem(i))),
            lit(perms[next() % perms.len()]),
            opt(parent),
        ));
    }

    let kinds = ["link", "document", "image", "video", "audio", "file"];
    let files = if p.users > 0 && p.folders > 0 { p.files } else { 0 };
    for i in 1..=files {
        let name = if next() % 5 == 0 {
            "NULL".to_owned()
        } else {
            lit(&format!("{}-{i}", stem(i)))
        };
        let deleted = if next() % 4 == 0 {
            format!("'{TS}'")
        } else {
            "NULL".to_owned()
        };
        out.push(format!(
            "INSERT INTO files (id, name, path, \"type\", size, folder_id, user_id, deleted_at, created_at, updated_at) \
             VALUES ({i}, {name}, {}, {}, {}, {}, {}, {deleted}, '{TS}', '{TS}')",
            lit(&format!("http://x/{}", stem(i + 3))),
            lit(kinds[next() % kinds.len()]),
            lit(&(next() % 100_000).to_string()),
            1 + next() % p.folders,
            1 + next() % p.users,
        ));
    }

    if p.users > 0 {
        let mut seen = BTreeSet::new();
        for _ in 0..p.folders {
            let (u, f) = (1 + next() % p.users, 1 + next() % p.folders);
            if seen.insert((u, f)) {
                out.push(format!(
                    "INSERT INTO folder_shortcuts (user_id, folder_id, created_at, updated_at) \
                     VALUES ({u}, {f}, '{TS}', '{TS}')"
                ));
            }
        }
        let mut seen = BTreeSet::new();
        for _ in 0..files {
            let (u, f) = (1 + next() % p.users, 1 + next() % files);
            if seen.insert((u, f)) {
                out.push(format!(
                    "INSERT INTO file_shortcuts (user_id, file_id, created_at, updated_at) \
                     VALUES ({u}, {f}, '{TS}', '{TS}')"
                ));
            }
        }
    }

    for i in 1..=p.roles {
        out.push(format!(
            "INSERT INTO roles (id, name, guard_name, created_at, updated_at) \
             VALUES ({i}, {}, 'api', '{TS}', '{TS}')",
            lit(&format!("Folder.{i}.{}", stem(i))),
        ));
    }
    for i in 1..=p.permissions {
        out.push(format!(
            "INSERT INTO permissions (id, name, guard_name, created_at, updated_at) \
             VALUES ({i}, {}, 'api', '{TS}', '{TS}')",
            lit(&format!("Folder.{i}.{}", stem(i + 4))),
        ));
    }

    if p.roles > 0 && p.users > 0 {
        let mut seen = BTreeSet::new();
        for _ in 0..p.roles * 2 {
            let (r, u) = (1 + next() % p.roles, 1 + next() % p.users);
            if seen.insert((r, u)) {
                out.push(format!(
                    "INSERT INTO model_has_roles (role_id, model_type, model_id, created_at) \
                     VALUES ({r}, {}, {u}, '{TS}')",
                    lit(MODEL_TYPE),
                ));
            }
        }
    }
    if p.permissions > 0 && p.users > 0 {
        let mut seen = BTreeSet::new();
        for _ in 0..p.permissions * 2 {
            let (pm, u) = (1 + next() % p.permissions, 1 + next() % p.users);
            if seen.insert((pm, u)) {
                out.push(format!(
                    "INSERT INTO model_has_permissions (permission_id, model_type, model_id) \
                     VALUES ({pm}, {}, {u})",
                    lit(MODEL_TYPE),
                ));
            }
        }
    }
    if p.roles > 0 && p.permissions > 0 {
        let mut seen = BTreeSet::new();
        for _ in 0..p.roles * 2 {
            let (pm, r) = (1 + next() % p.permissions, 1 + next() % p.roles);
            if seen.insert((pm, r)) {
                out.push(format!(
                    "INSERT INTO role_has_permissions (permission_id, role_id) VALUES ({pm}, {r})"
                ));
            }
        }
    }
    out
}

/// Data shaped like `laranas:db-seed --demo`: 4 users, 11 folders (Home +
/// Demo 1..10), 34 roles, 44 permissions and their pivots.
fn seeded_statements() -> Vec<String> {
    let mut out = Vec::new();
    for (i, username) in ["admin", "user1", "user2", "user3"].iter().enumerate() {
        out.push(format!(
            "INSERT INTO users (id, name, username, password, created_at, updated_at) \
             VALUES ({}, {}, {}, 'hashed-password', '{TS}', '{TS}')",
            i + 1,
            lit(&format!("Name {username}")),
            lit(username),
        ));
    }
    out.push(format!(
        "INSERT INTO folders (id, name, permission, folder_id, created_at, updated_at) \
         VALUES (1, 'Home', 'create,read,update,delete', NULL, '{TS}', '{TS}')"
    ));
    for i in 1..=10 {
        out.push(format!(
            "INSERT INTO folders (id, name, permission, folder_id, created_at, updated_at) \
             VALUES ({}, 'Demo {i}', 'create,read,update,delete', 1, '{TS}', '{TS}')",
            i + 1
        ));
    }
    // Role 1 = admin, then Folder.N.{admin,editor,viewer} (1 + 11 + 11 + 11 = 34).
    let mut roles = vec![("admin".to_owned(), 1)];
    for f in 1..=11 {
        for kind in ["admin", "editor", "viewer"] {
            roles.push((format!("Folder.{f}.{kind}"), f));
        }
    }
    for (i, (name, _)) in roles.iter().enumerate() {
        out.push(format!(
            "INSERT INTO roles (id, name, guard_name, created_at, updated_at) \
             VALUES ({}, {}, 'api', '{TS}', '{TS}')",
            i + 1,
            lit(name)
        ));
    }
    let mut perm_names = Vec::new();
    for f in 1..=11 {
        for kind in ["create", "read", "update", "delete"] {
            perm_names.push(format!("Folder.{f}.{kind}"));
        }
    }
    for (i, name) in perm_names.iter().enumerate() {
        out.push(format!(
            "INSERT INTO permissions (id, name, guard_name, created_at, updated_at) \
             VALUES ({}, {}, 'api', '{TS}', '{TS}')",
            i + 1,
            lit(name)
        ));
    }
    // Each Folder.N.admin gets all four Folder.N permissions.
    for f in 1..=11usize {
        let role_id = 1 + (f - 1) * 3 + 1;
        for k in 0..4usize {
            out.push(format!(
                "INSERT INTO role_has_permissions (permission_id, role_id) VALUES ({}, {role_id})",
                (f - 1) * 4 + k + 1
            ));
        }
    }
    // admin user: role admin + every Folder.N.admin; user1..3: one folder role each.
    out.push(format!(
        "INSERT INTO model_has_roles (role_id, model_type, model_id, created_at) \
         VALUES (1, {}, 1, '{TS}')",
        lit(MODEL_TYPE)
    ));
    for f in 1..=11usize {
        out.push(format!(
            "INSERT INTO model_has_roles (role_id, model_type, model_id, created_at) \
             VALUES ({}, {}, 1, '{TS}')",
            1 + (f - 1) * 3 + 1,
            lit(MODEL_TYPE)
        ));
    }
    for (user, folder, offset) in [(2, 2, 1), (3, 3, 2), (4, 4, 3)] {
        out.push(format!(
            "INSERT INTO model_has_roles (role_id, model_type, model_id, created_at) \
             VALUES ({}, {}, {user}, '{TS}')",
            1 + (folder - 1) * 3 + offset,
            lit(MODEL_TYPE)
        ));
    }
    // A few files and shortcuts so the seeded set covers every table.
    for i in 1..=3 {
        out.push(format!(
            "INSERT INTO files (id, name, path, \"type\", size, folder_id, user_id, created_at, updated_at) \
             VALUES ({i}, 'file-{i}.txt', 'p/{i}', 'document', '{}', {}, 1, '{TS}', '{TS}')",
            i * 1024,
            i + 1
        ));
    }
    out.push(format!(
        "INSERT INTO folder_shortcuts (user_id, folder_id, created_at, updated_at) VALUES (2, 3, '{TS}', '{TS}')"
    ));
    out.push(format!(
        "INSERT INTO file_shortcuts (user_id, file_id, created_at, updated_at) VALUES (2, 1, '{TS}', '{TS}')"
    ));
    out.push(format!(
        "INSERT INTO model_has_permissions (permission_id, model_type, model_id) VALUES (1, {}, 2)",
        lit(MODEL_TYPE)
    ));
    out
}

// ------------------------------------------------------------ database

type Snapshot = BTreeMap<&'static str, Vec<String>>;

async fn snapshot(db: &Connection) -> Snapshot {
    let mut out = Snapshot::new();
    for (table, columns) in TABLES {
        let select: Vec<String> = columns
            .iter()
            .enumerate()
            .map(|(i, c)| format!("COALESCE(CAST(\"{c}\" AS TEXT), '<NULL>') AS c{i}"))
            .collect();
        let rows = db
            .query(AssertSqlSafe(format!("SELECT {} FROM {table}", select.join(", "))))
            .use_write_connection()
            .select()
            .await
            .unwrap_or_else(|e| panic!("snapshot of `{table}` failed: {e:?}"));
        let mut lines: Vec<String> = rows
            .iter()
            .map(|row| {
                (0..columns.len())
                    .map(|i| row.try_get::<String>(i).expect("text column"))
                    .collect::<Vec<_>>()
                    .join("|")
            })
            .collect();
        lines.sort();
        out.insert(table, lines);
    }
    out
}

fn split(all: &Migrations) -> (Migrations, Migrations) {
    let (mut old, mut new) = (Vec::new(), Vec::new());
    for (name, migration) in all.by_name() {
        if name > LAST_EXISTING_MIGRATION {
            new.push(*migration);
        } else {
            old.push(*migration);
        }
    }
    assert!(
        new.len() >= NEW_TABLES.len(),
        "expected the new migration files to be registered"
    );
    (Migrations::__new(1, false, old), Migrations::__new(2, false, new))
}

async fn check_case(db: &Connection, all: &Migrations, statements: &[String]) -> Result<(), String> {
    let (old, _) = split(all);
    let before_migrator = Migrator {
        connection: db.clone(),
        migrations: &old,
    };
    before_migrator
        .migrate(|_| {})
        .await
        .map_err(|e| format!("old migrations failed: {e:?}"))?;

    // Existing databases already have `model_has_roles.created_at` (the old
    // hand-written migration created it); the library schema built by the
    // 2024_07_18 migration does not, and a later forward-only migration adds
    // it. Restore the legacy shape so the seeded rows model an existing DB.
    let has_created_at = db
        .schema()
        .has_column("model_has_roles", "created_at")
        .await
        .map_err(|e| format!("{e:?}"))?;
    if !has_created_at {
        db.query("ALTER TABLE model_has_roles ADD COLUMN created_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP")
            .statement()
            .await
            .map_err(|e| format!("legacy created_at column failed: {e:?}"))?;
    }

    for sql in statements {
        db.query(AssertSqlSafe(sql.clone()))
            .statement()
            .await
            .map_err(|e| format!("seed failed: {sql}: {e:?}"))?;
    }
    let before = snapshot(db).await;

    let migrator = Migrator {
        connection: db.clone(),
        migrations: all,
    };
    let ran = migrator
        .migrate(|_| {})
        .await
        .map_err(|e| format!("new migrations failed: {e:?}"))?;
    if ran < NEW_TABLES.len() {
        return Err(format!("only {ran} new migrations ran"));
    }
    for table in NEW_TABLES {
        let exists = db.schema().has_table(*table).await.map_err(|e| format!("{e:?}"))?;
        if !exists {
            return Err(format!("new table `{table}` was not created"));
        }
    }

    let after = snapshot(db).await;
    if before != after {
        for (table, rows) in &before {
            if after[table] != *rows {
                return Err(format!(
                    "table `{table}` changed\n before: {rows:?}\n after:  {:?}",
                    after[table]
                ));
            }
        }
    }
    Ok(())
}

/// A standalone manager: the test needs no booted application (and so no
/// default Postgres database), only a connection it opens itself.
fn manager() -> DatabaseManager {
    DatabaseManager::new(&Database::default(), env!("CARGO_MANIFEST_DIR"))
}

fn generated_cases() -> Vec<Vec<String>> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = params();
    let mut cases: Vec<Vec<String>> = (0..CASES)
        .map(|_| statements(&strategy.new_tree(&mut runner).expect("generate").current()))
        .collect();
    // Explicit empty database as case 0.
    cases[0] = Vec::new();
    cases
}

// Feature: laranas-drive-parity, Property 1: New migrations preserve existing rows
async fn run_sqlite(cases: Vec<Vec<String>>) {
    let all = migrations();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/migration-preservation");
    std::fs::create_dir_all(&dir).expect("temp dir");
    for (n, statements) in cases.iter().enumerate() {
        let file = format!("{}.sqlite", uuid::Uuid::new_v4());
        let path = dir.join(&file);
        let url = format!(
            "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
            path.to_string_lossy().replace('\\', "/")
        );
        let db = manager()
            .connect(ConnectionConfig::new(url))
            .expect("sqlite connection");
        let result = check_case(&db, &all, statements).await;
        drop(db);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
        if let Err(message) = result {
            panic!("SQLite case {n} failed: {message}\nstatements: {statements:#?}");
        }
    }
}

fn postgres_url() -> Option<String> {
    let url = std::env::var("MIGRATION_TEST_POSTGRES_URL").ok()?;
    let name = url.rsplit('/').next()?.split('?').next()?.to_ascii_lowercase();
    if !name.contains("test") {
        eprintln!("SKIPPED Postgres: database name in MIGRATION_TEST_POSTGRES_URL must contain `test`");
        return None;
    }
    Some(url)
}

// Feature: laranas-drive-parity, Property 1: New migrations preserve existing rows
async fn run_postgres(cases: Vec<Vec<String>>) {
    let Some(url) = postgres_url() else {
        eprintln!("SKIPPED Postgres: MIGRATION_TEST_POSTGRES_URL is not set to a test database");
        return;
    };
    let all = migrations();
    let db = match manager().connect(ConnectionConfig::new(url)) {
        Ok(db) => db,
        Err(e) => {
            eprintln!("SKIPPED Postgres: cannot create connection: {e:?}");
            return;
        }
    };
    if db.query("SELECT 1").select().await.is_err() {
        eprintln!("SKIPPED Postgres: server is not reachable");
        return;
    }
    for (n, statements) in cases.iter().enumerate() {
        db.query("DROP SCHEMA public CASCADE")
            .statement()
            .await
            .expect("drop schema");
        db.query("CREATE SCHEMA public")
            .statement()
            .await
            .expect("create schema");
        if let Err(message) = check_case(&db, &all, statements).await {
            panic!("Postgres case {n} failed: {message}\nstatements: {statements:#?}");
        }
    }
}

/// The 2024_07_18 migration calls `spatie_permission::migrate`, which reads
/// `PermissionConfig` from the application config, so every case runs inside
/// a booted application scope (`PERMISSION_TEAMS=false`, spatie provider
/// registered by `app::testing::configure()`). The scope's own database is a
/// throwaway SQLite file that is never queried; the cases use their own
/// connections.
fn in_application<F>(run: F)
where
    F: AsyncFnOnce(),
{
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/migration-preservation");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let scope_db = dir.join(format!("scope-{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", scope_db.to_string_lossy().replace('\\', "/"));
    let app = app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "migration-preservation-test-secret-0123456789"),
            ("PERMISSION_TEAMS", "false"),
        ])
        .create();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || run().await));
}

#[test]
fn sqlite_random_rows_are_preserved() {
    let cases = generated_cases();
    in_application(async || run_sqlite(cases).await);
}

#[test]
fn sqlite_seeded_rows_are_preserved() {
    in_application(async || run_sqlite(vec![seeded_statements()]).await);
}

#[test]
fn postgres_random_rows_are_preserved() {
    let cases = generated_cases();
    in_application(async || run_postgres(cases).await);
}

#[test]
fn postgres_seeded_rows_are_preserved() {
    in_application(async || run_postgres(vec![seeded_statements()]).await);
}
