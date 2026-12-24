//! Remote disks (SFTP) behind the local cache disk: writes land in the cache and sync to the remote,
//! reads go through the cache, and an unreachable remote never loses an upload.
//! The remote is served from memory with `remote_disk::fake`; the cache is the faked `remote_cache` disk.
use app::models::StorageDisk;
use app::services::default_disk_seed::ensure_default_disk;
use app::services::disk_registry::{self, DiskHandle};
use app::services::remote_disk;
use app::services::storage::StorageError;
use laravel::db;
use laravel::storage::{self, Bytes};
use laravel::testing::prelude::*;

async fn open(disk: &StorageDisk) -> laravel::Result<DiskHandle> {
    disk_registry::open_disk(disk).await.map_err(StorageError::into_laravel)
}

async fn pending_rows(disk_id: u64) -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT COUNT(*) FROM remote_syncs WHERE disk_id = {disk_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0),
    )
}

#[laravel::test]
async fn a_write_reaches_the_remote_and_reads_come_from_the_cache(_app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    ensure_default_disk().await?;
    let disk = StorageDisk::factory().sftp().create().await?;
    let remote = remote_disk::fake(disk.id).await?;
    let handle = open(&disk).await?;

    handle.put("files/a.txt", Bytes::from_static(b"hello")).await?;
    remote_disk::sync_due().await?;

    assert_eq!(remote.read("files/a.txt").await?.to_bytes(), "hello");
    assert_eq!(pending_rows(disk.id).await?, 0, "a pushed write leaves no pending row");
    assert!(handle.exists("files/a.txt").await?);
    assert_eq!(handle.get_with_limit("files/a.txt", 1024).await?, "hello");
    Ok(())
}

#[laravel::test]
async fn an_unreachable_remote_keeps_the_upload_until_it_syncs(_app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    ensure_default_disk().await?;
    // No fake yet: the disk points at a closed port, so every push fails.
    let disk = StorageDisk::factory().sftp().create().await?;
    let handle = open(&disk).await?;

    handle.put("files/b.txt", Bytes::from_static(b"kept")).await?;
    remote_disk::sync_due().await?;

    assert_eq!(pending_rows(disk.id).await?, 1, "the failed upload stays queued");
    assert_eq!(
        handle.get_with_limit("files/b.txt", 1024).await?,
        "kept",
        "the upload is still readable from the cache"
    );

    let remote = remote_disk::fake(disk.id).await?;
    let id = disk.id;
    db::query!("UPDATE remote_syncs SET next_attempt_at = NULL WHERE disk_id = {id}")
        .update()
        .await?;
    let report = remote_disk::sync_due().await?;

    assert_eq!(report.pushed, 1);
    assert_eq!(remote.read("files/b.txt").await?.to_bytes(), "kept");
    assert_eq!(pending_rows(disk.id).await?, 0);
    Ok(())
}

#[laravel::test]
async fn a_delete_removes_the_file_from_the_remote(_app: Application) -> laravel::Result<()> {
    let _cache = storage::fake("remote_cache")?;
    ensure_default_disk().await?;
    let disk = StorageDisk::factory().sftp().create().await?;
    let remote = remote_disk::fake(disk.id).await?;
    let handle = open(&disk).await?;

    handle.put("files/c.txt", Bytes::from_static(b"bye")).await?;
    remote_disk::sync_due().await?;
    handle.delete("files/c.txt").await?;

    assert!(
        !handle.exists("files/c.txt").await?,
        "a queued delete hides the file at once"
    );
    remote_disk::sync_due().await?;
    assert!(!remote.exists("files/c.txt").await?);
    assert_eq!(pending_rows(disk.id).await?, 0);
    Ok(())
}

/// `FILESYSTEM_DISK` plays no part: an S3 default disk leaves the cache on `remote_cache`.
#[laravel::test]
async fn the_cache_is_its_own_disk_whatever_the_default_disk_is(_app: Application) -> laravel::Result<()> {
    let cache = storage::fake("remote_cache")?;
    let default = storage::fake("local")?;
    StorageDisk::factory().s3().default_disk().create().await?;
    let disk = StorageDisk::factory().sftp().create().await?;
    remote_disk::fake(disk.id).await?;

    remote_disk::ensure_upload_room(5)
        .await
        .map_err(StorageError::into_laravel)?;
    open(&disk)
        .await?
        .put("files/d.txt", Bytes::from_static(b"hello"))
        .await?;
    remote_disk::sync_due().await?;

    assert!(cache.exists(&format!("remote/{}/read/files/d.txt", disk.id)).await?);
    assert!(!default.directory_exists("remote").await?);
    Ok(())
}

#[laravel::test]
async fn a_cache_disk_added_by_the_admin_replaces_the_configured_one(_app: Application) -> laravel::Result<()> {
    let configured = storage::fake("remote_cache")?;
    let own = storage::fake("local")?;
    let mount = own.path("")?.expect("a local disk has a path");
    StorageDisk::factory()
        .local(mount.to_string_lossy())
        .cache()
        .create()
        .await?;
    let disk = StorageDisk::factory().sftp().create().await?;
    remote_disk::fake(disk.id).await?;

    open(&disk)
        .await?
        .put("files/e.txt", Bytes::from_static(b"hello"))
        .await?;

    assert!(own.directory_exists(&format!("remote/{}/upload", disk.id)).await?);
    assert!(!configured.directory_exists("remote").await?);
    Ok(())
}

#[laravel::test]
async fn an_offline_cache_disk_is_reported(_app: Application) -> laravel::Result<()> {
    StorageDisk::factory().cache().offline().create().await?;
    let disk = StorageDisk::factory().sftp().create().await?;
    remote_disk::fake(disk.id).await?;

    assert!(matches!(
        disk_registry::open_disk(&disk).await,
        Err(StorageError::CacheOffline)
    ));
    Ok(())
}
