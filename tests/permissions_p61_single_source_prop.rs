//! Property 61: the LaraNAS migration is the only source that creates the
//! permission tables (requirement 21.37).
//!
//! * `migrations()` has exactly one migration that creates the five tables.
//! * Only that migration file calls `spatie_permission::migrate`/`migrate_for`;
//!   `src/` and `database/` contain no other call and no embedded library list.
//! * Running every migration on a temporary SQLite DB creates each table once
//!   (no "already exists" error), and the `migrations` table lists only
//!   LaraNAS migration files.
//! * The booted app also runs the medialibrary package migrations: they are the
//!   only foreign rows in `migrations` and add only `media` and
//!   `temporary_uploads`, never a permission table.

use std::path::{Path, PathBuf};

use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::AssertSqlSafe;
use laravel::db::{Connection, DatabaseManager};
use laravel_database::db::migrations::MigrationsInternals;
use laravel_database::db::migrations::Migrator;

laravel::db::migrations!(fn migrations = "database/migrations");

const TABLES: &[&str] = &[
    "roles",
    "permissions",
    "model_has_permissions",
    "model_has_roles",
    "role_has_permissions",
];

const PERMISSION_MIGRATION: &str = "2024_07_18_205049_create_permission_tables";
/// Migrations registered by `spatie_medialibrary::service_provider()`.
const MEDIA_MIGRATIONS: &[&str] = &[
    "2026_11_30_000000_create_media_table",
    "2026_12_01_000001_create_temporary_uploads",
];
const MEDIA_TABLES: &[&str] = &["media", "temporary_uploads"];
const CASES: usize = 3;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).expect("read_dir").flatten() {
        let path = entry.path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Source lines without `//` comments.
fn code_lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .expect("read source")
        .lines()
        .map(|l| l.split("//").next().unwrap_or("").to_owned())
        .collect()
}

#[test]
fn only_the_laranas_migration_file_calls_the_library_migrate() {
    let mut files = Vec::new();
    rust_files(&root().join("src"), &mut files);
    rust_files(&root().join("database"), &mut files);
    let allowed = root()
        .join("database/migrations")
        .join(format!("{PERMISSION_MIGRATION}.rs"));

    let mut callers = Vec::new();
    let mut embedded = Vec::new();
    for file in &files {
        for line in code_lines(file) {
            let compact: String = line.split_whitespace().collect();
            let migrate_call = compact.contains("spatie_permission::migrate")
                || compact.contains("migrate_for")
                || (compact.contains("spatie_permission::{") && compact.contains("migrate"));
            if migrate_call && !callers.contains(file) {
                callers.push(file.clone());
            }
            if compact.contains("spatie_permission::migrations") || compact.contains("embedded_migrations") {
                embedded.push(file.clone());
            }
        }
    }
    assert_eq!(
        callers,
        vec![allowed],
        "only the LaraNAS migration may call the library migrate"
    );
    assert!(
        embedded.is_empty(),
        "embedded library migrations registered in: {embedded:?}"
    );

    // The app registers the library provider but only its own migration list.
    let app = code_lines(&root().join("src/app.rs")).join("\n");
    assert_eq!(app.matches(".with_migrations(").count(), 1);
    assert!(app.contains(".with_migrations(migrations())"));
}

#[test]
fn exactly_one_registered_migration_creates_the_permission_tables() {
    let all = migrations();
    let creating: Vec<&str> = all
        .by_name()
        .keys()
        .copied()
        .filter(|name| name.contains("permission"))
        .collect();
    assert_eq!(creating, vec![PERMISSION_MIGRATION]);

    // Every other migration file may mention the tables only if it does not create them.
    let mut files = Vec::new();
    rust_files(&root().join("database/migrations"), &mut files);
    for file in files {
        if file.file_stem().is_some_and(|s| s == PERMISSION_MIGRATION) {
            continue;
        }
        let source = code_lines(&file).join("\n");
        for table in TABLES {
            for needle in [format!("create(\"{table}\""), format!("create_table(\"{table}\"")] {
                assert!(!source.contains(&needle), "{file:?} creates `{table}`");
            }
        }
    }
}

