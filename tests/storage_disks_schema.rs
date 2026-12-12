//! Schema and seed migration of the Storage_Disk tables
//! (`2026_12_10_000100` .. `000500`) on a temporary SQLite file.
//!
//! The old data (`users`, `folders`, `files`) is inserted after the migrations
//! that precede the seed and compared before and after the remaining ones.

use std::collections::BTreeMap;

use laravel::db::AssertSqlSafe;
use laravel::db::{Connection, Migrations};
use laravel_database::db::migrations::MigrationsInternals;
use laravel_database::db::migrations::Migrator;

laravel::db::migrations!(fn migrations = "database/migrations");

const SEED_MIGRATION: &str = "2026_12_10_000200_seed_default_storage_disk";
/// First migration after the Storage_Disk ones (`000200..000500`); later migrations are not part of this test.
const AFTER_STORAGE_DISK_MIGRATIONS: &str = "2026_12_10_000600";
const TS: &str = "2024-07-18 10:00:00";
const S3_SECRET: &str = "schema-test-super-secret";

fn split(all: &Migrations) -> (Migrations, Migrations) {
    let (mut old, mut new) = (Vec::new(), Vec::new());
    for (name, migration) in all.by_name() {
        if *name < *SEED_MIGRATION {
            old.push(*migration);
        } else if *name < *AFTER_STORAGE_DISK_MIGRATIONS {
            new.push(*migration);
        }
    }
    assert_eq!(new.len(), 4, "migrations 000200..000500 must be registered");
    (Migrations::__new(1, false, old), Migrations::__new(2, false, new))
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

/// `name -> notnull` of a table.
async fn columns(db: &Connection, table: &str) -> BTreeMap<String, bool> {
    rows(
        db,
        &format!("SELECT name, CAST(\"notnull\" AS TEXT) FROM pragma_table_info('{table}')"),
        2,
    )
    .await
    .into_iter()
    .map(|r| (r[0].clone(), r[1] == "1"))
    .collect()
}

/// `(from, table, on_delete)` of every foreign key of a table.
async fn foreign_keys(db: &Connection, table: &str) -> Vec<(String, String, String)> {
    let mut out: Vec<_> = rows(
        db,
        &format!("SELECT \"from\", \"table\", UPPER(on_delete) FROM pragma_foreign_key_list('{table}')"),
        3,
    )
    .await
    .into_iter()
    .map(|r| (r[0].clone(), r[1].clone(), r[2].clone()))
    .collect();
    out.sort();
    out
}

fn fk(from: &str, table: &str, on_delete: &str) -> (String, String, String) {
    (from.to_owned(), table.to_owned(), on_delete.to_owned())
}

async fn assert_columns(db: &Connection, table: &str, expected: &[(&str, bool)]) {
    let actual = columns(db, table).await;
    for (name, notnull) in expected {
        let actual_notnull = actual
            .get(*name)
            .unwrap_or_else(|| panic!("`{table}.{name}` is missing: {actual:?}"));
        assert_eq!(actual_notnull, notnull, "`{table}.{name}` NOT NULL");
    }
}

async fn insert_fixture(db: &Connection) {
    let statements = [
        format!(
            "INSERT INTO users (id, name, username, password, created_at, updated_at) \
             VALUES (1, 'Admin', 'admin', 'hash', '{TS}', '{TS}')"
        ),
        format!(
            "INSERT INTO folders (id, name, permission, folder_id, created_at, updated_at) \
             VALUES (1, 'Home', 'read', NULL, '{TS}', '{TS}'), (2, 'Docs', 'read', 1, '{TS}', '{TS}')"
        ),
        format!(
            "INSERT INTO files (id, name, path, \"type\", size, folder_id, user_id, created_at, updated_at) \
             VALUES (1, 'a.txt', 'p/a', 'document', '10', 1, 1, '{TS}', '{TS}'), \
                    (2, NULL, 'p/b', 'image', '20', 2, 1, '{TS}', '{TS}')"
        ),
    ];
    for sql in statements {
        db.query(AssertSqlSafe(sql.clone()))
            .statement()
            .await
            .unwrap_or_else(|e| panic!("fixture `{sql}` failed: {e:?}"));
    }
}

const OLD_DATA: [(&str, &[&str]); 3] = [
    (
        "users",
        &["id", "name", "username", "password", "created_at", "updated_at"],
    ),
    (
        "folders",
        &["id", "name", "permission", "folder_id", "created_at", "updated_at"],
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
            "created_at",
            "updated_at",
        ],
    ),
];

