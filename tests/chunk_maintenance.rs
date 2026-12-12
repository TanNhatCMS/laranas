//! Chunk store maintenance (docs/ke-hoach-delta-sync.md, P6): zstd at rest, orphan GC,
//! reference reconciliation, the cold tier, and pruning the `changes` log. Jobs are
//! tested through the services they call.

mod support;

use app::models::{File, StorageDisk};
use app::services::changes::{ChangeAction, Changes};
use app::services::chunk_gc::ChunkGc;
use app::services::chunk_store::{ChunkStore, ENCODING_IDENTITY, ENCODING_ZSTD, chunk_path};
use app::services::chunk_tier::ChunkTiering;
use app::services::disk_registry::{DiskRegistry, framework_disk};
use app::services::file_versions::hash_content;
use laravel::db;
use laravel::storage::{self, Bytes};
use laravel::testing::prelude::*;

const GRACE_HOURS: i64 = 24;

fn compressible() -> Bytes {
    Bytes::from("delta sync ".repeat(4000).into_bytes())
}

/// A blob nothing references, orphaned two days ago (past the 24 h grace).
async fn old_orphan(text: &str) -> laravel::Result<String> {
    let hash = ChunkStore::put(None, Bytes::from(text.as_bytes().to_vec()))
        .await
        .expect("put chunk")
        .hash;
    db::query!("UPDATE blobs SET orphaned_at = NOW() - INTERVAL '48 hours' WHERE hash = {hash}")
        .update()
        .await?;
    Ok(hash)
}

async fn blob_exists(hash: &str) -> laravel::Result<bool> {
    Ok(ChunkStore::find(hash).await?.is_some())
}

/// A file with one old version whose content sits in the chunk store.
async fn file_with_version(content: &[u8]) -> laravel::Result<(File, String)> {
    let user = support::user_with_role("admin").await?;
    let folder = support::root_folder().await?;
    let file = File::factory()
        .for_(File::folder, &folder)
        .for_(File::user, &user)
        .with_path(format!("files/{}.txt", uuid::Uuid::new_v4()))
        .create()
        .await?;
    support::put_content(&file, content).await?;
    support::file_version(&file, b"newer content").await?;
    Ok((file, hash_content(content)))
}

async fn cold_disk() -> laravel::Result<StorageDisk> {
    let disk = support::local_disk().await?;
    DiskRegistry::set_tier(None, disk.id, "cold")
        .await
        .map_err(|err| laravel::Error::msg(err.to_string()))
}

#[laravel::test]
async fn compressible_chunks_are_stored_with_zstd(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let content = compressible();

    let blob = ChunkStore::put(None, content.clone()).await.expect("put chunk");

    assert_eq!(blob.encoding, ENCODING_ZSTD);
    assert_eq!(blob.size, content.len() as i64);
    assert_eq!(blob.hash, hash_content(&content));
    let stored = storage::default_disk()?.get(&blob.storage_path).await?;
    assert!(stored.len() < content.len() / 10, "stored {} bytes", stored.len());
    assert_eq!(ChunkStore::get(&blob.hash).await.expect("get chunk"), content);

    // A lost object is rewritten in the encoding its row records.
    storage::default_disk()?.delete(&blob.storage_path).await?;
    ChunkStore::put(None, content.clone()).await.expect("put again");
    assert_eq!(ChunkStore::get(&blob.hash).await.expect("get again"), content);
    Ok(())
}

#[laravel::test]
async fn small_or_random_chunks_stay_uncompressed(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;

    let blob = ChunkStore::put(None, Bytes::from_static(b"tiny"))
        .await
        .expect("put chunk");

    assert_eq!(blob.encoding, ENCODING_IDENTITY);
    Ok(())
}

#[laravel::test]
async fn gc_deletes_only_orphans_past_the_grace_period(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let old = old_orphan("old orphan").await?;
    let fresh = ChunkStore::put(None, Bytes::from_static(b"fresh orphan"))
        .await
        .expect("put")
        .hash;
    let kept = ChunkStore::put(None, Bytes::from_static(b"in use"))
        .await
        .expect("put")
        .hash;
    ChunkStore::retain(std::slice::from_ref(&kept)).await.expect("retain");

    let report = ChunkGc::collect(GRACE_HOURS).await?;

    assert_eq!(report.deleted_blobs, 1);
    assert!(!blob_exists(&old).await?);
    disk.assert_missing(&chunk_path(&old)).await;
    assert!(blob_exists(&fresh).await?);
    assert!(blob_exists(&kept).await?);
    disk.assert_exists(&chunk_path(&kept)).await;
    Ok(())
}

