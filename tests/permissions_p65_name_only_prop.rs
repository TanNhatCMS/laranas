//! Feature: laranas-feature-proposals, Property 65: the migration tracker compares names only.
//!
//! Backstop for the Requirement 16.1 exception: the body of
//! `2024_07_18_205049_create_permission_tables` changed, yet databases that
//! recorded that name must not run it again.
//!
//! `Migrator::pending` (laravel-rust-database 0.2.0, `db/migrations.rs`) keeps the
//! registered migrations whose name is not in the set of recorded names. The
//! `migrations` table has only `id`, `migration` and `batch`, so no content can
//! be compared. Per case on a temporary SQLite database:
//! 1. Create the `migrations` table and record a random subset of the
//!    migration names with random `batch` values, without running any body.
//! 2. `migrate` must run exactly the set difference by name, and the tables of
//!    the recorded migrations must not appear (their bodies never ran).
//! 3. A second `migrate` changes nothing.
//!
//! **Validates: Requirements 21.36, 21.41**

use std::collections::BTreeSet;

use laravel::config::database::{ConnectionConfig, Database};
use laravel::db::AssertSqlSafe;
use laravel::db::{Connection, DatabaseManager, Migrations};
use laravel_database::db::migrations::MigrationsInternals;
use laravel_database::db::migrations::Migrator;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

laravel::db::migrations!(fn migrations = "database/migrations");

const CASES: u32 = 100;
const PERMISSION: &str = "2024_07_18_205049_create_permission_tables";
const CREATED_AT: &str = "2026_12_06_000200_add_created_at_to_model_has_roles_table";
const FILES: &str = "2024_07_18_142328_create_files_table";
const FILES_NULLABLE: &str = "2024_08_22_104722_modify_files_name_nullable";
const STORAGE_DISKS: &str = "2026_12_10_000100_create_storage_disks_table";
const SEED_DISK: &str = "2026_12_10_000200_seed_default_storage_disk";
const FILES_DISK_ID: &str = "2026_12_10_000300_add_disk_id_to_files_table";
const ACTIVITY_LOG: &str = "2026_12_05_000600_create_activity_log_table";
const ACTIVITY_LOG_EVENT: &str = "2026_12_10_000600_add_event_and_attribute_changes_to_activity_log";
const PLACEMENT_RULES: &str = "2026_12_10_000500_create_placement_rules_table";
const PLACEMENT_RULES_CONSTRAINTS: &str = "2026_12_11_000300_add_constraints_to_placement_rules_table";
const FILE_VERSIONS: &str = "2026_12_05_000200_create_file_versions_table";
const SYNC_COLUMNS: &str = "2026_12_12_000300_add_sync_columns_to_files_table";
const NULLABLE_VERSION_PATH: &str = "2026_12_12_000400_make_file_version_storage_path_nullable";
const CHANGES: &str = "2026_12_12_000500_create_changes_table";
const CHANGES_PARENT: &str = "2026_12_12_000800_add_parent_folder_id_to_changes_table";
const NEGOTIATIONS: &str = "2026_12_12_000600_create_chunk_negotiations_table";
const NEGOTIATION_CHECKSUM: &str = "2026_12_12_000900_make_negotiation_checksum_nullable";
const STORAGE_DISKS_TIER: &str = "2026_12_13_000100_add_tier_to_storage_disks_table";
const STORAGE_DISKS_QUOTA: &str = "2026_12_14_000100_add_quota_and_provider_to_storage_disks_table";
const STORAGE_DISKS_ROLE: &str = "2026_12_17_000200_add_role_to_storage_disks_and_create_remote_syncs_table";

const PERMISSION_TABLES: &[&str] = &[
    "roles",
    "permissions",
    "model_has_permissions",
    "model_has_roles",
    "role_has_permissions",
];

/// Which migrations (by sorted index) are recorded, and with which batch.
#[derive(Debug, Clone)]
struct Case {
    recorded: Vec<(bool, i64)>,
}

fn case(count: usize) -> impl Strategy<Value = Case> {
    prop::collection::vec((any::<bool>(), 1i64..=1_000_000), count).prop_map(|recorded| Case { recorded })
}

