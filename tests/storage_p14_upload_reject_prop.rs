//! Property test for upload rejection on unavailable or full disks (Req 4.6, 4.7).

use std::path::Path;

use app::models::StorageDisk;
use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig};
use app::services::storage::{self, StorageError};
use proptest::prelude::*;
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::{Config, TestRunner};

#[derive(Debug, Clone)]
struct Case {
    is_enabled: bool,
    read_only: bool,
    health: &'static str,
    size: usize,
}

fn case_strategy() -> impl Strategy<Value = Case> {
    (
        any::<bool>(),
        any::<bool>(),
        prop::sample::select(vec!["online", "degraded", "offline"]),
        0usize..2048,
    )
        .prop_map(|(is_enabled, read_only, health, size)| Case {
            is_enabled,
            read_only,
            health,
            size,
        })
}

fn application() -> laravel::Application {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/storage-p14");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "storage-p14-test-secret-0123456789ab"),
        ])
        .create()
}

async fn check_store(base: &StorageDisk, dir: &Path, case: &Case, n: usize) {
    let mut disk = base.clone();
    disk.is_enabled = case.is_enabled;
    disk.read_only = case.read_only;
    disk.health_status = case.health.to_string();
    let name = format!("p14-{n}.bin");
    let result = storage::store_bytes_on_disk(&disk, vec![7; case.size], &name).await;
    let unavailable = !case.is_enabled || case.read_only || case.health == "offline";
    let target = dir.join("files").join(&name);
    if unavailable {
        let err = result.expect_err(&format!("{case:?}"));
        assert!(matches!(err, StorageError::Unavailable), "{case:?}");
        assert_eq!(err.status(), 503, "{case:?}");
        assert!(!target.exists(), "{case:?}");
    } else {
        let path = result.unwrap_or_else(|e| panic!("{case:?}: {e:?}"));
        assert_eq!(path, format!("files/{name}"), "{case:?}");
        assert_eq!(std::fs::read(&target).unwrap().len(), case.size, "{case:?}");
    }
}

// Feature: laranas-feature-proposals, Property 14: upload is rejected exactly when the disk is unavailable or lacks space
// **Validates: Requirements 4.6, 4.7**
#[test]
fn store_rejected_with_503_exactly_when_disk_unavailable() {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let dir = std::env::temp_dir()
                .join("laranas-storage-p14")
                .join(uuid::Uuid::new_v4().to_string());
            std::fs::create_dir_all(&dir).unwrap();
            let base = DiskRegistry::create(CreateDiskInput {
                name: format!("p14-{}", uuid::Uuid::new_v4()),
                read_only: false,
                config: DiskConfig::Local(LocalDiskConfig {
                    mount_path: dir.to_string_lossy().into_owned(),
                }),
            })
            .await
            .unwrap();
            let mut runner = TestRunner::new(Config::with_cases(40));
            let strategy = case_strategy();
            for n in 0..40 {
                let case = strategy.new_tree(&mut runner).unwrap().current();
                check_store(&base, &dir, &case, n).await;
            }
        }));
}

// Feature: laranas-feature-proposals, Property 14: 507 with `free` exactly when local and size > free
// **Validates: Requirements 4.7**
#[test]
fn space_rejected_with_507_exactly_when_local_and_size_exceeds_free() {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let base = DiskRegistry::create(CreateDiskInput {
                name: format!("p14-{}", uuid::Uuid::new_v4()),
                read_only: false,
                config: DiskConfig::Local(LocalDiskConfig {
                    mount_path: std::env::temp_dir().to_string_lossy().into_owned(),
                }),
            })
            .await
            .unwrap();
            let mut runner = TestRunner::new(Config::with_cases(200));
            let strategy = (
                any::<bool>(),
                any::<bool>(),
                any::<bool>(),
                prop::sample::select(vec!["online", "degraded", "offline"]),
                prop::option::of(any::<u64>()),
                any::<u64>(),
            );
            for _ in 0..200 {
                let (local, enabled, read_only, health, free, size) = strategy.new_tree(&mut runner).unwrap().current();
                let mut disk = base.clone();
                disk.driver = if local { "local" } else { "s3" }.to_string();
                disk.is_enabled = enabled;
                disk.read_only = read_only;
                disk.health_status = health.to_string();
                let ctx = format!("{} {enabled} {read_only} {health} {free:?} {size}", disk.driver);
                let result = storage::check_writable(&disk, free, size);
                if !enabled || read_only || health == "offline" {
                    assert!(matches!(result, Err(StorageError::Unavailable)), "{ctx}");
                } else {
                    match (local, free) {
                        (true, Some(f)) if size > f => {
                            let err = result.expect_err(&ctx);
                            assert!(
                                matches!(err, StorageError::InsufficientSpace { free } if free == f),
                                "{ctx}"
                            );
                            assert_eq!(err.status(), 507, "{ctx}");
                            assert!(err.to_string().contains(&f.to_string()), "{ctx}");
                        }
                        _ => assert!(result.is_ok(), "{ctx}"),
                    }
                }
            }
        }));
}
