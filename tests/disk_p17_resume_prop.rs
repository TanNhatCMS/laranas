//! Property test: re-running a `Disk_Migration_Job` after it stops does not
//! reprocess files that were already moved (Req 5.6).

use std::path::PathBuf;
use std::time::SystemTime;

use app::models::{DiskMigration, StorageDisk};
use app::services::disk_migration::DiskMigrationService;
use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig, framework_disk};
use laravel::db;
use proptest::prelude::*;
use proptest::strategy::{Strategy, ValueTree};
use proptest::test_runner::{Config, TestRunner};

/// A file id with its `(object path, content)` pairs.
type Added = (u64, Vec<(String, Vec<u8>)>);

#[derive(Debug, Clone)]
struct Case {
    /// Files moved before the interruption (each with its version count).
    first: Vec<(Vec<u8>, usize)>,
    /// Files still pending when the job is run again.
    second: Vec<(Vec<u8>, usize)>,
    /// Interrupted status: `true` = "running" (crash), `false` = "queued".
    as_running: bool,
}

fn files() -> impl Strategy<Value = Vec<(Vec<u8>, usize)>> {
    proptest::collection::vec((proptest::collection::vec(any::<u8>(), 0..32), 0usize..3), 0..4)
}

fn case_strategy() -> impl Strategy<Value = Case> {
    (files(), files(), any::<bool>())
        .prop_filter("at least one file", |(a, b, _)| !a.is_empty() || !b.is_empty())
        .prop_map(|(first, second, as_running)| Case {
            first,
            second,
            as_running,
        })
}

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-p17");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-p17-test-secret-0123456789abcd"),
        ])
        .create()
}