async fn names(db: &Connection) -> Vec<String> {
    db.query(AssertSqlSafe("SELECT migration FROM migrations".to_owned()))
        .use_write_connection()
        .select()
        .await
        .expect("migrations rows")
        .iter()
        .map(|row| row.try_get::<String>(0).expect("text"))
        .collect()
}

async fn tables(db: &Connection) -> Vec<String> {
    let mut names: Vec<String> = db
        .query(AssertSqlSafe(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'".to_owned(),
        ))
        .use_write_connection()
        .select()
        .await
        .expect("sqlite_master rows")
        .iter()
        .map(|row| row.try_get::<String>(0).expect("text"))
        .collect();
    names.sort();
    names
}

/// The booted app database (the scope's default connection) differs from a
/// LaraNAS-only run only by the media package.
async fn check_app_database(laranas_tables: &[String]) {
    let known: Vec<&str> = migrations().by_name().keys().copied().collect();
    let recorded: Vec<String> = laravel::db::query!("SELECT migration FROM migrations")
        .select()
        .await
        .expect("migrations rows")
        .iter()
        .map(|row| row.try_get::<String>("migration").expect("text"))
        .collect();
    let foreign: Vec<&str> = recorded
        .iter()
        .map(String::as_str)
        .filter(|name| !known.contains(name))
        .collect();
    assert_eq!(foreign, MEDIA_MIGRATIONS, "only medialibrary migrations may be foreign");
    assert_eq!(recorded.iter().filter(|m| m.contains("permission")).count(), 1);
    let mut added: Vec<String> =
        laravel::db::query!("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
            .select()
            .await
            .expect("sqlite_master rows")
            .iter()
            .map(|row| row.try_get::<String>("name").expect("text"))
            // `refreshed_database` is the framework's `refresh_database` marker.
            .filter(|table| !laranas_tables.contains(table) && table != "refreshed_database")
            .collect();
    added.sort();
    assert_eq!(added, MEDIA_TABLES, "medialibrary may add only its own tables");
    for table in TABLES {
        assert!(!MEDIA_TABLES.contains(table));
    }
}
async fn run_cases() {
    let all = migrations();
    let total = all.by_name().len();
    let dir = root().join("target/permissions-p61");
    std::fs::create_dir_all(&dir).expect("temp dir");
    for n in 0..CASES {
        let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
        let url = format!(
            "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
            path.to_string_lossy().replace('\\', "/")
        );
        let db = DatabaseManager::new(&Database::default(), env!("CARGO_MANIFEST_DIR"))
            .connect(ConnectionConfig::new(url))
            .expect("sqlite connection");
        let ran = Migrator {
            connection: db.clone(),
            migrations: &all,
        }
        .migrate(|_| {})
        .await
        .unwrap_or_else(|e| panic!("case {n}: migrate failed (duplicate creation?): {e:?}"));
        assert_eq!(ran, total, "case {n}: every migration runs exactly once");

        for table in TABLES {
            assert!(
                db.schema().has_table(*table).await.expect("has_table"),
                "case {n}: `{table}` missing"
            );
        }
        let recorded = names(&db).await;
        let permission_rows = recorded.iter().filter(|m| m.contains("permission")).collect::<Vec<_>>();
        assert_eq!(permission_rows.len(), 1, "case {n}: {permission_rows:?}");
        let known: Vec<&str> = all.by_name().keys().copied().collect();
        for name in &recorded {
            assert!(
                known.contains(&name.as_str()),
                "case {n}: foreign migration `{name}` recorded"
            );
        }
        assert_eq!(recorded.len(), total);

        let again = Migrator {
            connection: db.clone(),
            migrations: &all,
        }
        .migrate(|_| {})
        .await
        .expect("second run");
        assert_eq!(again, 0, "case {n}: second run must apply nothing");
        if n == 0 {
            check_app_database(&tables(&db).await).await;
        }
        drop(db);
    }
}

// Feature: laranas-feature-proposals, Property 61: the LaraNAS migration is the only source that creates the permission tables
#[test]
fn full_migration_creates_each_permission_table_once() {
    let dir = root().join("target/permissions-p61");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let scope_db = dir.join(format!("scope-{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", scope_db.to_string_lossy().replace('\\', "/"));
    let app = app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "permissions-p61-test-secret-0123456789abcdef"),
            ("PERMISSION_TEAMS", "false"),
        ])
        .create();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || run_cases().await));
}