async fn old_data(db: &Connection) -> Vec<Vec<Vec<String>>> {
    let mut out = Vec::new();
    for (table, cols) in OLD_DATA {
        let select: Vec<String> = cols
            .iter()
            .map(|c| format!("COALESCE(CAST(\"{c}\" AS TEXT), '<NULL>')"))
            .collect();
        let sql = format!("SELECT {} FROM {table} ORDER BY id", select.join(", "));
        out.push(rows(db, &sql, cols.len()).await);
    }
    out
}

async fn file_disk_ids(db: &Connection) -> Vec<String> {
    rows(
        db,
        "SELECT COALESCE(CAST(disk_id AS TEXT), '<NULL>') FROM files ORDER BY id",
        1,
    )
    .await
    .into_iter()
    .map(|r| r[0].clone())
    .collect()
}

fn is_true(value: &str) -> bool {
    matches!(value, "1" | "true")
}

async fn run(expected_driver: &str, secret: Option<&str>) {
    let all = migrations();
    let (old, new) = split(&all);
    let db = laravel::db::default_connection().expect("default connection");

    Migrator {
        connection: db.clone(),
        migrations: &old,
    }
    .migrate(|_| {})
    .await
    .expect("old migrations");
    insert_fixture(&db).await;
    let before = old_data(&db).await;
    assert_eq!(before[2].len(), 2, "fixture files");

    let ran = Migrator {
        connection: db.clone(),
        migrations: &new,
    }
    .migrate(|_| {})
    .await
    .expect("new migrations");
    assert_eq!(ran, 4);

    // Seed: exactly one Default_Disk, old data unchanged (Req 1.2, 7.6).
    let disks = rows(
        &db,
        "SELECT driver, CAST(is_default AS TEXT), CAST(is_enabled AS TEXT), \
         CAST(read_only AS TEXT), health_status, CAST(config AS TEXT) FROM storage_disks",
        6,
    )
    .await;
    assert_eq!(disks.len(), 1, "exactly one Default_Disk: {disks:?}");
    let disk = &disks[0];
    assert_eq!(disk[0], expected_driver);
    assert!(is_true(&disk[1]), "is_default: {}", disk[1]);
    assert!(is_true(&disk[2]), "is_enabled: {}", disk[2]);
    assert!(!is_true(&disk[3]), "read_only: {}", disk[3]);
    assert_eq!(disk[4], "online");
    if let Some(secret) = secret {
        assert!(!disk[5].contains(secret), "S3 secret written to the DB: {}", disk[5]);
    }
    assert_eq!(old_data(&db).await, before, "old data changed");
    assert_eq!(file_disk_ids(&db).await, ["<NULL>", "<NULL>"]);

    // Schema (Req 1.1, 4.1, 5.2).
    assert_columns(
        &db,
        "storage_disks",
        &[
            ("id", true),
            ("name", true),
            ("driver", true),
            ("config", true),
            ("is_default", true),
            ("is_enabled", true),
            ("read_only", true),
            ("health_status", true),
            ("health_message", false),
            ("health_checked_at", false),
            ("created_at", false),
            ("updated_at", false),
        ],
    )
    .await;

    assert_columns(
        &db,
        "disk_migrations",
        &[
            ("source_disk_id", true),
            ("target_disk_id", true),
            ("status", true),
            ("total_files", true),
            ("moved_files", true),
            ("failed_files", true),
            ("bytes_moved", true),
            ("started_at", false),
            ("finished_at", false),
        ],
    )
    .await;
    let fks: Vec<_> = foreign_keys(&db, "disk_migrations")
        .await
        .into_iter()
        .map(|(from, table, _)| (from, table))
        .collect();
    assert_eq!(
        fks,
        [
            ("source_disk_id".to_owned(), "storage_disks".to_owned()),
            ("target_disk_id".to_owned(), "storage_disks".to_owned()),
        ]
    );

    assert_columns(
        &db,
        "placement_rules",
        &[("folder_id", false), ("shared_drive_id", false), ("disk_id", true)],
    )
    .await;
    let fks = foreign_keys(&db, "placement_rules").await;
    assert!(fks.contains(&fk("folder_id", "folders", "CASCADE")), "{fks:?}");
    assert!(
        fks.contains(&fk("shared_drive_id", "shared_drives", "CASCADE")),
        "{fks:?}"
    );
    assert!(
        fks.iter().any(|f| f.0 == "disk_id" && f.1 == "storage_disks"),
        "{fks:?}"
    );

    assert_columns(&db, "files", &[("disk_id", false)]).await;
    let fks = foreign_keys(&db, "files").await;
    assert!(fks.contains(&fk("disk_id", "storage_disks", "SET NULL")), "{fks:?}");

    // Deleting the disk nulls `files.disk_id` instead of deleting the file.
    db.query("PRAGMA foreign_keys = ON")
        .statement()
        .await
        .expect("enable foreign keys");
    db.query("UPDATE files SET disk_id = (SELECT id FROM storage_disks) WHERE id = 1")
        .statement()
        .await
        .expect("assign disk");
    assert_ne!(file_disk_ids(&db).await[0], "<NULL>");
    db.query("DELETE FROM storage_disks")
        .statement()
        .await
        .expect("delete disk");
    assert_eq!(file_disk_ids(&db).await, ["<NULL>", "<NULL>"]);
    assert_eq!(old_data(&db).await, before, "files removed with the disk");
}

