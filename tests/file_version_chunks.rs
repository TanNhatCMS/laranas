//! File versions stored in the chunk store (docs/ke-hoach-delta-sync.md, P2):
//! replace/restore go through `version_chunks`, similar versions share chunks,
//! pruning and permanent deletes give references back, and the backfill moves
//! legacy `versions/{file_id}/{n}` objects into chunks.

mod support;

use app::models::File;
use app::services::chunk_store::{ChunkStore, SERVER_CHUNK_BYTES, chunk_path};
use app::services::file_versions::{
    BackfillReport, FileVersion, FileVersionService, VersionError, hash_content, version_storage_path,
};
use laravel::db;
use laravel::storage::{self, Bytes};
use laravel::testing::prelude::*;

const LIMIT: usize = 20;

async fn file_with(content: &[u8]) -> laravel::Result<File> {
    let path = format!("files/{}.bin", uuid::Uuid::new_v4());
    let file = File::factory().image().with_path(path).create().await?;
    support::put_content(&file, content).await?;
    Ok(file)
}

async fn replace(file: &File, content: &[u8], limit: usize) -> File {
    FileVersionService::replace(file, Bytes::copy_from_slice(content), file.user_id, limit)
        .await
        .expect("replace")
}

async fn version(file: &File, number: i64) -> FileVersion {
    FileVersionService::find(file.id, number)
        .await
        .expect("find version")
        .expect("version exists")
}

async fn manifest(version: &FileVersion) -> Vec<String> {
    let id = version.id;
    db::query!("SELECT chunk_hash FROM version_chunks WHERE file_version_id = {id} ORDER BY chunk_index")
        .select()
        .await
        .expect("manifest")
        .iter()
        .map(|row| row.try_get::<String>("chunk_hash").expect("chunk_hash"))
        .collect()
}

async fn ref_count(content: &[u8]) -> (i64, bool) {
    let blob = ChunkStore::find(&hash_content(content))
        .await
        .expect("find blob")
        .expect("blob exists");
    (blob.ref_count, blob.orphaned_at.is_some())
}

/// Two full server chunks of `a`, then `tail`: shares the first chunk with
/// any other `two_chunks` content.
fn two_chunks(tail: &str) -> Vec<u8> {
    let mut bytes = vec![b'a'; SERVER_CHUNK_BYTES];
    bytes.extend_from_slice(tail.as_bytes());
    bytes
}

#[laravel::test]
async fn replace_stores_the_old_content_as_chunks(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let file = file_with(b"first").await?;

    replace(&file, b"second", LIMIT).await;

    let stored = version(&file, 1).await;
    assert!(stored.chunked);
    assert_eq!(stored.storage_path, None);
    let content = FileVersionService::content(file.disk_id, &stored)
        .await
        .expect("content");
    assert_eq!(content.as_ref(), b"first");
    disk.assert_missing(&version_storage_path(file.id, 1)).await;
    disk.assert_contents(&chunk_path(&hash_content(b"first")), "first")
        .await;
    assert_eq!(ref_count(b"first").await, (1, false));
    Ok(())
}

#[laravel::test]
async fn similar_versions_share_chunks(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let file = file_with(&two_chunks("one")).await?;

    let file = replace(&file, &two_chunks("two"), LIMIT).await;
    replace(&file, b"latest", LIMIT).await;

    let first = manifest(&version(&file, 1).await).await;
    let second = manifest(&version(&file, 2).await).await;
    assert_eq!(first.len(), 2);
    assert_eq!(first[0], second[0]);
    assert_ne!(first[1], second[1]);
    assert_eq!(ref_count(&vec![b'a'; SERVER_CHUNK_BYTES]).await, (2, false));
    app.assert_database_count("blobs", 3).await;
    Ok(())
}

#[laravel::test]
async fn restore_assembles_a_version_from_its_chunks(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let original = two_chunks("original");
    let file = file_with(&original).await?;
    let file = replace(&file, b"overwritten", LIMIT).await;

    let restored = FileVersionService::restore(&file, 1, file.user_id, LIMIT)
        .await
        .expect("restore");

    let live = disk.get(file.path.as_deref().unwrap()).await?;
    assert!(
        live.as_ref() == original.as_slice(),
        "live content is the restored version"
    );
    assert_eq!(restored.size, original.len().to_string());
    // The overwritten content became version 2, also as chunks.
    assert!(version(&file, 2).await.chunked);
    Ok(())
}