#[laravel::test]
async fn gc_never_deletes_a_chunk_a_manifest_still_uses(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let (_file, hash) = file_with_version(b"old version content").await?;
    // A drifted counter must not be enough to lose data.
    db::query!("UPDATE blobs SET ref_count = 0, orphaned_at = NOW() - INTERVAL '48 hours' WHERE hash = {hash}")
        .update()
        .await?;

    let report = ChunkGc::collect(GRACE_HOURS).await?;

    assert_eq!(report.deleted_blobs, 0);
    assert!(blob_exists(&hash).await?);
    Ok(())
}

#[laravel::test]
async fn gc_keeps_chunks_of_live_negotiations_and_drops_expired_ones(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let user = support::user_with_role("admin").await?;
    let folder = support::root_folder().await?;
    let hash = old_orphan("uploaded, not committed yet").await?;
    let (user_id, folder_id) = (user.id, folder.id);
    db::query!(
        "INSERT INTO chunk_negotiations (user_id, folder_id, name, size, expires_at, created_at, updated_at) \
         VALUES ({user_id}, {folder_id}, 'live.txt', 10, NOW() + INTERVAL '1 hour', NOW(), NOW()), \
                ({user_id}, {folder_id}, 'stale.txt', 10, NOW() - INTERVAL '1 hour', NOW(), NOW())"
    )
    .insert()
    .await?;
    let live = db::query!("SELECT id FROM chunk_negotiations WHERE expires_at > NOW()")
        .scalar::<u64>()
        .await?
        .expect("live negotiation");
    db::query!(
        "INSERT INTO negotiation_chunks (chunk_negotiation_id, chunk_index, chunk_hash, chunk_size, needed, received) \
         VALUES ({live}, 0, {hash}, 10, true, true)"
    )
    .insert()
    .await?;

    let report = ChunkGc::collect(GRACE_HOURS).await?;

    assert_eq!(report.expired_negotiations, 1);
    assert_eq!(report.deleted_blobs, 0);
    assert!(blob_exists(&hash).await?);
    app.assert_database_count("chunk_negotiations", 1).await;
    Ok(())
}

#[laravel::test]
async fn reconcile_repairs_counts_and_removes_stray_objects(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let (_file, hash) = file_with_version(b"counted content").await?;
    db::query!("UPDATE blobs SET ref_count = 7 WHERE hash = {hash}")
        .update()
        .await?;
    let stray = hash_content(b"no row for this object");
    storage::default_disk()?
        .put(&chunk_path(&stray), Bytes::from_static(b"no row for this object"))
        .await?;

    // Grace 0: the stray object is already "old enough".
    let report = ChunkGc::reconcile(0).await?;

    assert_eq!(report.fixed_counts, 1);
    assert_eq!(report.orphan_objects, 1);
    let blob = ChunkStore::find(&hash).await?.expect("blob");
    assert_eq!(blob.ref_count, 1);
    assert!(blob.orphaned_at.is_none());
    disk.assert_missing(&chunk_path(&stray)).await;
    disk.assert_exists(&chunk_path(&hash)).await;

    let again = ChunkGc::reconcile(0).await?;
    assert_eq!(again.fixed_counts, 0);
    assert_eq!(again.orphan_objects, 0);
    Ok(())
}

#[laravel::test]
async fn reconcile_keeps_recent_stray_objects(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let stray = hash_content(b"just written, row not inserted yet");
    storage::default_disk()?
        .put(
            &chunk_path(&stray),
            Bytes::from_static(b"just written, row not inserted yet"),
        )
        .await?;

    let report = ChunkGc::reconcile(GRACE_HOURS).await?;

    assert_eq!(report.orphan_objects, 0);
    disk.assert_exists(&chunk_path(&stray)).await;
    Ok(())
}