/// The seed migration writes with `db::table` (the default connection) and
/// reads `Filesystems` from the config. `app::testing::configure()` would give
/// the default connection a fully migrated copy inside a transaction
/// (`refresh_database`), so the app is built without it and its default
/// connection is this temp file, migrated step by step by the test.
fn in_application(filesystem_disk: &'static str, extra: &[(&'static str, &'static str)], test: impl AsyncFnOnce()) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/storage-disks-schema");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    );
    let mut envs = vec![
        ("APP_ENV", "testing"),
        ("BROADCAST_CONNECTION", "discard"),
        ("CACHE_STORE", "memory"),
        ("FEATURE_STORE", "memory"),
        ("OTEL_SDK_DISABLED", "true"),
        ("QUEUE_CONNECTION", "sync"),
        ("SESSION_DRIVER", "memory"),
        ("WORKFLOW_STORE", "memory"),
        ("DB_CONNECTION", "primary"),
        ("DATABASE_URL", url.as_str()),
        ("JWT_SECRET", "storage-disks-schema-test-secret-0123456789"),
        ("APP_URL", "http://localhost"),
        ("URL_SIGNER_KEY", "test-url-signer-key-0123456789abcdefghij"),
        ("PERMISSION_GUARD", "api"),
        ("PERMISSION_TEAMS", "false"),
        ("FILESYSTEM_DISK", filesystem_disk),
    ];
    envs.extend_from_slice(extra);
    let app = app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs(envs)
        .create();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || test().await));
}

#[test]
fn seed_with_local_disk_creates_one_default_disk() {
    in_application("local", &[], async || run("local", None).await);
}

#[test]
fn seed_with_s3_disk_creates_one_default_disk_without_secret() {
    in_application(
        "s3",
        &[
            ("AWS_ENDPOINT", "http://127.0.0.1:9000"),
            ("AWS_BUCKET", "schema-test"),
            ("AWS_DEFAULT_REGION", "us-east-1"),
            ("AWS_USE_PATH_STYLE_ENDPOINT", "true"),
            ("AWS_ACCESS_KEY_ID", "schema-test-key"),
            ("AWS_SECRET_ACCESS_KEY", S3_SECRET),
        ],
        async || run("s3", Some(S3_SECRET)).await,
    );
}
