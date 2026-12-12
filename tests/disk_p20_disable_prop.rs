//! Property test for disabling a disk through `DiskRegistry::update` (Req 6.5).

use std::path::Path;

use app::models::StorageDisk;
use app::services::disk_registry::{
    CreateDiskInput, DiskConfig, DiskError, DiskRegistry, LocalDiskConfig, UpdateDiskInput,
};
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::{Config, TestRunner};

#[derive(Debug, Clone)]
struct Case {
    target_default: bool,
    files: usize,
    null_files: usize,
}

fn case_strategy() -> impl Strategy<Value = Case> {
    (any::<bool>(), 0usize..5, 0usize..3).prop_map(|(target_default, files, null_files)| Case {
        target_default,
        files,
        null_files,
    })
}

fn application() -> laravel::Application {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-p20");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-p20-test-secret-0123456789abcd"),
        ])
        .create()
}

fn scratch_dir() -> String {
    let dir = std::env::temp_dir()
        .join("laranas-disk-p20")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    dir.to_string_lossy().into_owned()
}

async fn seed_user_and_folder() -> (u64, u64) {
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
    let name = format!("d-{}", uuid::Uuid::new_v4());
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
    (user_id, folder_id)
}

async fn insert_file(disk_id: Option<u64>, user_id: u64, folder_id: u64) {
    let name = format!("f-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, disk_id, created_at, updated_at) \
         VALUES ({name}, 'p', 'file', '10', {folder_id}, {user_id}, {disk_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
}

async fn actual_file_count(id: u64, is_default: bool) -> i64 {
    let count = if is_default {
        db::query!("SELECT COUNT(*) FROM files WHERE disk_id = {id} OR disk_id IS NULL")
            .scalar::<i64>()
            .await
    } else {
        db::query!("SELECT COUNT(*) FROM files WHERE disk_id = {id}")
            .scalar::<i64>()
            .await
    };
    count.unwrap().unwrap_or(0)
}

async fn set_enabled(id: u64, enabled: bool) -> Result<StorageDisk, DiskError> {
    DiskRegistry::update(
        None,
        id,
        UpdateDiskInput {
            is_enabled: Some(enabled),
            ..UpdateDiskInput::default()
        },
    )
    .await
}

async fn check(case: &Case, user_id: u64, folder_id: u64) {
    let disk = DiskRegistry::create(CreateDiskInput {
        name: format!("p20-{}", uuid::Uuid::new_v4()),
        read_only: false,
        config: DiskConfig::Local(LocalDiskConfig {
            mount_path: scratch_dir(),
        }),
    })
    .await
    .unwrap();

    let id = if case.target_default {
        let yes = true;
        let default_id = db::query!("SELECT id FROM storage_disks WHERE is_default = {yes}")
            .scalar::<u64>()
            .await
            .unwrap()
            .expect("default disk");
        for _ in 0..case.null_files {
            insert_file(None, user_id, folder_id).await;
        }
        for _ in 0..case.files {
            insert_file(Some(default_id), user_id, folder_id).await;
        }
        default_id
    } else {
        for _ in 0..case.files {
            insert_file(Some(disk.id), user_id, folder_id).await;
        }
        disk.id
    };

    let count = actual_file_count(id, case.target_default).await;
    let result = set_enabled(id, false).await;
    if count > 0 {
        match result {
            Err(DiskError::DisableHasFiles(n)) => assert_eq!(n, count, "{case:?}"),
            other => panic!("{case:?}: {other:?}"),
        }
        assert!(StorageDisk::find(id).await.unwrap().unwrap().is_enabled, "{case:?}");
    } else {
        let updated = result.unwrap_or_else(|e| panic!("{case:?}: {e:?}"));
        assert!(!updated.is_enabled, "{case:?}");
        assert!(!StorageDisk::find(id).await.unwrap().unwrap().is_enabled, "{case:?}");
    }

    let enabled = set_enabled(id, true)
        .await
        .unwrap_or_else(|e| panic!("re-enable {case:?}: {e:?}"));
    assert!(enabled.is_enabled, "{case:?}");
}

// Feature: laranas-feature-proposals, Property 20: disabling a disk is blocked while it still has files
// **Validates: Requirements 6.5**
#[test]
fn disable_blocked_exactly_when_disk_has_files() {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let (user_id, folder_id) = seed_user_and_folder().await;
            let mut runner = TestRunner::new(Config::with_cases(25));
            let strategy = case_strategy();
            for _ in 0..25 {
                let case = strategy.new_tree(&mut runner).unwrap().current();
                check(&case, user_id, folder_id).await;
            }
        }));
}