#[laravel::test]
async fn old_version_chunks_move_to_the_cold_disk(_app: Application) -> laravel::Result<()> {
    let disk = storage::fake("local")?;
    let cold = cold_disk().await?;
    let content = b"an old version nobody reads";
    let (_file, hash) = file_with_version(content).await?;
    let recent = hash_content(b"newer content");
    db::query!("UPDATE blobs SET created_at = NOW() - INTERVAL '90 days', last_read_at = NULL WHERE hash = {hash}")
        .update()
        .await?;

    let report = ChunkTiering::run(60, 100).await?;

    assert_eq!(report.moved, 1);
    assert_eq!(report.failed, 0);
    let blob = ChunkStore::find(&hash).await?.expect("blob");
    assert_eq!(blob.disk_id, Some(cold.id));
    disk.assert_missing(&blob.storage_path).await;
    assert!(framework_disk(&cold)?.exists(&blob.storage_path).await?);
    assert_eq!(&ChunkStore::get(&hash).await.expect("cold read")[..], content);
    // Only the old chunk was old enough; the live content never was a chunk.
    assert!(ChunkStore::find(&recent).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn tiering_does_nothing_without_a_cold_disk_or_for_current_content(_app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let (file, hash) = file_with_version(b"old content").await?;
    db::query!("UPDATE blobs SET created_at = NOW() - INTERVAL '90 days' WHERE hash = {hash}")
        .update()
        .await?;
    assert_eq!(ChunkTiering::run(60, 100).await?.moved, 0);

    // The same chunk is also the current content's manifest: it stays hot.
    cold_disk().await?;
    let file_id = file.id;
    db::query!(
        "INSERT INTO file_chunks (file_id, chunk_index, chunk_hash, chunk_size) VALUES ({file_id}, 0, {hash}, 11)"
    )
    .insert()
    .await?;
    assert_eq!(ChunkTiering::run(60, 100).await?.moved, 0);
    assert_eq!(ChunkStore::find(&hash).await?.expect("blob").disk_id, None);
    Ok(())
}

#[laravel::test]
async fn pruned_changes_turn_old_cursors_into_410(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let admin = support::user_with_role("admin").await?;
    let folder = support::root_folder().await?;
    let old = Changes::record_folder(Some(admin.id), ChangeAction::Created, &folder, None).await?;
    let kept = Changes::record_folder(Some(admin.id), ChangeAction::Renamed, &folder, None).await?;
    db::query!("UPDATE changes SET created_at = NOW() - INTERVAL '40 days' WHERE id = {old}")
        .update()
        .await?;
    let before = old - 1;

    assert_eq!(Changes::prune(30).await?, 1);
    assert_eq!(Changes::pruned_through().await?, old);

    app.post("/api/v1/changes")
        .acting_as(&admin)
        .json(json!({ "cursor": before }))
        .await
        .assert_status(410);
    let response = app
        .post("/api/v1/changes")
        .acting_as(&admin)
        .json(json!({ "cursor": old }))
        .await;
    response.assert_ok();
    let ids: Vec<u64> = response.json()["data"]["changes"]
        .as_array()
        .expect("changes")
        .iter()
        .map(|change| change["id"].as_u64().expect("id"))
        .collect();
    assert_eq!(ids, vec![kept]);
    assert_eq!(Changes::prune(30).await?, 0);
    Ok(())
}

#[laravel::test]
async fn admins_set_the_tier_of_a_disk(app: Application) -> laravel::Result<()> {
    let admin = support::user_with_role("admin").await?;
    let member = support::user_with_role("member").await?;
    let disk = support::local_disk().await?;
    assert_eq!(disk.tier, "hot");

    let response = app
        .post("/api/v1/admin/disks/tier")
        .acting_as(&admin)
        .json(json!({ "disk_id": disk.id, "tier": "cold" }))
        .await;
    response.assert_ok();
    assert_eq!(response.json()["data"]["disk"]["tier"], json!("cold"));

    app.post("/api/v1/admin/disks/tier")
        .acting_as(&admin)
        .json(json!({ "disk_id": disk.id, "tier": "warm" }))
        .await
        .assert_status(400);
    app.post("/api/v1/admin/disks/tier")
        .acting_as(&member)
        .json(json!({ "disk_id": disk.id, "tier": "hot" }))
        .await
        .assert_status(403);
    Ok(())
}
