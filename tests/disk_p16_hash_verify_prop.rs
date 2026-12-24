//! Property test for `DiskMigrationService` hash verification (Req 5.3, 5.4).
use app::models::{DiskMigration, StorageDisk};
use app::services::disk_migration::DiskMigrationService;
use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig, framework_disk};
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::{Config, TestRunner};
use sha2::{Digest, Sha256};

/// One object of a file: its content and whether a different object is
/// planted at the same path on the target beforehand.
#[derive(Debug, Clone)]
struct Obj {
    content: Vec<u8>,
    mismatch: bool,
}

#[derive(Debug, Clone)]
struct Case {
    target_default: bool,
    /// Each file: main object followed by its versions.
    files: Vec<Vec<Obj>>,
}

fn obj_strategy() -> impl Strategy<Value = Obj> {
    (
        proptest::collection::vec(any::<u8>(), 0..64),
        proptest::bool::weighted(0.2),
    )
        .prop_map(|(content, mismatch)| Obj { content, mismatch })
}

fn case_strategy() -> impl Strategy<Value = Case> {
    (
        any::<bool>(),
        proptest::collection::vec(proptest::collection::vec(obj_strategy(), 1..4), 1..5),
    )
        .prop_map(|(target_default, files)| Case { target_default, files })
}

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-p16");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-p16-test-secret-0123456789abcd"),
        ])
        .create()
}

async fn local_disk(name: &str) -> StorageDisk {
    let dir = std::env::temp_dir()
        .join("laranas-disk-p16")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    DiskRegistry::create(CreateDiskInput {
        name: format!("{name}-{}", uuid::Uuid::new_v4()),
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

/// Inserts the file (and its versions) on `source`, returns (file id, object paths).
async fn insert_file(source: &StorageDisk, objects: &[Obj], user_id: u64, folder_id: u64) -> (u64, Vec<String>) {
    let name = format!("f-{}", uuid::Uuid::new_v4());
    let path = format!("files/{name}");
    let size = objects[0].content.len().to_string();
    let disk_id = source.id;
    // The default disk is the real `storage/app/private`: a fresh database would hand out ids whose
    // `versions/{id}/{n}` an earlier run left there.
    let file_id = 1_000_000 + u64::from(uuid::Uuid::new_v4().as_fields().0);
    db::query!(
        "INSERT INTO files (id, name, path, type, size, folder_id, user_id, disk_id, created_at, updated_at) \
         VALUES ({file_id}, {name}, {path}, 'file', {size}, {folder_id}, {user_id}, {disk_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let disk = framework_disk(source).unwrap();
    disk.put(&path, objects[0].content.clone()).await.unwrap();
    let mut paths = vec![path];
    for (i, obj) in objects.iter().enumerate().skip(1) {
        let number = i as i64;
        let vpath = format!("versions/{file_id}/{number}");
        let vsize = obj.content.len().to_string();
        let hash = sha(&obj.content);
        db::query!(
            "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by, created_at) \
             VALUES ({file_id}, {number}, {vsize}, {hash}, {vpath}, {user_id}, CURRENT_TIMESTAMP)"
        )
        .insert()
        .await
        .unwrap();
        disk.put(&vpath, obj.content.clone()).await.unwrap();
        paths.push(vpath);
    }
    (file_id, paths)
}

async fn disk_id_of(file_id: u64) -> Option<u64> {
    db::query!("SELECT disk_id FROM files WHERE id = {file_id}")
        .scalar::<Option<u64>>()
        .await
        .unwrap()
        .flatten()
}

async fn check(case: &Case, user_id: u64, folder_id: u64) {
    let source = local_disk("p16-src").await;
    let target = if case.target_default {
        let yes = true;
        let id = db::query!("SELECT id FROM storage_disks WHERE is_default = {yes}")
            .scalar::<u64>()
            .await
            .unwrap()
            .expect("default disk");
        StorageDisk::find(id).await.unwrap().unwrap()
    } else {
        local_disk("p16-dst").await
    };
    let src = framework_disk(&source).unwrap();
    let dst = framework_disk(&target).unwrap();

    // (file id, paths, per-object originals, per-path planted content)
    let mut seeded = Vec::new();
    for objects in &case.files {
        let (file_id, paths) = insert_file(&source, objects, user_id, folder_id).await;
        let mut planted = Vec::new();
        for (obj, path) in objects.iter().zip(&paths) {
            if obj.mismatch {
                let mut other = obj.content.clone();
                other.push(0xA5);
                dst.put(path, other.clone()).await.unwrap();
                planted.push((path.clone(), other));
            }
        }
        seeded.push((file_id, paths, objects, planted));
    }

    let migration = {
        let _queue = laravel::queue::fake();
        DiskMigrationService::create(source.id, target.id).await.unwrap()
    };
    DiskMigrationService::run(migration.id).await.unwrap();
    let done = DiskMigration::find(migration.id).await.unwrap().unwrap();

    let expected_failed = case.files.iter().filter(|f| f.iter().any(|o| o.mismatch)).count() as i64;
    let expected_moved = case.files.len() as i64 - expected_failed;
    assert_eq!(done.failed_files, expected_failed, "{case:?}");
    assert_eq!(done.moved_files, expected_moved, "{case:?}");
    assert_eq!(
        done.status,
        if expected_failed > 0 { "failed" } else { "completed" },
        "{case:?}"
    );

    let expected_disk = (!target.is_default).then_some(target.id);
    for (file_id, paths, objects, planted) in &seeded {
        let failed = objects.iter().any(|o| o.mismatch);
        if failed {
            assert_eq!(disk_id_of(*file_id).await, Some(source.id), "{case:?}");
            for (obj, path) in objects.iter().zip(paths) {
                let kept = src.get(path).await.expect("source object intact");
                assert_eq!(sha(&kept), sha(&obj.content), "source changed: {path} {case:?}");
                match planted.iter().find(|(p, _)| p == path) {
                    Some((_, other)) => {
                        let at_target = dst.get(path).await.expect("pre-existing object kept");
                        assert_eq!(sha(&at_target), sha(other), "planted object changed: {path} {case:?}");
                    }
                    None => assert!(
                        !dst.exists(path).await.unwrap(),
                        "stray copy on target: {path} {case:?}"
                    ),
                }
            }
        } else {
            assert_eq!(disk_id_of(*file_id).await, expected_disk, "{case:?}");
            for (obj, path) in objects.iter().zip(paths) {
                let moved = dst.get(path).await.expect("object on target");
                assert_eq!(
                    sha(&moved),
                    sha(&obj.content),
                    "target content differs: {path} {case:?}"
                );
                assert!(!src.exists(path).await.unwrap(), "left on source: {path} {case:?}");
            }
        }
    }
}

// Feature: laranas-feature-proposals, Property 16: disk_id changes only after the hash check passes; a mismatch keeps the source intact
// **Validates: Requirements 5.3, 5.4**
#[test]
fn disk_id_changes_only_after_hash_verification() {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let (user_id, folder_id) = seed_user_and_folder().await;
            let mut runner = TestRunner::new(Config::with_cases(18));
            let strategy = case_strategy();
            for _ in 0..18 {
                let case = strategy.new_tree(&mut runner).unwrap().current();
                check(&case, user_id, folder_id).await;
            }
        }));
}
