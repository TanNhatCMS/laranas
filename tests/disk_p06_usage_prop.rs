//! Property 6: Disk_Usage of an `s3` disk always equals the sum of `files.size`
//! of that disk, and a `local` disk never reports an inconsistent
//! `total`/`free`/`used` (Req 2.1, 2.3).
//!
//! **Validates: Requirements 2.1, 2.3**

use app::models::StorageDisk;
use app::services::disk_registry::{DiskConfig, LocalDiskConfig, S3DiskConfig};
use app::services::disk_usage;
use laravel::db;
use laravel::model::create;
use proptest::prelude::*;
use proptest::test_runner::{Config, TestRunner};

/// Where a generated file lives relative to the disk under test.
#[derive(Debug, Clone, Copy)]
enum Placement {
    Mine,
    MineSoftDeleted,
    Other,
    NoDisk,
}

#[derive(Debug, Clone)]
struct FileSpec {
    placement: Placement,
    /// `None` produces a non-numeric size string, which counts as 0.
    size: Option<u64>,
}

fn file_spec() -> impl Strategy<Value = FileSpec> {
    let placement = prop_oneof![
        4 => Just(Placement::Mine),
        1 => Just(Placement::MineSoftDeleted),
        2 => Just(Placement::Other),
        1 => Just(Placement::NoDisk),
    ];
    let size = prop_oneof![
        9 => (0u64..=1_000_000_000_000u64).prop_map(Some),
        1 => Just(None),
    ];
    (placement, size).prop_map(|(placement, size)| FileSpec { placement, size })
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-p06");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-p06-test-secret-0123456789abcdef"),
        ])
        .create()
}

async fn insert_disk(name: &str, driver: &str, config: &DiskConfig) -> StorageDisk {
    create!(StorageDisk {
        name: name.to_string(),
        driver: driver.to_string(),
        config: config.to_json(),
        is_default: false,
        is_enabled: true,
        read_only: false,
        health_status: "online".to_string(),
        health_message: None,
        health_checked_at: None,
    })
    .await
    .unwrap()
}

async fn ensure_owner() -> (u64, u64) {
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
    let folder = format!("fo-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO folders (name, folder_id, created_at, updated_at) \
         VALUES ({folder}, NULL, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let folder_id = db::query!("SELECT id FROM folders WHERE name = {folder}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap();
    (user_id, folder_id)
}

async fn insert_file(owner: (u64, u64), disk_id: Option<u64>, size: &str, deleted: bool) {
    let (user_id, folder_id) = owner;
    let name = format!("f-{}", uuid::Uuid::new_v4());
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, disk_id, created_at, updated_at) \
         VALUES ({name}, 'p', 'file', {size}, {folder_id}, {user_id}, {disk_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    if deleted {
        db::query!("UPDATE files SET deleted_at = CURRENT_TIMESTAMP WHERE name = {name}")
            .update()
            .await
            .unwrap();
    }
}

/// Inserts the generated files for `mine`/`other` and returns the expected
/// `(sum, count)` for `mine`. Soft-deleted rows are still rows of the disk:
/// `files_totals` filters on `disk_id` only.
async fn seed_files(owner: (u64, u64), specs: &[FileSpec], mine: u64, other: u64) -> (u64, u64) {
    let (mut sum, mut count) = (0u64, 0u64);
    for spec in specs {
        let size = spec.size.map_or_else(|| "abc".to_string(), |s| s.to_string());
        let (disk_id, deleted, counted) = match spec.placement {
            Placement::Mine => (Some(mine), false, true),
            Placement::MineSoftDeleted => (Some(mine), true, true),
            Placement::Other => (Some(other), false, false),
            Placement::NoDisk => (None, false, false),
        };
        insert_file(owner, disk_id, &size, deleted).await;
        if counted {
            sum += spec.size.unwrap_or(0);
            count += 1;
        }
    }
    (sum, count)
}

#[test]
fn disk_usage_s3_equals_file_sizes_and_local_is_consistent() {
    let app = application();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let scratch = std::env::temp_dir()
        .join("laranas-disk-p06")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&scratch).unwrap();
    let mount_path = scratch.to_string_lossy().into_owned();

    let mut runner = TestRunner::new(Config {
        cases: 25,
        failure_persistence: None,
        ..Config::default()
    });
    let strategy = proptest::collection::vec(file_spec(), 0..12);

    runner
        .run(&strategy, |specs| {
            rt.block_on(app.scope(async || {
                let owner = ensure_owner().await;
                let s3_cfg = DiskConfig::S3(S3DiskConfig {
                    bucket: "p06".to_string(),
                    region: "us-east-1".to_string(),
                    endpoint: None,
                    path_style: false,
                    public_url: None,
                    access_key: None,
                    secret_key_encrypted: None,
                    credentials_from_env: false,
                });
                let local_cfg = DiskConfig::Local(LocalDiskConfig {
                    mount_path: mount_path.clone(),
                });
                let other = insert_disk("p06 other", "s3", &s3_cfg).await;

                // s3: used = sum(files.size), no total/free.
                let s3 = insert_disk("p06 s3", "s3", &s3_cfg).await;
                let (sum, count) = seed_files(owner, &specs, s3.id, other.id).await;
                disk_usage::invalidate(s3.id);
                let usage = disk_usage::usage(&s3).await.unwrap();
                assert_eq!(usage.used, sum, "{specs:?}");
                assert_eq!(usage.files_count, count, "{specs:?}");
                assert_eq!(usage.total, None);
                assert_eq!(usage.free, None);

                // local: total >= free, used = total - free.
                let local = insert_disk("p06 local", "local", &local_cfg).await;
                let (_, local_count) = seed_files(owner, &specs, local.id, other.id).await;
                disk_usage::invalidate(local.id);
                let usage = disk_usage::usage(&local).await.unwrap();
                let (total, free) = (usage.total.expect("total"), usage.free.expect("free"));
                assert!(total >= free, "total {total} < free {free}");
                assert_eq!(usage.used, total - free);
                assert_eq!(usage.files_count, local_count);
            }));
            Ok(())
        })
        .unwrap();
}
