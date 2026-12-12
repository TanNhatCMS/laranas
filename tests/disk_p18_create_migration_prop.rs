//! Property test for `DiskMigrationService::create` (Req 5.9, 5.10, 5.11).

use std::path::Path;

use app::models::{DiskMigration, StorageDisk};
use app::services::disk_migration::{DiskMigrationService, MigrateError, check_target_space};
use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig};
use laravel::db;
use laravel::model::create;
use proptest::prelude::*;
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::{Config, TestRunner};

const STATUSES: [&str; 5] = ["queued", "running", "completed", "failed", "cancelled"];

#[derive(Debug, Clone)]
struct Case {
    same_disk: bool,
    /// Status index of an existing job on the source (None = no job).
    existing: Vec<usize>,
    small_files: usize,
    huge_file: bool,
}

fn case_strategy() -> impl Strategy<Value = Case> {
    (
        any::<bool>(),
        // Zero or more finished jobs plus at most one active job (the invariant's precondition).
        proptest::collection::vec(0usize..5, 0..4),
        0usize..3,
        any::<bool>(),
    )
        .prop_map(|(same_disk, mut existing, small_files, huge_file)| {
            let mut seen_active = false;
            existing.retain(|s| {
                let active = *s < 2;
                let keep = !(active && seen_active);
                seen_active |= active;
                keep
            });
            Case {
                same_disk,
                existing,
                small_files,
                huge_file,
            }
        })
}

fn application() -> laravel::Application {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-p18");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-p18-test-secret-0123456789abcd"),
        ])
        .create()
}

async fn local_disk() -> StorageDisk {
    let dir = std::env::temp_dir()
        .join("laranas-disk-p18")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    DiskRegistry::create(CreateDiskInput {
        name: format!("p18-{}", uuid::Uuid::new_v4()),
        read_only: false,
        config: DiskConfig::Local(LocalDiskConfig {
            mount_path: dir.to_string_lossy().into_owned(),
        }),
    })
    .await
    .unwrap()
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

async fn insert_file(disk_id: u64, size: &str, user_id: u64, folder_id: u64) {
    let name = format!("f-{}", uuid::Uuid::new_v4());
    let path = format!("files/{name}");
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, disk_id, created_at, updated_at) \
         VALUES ({name}, {path}, 'file', {size}, {folder_id}, {user_id}, {disk_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
}

async fn insert_job(source: u64, target: u64, status: &str) {
    create!(DiskMigration {
        source_disk_id: source,
        target_disk_id: target,
        status: status.to_string(),
        total_files: 0,
        moved_files: 0,
        failed_files: 0,
        bytes_moved: 0,
        started_at: None,
        finished_at: None,
    })
    .await
    .unwrap();
}

async fn active_count(source: u64) -> i64 {
    db::query!(
        "SELECT COUNT(*) FROM disk_migrations WHERE source_disk_id = {source} AND status IN ('queued', 'running')"
    )
    .scalar::<i64>()
    .await
    .unwrap()
    .unwrap_or(0)
}

async fn job_count(source: u64) -> i64 {
    db::query!("SELECT COUNT(*) FROM disk_migrations WHERE source_disk_id = {source}")
        .scalar::<i64>()
        .await
        .unwrap()
        .unwrap_or(0)
}

async fn check(case: &Case, user_id: u64, folder_id: u64) {
    let _queue = laravel::queue::fake();
    let (source, target) = (local_disk().await, local_disk().await);
    for _ in 0..case.small_files {
        insert_file(source.id, "10", user_id, folder_id).await;
    }
    if case.huge_file {
        insert_file(source.id, "9000000000000000000", user_id, folder_id).await;
    }
    for &s in &case.existing {
        insert_job(source.id, target.id, STATUSES[s]).await;
    }
    let had_active = case.existing.iter().any(|s| *s < 2);
    let before = job_count(source.id).await;
    let target_id = if case.same_disk { source.id } else { target.id };

    let result = DiskMigrationService::create(source.id, target_id).await;
    if case.same_disk {
        assert_eq!(result.as_ref().err().map(MigrateError::status), Some(400), "{case:?}");
    } else if had_active {
        assert_eq!(result.as_ref().err().map(MigrateError::status), Some(409), "{case:?}");
    } else if case.huge_file {
        assert_eq!(result.as_ref().err().map(MigrateError::status), Some(507), "{case:?}");
    } else {
        let migration = result.as_ref().unwrap_or_else(|e| panic!("{case:?}: {e:?}"));
        assert_eq!(migration.status, "queued", "{case:?}");
        assert_eq!(
            (migration.source_disk_id, migration.target_disk_id),
            (source.id, target.id)
        );
    }
    let created = result.is_ok();
    assert_eq!(job_count(source.id).await, before + i64::from(created), "{case:?}");
    assert!(active_count(source.id).await <= 1, "{case:?}");

    // A second request on the same source never yields a second active job.
    let again = DiskMigrationService::create(source.id, target.id).await;
    if created || had_active {
        assert_eq!(again.as_ref().err().map(MigrateError::status), Some(409), "{case:?}");
    }
    assert!(active_count(source.id).await <= 1, "{case:?}");
}

// Feature: laranas-feature-proposals, Property 18: create migration rejected on same disk / active job / no space
// **Validates: Requirements 5.9, 5.10, 5.11**
#[test]
fn create_migration_rejections_and_single_active_job() {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let (user_id, folder_id) = seed_user_and_folder().await;
            let mut runner = TestRunner::new(Config::with_cases(20));
            let strategy = case_strategy();
            for _ in 0..20 {
                let case = strategy.new_tree(&mut runner).unwrap().current();
                check(&case, user_id, folder_id).await;
            }
        }));
}

// Feature: laranas-feature-proposals, Property 18 (507 decision)
// **Validates: Requirements 5.9**
proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn target_space_rejected_iff_needed_exceeds_free(free in proptest::option::of(any::<u64>()), needed in any::<u64>()) {
        let result = check_target_space(free, needed);
        match free {
            Some(f) if needed > f => {
                prop_assert_eq!(result.as_ref().err().map(MigrateError::status), Some(507));
                let ok = matches!(result, Err(MigrateError::InsufficientSpace { free, required }) if free == f && required == needed);
                prop_assert!(ok);
            }
            _ => prop_assert!(result.is_ok()),
        }
    }
}