fn cases(count: usize) -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = case(count);
    (0..CASES)
        .map(|i| {
            let mut case = strategy.new_tree(&mut runner).expect("generate").current();
            // Always cover "nothing recorded" and "everything recorded".
            match i {
                0 => case.recorded.iter_mut().for_each(|r| r.0 = false),
                1 => case.recorded.iter_mut().for_each(|r| r.0 = true),
                _ => {}
            }
            case
        })
        .collect()
}

fn sorted_names(all: &Migrations) -> Vec<&'static str> {
    all.by_name().keys().copied().collect()
}

/// The single table a `..._create_<table>_table` migration creates, when it is simple.
fn created_table(name: &str) -> Option<&str> {
    let table = name.split_once("_create_")?.1.strip_suffix("_table")?;
    (!matches!(table, "cache" | "jobs" | "permission")).then_some(table)
}

async fn columns(db: &Connection, table: &str) -> Vec<String> {
    db.query(AssertSqlSafe(format!(
        "SELECT name FROM pragma_table_info('{table}') ORDER BY cid"
    )))
    .use_write_connection()
    .select()
    .await
    .expect("table_info")
    .iter()
    .map(|row| row.try_get::<String>(0).expect("text"))
    .collect()
}

async fn check_case(db: &Connection, all: &Migrations, names: &[&'static str], case: &Case) -> Result<(), String> {
    // Make the recorded set consistent: later migrations alter earlier tables.
    let mut recorded = case.recorded.clone();
    let index = |name: &str| names.iter().position(|n| *n == name).expect("registered");
    if recorded[index(PERMISSION)].0 {
        recorded[index(CREATED_AT)].0 = true;
    }
    if recorded[index(FILES)].0 {
        recorded[index(FILES_NULLABLE)].0 = true;
        recorded[index(FILES_DISK_ID)].0 = true;
    }
    if recorded[index(STORAGE_DISKS)].0 {
        recorded[index(SEED_DISK)].0 = true;
        recorded[index(FILES_DISK_ID)].0 = true;
        recorded[index(STORAGE_DISKS_TIER)].0 = true;
        recorded[index(STORAGE_DISKS_QUOTA)].0 = true;
        recorded[index(STORAGE_DISKS_ROLE)].0 = true;
    }
    if recorded[index(ACTIVITY_LOG)].0 {
        recorded[index(ACTIVITY_LOG_EVENT)].0 = true;
    }
    if recorded[index(PLACEMENT_RULES)].0 {
        recorded[index(PLACEMENT_RULES_CONSTRAINTS)].0 = true;
    }
    if recorded[index(FILES)].0 || recorded[index(FILE_VERSIONS)].0 {
        recorded[index(SYNC_COLUMNS)].0 = true;
    }
    if recorded[index(FILE_VERSIONS)].0 {
        recorded[index(NULLABLE_VERSION_PATH)].0 = true;
    }
    if recorded[index(CHANGES)].0 {
        recorded[index(CHANGES_PARENT)].0 = true;
    }
    if recorded[index(NEGOTIATIONS)].0 {
        recorded[index(NEGOTIATION_CHECKSUM)].0 = true;
    }

    // Creates the `migrations` table and nothing else.
    let none = Migrations::__new(1, false, Vec::new());
    Migrator {
        connection: db.clone(),
        migrations: &none,
    }
    .migrate(|_| {})
    .await
    .map_err(|e| format!("creating the migrations table failed: {e:?}"))?;

    let cols = columns(db, "migrations").await;
    if cols != ["id", "migration", "batch"] {
        return Err(format!(
            "migrations table must only have id, migration, batch: {cols:?}"
        ));
    }

    let mut expected_recorded = BTreeSet::new();
    for (name, (is_recorded, batch)) in names.iter().zip(&recorded) {
        if *is_recorded {
            db.query(AssertSqlSafe(format!(
                "INSERT INTO migrations (migration, batch) VALUES ('{name}', {batch})"
            )))
            .statement()
            .await
            .map_err(|e| format!("recording `{name}` failed: {e:?}"))?;
            expected_recorded.insert(*name);
        }
    }
    let expected_pending: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| !expected_recorded.contains(name))
        .collect();

    let mut started = Vec::new();
    let migrator = Migrator {
        connection: db.clone(),
        migrations: all,
    };
    let ran = migrator
        .migrate(|name| started.push(name.to_owned()))
        .await
        .map_err(|e| format!("migrate failed: {e:?}"))?;
    if ran != expected_pending.len() || started != expected_pending {
        return Err(format!(
            "pending must be the set difference by name in name order\n expected: {expected_pending:?}\n started:  {started:?}\n ran: {ran}"
        ));
    }

    // Recorded bodies never ran; pending bodies did.
    for name in names {
        let is_recorded = expected_recorded.contains(name);
        let tables: Vec<&str> = if *name == PERMISSION {
            PERMISSION_TABLES.to_vec()
        } else {
            created_table(name).into_iter().collect()
        };
        for table in tables {
            let exists = db.schema().has_table(table).await.map_err(|e| format!("{e:?}"))?;
            if exists == is_recorded {
                return Err(format!(
                    "`{name}` recorded={is_recorded} but table `{table}` exists={exists}"
                ));
            }
        }
    }

    // The tracker still has no content column and every name is recorded once.
    let after = migrator.ran().await.map_err(|e| format!("{e:?}"))?;
    let names_after: Vec<&str> = after.iter().map(|r| r.name.as_str()).collect();
    let unique: BTreeSet<&str> = names_after.iter().copied().collect();
    if unique != names.iter().copied().collect() || names_after.len() != names.len() {
        return Err(format!(
            "recorded names differ from the registered names: {names_after:?}"
        ));
    }
    for ran in &after {
        let wanted = recorded[index(&ran.name)];
        if wanted.0 && ran.batch != wanted.1 {
            return Err(format!("batch of recorded `{}` changed to {}", ran.name, ran.batch));
        }
    }
    if columns(db, "migrations").await != ["id", "migration", "batch"] {
        return Err("migrations table columns changed".into());
    }

    // Re-running changes nothing.
    let again = migrator
        .migrate(|name| started.push(format!("again:{name}")))
        .await
        .map_err(|e| format!("second run failed: {e:?}"))?;
    let after_again = migrator.ran().await.map_err(|e| format!("{e:?}"))?;
    if again != 0 || after_again.len() != after.len() {
        return Err(format!("second run applied {again} migrations"));
    }
    Ok(())
}

