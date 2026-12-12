//! Chunk store (docs/ke-hoach-delta-sync.md, P1): content-addressed blobs on the
//! default disk (`storage::fake("local")`), reference counting, integrity checks.

use app::models::File;
use app::services::chunk_store::{ChunkError, ChunkStore, MAX_CHUNK_BYTES, chunk_path, is_valid_hash};
use app::services::file_versions::hash_content;
use laravel::db;
use laravel::storage::{self, Bytes};
use laravel::testing::prelude::*;

fn bytes(text: &str) -> Bytes {
    Bytes::from(text.as_bytes().to_vec())
}

async fn put(text: &str) -> String {
    ChunkStore::put(None, bytes(text)).await.expect("put chunk").hash
}

#[laravel::test]
async fn put_stores_one_object_per_content(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;

    let first = ChunkStore::put(None, bytes("hello chunk")).await.expect("first put");
    let second = ChunkStore::put(None, bytes("hello chunk")).await.expect("second put");

    assert_eq!(first, second);
    assert_eq!(first.hash, hash_content(b"hello chunk"));
    assert_eq!(first.size, 11);
    assert_eq!(first.ref_count, 0);
    assert_eq!(first.storage_path, chunk_path(&first.hash));
    disk.assert_contents(&first.storage_path, "hello chunk").await;
    app.assert_database_count("blobs", 1).await;
    Ok(())
}

#[laravel::test]
async fn put_rejects_empty_and_oversized_chunks(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;

    let empty = ChunkStore::put(None, Bytes::new()).await;
    assert!(matches!(empty, Err(ChunkError::Empty)), "{empty:?}");

    let big = ChunkStore::put(None, Bytes::from(vec![7u8; MAX_CHUNK_BYTES + 1])).await;
    assert!(matches!(big, Err(ChunkError::TooLarge { .. })), "{big:?}");
    Ok(())
}

#[laravel::test]
async fn put_rewrites_a_lost_object(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let hash = put("will be lost").await;
    storage::default_disk()?.delete(&chunk_path(&hash)).await?;

    put("will be lost").await;

    disk.assert_contents(&chunk_path(&hash), "will be lost").await;
    Ok(())
}

#[laravel::test]
async fn get_returns_bytes_and_records_the_read(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let hash = put("read me").await;

    let content = ChunkStore::get(&hash).await.expect("get chunk");

    assert_eq!(&content[..], b"read me");
    let blob = ChunkStore::find(&hash).await?.expect("blob row");
    assert!(blob.last_read_at.is_some());
    Ok(())
}

#[laravel::test]
async fn get_detects_corrupted_and_missing_chunks(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let hash = put("original").await;
    storage::default_disk()?
        .put(&chunk_path(&hash), bytes("tampered"))
        .await?;

    let corrupted = ChunkStore::get(&hash).await;
    assert!(matches!(corrupted, Err(ChunkError::HashMismatch(_))), "{corrupted:?}");

    let unknown = ChunkStore::get(&hash_content(b"never stored")).await;
    assert!(matches!(unknown, Err(ChunkError::NotFound(_))), "{unknown:?}");

    let invalid = ChunkStore::get("../etc/passwd").await;
    assert!(matches!(invalid, Err(ChunkError::InvalidHash)), "{invalid:?}");
    Ok(())
}

#[laravel::test]
async fn reference_counts_mark_orphans(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let hash = put("shared").await;
    let refs = |n: usize| vec![hash.clone(); n];

    ChunkStore::retain(&refs(2)).await.expect("retain");
    ChunkStore::release(&refs(1)).await?;
    let blob = ChunkStore::find(&hash).await?.expect("blob");
    assert_eq!((blob.ref_count, blob.orphaned_at.is_none()), (1, true));

    ChunkStore::release(&refs(2)).await?;
    let blob = ChunkStore::find(&hash).await?.expect("blob");
    assert_eq!((blob.ref_count, blob.orphaned_at.is_some()), (0, true));

    ChunkStore::retain(&refs(1)).await.expect("retain again");
    let blob = ChunkStore::find(&hash).await?.expect("blob");
    assert_eq!((blob.ref_count, blob.orphaned_at.is_none()), (1, true));

    let unknown = ChunkStore::retain(&[hash_content(b"nope")]).await;
    assert!(matches!(unknown, Err(ChunkError::NotFound(_))), "{unknown:?}");
    Ok(())
}

#[laravel::test]
async fn existing_reports_only_stored_hashes(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let stored = put("present").await;
    let absent = hash_content(b"absent");

    let found = ChunkStore::existing(&[stored.clone(), absent]).await?;

    assert_eq!(found.into_iter().collect::<Vec<_>>(), vec![stored]);
    assert!(ChunkStore::existing(&[]).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn version_chunks_must_point_at_stored_blobs(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let file = File::factory().create().await?;
    let user_id = file.user_id;
    let file_id = file.id;
    let version_id: u64 = db::query!(
        "INSERT INTO file_versions (file_id, version_number, size, content_hash, storage_path, created_by, chunked) \
         VALUES ({file_id}, 1, '5', 'x', '', {user_id}, true) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("version id") as u64;
    let hash = put("chunk").await;

    db::query!(
        "INSERT INTO version_chunks (file_version_id, chunk_index, chunk_hash, chunk_size) \
         VALUES ({version_id}, 0, {hash}, 5)"
    )
    .insert()
    .await?;

    let missing = hash_content(b"missing");
    let dangling = db::query!(
        "INSERT INTO version_chunks (file_version_id, chunk_index, chunk_hash, chunk_size) \
         VALUES ({version_id}, 1, {missing}, 5)"
    )
    .insert()
    .await;
    assert!(dangling.is_err(), "a version chunk cannot reference an unknown blob");
    Ok(())
}

#[laravel::test]
async fn files_start_at_version_one(_app: Application) -> laravel::Result<()> {
    let file = File::factory().create().await?;
    let id = file.id;

    let version = db::query!("SELECT version FROM files WHERE id = {id}")
        .scalar::<i64>()
        .await?;

    assert_eq!(version, Some(1));
    assert!(is_valid_hash(&hash_content(b"x")));
    assert!(!is_valid_hash("ABC"));
    Ok(())
}
