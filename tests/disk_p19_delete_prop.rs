//! Property test for `DiskRegistry::delete` (Req 6.1, 6.2, 6.3).

use std::collections::BTreeMap;
use std::path::Path;

use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskError, DiskRegistry, LocalDiskConfig};
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::{Config, TestRunner};

#[derive(Debug, Clone)]
struct Case {
    target_default: bool,
    files: usize,
    versions_per_file: usize,
    null_files: usize,
    physical: BTreeMap<String, Vec<u8>>,
}

fn case_strategy() -> impl Strategy<Value = Case> {
    (
        any::<bool>(),
        0usize..4,
        0usize..3,
        0usize..3,
        proptest::collection::btree_map("[a-z]{1,8}\\.bin", proptest::collection::vec(any::<u8>(), 0..32), 0..4),
    )
        .prop_map(
            |(target_default, files, versions_per_file, null_files, physical)| Case {
                target_default,
                files,
                versions_per_file,
                null_files,
                physical,
            },
        )
}

fn application() -> laravel::Application {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-p19");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-p19-test-secret-0123456789abcd"),
        ])
        .create()
}

fn scratch_dir() -> String {
    let dir = std::env::temp_dir()
        .join("laranas-disk-p19")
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

async fn insert_file(disk_id: Option<u64>, versions: usize, user_id: u64, folder_id: u64) {
    let name = format!("f-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, disk_id, created_at, updated_at) \
         VALUES ({name}, 'p', 'file', '10', {folder_id}, {user_id}, {disk_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let file_id = db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap();
    for n in 1..=versions as i64 {
        db::query!(
            "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
             VALUES ({file_id}, {n}, '5', 'h', 'v', {user_id})"
        )
        .insert()
        .await
        .unwrap();
    }
}

async fn disk_exists(id: u64) -> bool {
    db::query!("SELECT COUNT(*) FROM storage_disks WHERE id = {id}")
        .scalar::<i64>()
        .await
        .unwrap()
        == Some(1)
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

fn snapshot(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read(e.path()).unwrap(),
            )
        })
        .collect()
}

async fn check(case: &Case, user_id: u64, folder_id: u64) {
    let mount = scratch_dir();
    for (name, bytes) in &case.physical {
        std::fs::write(Path::new(&mount).join(name), bytes).unwrap();
    }
    let disk = DiskRegistry::create(CreateDiskInput {
        name: format!("p19-{}", uuid::Uuid::new_v4()),
        read_only: false,
        config: DiskConfig::Local(LocalDiskConfig {
            mount_path: mount.clone(),
        }),
    })
    .await
    .unwrap();

    let (id, is_default) = if case.target_default {
        let yes = true;
        let default_id = db::query!("SELECT id FROM storage_disks WHERE is_default = {yes}")
            .scalar::<u64>()
            .await
            .unwrap()
            .expect("default disk");
        for _ in 0..case.null_files {
            insert_file(None, case.versions_per_file, user_id, folder_id).await;
        }
        for _ in 0..case.files {
            insert_file(Some(default_id), case.versions_per_file, user_id, folder_id).await;
        }
        (default_id, true)
    } else {
        for _ in 0..case.files {
            insert_file(Some(disk.id), case.versions_per_file, user_id, folder_id).await;
        }
        (disk.id, false)
    };

    let before = snapshot(Path::new(&mount));
    assert_eq!(before, case.physical, "{case:?}");
    let expected_files = actual_file_count(id, is_default).await;
    let result = DiskRegistry::delete(id).await;

    if is_default {
        assert!(matches!(result, Err(DiskError::IsDefault)), "{case:?}: {result:?}");
        assert!(disk_exists(id).await, "{case:?}");
    } else if expected_files > 0 {
        match result {
            Err(DiskError::HasFiles(n)) => assert_eq!(n, expected_files, "{case:?}"),
            other => panic!("{case:?}: {other:?}"),
        }
        assert!(disk_exists(id).await, "{case:?}");
    } else {
        result.unwrap_or_else(|e| panic!("{case:?}: {e:?}"));
        assert!(!disk_exists(id).await, "{case:?}");
    }
    assert_eq!(snapshot(Path::new(&mount)), before, "physical files changed: {case:?}");
}

// Feature: laranas-feature-proposals, Property 19: disk deletion is blocked iff files remain or the disk is default
// **Validates: Requirements 6.1, 6.2, 6.3**
#[test]
fn delete_blocked_exactly_when_files_or_default() {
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
