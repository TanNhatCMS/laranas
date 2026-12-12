//! Unit tests of the disk migration job between two `local` disks: Content_Hash
//! of the moved bytes, cancelling a running job and the status fields exposed by
//! the service and by `migrations/list` (Req 5.7, 5.8, 16.5).

use app::models::{DiskMigration, StorageDisk};
use app::services::default_disk_seed::ensure_default_disk;
use app::services::disk_migration::DiskMigrationService;
use app::services::disk_registry::{CreateDiskInput, DiskConfig, DiskRegistry, LocalDiskConfig, framework_disk};
use app::services::file_versions::hash_content;
use app::services::permissions;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

async fn local_disk(name: &str) -> StorageDisk {
    let dir = std::env::temp_dir()
        .join("laranas-disk-migration-unit")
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

#[laravel::test]
async fn moved_bytes_keep_their_content_hash_and_disk_id_is_updated(_app: Application) -> laravel::Result<()> {
    let (source, target) = (local_disk("A").await, local_disk("B").await);
    let content: Vec<u8> = (0..=255u8).cycle().take(100_000).collect();
    let file_id = add_file(&source, "blob.bin", &content).await;
    let expected = hash_content(&content);

    let _queue = laravel::queue::fake();
    let migration = DiskMigrationService::create(source.id, target.id).await.unwrap();
    DiskMigrationService::run(migration.id).await.unwrap();

    let moved = framework_disk(&target).unwrap().get("files/blob.bin").await?;
    assert_eq!(hash_content(&moved), expected);
    assert_eq!(disk_id_of(file_id).await, Some(target.id));
    Ok(())
}

#[laravel::test]
async fn cancelling_a_running_job_keeps_it_cancelled(_app: Application) -> laravel::Result<()> {
    let (source, target) = (local_disk("A").await, local_disk("B").await);
    let file_id = add_file(&source, "one.txt", b"hello").await;
    let _queue = laravel::queue::fake();
    let migration = DiskMigrationService::create(source.id, target.id).await.unwrap();
    db::query!("UPDATE disk_migrations SET status = 'running' WHERE id = {migration.id}")
        .update()
        .await?;

    DiskMigrationService::cancel(migration.id).await?;
    let cancelled = DiskMigration::find(migration.id).await?.unwrap();
    assert_eq!(cancelled.status, "cancelled");

    DiskMigrationService::run(migration.id).await?;
    let after = DiskMigration::find(migration.id).await?.unwrap();
    assert_eq!(after.status, "cancelled");
    assert_eq!(after.moved_files, 0);
    assert_eq!(disk_id_of(file_id).await, Some(source.id));
    Ok(())
}

#[laravel::test]
async fn status_has_every_field_through_service_and_route(app: Application) -> laravel::Result<()> {
    ensure_default_disk().await?;
    let admin = create!(app::models::User {
        name: "Admin",
        username: "admin",
        password: "password",
    })
    .await?;
    permissions::assign_role(admin.id, "admin").await?;
    let (source, target) = (local_disk("A").await, local_disk("B").await);
    add_file(&source, "one.txt", b"hello").await;
    add_file(&source, "two.txt", b"world!!").await;

    let _queue = laravel::queue::fake();
    let migration = DiskMigrationService::create(source.id, target.id).await.unwrap();
    let show = |id: u64| {
        app.post("/api/v1/admin/disks/migrations/list")
            .acting_as(&admin)
            .json(json!({ "migration_id": id }))
    };

    let queued = show(migration.id).await;
    queued.assert_ok();
    let queued = queued.json()["data"]["migration"].clone();
    assert_eq!(queued["status"], "queued");
    assert_eq!(queued["source_disk_id"], source.id);
    assert_eq!(queued["target_disk_id"], target.id);
    assert!(queued["started_at"].is_null() && queued["finished_at"].is_null());

    DiskMigrationService::run(migration.id).await.unwrap();
    let done = DiskMigration::find(migration.id).await?.unwrap();
    assert_eq!(done.status, "completed");
    assert_eq!(
        (done.total_files, done.moved_files, done.failed_files, done.bytes_moved),
        (2, 2, 0, 12)
    );
    assert!(done.started_at.is_some() && done.finished_at.is_some());
    assert_eq!((done.source_disk_id, done.target_disk_id), (source.id, target.id));

    let res = show(migration.id).await;
    res.assert_ok();
    let data = &res.json()["data"]["migration"];
    for field in [
        "id",
        "source_disk_id",
        "target_disk_id",
        "status",
        "total_files",
        "moved_files",
        "failed_files",
        "bytes_moved",
        "started_at",
        "finished_at",
    ] {
        assert!(data.get(field).is_some(), "missing field {field}");
    }
    assert_eq!(data["id"], migration.id);
    assert_eq!(data["status"], "completed");
    assert_eq!(data["source_disk_id"], source.id);
    assert_eq!(data["target_disk_id"], target.id);
    assert_eq!(data["total_files"], 2);
    assert_eq!(data["moved_files"], 2);
    assert_eq!(data["failed_files"], 0);
    assert_eq!(data["bytes_moved"], 12);
    assert!(data["started_at"].is_string() && data["finished_at"].is_string());
    Ok(())
}
