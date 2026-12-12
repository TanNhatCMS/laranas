//! Main flows of `DiskMigrationService` with two local disks in a temp dir on a
//! temporary SQLite database (Req 5.1-5.4, 5.6, 5.7, 5.10, 5.11).

use app::models::{DiskMigration, StorageDisk};
use app::services::disk_migration::DiskMigrationService;
use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig, framework_disk};
use laravel::db;

fn application() -> laravel::Application {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/disk-migration");
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(format!("{}.sqlite", uuid::Uuid::new_v4()));
    let url = format!("sqlite://{}", path.to_string_lossy().replace('\\', "/"));
    app::testing::configure()
        .with_envs([
            ("DB_CONNECTION", "primary"),
            ("DATABASE_URL", url.as_str()),
            ("JWT_SECRET", "disk-migration-test-secret-0123456789"),
        ])
        .create()
}

fn run(test: impl AsyncFnOnce()) {
    let app = application();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(app.scope(async || test().await));
}

async fn local_disk(name: &str) -> StorageDisk {
    let dir = std::env::temp_dir()
        .join("laranas-disk-migration-it")
        .join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(&dir).unwrap();
    DiskRegistry::create(CreateDiskInput {
        name: name.to_string(),
        read_only: false,
        config: DiskConfig::Local(LocalDiskConfig {
            mount_path: dir.to_string_lossy().into_owned(),
        }),
    })
    .await
    .unwrap()
}