async fn local_disk() -> (StorageDisk, PathBuf) {
    let dir = std::env::temp_dir()
        .join("laranas-disk-p17")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let disk = DiskRegistry::create(CreateDiskInput {
        name: format!("p17-{}", uuid::Uuid::new_v4()),
        read_only: false,
        config: DiskConfig::Local(LocalDiskConfig {
            mount_path: dir.to_string_lossy().into_owned(),
        }),
    })
    .await
    .unwrap();
    (disk, dir)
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

/// Adds a file plus `versions` versions on `disk`; returns the file id and its object paths.
async fn add_file(
    disk: &StorageDisk,
    content: &[u8],
    versions: usize,
    user_id: u64,
    folder_id: u64,
) -> (u64, Vec<(String, Vec<u8>)>) {
    let name = format!("f-{}", uuid::Uuid::new_v4());
    let path = format!("files/{name}");
    let size = content.len().to_string();
    let disk_id = disk.id;
    db::query!(
        "INSERT INTO files (name, path, type, size, folder_id, user_id, disk_id, created_at, updated_at) \
         VALUES ({name}, {path}, 'file', {size}, {folder_id}, {user_id}, {disk_id}, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    let file_id = db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap();
    let storage = framework_disk(disk).unwrap();
    storage.put(&path, content.to_vec()).await.unwrap();
    let mut objects = vec![(path, content.to_vec())];
    for n in 1..=versions as i64 {
        let body = format!("version-{file_id}-{n}").into_bytes();
        let vpath = format!("versions/{file_id}/{n}");
        let vsize = body.len().to_string();
        let hash = app::services::file_versions::hash_content(&body);
        db::query!(
            "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by, created_at) \
             VALUES ({file_id}, {n}, {vsize}, {hash}, {vpath}, {user_id}, CURRENT_TIMESTAMP)"
        )
        .insert()
        .await
        .unwrap();
        storage.put(&vpath, body.clone()).await.unwrap();
        objects.push((vpath, body));
    }
    (file_id, objects)
}

async fn disk_id_of(file_id: u64) -> Option<u64> {
    db::query!("SELECT disk_id FROM files WHERE id = {file_id}")
        .scalar::<Option<u64>>()
        .await
        .unwrap()
        .flatten()
}

fn mtime(mount: &std::path::Path, object: &str) -> SystemTime {
    std::fs::metadata(mount.join(object)).unwrap().modified().unwrap()
}

async fn check(case: &Case, user_id: u64, folder_id: u64) {
    let (source, source_dir) = local_disk().await;
    let (target, target_dir) = local_disk().await;
    let mut all: Vec<Added> = Vec::new();
    let mut first_ids = Vec::new();
    for (content, versions) in &case.first {
        let added = add_file(&source, content, *versions, user_id, folder_id).await;
        first_ids.push(added.0);
        all.push(added);
    }

    let migration = {
        let _queue = laravel::queue::fake();
        DiskMigrationService::create(source.id, target.id).await.unwrap()
    };
    // Partial run: only the first batch exists, so the job stops after it.
    DiskMigrationService::run(migration.id).await.unwrap();
    let partial = DiskMigration::find(migration.id).await.unwrap().unwrap();
    assert_eq!(partial.moved_files, case.first.len() as i64, "{case:?}");

    // Moved objects are fingerprinted on the target.
    let moved_before: Vec<(String, SystemTime)> = all
        .iter()
        .flat_map(|(_, objects)| objects.iter().map(|(p, _)| (p.clone(), mtime(&target_dir, p))))
        .collect();
    let moved_files_before = partial.moved_files;
    let bytes_before = partial.bytes_moved;

    // Interruption: the job is put back to running/queued and more files appear.
    std::thread::sleep(std::time::Duration::from_millis(30));
    let status = if case.as_running { "running" } else { "queued" };
    db::query!("UPDATE disk_migrations SET status = {status} WHERE id = {migration.id}")
        .update()
        .await
        .unwrap();
    for (content, versions) in &case.second {
        all.push(add_file(&source, content, *versions, user_id, folder_id).await);
    }
    DiskMigrationService::run(migration.id).await.unwrap();

    let done = DiskMigration::find(migration.id).await.unwrap().unwrap();
    let total = case.first.len() + case.second.len();
    assert_eq!(done.status, "completed", "{case:?}");
    assert_eq!(done.moved_files, total as i64, "{case:?}");
    assert_eq!(done.failed_files, 0, "{case:?}");
    assert_eq!(done.total_files, total as i64, "{case:?}");
    // Only newly moved bytes were added during the second run.
    let new_bytes: i64 = all
        .iter()
        .filter(|(id, _)| !first_ids.contains(id))
        .flat_map(|(_, objects)| objects.iter().map(|(_, b)| b.len() as i64))
        .sum();
    assert_eq!(done.bytes_moved, bytes_before + new_bytes, "{case:?}");
    assert!(done.moved_files >= moved_files_before, "{case:?}");

    let target_storage = framework_disk(&target).unwrap();
    let source_storage = framework_disk(&source).unwrap();
    for (file_id, objects) in &all {
        assert_eq!(disk_id_of(*file_id).await, Some(target.id), "{case:?}");
        for (path, body) in objects {
            let on_target = target_storage.get(path).await.unwrap();
            assert_eq!(&on_target[..], &body[..], "{case:?}");
            assert!(
                !source_storage.exists(path).await.unwrap(),
                "{path} left on source: {case:?}"
            );
        }
    }
    // Objects moved in the first run were not rewritten.
    for (path, before) in &moved_before {
        assert_eq!(&mtime(&target_dir, path), before, "{path} rewritten: {case:?}");
    }
    // Exactly the expected number of objects exists on the target, none on the source.
    let expected_objects: usize = all.iter().map(|(_, o)| o.len()).sum();
    assert_eq!(count_files(&target_dir), expected_objects, "{case:?}");
    assert_eq!(count_files(&source_dir), 0, "{case:?}");
}

fn count_files(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let p = e.unwrap().path();
            if p.is_dir() { count_files(&p) } else { 1 }
        })
        .sum()
}

// Feature: laranas-feature-proposals, Property 17: re-running a Disk_Migration_Job does not reprocess moved files
// **Validates: Requirements 5.6**
#[test]
fn rerun_does_not_reprocess_moved_files() {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || {
            let (user_id, folder_id) = seed_user_and_folder().await;
            let mut runner = TestRunner::new(Config::with_cases(15));
            let strategy = case_strategy();
            for _ in 0..15 {
                let case = strategy.new_tree(&mut runner).unwrap().current();
                check(&case, user_id, folder_id).await;
            }
        }));
}