fn manager() -> DatabaseManager {
    DatabaseManager::new(&Database::default(), env!("CARGO_MANIFEST_DIR"))
}

fn sqlite_url(path: &std::path::Path) -> String {
    format!(
        "sqlite://{}?mode=rwc&journal_mode=memory&synchronous=off",
        path.to_string_lossy().replace('\\', "/")
    )
}

async fn run_cases() {
    let all = migrations();
    let names = sorted_names(&all);
    for required in [
        PERMISSION,
        CREATED_AT,
        FILES,
        FILES_NULLABLE,
        STORAGE_DISKS,
        SEED_DISK,
        FILES_DISK_ID,
        ACTIVITY_LOG,
        ACTIVITY_LOG_EVENT,
        PLACEMENT_RULES,
        PLACEMENT_RULES_CONSTRAINTS,
        FILE_VERSIONS,
        SYNC_COLUMNS,
        NULLABLE_VERSION_PATH,
        CHANGES,
        CHANGES_PARENT,
        NEGOTIATIONS,
        NEGOTIATION_CHECKSUM,
        STORAGE_DISKS_QUOTA,
        STORAGE_DISKS_ROLE,
    ] {
        assert!(names.contains(&required), "`{required}` must be registered");
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p65-name-only");
    std::fs::create_dir_all(&dir).expect("temp dir");
    for (n, case) in cases(names.len()).iter().enumerate() {
        let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
        let db = manager()
            .connect(ConnectionConfig::new(sqlite_url(&path)))
            .expect("sqlite connection");
        let result = check_case(&db, &all, &names, case).await;
        drop(db);
        if let Err(message) = result {
            panic!("case {n} failed: {message}\n{case:?}");
        }
    }
}

/// The permission migration reads `PermissionConfig`, so cases run inside a booted application scope.
fn in_application<F>(run: F)
where
    F: AsyncFnOnce(),
{
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/permissions-p65-name-only");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let scope_db = dir.join(format!("scope-{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", scope_db.to_string_lossy().replace('\\', "/"));
    let app = app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "permissions-p65-name-only-test-secret-0123456789"),
            ("PERMISSION_TEAMS", "false"),
        ])
        .create();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || run().await));
}

// Feature: laranas-feature-proposals, Property 65: the migration tracker compares names only
#[test]
fn migration_tracker_compares_names_only() {
    in_application(async || run_cases().await);
}