#[laravel::test]
async fn restore_rejects_a_corrupted_chunk(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let file = file_with(b"precious").await?;
    let file = replace(&file, b"newer", LIMIT).await;
    disk.put(&chunk_path(&hash_content(b"precious")), "tampered").await?;

    let result = FileVersionService::restore(&file, 1, file.user_id, LIMIT).await;

    assert!(matches!(result, Err(VersionError::HashMismatch)), "got {result:?}");
    disk.assert_contents(file.path.as_deref().unwrap(), "newer").await;
    Ok(())
}

#[laravel::test]
async fn retention_gives_pruned_chunks_back(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let file = file_with(b"v1").await?;

    let file = replace(&file, b"v2", 1).await;
    replace(&file, b"v3", 1).await;

    let numbers: Vec<i64> = FileVersionService::list(file.id)
        .await?
        .iter()
        .map(|v| v.version_number)
        .collect();
    assert_eq!(numbers, vec![2]);
    assert_eq!(ref_count(b"v1").await, (0, true));
    assert_eq!(ref_count(b"v2").await, (1, false));
    Ok(())
}

#[laravel::test]
async fn permanent_delete_keeps_chunks_another_file_uses(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let doomed = file_with(b"shared").await?;
    let kept = file_with(b"shared").await?;
    replace(&doomed, b"doomed now", LIMIT).await;
    replace(&kept, b"kept now", LIMIT).await;
    assert_eq!(ref_count(b"shared").await, (2, false));

    let paths = db::transaction(async |_tx| {
        let paths = FileVersionService::detach_all(doomed.id).await?;
        doomed.force_delete().await?;
        Ok(paths)
    })
    .await?;

    assert!(paths.is_empty(), "chunked versions have no own object: {paths:?}");
    assert_eq!(ref_count(b"shared").await, (1, false));
    let survivor = version(&kept, 1).await;
    let content = FileVersionService::content(kept.disk_id, &survivor)
        .await
        .expect("content");
    assert_eq!(content.as_ref(), b"shared");
    Ok(())
}

async fn legacy_version(file: &File, number: i64, content: &[u8], write_object: bool) -> laravel::Result<()> {
    let path = version_storage_path(file.id, number);
    if write_object {
        storage::put(&path, Bytes::copy_from_slice(content)).await?;
    }
    let (file_id, user_id) = (file.id, file.user_id);
    let size = content.len().to_string();
    let hash = hash_content(content);
    db::query!(
        "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by) \
         VALUES ({file_id}, {number}, {size}, {hash}, {path}, {user_id})"
    )
    .insert()
    .await?;
    Ok(())
}

#[laravel::test]
async fn backfill_moves_legacy_versions_into_chunks(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let file = file_with(b"live").await?;
    legacy_version(&file, 1, b"legacy", true).await?;
    legacy_version(&file, 2, b"object is gone", false).await?;

    let report = FileVersionService::backfill_chunks(1).await?;

    assert_eq!(
        report,
        BackfillReport {
            converted: 1,
            failed: 1
        }
    );
    let moved = version(&file, 1).await;
    assert!(moved.chunked);
    assert_eq!(moved.storage_path, None);
    let content = FileVersionService::content(file.disk_id, &moved)
        .await
        .expect("content");
    assert_eq!(content.as_ref(), b"legacy");
    assert_eq!(ref_count(b"legacy").await, (1, false));
    disk.assert_missing(&version_storage_path(file.id, 1)).await;
    let broken = version(&file, 2).await;
    assert!(!broken.chunked);
    assert_eq!(broken.storage_path, Some(version_storage_path(file.id, 2)));

    // Running again only retries the broken row.
    let again = FileVersionService::backfill_chunks(1).await?;
    assert_eq!(
        again,
        BackfillReport {
            converted: 0,
            failed: 1
        }
    );
    assert_eq!(ref_count(b"legacy").await, (1, false));
    Ok(())
}