/// Inserts a file row on `disk` and writes `content` to that disk.
async fn add_file(disk: &StorageDisk, name: &str, content: &[u8]) -> u64 {
    let user = format!("u-{}", uuid::Uuid::new_v4());
    let folder = format!("d-{}", uuid::Uuid::new_v4());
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
    framework_disk(disk)
        .unwrap()
        .put(&path, content.to_vec())
        .await
        .unwrap();
    db::query!("SELECT id FROM files WHERE name = {name}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap()
}

async fn disk_id_of(file_id: u64) -> Option<u64> {
    db::query!("SELECT disk_id FROM files WHERE id = {file_id}")
        .scalar::<Option<u64>>()
        .await
        .unwrap()
        .flatten()
}

async fn has(disk: &StorageDisk, path: &str) -> bool {
    framework_disk(disk).unwrap().exists(path).await.unwrap()
}

async fn queued_migration(source: &StorageDisk, target: &StorageDisk) -> DiskMigration {
    let _queue = laravel::queue::fake();
    DiskMigrationService::create(source.id, target.id).await.unwrap()
}

#[test]
fn moves_files_after_hash_verification_and_updates_counters() {
    run(async || {
        let (source, target) = (local_disk("A").await, local_disk("B").await);
        let first = add_file(&source, "one.txt", b"hello").await;
        let second = add_file(&source, "two.txt", b"world!!").await;

        let migration = queued_migration(&source, &target).await;
        assert_eq!(migration.status, "queued");
        DiskMigrationService::run(migration.id).await.unwrap();

        let done = DiskMigration::find(migration.id).await.unwrap().unwrap();
        assert_eq!(done.status, "completed");
        assert_eq!((done.total_files, done.moved_files, done.failed_files), (2, 2, 0));
        assert_eq!(done.bytes_moved, 12);
        assert!(done.started_at.is_some() && done.finished_at.is_some());

        for (id, name, content) in [(first, "one.txt", &b"hello"[..]), (second, "two.txt", &b"world!!"[..])] {
            let path = format!("files/{name}");
            assert_eq!(disk_id_of(id).await, Some(target.id));
            assert!(!has(&source, &path).await);
            let moved = framework_disk(&target).unwrap().get(&path).await.unwrap();
            assert_eq!(&moved[..], content);
        }
    });
}

#[test]
fn rerun_skips_files_already_on_target() {
    run(async || {
        let (source, target) = (local_disk("A").await, local_disk("B").await);
        add_file(&source, "one.txt", b"hello").await;
        let migration = queued_migration(&source, &target).await;
        DiskMigrationService::run(migration.id).await.unwrap();

        db::query!("UPDATE disk_migrations SET status = 'running' WHERE id = {migration.id}")
            .update()
            .await
            .unwrap();
        add_file(&source, "two.txt", b"more").await;
        DiskMigrationService::run(migration.id).await.unwrap();

        let done = DiskMigration::find(migration.id).await.unwrap().unwrap();
        assert_eq!((done.total_files, done.moved_files, done.failed_files), (2, 2, 0));
        assert_eq!(done.bytes_moved, 9);
    });
}

#[test]
fn failed_copy_keeps_source_and_counts_failure() {
    run(async || {
        let (source, target) = (local_disk("A").await, local_disk("B").await);
        let file_id = add_file(&source, "one.txt", b"hello").await;
        // A different object already sits at the target path: the file must not move.
        framework_disk(&target)
            .unwrap()
            .put("files/one.txt", b"other".to_vec())
            .await
            .unwrap();

        let migration = queued_migration(&source, &target).await;
        DiskMigrationService::run(migration.id).await.unwrap();

        let done = DiskMigration::find(migration.id).await.unwrap().unwrap();
        assert_eq!((done.moved_files, done.failed_files), (0, 1));
        assert_eq!(done.status, "failed");
        assert_eq!(disk_id_of(file_id).await, Some(source.id));
        assert!(has(&source, "files/one.txt").await);
        let logged = db::query!("SELECT COUNT(*) FROM activity_log WHERE description = 'disk_migration_failed'")
            .scalar::<i64>()
            .await
            .unwrap();
        assert_eq!(logged, Some(1));
    });
}

#[test]
fn create_rejects_same_disk_and_second_active_job() {
    run(async || {
        let (source, target) = (local_disk("A").await, local_disk("B").await);
        let same = DiskMigrationService::create(source.id, source.id).await.unwrap_err();
        assert_eq!(same.status(), 400);

        queued_migration(&source, &target).await;
        let _queue = laravel::queue::fake();
        let again = DiskMigrationService::create(source.id, target.id).await.unwrap_err();
        assert_eq!(again.status(), 409);
    });
}

#[test]
fn cancelled_migration_moves_nothing() {
    run(async || {
        let (source, target) = (local_disk("A").await, local_disk("B").await);
        let file_id = add_file(&source, "one.txt", b"hello").await;
        let migration = queued_migration(&source, &target).await;

        DiskMigrationService::cancel(migration.id).await.unwrap();
        DiskMigrationService::run(migration.id).await.unwrap();

        let done = DiskMigration::find(migration.id).await.unwrap().unwrap();
        assert_eq!(done.status, "cancelled");
        assert!(done.finished_at.is_some());
        assert_eq!(done.moved_files, 0);
        assert_eq!(disk_id_of(file_id).await, Some(source.id));
        assert!(has(&source, "files/one.txt").await);
    });
}

/// Records a version of `file_id` on `disk` (object `versions/{file_id}/{n}`).
async fn add_version(disk: &StorageDisk, file_id: u64, number: i64, content: &[u8]) {
    let path = format!("versions/{file_id}/{number}");
    let size = content.len().to_string();
    let hash = app::services::file_versions::hash_content(content);
    let user_id = db::query!("SELECT user_id FROM files WHERE id = {file_id}")
        .scalar::<u64>()
        .await
        .unwrap()
        .unwrap();
    db::query!(
        "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by, created_at) \
         VALUES ({file_id}, {number}, {size}, {hash}, {path}, {user_id}, CURRENT_TIMESTAMP)"
    )
    .insert()
    .await
    .unwrap();
    framework_disk(disk)
        .unwrap()
        .put(&path, content.to_vec())
        .await
        .unwrap();
}

#[test]
fn moves_versions_with_the_file_and_restore_reads_from_target() {
    run(async || {
        let (source, target) = (local_disk("A").await, local_disk("B").await);
        let file_id = add_file(&source, "one.txt", b"current").await;
        add_version(&source, file_id, 1, b"old-one").await;
        add_version(&source, file_id, 2, b"old-two!").await;

        let migration = queued_migration(&source, &target).await;
        DiskMigrationService::run(migration.id).await.unwrap();
        let done = DiskMigration::find(migration.id).await.unwrap().unwrap();
        assert_eq!(
            (done.moved_files, done.failed_files, done.bytes_moved),
            (1, 0, 7 + 7 + 8)
        );
        assert_eq!(disk_id_of(file_id).await, Some(target.id));
        for path in [
            "files/one.txt".to_string(),
            format!("versions/{file_id}/1"),
            format!("versions/{file_id}/2"),
        ] {
            assert!(has(&target, &path).await, "{path} on target");
            assert!(!has(&source, &path).await, "{path} left on source");
        }

        let file = app::models::File::find(file_id).await.unwrap().unwrap();
        let restored = app::services::file_versions::FileVersionService::restore(&file, 1, file.user_id, 20)
            .await
            .unwrap();
        assert_eq!(restored.size, "7");
        let live = framework_disk(&target).unwrap().get("files/one.txt").await.unwrap();
        assert_eq!(&live[..], b"old-one");
    });
}

#[test]
fn version_failure_keeps_everything_on_source() {
    run(async || {
        let (source, target) = (local_disk("A").await, local_disk("B").await);
        let file_id = add_file(&source, "one.txt", b"current").await;
        add_version(&source, file_id, 1, b"old-one").await;
        // A different object blocks the version path on the target.
        let blocked = format!("versions/{file_id}/1");
        framework_disk(&target)
            .unwrap()
            .put(&blocked, b"other".to_vec())
            .await
            .unwrap();

        let migration = queued_migration(&source, &target).await;
        DiskMigrationService::run(migration.id).await.unwrap();

        let done = DiskMigration::find(migration.id).await.unwrap().unwrap();
        assert_eq!((done.moved_files, done.failed_files, done.bytes_moved), (0, 1, 0));
        assert_eq!(disk_id_of(file_id).await, Some(source.id));
        assert!(has(&source, "files/one.txt").await);
        assert!(has(&source, &blocked).await);
        assert!(!has(&target, "files/one.txt").await, "main copy must be rolled back");
    });
}
