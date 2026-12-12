//! Property 5: updating an allowed field always writes an activity log entry,
//! and changing driver/mount_path while the disk has files is always locked
//! (Req 1.10, 1.11).
//!
//! Runs on one temporary SQLite database. Each case creates a local disk,
//! optionally puts a file on it, then applies a random `UpdateDiskInput`.
//! Inputs are generated up front and checked in an async loop, so a failure
//! prints the generated case but is not shrunk.

use app::models::StorageDisk;
use app::services::disk_registry::{
    CreateDiskInput, DiskConfig, DiskError, DiskRegistry, LocalDiskConfig, UpdateDiskInput,
};
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, TestRunner};

const CASES: u32 = 25;

#[derive(Debug, Clone)]
struct Case {
    has_files: bool,
    name: Option<String>,
    is_enabled: Option<bool>,
    read_only: Option<bool>,
    /// None: untouched; Some(false): request a different driver/mount path;
    /// Some(true): request the current values (no real change).
    driver: Option<bool>,
    mount_path: Option<bool>,
}

fn case() -> impl Strategy<Value = Case> {
    (
        any::<bool>(),
        proptest::option::of("[A-Za-z0-9][A-Za-z0-9 ]{0,15}[A-Za-z0-9]"),
        proptest::option::of(any::<bool>()),
        proptest::option::of(any::<bool>()),
        proptest::option::of(any::<bool>()),
        proptest::option::of(any::<bool>()),
    )
        .prop_map(|(has_files, name, is_enabled, read_only, driver, mount_path)| Case {
            has_files,
            name,
            is_enabled,
            read_only,
            driver,
            mount_path,
        })
}

fn cases() -> Vec<Case> {
    let mut runner = TestRunner::new(Config {
        cases: CASES,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = case();
    (0..CASES)
        .map(|_| strategy.new_tree(&mut runner).expect("generate").current())
        .collect()
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-p05");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-p05-test-secret-0123456789abcdef"),
        ])
        .create()
}

fn scratch_dir() -> String {
    let dir = std::env::temp_dir()
        .join("laranas-disk-p05")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().into_owned()
}

async fn insert_file_on(disk_id: u64) {
    let name = format!("f-{}", uuid::Uuid::new_v4());
    let user = format!("u-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO users (name, username, password, created_at, updated_at) \
         VALUES ('T', {user}, 'x', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let user_id = db::query!("SELECT id FROM users WHERE username = {user}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap();
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({name}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let folder_id = db::query!("SELECT id FROM folders WHERE name = {name}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap();
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, disk_id, created_at, updated_at) \
         VALUES ({name}, 'p', 'file', '10', {folder_id}, {user_id}, {disk_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
}

async fn log_count(disk_id: u64) -> i64 {
    let id = disk_id.to_string();
    db::query!("SELECT COUNT(*) FROM activity_log WHERE subject_id = {id} AND description = 'updated'")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap()
}

async fn run_case(case: &Case) {
    let mount = scratch_dir();
    let disk = DiskRegistry::create(CreateDiskInput {
        name: "Before".to_string(),
        read_only: false,
        config: DiskConfig::Local(LocalDiskConfig {
            mount_path: mount.clone(),
        }),
    })
    .await
    .unwrap();
    if case.has_files {
        insert_file_on(disk.id).await;
    }
    let logs_before = log_count(disk.id).await;

    let driver = case.driver.map(|same| if same { "local" } else { "s3" }.to_string());
    let mount_path = case
        .mount_path
        .map(|same| if same { mount.clone() } else { scratch_dir() });
    let changes_locked = case.driver == Some(false) || case.mount_path == Some(false);
    let input = UpdateDiskInput {
        name: case.name.clone(),
        is_enabled: case.is_enabled,
        read_only: case.read_only,
        driver,
        mount_path,
    };
    let result = DiskRegistry::update(Some(1), disk.id, input).await;
    let after = StorageDisk::find(disk.id).await.unwrap().unwrap();

    if case.has_files && (changes_locked || case.is_enabled == Some(false)) {
        let err = result.expect_err(&format!("must be rejected: {case:?}"));
        if changes_locked {
            assert!(matches!(err, DiskError::DriverOrMountPathLocked), "{case:?}: {err:?}");
        } else {
            assert!(matches!(err, DiskError::DisableHasFiles(1)), "{case:?}: {err:?}");
        }
        assert_eq!(after.name, disk.name, "{case:?}");
        assert_eq!(after.is_enabled, disk.is_enabled, "{case:?}");
        assert_eq!(after.read_only, disk.read_only, "{case:?}");
        assert_eq!(after.driver, disk.driver, "{case:?}");
        assert_eq!(after.config, disk.config, "{case:?}");
        assert_eq!(log_count(disk.id).await, logs_before, "{case:?}");
        return;
    }

    let updated = result.unwrap_or_else(|e| panic!("{case:?}: {e:?}"));
    assert_eq!(
        updated.name,
        case.name.as_deref().map_or("Before", str::trim),
        "{case:?}"
    );
    assert_eq!(updated.is_enabled, case.is_enabled.unwrap_or(true), "{case:?}");
    assert_eq!(updated.read_only, case.read_only.unwrap_or(false), "{case:?}");
    // driver / mount_path are never written, even without files.
    assert_eq!(updated.driver, disk.driver, "{case:?}");
    assert_eq!(updated.config, disk.config, "{case:?}");

    assert_eq!(log_count(disk.id).await, logs_before + 1, "{case:?}");
    let id = disk.id.to_string();
    let raw = db::query!("SELECT properties FROM activity_log WHERE subject_id = {id} AND description = 'updated'")
        .scalar::<String>()
        .await
        .unwrap()
        .expect("properties");
    let props: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(props["old"]["name"], "Before", "{case:?}");
    assert_eq!(props["old"]["is_enabled"], true, "{case:?}");
    assert_eq!(props["old"]["read_only"], false, "{case:?}");
    assert_eq!(props["new"]["name"], updated.name.as_str(), "{case:?}");
    assert_eq!(props["new"]["is_enabled"], updated.is_enabled, "{case:?}");
    assert_eq!(props["new"]["read_only"], updated.read_only, "{case:?}");
}

// Feature: laranas-feature-proposals, Property 5: Updating an allowed field always writes an activity log entry; changing driver/mount_path with files is always locked
// **Validates: Requirements 1.10, 1.11**
#[test]
fn update_writes_log_and_locks_driver_mount_path_when_files_exist() {
    let cases = cases();
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            for case in &cases {
                run_case(case).await;
            }
        }));
}
